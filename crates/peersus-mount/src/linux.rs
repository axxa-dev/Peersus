//! The kernel-facing half. A request can only be answered by its validated provider;
//! on loss the socket is poisoned, never replaced by access to the slot underneath.
use fuser::{
    BsdFileFlags, Config, Errno, FileAttr, FileHandle, FileType, Filesystem, FopenFlags,
    Generation, INodeNo, InitFlags, KernelConfig, LockOwner, MountOption, OpenAccMode, OpenFlags,
    Owner, RenameFlags, ReplyAttr, ReplyCreate, ReplyData, ReplyDirectory, ReplyDirectoryPlus,
    ReplyEmpty, ReplyEntry, ReplyLock, ReplyOpen, ReplyStatfs, ReplyWrite, ReplyXattr,
    Request as KernelRequest, Session, TimeOrNow, WriteFlags,
};
use peersus_api::{
    filesystem::{
        Access, Answer, Attr, Fault, Kind, MAX_HEADER, MAX_READ, MAX_WRITE, Name,
        OPERATION_SECONDS, Op, OpenMode, Request, Response, SetTime, Timestamp,
    },
    serde_json,
};
use std::collections::BTreeMap;
use std::{
    ffi::OsStr,
    io::{self, Read, Write},
    net::Shutdown,
    os::unix::{ffi::OsStrExt, net::UnixStream},
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant, SystemTime},
};

const KERNEL_READ_LIMIT: u32 = MAX_READ * peersus_api::filesystem::MAX_IN_FLIGHT as u32;
const TTL: Duration = Duration::from_secs(1);
const DEADLINE: Duration = Duration::from_secs(OPERATION_SECONDS + 1);

pub(crate) fn run() -> io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let mount = args
        .next()
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or(io::ErrorKind::InvalidInput)?;
    let epoch = args
        .next()
        .and_then(|epoch| epoch.to_str()?.parse::<u64>().ok())
        .filter(|epoch| *epoch != 0)
        .ok_or(io::ErrorKind::InvalidInput)?;
    let access = match args.next().as_deref().and_then(OsStr::to_str) {
        Some("ro") => Access::ReadOnly,
        Some("rw") => Access::ReadWrite,
        _ => return Err(io::ErrorKind::InvalidInput.into()),
    };
    if args.next().is_some() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let socket = UnixStream::from(rustix::io::fcntl_dupfd_cloexec(io::stdin(), 3)?);
    let mut heartbeat = UnixStream::from(rustix::io::fcntl_dupfd_cloexec(io::stdout(), 3)?);
    // This must run even while the kernel handshake or fusermount3 is blocked.
    // Owner death is not something a filesystem callback has to notice first.
    std::thread::Builder::new()
        .name("mount-owner".into())
        .spawn(move || {
            loop {
                match heartbeat.read(&mut [0]) {
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    _ => std::process::exit(0),
                }
            }
        })?;
    let mut ready = socket.try_clone()?;
    let provider = Provider {
        rpc: Mutex::new(Rpc {
            socket: Some(socket),
            epoch,
            next: 0,
        }),
        directories: Mutex::new(Directories::default()),
        access,
        uid: rustix::process::geteuid().as_raw(),
        gid: rustix::process::getegid().as_raw(),
    };
    let mut config = Config::default();
    config.mount_options = vec![
        if access.writable() {
            MountOption::RW
        } else {
            MountOption::RO
        },
        MountOption::NoDev,
        MountOption::NoSuid,
        MountOption::DefaultPermissions,
        MountOption::FSName(peersus_api::filesystem::MOUNT_SOURCE.into()),
        MountOption::Subtype(peersus_api::filesystem::MOUNT_SOURCE.into()),
    ];
    config.n_threads = Some(1);
    let session = Session::new(provider, mount, &config)?.spawn()?;
    ready.write_all(&[peersus_api::filesystem::ATTACHED])?;
    drop(ready);
    session.join()
}

struct Rpc {
    socket: Option<UnixStream>,
    epoch: u64,
    next: u64,
}

