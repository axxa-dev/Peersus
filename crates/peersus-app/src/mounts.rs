//! Linux mount slots and trusted helper supervision. The provider does not supply a
//! path, program, mount flags, or an OS descriptor.
use peersus_api::{
    extension_data::ScopeId,
    filesystem::{Access, MAX_HEADER, OPERATION_SECONDS, Request, Response, Sequence},
};
use peersus_plugin::{
    frame,
    lease::{CLAIM_WAIT, End, Fence, Lease},
    transport::Stream,
};
use rustix::{
    fd::OwnedFd,
    fs::{self, CWD, Mode, OFlags, ResolveFlags},
};
use std::{
    io,
    os::unix::{fs::FileTypeExt, net::UnixStream as Socket},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::UnixStream,
    process::Command,
    sync::oneshot,
    time,
};

pub(crate) const MAX_MOUNTS: usize = 8;
pub(crate) const MOUNTS_PER_EXTENSION: usize = 4;
pub(crate) const ATTACH_WAIT: Duration = Duration::from_secs(8);
pub(crate) const BUSY: &str = "The filesystem is busy";
const NOT_ATTACHED: &str = "The filesystem is not attached";
const RESTORE_FAILED: &str = "Could not restore the chosen folder";
const RPC_WAIT: Duration = Duration::from_secs(OPERATION_SECONDS);
const MAX_SLOTS: usize = 64;
const SLOT_PREFIX: &str = "slot-";
const MOUNT_READY: u8 = peersus_api::filesystem::ATTACHED;
static SLOT_WORKERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
// Only blocking workers take this lock. A late revoked worker cannot replace the
// link after a newer worker has already published it.
static PUBLISH_SLOT: Mutex<()> = Mutex::new(());

mod locations;
pub(crate) use locations::{BAD_LOCATION, Resuming, choose_location, validate_location};
use locations::{
    discard_slots, forget_shown, note_shown, recoverable_slots, replace_location, restore_location,
};

#[derive(Clone)]
pub(crate) struct Tools {
    pub(crate) helper: PathBuf,
    pub(crate) fusermount: PathBuf,
}

impl Tools {
    pub(crate) fn find() -> Option<Self> {
        let fuse = std::fs::metadata("/dev/fuse").ok()?;
        if !fuse.file_type().is_char_device() {
            return None;
        }
        let helper = std::env::current_exe()
            .ok()?
            .parent()?
            .join(format!("peersus-mount{}", std::env::consts::EXE_SUFFIX));
        let fusermount = ["/usr/bin/fusermount3", "/run/wrappers/bin/fusermount3"]
            .into_iter()
            .map(PathBuf::from)
            .find(|path| runnable(path))?;
        runnable(&helper).then_some(Self { helper, fusermount })
    }
}

fn runnable(path: &Path) -> bool {
    std::fs::metadata(path)
        .is_ok_and(|info| info.is_file() && crate::private_fs::is_runnable(&info))
}

#[derive(Default)]
pub(crate) struct Details {
    slot: Option<PathBuf>,
    /// The person's chosen folder the mount is shown in, given back as an empty folder after a clean unmount.
    shown: Option<PathBuf>,
    pub(crate) running: bool,
    unmounting: bool,
    pub(crate) unmounted: bool,
    /// Its extension is gone: nobody is left to unmount it.
    pub(crate) abandoned: bool,
}

impl Details {
    /// The name of the slot the mount is attached behind, once it has one.
    pub(crate) fn slot_name(&self) -> Option<String> {
        self.slot
            .as_deref()?
            .file_name()?
            .to_str()
            .map(str::to_owned)
    }
}

pub(crate) struct Start {
    pub(crate) tools: Tools,
    pub(crate) base: PathBuf,
    pub(crate) location: PathBuf,
    pub(crate) remembered: Option<ScopeId>,
    pub(crate) previous: Option<PathBuf>,
    pub(crate) epoch: u64,
    pub(crate) access: Access,
    pub(crate) lease: Lease,
    pub(crate) parent: Option<Lease>,
    pub(crate) details: Arc<Mutex<Details>>,
    pub(crate) provider: oneshot::Receiver<Stream>,
}

