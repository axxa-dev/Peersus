use super::*;
use crate::{
    filesystem::{Authority, DirectoryBinding, Grant, Mount, device_access},
    mounts::{self, BUSY, Tools},
    selected_directory::{DirectoryAccess, Reader},
};
use peersus_api::filesystem::{
    Access, ConnectionPath, DirectoryBind, DirectoryMessage, Fault, MAX_HEADER, OPERATION_SECONDS,
    Request, Sequence, ShareLevel, ShareLevelRequest,
};
use peersus_plugin::frame;
use std::{io, path::PathBuf, sync::Mutex};
use tokio::{
    io::{AsyncReadExt, AsyncWrite, AsyncWriteExt},
    sync::Semaphore,
    time,
};

mod saved;
use saved::{MountChoice, MountRequest, ShareChange, ShareRequest};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MountArg {
    mount: u64,
}

const DIR_WAIT: Duration = Duration::from_secs(OPERATION_SECONDS - 1);
// Leave independent worker capacity for directory metadata and new user selections.
static BULK_OPERATIONS: Semaphore = Semaphore::const_new(4);
const DIRECTORY_PERIOD: Duration = Duration::from_millis(2);

impl Runtime {
    pub(super) fn platform_filesystem_call(
        &mut self,
        ticket: u64,
        caller: Caller,
        service: &str,
        method: &str,
        args: &Value,
    ) -> Result<Option<Value>, Outcome> {
        let answer = match (service, method) {
            (fs::DIRECTORIES, "available") if empty(args) => {
                json!({"supported": self.directory_platform().is_ok()})
            }
            (fs::DIRECTORIES, "choose") => {
                self.choose_directory(
                    ticket,
                    caller,
                    parse::<ShareRequest>(args).map_err(failed)?,
                )?;
                return Ok(None);
            }
            (fs::DIRECTORIES, "list") => {
                self.list_publications(ticket, caller, parse(args).map_err(failed)?)?;
                return Ok(None);
            }
            (fs::DIRECTORIES, "offered") => {
                let request: LaneArg = parse(args).map_err(failed)?;
                let state = self.filesystems.lock();
                let lane = state
                    .inbound_directory_lane(&caller, request.lane)
                    .ok_or_else(|| failed(REFUSED))?;
                let granted = self.directory_access(&caller.plugin, &lane.peer);
                let directories: Vec<_> = state
                    .roots
                    .keys()
                    .filter_map(|&id| {
                        state.directory_offer(&caller, id, granted).map(|access| {
                            fs::DirectoryOffer {
                                directory: id,
                                access,
                            }
                        })
                    })
                    .collect();
                json!({"directories": directories})
            }
            (fs::DIRECTORIES, "bind") => self
                .bind_directory(caller, parse(args).map_err(failed)?)
                .map_err(failed)?,
            (fs::DIRECTORIES, fs::SET_LEVEL) => {
                let request: ShareLevelRequest = parse(args).map_err(failed)?;
                self.change_publication(
                    ticket,
                    caller,
                    request.volume,
                    ShareChange::Set(request.level),
                )?;
                return Ok(None);
            }
            (fs::DIRECTORIES, fs::STOP_NOW) => {
                let request: saved::ShareId = parse(args).map_err(failed)?;
                let state = self.filesystems.lock();
                let directory = state
                    .roots
                    .iter()
                    .find_map(|(&id, grant)| {
                        (grant.caller == caller
                            && grant.volume == request.volume
                            && grant.lease.active())
                        .then_some(id)
                    })
                    .ok_or_else(|| failed(REFUSED))?;
                for binding in state.directory_lanes(directory) {
                    binding.access.stop_now();
                }
                json!({})
            }
            (fs::DIRECTORIES, "revoke" | "forget") => {
                let change = match method {
                    "revoke" => ShareChange::Stop,
                    _ => ShareChange::Forget,
                };
                let request: saved::ShareId = parse(args).map_err(failed)?;
                self.change_publication(ticket, caller, request.volume, change)?;
                return Ok(None);
            }
            (fs::DIRECTORIES, fs::REMEMBER) => {
                self.remember_share(ticket, caller, parse(args).map_err(failed)?)?;
                return Ok(None);
            }
            (fs::MOUNTS, fs::REMEMBER) => {
                self.remember_mount(ticket, caller, parse(args).map_err(failed)?)?;
                return Ok(None);
            }
            (fs::DIRECTORIES, fs::REVEAL) => {
                let request: saved::ShareId = parse(args).map_err(failed)?;
                self.reveal_share(ticket, caller, request.volume)?;
                return Ok(None);
            }
            (fs::MOUNTS, "available") if empty(args) => {
                json!({"supported": self.directory_platform().is_ok() && self.packages.is_some() && Tools::find().is_some()})
            }
            (fs::MOUNTS, "start" | "resume") => {
                let request = if method == "start" {
                    MountRequest::Choose(parse(args).map_err(failed)?)
                } else {
                    MountRequest::Resume(parse(args).map_err(failed)?)
                };
                self.mount_provider(ticket, caller, request)?;
                return Ok(None);
            }
            (fs::MOUNTS, "saved") if empty(args) => {
                self.saved_mounts(ticket, caller)?;
                return Ok(None);
            }
            (fs::MOUNTS, "forget") => {
                self.forget_mount(ticket, caller, parse(args).map_err(failed)?)?;
                return Ok(None);
            }
            (fs::MOUNTS, "state") => {
                let request: MountArg = parse(args).map_err(failed)?;
                let state = self.filesystems.lock();
                let mount = state
                    .mounts
                    .get(&request.mount)
                    .filter(|mount| mount.caller == caller)
                    .ok_or_else(|| failed(REFUSED))?;
                let path = mount
                    .parent
                    .as_ref()
                    .map_or(ConnectionPath::Unknown, |lane| self.lane_path(lane));
                json!(mount.status(path))
            }
            (fs::MOUNTS, fs::REVEAL) => {
                self.reveal_mount(ticket, caller, parse(args).map_err(failed)?)?;
                return Ok(None);
            }
            (fs::MOUNTS, "unmount") => {
                let request: MountArg = parse(args).map_err(failed)?;
                self.unmount_provider(ticket, caller, request.mount)
                    .map_err(failed)?;
                return Ok(None);
            }
            _ => return Err(failed(REFUSED)),
        };
        Ok(Some(answer))
    }

