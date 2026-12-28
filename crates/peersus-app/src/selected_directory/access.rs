//! One binding's policy. Changing it never waits on the filesystem or on a guest.
use peersus_api::filesystem::{
    Access, DRAIN_IDLE_SECONDS, DirectoryStatus, Fault, MAX_OPEN_FILES as MAX_FILES, Op, ShareLevel,
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    time::Duration,
};
use tokio::{sync::watch, time::Instant};

use super::OpenFile;

const DRAIN_IDLE: Duration = Duration::from_secs(DRAIN_IDLE_SECONDS);

#[derive(Clone, Copy)]
enum HandleOp {
    Read,
    Write,
    Finish,
}

#[derive(Clone, Copy)]
pub(super) struct Intent {
    write: bool,
    handle: Option<(u64, u64, HandleOp)>,
}

impl From<&Op> for Intent {
    fn from(op: &Op) -> Self {
        let handle = match *op {
            Op::Read { inode, handle, .. } => Some((inode, handle, HandleOp::Read)),
            Op::Write { inode, handle, .. } => Some((inode, handle, HandleOp::Write)),
            Op::Flush { inode, handle }
            | Op::Fsync { inode, handle, .. }
            | Op::Release { inode, handle } => Some((inode, handle, HandleOp::Finish)),
            // Even with a handle, setattr is a new mutation, not progress of a transfer.
            _ => None,
        };
        Self {
            write: op.requires_write(),
            handle,
        }
    }
}

#[derive(Clone, Copy)]
enum Window {
    Open,
    Draining(Instant),
    Ended,
}

impl Window {
    fn deadline(self) -> Option<Instant> {
        match self {
            Self::Draining(deadline) => Some(deadline),
            _ => None,
        }
    }

    fn continues(self, now: Instant) -> Result<bool, Fault> {
        match self {
            Self::Open => Ok(false),
            Self::Draining(deadline) if now < deadline => Ok(true),
            _ => Err(Fault::Io),
        }
    }

    fn narrow(&mut self, now: Instant, withdrawn: bool) {
        *self = match (*self, withdrawn) {
            (Self::Open, true) => Self::Draining(now + DRAIN_IDLE),
            (Self::Draining(_), false) => Self::Open,
            _ => *self,
        };
    }
}

struct Handle {
    file: OpenFile,
    read: Option<Window>,
    write: Option<Window>,
}

impl Handle {
    fn new(file: OpenFile) -> Self {
        Self {
            read: file.mode.readable().then_some(Window::Open),
            write: file.mode.writable().then_some(Window::Open),
            file,
        }
    }

    fn windows(&self) -> impl Iterator<Item = Window> {
        self.read.into_iter().chain(self.write)
    }

    fn deadline(&self) -> Option<Instant> {
        self.windows().filter_map(Window::deadline).min()
    }

    fn expire(&mut self, now: Instant) -> bool {
        for window in self.read.iter_mut().chain(self.write.iter_mut()) {
            if window.deadline().is_some_and(|deadline| deadline <= now) {
                *window = Window::Ended;
            }
        }
        self.windows().all(|window| matches!(window, Window::Ended))
    }

    fn continues(&self, op: HandleOp, now: Instant) -> Result<bool, Fault> {
        let window = match op {
            HandleOp::Read => self.read,
            HandleOp::Write => self.write,
            HandleOp::Finish => {
                // Sync, flush and close apply to the handle while either side is still usable.
                let mut open = false;
                for window in self.windows() {
                    if let Ok(draining) = window.continues(now) {
                        if draining {
                            return Ok(true);
                        }
                        open = true;
                    }
                }
                return open.then_some(false).ok_or(Fault::Io);
            }
        };
        window.map_or(Ok(false), |window| window.continues(now))
    }
}

#[derive(Clone)]
pub(crate) struct DirectoryAccess(watch::Sender<Rules>);

pub(crate) struct Rules {
    level: ShareLevel,
    device: Option<Access>,
    ceiling: Access,
    retired: bool,
    files: HashMap<u64, Handle>,
    // Keep only enough finished references for the most recent quota of opened files.
    aborted: VecDeque<(u64, u64)>,
}

impl Rules {
    pub(crate) fn snapshot(&self) -> (DirectoryStatus, Option<Instant>, bool) {
        let draining = self.files.values().filter_map(Handle::deadline);
        let status = DirectoryStatus {
            access: self.access(),
            next_mount: self.level.effective(self.device),
            draining: draining.clone().count() as u16,
        };
        (status, draining.min(), self.retired)
    }

    fn access(&self) -> Option<Access> {
        if self.retired {
            return None;
        }
        self.level
            .effective(self.device)
            .map(|access| access.limited_to(self.ceiling))
    }

    fn retire(&mut self) {
        if self.files.is_empty() && self.access().is_none() {
            self.retired = true;
        }
    }

