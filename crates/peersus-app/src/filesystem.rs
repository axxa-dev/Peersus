//! Owner-side authority shared by the directory, provider mount and peer-lane adapters.
//! No blocking work or producer data may run under the registry lock.
use peersus_api::filesystem as fs;
use peersus_api::permission::Permission;
use peersus_core::{model::PeerId, plugins::PluginId};
use peersus_plugin::{
    lease::{End, Lease},
    transport::Stream,
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
    time::Instant,
};
use tokio::sync::oneshot;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub(crate) mod remembered;
#[cfg(target_os = "linux")]
pub(crate) use linux::{Grant, Mount, device_access};

pub(crate) const FACILITIES: &[(&str, &str, Option<&str>, &str)] = &[
    (
        fs::DIRECTORIES,
        "available",
        None,
        "Whether this platform offers trusted directory selection.",
    ),
    (
        fs::DIRECTORIES,
        "choose",
        None,
        "Asks the person to select a folder; the new publication is off.",
    ),
    (
        fs::DIRECTORIES,
        fs::SET_LEVEL,
        None,
        "Sets an owned publication's level; increases require the person's native confirmation.",
    ),
    (
        fs::DIRECTORIES,
        "list",
        None,
        "Restores and lists the extension's own approved local publications.",
    ),
    (
        fs::DIRECTORIES,
        "offered",
        None,
        "Lists the caller's live directory references approved for the device authenticated by an inbound lane.",
    ),
    (
        fs::DIRECTORIES,
        "bind",
        None,
        "Binds one approved directory to a live authenticated lane for checked operations.",
    ),
    (
        fs::DIRECTORIES,
        "revoke",
        None,
        "Stops one publication after its open files finish.",
    ),
    (
        fs::DIRECTORIES,
        fs::STOP_NOW,
        None,
        "Ends only the draining handles of an owned publication at once.",
    ),
    (
        fs::DIRECTORIES,
        "forget",
        None,
        "Stops one publication and removes its remembered decision.",
    ),
    (
        fs::DIRECTORIES,
        fs::REVEAL,
        None,
        "Shows the folder of one of the caller's own publications in this device's file manager.",
    ),
    (
        fs::DIRECTORIES,
        fs::REMEMBER,
        None,
        "Saves, after asking the person, or drops the remembered decision of one of the caller's own live publications.",
    ),
    (
        fs::MOUNTS,
        "available",
        None,
        "Whether this system has the app-packaged provider adapter and FUSE.",
    ),
    (
        fs::MOUNTS,
        "start",
        Some(fs::MOUNT_PROVIDE),
        "Asks the person to attach the caller's provider at a selected location in the negotiated mode.",
    ),
    (
        fs::MOUNTS,
        "saved",
        None,
        "Lists the extension's remembered mounts and their local folders, without stable device keys.",
    ),
    (
        fs::MOUNTS,
        "resume",
        Some(fs::MOUNT_PROVIDE),
        "Revalidates an exact remembered mount using a new authenticated provider lane.",
    ),
    (
        fs::MOUNTS,
        "forget",
        None,
        "Removes one remembered mount decision without unmounting a live mount.",
    ),
    (
        fs::MOUNTS,
        "state",
        None,
        "Reports one of the caller's mount states and the associated coarse connection path, separately.",
    ),
    (
        fs::MOUNTS,
        "unmount",
        None,
        "Unmounts one of the caller's mounts, refusing if it is still busy.",
    ),
    (
        fs::MOUNTS,
        fs::REVEAL,
        None,
        "Shows the local folder of one of the caller's own mounts, live or remembered, in this device's file manager.",
    ),
    (
        fs::MOUNTS,
        fs::REMEMBER,
        None,
        "Saves, after asking the person, or drops the remembered decision of one of the caller's own live device mounts.",
    ),
];
pub(crate) const CLAIM_BIT: u64 = 1 << 61;
const MAX_LANES: usize = 16;
const LANES_PER_EXTENSION: usize = 6;
const LANES_PER_PEER: usize = 4;
const MAX_CLAIMS: usize = 32;
const CLAIMS_PER_EXTENSION: usize = 12;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Caller {
    pub(crate) plugin: PluginId,
    pub(crate) instance: u64,
}

#[derive(Clone)]
pub(crate) struct Lane {
    pub(crate) caller: Caller,
    pub(crate) peer: PeerId,
    #[cfg(target_os = "linux")]
    pub(crate) connection: usize,
    pub(crate) inbound: bool,
    pub(crate) guard: Option<Permission>,
    pub(crate) lease: Lease,
    #[cfg(target_os = "linux")]
    pub(crate) directory: Option<DirectoryBinding>,
}

#[cfg(target_os = "linux")]
#[derive(Clone)]
pub(crate) struct DirectoryBinding {
    pub(crate) directory: u64,
    pub(crate) access: crate::selected_directory::DirectoryAccess,
}

#[derive(Clone, Default)]
pub(crate) struct Authority(Arc<Mutex<State>>);

#[derive(Default)]
pub(crate) struct State {
    claims: HashMap<u64, Claim>,
    pub(crate) lanes: HashMap<u64, Lane>,
    #[cfg(target_os = "linux")]
    pub(crate) roots: HashMap<u64, Grant>,
    #[cfg(target_os = "linux")]
    pub(crate) mounts: HashMap<u64, Mount>,
    #[cfg(target_os = "linux")]
    pub(crate) mount_recovery: Arc<tokio::sync::OnceCell<()>>,
}

struct Claim {
    caller: Caller,
    lease: Lease,
    until: Instant,
    stream: oneshot::Sender<Stream>,
}

