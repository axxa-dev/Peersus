//! Trusted filesystem selection and remembered consent; the guest only holds scoped ids.
use super::*;
use crate::{
    extension_data::random_scope,
    filesystem::remembered::{LocalPath, MountRecord, Records, ShareRecord, Store},
    notifications::Notifications,
    selected_directory::Directory,
};
use peersus_api::{
    extension_data::ScopeId,
    filesystem::{LocalShare, SavedMount, ShareState},
};
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ShareRequest {
    remember: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ShareList {
    restore: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ShareId {
    pub(super) volume: ScopeId,
}

pub(super) enum ShareChange {
    Set(ShareLevel),
    Stop,
    Forget,
}

impl ShareChange {
    fn level(&self) -> ShareLevel {
        match *self {
            Self::Set(level) => level,
            Self::Stop | Self::Forget => ShareLevel::Off,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StartMount {
    name: String,
    lane: Option<u64>,
    volume: Option<ScopeId>,
    access: Access,
    remember: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ResumeMount {
    saved: ScopeId,
    volume: ScopeId,
    lane: u64,
    access: Access,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SavedId {
    saved: ScopeId,
}

/// One of the caller's own mounts to show: a live one by its id, or a remembered one by its saved id.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MountReveal {
    mount: Option<u64>,
    saved: Option<ScopeId>,
}

pub(super) enum MountRequest {
    Choose(StartMount),
    Resume(ResumeMount),
}

pub(super) struct MountChoice {
    pub(super) location: PathBuf,
    pub(super) previous: Option<PathBuf>,
    pub(super) remembered: Option<ScopeId>,
    pub(super) access: Access,
    pub(super) volume: Option<ScopeId>,
    pub(super) label: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RememberShare {
    volume: ScopeId,
    remember: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RememberMount {
    mount: u64,
    remember: bool,
}

impl Runtime {
    fn filesystem_store(&self, caller: &Caller) -> Option<Store> {
        let data = self.packages.as_ref()?.data_directory().to_path_buf();
        Some(Store::new(data, caller.plugin.clone()))
    }

    fn mount_base(&self) -> Option<PathBuf> {
        Some(
            self.packages
                .as_ref()?
                .data_directory()
                .join("provider-mounts"),
        )
    }

    pub(in crate::runtime) fn recover_provider_mounts(&mut self) {
        if let (Some(base), Some(tools), Some(packages)) =
            (self.mount_base(), Tools::find(), self.packages.as_ref())
        {
            let ready = self.filesystems.lock().mount_recovery.clone();
            let data = packages.data_directory().to_path_buf();
            self.filesystem_jobs.spawn(async move {
                let saved = tokio::task::spawn_blocking(move || {
                    crate::filesystem::remembered::saved_mounts(&data)
                })
                .await
                .ok()
                .flatten();
                mounts::recover(&ready, &base, &tools.fusermount, saved).await;
            });
        }
    }

    pub(super) fn choose_directory(
        &mut self,
        ticket: u64,
        caller: Caller,
        request: ShareRequest,
    ) -> Result<(), Outcome> {
        let platform = self.directory_platform().map_err(failed)?;
        let remember = request.remember;
        let store = self.filesystem_store(&caller);
        if remember && store.is_none() {
            return Err(failed(UNAVAILABLE));
        }
        let authority = self.filesystems.clone();
        let host = self.host.clone();
        let workers = self.directory_workers.clone();
        let notifications = self.notifications.clone();
        self.platform_calls
            .start(ticket, caller.plugin.clone(), None, move || async move {
                let choose = async {
                    let path = platform
                        .choose_extension_directory(caller.plugin.clone())
                        .await?;
                    let root = filesystem_work(workers.clone(), move || {
                        Directory::select(path).map_err(|fault| match fault {
                            Fault::Unsupported => UNAVAILABLE,
                            _ => crate::filesystem::remembered::UNSAFE_FOLDER,
                        })
                    })
                    .await?;
                    let label = root
                        .path()
                        .file_name()
                        .and_then(|name| name.to_str())
                        .filter(|name| peersus_api::name::text(name, 100))
                        .unwrap_or("Selected folder")
                        .to_owned();
                    // Selection alone gives no peer access, remembered or otherwise.
                    filesystem_work(workers, move || {
                        let instance = caller.instance;
                        let live = || host.pending_caller_instance(ticket) == Some(instance);
                        if !live() || root.revalidate().is_err() {
                            return Err(REFUSED);
                        }
                        let share = ShareRecord {
                            volume: random_scope(),
                            label,
                            level: ShareLevel::Off,
                            enabled: true,
                            path: LocalPath::new(root.path())?,
                            identity: root.identity(),
                        };
                        let activate = |()| {
                            activate(
                                &authority,
                                caller,
                                root,
                                &share,
                                store.clone(),
                                remember,
                                notifications,
                            )
                        };
                        match store.as_ref().filter(|_| remember) {
                            Some(store) => store.update_then(
                                live,
                                |records| {
                                    if records.shares.len()
                                        >= crate::selected_directory::ROOTS_PER_EXTENSION
                                    {
                                        return Err(BUSY);
                                    }
                                    records.shares.push(share.clone());
                                    Ok(())
                                },
                                activate,
                            ),
                            None => activate(()),
                        }
                    })
                    .await
                };
                choose
                    .await
                    .map_or_else(failed, |share| Outcome::ok(json!(share)))
            })
            .map_err(failed)
    }

    pub(super) fn list_publications(
        &mut self,
        ticket: u64,
        caller: Caller,
        request: ShareList,
    ) -> Result<(), Outcome> {
        let store = self.filesystem_store(&caller);
        let authority = self.filesystems.clone();
        let host = self.host.clone();
        let workers = self.directory_workers.clone();
        let notifications = self.notifications.clone();
        self.platform_calls
            .start(ticket, caller.plugin.clone(), None, move || async move {
                filesystem_work(workers, move || {
                    let records = store
                        .as_ref()
                        .map(Store::load)
                        .transpose()?
                        .unwrap_or_default();
                    if request.restore
                        && let Some(store) = &store
                    {
                        for share in &records.shares {
                            if host.pending_caller_instance(ticket) != Some(caller.instance) {
                                return Err(REFUSED);
                            }
                            if selected(&authority, &caller, &share.volume).is_none()
                                && let Ok(root) = share.reopen()
                                && let Ok(_current) = store.hold_publication(share)
                                && host.pending_caller_instance(ticket) == Some(caller.instance)
                            {
                                let _ = activate(
                                    &authority,
                                    caller.clone(),
                                    root,
                                    share,
                                    Some(store.clone()),
                                    true,
                                    notifications.clone(),
                                );
                            }
                        }
                    }
                    Ok(publications(&authority, &caller, records))
                })
                .await
                .map_or_else(failed, |shares| Outcome::ok(json!(shares)))
            })
            .map_err(failed)
    }

    pub(super) fn change_publication(
        &mut self,
        ticket: u64,
        caller: Caller,
        volume: ScopeId,
        change: ShareChange,
    ) -> Result<(), Outcome> {
        let store = self.filesystem_store(&caller);
        let authority = self.filesystems.clone();
        let host = self.host.clone();
        let workers = self.directory_workers.clone();
        let publication = selected(&authority, &caller, &volume);
        if publication.is_none()
            && (!matches!(change, ShareChange::Forget)
                || live_publication(&authority, &caller, &volume))
        {
            return Err(failed(REFUSED));
        }
        let platform = if publication
            .as_ref()
            .is_some_and(|publication| change.level() > publication.level)
        {
            Some(
                self.directory_platform()
                    .map_err(|_| failed(CONSENT_UNCHANGED))?,
            )
        } else {
            None
        };
        self.platform_calls
            .start(ticket, caller.plugin.clone(), None, move || async move {
                let result = async {
                    if let Some(publication) = &publication {
                        approve_level(platform.as_deref(), &caller, publication, change.level())
                            .await?;
                    }
                    filesystem_work(workers, move || {
                        let live = || host.pending_caller_instance(ticket) == Some(caller.instance);
                        if let Some(publication) = &publication
                            && change.level() > publication.level
                        {
                            publication.root.revalidate().map_err(|_| REFUSED)?;
                        }
                        save_level(
                            &authority,
                            &caller,
                            &volume,
                            publication.as_ref(),
                            store.as_ref(),
                            change,
                            &live,
                        )
                    })
                    .await
                };
                result
                    .await
                    .map_or_else(failed, |()| Outcome::ok(json!({})))
            })
            .map_err(failed)
    }

    pub(super) fn saved_mounts(&mut self, ticket: u64, caller: Caller) -> Result<(), Outcome> {
        let store = self
            .filesystem_store(&caller)
            .ok_or_else(|| failed(UNAVAILABLE))?;
        let aliases: BTreeMap<_, _> = self
            .network
            .peers()
            .into_iter()
            .filter(|peer| seen_by(peer, &caller.plugin).is_some())
            .map(|peer| {
                (
                    peer.id.clone(),
                    self.aliases.alias(&caller.plugin, &peer.id),
                )
            })
            .collect();
        let workers = self.directory_workers.clone();
        self.platform_calls
            .start(ticket, caller.plugin.clone(), None, move || async move {
                filesystem_work(workers, move || {
                    let saved: Vec<_> = store
                        .load()?
                        .mounts
                        .into_iter()
                        .map(|mount| SavedMount {
                            id: mount.id,
                            volume: mount.volume,
                            device: aliases.get(&mount.peer).cloned(),
                            label: mount.label,
                            location: Some(mount.location.path().to_string_lossy().into_owned()),
                            requested_access: mount.access,
                        })
                        .collect();
                    Ok(saved)
                })
                .await
                .map_or_else(failed, |saved| Outcome::ok(json!(saved)))
            })
            .map_err(failed)
    }

    pub(super) fn forget_mount(
        &mut self,
        ticket: u64,
        caller: Caller,
        id: SavedId,
    ) -> Result<(), Outcome> {
        let store = self
            .filesystem_store(&caller)
            .ok_or_else(|| failed(UNAVAILABLE))?;
        let host = self.host.clone();
        let workers = self.directory_workers.clone();
        self.platform_calls
            .start(ticket, caller.plugin, None, move || async move {
                filesystem_work(workers, move || {
                    store.update(
                        || host.pending_caller_instance(ticket) == Some(caller.instance),
                        |records| {
                            records.mounts.retain(|mount| mount.id != id.saved);
                            Ok(())
                        },
                    )
                })
                .await
                .map_or_else(failed, |()| Outcome::ok(json!({})))
            })
            .map_err(failed)
    }

    /// Saves, after asking the person, or drops the remembered decision of one of the caller's own live shares. What is
    /// live now is not changed: the share keeps its level and stays on.
    pub(super) fn remember_share(
        &mut self,
        ticket: u64,
        caller: Caller,
        request: RememberShare,
    ) -> Result<(), Outcome> {
        let store = self
            .filesystem_store(&caller)
            .ok_or_else(|| failed(UNAVAILABLE))?;
        let publication =
            selected(&self.filesystems, &caller, &request.volume).ok_or_else(|| failed(REFUSED))?;
        let platform = (request.remember && !publication.remembered)
            .then(|| {
                self.directory_platform()
                    .map_err(|_| failed(CONSENT_UNCHANGED))
            })
            .transpose()?;
        let authority = self.filesystems.clone();
        let host = self.host.clone();
        let workers = self.directory_workers.clone();
        self.platform_calls
            .start(ticket, caller.plugin.clone(), None, move || async move {
                let result = async {
                    // Nothing to change: the saved record, enabled or stopped, is left exactly as it is.
                    if request.remember == publication.remembered {
                        return Ok(());
                    }
                    if let Some(platform) = platform {
                        confirm_remember(platform.as_ref(), "Remember a shared folder", format!(
                            "Let extension {} share the folder {:?} again automatically after a restart, at the access it has now, while the folder remains the same?",
                            caller.plugin.as_str(), publication.label,
                        ))
                        .await?;
                    }
                    filesystem_work(workers, move || {
                        let live = || host.pending_caller_instance(ticket) == Some(caller.instance);
                        let current = || {
                            authority
                                .lock()
                                .publication(&caller, publication.id)
                                .is_some_and(|grant| grant.revision == publication.revision)
                        };
                        if request.remember {
                            publication.root.revalidate().map_err(|_| REFUSED)?;
                        }
                        store.update_then(
                            live,
                            |records| {
                                if !current() {
                                    return Err(REFUSED);
                                }
                                records.shares.retain(|share| share.volume != request.volume);
                                if request.remember {
                                    if records.shares.len()
                                        >= crate::selected_directory::ROOTS_PER_EXTENSION
                                    {
                                        return Err(BUSY);
                                    }
                                    records.shares.push(ShareRecord {
                                        volume: request.volume.clone(),
                                        label: publication.label.clone(),
                                        level: publication.level,
                                        enabled: true,
                                        path: LocalPath::new(publication.root.path())?,
                                        identity: publication.root.identity(),
                                    });
                                }
                                Ok(())
                            },
                            |()| {
                                let mut state = authority.lock();
                                let grant = state
                                    .roots
                                    .get_mut(&publication.id)
                                    .filter(|grant| grant.caller == caller && grant.revision == publication.revision)
                                    .ok_or(REFUSED)?;
                                grant.remembered = request.remember;
                                Ok(())
                            },
                        )
                    })
                    .await
                };
                result
                    .await
                    .map_or_else(failed, |()| Outcome::ok(json!({})))
            })
            .map_err(failed)
    }

    /// Saves, after asking the person, or drops the remembered decision of one of the caller's own live mounts of a
    /// device's volume. The live mount is not changed. Answers with the record's id, or none once dropped.
    pub(super) fn remember_mount(
        &mut self,
        ticket: u64,
        caller: Caller,
        request: RememberMount,
    ) -> Result<(), Outcome> {
        let store = self
            .filesystem_store(&caller)
            .ok_or_else(|| failed(UNAVAILABLE))?;
        let (peer, volume, label, access, location, saved, slot) = {
            let state = self.filesystems.lock();
            let mount = state
                .mounts
                .get(&request.mount)
                .filter(|mount| mount.caller == caller && mount.lease.active())
                .ok_or_else(|| failed(REFUSED))?;
            (
                mount.parent.as_ref().map(|lane| lane.peer.clone()),
                mount.volume.clone(),
                mount.label.clone(),
                mount.access,
                mount.location.clone(),
                mount.saved.clone(),
                mount
                    .details
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .slot_name(),
            )
        };
        // Only a device's volume can be resumed; a local mount has nothing to come back from.
        let (peer, volume) = peer.zip(volume).ok_or_else(|| failed(REFUSED))?;
        let platform = (request.remember && saved.is_none())
            .then(|| {
                self.directory_platform()
                    .map_err(|_| failed(CONSENT_UNCHANGED))
            })
            .transpose()?;
        let authority = self.filesystems.clone();
        let host = self.host.clone();
        let workers = self.directory_workers.clone();
        self.platform_calls
            .start(ticket, caller.plugin.clone(), None, move || async move {
                let result = async {
                    if request.remember == saved.is_some() {
                        return Ok(saved);
                    }
                    if let Some(platform) = platform {
                        confirm_remember(platform.as_ref(), "Remember a mount", format!(
                            "Let extension {} mount {:?} here again automatically after a restart, when its device is connected?\n\n{:?}\n\n{}.",
                            caller.plugin.as_str(), label, location, access_words(access),
                        ))
                        .await?;
                    }
                    filesystem_work(workers, move || {
                        let live = || host.pending_caller_instance(ticket) == Some(caller.instance);
                        let id = store.update(live, |records| {
                            records.mounts.retain(|mount| {
                                Some(&mount.id) != saved.as_ref()
                                    && (mount.peer != peer || mount.volume != volume)
                            });
                            if !request.remember {
                                return Ok(None);
                            }
                            if records.mounts.len() >= mounts::MOUNTS_PER_EXTENSION {
                                return Err(BUSY);
                            }
                            let id = random_scope();
                            records.mounts.push(MountRecord {
                                id: id.clone(),
                                peer,
                                volume,
                                label,
                                access,
                                location: LocalPath::new(&location)?,
                                slot,
                            });
                            Ok(Some(id))
                        })?;
                        if let Some(mount) = authority
                            .lock()
                            .mounts
                            .get_mut(&request.mount)
                            .filter(|mount| mount.caller == caller)
                        {
                            mount.saved = id.clone();
                        }
                        Ok(id)
                    })
                    .await
                };
                result
                    .await
                    .map_or_else(failed, |saved| Outcome::ok(json!({"saved": saved})))
            })
            .map_err(failed)
    }

    /// Shows the folder of one of the caller's own shares in the file manager, from the application's records only.
    pub(super) fn reveal_share(
        &mut self,
        ticket: u64,
        caller: Caller,
        volume: ScopeId,
    ) -> Result<(), Outcome> {
        let platform = self.directory_platform().map_err(failed)?;
        let live = {
            let mut state = self.filesystems.lock();
            state.prune();
            state
                .roots
                .values()
                .find(|grant| {
                    grant.caller == caller && grant.lease.active() && grant.volume == volume
                })
                .map(|grant| grant.root.path().to_path_buf())
        };
        // A live share is known in memory; only a remembered one is read from the records.
        let store = self.filesystem_store(&caller);
        let workers = self.directory_workers.clone();
        self.platform_calls
            .start(ticket, caller.plugin, None, move || async move {
                let path = match live {
                    Some(path) => Ok(path),
                    None => {
                        filesystem_work(workers, move || {
                            let records = store.ok_or(UNAVAILABLE)?.load()?;
                            let record = records
                                .shares
                                .into_iter()
                                .find(|share| share.volume == volume);
                            record.map(|share| share.path.path()).ok_or(REFUSED)
                        })
                        .await
                    }
                };
                match path {
                    Ok(path) => platform
                        .reveal_folder(path)
                        .await
                        .map_or_else(failed, |()| Outcome::ok(json!({}))),
                    Err(why) => failed(why),
                }
            })
            .map_err(failed)
    }

    /// Shows the folder one of the caller's own mounts appears in, live or remembered, from the application's records only.
    pub(super) fn reveal_mount(
        &mut self,
        ticket: u64,
        caller: Caller,
        request: MountReveal,
    ) -> Result<(), Outcome> {
        let platform = self.directory_platform().map_err(failed)?;
        let live = match (request.mount, &request.saved) {
            (Some(id), None) => Some(
                self.filesystems
                    .lock()
                    .mounts
                    .get(&id)
                    .filter(|mount| mount.caller == caller)
                    .map(|mount| mount.location.clone())
                    .ok_or_else(|| failed(REFUSED))?,
            ),
            (None, Some(_)) => None,
            _ => return Err(failed("Name exactly one mount or remembered mount")),
        };
        let store = self.filesystem_store(&caller);
        let workers = self.directory_workers.clone();
        let saved = request.saved;
        self.platform_calls
            .start(ticket, caller.plugin, None, move || async move {
                let path = match (live, saved) {
                    (Some(path), _) => Ok(path),
                    (None, Some(saved)) => {
                        filesystem_work(workers, move || {
                            let records = store.ok_or(UNAVAILABLE)?.load()?;
                            let record = records.mounts.into_iter().find(|mount| mount.id == saved);
                            record.map(|mount| mount.location.path()).ok_or(REFUSED)
                        })
                        .await
                    }
                    (None, None) => Err(REFUSED),
                };
                match path {
                    Ok(path) => platform
                        .reveal_folder(path)
                        .await
                        .map_or_else(failed, |()| Outcome::ok(json!({}))),
                    Err(why) => failed(why),
                }
            })
            .map_err(failed)
    }

    pub(super) fn mount_provider(
        &mut self,
        ticket: u64,
        caller: Caller,
        request: MountRequest,
    ) -> Result<(), Outcome> {
        let platform = self.directory_platform().map_err(failed)?;
        let tools = Tools::find().ok_or_else(|| failed(UNAVAILABLE))?;
        let base = self.mount_base().ok_or_else(|| failed(UNAVAILABLE))?;
        let store = self
            .filesystem_store(&caller)
            .ok_or_else(|| failed(UNAVAILABLE))?;
        let lane = match &request {
            MountRequest::Choose(request) => {
                if !peersus_api::name::text(&request.name, 100)
                    || request.remember && (request.lane.is_none() || request.volume.is_none())
                {
                    return Err(failed("Invalid mount name or remembered provider"));
                }
                request.lane
            }
            MountRequest::Resume(request) => Some(request.lane),
        };
        let parent = lane
            .map(|id| {
                self.filesystems
                    .lock()
                    .lanes
                    .get(&id)
                    .filter(|lane| lane.caller == caller && !lane.inbound && lane.lease.active())
                    .cloned()
                    .ok_or_else(|| failed(REFUSED))
            })
            .transpose()?;
        let device = parent
            .as_ref()
            .map(|lane| self.peer(&lane.peer).ok_or_else(|| failed(REFUSED)))
            .transpose()?;
        let recovery = self.filesystems.lock().mount_recovery.clone();
        let authority = self.filesystems.clone();
        let host = self.host.clone();
        let workers = self.directory_workers.clone();
        let guard = Permission::new(HOST, fs::MOUNT_PROVIDE).ok_or_else(|| failed(REFUSED))?;
        self.platform_calls.start(ticket, caller.plugin.clone(), Some(guard), move || async move {
            let approve = async {
                mounts::recover(&recovery, &base, &tools.fusermount, None).await;
                let live = || host.pending_caller_instance(ticket) == Some(caller.instance)
                    && parent.as_ref().is_none_or(|lane| lane.lease.active());
                let choice = match request {
                    MountRequest::Choose(request) => {
                        let what = device.as_ref().map_or_else(|| format!("{:?}", request.name), |device| format!("{:?} from {:?}", request.name, device.name));
                        let path = platform.choose_mount_location(caller.plugin.clone(), what.clone()).await?;
                        let slots = base.clone();
                        let location = filesystem_work(workers.clone(), move || {
                            let location = mounts::choose_location(&path)?;
                            mounts::validate_location(&location, &slots, None)?;
                            Ok(location)
                        }).await?;
                        let title = if request.access.writable() { "Mount a read-write filesystem" } else { "Mount a read-only filesystem" };
                        platform.confirm_extension_filesystem(title, format!(
                            "Allow extension {} to mount {} here?\n\n{:?}\n\n{}. Programs may run; device files and set-ID bits are refused. {}",
                            caller.plugin.as_str(), what, location, access_words(request.access), remembering(request.remember),
                        )).await?;
                        let location_copy = location.clone();
                        let (volume, label) = (request.volume.clone(), request.name.clone());
                        let slots = base.clone();
                        let peer = parent.as_ref().map(|lane| lane.peer.clone());
                        let health = host.clone();
                        let instance = caller.instance;
                        let (remembered, previous) = filesystem_work(workers.clone(), move || {
                            let live = || health.pending_caller_instance(ticket) == Some(instance);
                            if !live() { return Err(REFUSED); }
                            let previous = mounts::validate_location(&location_copy, &slots, None)?;
                            if !request.remember { return Ok((None, previous)); }
                            let (peer, volume) = peer.zip(request.volume).ok_or(REFUSED)?;
                            let location = LocalPath::new(&location_copy)?;
                            store.update(live, |records| {
                                records.mounts.retain(|mount| mount.peer != peer || mount.volume != volume);
                                if records.mounts.len() >= mounts::MOUNTS_PER_EXTENSION {
                                    return Err(BUSY);
                                }
                                let id = random_scope();
                                records.mounts.push(MountRecord {
                                    id: id.clone(), peer, volume, label: request.name,
                                    access: request.access, location, slot: None,
                                });
                                Ok(Some(id))
                            }).map(|saved| (saved, previous))
                        }).await?;
                        MountChoice { location, previous, access: request.access, remembered, volume, label }
                    }
                    MountRequest::Resume(request) => {
                        let peer = parent.as_ref().map(|lane| lane.peer.clone()).ok_or(REFUSED)?;
                        let slots = base.clone();
                        filesystem_work(workers, move || {
                            let record = store.load()?.mounts.into_iter().find(|mount| mount.id == request.saved
                                && mount.peer == peer && mount.volume == request.volume).ok_or(REFUSED)?;
                            let location = record.location.path();
                            let previous = mounts::validate_location(&location, &slots, Some(mounts::Resuming {
                                id: &record.id,
                                slot: record.slot.as_deref(),
                            }))?;
                            Ok(MountChoice {
                                location, previous, remembered: Some(record.id), access: request.access.limited_to(record.access),
                                volume: Some(record.volume), label: record.label,
                            })
                        }).await?
                    }
                };
                if !live() { return Err(REFUSED); }
                register_mount(&authority, caller, parent, choice, base, tools)
            };
            approve.await.map_or_else(failed, Outcome::ok)
        }).map_err(failed)
    }
}

async fn filesystem_work<T: Send + 'static>(
    workers: Arc<Semaphore>,
    work: impl FnOnce() -> Result<T, &'static str> + Send + 'static,
) -> Result<T, &'static str> {
    let permit = workers.try_acquire_owned().map_err(|_| BUSY)?;
    time::timeout(
        DIR_WAIT,
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            work()
        }),
    )
    .await
    .map_err(|_| "The filesystem did not answer in time")?
    .map_err(|_| REFUSED)?
}

fn access_words(access: Access) -> &'static str {
    if access.writable() {
        "Read and write"
    } else {
        "Read-only"
    }
}

fn remembering(remember: bool) -> &'static str {
    if remember {
        "Remember this approval and restore it automatically while it remains valid."
    } else {
        "Do not save this approval for a restart."
    }
}

struct Publication {
    id: u64,
    revision: u64,
    level: ShareLevel,
    root: Arc<Directory>,
    label: String,
    remembered: bool,
}

async fn approve_level(
    platform: Option<&dyn crate::platform_services::PlatformServices>,
    caller: &Caller,
    publication: &Publication,
    level: ShareLevel,
) -> Result<(), &'static str> {
    if level <= publication.level {
        return Ok(());
    }
    let access = level.access().ok_or(REFUSED)?;
    let platform = platform.ok_or(CONSENT_UNCHANGED)?;
    let title = if access.writable() {
        "Share one folder with read and write access"
    } else {
        "Share one folder read-only"
    };
    // Finish within the broker's ceiling so a timeout has the same typed result as a refusal.
    time::timeout(Duration::from_secs(110), platform.confirm_extension_filesystem(title, format!(
        "Allow extension {} to share the folder {:?} with the paired devices you allow?\n\n{}. A device can change or delete files only if you grant it write access. {}",
        caller.plugin.as_str(), publication.label, access_words(access), remembering(publication.remembered),
    )))
    .await
    .map_err(|_| CONSENT_UNCHANGED)?
    .map_err(|_| CONSENT_UNCHANGED)
}

/// The trusted question before an approval is kept for a restart; a refusal or no answer keeps nothing.
async fn confirm_remember(
    platform: &dyn crate::platform_services::PlatformServices,
    title: &'static str,
    text: String,
) -> Result<(), &'static str> {
    // Finish within the broker's ceiling so a timeout has the same typed result as a refusal.
    time::timeout(
        Duration::from_secs(110),
        platform.confirm_extension_filesystem(title, text),
    )
    .await
    .map_err(|_| CONSENT_UNCHANGED)?
    .map_err(|_| CONSENT_UNCHANGED)
}