pub(crate) async fn run(job: Start, on_publish: impl FnOnce() + Send) {
    let live = job.lease.clone();
    let details = job.details.clone();
    let fusermount = job.tools.fusermount.clone();
    let unsaved = job.remembered.is_none();
    let _fence = Fence::new(live.clone());
    let end = supervise(job, on_publish).await;
    live.end(end);
    let (unpublished, abandoned) = {
        let state = lock(&details);
        (
            (!state.running).then(|| state.slot.clone()).flatten(),
            unsaved && state.abandoned && state.running && !state.unmounted,
        )
    };
    if let Some(slot) = unpublished {
        // An early helper failure may have happened after attach but before the
        // chosen location was published.
        let _ = detach(&fusermount, &slot, true).await;
        let _ = tokio::fs::remove_dir(&slot).await;
    }
    if abandoned {
        // Nothing saved resumes it and nobody is left to unmount it: the chosen folder is given back now, with nothing
        // more detached. A slot something still holds attached keeps its link until a later start.
        let _ = release(live, details, None).await;
    }
}

async fn supervise(job: Start, on_publish: impl FnOnce()) -> End {
    let mut provider = tokio::select! {
        reason = ended(&job.lease, job.parent.as_ref()) => return reason,
        result = time::timeout(CLAIM_WAIT, job.provider) => match result {
            Ok(Ok(stream)) => stream,
            _ => return End::Disconnected,
        }
    };
    let Ok(permit) = SLOT_WORKERS.try_acquire() else {
        return End::Unavailable;
    };
    let slot = match time::timeout(
        ATTACH_WAIT,
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            Slot::prepare(&job.base, job.remembered.as_ref())
        }),
    )
    .await
    {
        Ok(Ok(Ok(slot))) => slot,
        _ => return End::Unavailable,
    };
    // The app owns the only live ends of these socket pairs. The helper has no listener,
    lock(&job.details).slot = Some(slot.mountpoint.clone());
    // bootstrap token or guest-controlled filesystem paths, and its stderr is not logged.
    let Ok((mut rpc, helper_rpc)) = pair() else {
        return End::Unavailable;
    };
    let Ok((_heartbeat, helper_heartbeat)) = pair() else {
        return End::Unavailable;
    };
    let mut child = match Command::new(&job.tools.helper)
        .arg(&slot.mountpoint)
        .arg(job.epoch.to_string())
        .arg(if job.access.writable() { "rw" } else { "ro" })
        .env("FUSERMOUNT_PATH", &job.tools.fusermount)
        .stdin(Stdio::from(OwnedFd::from(helper_rpc)))
        .stdout(Stdio::from(OwnedFd::from(helper_heartbeat)))
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
    {
        Ok(child) => child,
        Err(_) => return End::Unavailable,
    };
    let mut ready = [0];
    if !matches!(
        time::timeout(ATTACH_WAIT, rpc.read_exact(&mut ready)).await,
        Ok(Ok(_))
    ) || ready != [MOUNT_READY]
    {
        return End::Unavailable;
    }
    if !matches!(child.try_wait(), Ok(None)) {
        return End::Unavailable;
    }
    let details = job.details.clone();
    let live = job.lease.clone();
    let parent = job.parent.clone();
    let Ok(permit) = SLOT_WORKERS.try_acquire() else {
        return End::Unavailable;
    };
    if !matches!(
        time::timeout(
            ATTACH_WAIT,
            tokio::task::spawn_blocking(move || {
                let _permit = permit;
                slot.expose(
                    &job.location,
                    job.previous.as_deref(),
                    &live,
                    parent.as_ref(),
                    &details,
                )
            })
        )
        .await,
        Ok(Ok(Ok(())))
    ) {
        return End::Unavailable;
    }
    // The chosen path now points to the new protected slot. Retire any prior
    // record before the guest can see the attachment readiness byte.
    on_publish();
    let reason = if !matches!(child.try_wait(), Ok(None)) {
        drop(rpc);
        End::Unavailable
    } else if !matches!(
        time::timeout(RPC_WAIT, provider.write_all(&[MOUNT_READY])).await,
        Ok(Ok(()))
    ) {
        drop(rpc);
        End::Disconnected
    } else {
        tokio::select! {
            biased;
            reason = ended(&job.lease, job.parent.as_ref()) => reason,
            _ = child.wait() => End::Unavailable,
            _ = forward(rpc, provider, job.epoch, job.access) => End::Disconnected,
        }
    };
    // Close the RPC before the helper dies: an in-flight kernel operation then
    // receives EIO, rather than a raw FUSE connection-abort error from SIGKILL.
    // Lazy detach stops new path access while the helper answers old descriptors.
    job.lease.end(reason);
    let slot = {
        let state = lock(&job.details);
        (!state.unmounted).then(|| state.slot.clone()).flatten()
    };
    if let Some(slot) = slot {
        let _ = detach(&job.tools.fusermount, &slot, true).await;
    }
    let _ = time::timeout(RPC_WAIT, child.wait()).await;
    reason
}