    fn end_files(&mut self, mut end: impl FnMut(&mut Handle) -> bool) {
        self.files.retain(|&handle, file| {
            if end(file) {
                if self.aborted.len() == MAX_FILES {
                    self.aborted.pop_front();
                }
                self.aborted.push_back((file.file.inode, handle));
                return false;
            }
            true
        });
        self.retire();
    }

    fn authorize(&self, intent: Intent, now: Instant) -> Result<(), Fault> {
        if let Some((inode, handle, op)) = intent.handle {
            if self.aborted.contains(&(inode, handle)) {
                return Err(Fault::Io);
            }
            if let Some(file) = self.files.get(&handle)
                && file.file.inode == inode
                && file.continues(op, now)?
            {
                return Ok(());
            }
        }
        match self.access() {
            None => Err(Fault::Access),
            Some(Access::ReadOnly) if intent.write => Err(Fault::ReadOnly),
            _ => Ok(()),
        }
    }
}

impl DirectoryAccess {
    pub(crate) fn new(level: ShareLevel, device: Option<Access>, ceiling: Access) -> Self {
        let (policy, _) = watch::channel(Rules {
            level,
            device,
            ceiling,
            retired: false,
            files: HashMap::new(),
            aborted: VecDeque::new(),
        });
        Self(policy)
    }

    pub(crate) fn subscribe(&self) -> watch::Receiver<Rules> {
        self.0.subscribe()
    }

    pub(crate) fn status(&self) -> DirectoryStatus {
        self.0.borrow().snapshot().0
    }

    pub(crate) fn set_level(&self, level: ShareLevel) {
        self.update(Instant::now(), |policy| policy.level = level);
    }

    pub(crate) fn set_device(&self, device: Option<Access>) {
        self.update(Instant::now(), |policy| policy.device = device);
    }

    fn update(&self, now: Instant, change: impl FnOnce(&mut Rules)) {
        self.modify(|policy| {
            policy.end_files(|file| file.expire(now));
            change(policy);
            let access = policy.access();
            for file in policy.files.values_mut() {
                if let Some(read) = &mut file.read {
                    read.narrow(now, access.is_none());
                }
                if let Some(write) = &mut file.write {
                    write.narrow(now, access != Some(Access::ReadWrite));
                }
            }
            policy.retire();
        });
    }

    fn modify(&self, change: impl FnOnce(&mut Rules)) {
        self.0.send_if_modified(|policy| {
            let before = policy.snapshot();
            change(policy);
            before != policy.snapshot()
        });
    }

    pub(crate) fn stop_now(&self) {
        self.modify(|policy| policy.end_files(|file| file.deadline().is_some()));
    }

    pub(crate) fn expire(&self, now: Instant) {
        self.modify(|policy| policy.end_files(|file| file.expire(now)));
    }

    pub(crate) fn check(&self, op: &Op) -> Result<(), Fault> {
        self.authorize(op.into())
    }

    pub(super) fn authorize(&self, intent: Intent) -> Result<(), Fault> {
        self.0.borrow().authorize(intent, Instant::now())
    }

    pub(super) fn opened(&self, intent: Intent, handle: u64, file: OpenFile) -> Result<(), Fault> {
        let mut result = Ok(());
        self.modify(|policy| {
            result = policy.authorize(intent, Instant::now()).and_then(|()| {
                if policy.files.len() >= MAX_FILES {
                    return Err(Fault::Busy);
                }
                policy.files.insert(handle, Handle::new(file));
                Ok(())
            });
        });
        result
    }

    pub(super) fn full(&self) -> bool {
        self.0.borrow().files.len() >= MAX_FILES
    }

    /// The files that are open, by node.
    pub(super) fn open_nodes(&self) -> HashSet<u64> {
        let policy = self.0.borrow();
        policy.files.values().map(|file| file.file.inode).collect()
    }

    pub(super) fn file(&self, inode: u64, handle: u64) -> Result<OpenFile, Fault> {
        let policy = self.0.borrow();
        policy
            .files
            .get(&handle)
            .map(|file| file.file)
            .filter(|file| file.inode == inode)
            .ok_or_else(|| {
                if policy.aborted.contains(&(inode, handle)) {
                    Fault::Io
                } else {
                    Fault::Stale
                }
            })
    }

    pub(super) fn remove(&self, handle: u64) {
        self.modify(|policy| {
            policy.files.remove(&handle);
            policy.retire();
        });
    }

    pub(super) fn retain(&self, keep: impl Fn(u64) -> bool) {
        self.modify(|policy| {
            policy.files.retain(|_, file| keep(file.file.inode));
            policy.retire();
        });
    }