impl Rpc {
    fn call(&mut self, op: Op, deadline: Instant) -> Result<(Answer, Vec<u8>), Errno> {
        let request = self.send(op, deadline)?;
        self.answer(&request, deadline)
    }

    fn send(&mut self, op: Op, deadline: Instant) -> Result<Request, Errno> {
        self.send_data(op, &[], deadline)
    }

    fn send_data(&mut self, op: Op, data: &[u8], deadline: Instant) -> Result<Request, Errno> {
        let socket = self.socket.as_mut().ok_or(Errno::ENOTCONN)?;
        self.next = self.next.checked_add(1).ok_or(Errno::EIO)?;
        let request = Request {
            id: self.next,
            epoch: self.epoch,
            op,
        };
        if !request.valid() || request.data_len() != data.len() {
            return Err(Errno::EINVAL);
        }
        if send_request(socket, &request, data, deadline).is_err() {
            self.poison();
            return Err(Errno::EIO);
        }
        Ok(request)
    }

    fn answer(&mut self, request: &Request, deadline: Instant) -> Result<(Answer, Vec<u8>), Errno> {
        let socket = self.socket.as_mut().ok_or(Errno::ENOTCONN)?;
        let Ok((response, bytes)) = receive_response(socket, request, deadline) else {
            self.poison();
            return Err(Errno::EIO);
        };
        match response.answer {
            Answer::Error { fault } => Err(errno(fault)),
            answer => Ok((answer, bytes)),
        }
    }

    fn poison(&mut self) {
        // A partially read or written frame is never resumed under a new request.
        if let Some(socket) = self.socket.take() {
            let _ = socket.shutdown(Shutdown::Both);
        }
    }
}

fn remaining(deadline: Instant) -> io::Result<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|wait| !wait.is_zero())
        .ok_or_else(|| io::ErrorKind::TimedOut.into())
}