async fn ended(lease: &Lease, parent: Option<&Lease>) -> End {
    tokio::select! {
        biased;
        reason = lease.ended() => reason,
        reason = async {
            match parent { Some(parent) => parent.ended().await, None => std::future::pending().await }
        } => reason,
    }
}

fn pair() -> io::Result<(UnixStream, Socket)> {
    let (parent, child) = Socket::pair()?;
    parent.set_nonblocking(true)?;
    Ok((UnixStream::from_std(parent)?, child))
}

async fn forward(rpc: UnixStream, provider: Stream, epoch: u64, access: Access) -> io::Result<()> {
    let (kr, kw) = rpc.into_split();
    let (pr, pw) = provider.into_split();
    let (send, receive) = tokio::sync::mpsc::channel(peersus_api::filesystem::MAX_IN_FLIGHT);
    tokio::select! {
        outcome = forward_requests(kr, pw, epoch, access, send) => outcome,
        outcome = forward_replies(pr, kw, receive) => outcome,
    }
}

struct InFlight {
    request: Request,
    until: time::Instant,
    // Released only after the entire validated response reached the adapter.
    _slot: tokio::sync::OwnedSemaphorePermit,
}

async fn forward_requests(
    mut kernel: tokio::net::unix::OwnedReadHalf,
    mut provider: tokio::net::unix::OwnedWriteHalf,
    epoch: u64,
    access: Access,
    pending: tokio::sync::mpsc::Sender<InFlight>,
) -> io::Result<()> {
    let slots = Arc::new(tokio::sync::Semaphore::new(
        peersus_api::filesystem::MAX_IN_FLIGHT,
    ));
    let mut sequence = Sequence::new(epoch);
    loop {
        let slot = slots
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| io::ErrorKind::NotConnected)?;
        let request: Request = frame::read(&mut kernel, MAX_HEADER).await?;
        if !sequence.admit(&request) || request.op.requires_write() && !access.writable() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let until = time::Instant::now() + RPC_WAIT;
        pending
            .try_send(InFlight {
                request: request.clone(),
                until,
                _slot: slot,
            })
            .map_err(|_| io::ErrorKind::NotConnected)?;
        time::timeout_at(until, async {
            let mut data = vec![0; request.data_len()];
            kernel.read_exact(&mut data).await?;
            frame::write(&mut provider, &request, MAX_HEADER).await?;
            provider.write_all(&data).await
        })
        .await??;
    }
}

