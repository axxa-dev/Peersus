//! Per-installed-extension consent, stored alongside (not within) its guest object index.
use crate::selected_directory::{Directory, Identity, ROOTS_PER_EXTENSION};
use peersus_api::{
    extension_data::ScopeId,
    filesystem::{Access, ShareLevel},
};
use peersus_core::{model::PeerId, plugins::PluginId};
use rustix::fs::{Mode, OFlags};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::File,
    io::Read,
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::MetadataExt,
    },
    path::{Path, PathBuf},
    sync::Mutex,
};

const MAX_SAVED_BYTES: u64 = 256 * 1024;
const MAX_PATH: usize = 4095;
const INVALID: &str = "Remembered filesystem settings cannot be read safely";
const SAVE_FAILED: &str = "Remembered filesystem settings could not be saved";
pub(crate) const UNSAFE_FOLDER: &str = "The folder could not be opened safely";
static SAVE: Mutex<()> = Mutex::new(());

#[derive(Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct LocalPath(Vec<u8>);

impl LocalPath {
    pub(crate) fn new(path: &Path) -> Result<Self, &'static str> {
        let local = Self(path.as_os_str().as_bytes().to_vec());
        local.valid().then_some(local).ok_or(UNSAFE_FOLDER)
    }

    pub(crate) fn path(&self) -> PathBuf {
        std::ffi::OsString::from_vec(self.0.clone()).into()
    }

    fn valid(&self) -> bool {
        self.0.first() == Some(&b'/') && self.0.len() <= MAX_PATH && !self.0.contains(&0)
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ShareRecord {
    pub(crate) volume: ScopeId,
    pub(crate) label: String,
    #[serde(rename = "access")]
    pub(crate) level: ShareLevel,
    pub(crate) enabled: bool,
    pub(crate) path: LocalPath,
    pub(crate) identity: Identity,
}

impl ShareRecord {
    pub(crate) fn level(&self) -> ShareLevel {
        if self.enabled {
            self.level
        } else {
            ShareLevel::Off
        }
    }

    pub(crate) fn reopen(&self) -> Result<Directory, &'static str> {
        let directory = Directory::select(self.path.path()).map_err(|_| UNSAFE_FOLDER)?;
        if directory.identity() != self.identity {
            return Err(UNSAFE_FOLDER);
        }
        Ok(directory)
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MountRecord {
    pub(crate) id: ScopeId,
    pub(crate) volume: ScopeId,
    pub(crate) peer: PeerId,
    pub(crate) label: String,
    pub(crate) access: Access,
    pub(crate) location: LocalPath,
    /// The slot of the live mount this record was saved from, when it was remembered only after it started: its link is
    /// the one other link a resume may take back. Absent for a mount remembered when it started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) slot: Option<String>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Records {
    pub(crate) shares: Vec<ShareRecord>,
    pub(crate) mounts: Vec<MountRecord>,
}

impl Records {
    fn valid(&self) -> bool {
        self.shares.len() <= ROOTS_PER_EXTENSION
            && self.mounts.len() <= crate::mounts::MOUNTS_PER_EXTENSION
            && self
                .shares
                .iter()
                .map(|share| &share.volume)
                .collect::<HashSet<_>>()
                .len()
                == self.shares.len()
            && self
                .mounts
                .iter()
                .map(|mount| &mount.id)
                .collect::<HashSet<_>>()
                .len()
                == self.mounts.len()
            && self
                .mounts
                .iter()
                .map(|mount| (&mount.peer, &mount.volume))
                .collect::<HashSet<_>>()
                .len()
                == self.mounts.len()
            && self
                .shares
                .iter()
                .all(|share| share.path.valid() && peersus_api::name::text(&share.label, 100))
            && self.mounts.iter().all(|mount| {
                mount.location.valid()
                    && mount.slot.as_deref().is_none_or(|slot| {
                        slot.len() <= 100
                            && slot
                                .bytes()
                                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                    })
                    && peersus_api::name::text(&mount.label, 100)
                    && mount.peer.0.parse::<iroh::EndpointId>().is_ok()
            })
    }
}

#[derive(Clone)]
pub(crate) struct Store {
    data: PathBuf,
    plugin: PluginId,
}

impl Store {
    pub(crate) fn new(data: PathBuf, plugin: PluginId) -> Self {
        Self { data, plugin }
    }

    pub(crate) fn load(&self) -> Result<Records, &'static str> {
        let path = self.path()?;
        load(&path)
    }

    /// Keep a still-current decision until its in-memory lease is registered.
    pub(crate) fn hold_publication(
        &self,
        expected: &ShareRecord,
    ) -> Result<std::sync::MutexGuard<'static, ()>, &'static str> {
        let guard = save_gate()?;
        if !self.load()?.shares.iter().any(|share| {
            share.volume == expected.volume
                && share.identity == expected.identity
                && share.level == expected.level
                && share.enabled == expected.enabled
                && share.label == expected.label
                && share.path.0 == expected.path.0
        }) {
            return Err(SAVE_FAILED);
        }
        Ok(guard)
    }

    pub(crate) fn update<T>(
        &self,
        live: impl Fn() -> bool,
        change: impl FnOnce(&mut Records) -> Result<T, &'static str>,
    ) -> Result<T, &'static str> {
        self.update_then(live, change, Ok)
    }

    /// Serialize the in-memory publication change with the durable record committed for it.
    pub(crate) fn update_then<T, R>(
        &self,
        live: impl Fn() -> bool,
        change: impl FnOnce(&mut Records) -> Result<T, &'static str>,
        apply: impl FnOnce(T) -> Result<R, &'static str>,
    ) -> Result<R, &'static str> {
        let _only_writer = save_gate()?;
        if !live() {
            return Err(SAVE_FAILED);
        }
        let path = self.path()?;
        let mut records = load(&path)?;
        let result = change(&mut records)?;
        if !records.valid() || !live() {
            return Err(SAVE_FAILED);
        }
        let bytes = serde_json::to_vec(&records).map_err(|_| SAVE_FAILED)?;
        if bytes.len() as u64 > MAX_SAVED_BYTES {
            return Err(SAVE_FAILED);
        }
        peersus_net::atomic::write_private(&path, &bytes).map_err(|_| SAVE_FAILED)?;
        apply(result)
    }

    fn path(&self) -> Result<PathBuf, &'static str> {
        crate::extension_data::filesystem_state(&self.data, &self.plugin).map_err(|_| INVALID)
    }
}