    fn directory_platform(
        &self,
    ) -> Result<Arc<dyn crate::platform_services::PlatformServices>, &'static str> {
        self.platform_services
            .as_ref()
            .filter(|platform| platform.filesystem_dialogs())
            .cloned()
            .ok_or(UNAVAILABLE)
    }

    fn directory_access(&self, plugin: &PluginId, peer: &PeerId) -> Option<Access> {
        let device = self.peer(peer)?;
        device_access(device.grants.get(plugin))
    }

    fn bind_directory(
        &mut self,
        caller: Caller,
        request: DirectoryBind,
    ) -> Result<Value, &'static str> {
        let mut state = self.filesystems.lock();
        let lane = state
            .inbound_directory_lane(&caller, request.lane)
            .filter(|lane| lane.directory.is_none())
            .cloned()
            .ok_or(REFUSED)?;
        let granted = self.directory_access(&caller.plugin, &lane.peer);
        let access = state
            .directory_offer(&caller, request.directory, granted)
            .ok_or(REFUSED)?;
        let grant = state
            .publication(&caller, request.directory)
            .ok_or(REFUSED)?;
        let policy = DirectoryAccess::new(grant.level, granted, access);
        let directory = grant.root.clone();
        let root = grant.lease.clone();
        let epoch = rand::random::<u64>();
        if epoch == 0 {
            return Err(REFUSED);
        }
        let (claim, local) = state.claim(&caller, &lane.lease).ok_or(BUSY)?;
        let current = state.lanes.get_mut(&request.lane).ok_or(REFUSED)?;
        current.directory = Some(DirectoryBinding {
            directory: request.directory,
            access: policy.clone(),
        });
        let workers = self.directory_workers.clone();
        self.filesystem_jobs.spawn(async move {
            let _fence = Fence::new(lane.lease.clone());
            let serve = async {
                let Ok(Ok(stream)) = time::timeout(CLAIM_WAIT, local).await else {
                    return;
                };
                let _ = directory_requests(
                    stream,
                    epoch,
                    Reader::with_binding(directory, policy.clone()),
                    policy,
                    workers,
                    &lane.lease,
                    &root,
                )
                .await;
            };
            tokio::select! {
                biased;
                _ = lane.lease.ended() => {},
                _ = root.ended() => lane.lease.end(End::Revoked),
                _ = serve => {},
            }
        });
        Ok(json!({"epoch": epoch, "claim": claim, "access": access}))
    }

    fn unmount_provider(
        &mut self,
        ticket: u64,
        caller: Caller,
        id: u64,
    ) -> Result<(), &'static str> {
        let (lease, details) = {
            let state = self.filesystems.lock();
            let mount = state
                .mounts
                .get(&id)
                .filter(|mount| mount.caller == caller)
                .ok_or(REFUSED)?;
            (mount.lease.clone(), mount.details.clone())
        };
        let fusermount = Tools::find().ok_or(UNAVAILABLE)?.fusermount;
        self.platform_calls
            .start(ticket, caller.plugin, None, move || async move {
                mounts::unmount(lease, details, fusermount)
                    .await
                    .map_or_else(failed, |()| Outcome::ok(json!({})))
            })
    }

    fn lane_path(&self, lane: &Lane) -> ConnectionPath {
        if self
            .peer(&lane.peer)
            .and_then(|peer| seen_by(&peer, &lane.caller.plugin).map(|_| ()))
            .is_none()
        {
            return ConnectionPath::Unknown;
        }
        let Some(connection) = self
            .network
            .connection(&lane.peer)
            .filter(|connection| connection.stable_id() == lane.connection)
        else {
            return ConnectionPath::Unknown;
        };
        let paths = connection.paths();
        let Some(path) = paths.iter().find(|path| path.is_selected()) else {
            return ConnectionPath::Unknown;
        };
        if path.is_ip() {
            ConnectionPath::Direct
        } else if path.is_relay() {
            ConnectionPath::Relay
        } else {
            ConnectionPath::Unknown
        }
    }
}