fn selected(authority: &Authority, caller: &Caller, volume: &ScopeId) -> Option<Publication> {
    let state = authority.lock();
    state.roots.keys().find_map(|&id| {
        let grant = state
            .publication(caller, id)
            .filter(|grant| &grant.volume == volume)?;
        Some(Publication {
            id,
            revision: grant.revision,
            level: grant.level,
            root: grant.root.clone(),
            label: grant.label.clone(),
            remembered: grant.remembered,
        })
    })
}

fn live_publication(authority: &Authority, caller: &Caller, volume: &ScopeId) -> bool {
    authority.lock().roots.values().any(|grant| {
        grant.caller.plugin == caller.plugin && &grant.volume == volume && grant.lease.active()
    })
}

fn save_level(
    authority: &Authority,
    caller: &Caller,
    volume: &ScopeId,
    publication: Option<&Publication>,
    store: Option<&Store>,
    change: ShareChange,
    live: &impl Fn() -> bool,
) -> Result<(), &'static str> {
    let level = change.level();
    let withdraw = matches!(change, ShareChange::Forget);
    let stop = matches!(change, ShareChange::Stop);
    let apply = |()| {
        if !live() {
            return Err(REFUSED);
        }
        if let Some(publication) = publication {
            authority
                .lock()
                .change_level(
                    caller,
                    publication.id,
                    publication.revision,
                    level,
                    withdraw || stop && !publication.remembered,
                )
                .ok_or(REFUSED)?;
        }
        Ok(())
    };
    if publication.is_some_and(|publication| !publication.remembered) {
        return apply(());
    }
    let store = store.ok_or(REFUSED)?;
    store.update_then(
        live,
        |records| {
            let still_current = if let Some(publication) = publication {
                authority
                    .lock()
                    .publication(caller, publication.id)
                    .is_some_and(|grant| grant.revision == publication.revision)
            } else {
                !live_publication(authority, caller, volume)
            };
            if !still_current {
                return Err(REFUSED);
            }
            let index = records
                .shares
                .iter()
                .position(|share| &share.volume == volume)
                .ok_or(REFUSED)?;
            if withdraw {
                records.shares.remove(index);
            } else {
                let record = &mut records.shares[index];
                record.level = level;
                record.enabled = !stop;
            }
            Ok(())
        },
        apply,
    )
}

