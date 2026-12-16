//! Instance-bound authority records. Platform workers know only their own descriptors and leases.
use super::{Authority, Caller, Lane, State};
use peersus_api::{
    HOST,
    extension_data::ScopeId,
    filesystem::{
        self as fs, Access, ConnectionPath, LocalShare, MountState, MountStatus, ShareDrain,
        ShareLevel, ShareState,
    },
    permission::Permission,
};
use peersus_core::{model::Peer, plugins::Grants};
use peersus_plugin::lease::{End, Lease};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tokio::task::JoinHandle;

/// Locally approved scope; the effective rights still depend on the inbound device.
pub(crate) struct Grant {
    pub(crate) caller: Caller,
    pub(crate) lease: Lease,
    pub(crate) root: Arc<crate::selected_directory::Directory>,
    pub(crate) volume: ScopeId,
    pub(crate) label: String,
    pub(crate) level: ShareLevel,
    pub(crate) revision: u64,
    pub(crate) forgotten: bool,
    pub(crate) remembered: bool,
}

impl Grant {
    pub(crate) fn view(&self, directory: u64, draining: ShareDrain) -> LocalShare {
        LocalShare {
            volume: self.volume.clone(),
            directory: (!self.forgotten).then_some(directory),
            label: self.label.clone(),
            location: Some(self.root.path().to_string_lossy().into_owned()),
            level: self.level,
            remembered: self.remembered,
            state: ShareState::Ready,
            draining,
        }
    }
}

/// Consult exactly the canonical grants of the lane's authenticated device.
pub(crate) fn device_access(grants: Option<&Grants>) -> Option<Access> {
    let grants = grants?;
    let read = Permission::new(HOST, fs::DIRECTORY_READ)?;
    let write = Permission::new(HOST, fs::DIRECTORY_WRITE)?;
    grants.allows(&read).then_some(if grants.allows(&write) {
        Access::ReadWrite
    } else {
        Access::ReadOnly
    })
}

impl Authority {
    /// Project the owner's real grants onto workers that need to authorize operations off the owner loop.
    pub(crate) fn refresh_directory_grants(&self, peers: &[Peer]) {
        for lane in self
            .lock()
            .lanes
            .values()
            .filter(|lane| lane.lease.active())
        {
            if let Some(binding) = &lane.directory {
                let grants = peers
                    .iter()
                    .find(|peer| peer.id == lane.peer)
                    .and_then(|peer| peer.grants.get(&lane.caller.plugin));
                binding.access.set_device(device_access(grants));
            }
        }
    }
}

impl State {
    pub(crate) fn inbound_directory_lane(&self, caller: &Caller, id: u64) -> Option<&Lane> {
        self.lanes
            .get(&id)
            .filter(|lane| lane.inbound && &lane.caller == caller && lane.lease.active())
    }

    pub(crate) fn publication(&self, caller: &Caller, id: u64) -> Option<&Grant> {
        self.roots
            .get(&id)
            .filter(|grant| &grant.caller == caller && grant.lease.active() && !grant.forgotten)
    }

    pub(crate) fn directory_offer(
        &self,
        caller: &Caller,
        id: u64,
        granted: Option<Access>,
    ) -> Option<Access> {
        self.publication(caller, id)?.level.effective(granted)
    }

    pub(crate) fn directory_lanes(
        &self,
        directory: u64,
    ) -> impl Iterator<Item = &super::DirectoryBinding> {
        self.lanes
            .values()
            .filter(|lane| lane.lease.active())
            .filter_map(move |lane| {
                lane.directory
                    .as_ref()
                    .filter(|binding| binding.directory == directory)
            })
    }

    pub(crate) fn share_drain(&self, id: u64) -> ShareDrain {
        let mut draining = ShareDrain::default();
        for binding in self.directory_lanes(id) {
            let status = binding.access.status();
            if status.access.is_none() {
                draining.stops += status.draining;
            } else {
                draining.read_only += status.draining;
            }
        }
        draining
    }

    pub(crate) fn change_level(
        &mut self,
        caller: &Caller,
        id: u64,
        revision: u64,
        level: ShareLevel,
        forget: bool,
    ) -> Option<()> {
        if self.publication(caller, id)?.revision != revision || forget && level != ShareLevel::Off
        {
            return None;
        }
        let grant = self.roots.get_mut(&id)?;
        grant.revision = grant.revision.checked_add(1)?;
        grant.level = level;
        grant.forgotten = forget;
        grant.remembered &= !forget;
        // A policy lock protects only bounded memory. Workers never hold it for I/O
        // or while taking the registry lock; bind and the level change stay ordered.
        for binding in self.directory_lanes(id) {
            binding.access.set_level(level);
        }
        Some(())
    }
}

pub(crate) struct Mount {
    pub(crate) caller: Caller,
    pub(crate) location: PathBuf,
    pub(crate) parent: Option<Lane>,
    pub(crate) access: Access,
    /// The provider's volume and the name the mount was asked for: what a remembered record of it holds.
    pub(crate) volume: Option<ScopeId>,
    pub(crate) label: String,
    /// The remembered record of this mount, if any.
    pub(crate) saved: Option<ScopeId>,
    pub(crate) lease: Lease,
    pub(crate) forgotten: bool,
    pub(crate) details: Arc<Mutex<crate::mounts::Details>>,
    pub(crate) worker: JoinHandle<()>,
}

impl Mount {
    pub(crate) fn status(&self, path: ConnectionPath) -> MountStatus {
        let details = self
            .details
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let reason = self
            .parent
            .as_ref()
            .and_then(|lane| lane.lease.reason())
            .or(self.lease.reason());
        let state = match (details.unmounted, reason, details.running) {
            (true, _, _) => MountState::Unmounted,
            (_, Some(End::Revoked), _) => MountState::Revoked,
            (_, Some(End::Disconnected | End::Closed), _) => MountState::Disconnected,
            (_, Some(End::Unavailable), _) => MountState::Unavailable,
            (_, None, true) if self.access.writable() => MountState::MountedReadWrite,
            (_, None, true) => MountState::MountedReadOnly,
            _ => MountState::Starting,
        };
        let location = details
            .running
            .then(|| self.location.to_string_lossy().into_owned());
        MountStatus {
            state,
            path,
            location,
        }
    }
}

impl Drop for Mount {
    fn drop(&mut self) {
        self.lease.end(End::Revoked);
    }
}