async fn forward_replies(
    mut provider: tokio::net::unix::OwnedReadHalf,
    mut kernel: tokio::net::unix::OwnedWriteHalf,
    mut pending: tokio::sync::mpsc::Receiver<InFlight>,
) -> io::Result<()> {
    loop {
        let mut unsolicited = [0];
        let next = tokio::select! {
            biased;
            operation = pending.recv() => operation.ok_or(io::ErrorKind::NotConnected)?,
            _ = provider.read(&mut unsolicited) => return Err(io::ErrorKind::NotConnected.into()),
        };
        time::timeout_at(next.until, async {
            let response: Response = frame::read(&mut provider, MAX_HEADER).await?;
            if !response.matches(&next.request) {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let mut data = vec![0; response.data_len()];
            provider.read_exact(&mut data).await?;
            frame::write(&mut kernel, &response, MAX_HEADER).await?;
            kernel.write_all(&data).await
        })
        .await??;
    }
}

pub(crate) async fn unmount(
    lease: Lease,
    details: Arc<Mutex<Details>>,
    fusermount: PathBuf,
) -> Result<(), &'static str> {
    release(lease, details, Some(fusermount)).await
}

/// Ends what is shown of a mount and gives its chosen folder back. Without a tool nothing is detached: only a slot
/// that supervision already left as its guarded empty folder is given back.
async fn release(
    lease: Lease,
    details: Arc<Mutex<Details>>,
    fusermount: Option<PathBuf>,
) -> Result<(), &'static str> {
    let slot = {
        let mut state = lock(&details);
        if state.unmounted {
            return Err(NOT_ATTACHED);
        }
        if state.unmounting {
            return Err(BUSY);
        }
        let slot = state.slot.clone().ok_or(NOT_ATTACHED)?;
        state.unmounting = true;
        slot
    };
    struct Reset(Arc<Mutex<Details>>);
    impl Drop for Reset {
        fn drop(&mut self) {
            lock(&self.0).unmounting = false;
        }
    }
    let _reset = Reset(details.clone());
    // A live busy mount remains a mount. Only a disconnected slot can already
    // have been lazily detached by supervision.
    let detached = match &fusermount {
        Some(fusermount) => detach(fusermount, &slot, false).await,
        None => false,
    };
    if !detached && lease.active() {
        return Err(BUSY);
    }
    let location = lock(&details).shown.clone();
    let permit = SLOT_WORKERS.try_acquire().map_err(|_| BUSY)?;
    let backing = slot.clone();
    time::timeout(
        ATTACH_WAIT,
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            if !detached && !guarded(&backing) {
                return Err(BUSY);
            }
            if let Some(location) = location {
                let _publish = PUBLISH_SLOT.try_lock().map_err(|_| BUSY)?;
                restore_location(&location, &backing).map_err(|_| RESTORE_FAILED)?;
                forget_shown(&backing);
            }
            Ok(())
        }),
    )
    .await
    .map_err(|_| RESTORE_FAILED)?
    .map_err(|_| RESTORE_FAILED)??;
    {
        let mut state = lock(&details);
        state.unmounted = true;
        state.shown = None;
    }
    lease.end(End::Closed);
    let _ = tokio::fs::remove_dir(&slot).await;
    Ok(())
}

fn guarded(slot: &Path) -> bool {
    std::fs::symlink_metadata(slot).is_ok_and(|meta| {
        use std::os::unix::fs::MetadataExt;
        meta.is_dir() && meta.mode() & 0o777 == 0
    })
}

async fn detach(fusermount: &Path, slot: &Path, lazy: bool) -> bool {
    let mut command = Command::new(fusermount);
    command.args(["-u", "-q"]);
    if lazy {
        command.arg("-z");
    }
    let result = time::timeout(
        ATTACH_WAIT,
        command
            .arg("--")
            .arg(slot)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .status(),
    )
    .await;
    let status = result.as_ref().ok().and_then(|result| result.as_ref().ok());
    let detached = status.is_some_and(std::process::ExitStatus::success);
    peersus_diagnostics::dev_trace!(
        stage = "mount-detach",
        lazy,
        detached,
        exit_code = status
            .and_then(std::process::ExitStatus::code)
            .unwrap_or(-1),
        timed_out = result.is_err(),
        "Mount detach completed"
    );
    detached
}