    pub(super) fn progress(&self, intent: Intent, now: Instant) {
        if let Some((inode, handle, op)) = intent.handle {
            self.modify(|policy| {
                if let Some(file) = policy.files.get_mut(&handle)
                    && file.file.inode == inode
                {
                    let window = match op {
                        HandleOp::Read => &mut file.read,
                        HandleOp::Write => &mut file.write,
                        HandleOp::Finish => return,
                    };
                    if let Some(Window::Draining(deadline)) = window {
                        *deadline = now + DRAIN_IDLE;
                    }
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use peersus_api::filesystem::OpenMode;

    fn open(access: &DirectoryAccess, handle: u64, mode: OpenMode) {
        let file = OpenFile {
            inode: 2,
            mode,
            append: false,
        };
        let request = Op::Open {
            inode: file.inode,
            mode,
            append: false,
        };
        access.opened((&request).into(), handle, file).unwrap();
    }

    fn write(handle: u64) -> Op {
        Op::Write {
            inode: 2,
            handle,
            offset: 0,
            size: 1,
        }
    }

    #[test]
    fn only_a_handle_accepted_before_narrowing_can_drain_and_only_while_progressing() {
        let access = DirectoryAccess::new(
            ShareLevel::ReadWrite,
            Some(Access::ReadWrite),
            Access::ReadWrite,
        );
        open(&access, 1, OpenMode::Write);
        open(&access, 2, OpenMode::Write);
        open(&access, 3, OpenMode::Read);
        let now = Instant::now();
        access.update(now, |policy| policy.level = ShareLevel::ReadOnly);
        assert_eq!(access.status().draining, 2);
        let new_open = Op::Open {
            inode: 2,
            mode: OpenMode::Write,
            append: false,
        };
        assert_eq!(access.check(&new_open), Err(Fault::ReadOnly));
        assert_eq!(access.check(&write(3)), Err(Fault::ReadOnly));
        assert!(access.check(&write(1)).is_ok());
        access.progress((&write(1)).into(), now + DRAIN_IDLE / 2);
        access.expire(now + DRAIN_IDLE);
        assert_eq!(access.status().draining, 1);
        assert_eq!(access.check(&write(2)), Err(Fault::Io));
        assert!(access.check(&write(1)).is_ok());
        access.stop_now();
        assert_eq!(access.check(&write(1)), Err(Fault::Io));
        assert_eq!(access.status().draining, 0);
        assert_eq!(access.status().access, Some(Access::ReadOnly));
        assert!(access.file(2, 3).is_ok());
        access.set_device(None);
        assert_eq!(access.status().draining, 1);
        assert!(
            access
                .check(&Op::Read {
                    inode: 2,
                    handle: 3,
                    offset: 0,
                    size: 1
                })
                .is_ok()
        );
        assert_eq!(
            access.check(&Op::ReadDir { inode: 1, after: 0 }),
            Err(Fault::Access)
        );
        assert!(
            access
                .check(&Op::Release {
                    inode: 2,
                    handle: 3
                })
                .is_ok()
        );
        access.remove(3);
        assert!(access.subscribe().borrow().snapshot().2);
        assert_eq!(access.status().draining, 0);
    }

    #[test]
    fn reading_keeps_only_the_read_side_of_a_narrowed_handle_alive() {
        for level in [ShareLevel::ReadOnly, ShareLevel::Off] {
            let access = DirectoryAccess::new(
                ShareLevel::ReadWrite,
                Some(Access::ReadWrite),
                Access::ReadWrite,
            );
            open(&access, 1, OpenMode::ReadWrite);
            let read = Op::Read {
                inode: 2,
                handle: 1,
                offset: 0,
                size: 1,
            };
            let now = Instant::now();
            access.update(now, |policy| policy.level = level);
            assert!(access.check(&read).is_ok());
            access.progress((&read).into(), now + DRAIN_IDLE / 2);
            access.expire(now + DRAIN_IDLE);
            assert!(access.check(&read).is_ok());
            assert_eq!(access.check(&write(1)), Err(Fault::Io), "{level:?}");
            assert_eq!(
                access.status().draining,
                u16::from(level == ShareLevel::Off)
            );
            if level == ShareLevel::Off {
                access.expire(now + DRAIN_IDLE + DRAIN_IDLE / 2);
                assert_eq!(access.check(&read), Err(Fault::Io));
                assert!(access.subscribe().borrow().snapshot().2);
            }
        }
    }

    #[test]
    fn a_read_only_lane_stays_read_only_even_when_a_new_binding_can_write() {
        let access = DirectoryAccess::new(
            ShareLevel::ReadWrite,
            Some(Access::ReadOnly),
            Access::ReadOnly,
        );
        access.set_device(Some(Access::ReadWrite));
        assert_eq!(access.status().access, Some(Access::ReadOnly));
        assert_eq!(access.status().next_mount, Some(Access::ReadWrite));
        assert_eq!(access.check(&write(1)), Err(Fault::ReadOnly));
    }
}