fn publications(authority: &Authority, caller: &Caller, records: Records) -> Vec<LocalShare> {
    let mut shares: BTreeMap<_, _> = records
        .shares
        .into_iter()
        .map(|record| {
            let level = record.level();
            (
                record.volume.clone(),
                LocalShare {
                    volume: record.volume,
                    directory: None,
                    label: record.label,
                    location: Some(record.path.path().to_string_lossy().into_owned()),
                    remembered: true,
                    level,
                    state: ShareState::Unavailable,
                    draining: fs::ShareDrain::default(),
                },
            )
        })
        .collect();
    let mut state = authority.lock();
    state.prune();
    for (&id, grant) in &state.roots {
        if grant.caller == *caller && grant.lease.active() {
            shares.insert(grant.volume.clone(), grant.view(id, state.share_drain(id)));
        }
    }
    shares.into_values().collect()
}

fn activate(
    authority: &Authority,
    caller: Caller,
    root: Directory,
    share: &ShareRecord,
    store: Option<Store>,
    remembered: bool,
    notifications: Arc<Notifications>,
) -> Result<LocalShare, &'static str> {
    use peersus_api::notification::{Button, Notification};
    use peersus_core::model::NotificationSource::App;
    let lease = Lease::new();
    let volume = share.volume.clone();
    let grant = Grant {
        caller: caller.clone(),
        lease: lease.clone(),
        root: Arc::new(root),
        volume: volume.clone(),
        label: share.label.clone(),
        level: share.level(),
        revision: 0,
        forgotten: false,
        remembered,
    };
    let id = publish_root(authority, grant)?;
    let view = authority
        .lock()
        .publication(&caller, id)
        .map(|grant| grant.view(id, fs::ShareDrain::default()))
        .ok_or(REFUSED)?;
    let mut notice = Notification::passing(format!(
        "Folder {:?} selected by {}",
        share.label,
        caller.plugin.as_str()
    ));
    notice.buttons.push(Button {
        id: "revoke".into(),
        label: "Stop sharing".into(),
    });
    let Ok(posted) = notifications.post(App, notice) else {
        return Ok(view);
    };
    let authority = authority.clone();
    tokio::spawn(async move {
        tokio::select! {
            _ = lease.ended() => {},
            answer = posted.answer => {
                if matches!(&answer, Ok(peersus_api::notification::Answer::Pressed(id)) if id == "revoke") {
                    let result = tokio::task::spawn_blocking(move || {
                        let publication = selected(&authority, &caller, &volume).filter(|publication| publication.id == id).ok_or(REFUSED)?;
                        save_level(&authority, &caller, &volume, Some(&publication),
                            store.as_ref(), ShareChange::Stop, &|| lease.active())
                    }).await;
                    if !matches!(result, Ok(Ok(()))) {
                        tracing::warn!("Could not stop the selected publication");
                    }
                }
            }
        }
        notifications.withdraw(&App, posted.id);
    });
    Ok(view)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn narrowing_needs_no_dialog_but_raising_does_and_a_stale_approval_does_not_apply() {
        let authority = Authority::default();
        let caller = Caller {
            plugin: PluginId::new("source").unwrap(),
            instance: 1,
        };
        let path = tempfile::tempdir().unwrap();
        let volume = random_scope();
        let id = publish_root(
            &authority,
            Grant {
                caller: caller.clone(),
                lease: Lease::new(),
                root: Arc::new(Directory::select(path.path().into()).unwrap()),
                volume: volume.clone(),
                label: "Selected".into(),
                level: ShareLevel::ReadOnly,
                revision: 0,
                forgotten: false,
                remembered: false,
            },
        )
        .unwrap();
        let publication = selected(&authority, &caller, &volume).unwrap();
        assert_eq!(
            approve_level(None, &caller, &publication, ShareLevel::ReadWrite).await,
            Err(CONSENT_UNCHANGED)
        );
        assert_eq!(
            authority.lock().publication(&caller, id).unwrap().level,
            ShareLevel::ReadOnly
        );

        assert_eq!(
            approve_level(None, &caller, &publication, ShareLevel::Off).await,
            Ok(())
        );
        save_level(
            &authority,
            &caller,
            &volume,
            Some(&publication),
            None,
            ShareChange::Set(ShareLevel::Off),
            &|| true,
        )
        .unwrap();
        assert!(
            save_level(
                &authority,
                &caller,
                &volume,
                Some(&publication),
                None,
                ShareChange::Set(ShareLevel::ReadWrite),
                &|| true
            )
            .is_err()
        );
        assert_eq!(
            authority.lock().publication(&caller, id).unwrap().level,
            ShareLevel::Off
        );
    }
}