/// Once per owner, before any mount: detaches what a previous owner left attached, then removes the slots nothing can
/// resume. `saved` lists the mounts that are remembered; without it only slots of unsaved mounts are removed.
pub(crate) async fn recover(
    ready: &tokio::sync::OnceCell<()>,
    base: &Path,
    fusermount: &Path,
    saved: Option<std::collections::HashSet<ScopeId>>,
) {
    ready
        .get_or_init(|| async {
            let folder = base.to_owned();
            let slots = tokio::task::spawn_blocking(move || recoverable_slots(&folder))
                .await
                .unwrap_or_default();
            let mut jobs = tokio::task::JoinSet::new();
            for batch in slots.chunks(4) {
                for slot in batch {
                    let slot = slot.clone();
                    let tool = fusermount.to_owned();
                    jobs.spawn(async move {
                        let _ = detach(&tool, &slot, true).await;
                    });
                }
                while jobs.join_next().await.is_some() {}
            }
            let folder = base.to_owned();
            let _ =
                tokio::task::spawn_blocking(move || discard_slots(&folder, saved.as_ref())).await;
        })
        .await;
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

struct Slot {
    mountpoint: PathBuf,
    folder: PathBuf,
    backing: OwnedFd,
    published: std::sync::atomic::AtomicBool,
}

impl Slot {
    fn prepare(base: &Path, remembered: Option<&ScopeId>) -> io::Result<Self> {
        let folder = base.join(".slots");
        crate::private_fs::private_folders().create(&folder)?;
        if std::fs::read_dir(&folder)?.take(MAX_SLOTS).count() >= MAX_SLOTS {
            return Err(io::ErrorKind::StorageFull.into());
        }
        let prefix = remembered.map_or_else(
            || SLOT_PREFIX.to_owned(),
            |id| format!("{SLOT_PREFIX}{}-", id.as_str()),
        );
        let pending = tempfile::Builder::new()
            .prefix(&prefix)
            .tempdir_in(&folder)?;
        let backing = fs::openat2(
            CWD,
            pending.path(),
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW,
            Mode::empty(),
            ResolveFlags::NO_MAGICLINKS,
        )?;
        Ok(Self {
            mountpoint: pending.keep(),
            folder,
            backing,
            published: std::sync::atomic::AtomicBool::new(false),
        })
    }

    fn expose(
        &self,
        location: &Path,
        previous: Option<&Path>,
        lease: &Lease,
        parent: Option<&Lease>,
        details: &Mutex<Details>,
    ) -> io::Result<()> {
        let _publish = PUBLISH_SLOT
            .try_lock()
            .map_err(|_| io::ErrorKind::WouldBlock)?;
        // Guard by the descriptor opened before attachment, never by reopening the
        // path (which would chmod the mounted filesystem, not the directory underneath).
        fs::fchmod(&self.backing, Mode::empty())?;
        if fs::fstat(&self.backing)?.st_mode & 0o777 != 0 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        if !lease.active() || parent.is_some_and(|parent| !parent.active()) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        note_shown(&self.mountpoint, location)?;
        replace_location(location, &self.mountpoint, previous)
            .inspect_err(|_| forget_shown(&self.mountpoint))?;
        self.published
            .store(true, std::sync::atomic::Ordering::Release);
        let mut state = lock(details);
        state.slot = Some(self.mountpoint.clone());
        state.shown = Some(location.to_owned());
        state.running = true;
        drop(state);
        if let Some(old) = previous.filter(|old| old.parent() == Some(&self.folder)) {
            forget_shown(old);
            if guarded(old) {
                let _ = std::fs::remove_dir(old);
            }
        }
        Ok(())
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        if self.published.load(std::sync::atomic::Ordering::Acquire) {
            return;
        }
        let (Ok(runtime), Ok(permit)) = (
            tokio::runtime::Handle::try_current(),
            SLOT_WORKERS.try_acquire(),
        ) else {
            return;
        };
        let path = self.mountpoint.clone();
        runtime.spawn_blocking(move || {
            let _permit = permit;
            // This is the exact unpublished slot this worker allocated. Never walk
            // its contents or detach a mount that might still occupy it.
            let _ = std::fs::remove_dir(path);
        });
    }
}

#[cfg(test)]
mod tests;
