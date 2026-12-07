//! Page controls, publication catalogue and the two ends of a volume session.
use crate::host::{self, CONFIG, Readiness};
use crate::protocol::{
    self as wire, Data, FResult, Handle, Item, Message, Offered, Packet, Pipe, VolumeId, Wire,
};
use peersus_api::{
    HOST,
    elements::{ChoiceOption, Node},
    extension_data::ScopeId,
    filesystem as fs,
    message::{Delivery, Operation, Outcome},
    permission::Permission,
    serde_json::{self, Value, json},
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub(crate) const SERVICE: &str = "volume.filesystem";
const CONTROLS: &str = "volume.controls";
const PEERS: &str = "peersus.peers";
const ATTACHED: &[u8] = &[fs::ATTACHED];
const MAX_CALLS: usize = 32;
// At eight offers per device, four catalogues use at most 104 nodes and leave room for local controls.
const DEVICES_PER_PAGE: usize = 4;
const CONSENT_WAIT: u32 = 120_000;
const NAVIGATION: &str = "show-volume";
// A capability whose first probe failed is asked again this often, in page ticks of 2.5 s.
const REPROBE_TICKS: u32 = 4;
// Without the page open, a failed probe is retried every 10 s for five minutes.
const MAX_BACKGROUND_PROBES: u32 = 30;
const NOT_OFFERED: &str = "The publishing device no longer offers that volume.";
const RESUME_PERMISSION_MISSING: &str =
    "Remembered mounts: missing permission mounts.provide on this device.";

pub(crate) trait Port: Data {
    fn say(&mut self, message: Operation) -> FResult<()>;
    fn receive(&mut self) -> FResult<Delivery>;
    fn poll(&mut self, handles: &[Handle], timeout: i32) -> FResult<Option<Handle>>;
}

#[derive(Clone)]
struct Want {
    volume: VolumeId,
    mount: MountChoice,
}

#[derive(Clone)]
enum MountChoice {
    Choose,
    Resume { saved: ScopeId },
}

struct Device {
    alias: String,
    name: String,
    online: bool,
    missing: Option<Vec<Permission>>,
    failure: Option<ConnectFailure>,
}

enum ConnectFailure {
    Unavailable,
    Missing(Permission),
    NotAccepted,
}

impl ConnectFailure {
    /// Only a checked refusal stops discovery and automatic restoration.
    fn stops_retries(&self) -> bool {
        !matches!(self, Self::Unavailable)
    }

    fn refusal_notice(&self) -> Option<String> {
        match self {
            Self::Missing(grant) => {
                Some(format!("Missing permission {} on this device.", grant.name))
            }
            Self::NotAccepted => Some("The paired device is not accepting this connection.".into()),
            Self::Unavailable => None,
        }
    }
}

struct Mounted {
    peer: String,
    offered: Offered,
    saved: Option<ScopeId>,
    lane: u64,
    status: fs::MountStatus,
    directory: fs::DirectoryStatus,
    host_record_gone: bool,
    replaces: Option<u64>,
}

struct Session {
    peer: String,
    link: Pipe,
    local: Option<Pipe>,
    phase: Phase,
    want: Option<Want>,
    pending: VecDeque<fs::Request>,
}

enum Phase {
    Listen,
    Filter,
    Offered(Vec<Offered>),
    Bind,
    Source {
        epoch: u64,
        access: fs::Access,
        ready: bool,
        requests: fs::Sequence,
    },
    Dial,
    Catalog,
    Open(Offered),
    Consent {
        offered: Offered,
        remote: u64,
        directory: fs::DirectoryStatus,
    },
    Attach {
        mount: u64,
        remote: u64,
        local: u64,
    },
    Provider {
        remote: u64,
        mount: u64,
        requests: fs::Sequence,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Capability {
    Directory,
    Mount,
}

enum Task {
    Ignore,
    Probe(Capability),
    Config,
    Devices,
    Clock,
    Shares,
    Chosen,
    ChangeShare,
    Saved,
    ForgetMount { saved: ScopeId },
    RememberMount { mount: u64 },
    Connect { peer: String, want: Option<Want> },
    Filter { lane: u64 },
    Bind { lane: u64 },
    Mount { lane: u64 },
    Inspect { mount: u64 },
    Unmount { mount: u64, saved: Option<ScopeId> },
    Reveal,
    Notify(u64),
}

pub(crate) struct Guest<P> {
    io: P,
    next_call: u64,
    calls: BTreeMap<u64, Task>,
    pubs: BTreeMap<VolumeId, fs::LocalShare>,
    sessions: BTreeMap<u64, Session>,
    mounts: BTreeMap<u64, Mounted>,
    devices: Vec<Device>,
    device_page: usize,
    catalogs: BTreeMap<String, Vec<Offered>>,
    saved: BTreeMap<ScopeId, fs::SavedMount>,
    paused: BTreeSet<ScopeId>,
    blocked: BTreeMap<ScopeId, String>,
    retried: BTreeMap<ScopeId, u32>,
    readiness: Readiness,
    rescan: bool,
    ticks: u32,
    data_turns: u32,
    next_probe: u64,
    tried: BTreeMap<String, u32>,
    directory_supported: bool,
    mount_supported: bool,
    probe_retries: u32,
    navigation: bool,
    notice: String,
}

impl<P: Port> Guest<P> {
    pub(crate) fn new(io: P) -> Self {
        Self {
            io,
            next_call: 0,
            calls: BTreeMap::new(),
            pubs: BTreeMap::new(),
            sessions: BTreeMap::new(),
            mounts: BTreeMap::new(),
            devices: Vec::new(),
            device_page: 0,
            catalogs: BTreeMap::new(),
            saved: BTreeMap::new(),
            paused: BTreeSet::new(),
            blocked: BTreeMap::new(),
            retried: BTreeMap::new(),
            readiness: Readiness::default(),
            rescan: false,
            ticks: 0,
            data_turns: 0,
            next_probe: 0,
            tried: BTreeMap::new(),
            directory_supported: false,
            mount_supported: false,
            probe_retries: 0,
            navigation: false,
            notice: "Checking filesystem support…".into(),
        }
    }

    pub(crate) fn run(&mut self) -> FResult<()> {
        // Settings can change while the extension runs; a change is a cue to read them again.
        self.io.say(Operation::Subscribe {
            provider: HOST.into(),
            service: CONFIG.into(),
            version: 1,
            event: "changed".into(),
        })?;
        self.probe(Capability::Directory)?;
        self.probe(Capability::Mount)?;
        self.call(CONFIG, "get", json!({}), Task::Config, 5_000)?;
        loop {
            let handles: Vec<_> = self
                .sessions
                .values()
                .flat_map(|session| {
                    [
                        Some(session.link.handle),
                        session.local.as_ref().map(|local| local.handle),
                    ]
                    .into_iter()
                    .flatten()
                })
                .collect();
            let timeout = if !self.saved.is_empty() {
                2_500
            } else if self.probe_retries < MAX_BACKGROUND_PROBES && self.unsupported() {
                10_000
            } else {
                -1
            };
            match self.io.poll(&handles, timeout)? {
                None => self.background(),
                Some(0) => {
                    let event = self.io.receive()?;
                    self.control(event)?;
                }
                Some(handle) => {
                    if let Some((lane, from_peer)) = self.sessions.iter().find_map(|(&lane, s)| {
                        if handle == s.link.handle {
                            Some((lane, true))
                        } else if s.local.as_ref().is_some_and(|p| p.handle == handle) {
                            Some((lane, false))
                        } else {
                            None
                        }
                    }) {
                        self.data(lane, from_peer);
                        if !self.saved.is_empty() {
                            // A permanently busy mount must not prevent a different saved mount from restoring.
                            self.data_turns += 1;
                            if self.data_turns >= 512 {
                                self.data_turns = 0;
                                if !self.calls.values().any(|task| matches!(task, Task::Clock)) {
                                    let _ = self.call(
                                        "peersus.clock",
                                        "now",
                                        json!({}),
                                        Task::Clock,
                                        5_000,
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    /// Asks whether a capability is available, unless that question is already waiting for its answer.
    fn probe(&mut self, capability: Capability) -> FResult<()> {
        if self
            .calls
            .values()
            .any(|task| matches!(task, Task::Probe(pending) if *pending == capability))
        {
            return Ok(());
        }
        let service = match capability {
            Capability::Directory => fs::DIRECTORIES,
            Capability::Mount => fs::MOUNTS,
        };
        self.call(
            service,
            "available",
            json!({}),
            Task::Probe(capability),
            5_000,
        )
    }

    fn unsupported(&self) -> bool {
        !self.directory_supported || !self.mount_supported
    }

    /// A probe that failed (a slow start, a busy application) is not the last word: ask again.
    fn reprobe(&mut self) {
        if !self.directory_supported {
            let _ = self.probe(Capability::Directory);
        }
        if !self.mount_supported {
            let _ = self.probe(Capability::Mount);
        }
    }

    fn call(
        &mut self,
        service: &str,
        method: &str,
        args: Value,
        task: Task,
        timeout_ms: u32,
    ) -> FResult<()> {
        if self.calls.len() >= MAX_CALLS {
            return Err("Too many volume requests");
        }
        let id = self
            .next_call
            .checked_add(1)
            .ok_or("Volume call indices exhausted")?;
        self.next_call = id;
        self.io.say(Operation::Call {
            id,
            provider: HOST.into(),
            service: service.into(),
            version: 1,
            method: method.into(),
            args,
            timeout_ms,
        })?;
        self.calls.insert(id, task);
        Ok(())
    }

    fn reply(&mut self, ticket: u64, result: Outcome) -> FResult<()> {
        self.io.say(Operation::Reply { ticket, result })
    }

    fn control(&mut self, event: Delivery) -> FResult<()> {
        match event {
            Delivery::Call {
                ticket,
                caller,
                service,
                version: 1,
                method,
                args,
            } if caller == HOST => {
                let result = if service == SERVICE && method == fs::RECEIVE_DUPLEX {
                    self.inbound(&args).and_then(|()| self.reply(ticket, ok()))
                } else if service == CONTROLS && method == "status" {
                    self.refresh_mounts();
                    self.call(
                        "peersus.notify",
                        "show",
                        json!({"text": self.summary(),"lifetime":"temporary"}),
                        Task::Notify(ticket),
                        5_000,
                    )
                } else if service == CONTROLS
                    && method == "page"
                    && (args["page"] == "status" || args["page"] == NAVIGATION)
                {
                    self.page_event(&args["event"]);
                    self.reply(ticket, Outcome::ok(self.view()))
                } else {
                    Err("The requested volume action is unavailable")
                };
                if let Err(reason) = result {
                    self.reply(ticket, refused(reason))?;
                }
            }
            Delivery::Call { ticket, .. } => {
                self.reply(ticket, refused("Unknown or unauthorized volume call"))?
            }
            Delivery::Result { id, result } => {
                if let Some(task) = self.calls.remove(&id) {
                    self.result(task, result)?;
                }
            }
            Delivery::Cancelled { ticket } => {
                if let Some(&id) = self.calls.iter().find_map(|(id, task)| {
                    matches!(task, Task::Notify(waiter) if *waiter == ticket).then_some(id)
                }) {
                    self.calls.remove(&id);
                    self.io.say(Operation::Cancel { id })?;
                }
            }
            Delivery::Event {
                provider,
                service,
                version: 1,
                event,
                data,
            } if provider == HOST
                && service == CONFIG
                && event == "changed"
                && data.as_object().is_some_and(|fields| fields.is_empty()) =>
            {
                self.call(CONFIG, "get", json!({}), Task::Config, 5_000)?;
            }
            Delivery::Event { .. } => {}
        }
        Ok(())
    }

    fn inbound(&mut self, args: &Value) -> FResult<()> {
        if !self.directory_supported {
            return Err("Directory publishing is unavailable on this device");
        }
        let lane = number(args, "lane")?;
        let peer = args["peer"]
            .as_str()
            .ok_or("Invalid device alias")?
            .to_owned();
        if self.sessions.len() >= wire::MAX_SESSIONS || self.sessions.contains_key(&lane) {
            return Err("Too many volume sessions");
        }
        let handle = self.io.open(number(args, "claim")?)?;
        self.sessions.insert(
            lane,
            Session {
                peer,
                link: Pipe::new(handle, Wire::Peer, None),
                local: None,
                phase: Phase::Listen,
                want: None,
                pending: VecDeque::new(),
            },
        );
        Ok(())
    }

    fn result(&mut self, task: Task, outcome: Outcome) -> FResult<()> {
        let value = match outcome {
            Outcome::Ok { value } => value,
            error => return self.host_refusal(task, error),
        };
        match task {
            Task::Probe(Capability::Directory) => {
                self.directory_supported = value["supported"] == true;
                if self.directory_supported {
                    self.load_shares(true);
                }
                self.support_notice();
            }
            Task::Probe(Capability::Mount) => {
                self.mount_supported = value["supported"] == true;
                if self.mount_supported {
                    self.load_saved();
                }
                self.support_notice();
            }
            Task::Config => {
                let was_missing = self.mount_grant_missing();
                let grant_returned = self.readiness.update(&value).is_ok()
                    && was_missing
                    && !self.mount_grant_missing();
                let settings = &value["settings"];
                let navigation = settings[NAVIGATION] == true;
                if navigation && !self.navigation {
                    self.call(
                        "peersus.pages",
                        "set",
                        json!({"pages":[{"id":NAVIGATION,"page":"status","placement":"primary"}]}),
                        Task::Ignore,
                        5_000,
                    )?;
                }
                self.navigation = navigation;
                // Per-device connection refusals still use the scoped device list.
                if (grant_returned && !self.saved.is_empty())
                    || self.devices.iter().any(|d| {
                        d.failure
                            .as_ref()
                            .is_some_and(ConnectFailure::stops_retries)
                    })
                {
                    self.request_devices();
                }
            }
            Task::Clock => {
                if let Some(now) = value["monotonic_ms"]
                    .as_u64()
                    .filter(|now| *now >= self.next_probe)
                {
                    self.next_probe = now.saturating_add(2_500);
                    self.background();
                }
            }
            Task::Devices => self.devices_result(value),
            Task::Shares => {
                if let Ok(shares) = serde_json::from_value::<Vec<fs::LocalShare>>(value)
                    && shares.len() <= 2 * wire::MAX_PUBLISHED
                {
                    self.pubs = shares
                        .into_iter()
                        .map(|share| (share.volume.clone(), share))
                        .collect();
                }
            }
            Task::Chosen => {
                if let Ok(share) = serde_json::from_value::<fs::LocalShare>(value) {
                    self.pubs.insert(share.volume.clone(), share);
                    self.notice = "The folder is off until you choose its access.".into();
                }
                self.load_shares(false);
            }
            Task::ChangeShare => {
                self.load_shares(false);
                self.notice = "The publication was updated.".into();
            }
            Task::Saved => {
                if let Ok(saved) = serde_json::from_value::<Vec<fs::SavedMount>>(value)
                    && saved.len() <= wire::MAX_MOUNTS
                {
                    self.saved = saved
                        .into_iter()
                        .map(|mount| (mount.id.clone(), mount))
                        .collect();
                    self.paused.retain(|id| self.saved.contains_key(id));
                    self.retried.retain(|id, _| self.saved.contains_key(id));
                    self.blocked.retain(|id, _| self.saved.contains_key(id));
                    if !self.saved.is_empty() {
                        self.request_devices();
                    }
                }
            }
            Task::ForgetMount { saved } => {
                self.saved.remove(&saved);
                self.paused.remove(&saved);
                self.retried.remove(&saved);
                self.blocked.remove(&saved);
                for mount in self
                    .mounts
                    .values_mut()
                    .filter(|mount| mount.saved.as_ref() == Some(&saved))
                {
                    mount.saved = None;
                }
                self.notice = "The mount will no longer be restored.".into();
            }
            Task::RememberMount { mount } => {
                let saved = serde_json::from_value::<Option<ScopeId>>(value["saved"].clone())
                    .map_err(|_| "Invalid remembered mount")?;
                self.notice = if saved.is_some() {
                    "The mount will be restored after a restart."
                } else {
                    "The mount will no longer be restored."
                }
                .into();
                if let Some(info) = self.mounts.get_mut(&mount) {
                    info.saved = saved;
                }
                self.load_saved();
            }
            Task::Connect { peer, want } => {
                let result = (|| {
                    let lane = number(&value, "lane")?;
                    if self.sessions.len() >= wire::MAX_SESSIONS
                        || self.sessions.contains_key(&lane)
                    {
                        return Err("Too many volume sessions");
                    }
                    let handle = self.io.open(number(&value, "claim")?)?;
                    self.sessions.insert(
                        lane,
                        Session {
                            peer,
                            link: Pipe::new(handle, Wire::Peer, Some(fs::LANE_READY)),
                            local: None,
                            phase: Phase::Dial,
                            want,
                            pending: VecDeque::new(),
                        },
                    );
                    Ok(())
                })();
                if let Err(reason) = result {
                    self.notice = reason.into();
                }
            }
            Task::Filter { lane } => self.with_session(lane, |this, session| {
                if !matches!(session.phase, Phase::Filter) {
                    return Err("Unexpected catalogue admission");
                }
                let allowed: Vec<fs::DirectoryOffer> = parse(&value["directories"])?;
                if allowed.len() > wire::MAX_PUBLISHED {
                    return Err("Invalid directory grants");
                }
                let volumes: Vec<_> = this
                    .pubs
                    .values()
                    .filter_map(|share| {
                        let access = allowed
                            .iter()
                            .find(|allow| Some(allow.directory) == share.directory)?
                            .access;
                        Some(Offered {
                            id: share.volume.clone(),
                            label: share.label.clone(),
                            access,
                        })
                    })
                    .collect();
                wire::send(
                    &mut this.io,
                    session.link.handle,
                    &Packet::CatalogReply {
                        volumes: volumes.clone(),
                    },
                    &[],
                )?;
                session.phase = Phase::Offered(volumes);
                Ok(())
            }),
            Task::Bind { lane } => self.with_session(lane, |this, session| {
                if !matches!(session.phase, Phase::Bind) {
                    return Err("Unexpected directory binding");
                }
                let epoch = number(&value, "epoch")?;
                let access = parse(&value["access"])?;
                let handle = this.io.open(number(&value, "claim")?)?;
                session.local = Some(Pipe::new(handle, Wire::Directory, Some(ATTACHED)));
                session.phase = Phase::Source {
                    epoch,
                    access,
                    ready: false,
                    requests: fs::Sequence::new(epoch),
                };
                Ok(())
            }),
            Task::Mount { lane } => self.with_session(lane, |this, session| {
                let Phase::Consent {
                    offered,
                    remote,
                    directory,
                } = &session.phase
                else {
                    return Err("Unexpected mount admission");
                };
                let admission: fs::MountStart = parse(&value)?;
                if !admission.valid() {
                    return Err("Invalid mount admission");
                }
                let fs::MountStart {
                    mount,
                    epoch: local,
                    claim,
                    saved,
                    access,
                    replaces,
                } = admission;
                if access != access.limited_to(offered.access) {
                    return Err("Mount attempted to exceed the publisher's rights");
                }
                let handle = this.io.open(claim)?;
                if let Some(saved) = &saved {
                    this.blocked.remove(saved);
                }
                let mut offered = offered.clone();
                offered.access = access;
                // Admission is not attachment. Keep ended unsaved rows until the
                // host confirms which chosen location a new mount actually occupies.
                this.mounts.insert(
                    mount,
                    Mounted {
                        peer: session.peer.clone(),
                        offered,
                        saved: saved.clone(),
                        lane,
                        host_record_gone: false,
                        replaces,
                        directory: *directory,
                        status: fs::MountStatus {
                            state: fs::MountState::Starting,
                            path: fs::ConnectionPath::Unknown,
                            location: None,
                        },
                    },
                );
                session.local = Some(Pipe::new(handle, Wire::Mount, Some(ATTACHED)));
                session.phase = Phase::Attach {
                    mount,
                    remote: *remote,
                    local,
                };
                if saved.is_some() {
                    this.load_saved();
                }
                Ok(())
            }),
            Task::Inspect { mount } => {
                if self.mounts.contains_key(&mount)
                    && let Ok(mut status) = serde_json::from_value::<fs::MountStatus>(value)
                {
                    if status.location.is_none() && !active(status.state) {
                        if let Some(saved) = self.mounts.remove(&mount).and_then(|info| info.saved)
                        {
                            self.blocked.insert(
                                saved,
                                "The filesystem could not attach. Refresh lists to try again."
                                    .into(),
                            );
                        }
                        self.notice =
                            "The filesystem could not attach. No mount location was published."
                                .into();
                    } else if let Some(info) = self.mounts.get_mut(&mount) {
                        // Neither a status reply ahead of the ready byte nor
                        // a delayed Starting reply is the guest's handover.
                        if status.state == fs::MountState::Starting
                            && info.status.state != fs::MountState::Starting
                        {
                            return Ok(());
                        }
                        if running(status.state)
                            && !self.sessions.get(&info.lane).is_some_and(|session| {
                                matches!(session.phase, Phase::Provider { mount: active, .. } if active == mount)
                            })
                        {
                            status.state = info.status.state;
                        }
                        let replaced = if status.location.is_some() && !active(status.state) {
                            // The path was actually exchanged, but the replacement
                            // lost its connection before the ready byte arrived.
                            info.replaces.take()
                        } else {
                            None
                        };
                        info.status = status;
                        if let Some(replaced) = replaced {
                            self.mounts.remove(&replaced);
                        }
                    }
                }
            }
            Task::Unmount { mount, saved } => {
                let info = self.mounts.remove(&mount);
                if let Some(saved) = saved.filter(|saved| {
                    self.saved.contains_key(saved)
                        || info.as_ref().and_then(|info| info.saved.as_ref()) == Some(saved)
                }) {
                    self.paused.insert(saved);
                }
                if let Some(info) = info
                    && let Some(session) = self.sessions.remove(&info.lane)
                {
                    self.disconnect(info.lane, session);
                }
                self.notice = "The volume was unmounted.".into();
            }
            Task::Notify(ticket) => self.reply(ticket, ok())?,
            Task::Reveal | Task::Ignore => {}
        }
        Ok(())
    }

    fn host_refusal(&mut self, task: Task, outcome: Outcome) -> FResult<()> {
        let why = match &outcome {
            Outcome::Error { message, .. } => message.chars().take(240).collect(),
            _ => "The request was not approved or is no longer available.".to_owned(),
        };
        match task {
            Task::Bind { lane } | Task::Filter { lane } => {
                if let Some(session) = self.sessions.remove(&lane) {
                    let _ = wire::send(&mut self.io, session.link.handle, &Packet::Denied, &[]);
                    self.disconnect(lane, session);
                }
            }
            Task::Mount { lane } => {
                if let Some(session) = self.sessions.remove(&lane) {
                    if let Some(saved) = remembered(&session)
                        && matches!(&outcome, Outcome::Error { code, .. } if code == fs::MOUNT_LOCATION_CHANGED)
                    {
                        self.blocked.insert(saved.clone(), why.clone());
                    }
                    self.disconnect(lane, session);
                }
                if let Outcome::MissingPermission { permission } = outcome
                    && permission.owner == HOST
                    && permission.name == fs::MOUNT_PROVIDE
                {
                    // This is a standalone grant: even if the lane is already gone,
                    // the denial applies to every remembered mount until config answers.
                    self.readiness.deny(
                        None,
                        host::Permission {
                            owner: permission.owner,
                            name: permission.name,
                        },
                    );
                }
                self.notice = why;
            }
            Task::Connect { peer, want } => {
                let failure = match outcome {
                    Outcome::MissingPermission { permission } => {
                        ConnectFailure::Missing(permission)
                    }
                    Outcome::NotAccepted {} => ConnectFailure::NotAccepted,
                    _ => ConnectFailure::Unavailable,
                };
                // Background discovery stays quiet; a mount the person asked for says why no dialog follows.
                if matches!(
                    want,
                    Some(Want {
                        mount: MountChoice::Choose,
                        ..
                    })
                ) {
                    self.notice = failure.refusal_notice().unwrap_or(why);
                }
                if let Some(device) = self
                    .devices
                    .iter_mut()
                    .find(|d| d.alias == peer && d.online)
                    && (failure.stops_retries()
                        || !device
                            .failure
                            .as_ref()
                            .is_some_and(ConnectFailure::stops_retries))
                {
                    device.failure = Some(failure);
                }
            }
            // A probe that fails leaves its capability off; the page stops saying that it is still checking.
            Task::Probe(_) => self.support_notice(),
            Task::Inspect { mount } => {
                if let Some(info) = self.mounts.get_mut(&mount)
                    && matches!(&outcome, Outcome::Error { code, .. } if code == "refused")
                {
                    // This unguarded state call is refused when its known id is
                    // no longer registered. Keep the row, not a polling loop.
                    info.host_record_gone = true;
                    if active(info.status.state) {
                        info.status.state = fs::MountState::Unavailable;
                        info.status.path = fs::ConnectionPath::Unknown;
                    }
                }
            }
            Task::Chosen
            | Task::ChangeShare
            | Task::Unmount { .. }
            | Task::ForgetMount { .. }
            | Task::RememberMount { .. }
            | Task::Shares
            | Task::Saved
            | Task::Reveal => self.notice = why,
            Task::Notify(ticket) => self.reply(ticket, outcome)?,
            _ => {}
        }
        Ok(())
    }

    fn with_session(&mut self, id: u64, step: impl FnOnce(&mut Self, &mut Session) -> FResult<()>) {
        if let Some(mut session) = self.sessions.remove(&id) {
            match step(self, &mut session) {
                Ok(()) => {
                    self.sessions.insert(id, session);
                }
                Err(_) => self.disconnect(id, session),
            }
        }
    }

    fn data(&mut self, lane: u64, from_peer: bool) {
        self.with_session(lane, |this, session| {
            let item = if from_peer {
                session.link.receive(&mut this.io)?
            } else {
                session
                    .local
                    .as_mut()
                    .ok_or("Missing provider pipe")?
                    .receive(&mut this.io)?
            };
            match item {
                None => Ok(()),
                Some(Item::Ready) => this.ready(session, from_peer),
                Some(Item::Frame(Message::Peer(packet), bytes)) if from_peer => {
                    this.peer_packet(lane, session, packet, bytes)
                }
                Some(Item::Frame(
                    Message::Directory(fs::DirectoryMessage::Result { response }),
                    bytes,
                )) if !from_peer => this.source_reply(session, response, &bytes),
                Some(Item::Frame(
                    Message::Directory(fs::DirectoryMessage::Status { status }),
                    _,
                )) if !from_peer && matches!(session.phase, Phase::Source { ready: true, .. }) => {
                    this.load_shares(false);
                    wire::send(
                        &mut this.io,
                        session.link.handle,
                        &Packet::Access { status },
                        &[],
                    )
                }
                Some(Item::Frame(Message::Mount(request), bytes)) if !from_peer => {
                    this.kernel_request(session, request, &bytes)
                }
                _ => Err("Unexpected volume message"),
            }
        });
    }

    fn ready(&mut self, session: &mut Session, from_peer: bool) -> FResult<()> {
        match &mut session.phase {
            Phase::Dial if from_peer => {
                wire::send(&mut self.io, session.link.handle, &Packet::Catalog, &[])?;
                session.phase = Phase::Catalog;
            }
            Phase::Source {
                epoch,
                access,
                ready,
                ..
            } if !from_peer && !*ready => {
                wire::send(
                    &mut self.io,
                    session.link.handle,
                    &Packet::Opened {
                        epoch: *epoch,
                        access: *access,
                    },
                    &[],
                )?;
                *ready = true;
            }
            Phase::Attach {
                mount,
                remote,
                local,
            } if !from_peer => {
                let mount = *mount;
                let info = self
                    .mounts
                    .get_mut(&mount)
                    .filter(|info| !info.host_record_gone)
                    .ok_or("Missing mount state")?;
                let access = info.offered.access;
                let replaced = info.replaces.take();
                info.status.state = if access.writable() {
                    fs::MountState::MountedReadWrite
                } else {
                    fs::MountState::MountedReadOnly
                };
                // This notification follows publication by the host. Change both
                // rows together instead of waiting for two independent probes.
                if let Some(replaced) = replaced {
                    self.mounts.remove(&replaced);
                }
                session.phase = Phase::Provider {
                    remote: *remote,
                    mount,
                    requests: fs::Sequence::new(*local),
                };
                self.notice = format!("The volume is mounted {}.", mode(access));
                self.inspect(mount);
            }
            _ => return Err("Unexpected device readiness"),
        }
        Ok(())
    }

    fn peer_packet(
        &mut self,
        lane: u64,
        session: &mut Session,
        packet: Packet,
        bytes: Vec<u8>,
    ) -> FResult<()> {
        match packet {
            Packet::Catalog if matches!(session.phase, Phase::Listen) => {
                session.phase = Phase::Filter;
                self.call(
                    fs::DIRECTORIES,
                    "offered",
                    json!({"lane":lane}),
                    Task::Filter { lane },
                    5_000,
                )
            }
            Packet::Open { volume } => {
                let Phase::Offered(volumes) = &session.phase else {
                    return Err("Unexpected volume open");
                };
                if let Some(directory) = self
                    .pubs
                    .get(&volume)
                    .and_then(|share| share.directory)
                    .filter(|_| volumes.iter().any(|offer| offer.id == volume))
                {
                    session.phase = Phase::Bind;
                    self.call(
                        fs::DIRECTORIES,
                        "bind",
                        json!({"directory":directory,"lane":lane}),
                        Task::Bind { lane },
                        5_000,
                    )
                } else {
                    wire::send(&mut self.io, session.link.handle, &Packet::Denied, &[])?;
                    Err("The directory is no longer offered")
                }
            }
            Packet::Operation { request } => {
                let Phase::Source {
                    ready: true,
                    requests,
                    ..
                } = &mut session.phase
                else {
                    return Err("Volume is not open");
                };
                if session.pending.len() >= fs::MAX_IN_FLIGHT
                    || !requests.admit(&request)
                    || request.data_len() != bytes.len()
                {
                    return Err("Invalid or excess volume requests");
                }
                let local = session.local.as_ref().ok_or("No directory binding")?;
                wire::send(&mut self.io, local.handle, &request, &bytes)?;
                session.pending.push_back(request);
                Ok(())
            }
            Packet::CatalogReply { volumes }
                if matches!(session.phase, Phase::Catalog) && wire::valid_catalog(&volumes) =>
            {
                self.catalogs.insert(session.peer.clone(), volumes.clone());
                if let Some(device) = self.devices.iter_mut().find(|d| d.alias == session.peer)
                    && matches!(device.failure, Some(ConnectFailure::Unavailable))
                {
                    device.failure = None;
                }
                let Some(want) = &session.want else {
                    return Err("Catalogue listed");
                };
                let Some(offered) = volumes.into_iter().find(|offer| offer.id == want.volume)
                else {
                    self.notice = NOT_OFFERED.into();
                    return Err("No matching offer");
                };
                if self.is_attached(&session.peer, &offered.id) {
                    return Err("This volume is already attached");
                }
                wire::send(
                    &mut self.io,
                    session.link.handle,
                    &Packet::Open {
                        volume: offered.id.clone(),
                    },
                    &[],
                )?;
                session.phase = Phase::Open(offered);
                Ok(())
            }
            Packet::Opened { epoch, access } if epoch != 0 => {
                let Phase::Open(offered) = &session.phase else {
                    return Err("Unexpected open reply");
                };
                let mut offered = offered.clone();
                offered.access = offered.access.limited_to(access);
                let want = session.want.as_ref().ok_or("Missing mount choice")?;
                let (method, args) = match &want.mount {
                    MountChoice::Choose => (
                        "start",
                        json!({"name":offered.label,"lane":lane,"volume":offered.id,"access":offered.access,"remember":false}),
                    ),
                    MountChoice::Resume { .. } if self.mount_grant_missing() => {
                        return Err(RESUME_PERMISSION_MISSING);
                    }
                    MountChoice::Resume { saved } => (
                        "resume",
                        json!({"saved":saved,"volume":offered.id,"lane":lane,"access":offered.access}),
                    ),
                };
                session.phase = Phase::Consent {
                    offered,
                    remote: epoch,
                    directory: fs::DirectoryStatus {
                        access: Some(access),
                        next_mount: Some(access),
                        draining: 0,
                    },
                };
                let wait = if method == "start" {
                    CONSENT_WAIT
                } else {
                    20_000
                };
                self.call(fs::MOUNTS, method, args, Task::Mount { lane }, wait)
            }
            Packet::Access { status } => self.publisher_access(session, status),
            Packet::Result { mut response } => {
                let Phase::Provider { remote, .. } = session.phase else {
                    return Err("The local provider is not active");
                };
                let mut request = session
                    .pending
                    .pop_front()
                    .ok_or("No matching filesystem request")?;
                let local_epoch = request.epoch;
                request.epoch = remote;
                if !response.matches(&request) || response.data_len() != bytes.len() {
                    return Err("Wrong volume epoch or reply");
                }
                response.epoch = local_epoch;
                let local = session.local.as_ref().ok_or("No provider pipe")?;
                wire::send(&mut self.io, local.handle, &response, &bytes)
            }
            Packet::Denied if matches!(session.phase, Phase::Open(_) | Phase::Catalog) => {
                self.notice = "The publisher refused access to that volume.".into();
                Err("The publisher declined this volume")
            }
            _ => Err("Unexpected volume frame"),
        }
    }

    fn publisher_access(
        &mut self,
        session: &mut Session,
        status: fs::DirectoryStatus,
    ) -> FResult<()> {
        let mount = match &mut session.phase {
            Phase::Consent { directory, .. } => {
                *directory = status;
                return Ok(());
            }
            Phase::Attach { mount, .. } | Phase::Provider { mount, .. } => *mount,
            _ => return Err("Unexpected publisher access status"),
        };
        let info = self.mounts.get_mut(&mount).ok_or("Missing mount state")?;
        info.directory = status;
        if let Some(volumes) = self.catalogs.get_mut(&session.peer) {
            if let Some(access) = status.next_mount {
                if let Some(volume) = volumes
                    .iter_mut()
                    .find(|volume| volume.id == info.offered.id)
                {
                    volume.access = access;
                }
            } else {
                volumes.retain(|volume| volume.id != info.offered.id);
            }
        }
        Ok(())
    }

    fn source_reply(
        &mut self,
        session: &mut Session,
        response: fs::Response,
        bytes: &[u8],
    ) -> FResult<()> {
        if !matches!(session.phase, Phase::Source { ready: true, .. }) {
            return Err("The directory is not attached");
        }
        let request = session
            .pending
            .pop_front()
            .ok_or("No matching directory request")?;
        if !response.matches(&request) || response.data_len() != bytes.len() {
            return Err("Wrong directory epoch or reply");
        }
        wire::send(
            &mut self.io,
            session.link.handle,
            &Packet::Result { response },
            bytes,
        )
    }

    fn kernel_request(
        &mut self,
        session: &mut Session,
        mut request: fs::Request,
        bytes: &[u8],
    ) -> FResult<()> {
        let Phase::Provider {
            remote, requests, ..
        } = &mut session.phase
        else {
            return Err("The local mount has not attached");
        };
        if session.pending.len() >= fs::MAX_IN_FLIGHT
            || !requests.admit(&request)
            || request.data_len() != bytes.len()
        {
            return Err("Invalid or excess provider requests");
        }
        session.pending.push_back(request.clone());
        request.epoch = *remote;
        wire::send(
            &mut self.io,
            session.link.handle,
            &Packet::Operation { request },
            bytes,
        )
    }

    fn disconnect(&mut self, lane: u64, mut session: Session) {
        self.io.close(session.link.handle);
        if let Some(pipe) = session.local.take() {
            self.io.close(pipe.handle);
        }
        let _ = self.call(
            PEERS,
            fs::CLOSE_DUPLEX,
            json!({"lane":lane}),
            Task::Ignore,
            5_000,
        );
        if let Phase::Attach { mount, .. } | Phase::Provider { mount, .. } = session.phase {
            if let Some(info) = self.mounts.get_mut(&mount) {
                info.status.state = fs::MountState::Disconnected;
                info.status.path = fs::ConnectionPath::Unknown;
            }
            self.inspect(mount);
        }
    }

    fn load_shares(&mut self, restore: bool) {
        if self.directory_supported && !self.calls.values().any(|task| matches!(task, Task::Shares))
        {
            let _ = self.call(
                fs::DIRECTORIES,
                "list",
                json!({"restore":restore}),
                Task::Shares,
                15_000,
            );
        }
    }

    fn load_saved(&mut self) {
        if self.mount_supported && !self.calls.values().any(|task| matches!(task, Task::Saved)) {
            let _ = self.call(fs::MOUNTS, "saved", json!({}), Task::Saved, 5_000);
        }
    }

    fn request_devices(&mut self) {
        if self.mount_supported
            && !self
                .calls
                .values()
                .any(|task| matches!(task, Task::Devices))
        {
            let _ = self.call(PEERS, "list", json!({}), Task::Devices, 5_000);
        }
    }

    fn background(&mut self) {
        self.ticks = self.ticks.wrapping_add(1);
        // Background turns come every 10 s with nothing saved and every 2.5 s with saved mounts: ask every 10 s.
        if self.unsupported()
            && self.probe_retries < MAX_BACKGROUND_PROBES
            && (self.saved.is_empty() || self.ticks.is_multiple_of(REPROBE_TICKS))
        {
            self.probe_retries += 1;
            self.reprobe();
        }
        self.request_devices();
        self.refresh_mounts();
        if self.ticks.is_multiple_of(6) {
            self.load_saved();
        }
    }

    fn mount_grant_missing(&self) -> bool {
        self.readiness
            .missing(None, HOST, fs::MOUNT_PROVIDE)
            .is_some()
    }

    fn devices_result(&mut self, value: Value) {
        let Value::Array(entries) = value else { return };
        let mut previous = std::mem::take(&mut self.devices);
        self.devices = entries
            .into_iter()
            .take(64)
            .filter_map(|mut entry| {
                let alias = entry["device"].as_str()?.to_owned();
                let name = entry["name"].as_str()?.chars().take(100).collect();
                let online = entry["online"] == true;
                let missing: Option<Vec<Permission>> =
                    serde_json::from_value(entry["missing_permissions"].take()).ok();
                // Going offline or losing visibility ends the old duplex route. On the same route, only
                // restoration of the *named* local grant clears its denial; unrelated settings do not.
                let failure = previous
                    .iter_mut()
                    .find(|d| online && d.online && d.alias == alias)
                    .and_then(|d| match d.failure.take() {
                        Some(ConnectFailure::Missing(p))
                            if d.missing.as_ref().is_none_or(|old| old.contains(&p))
                                && missing.as_ref().is_some_and(|new| !new.contains(&p)) =>
                        {
                            None
                        }
                        failure => failure,
                    });
                Some(Device {
                    alias,
                    name,
                    online,
                    missing,
                    failure,
                })
            })
            .collect();
        self.device_page = self.device_page.min(self.last_device_page());
        self.catalogs.retain(|alias, _| {
            self.devices
                .iter()
                .any(|device| &device.alias == alias && device.online)
        });
        let can_restore = !self.mount_grant_missing();
        let online: Vec<_> = self
            .devices
            .iter()
            .filter(|d| {
                d.online
                    && !d
                        .failure
                        .as_ref()
                        .is_some_and(ConnectFailure::stops_retries)
            })
            .map(|d| d.alias.clone())
            .collect();
        for peer in online {
            if self
                .calls
                .values()
                .any(|task| matches!(task, Task::Connect { peer: pending, .. } if pending == &peer))
                || self.sessions.values().any(|session| {
                    session.peer == peer
                        && matches!(
                            session.phase,
                            Phase::Dial
                                | Phase::Catalog
                                | Phase::Open(_)
                                | Phase::Consent { .. }
                                | Phase::Attach { .. }
                        )
                })
            {
                continue;
            }
            let remembered = self
                .saved
                .values()
                .filter(|mount| {
                    can_restore
                        && mount.device.as_ref() == Some(&peer)
                        && !self.paused.contains(&mount.id)
                        && !self.blocked.contains_key(&mount.id)
                        // The provider can close before Unmount answers. The
                        // pending call fences this saved mount on every exit.
                        && !self.calls.values().any(|task| {
                            matches!(task, Task::Unmount { saved: Some(pending), .. } if pending == &mount.id)
                        })
                        && self
                            .retried
                            .get(&mount.id)
                            .is_none_or(|last| self.ticks.wrapping_sub(*last) >= 3)
                        && !self.is_attached(&peer, &mount.volume)
                })
                // The one tried longest ago, and first one never tried: a mount that keeps failing slowly cannot
                // keep the others of the same device from being restored.
                .max_by_key(|mount| {
                    self.retried
                        .get(&mount.id)
                        .map_or((true, 0), |last| (false, self.ticks.wrapping_sub(*last)))
                })
                .cloned();
            if let Some(saved) = remembered {
                self.retried.insert(saved.id.clone(), self.ticks);
                let _ = self.browse(
                    peer,
                    Some(Want {
                        volume: saved.volume,
                        mount: MountChoice::Resume { saved: saved.id },
                    }),
                );
            } else if self.rescan
                || !self.catalogs.contains_key(&peer)
                    && self
                        .tried
                        .get(&peer)
                        .is_none_or(|at| self.ticks.wrapping_sub(*at) >= 6)
            {
                let _ = self.browse(peer, None);
            }
        }
        self.rescan = false;
    }

    fn is_attached(&self, alias: &str, volume: &VolumeId) -> bool {
        self.mounts.values().any(|mounted| {
            mounted.peer == alias && mounted.offered.id == *volume && active(mounted.status.state)
        })
    }

    fn browse(&mut self, peer: String, want: Option<Want>) -> FResult<()> {
        if self.sessions.len() >= wire::MAX_SESSIONS
            || want.is_some()
                && self
                    .mounts
                    .values()
                    .filter(|mount| active(mount.status.state))
                    .count()
                    >= wire::MAX_MOUNTS
        {
            return Err("Too many mounts or volume sessions");
        }
        self.tried.insert(peer.clone(), self.ticks);
        self.call(
            PEERS,
            fs::OPEN_DUPLEX,
            json!({"device":peer,"service":SERVICE,"version":1}),
            Task::Connect { peer, want },
            8_000,
        )
    }

    fn inspect(&mut self, mount: u64) {
        if self
            .mounts
            .get(&mount)
            .is_some_and(|info| !info.host_record_gone)
            && !self
                .calls
                .values()
                .any(|task| matches!(task, Task::Inspect { mount: pending } if *pending == mount))
        {
            let _ = self.call(
                fs::MOUNTS,
                "state",
                json!({"mount":mount}),
                Task::Inspect { mount },
                5_000,
            );
        }
    }

    fn refresh_mounts(&mut self) {
        let mounts: Vec<_> = self.mounts.keys().copied().collect();
        for mount in mounts {
            self.inspect(mount);
        }
    }

    fn support_notice(&mut self) {
        self.notice = if self.mount_supported || self.directory_supported {
            "Share folders of this device, and mount folders other devices share."
        } else {
            "Publishing and mounting are unavailable on this device."
        }
        .into();
    }

    fn page_event(&mut self, event: &Value) {
        let id = event["id"].as_str().unwrap_or("");
        if event["t"] == "press"
            && let Err(why) = self.press(id)
        {
            self.notice = why.into();
        } else if event["t"] == "toggle"
            && let Err(why) = self.remember(id, event["on"] == true)
        {
            self.notice = why.into();
        } else if event["t"] == "select"
            && let Err(why) = self.select_access(id, &event["option"])
        {
            self.notice = why.into();
        }
        self.ticks = self.ticks.wrapping_add(1);
        if self.ticks.is_multiple_of(REPROBE_TICKS) {
            self.reprobe();
        }
        if self.ticks.is_multiple_of(6) {
            self.rescan = true;
            self.load_shares(false);
        }
        self.request_devices();
        self.refresh_mounts();
    }

    /// Keeps or drops the remembered approval of one live share or mount; keeping it asks the person in the app.
    fn remember(&mut self, id: &str, on: bool) -> FResult<()> {
        if let Some(volume) = scope_after(id, "remember-share-").filter(|id| {
            self.pubs
                .get(id)
                .is_some_and(|share| share.directory.is_some())
        }) {
            self.call(
                fs::DIRECTORIES,
                fs::REMEMBER,
                json!({"volume":volume,"remember":on}),
                Task::ChangeShare,
                CONSENT_WAIT,
            )
        } else if let Some(mount) = id
            .strip_prefix("remember-mount-")
            .and_then(|id| id.parse::<u64>().ok())
            .filter(|mount| self.mounts.contains_key(mount))
        {
            self.call(
                fs::MOUNTS,
                fs::REMEMBER,
                json!({"mount":mount,"remember":on}),
                Task::RememberMount { mount },
                CONSENT_WAIT,
            )
        } else {
            Ok(())
        }
    }

    fn select_access(&mut self, id: &str, choice: &Value) -> FResult<()> {
        let Some(volume) = scope_after(id, "access-") else {
            return Ok(());
        };
        if self
            .pubs
            .get(&volume)
            .is_none_or(|share| share.directory.is_none())
        {
            return Err("This folder is no longer available.");
        }
        let level: fs::ShareLevel = parse(choice)?;
        self.call(
            fs::DIRECTORIES,
            fs::SET_LEVEL,
            json!(fs::ShareLevelRequest { volume, level }),
            Task::ChangeShare,
            CONSENT_WAIT,
        )
    }

    /// Last catalogue page after the host has added or removed visible devices.
    fn last_device_page(&self) -> usize {
        self.devices.len().saturating_sub(1) / DEVICES_PER_PAGE
    }

    fn press(&mut self, id: &str) -> FResult<()> {
        if id == "add-share" && self.directory_supported {
            self.call(
                fs::DIRECTORIES,
                "choose",
                json!({"remember":false}),
                Task::Chosen,
                CONSENT_WAIT,
            )?;
            self.notice = "Choose a folder in the app dialog.".into();
        } else if id == "previous-devices" {
            self.device_page = self.device_page.saturating_sub(1);
        } else if id == "next-devices" {
            self.device_page = (self.device_page + 1).min(self.last_device_page());
        } else if id == "rescan" {
            self.rescan = true;
            self.blocked.clear();
            self.retried.clear();
            for device in &mut self.devices {
                device.failure = None;
            }
            self.reprobe();
            self.load_saved();
            self.load_shares(false);
        } else if let Some(volume) =
            scope_after(id, "open-share-").filter(|id| self.pubs.contains_key(id))
        {
            self.call(
                fs::DIRECTORIES,
                fs::REVEAL,
                json!({"volume":volume}),
                Task::Reveal,
                15_000,
            )?;
        } else if let Some(mount) = id
            .strip_prefix("open-mount-")
            .and_then(|id| id.parse::<u64>().ok())
            && self.mounts.contains_key(&mount)
        {
            self.call(
                fs::MOUNTS,
                fs::REVEAL,
                json!({"mount":mount}),
                Task::Reveal,
                15_000,
            )?;
        } else if let Some(saved) =
            scope_after(id, "open-saved-").filter(|id| self.saved.contains_key(id))
        {
            self.call(
                fs::MOUNTS,
                fs::REVEAL,
                json!({"saved":saved}),
                Task::Reveal,
                15_000,
            )?;
        } else if let Some(mount) = id.strip_prefix("unmount-").and_then(|id| id.parse().ok())
            && let Some(info) = self.mounts.get(&mount)
        {
            self.call(
                fs::MOUNTS,
                "unmount",
                json!({"mount":mount}),
                Task::Unmount {
                    mount,
                    saved: info.saved.clone(),
                },
                12_000,
            )?;
        } else if let Some(saved) =
            scope_after(id, "forget-mount-").filter(|id| self.saved.contains_key(id))
        {
            self.call(
                fs::MOUNTS,
                "forget",
                json!({"saved":saved}),
                Task::ForgetMount { saved },
                5_000,
            )?;
        } else if let Some(saved) =
            scope_after(id, "retry-mount-").filter(|id| self.saved.contains_key(id))
        {
            self.paused.remove(&saved);
            self.blocked.remove(&saved);
            self.retried.remove(&saved);
            if let Some(peer) = self
                .saved
                .get(&saved)
                .and_then(|mount| mount.device.as_deref())
                && let Some(device) = self.devices.iter_mut().find(|d| d.alias == peer)
            {
                device.failure = None;
            }
        } else if let Some((method, volume)) = [
            ("stop-", "revoke"),
            ("stop-now-", fs::STOP_NOW),
            ("forget-share-", "forget"),
        ]
        .into_iter()
        .find_map(|(prefix, method)| scope_after(id, prefix).map(|id| (method, id)))
        .filter(|(_, id)| self.pubs.contains_key(id))
        {
            self.call(
                fs::DIRECTORIES,
                method,
                json!({"volume":volume}),
                Task::ChangeShare,
                5_000,
            )?;
        } else if let Some(chosen) = id.strip_prefix("mount-") {
            // The button names a place in the device list, which can change before the press arrives.
            let offer = chosen.split_once('-').and_then(|(device, volume)| {
                let device = self.devices.get_mut(device.parse::<usize>().ok()?)?;
                let volume = VolumeId::try_from(volume.to_owned()).ok()?;
                (device.online
                    && self
                        .catalogs
                        .get(&device.alias)
                        .is_some_and(|volumes| volumes.iter().any(|offer| offer.id == volume)))
                .then(|| {
                    device.failure = None;
                    (device.alias.clone(), volume)
                })
            });
            let Some((alias, volume)) = offer else {
                return Err(NOT_OFFERED);
            };
            self.browse(
                alias,
                Some(Want {
                    volume,
                    mount: MountChoice::Choose,
                }),
            )?;
            self.notice = "Choose an empty local folder in the app dialog.".into();
        }
        Ok(())
    }

    /// What a remembered mount that is not running waits for before it is restored.
    fn restore_wait<'a>(&'a self, id: &ScopeId, saved: &fs::SavedMount) -> &'a str {
        if self.paused.contains(id) {
            "unmounted for this run"
        } else if saved.device.is_none() {
            "the paired device is no longer available to Volume"
        } else if let Some(why) = self.blocked.get(id) {
            why
        } else if self.mount_grant_missing() {
            RESUME_PERMISSION_MISSING
        } else if self
            .catalogs
            .get(saved.device.as_deref().unwrap_or(""))
            .is_some_and(|offers| !offers.iter().any(|offer| offer.id == saved.volume))
        {
            "the device does not offer this volume"
        } else {
            "waiting for the publisher and its volume"
        }
    }

    fn summary(&self) -> String {
        if let Some(only) = self
            .mounts
            .values()
            .next()
            .filter(|_| self.mounts.len() == 1)
        {
            format!(
                "{}: {}. Connection: {}.",
                only.offered.label,
                current_mount_state(only),
                connection(only.status.path)
            )
        } else {
            format!(
                "{} mount records and {} publications. Open the Volume page for each state.",
                self.mounts.len(),
                self.pubs.len()
            )
        }
    }

    fn view(&self) -> Value {
        let mut local = vec![heading("Shared from this device")];
        if self.directory_supported {
            if self.pubs.is_empty() {
                local.push(muted(
                    "No folders are shared. Access requires your approval and a device permission.",
                ));
            }
            for share in self.pubs.values() {
                let state = match share.state {
                    fs::ShareState::Ready => share.level.access().map_or("off", mode),
                    fs::ShareState::Unavailable => {
                        "unavailable: the original folder could not be verified"
                    }
                };
                // Where the folder is on this device tells two folders of the same name apart.
                let mut folder = vec![text(share.location.as_deref().unwrap_or(&share.label))];
                folder.push(muted(&format!("{} · {state}", share.label)));
                if share.directory.is_some() {
                    folder.push(access_segments(&share.volume, share.level));
                }
                let mut row = Vec::new();
                if share.location.is_some() {
                    row.push(button(
                        format!("open-share-{}", share.volume.as_str()),
                        "Open",
                    ));
                }
                for (files, then) in [
                    (share.draining.read_only, "read-only"),
                    (share.draining.stops, "stops"),
                ] {
                    if files != 0 {
                        row.push(finishing(files, then));
                    }
                }
                if share.draining.read_only != 0 || share.draining.stops != 0 {
                    row.push(button(
                        format!("stop-now-{}", share.volume.as_str()),
                        "Stop now",
                    ));
                }
                if share.directory.is_some() {
                    row.push(button(
                        format!("stop-{}", share.volume.as_str()),
                        "Stop sharing",
                    ));
                }
                if share.directory.is_some() {
                    row.push(toggle(
                        format!("remember-share-{}", share.volume.as_str()),
                        "Remember",
                        share.remembered,
                    ));
                } else if share.remembered {
                    row.push(button(
                        format!("forget-share-{}", share.volume.as_str()),
                        "Forget",
                    ));
                }
                if !row.is_empty() {
                    folder.push(rows(row));
                }
                local.push(json!({"k":"column","children":folder}));
            }
            local.push(button("add-share", "Share a folder…"));
        } else {
            local.push(muted(
                "Sharing a live folder is unavailable on this system.",
            ));
        }
        let mut remote = vec![heading("Shared by other devices")];
        if self.mount_supported {
            let first = self.device_page * DEVICES_PER_PAGE;
            for (
                index,
                Device {
                    alias,
                    name,
                    online,
                    failure,
                    ..
                },
            ) in self
                .devices
                .iter()
                .enumerate()
                .skip(first)
                .take(DEVICES_PER_PAGE)
            {
                remote.push(text(name));
                if !online {
                    remote.push(muted("This device is offline."));
                }
                let has_mount = self.mounts.values().any(|mount| &mount.peer == alias);
                let listed = self.catalogs.get(alias);
                if let Some(why) = failure.as_ref().and_then(ConnectFailure::refusal_notice) {
                    remote.push(muted(&why));
                } else if *online && listed.is_none_or(Vec::is_empty) && !has_mount {
                    remote.push(muted(if listed.is_some() {
                        "Shares nothing with this device."
                    } else if failure.is_some() {
                        "Volume is not answering on this device."
                    } else {
                        "Reading the list…"
                    }));
                }
                for offered in listed.into_iter().flatten() {
                    if self.is_attached(alias, &offered.id) {
                        continue;
                    }
                    remote.push(rows(vec![
                        text(&format!("{} · {}", offered.label, mode(offered.access))),
                        button(format!("mount-{index}-{}", offered.id.as_str()), "Mount…"),
                    ]));
                }
            }
            if self.last_device_page() != 0 {
                let mut pages = Vec::new();
                if self.device_page != 0 {
                    pages.push(button("previous-devices", "Previous devices"));
                }
                pages.push(muted(&format!(
                    "Devices {}–{} of {}",
                    first + 1,
                    (first + DEVICES_PER_PAGE).min(self.devices.len()),
                    self.devices.len()
                )));
                if self.device_page < self.last_device_page() {
                    pages.push(button("next-devices", "Next devices"));
                }
                remote.push(rows(pages));
            }
            for (&id, mount) in &self.mounts {
                let place = mount.status.location.as_deref().unwrap_or("");
                remote.push(text(if place.is_empty() {
                    &mount.offered.label
                } else {
                    place
                }));
                let mut row = Vec::new();
                remote.push(muted(&format!(
                    "{} · {} · {}",
                    mount.offered.label,
                    current_mount_state(mount),
                    connection(mount.status.path)
                )));
                if !place.is_empty() {
                    row.push(button(format!("open-mount-{id}"), "Open"));
                }
                if running(mount.status.state) {
                    if mount.directory.draining != 0 {
                        row.push(finishing(
                            mount.directory.draining,
                            if mount.directory.access.is_some() {
                                "read-only"
                            } else {
                                "stops"
                            },
                        ));
                    } else if mount.directory.access.is_some()
                        && mount.directory.next_mount == Some(fs::Access::ReadWrite)
                        && current_mount_state(mount) != "mounted read-write"
                    {
                        row.push(muted(
                            "Read and write is available the next time you mount.",
                        ));
                    } else if mount.directory.access.is_none() {
                        row.push(muted(
                            "Access is off for this attachment. Unmount before mounting again.",
                        ));
                    }
                }
                if running(mount.status.state) {
                    row.push(toggle(
                        format!("remember-mount-{id}"),
                        "Remember",
                        mount.saved.is_some(),
                    ));
                } else if !active(mount.status.state)
                    && let Some(saved_id) = &mount.saved
                    && let Some(saved) = self.saved.get(saved_id)
                {
                    // Ended but remembered: say what its restore waits for, on this one row.
                    row.push(muted(self.restore_wait(saved_id, saved)));
                    if self.paused.contains(saved_id) || self.blocked.contains_key(saved_id) {
                        row.push(button(
                            format!("retry-mount-{}", saved_id.as_str()),
                            "Retry",
                        ));
                    }
                    row.push(button(
                        format!("forget-mount-{}", saved_id.as_str()),
                        "Forget",
                    ));
                }
                if mount.status.state != fs::MountState::Starting {
                    row.push(button(format!("unmount-{id}"), "Unmount"));
                }
                remote.push(rows(row));
            }
            // A remembered mount that has its own row above is shown there once, not again here.
            let mut heading_shown = false;
            for (id, saved) in &self.saved {
                if self
                    .mounts
                    .values()
                    .any(|mount| mount.saved.as_ref() == Some(id))
                {
                    continue;
                }
                if !heading_shown {
                    remote.push(heading("Remembered mounts"));
                    heading_shown = true;
                }
                remote.push(text(saved.location.as_deref().unwrap_or(&saved.label)));
                remote.push(muted(&format!(
                    "{} · {}",
                    saved.label,
                    self.restore_wait(id, saved)
                )));
                let mut row = Vec::new();
                if saved.location.is_some() {
                    row.push(button(format!("open-saved-{}", id.as_str()), "Open"));
                }
                if self.paused.contains(id) || self.blocked.contains_key(id) {
                    row.push(button(format!("retry-mount-{}", id.as_str()), "Retry"));
                }
                row.push(button(format!("forget-mount-{}", id.as_str()), "Forget"));
                remote.push(rows(row));
            }
            if self.devices.is_empty() {
                remote.push(muted("No paired device is available for this extension."));
            }
            remote.push(button("rescan", "Refresh lists"));
        } else {
            remote.push(muted(
                "Mounting needs Linux, the packaged FUSE adapter and working FUSE access.",
            ));
        }
        let column = |children: Vec<Value>| json!({"k":"box","style":{"width":{"unit":"px","value":340},"gap":12},"children":children});
        let page = json!({"k":"column","children":[text(&self.notice),
            {"k":"box","style":{"horizontal":true,"wrap":true,"gap":24},"children":[column(local), column(remote)]}]});
        json!({"k":"interval","id":"mount-state","milliseconds":2500,"child":page})
    }
}

fn remembered(session: &Session) -> Option<&ScopeId> {
    match &session.want.as_ref()?.mount {
        MountChoice::Resume { saved } => Some(saved),
        MountChoice::Choose => None,
    }
}
fn active(state: fs::MountState) -> bool {
    state == fs::MountState::Starting || running(state)
}

fn running(state: fs::MountState) -> bool {
    matches!(
        state,
        fs::MountState::MountedReadOnly | fs::MountState::MountedReadWrite
    )
}
fn parse<T: peersus_api::serde::de::DeserializeOwned>(value: &Value) -> FResult<T> {
    serde_json::from_value(value.clone()).map_err(|_| "Invalid filesystem details from the host")
}
fn scope_after(value: &str, prefix: &str) -> Option<ScopeId> {
    ScopeId::try_from(value.strip_prefix(prefix)?.to_owned()).ok()
}
fn number(value: &Value, key: &str) -> FResult<u64> {
    value[key]
        .as_u64()
        .filter(|id| *id != 0)
        .ok_or("Invalid filesystem reference")
}
fn ok() -> Outcome {
    Outcome::ok(json!({}))
}
fn refused(reason: &'static str) -> Outcome {
    Outcome::error("refused", reason)
}
fn mode(access: fs::Access) -> &'static str {
    if access.writable() {
        "read-write"
    } else {
        "read-only"
    }
}
fn text(value: &str) -> Value {
    json!({"k":"text","text":value})
}
fn heading(value: &str) -> Value {
    json!({"k":"text","text":value,"tone":"title"})
}
fn muted(value: &str) -> Value {
    json!({"k":"text","text":value,"tone":"muted"})
}
fn button(id: impl AsRef<str>, label: &str) -> Value {
    json!({"k":"button","id":id.as_ref(),"label":label})
}
fn rows(children: Vec<Value>) -> Value {
    json!({"k":"box","style":{"horizontal":true,"wrap":true,"gap":8},"children":children})
}
fn toggle(id: String, label: &str, on: bool) -> Value {
    json!({"k":"toggle","id":id,"label":label,"on":on})
}

fn access_segments(volume: &ScopeId, chosen: fs::ShareLevel) -> Value {
    let options = [
        (fs::ShareLevel::Off, "off", "Off"),
        (fs::ShareLevel::ReadOnly, "read-only", "Read"),
        (fs::ShareLevel::ReadWrite, "read-write", "Read and write"),
    ];
    let chosen = options
        .iter()
        .find(|(level, _, _)| *level == chosen)
        .map_or("off", |(_, id, _)| id);
    json!(Node::Segments {
        id: format!("access-{}", volume.as_str()),
        options: options
            .into_iter()
            .map(|(_, id, label)| ChoiceOption {
                id: id.into(),
                label: label.into()
            })
            .collect(),
        chosen: chosen.to_owned(),
    })
}

fn finishing(files: u16, then: &str) -> Value {
    let files_word = if files == 1 { "file" } else { "files" };
    muted(&format!("Finishing {files} {files_word}, then {then}"))
}

fn current_mount_state(mount: &Mounted) -> &'static str {
    if !running(mount.status.state) {
        return mount_state(mount.status.state);
    }
    match mount.directory.access {
        Some(access) if access.writable() && mount.offered.access.writable() => {
            "mounted read-write"
        }
        Some(_) => "mounted read-only",
        None => "mounted; access is off",
    }
}

fn mount_state(state: fs::MountState) -> &'static str {
    match state {
        fs::MountState::Starting => "starting",
        fs::MountState::MountedReadOnly => "mounted read-only",
        fs::MountState::MountedReadWrite => "mounted read-write",
        fs::MountState::Disconnected => "disconnected; writes are blocked",
        fs::MountState::Revoked => "access revoked; writes are blocked",
        fs::MountState::Unavailable => "unavailable; writes are blocked",
        fs::MountState::Unmounted => "unmounted",
    }
}
fn connection(path: fs::ConnectionPath) -> &'static str {
    match path {
        fs::ConnectionPath::Direct => "direct",
        fs::ConnectionPath::Relay => "relay",
        fs::ConnectionPath::Unknown => "path unknown",
    }
}

#[cfg(test)]
mod tests;