fn publish_root(authority: &Authority, grant: Grant) -> Result<u64, &'static str> {
    let mut state = authority.lock();
    state.prune();
    if state
        .roots
        .values()
        .any(|root| root.caller == grant.caller && root.volume == grant.volume)
    {
        return Err(REFUSED);
    }
    if state.roots.len() >= crate::selected_directory::MAX_ROOTS
        || state
            .roots
            .values()
            .filter(|root| root.caller.plugin == grant.caller.plugin)
            .count()
            >= crate::selected_directory::ROOTS_PER_EXTENSION
    {
        return Err(BUSY);
    }
    let id = rand::random::<u64>();
    if id == 0 || state.roots.contains_key(&id) {
        return Err(REFUSED);
    }
    state.roots.insert(id, grant);
    Ok(id)
}

async fn directory_requests(
    stream: peersus_plugin::transport::Stream,
    epoch: u64,
    reader: Reader,
    policy: DirectoryAccess,
    workers: Arc<Semaphore>,
    lane: &Lease,
    root: &Lease,
) -> io::Result<()> {
    if !lane.active() || !root.active() {
        return Err(io::ErrorKind::NotConnected.into());
    }
    let (mut input, mut output) = tokio::io::split(stream);
    time::timeout(DIR_WAIT, output.write_all(&[fs::ATTACHED])).await??;
    let mut sequence = Sequence::new(epoch);
    let mut pace = time::interval(DIRECTORY_PERIOD);
    pace.set_missed_tick_behavior(time::MissedTickBehavior::Skip);
    let mut updates = policy.subscribe();
    let mut sent = None;
    let mut reader = Some(reader);
    loop {
        let (request, data) = {
            // Policy notices and the idle bound must not cancel a partially read frame.
            let incoming = async {
                let request: Request = frame::read(&mut input, MAX_HEADER).await?;
                if !sequence.admit(&request) {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                let mut data = vec![0; request.data_len()];
                time::timeout(DIR_WAIT, input.read_exact(&mut data)).await??;
                Ok::<_, io::Error>((request, data))
            };
            tokio::pin!(incoming);
            loop {
                let (status, deadline, retired) = updates.borrow_and_update().snapshot();
                if retired {
                    // This binding can no longer reach a directory. Keep only the bounded
                    // denial responder for its already attached kernel mount.
                    reader = None;
                }
                if sent != Some(status) {
                    send_directory(&mut output, DirectoryMessage::Status { status }, &[]).await?;
                    sent = Some(status);
                }
                tokio::select! {
                    biased;
                    _ = updates.changed() => {},
                    _ = drain_deadline(deadline) => policy.expire(time::Instant::now()),
                    result = &mut incoming => break result?,
                }
            }
        };
        pace.tick().await;
        let (answer, bytes) = if let Err(fault) = policy.check(&request.op) {
            (fs::Answer::Error { fault }, Vec::new())
        } else if let Some(directory) = reader.take() {
            let op = request.op.clone();
            let root_live = root.clone();
            let lane_live = lane.clone();
            let worker = workers.clone().try_acquire_owned();
            let bulk = match op {
                fs::Op::Read { .. } | fs::Op::Write { .. } => {
                    BULK_OPERATIONS.try_acquire().map(Some)
                }
                _ => Ok(None),
            };
            if let (Ok(worker), Ok(bulk)) = (worker, bulk) {
                let (returned, result) = time::timeout(
                    DIR_WAIT,
                    tokio::task::spawn_blocking(move || {
                        let _permits = (worker, bulk);
                        let mut directory = directory;
                        let result = directory
                            .execute(op, &data, &|| root_live.active() && lane_live.active());
                        if directory.scope_lost() {
                            root_live.end(End::Revoked);
                        }
                        (directory, result)
                    }),
                )
                .await??;
                reader = Some(returned);
                result
            } else {
                reader = Some(directory);
                (fs::Answer::Error { fault: Fault::Busy }, Vec::new())
            }
        } else {
            (
                fs::Answer::Error {
                    fault: Fault::Access,
                },
                Vec::new(),
            )
        };
        let response = request.reply(answer);
        if !lane.active()
            || !root.active()
            || !response.matches(&request)
            || response.data_len() != bytes.len()
        {
            return Err(io::ErrorKind::NotConnected.into());
        }
        send_directory(&mut output, DirectoryMessage::Result { response }, &bytes).await?;
    }
}

async fn drain_deadline(deadline: Option<time::Instant>) {
    match deadline {
        Some(deadline) => time::sleep_until(deadline).await,
        None => std::future::pending().await,
    }
}

async fn send_directory(
    output: &mut (impl AsyncWrite + Unpin),
    message: DirectoryMessage,
    bytes: &[u8],
) -> io::Result<()> {
    time::timeout(DIR_WAIT, async {
        frame::write(output, &message, MAX_HEADER).await?;
        output.write_all(bytes).await
    })
    .await?
}

fn register_mount(
    authority: &Authority,
    caller: Caller,
    parent: Option<Lane>,
    choice: MountChoice,
    base: PathBuf,
    tools: Tools,
) -> Result<Value, &'static str> {
    let MountChoice {
        location,
        previous,
        remembered,
        access,
        volume,
        label,
    } = choice;
    let mut state = authority.lock();
    state.prune();
    state.mounts.retain(|_, mount| {
        let status = mount.status(ConnectionPath::Unknown);
        !mount.worker.is_finished()
            || status.location.is_some() && status.state != fs::MountState::Unmounted
    });
    let replaces = previous.as_ref().and_then(|_| {
        state.mounts.iter().find_map(|(&id, mount)| {
            (mount.caller == caller
                && mount.location == location
                && !mount.lease.active()
                && mount.worker.is_finished())
            .then_some(id)
        })
    });
    // Keep an ended mount addressable through a failed reservation or attach.
    // The new lease nevertheless reserves the location against concurrent starts.
    let held = || state.mounts.iter().filter(|(id, _)| Some(**id) != replaces);
    if parent.as_ref().is_some_and(|lane| !lane.lease.active()) {
        return Err(REFUSED);
    }
    if state.mounts.len() - usize::from(replaces.is_some()) >= mounts::MAX_MOUNTS
        || held()
            .filter(|(_, mount)| mount.caller.plugin == caller.plugin)
            .count()
            >= mounts::MOUNTS_PER_EXTENSION
        || held().any(|(_, mount)| mount.location == location)
    {
        peersus_diagnostics::dev_trace!(
            stage = "mount-admission",
            location_held = held().any(|(_, mount)| mount.location == location),
            unpublished_worker_holds_location = held().any(|(_, mount)| {
                mount.location == location
                    && !mount.worker.is_finished()
                    && mount.status(ConnectionPath::Unknown).location.is_none()
            }),
            "Mount reservation refused"
        );
        return Err(BUSY);
    }
    let lease = Lease::new();
    let (id, provider) = state.claim(&caller, &lease).ok_or(BUSY)?;
    if state.mounts.contains_key(&id) {
        return Err(REFUSED);
    }
    let details = Arc::new(Mutex::new(mounts::Details::default()));
    let retired = replaces.map(|previous| (authority.clone(), previous));
    let worker = tokio::spawn(mounts::run(
        mounts::Start {
            tools,
            base,
            location: location.clone(),
            previous,
            remembered: remembered.clone(),
            epoch: id,
            access,
            lease: lease.clone(),
            parent: parent.as_ref().map(|lane| lane.lease.clone()),
            details: details.clone(),
            provider,
        },
        move || {
            if let Some((authority, previous)) = retired {
                let mut state = authority.lock();
                if let Some(new) = state.mounts.get(&id)
                    && state.mounts.get(&previous).is_some_and(|old| {
                        old.caller == new.caller
                            && old.location == new.location
                            && !old.lease.active()
                            && old.worker.is_finished()
                    })
                {
                    state.mounts.remove(&previous);
                }
            }
        },
    ));
    state.mounts.insert(
        id,
        Mount {
            caller,
            location,
            parent,
            access,
            volume,
            label,
            saved: remembered.clone(),
            lease,
            forgotten: false,
            details,
            worker,
        },
    );
    Ok(json!(fs::MountStart {
        mount: id,
        epoch: id,
        claim: id,
        saved: remembered,
        access,
        replaces
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::runtime::tests::{loopback_runtime, peer_granted, plugin_importing};
    use fs::{Answer, DirectoryStatus, Name, Op, OpenMode, ROOT};
    use tokio::net::UnixStream;

    #[test]
    fn a_folder_ceiling_and_exact_device_grants_must_both_allow_access() {
        let read = Permission::new(HOST, fs::DIRECTORY_READ).unwrap();
        let write = Permission::new(HOST, fs::DIRECTORY_WRITE).unwrap();
        for (permissions, offered) in [
            (vec![], [None, None, None]),
            (vec![write.clone()], [None, None, None]),
            (
                vec![read.clone()],
                [None, Some(Access::ReadOnly), Some(Access::ReadOnly)],
            ),
            (
                vec![read, write],
                [None, Some(Access::ReadOnly), Some(Access::ReadWrite)],
            ),
        ] {
            let grants = Grants::new(permissions).unwrap();
            let actual = [ShareLevel::Off, ShareLevel::ReadOnly, ShareLevel::ReadWrite]
                .map(|level| level.effective(device_access(Some(&grants))));
            assert_eq!(actual, offered);
        }
    }

    fn lane(owner: &Runtime, caller: &Caller, peer: &PeerId) -> u64 {
        owner
            .filesystems
            .lane(Lane {
                caller: caller.clone(),
                peer: peer.clone(),
                connection: 1,
                inbound: true,
                guard: None,
                lease: Lease::new(),
                directory: None,
            })
            .unwrap()
            .0
    }

    fn ask(
        owner: &mut Runtime,
        caller: &Caller,
        method: &str,
        args: Value,
    ) -> Result<Value, Outcome> {
        owner
            .platform_filesystem_call(1, caller.clone(), fs::DIRECTORIES, method, &args)
            .map(|value| value.unwrap_or_default())
    }

    struct Bound {
        stream: UnixStream,
        epoch: u64,
        id: u64,
        status: DirectoryStatus,
    }

    impl Bound {
        async fn attach(
            owner: &mut Runtime,
            caller: &Caller,
            lane: u64,
            directory: u64,
            access: Access,
        ) -> Self {
            let bind = ask(
                owner,
                caller,
                "bind",
                json!({"directory":directory,"lane":lane}),
            )
            .unwrap();
            assert_eq!(parse::<Access>(&bind["access"]).unwrap(), access);
            let (mut stream, server) = UnixStream::pair().unwrap();
            owner.filesystems.accept(
                &caller.plugin,
                caller.instance,
                bind["claim"].as_u64().unwrap(),
                server,
            );
            assert_eq!(
                time::timeout(DIR_WAIT, stream.read_u8())
                    .await
                    .unwrap()
                    .unwrap(),
                fs::ATTACHED
            );
            let DirectoryMessage::Status { status } =
                frame::read(&mut stream, MAX_HEADER).await.unwrap()
            else {
                panic!("missing initial access")
            };
            assert_eq!(status.access, Some(access));
            Self {
                stream,
                epoch: bind["epoch"].as_u64().unwrap(),
                id: 0,
                status,
            }
        }

        async fn start(&mut self, op: Op) -> Request {
            self.id += 1;
            let request = Request {
                id: self.id,
                epoch: self.epoch,
                op,
            };
            frame::write(&mut self.stream, &request, MAX_HEADER)
                .await
                .unwrap();
            request
        }

        async fn finish(&mut self, request: &Request) -> (Answer, Vec<u8>) {
            loop {
                match time::timeout(DIR_WAIT, frame::read(&mut self.stream, MAX_HEADER))
                    .await
                    .unwrap()
                    .unwrap()
                {
                    DirectoryMessage::Status { status } => self.status = status,
                    DirectoryMessage::Result { response } => {
                        assert!(response.matches(request));
                        let mut bytes = vec![0; response.data_len()];
                        self.stream.read_exact(&mut bytes).await.unwrap();
                        return (response.answer, bytes);
                    }
                }
            }
        }

        async fn call(&mut self, op: Op, bytes: &[u8]) -> (Answer, Vec<u8>) {
            let request = self.start(op).await;
            self.stream.write_all(bytes).await.unwrap();
            self.finish(&request).await
        }

        async fn file(&mut self, mode: OpenMode) -> (u64, u64) {
            let lookup = Op::Lookup {
                parent: ROOT,
                name: name(b"source"),
            };
            let Answer::Attributes { attr } = self.call(lookup, &[]).await.0 else {
                panic!("lookup must work")
            };
            let open = Op::Open {
                inode: attr.inode,
                mode,
                append: false,
            };
            let Answer::Opened { handle } = self.call(open, &[]).await.0 else {
                panic!("file must open in the granted mode")
            };
            (attr.inode, handle)
        }
    }

    fn name(bytes: &[u8]) -> Name {
        Name::new(bytes.to_vec()).unwrap()
    }

    fn create() -> Op {
        Op::Create {
            parent: ROOT,
            name: name(b"new"),
            mode: OpenMode::Write,
            append: false,
            executable: false,
        }
    }

    fn grant(owner: &mut Runtime, caller: &Caller, peer: &PeerId, names: &[&str]) {
        owner
            .set_grants(
                caller.plugin.clone(),
                Some(peer.clone()),
                Grants::new(
                    names
                        .iter()
                        .map(|name| Permission::new(HOST, *name).unwrap()),
                )
                .unwrap(),
            )
            .unwrap();
    }

    #[tokio::test]
    async fn forged_guest_cannot_expand_a_directory_offer_or_its_operations() {
        let temp = tempfile::tempdir().unwrap();
        let address = iroh::EndpointAddr::new(iroh::SecretKey::generate().public());
        let peer = PeerId(address.id.to_string());
        let device = peersus_net::peers::Remembered {
            peer: peer_granted(&peer.0, &[]),
            address,
            typed: None,
        };
        let config = json!({"version":2,"peers":{(peer.0.clone()):device}});
        std::fs::write(
            temp.path().join("peers.json"),
            serde_json::to_vec(&config).unwrap(),
        )
        .unwrap();
        let fixture = temp.path().join("selected");
        std::fs::create_dir(&fixture).unwrap();
        std::fs::write(fixture.join("source"), b"original").unwrap();
        let mut registry = Registry::default();
        for plugin in ["source", "other"] {
            registry
                .register(plugin_importing(
                    plugin,
                    HOST,
                    fs::DIRECTORIES,
                    1,
                    &["offered", "bind", "set-level"],
                ))
                .unwrap();
        }
        let (mut owner, _) = loopback_runtime(temp.path(), registry).await;
        let caller = Caller {
            plugin: PluginId::new("source").unwrap(),
            instance: 1,
        };
        let other = Caller {
            plugin: PluginId::new("other").unwrap(),
            instance: 1,
        };
        let volume = crate::extension_data::random_scope();
        let directory = publish_root(
            &owner.filesystems,
            Grant {
                caller: caller.clone(),
                lease: Lease::new(),
                volume: volume.clone(),
                label: "Selected".into(),
                level: ShareLevel::ReadWrite,
                remembered: false,
                revision: 0,
                forgotten: false,
                root: Arc::new(
                    crate::selected_directory::Directory::select(fixture.clone()).unwrap(),
                ),
            },
        )
        .unwrap();
        let off = crate::extension_data::random_scope();
        publish_root(
            &owner.filesystems,
            Grant {
                caller: caller.clone(),
                lease: Lease::new(),
                volume: off.clone(),
                label: "Off".into(),
                level: ShareLevel::Off,
                remembered: false,
                revision: 0,
                forgotten: false,
                root: Arc::new(
                    crate::selected_directory::Directory::select(fixture.clone()).unwrap(),
                ),
            },
        )
        .unwrap();
        grant(&mut owner, &caller, &peer, &[fs::DIRECTORY_READ]);
        grant(
            &mut owner,
            &other,
            &peer,
            &[fs::DIRECTORY_READ, fs::DIRECTORY_WRITE],
        );
        let incoming = lane(&owner, &caller, &peer);
        let offers = ask(&mut owner, &caller, "offered", json!({"lane":incoming})).unwrap();
        assert_eq!(
            parse::<Vec<fs::DirectoryOffer>>(&offers["directories"]).unwrap(),
            [fs::DirectoryOffer {
                directory,
                access: Access::ReadOnly
            }]
        );
        for args in [
            json!({"directory":directory,"lane":incoming,"access":"read-write"}),
            json!({"directory":directory,"lane":incoming,"device":"other-device"}),
        ] {
            assert!(ask(&mut owner, &caller, "bind", args).is_err());
        }
        let mut reader =
            Bound::attach(&mut owner, &caller, incoming, directory, Access::ReadOnly).await;
        let (inode, handle) = reader.file(OpenMode::Read).await;
        let write = Op::Write {
            inode,
            handle,
            offset: 0,
            size: 2,
        };
        for (op, bytes) in [
            (write, &b"no"[..]),
            (create(), &[]),
            (
                Op::Rename {
                    parent: ROOT,
                    name: name(b"source"),
                    new_parent: ROOT,
                    new_name: name(b"renamed"),
                    replace: false,
                },
                &[],
            ),
            (
                Op::Setattr {
                    inode,
                    handle: Some(handle),
                    size: Some(0),
                    modified: None,
                    accessed: None,
                },
                &[],
            ),
        ] {
            assert_eq!(
                reader.call(op, bytes).await.0,
                Answer::Error {
                    fault: Fault::ReadOnly
                }
            );
        }
        let read = Op::Read {
            inode,
            handle,
            offset: 0,
            size: 8,
        };
        assert_eq!(reader.call(read, &[]).await.1, b"original");
        assert_eq!(std::fs::read(fixture.join("source")).unwrap(), b"original");
        assert_eq!(std::fs::read_dir(&fixture).unwrap().count(), 1);
        drop(reader);
        for forged in [
            other,
            Caller {
                instance: 2,
                ..caller.clone()
            },
        ] {
            let incoming = lane(&owner, &forged, &peer);
            assert!(
                ask(
                    &mut owner,
                    &forged,
                    "bind",
                    json!({"directory":directory,"lane":incoming})
                )
                .is_err()
            );
            assert!(
                ask(
                    &mut owner,
                    &forged,
                    "set-level",
                    json!({"volume":volume,"level":"off"})
                )
                .is_err()
            );
            owner.filesystems.lock().lanes[&incoming]
                .lease
                .end(End::Closed);
        }
        for flag in [
            json!({"volume":off,"level":"read-write","confirmed":true}),
            json!({"volume":off,"level":"read-write"}),
        ] {
            assert!(ask(&mut owner, &caller, "set-level", flag).is_err());
            let off = owner
                .filesystems
                .lock()
                .roots
                .values()
                .find(|grant| grant.volume == off)
                .unwrap()
                .level;
            assert_eq!(off, ShareLevel::Off);
        }

        grant(&mut owner, &caller, &peer, &[fs::DIRECTORY_WRITE]);
        let incoming = lane(&owner, &caller, &peer);
        assert_eq!(
            ask(&mut owner, &caller, "offered", json!({"lane":incoming})).unwrap()["directories"],
            json!([])
        );
        assert!(
            ask(
                &mut owner,
                &caller,
                "bind",
                json!({"directory":directory,"lane":incoming})
            )
            .is_err()
        );
        grant(
            &mut owner,
            &caller,
            &peer,
            &[fs::DIRECTORY_READ, fs::DIRECTORY_WRITE],
        );
        let mut writer =
            Bound::attach(&mut owner, &caller, incoming, directory, Access::ReadWrite).await;
        let (inode, handle) = writer.file(OpenMode::Write).await;
        let request = writer
            .start(Op::Write {
                inode,
                handle,
                offset: 0,
                size: 8,
            })
            .await;
        writer.stream.write_all(b"new ").await.unwrap();
        grant(&mut owner, &caller, &peer, &[fs::DIRECTORY_READ]);
        writer.stream.write_all(b"data").await.unwrap();
        assert_eq!(writer.finish(&request).await.0, Answer::Written { len: 8 });
        assert_eq!(
            writer.call(create(), &[]).await.0,
            Answer::Error {
                fault: Fault::ReadOnly
            }
        );
        assert_eq!(
            writer.call(Op::Release { inode, handle }, &[]).await.0,
            Answer::Released
        );
        let (inode, handle) = writer.file(OpenMode::Read).await;
        assert_eq!(writer.status.draining, 0);
        assert_eq!(
            writer
                .call(
                    Op::Read {
                        inode,
                        handle,
                        size: 8,
                        offset: 0
                    },
                    &[]
                )
                .await
                .1,
            b"new data"
        );
        assert_eq!(std::fs::read(fixture.join("source")).unwrap(), b"new data");
    }

    #[tokio::test]
    async fn only_the_same_caller_can_reserve_replacement_of_a_registered_mount() {
        let scratch = tempfile::tempdir().unwrap();
        let location = scratch.path().join("chosen");
        let owner = Caller {
            plugin: PluginId::new("source").unwrap(),
            instance: 5,
        };
        let previous = 7;
        let authority = Authority::default();
        let lease = Lease::new();
        lease.end(End::Disconnected);
        let mut worker = tokio::spawn(async {});
        (&mut worker).await.unwrap();
        let mut details = mounts::Details::default();
        details.running = true;
        authority.lock().mounts.insert(
            previous,
            Mount {
                caller: owner.clone(),
                location: location.clone(),
                parent: None,
                access: Access::ReadWrite,
                volume: None,
                label: String::new(),
                saved: None,
                lease,
                forgotten: false,
                details: Arc::new(Mutex::new(details)),
                worker,
            },
        );
        let start = |caller| {
            register_mount(
                &authority,
                caller,
                None,
                MountChoice {
                    location: location.clone(),
                    previous: Some(scratch.path().join("old-slot")),
                    remembered: None,
                    access: Access::ReadWrite,
                    volume: None,
                    label: String::new(),
                },
                scratch.path().into(),
                Tools {
                    helper: scratch.path().join("test-does-not-claim-a-helper"),
                    fusermount: scratch.path().join("unused"),
                },
            )
        };
        for caller in [
            Caller {
                plugin: PluginId::new("other").unwrap(),
                instance: 5,
            },
            Caller {
                instance: 6,
                ..owner.clone()
            },
        ] {
            assert_eq!(start(caller), Err(BUSY));
            assert_eq!(authority.lock().mounts[&previous].caller, owner);
        }
        let reply: fs::MountStart = parse(&start(owner).unwrap()).unwrap();
        assert_eq!(reply.replaces, Some(previous));
        let state = authority.lock();
        assert!(
            state.mounts.contains_key(&previous) && state.mounts.contains_key(&reply.mount),
            "admission must not retire the old mount"
        );
    }

    /// A platform that only records which folders it was asked to show.
    #[derive(Default)]
    struct Shows(std::sync::Mutex<Vec<PathBuf>>);
    impl crate::platform_services::PlatformServices for Shows {
        fn dispatch(
            &self,
            _: crate::platform_services::Call,
        ) -> crate::platform_services::Response {
            Box::pin(async { Outcome::error("unsupported", "fixture") })
        }
        fn revoke(&self, _: &PluginId) {}
        fn filesystem_dialogs(&self) -> bool {
            true
        }
        fn reveal_folder(
            &self,
            path: PathBuf,
        ) -> crate::platform_services::file_http::UiResponse<()> {
            self.0.lock().unwrap().push(path);
            Box::pin(async { Ok(()) })
        }
    }

    #[tokio::test]
    async fn reveal_shows_only_the_callers_own_mount_folder_and_takes_no_path() {
        let temp = tempfile::tempdir().unwrap();
        let (owner, _) = loopback_runtime(temp.path(), Registry::default()).await;
        let shows = Arc::new(Shows::default());
        let mut owner = owner.with_platform_services(shows.clone());
        let mine = Caller {
            plugin: PluginId::new("source").unwrap(),
            instance: 1,
        };
        let other = Caller {
            plugin: PluginId::new("other").unwrap(),
            instance: 1,
        };
        let location = temp.path().join("chosen");
        let mut worker = tokio::spawn(async {});
        (&mut worker).await.unwrap();
        owner.filesystems.lock().mounts.insert(
            7,
            Mount {
                caller: mine.clone(),
                location: location.clone(),
                parent: None,
                access: Access::ReadOnly,
                volume: None,
                label: String::new(),
                saved: None,
                lease: Lease::new(),
                forgotten: false,
                details: Arc::new(Mutex::new(mounts::Details::default())),
                worker,
            },
        );
        let mut reveal = |caller: &Caller, args: Value| {
            owner.platform_filesystem_call(1, caller.clone(), fs::MOUNTS, fs::REVEAL, &args)
        };
        // Another extension cannot name this mount, a request names exactly one thing, and a path is not a field.
        assert!(reveal(&other, json!({"mount":7})).is_err());
        assert!(reveal(&mine, json!({"mount":8})).is_err());
        assert!(reveal(&mine, json!({})).is_err());
        assert!(reveal(&mine, json!({"mount":7,"path":"/etc"})).is_err());
        assert!(reveal(&mine, json!({"mount":7,"saved":"x"})).is_err());
        assert!(shows.0.lock().unwrap().is_empty());
        assert!(reveal(&mine, json!({"mount":7})).unwrap().is_none());
        let shown = time::timeout(Duration::from_secs(5), async {
            loop {
                if let Some(path) = shows.0.lock().unwrap().first().cloned() {
                    return path;
                }
                time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(shown, location);
    }

    /// Only the caller's own live share or device mount can be remembered, by its id alone; a local mount has nothing to
    /// come back from, and without the person's yes nothing is saved and the live share is left as it was.
    #[tokio::test]
    async fn remembering_names_only_the_callers_own_and_saves_nothing_without_the_person() {
        let temp = tempfile::tempdir().unwrap();
        let (owner, _) = loopback_runtime(temp.path(), Registry::default()).await;
        let data = temp.path().join("packages");
        let mut owner = owner
            .with_packages(crate::plugin_manager::Manager::new(&data))
            .with_platform_services(Arc::new(Shows::default()));
        let mine = Caller {
            plugin: PluginId::new("source").unwrap(),
            instance: 1,
        };
        let other = Caller {
            plugin: PluginId::new("other").unwrap(),
            instance: 1,
        };
        let fixture = temp.path().join("selected");
        std::fs::create_dir(&fixture).unwrap();
        let volume = crate::extension_data::random_scope();
        let directory = publish_root(
            &owner.filesystems,
            Grant {
                caller: mine.clone(),
                lease: Lease::new(),
                volume: volume.clone(),
                label: "Selected".into(),
                level: ShareLevel::ReadOnly,
                remembered: false,
                revision: 0,
                forgotten: false,
                root: Arc::new(crate::selected_directory::Directory::select(fixture).unwrap()),
            },
        )
        .unwrap();
        let mut worker = tokio::spawn(async {});
        (&mut worker).await.unwrap();
        owner.filesystems.lock().mounts.insert(
            7,
            Mount {
                caller: mine.clone(),
                location: temp.path().join("chosen"),
                parent: None,
                access: Access::ReadOnly,
                volume: None,
                label: "Local".into(),
                saved: None,
                lease: Lease::new(),
                forgotten: false,
                details: Arc::new(Mutex::new(mounts::Details::default())),
                worker,
            },
        );
        let mut remember = |caller: &Caller, service: &str, args: Value| {
            owner.platform_filesystem_call(1, caller.clone(), service, fs::REMEMBER, &args)
        };
        assert!(
            remember(
                &other,
                fs::DIRECTORIES,
                json!({"volume":volume,"remember":true})
            )
            .is_err()
        );
        assert!(remember(&mine, fs::DIRECTORIES, json!({"volume":volume})).is_err());
        assert!(
            remember(
                &mine,
                fs::DIRECTORIES,
                json!({"volume":volume,"remember":true,"path":"/etc"})
            )
            .is_err()
        );
        assert!(remember(&other, fs::MOUNTS, json!({"mount":7,"remember":true})).is_err());
        assert!(remember(&mine, fs::MOUNTS, json!({"mount":7,"remember":true})).is_err());
        assert!(
            remember(
                &mine,
                fs::DIRECTORIES,
                json!({"volume":volume,"remember":true})
            )
            .unwrap()
            .is_none()
        );
        time::sleep(Duration::from_millis(300)).await;
        let state = owner.filesystems.lock();
        let grant = &state.roots[&directory];
        assert!(!grant.remembered && !grant.forgotten);
        assert_eq!(grant.level, ShareLevel::ReadOnly);
        drop(state);
        let records = crate::filesystem::remembered::Store::new(data, mine.plugin.clone()).load();
        assert!(records.map_or(true, |records| records.shares.is_empty()));
    }
}