impl Authority {
    pub(crate) fn lock(&self) -> MutexGuard<'_, State> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn accept(&self, plugin: &PluginId, instance: u64, claim: u64, stream: Stream) {
        if let Some(claim) = self.lock().take_claim(plugin, instance, claim) {
            let _ = claim.stream.send(stream);
        }
    }

    pub(crate) fn lane(&self, lane: Lane) -> Option<(u64, oneshot::Receiver<Stream>)> {
        let mut state = self.lock();
        state.prune();
        if state.lanes.len() >= MAX_LANES
            || state
                .lanes
                .values()
                .filter(|held| held.caller.plugin == lane.caller.plugin)
                .count()
                >= LANES_PER_EXTENSION
            || state
                .lanes
                .values()
                .filter(|held| held.peer == lane.peer)
                .count()
                >= LANES_PER_PEER
        {
            return None;
        }
        let (id, stream) = state.claim(&lane.caller, &lane.lease)?;
        state.lanes.insert(id, lane);
        Some((id, stream))
    }

    pub(crate) fn reap(&self, instance: impl Fn(&PluginId) -> Option<u64>) {
        self.lock()
            .end_where(|caller| instance(&caller.plugin) != Some(caller.instance));
    }

    pub(crate) fn revoke(&self, plugin: &PluginId) {
        self.lock().end_where(|caller| &caller.plugin == plugin);
    }

    pub(crate) fn withdraw_peer(&self, plugin: Option<&PluginId>, peer: &PeerId) {
        let matches = |caller: &Caller, device: &PeerId| {
            device == peer && plugin.is_none_or(|plugin| plugin == &caller.plugin)
        };
        let mut state = self.lock();
        for lane in state.lanes.values() {
            if matches(&lane.caller, &lane.peer) {
                lane.lease.end(End::Revoked);
            }
        }
        state.prune();
    }

    pub(crate) fn withdraw(
        &self,
        plugin: &PluginId,
        peer: Option<&PeerId>,
        permission: &Permission,
    ) {
        use peersus_api::HOST;
        let mut state = self.lock();
        for lane in state.lanes.values() {
            if &lane.caller.plugin == plugin
                && peer == Some(&lane.peer)
                && (lane.guard.as_ref() == Some(permission)
                    || !lane.inbound
                        && permission.owner == HOST
                        && permission.name == fs::PEER_SEND)
            {
                lane.lease.end(End::Revoked);
            }
        }
        #[cfg(target_os = "linux")]
        {
            if permission.owner == HOST && permission.name == fs::MOUNT_PROVIDE && peer.is_none() {
                for mount in state.mounts.values() {
                    if &mount.caller.plugin == plugin {
                        mount.lease.end(End::Revoked);
                    }
                }
            }
        }
        state.prune();
    }
}

impl State {
    pub(crate) fn prune(&mut self) {
        let now = Instant::now();
        self.claims.retain(|_, claim| {
            claim.lease.active() && now < claim.until && !claim.stream.is_closed()
        });
        self.lanes.retain(|_, lane| lane.lease.active());
        #[cfg(target_os = "linux")]
        {
            self.roots.retain(|id, root| {
                root.lease.active()
                    && (!root.forgotten
                        || self.lanes.values().any(|lane| {
                            lane.directory.as_ref().is_some_and(|binding| {
                                binding.directory == *id && binding.access.status().draining != 0
                            })
                        }))
            });
            // Explicit unmount is still possible after a lane/helper dies. Drop records
            // only when their authenticated guest is gone; guarded slots remain protected.
            self.mounts.retain(|_, mount| !mount.forgotten);
        }
    }

    pub(crate) fn claim(
        &mut self,
        caller: &Caller,
        lease: &Lease,
    ) -> Option<(u64, oneshot::Receiver<Stream>)> {
        if !lease.active()
            || self.claims.len() >= MAX_CLAIMS
            || self
                .claims
                .values()
                .filter(|held| held.caller.plugin == caller.plugin)
                .count()
                >= CLAIMS_PER_EXTENSION
        {
            return None;
        }
        let id = (rand::random::<u64>() & (CLAIM_BIT - 1)) | CLAIM_BIT;
        if self.claims.contains_key(&id) || self.lanes.contains_key(&id) {
            return None;
        }
        let (stream, receiver) = oneshot::channel();
        self.claims.insert(
            id,
            Claim {
                caller: caller.clone(),
                lease: lease.clone(),
                until: Instant::now() + peersus_plugin::lease::CLAIM_WAIT,
                stream,
            },
        );
        Some((id, receiver))
    }

    fn take_claim(&mut self, plugin: &PluginId, instance: u64, id: u64) -> Option<Claim> {
        let held = self.claims.get(&id)?;
        if &held.caller.plugin != plugin || held.caller.instance != instance {
            return None;
        }
        self.claims
            .remove(&id)
            .filter(|claim| claim.lease.active() && Instant::now() < claim.until)
    }

    fn end_where(&mut self, predicate: impl Fn(&Caller) -> bool) {
        for lane in self.lanes.values().filter(|lane| predicate(&lane.caller)) {
            lane.lease.end(End::Revoked);
        }
        for claim in self
            .claims
            .values()
            .filter(|claim| predicate(&claim.caller))
        {
            claim.lease.end(End::Revoked);
        }
        #[cfg(target_os = "linux")]
        {
            for root in self.roots.values().filter(|root| predicate(&root.caller)) {
                root.lease.end(End::Revoked);
            }
            for mount in self
                .mounts
                .values_mut()
                .filter(|mount| predicate(&mount.caller))
            {
                // Nobody is left to unmount it: an unsaved one gives its chosen folder back.
                mount
                    .details
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .abandoned = true;
                mount.lease.end(End::Revoked);
                mount.forgotten = true;
            }
        }
        self.prune();
    }
}

#[cfg(test)]
mod tests;