fn write_all(socket: &mut UnixStream, mut buffer: &[u8], deadline: Instant) -> io::Result<()> {
    while !buffer.is_empty() {
        socket.set_write_timeout(Some(remaining(deadline)?))?;
        match socket.write(buffer) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(sent) => buffer = &buffer[sent..],
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn read_exact(socket: &mut UnixStream, mut buffer: &mut [u8], deadline: Instant) -> io::Result<()> {
    while !buffer.is_empty() {
        socket.set_read_timeout(Some(remaining(deadline)?))?;
        match socket.read(buffer) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(read) => buffer = &mut buffer[read..],
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn send_request(
    socket: &mut UnixStream,
    request: &Request,
    data: &[u8],
    deadline: Instant,
) -> io::Result<()> {
    let header = serde_json::to_vec(request)?;
    let len = u32::try_from(header.len())
        .ok()
        .filter(|len| *len as usize <= MAX_HEADER)
        .ok_or(io::ErrorKind::InvalidData)?;
    write_all(socket, &len.to_be_bytes(), deadline)?;
    write_all(socket, &header, deadline)?;
    write_all(socket, data, deadline)
}

fn receive_response(
    socket: &mut UnixStream,
    request: &Request,
    deadline: Instant,
) -> io::Result<(Response, Vec<u8>)> {
    let mut prefix = [0; 4];
    read_exact(socket, &mut prefix, deadline)?;
    let len = u32::from_be_bytes(prefix) as usize;
    if !(1..=MAX_HEADER).contains(&len) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut header = vec![0; len];
    read_exact(socket, &mut header, deadline)?;
    let response: Response = serde_json::from_slice(&header)?;
    if !response.matches(request) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; response.data_len()];
    read_exact(socket, &mut bytes, deadline)?;
    remaining(deadline)?;
    Ok((response, bytes))
}

struct Provider {
    rpc: Mutex<Rpc>,
    directories: Mutex<Directories>,
    access: Access,
    uid: u32,
    gid: u32,
}

#[derive(Default)]
struct Directories {
    next: u64,
    open: BTreeMap<u64, DirectoryPosition>,
}

struct DirectoryPosition {
    inode: INodeNo,
    /// Kernel-visible offset and provider continuation after the accepted entries.
    continuation: Option<(u64, u64)>,
}

impl Directories {
    fn open(&mut self, inode: INodeNo) -> Result<FileHandle, Errno> {
        if self.open.len() >= 64 {
            return Err(Errno::EMFILE);
        }
        self.next = self.next.checked_add(1).ok_or(Errno::EMFILE)?;
        self.open.insert(
            self.next,
            DirectoryPosition {
                inode,
                continuation: None,
            },
        );
        Ok(FileHandle(self.next))
    }

    fn position(
        &mut self,
        inode: INodeNo,
        handle: FileHandle,
    ) -> Result<&mut DirectoryPosition, Errno> {
        self.open
            .get_mut(&handle.0)
            .filter(|dir| dir.inode == inode)
            .ok_or(Errno::ESTALE)
    }
}

impl DirectoryPosition {
    fn resume(&self, kernel_offset: u64) -> u64 {
        self.continuation
            .filter(|(offset, _)| kernel_offset != 0 && *offset == kernel_offset)
            .map_or_else(|| kernel_offset.saturating_sub(2), |(_, cookie)| cookie)
    }
}

enum DirectoryReply {
    Names(ReplyDirectory),
    Plus(ReplyDirectoryPlus),
}

impl DirectoryReply {
    fn add(
        &mut self,
        provider: &Provider,
        inode: u64,
        offset: u64,
        name: &OsStr,
        attr: Option<Attr>,
    ) -> Result<bool, Errno> {
        let ino = INodeNo(inode);
        match self {
            Self::Names(reply) => Ok(reply.add(
                ino,
                offset,
                attr.map_or(FileType::Directory, |attr| kind(attr.kind)),
                name,
            )),
            Self::Plus(reply) => {
                let attr = provider.attr(attr.ok_or(Errno::EIO)?)?;
                Ok(reply.add(ino, offset, name, &TTL, &attr, Generation(0)))
            }
        }
    }

    fn finish(self, result: Result<(), Errno>) {
        match (self, result) {
            (Self::Names(reply), Ok(())) => reply.ok(),
            (Self::Plus(reply), Ok(())) => reply.ok(),
            (Self::Names(reply), Err(error)) => reply.error(error),
            (Self::Plus(reply), Err(error)) => reply.error(error),
        }
    }
}

impl Provider {
    fn operate(&self, op: Op) -> Result<Answer, Errno> {
        if op.requires_write() && !self.access.writable() {
            return Err(Errno::EROFS);
        }
        let mut rpc = self.rpc.lock().map_err(|_| Errno::EIO)?;
        rpc.call(op, Instant::now() + DEADLINE)
            .map(|(answer, _)| answer)
    }

    fn read_directory(
        &self,
        inode: INodeNo,
        handle: FileHandle,
        offset: u64,
        reply: &mut DirectoryReply,
    ) -> Result<(), Errno> {
        let mut directories = self.directories.lock().map_err(|_| Errno::EIO)?;
        let position = directories.position(inode, handle)?;
        let mut after = position.resume(offset);
        let deadline = Instant::now() + DEADLINE;
        let mut rpc = self.rpc.lock().map_err(|_| Errno::EIO)?;
        let (parent, entries, next) = loop {
            let (answer, _) = rpc.call(
                Op::ReadDir {
                    inode: inode.0,
                    after,
                },
                deadline,
            )?;
            let Answer::Directory {
                parent,
                entries,
                next,
                eof,
            } = answer
            else {
                return Err(Errno::EIO);
            };
            if eof || !entries.is_empty() {
                break (parent, entries, next);
            }
            after = next;
        };
        let mut delivered = offset;
        for (number, name, ino) in [(1, ".", inode.0), (2, "..", parent)] {
            if offset >= number {
                continue;
            }
            let attr = if matches!(reply, DirectoryReply::Plus(_)) {
                match rpc.call(Op::Getattr { inode: ino }, deadline)?.0 {
                    Answer::Attributes { attr } => Some(attr),
                    _ => return Err(Errno::EIO),
                }
            } else {
                None
            };
            if reply.add(self, ino, number, OsStr::new(name), attr)? {
                return (delivered != offset).then_some(()).ok_or(Errno::EINVAL);
            }
            delivered = number;
        }
        for entry in entries {
            let resume = entry.cookie + 2;
            if reply.add(
                self,
                entry.attr.inode,
                resume,
                OsStr::from_bytes(entry.name.bytes()),
                Some(entry.attr),
            )? {
                // Continue at the last entry the kernel accepted, not the end of the page.
                return (delivered != offset).then_some(()).ok_or(Errno::EINVAL);
            }
            delivered = resume;
        }
        // A provider continuation can include skipped entries or a checked EOF.
        // Each read asks the live provider; the helper does not cache directory pages.
        position.continuation = Some((delivered, next));
        Ok(())
    }

    fn attr(&self, attr: Attr) -> Result<FileAttr, Errno> {
        let writable = if self.access.writable() { 0o200 } else { 0 };
        Ok(FileAttr {
            ino: INodeNo(attr.inode),
            size: attr.size,
            blocks: attr.blocks,
            mtime: system_time(attr.modified)?,
            atime: system_time(attr.accessed)?,
            ctime: system_time(attr.changed)?,
            crtime: SystemTime::UNIX_EPOCH,
            kind: kind(attr.kind),
            perm: writable
                | if attr.kind == Kind::Directory || attr.executable {
                    0o500
                } else {
                    0o400
                },
            nlink: if attr.kind == Kind::Directory { 2 } else { 1 },
            uid: self.uid,
            gid: self.gid,
            rdev: 0,
            blksize: 4096,
            flags: 0,
        })
    }
}

fn system_time(stamp: Timestamp) -> Result<SystemTime, Errno> {
    let seconds = Duration::from_secs(stamp.seconds.unsigned_abs());
    if stamp.seconds < 0 {
        SystemTime::UNIX_EPOCH.checked_sub(seconds)
    } else {
        SystemTime::UNIX_EPOCH.checked_add(seconds)
    }
    .and_then(|time| time.checked_add(Duration::from_nanos(u64::from(stamp.nanos))))
    .ok_or(Errno::EIO)
}

fn set_time(time: TimeOrNow) -> Result<SetTime, Errno> {
    let TimeOrNow::SpecificTime(time) = time else {
        return Ok(SetTime::Now);
    };
    let total = match time.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(time) => time.as_nanos() as i128,
        Err(time) => -(time.duration().as_nanos() as i128),
    };
    let seconds = i64::try_from(total.div_euclid(1_000_000_000)).map_err(|_| Errno::EINVAL)?;
    let nanos = total.rem_euclid(1_000_000_000) as u32;
    Ok(SetTime::Exact {
        stamp: Timestamp { seconds, nanos },
    })
}

fn file_open(flags: OpenFlags) -> (OpenMode, bool) {
    let mode = match flags.acc_mode() {
        OpenAccMode::O_RDONLY => OpenMode::Read,
        OpenAccMode::O_WRONLY => OpenMode::Write,
        OpenAccMode::O_RDWR => OpenMode::ReadWrite,
    };
    let append = mode.writable() && flags.0 & rustix::fs::OFlags::APPEND.bits() as i32 != 0;
    (mode, append)
}

fn basename(name: &OsStr) -> Result<Name, Errno> {
    Name::new(name.as_bytes().to_vec()).map_err(errno)
}

fn complete(result: Result<Answer, Errno>, reply: ReplyEmpty) {
    match result {
        Ok(Answer::Completed) => reply.ok(),
        Ok(_) => reply.error(Errno::EIO),
        Err(error) => reply.error(error),
    }
}

fn kind(kind: Kind) -> FileType {
    match kind {
        Kind::Directory => FileType::Directory,
        Kind::File => FileType::RegularFile,
    }
}

fn errno(fault: Fault) -> Errno {
    match fault {
        Fault::Invalid => Errno::EINVAL,
        Fault::NotFound => Errno::ENOENT,
        Fault::NotDirectory => Errno::ENOTDIR,
        Fault::IsDirectory => Errno::EISDIR,
        Fault::Access => Errno::EACCES,
        Fault::ReadOnly => Errno::EROFS,
        Fault::AlreadyExists => Errno::EEXIST,
        Fault::NotEmpty => Errno::ENOTEMPTY,
        Fault::NoSpace => Errno::ENOSPC,
        Fault::Quota => Errno::EDQUOT,
        Fault::TooLarge => Errno::EFBIG,
        Fault::Busy => Errno::EBUSY,
        Fault::Stale => Errno::ESTALE,
        Fault::Unsupported => Errno::EOPNOTSUPP,
        Fault::Disconnected => Errno::ENOTCONN,
        Fault::Io => Errno::EIO,
    }
}

impl Filesystem for Provider {
    fn init(&mut self, _: &KernelRequest, config: &mut KernelConfig) -> io::Result<()> {
        config
            .set_max_write(MAX_WRITE)
            .map_err(|_| io::ErrorKind::Unsupported)?;
        // Without forwarding these operations, Linux would silently grant local locks.
        // A local lock is not a lock on the publisher's filesystem.
        config
            .add_capabilities(InitFlags::FUSE_POSIX_LOCKS | InitFlags::FUSE_FLOCK_LOCKS)
            .map_err(|_| io::ErrorKind::Unsupported)?;
        if config
            .capabilities()
            .contains(InitFlags::FUSE_DO_READDIRPLUS)
        {
            config
                .add_capabilities(InitFlags::FUSE_DO_READDIRPLUS)
                .map_err(|_| io::ErrorKind::Unsupported)?;
        }
        Ok(())
    }

    fn destroy(&mut self) {
        if let Ok(rpc) = self.rpc.get_mut()
            && let Some(socket) = rpc.socket.take()
        {
            let _ = socket.shutdown(Shutdown::Both);
        }
    }

    fn lookup(&self, _: &KernelRequest, parent: INodeNo, name: &OsStr, reply: ReplyEntry) {
        match basename(name).and_then(|name| {
            self.operate(Op::Lookup {
                parent: parent.0,
                name,
            })
        }) {
            Ok(Answer::Attributes { attr }) => match self.attr(attr) {
                Ok(attr) => reply.entry(&TTL, &attr, Generation(0)),
                Err(error) => reply.error(error),
            },
            Ok(_) => reply.error(Errno::EIO),
            Err(Errno::ENOENT) => {
                // Linux represents a cacheable miss as a successful entry with inode zero.
                let zero = Timestamp {
                    seconds: 0,
                    nanos: 0,
                };
                let negative = Attr {
                    inode: 0,
                    kind: Kind::File,
                    size: 0,
                    blocks: 0,
                    modified: zero,
                    accessed: zero,
                    changed: zero,
                    executable: false,
                };
                match self.attr(negative) {
                    Ok(attr) => reply.entry_with_ttls(&Duration::ZERO, &TTL, &attr, Generation(0)),
                    Err(error) => reply.error(error),
                }
            }
            Err(error) => reply.error(error),
        }
    }

    fn getattr(&self, _: &KernelRequest, ino: INodeNo, _: Option<FileHandle>, reply: ReplyAttr) {
        match self.operate(Op::Getattr { inode: ino.0 }) {
            Ok(Answer::Attributes { attr }) => match self.attr(attr) {
                Ok(attr) => reply.attr(&TTL, &attr),
                Err(error) => reply.error(error),
            },
            Ok(_) => reply.error(Errno::EIO),
            Err(error) => reply.error(error),
        }
    }

    fn opendir(&self, _: &KernelRequest, ino: INodeNo, _: OpenFlags, reply: ReplyOpen) {
        match self.operate(Op::Getattr { inode: ino.0 }) {
            Ok(Answer::Attributes { attr }) if attr.kind == Kind::Directory => {
                match self
                    .directories
                    .lock()
                    .map_err(|_| Errno::EIO)
                    .and_then(|mut dirs| dirs.open(ino))
                {
                    Ok(handle) => reply.opened(handle, FopenFlags::empty()),
                    Err(error) => reply.error(error),
                }
            }
            Ok(_) => reply.error(Errno::ENOTDIR),
            Err(error) => reply.error(error),
        }
    }

    fn readdir(
        &self,
        _: &KernelRequest,
        ino: INodeNo,
        handle: FileHandle,
        offset: u64,
        reply: ReplyDirectory,
    ) {
        let mut reply = DirectoryReply::Names(reply);
        let result = self.read_directory(ino, handle, offset, &mut reply);
        reply.finish(result);
    }

    fn readdirplus(
        &self,
        _: &KernelRequest,
        ino: INodeNo,
        handle: FileHandle,
        offset: u64,
        reply: ReplyDirectoryPlus,
    ) {
        let mut reply = DirectoryReply::Plus(reply);
        let result = self.read_directory(ino, handle, offset, &mut reply);
        reply.finish(result);
    }

    fn getxattr(&self, _: &KernelRequest, _: INodeNo, _: &OsStr, _: u32, reply: ReplyXattr) {
        reply.error(Errno::ENODATA);
    }

    fn listxattr(&self, _: &KernelRequest, _: INodeNo, size: u32, reply: ReplyXattr) {
        if size == 0 {
            reply.size(0);
        } else {
            reply.data(&[]);
        }
    }

    fn releasedir(
        &self,
        _: &KernelRequest,
        ino: INodeNo,
        handle: FileHandle,
        _: OpenFlags,
        reply: ReplyEmpty,
    ) {
        let Ok(mut directories) = self.directories.lock() else {
            return reply.error(Errno::EIO);
        };
        if let Err(error) = directories.position(ino, handle) {
            return reply.error(error);
        }
        directories.open.remove(&handle.0);
        reply.ok();
    }

    fn open(&self, _: &KernelRequest, ino: INodeNo, flags: OpenFlags, _: bool, reply: ReplyOpen) {
        let (mode, append) = file_open(flags);
        match self.operate(Op::Open {
            inode: ino.0,
            mode,
            append,
        }) {
            Ok(Answer::Opened { handle }) => {
                reply.opened(FileHandle(handle), FopenFlags::FOPEN_DIRECT_IO)
            }
            Ok(_) => reply.error(Errno::EIO),
            Err(error) => reply.error(error),
        }
    }

    fn read(
        &self,
        _: &KernelRequest,
        ino: INodeNo,
        fh: FileHandle,
        offset: u64,
        size: u32,
        _: OpenFlags,
        _: Option<LockOwner>,
        reply: ReplyData,
    ) {
        if !(1..=KERNEL_READ_LIMIT).contains(&size)
            || offset
                .checked_add(u64::from(size))
                .is_none_or(|end| end > i64::MAX as u64)
        {
            return reply.error(Errno::EINVAL);
        }
        let deadline = Instant::now() + DEADLINE;
        let Ok(mut rpc) = self.rpc.lock() else {
            return reply.error(Errno::EIO);
        };
        let mut pending = Vec::with_capacity(peersus_api::filesystem::MAX_IN_FLIGHT);
        let mut sent = 0;
        while sent < size {
            let chunk = MAX_READ.min(size - sent);
            let op = Op::Read {
                inode: ino.0,
                handle: fh.0,
                offset: offset + u64::from(sent),
                size: chunk,
            };
            match rpc.send(op, deadline) {
                Ok(request) => pending.push((request, chunk)),
                Err(error) => {
                    rpc.poison();
                    return reply.error(error);
                }
            }
            sent += chunk;
        }
        let mut all = Vec::with_capacity(size as usize);
        let mut eof = false;
        let mut failure = None;
        for (request, chunk) in pending {
            match rpc.answer(&request, deadline) {
                Ok(_) if failure.is_some() => {}
                Ok((Answer::Data { len }, bytes)) if !eof || len == 0 => {
                    all.extend_from_slice(&bytes);
                    eof |= len < chunk;
                }
                Ok(_) => {
                    rpc.poison();
                    return reply.error(Errno::EIO);
                }
                Err(error) => {
                    failure.get_or_insert(error);
                }
            }
        }
        if let Some(error) = failure {
            reply.error(error);
        } else {
            reply.data(&all);
        }
    }

    fn write(
        &self,
        _: &KernelRequest,
        ino: INodeNo,
        fh: FileHandle,
        offset: u64,
        data: &[u8],
        _: WriteFlags,
        _: OpenFlags,
        _: Option<LockOwner>,
        reply: ReplyWrite,
    ) {
        if !self.access.writable() {
            return reply.error(Errno::EROFS);
        }
        let Ok(size) = u32::try_from(data.len()) else {
            return reply.error(Errno::EINVAL);
        };
        let deadline = Instant::now() + DEADLINE;
        let result = self.rpc.lock().map_err(|_| Errno::EIO).and_then(|mut rpc| {
            let request = rpc.send_data(
                Op::Write {
                    inode: ino.0,
                    handle: fh.0,
                    offset,
                    size,
                },
                data,
                deadline,
            )?;
            rpc.answer(&request, deadline).map(|(answer, _)| answer)
        });
        match result {
            Ok(Answer::Written { len }) => reply.written(len),
            Ok(_) => reply.error(Errno::EIO),
            Err(error) => reply.error(error),
        }
    }

    fn create(
        &self,
        _: &KernelRequest,
        parent: INodeNo,
        name: &OsStr,
        mode: u32,
        umask: u32,
        flags: i32,
        _: bool,
        _: Owner,
        reply: ReplyCreate,
    ) {
        let executable = mode & !umask & 0o100 != 0;
        let (mode, append) = file_open(OpenFlags(flags));
        match basename(name).and_then(|name| {
            self.operate(Op::Create {
                parent: parent.0,
                name,
                mode,
                append,
                executable,
            })
        }) {
            Ok(Answer::Created { attr, handle }) => match self.attr(attr) {
                Ok(attr) => reply.created(
                    &TTL,
                    &attr,
                    Generation(0),
                    FileHandle(handle),
                    FopenFlags::FOPEN_DIRECT_IO,
                ),
                Err(error) => reply.error(error),
            },
            Ok(_) => reply.error(Errno::EIO),
            Err(error) => reply.error(error),
        }
    }

    fn mkdir(
        &self,
        _: &KernelRequest,
        parent: INodeNo,
        name: &OsStr,
        _: u32,
        _: u32,
        _: Owner,
        reply: ReplyEntry,
    ) {
        match basename(name).and_then(|name| {
            self.operate(Op::Mkdir {
                parent: parent.0,
                name,
            })
        }) {
            Ok(Answer::Attributes { attr }) => match self.attr(attr) {
                Ok(attr) => reply.entry(&TTL, &attr, Generation(0)),
                Err(error) => reply.error(error),
            },
            Ok(_) => reply.error(Errno::EIO),
            Err(error) => reply.error(error),
        }
    }

    fn unlink(&self, _: &KernelRequest, parent: INodeNo, name: &OsStr, reply: ReplyEmpty) {
        complete(
            basename(name).and_then(|name| {
                self.operate(Op::Unlink {
                    parent: parent.0,
                    name,
                })
            }),
            reply,
        );
    }

    fn rmdir(&self, _: &KernelRequest, parent: INodeNo, name: &OsStr, reply: ReplyEmpty) {
        complete(
            basename(name).and_then(|name| {
                self.operate(Op::Rmdir {
                    parent: parent.0,
                    name,
                })
            }),
            reply,
        );
    }

    fn rename(
        &self,
        _: &KernelRequest,
        parent: INodeNo,
        name: &OsStr,
        new_parent: INodeNo,
        new_name: &OsStr,
        flags: RenameFlags,
        _: Option<Owner>,
        reply: ReplyEmpty,
    ) {
        if !flags.difference(RenameFlags::RENAME_NOREPLACE).is_empty() {
            return reply.error(Errno::EINVAL);
        }
        complete(
            (|| {
                self.operate(Op::Rename {
                    parent: parent.0,
                    name: basename(name)?,
                    new_parent: new_parent.0,
                    new_name: basename(new_name)?,
                    replace: flags.is_empty(),
                })
            })(),
            reply,
        );
    }

    fn setattr(
        &self,
        _: &KernelRequest,
        ino: INodeNo,
        mode: Option<u32>,
        uid: Option<u32>,
        gid: Option<u32>,
        size: Option<u64>,
        atime: Option<TimeOrNow>,
        mtime: Option<TimeOrNow>,
        _: Option<SystemTime>,
        fh: Option<FileHandle>,
        crtime: Option<SystemTime>,
        chgtime: Option<SystemTime>,
        bkuptime: Option<SystemTime>,
        flags: Option<BsdFileFlags>,
        _: bool,
        reply: ReplyAttr,
    ) {
        if !self.access.writable() {
            return reply.error(Errno::EROFS);
        }
        if mode.is_some()
            || uid.is_some()
            || gid.is_some()
            || crtime.is_some()
            || chgtime.is_some()
            || bkuptime.is_some()
            || flags.is_some()
            || (size.is_none() && mtime.is_none() && atime.is_none())
        {
            return reply.error(Errno::EOPNOTSUPP);
        }
        let result = (|| {
            self.operate(Op::Setattr {
                inode: ino.0,
                handle: fh.map(|fh| fh.0),
                size,
                modified: mtime.map(set_time).transpose()?,
                accessed: atime.map(set_time).transpose()?,
            })
        })();
        match result {
            Ok(Answer::Attributes { attr }) => match self.attr(attr) {
                Ok(attr) => reply.attr(&TTL, &attr),
                Err(error) => reply.error(error),
            },
            Ok(_) => reply.error(Errno::EIO),
            Err(error) => reply.error(error),
        }
    }

    fn flush(
        &self,
        _: &KernelRequest,
        ino: INodeNo,
        fh: FileHandle,
        _: LockOwner,
        reply: ReplyEmpty,
    ) {
        complete(
            self.operate(Op::Flush {
                inode: ino.0,
                handle: fh.0,
            }),
            reply,
        );
    }

    fn fsync(
        &self,
        _: &KernelRequest,
        ino: INodeNo,
        fh: FileHandle,
        datasync: bool,
        reply: ReplyEmpty,
    ) {
        complete(
            self.operate(Op::Fsync {
                inode: ino.0,
                handle: fh.0,
                datasync,
            }),
            reply,
        );
    }

    fn release(
        &self,
        _: &KernelRequest,
        ino: INodeNo,
        fh: FileHandle,
        _: OpenFlags,
        _: Option<LockOwner>,
        _: bool,
        reply: ReplyEmpty,
    ) {
        match self.operate(Op::Release {
            inode: ino.0,
            handle: fh.0,
        }) {
            Ok(Answer::Released) => reply.ok(),
            Ok(_) => reply.error(Errno::EIO),
            Err(error) => reply.error(error),
        }
    }

    fn getlk(
        &self,
        _: &KernelRequest,
        _: INodeNo,
        _: FileHandle,
        _: LockOwner,
        _: u64,
        _: u64,
        _: i32,
        _: u32,
        reply: ReplyLock,
    ) {
        reply.error(Errno::EOPNOTSUPP);
    }

    fn setlk(
        &self,
        _: &KernelRequest,
        _: INodeNo,
        _: FileHandle,
        _: LockOwner,
        _: u64,
        _: u64,
        _: i32,
        _: u32,
        _: bool,
        reply: ReplyEmpty,
    ) {
        reply.error(Errno::EOPNOTSUPP);
    }

    fn statfs(&self, _: &KernelRequest, ino: INodeNo, reply: ReplyStatfs) {
        match self.operate(Op::Statfs { inode: ino.0 }) {
            Ok(Answer::Space { space }) => reply.statfs(
                space.blocks,
                space.blocks_free,
                space.blocks_available,
                space.files,
                space.files_free,
                space.block_size,
                space.name_length,
                space.fragment_size,
            ),
            Ok(_) => reply.error(Errno::EIO),
            Err(error) => reply.error(error),
        }
    }
}

#[cfg(test)]
mod tests;