fn save_gate() -> Result<std::sync::MutexGuard<'static, ()>, &'static str> {
    SAVE.try_lock().map_err(|_| crate::mounts::BUSY)
}

/// Every remembered mount of every installed extension. Nothing when a record cannot be read, so that an unreadable file
/// never makes a mount look forgotten.
pub(crate) fn saved_mounts(data: &Path) -> Option<HashSet<ScopeId>> {
    let entries = match std::fs::read_dir(data.join("extension-data")) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Some(HashSet::new()),
        Err(_) => return None,
    };
    let mut saved = HashSet::new();
    for entry in entries {
        let entry = entry.ok()?;
        // A retired namespace is hidden under a dotted name until it is deleted; its records are gone with the extension.
        if entry.file_name().as_bytes().starts_with(b".") || !entry.file_type().ok()?.is_dir() {
            continue;
        }
        let records = load(&entry.path().join("filesystem.json")).ok()?;
        saved.extend(records.mounts.into_iter().map(|mount| mount.id));
    }
    Some(saved)
}

fn load(path: &Path) -> Result<Records, &'static str> {
    let fd = match rustix::fs::open(
        path,
        OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK,
        Mode::empty(),
    ) {
        Ok(fd) => fd,
        Err(rustix::io::Errno::NOENT) => return Ok(Records::default()),
        Err(_) => return Err(INVALID),
    };
    let file = File::from(fd);
    let metadata = file.metadata().map_err(|_| INVALID)?;
    if !metadata.is_file()
        || metadata.uid() != rustix::process::geteuid().as_raw()
        || metadata.mode() & 0o077 != 0
        || metadata.len() > MAX_SAVED_BYTES
    {
        return Err(INVALID);
    }
    let mut bytes = Vec::new();
    file.take(MAX_SAVED_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| INVALID)?;
    if bytes.len() as u64 > MAX_SAVED_BYTES {
        return Err(INVALID);
    }
    let records: Records = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
    records.valid().then_some(records).ok_or(INVALID)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_directory_or_symlink_at_the_saved_name_is_not_the_approved_inode() {
        let profile = tempfile::tempdir().unwrap();
        let folder = profile.path().join("approved");
        std::fs::create_dir(&folder).unwrap();
        let selected = Directory::select(folder.clone()).unwrap();
        let volume = crate::extension_data::random_scope();
        let store = Store::new(profile.path().into(), PluginId::new("fixture").unwrap());
        store
            .update(
                || true,
                |records| {
                    records.shares.push(ShareRecord {
                        volume: volume.clone(),
                        label: "Approved".into(),
                        level: ShareLevel::ReadWrite,
                        enabled: true,
                        path: LocalPath::new(&folder)?,
                        identity: selected.identity(),
                    });
                    Ok(())
                },
            )
            .unwrap();
        let saved = store.load().unwrap().shares.pop().unwrap();
        assert_eq!(saved.volume, volume);
        assert_eq!(saved.level(), ShareLevel::ReadWrite);
        assert!(saved.reopen().is_ok());
        let reopened = Store::new(profile.path().into(), PluginId::new("fixture").unwrap());
        reopened
            .update(
                || true,
                |records| {
                    records.shares[0].level = ShareLevel::ReadOnly;
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(
            store.load().unwrap().shares[0].level(),
            ShareLevel::ReadOnly
        );
        let path = store.path().unwrap();
        let mut tampered: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        tampered["shares"][0]["access"] = serde_json::json!("unrestricted");
        std::fs::write(&path, serde_json::to_vec(&tampered).unwrap()).unwrap();
        assert!(matches!(store.load(), Err(INVALID)));
        let moved = profile.path().join("moved");
        std::fs::rename(&folder, &moved).unwrap();
        std::fs::create_dir(&folder).unwrap();
        assert!(saved.reopen().is_err());
        std::fs::remove_dir(&folder).unwrap();
        std::os::unix::fs::symlink(moved, folder).unwrap();
        assert!(saved.reopen().is_err());
    }
}
