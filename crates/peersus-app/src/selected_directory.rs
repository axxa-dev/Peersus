//! Linux directory authority. The guest sees neither the selected path nor a descriptor.
use peersus_api::filesystem::{
    Answer, Attr, Entry, Fault, Kind, MAX_PAGE, Name, Op, OpenMode, ROOT, Space, Timestamp,
};
use rustix::{
    fd::{AsRawFd, OwnedFd},
    fs::{self, CWD, Dir, FileType, Mode, OFlags, ResolveFlags, Stat},
    io::Errno,
};
use std::{
    cell::Cell,
    cmp::Reverse,
    collections::{BTreeMap, HashMap},
    ffi::OsStr,
    io::Read,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub(crate) const MAX_ROOTS: usize = 32;
pub(crate) const ROOTS_PER_EXTENSION: usize = 8;
/// The most files and folders of a share that one device knows by number at a time. As many as fill a table of 16,384 places,
/// which is seven of every eight: one more would double it. Under 5 MB when full.
const MAX_NODES: usize = 14 * 1024;
const MAX_COOKIES: usize = 512;
const MAX_RELATIVE_BYTES: usize = 2048;
const MAX_SCANNED_PER_PAGE: usize = 512;
const MAX_MOUNT_INFO: usize = 256 * 1024;
const CONFINED: ResolveFlags = ResolveFlags::BENEATH
    .union(ResolveFlags::NO_SYMLINKS)
    .union(ResolveFlags::NO_XDEV);
const PATH_FLAGS: OFlags = OFlags::PATH.union(OFlags::CLOEXEC).union(OFlags::NOFOLLOW);

mod access;
pub(crate) use access::DirectoryAccess;
use access::Intent;
mod writable;

/// The selected inode is pinned throughout consent and publication. Reopening its name is a
/// check, not a way to acquire authority over whatever now occupies that path.
pub(crate) struct Directory {
    fd: OwnedFd,
    path: PathBuf,
    identity: Identity,
    mount: u64,
    proc_fd: OwnedFd,
    stale: AtomicBool,
}

#[derive(Clone, Copy, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Identity {
    device: u64,
    inode: u64,
}

impl From<&Stat> for Identity {
    fn from(stat: &Stat) -> Self {
        Self {
            device: stat.st_dev,
            inode: stat.st_ino,
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct Change {
    size: i64,
    modified: (i64, u64),
    changed: (i64, u64),
    links: u64,
}

impl From<&Stat> for Change {
    fn from(stat: &Stat) -> Self {
        Self {
            size: stat.st_size,
            modified: (stat.st_mtime, stat.st_mtime_nsec),
            changed: (stat.st_ctime, stat.st_ctime_nsec),
            links: stat.st_nlink,
        }
    }
}

impl Directory {
    pub(crate) fn select(path: PathBuf) -> Result<Self, Fault> {
        if !path.is_absolute() {
            return Err(Fault::Access);
        }
        let fd = open_selected(&path)?;
        let mount = mount_id(&fd)?;
        check_mount(mount)?;
        let proc_fd = fs::open(
            "/proc/self/fd",
            OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(fault)?;
        if fs::fstatfs(&proc_fd).map_err(fault)?.f_type != fs::PROC_SUPER_MAGIC {
            return Err(Fault::Unsupported);
        }
        let identity = Identity::from(&fs::fstat(&fd).map_err(fault)?);
        Ok(Self {
            fd,
            path,
            identity,
            mount,
            proc_fd,
            stale: AtomicBool::new(false),
        })
    }

    pub(crate) fn identity(&self) -> Identity {
        self.identity
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn revalidate(&self) -> Result<(), Fault> {
        self.still_selected()
    }

    fn still_selected(&self) -> Result<(), Fault> {
        if self.stale.load(Ordering::Acquire) {
            return Err(Fault::Stale);
        }
        let holds = open_selected(&self.path)
            .and_then(|fd| {
                if mount_id(&fd)? != self.mount {
                    return Err(Fault::Stale);
                }
                fs::fstat(fd).map_err(fault)
            })
            .is_ok_and(|stat| Identity::from(&stat) == self.identity && stat.st_nlink != 0);
        if !holds {
            self.stale.store(true, Ordering::Release);
            return Err(Fault::Stale);
        }
        Ok(())
    }

    fn resolve(&self, relative: &Path) -> Result<(OwnedFd, Stat, Kind), Fault> {
        let path = if relative.as_os_str().is_empty() {
            Path::new(".")
        } else {
            relative
        };
        // Supply the complete relative path every time. A held child descriptor is never
        // used as authority after a rename. The kernel refuses symlinks and mount crossings.
        let fd = fs::openat2(&self.fd, path, PATH_FLAGS, Mode::empty(), CONFINED).map_err(fault)?;
        let stat = fs::fstat(&fd).map_err(fault)?;
        let kind = match FileType::from_raw_mode(stat.st_mode) {
            FileType::Directory if stat.st_nlink != 0 => Kind::Directory,
            FileType::RegularFile if stat.st_nlink == 1 => Kind::File,
            _ => return Err(Fault::Access),
        };
        Ok((fd, stat, kind))
    }

    fn file_fd(&self, path_fd: &OwnedFd, access: OFlags) -> Result<OwnedFd, Fault> {
        // Reopen the already-verified inode, never a basename that can swap in a device.
        fs::openat(
            &self.proc_fd,
            path_fd.as_raw_fd().to_string(),
            access | OFlags::CLOEXEC | OFlags::NONBLOCK | OFlags::NOCTTY,
            Mode::empty(),
        )
        .map_err(fault)
    }
}

fn open_selected(path: &Path) -> Result<OwnedFd, Fault> {
    fs::openat2(
        CWD,
        path,
        PATH_FLAGS | OFlags::DIRECTORY,
        Mode::empty(),
        ResolveFlags::NO_MAGICLINKS,
    )
    .map_err(fault)
}

fn mount_id(fd: &OwnedFd) -> Result<u64, Fault> {
    let mask = fs::StatxFlags::MNT_ID;
    let stat = fs::statx(
        fd,
        "",
        fs::AtFlags::EMPTY_PATH | fs::AtFlags::STATX_DONT_SYNC,
        mask,
    )
    .map_err(fault)?;
    (stat.stx_mask & mask.bits() != 0 && stat.stx_mnt_id != 0)
        .then_some(stat.stx_mnt_id)
        .ok_or(Fault::Unsupported)
}

fn check_mount(mount: u64) -> Result<(), Fault> {
    let fd = fs::open(
        "/proc/self/mountinfo",
        OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW,
        Mode::empty(),
    )
    .map_err(fault)?;
    if fs::fstatfs(&fd).map_err(fault)?.f_type != fs::PROC_SUPER_MAGIC {
        return Err(Fault::Unsupported);
    }
    let mut table = Vec::new();
    std::fs::File::from(fd)
        .take((MAX_MOUNT_INFO + 1) as u64)
        .read_to_end(&mut table)
        .map_err(|_| Fault::Io)?;
    if table.len() > MAX_MOUNT_INFO {
        return Err(Fault::Unsupported);
    }
    if mount_allowed(&table, mount) == Some(true) {
        Ok(())
    } else {
        Err(Fault::Unsupported)
    }
}

fn mount_allowed(table: &[u8], mount: u64) -> Option<bool> {
    let id = mount.to_string();
    let provider = peersus_api::filesystem::MOUNT_SOURCE.as_bytes();
    table.split(|byte| *byte == b'\n').find_map(|line| {
        let mut fields = line.split(|byte| *byte == b' ');
        if fields.next()? != id.as_bytes() {
            return None;
        }
        fields.by_ref().find(|field| *field == b"-")?;
        let kind = fields.next()?;
        let source = fields.next()?;
        // Check the mount pinned by the descriptor, not a path or a filesystem
        // magic shared by unrelated FUSE servers. Bind aliases keep the same source.
        Some(kind != b"proc" && kind.strip_prefix(b"fuse.") != Some(provider) && source != provider)
    })
}

fn fault(error: Errno) -> Fault {
    match error {
        Errno::NOENT => Fault::NotFound,
        Errno::NOTDIR => Fault::NotDirectory,
        Errno::ISDIR => Fault::IsDirectory,
        Errno::EXIST => Fault::AlreadyExists,
        Errno::NOTEMPTY => Fault::NotEmpty,
        Errno::ROFS => Fault::ReadOnly,
        Errno::NOSPC => Fault::NoSpace,
        Errno::DQUOT => Fault::Quota,
        Errno::FBIG => Fault::TooLarge,
        Errno::INVAL => Fault::Invalid,
        Errno::ACCESS | Errno::PERM | Errno::XDEV | Errno::LOOP => Fault::Access,
        Errno::STALE | Errno::AGAIN => Fault::Stale,
        Errno::NOSYS | Errno::OPNOTSUPP => Fault::Unsupported,
        _ => Fault::Io,
    }
}

#[derive(Clone)]
struct Node {
    path: Box<Path>,
    kind: Kind,
    identity: Identity,
    parent: u64,
    /// The operation that used it last, as [`Reader::clock`] counts them.
    used: Cell<u64>,
}

#[derive(Clone, Copy)]
struct Cursor {
    directory: u64,
    change: Change,
    offset: Option<i64>,
}

#[derive(Clone, Copy)]
struct OpenFile {
    inode: u64,
    mode: OpenMode,
    append: bool,
}

/// Per authenticated binding, never stored or reused on a new lane.
pub(crate) struct Reader {
    root: Arc<Directory>,
    access: DirectoryAccess,
    nodes: HashMap<u64, Node>,
    children: HashMap<(u64, Name), u64>,
    cookies: BTreeMap<u64, Cursor>,
    next_node: u64,
    next_file: u64,
    next_cookie: u64,
    /// How many operations there were.
    clock: u64,
}

impl Reader {
    #[cfg(test)]
    pub(crate) fn new(root: Arc<Directory>, access: peersus_api::filesystem::Access) -> Self {
        Self::with_binding(
            root,
            DirectoryAccess::new(
                peersus_api::filesystem::ShareLevel::ReadWrite,
                Some(access),
                access,
            ),
        )
    }

    pub(crate) fn with_binding(root: Arc<Directory>, access: DirectoryAccess) -> Self {
        let node = Node {
            path: Path::new("").into(),
            kind: Kind::Directory,
            identity: root.identity,
            parent: ROOT,
            used: Cell::new(0),
        };
        Self {
            root,
            access,
            nodes: HashMap::from([(ROOT, node)]),
            children: HashMap::new(),
            cookies: BTreeMap::new(),
            next_node: ROOT,
            next_file: 0,
            next_cookie: 0,
            clock: 0,
        }
    }

    pub(crate) fn scope_lost(&self) -> bool {
        self.root.stale.load(Ordering::Acquire)
    }

    pub(crate) fn execute(
        &mut self,
        op: Op,
        bytes: &[u8],
        live: &impl Fn() -> bool,
    ) -> (Answer, Vec<u8>) {
        self.clock += 1;
        let intent = Intent::from(&op);
        match self.operation(op, intent, bytes, live) {
            Ok(value) => {
                if matches!(value.0, Answer::Data { len } | Answer::Written { len } if len != 0) {
                    self.access.progress(intent, tokio::time::Instant::now());
                }
                value
            }
            Err(fault) => (Answer::Error { fault }, Vec::new()),
        }
    }

    fn operation(
        &mut self,
        op: Op,
        intent: Intent,
        bytes: &[u8],
        live: &impl Fn() -> bool,
    ) -> Result<(Answer, Vec<u8>), Fault> {
        self.check_access(intent, live)?;
        let answer = match op {
            Op::Lookup { parent, name } => Answer::Attributes {
                attr: self.child(parent, name)?,
            },
            Op::Getattr { inode } => {
                let (_, stat, kind) = self.resolve(inode)?;
                Answer::Attributes {
                    attr: attributes(inode, &stat, kind)?,
                }
            }
            Op::ReadDir { inode, after } => self.page(inode, after)?,
            Op::Open {
                inode,
                mode,
                append,
            } => {
                let (fd, _, kind) = self.resolve(inode)?;
                if kind != Kind::File {
                    return Err(Fault::IsDirectory);
                }
                let opened = OpenFile {
                    inode,
                    mode,
                    append,
                };
                let handle = self.reserve_handle()?;
                // Open now so missing publisher access is an open error, not a delayed write error.
                self.check_access(intent, live)?;
                self.root.file_fd(&fd, access_mode(mode))?;
                self.access.opened(intent, handle, opened)?;
                Answer::Opened { handle }
            }
            Op::Read {
                inode,
                handle,
                offset,
                size,
            } => {
                let (fd, before, opened) = self.resolve_file(inode, handle)?;
                if !opened.mode.readable() {
                    return Err(Fault::Access);
                }
                let file = self.root.file_fd(&fd, OFlags::RDONLY)?;
                let mut bytes = vec![0; usize::try_from(size).map_err(|_| Fault::Invalid)?];
                self.check_access(intent, live)?;
                let read = rustix::io::retry_on_intr(|| {
                    rustix::io::pread(&file, bytes.as_mut_slice(), offset)
                })
                .map_err(fault)?;
                let (_, after, _) = self.resolve_file(inode, handle)?;
                if Change::from(&before) != Change::from(&after) {
                    return Err(Fault::Stale);
                }
                bytes.truncate(read);
                self.check_live(live)?;
                return Ok((
                    Answer::Data {
                        len: u32::try_from(bytes.len()).map_err(|_| Fault::Io)?,
                    },
                    bytes,
                ));
            }
            Op::Release { inode, handle } => {
                self.access.file(inode, handle)?;
                self.access.remove(handle);
                Answer::Released
            }
            Op::Flush { inode, handle } => {
                // Direct I/O has no deferred buffer. Check that close still belongs to the live file.
                self.resolve_file(inode, handle)?;
                Answer::Completed
            }
            Op::Fsync {
                inode,
                handle,
                datasync,
            } => {
                let (fd, _, opened) = self.resolve_file(inode, handle)?;
                let file = self.root.file_fd(&fd, access_mode(opened.mode))?;
                self.check_access(intent, live)?;
                if datasync {
                    fs::fdatasync(file)
                } else {
                    fs::fsync(file)
                }
                .map_err(fault)?;
                self.resolve_file(inode, handle)?;
                Answer::Completed
            }
            Op::Statfs { inode } => {
                let (fd, _, _) = self.resolve(inode)?;
                let stat = fs::fstatfs(&fd).map_err(fault)?;
                let block_size = stat.f_bsize.try_into().map_err(|_| Fault::Io)?;
                let fragment_size = stat.f_frsize.try_into().map_err(|_| Fault::Io)?;
                Answer::Space {
                    space: Space {
                        blocks: stat.f_blocks,
                        blocks_free: stat.f_bfree,
                        blocks_available: stat.f_bavail,
                        files: stat.f_files,
                        files_free: stat.f_ffree,
                        block_size,
                        fragment_size: if fragment_size == 0 {
                            block_size
                        } else {
                            fragment_size
                        },
                        name_length: u32::try_from(stat.f_namelen)
                            .map_err(|_| Fault::Io)?
                            .min(255),
                    },
                }
            }
            mutation => self.mutate(mutation, intent, bytes, live)?,
        };
        self.check_live(live)?;
        Ok((answer, Vec::new()))
    }

    fn check_live(&self, live: &impl Fn() -> bool) -> Result<(), Fault> {
        if !live() {
            return Err(Fault::Disconnected);
        }
        self.root.still_selected()
    }

    fn check_access(&self, intent: Intent, live: &impl Fn() -> bool) -> Result<(), Fault> {
        if !live() {
            return Err(Fault::Disconnected);
        }
        self.access.authorize(intent)?;
        self.root.still_selected()
    }

    fn reserve_handle(&mut self) -> Result<u64, Fault> {
        if self.access.full() {
            return Err(Fault::Busy);
        }
        increment(&mut self.next_file)
    }

    fn resolve_file(
        &mut self,
        inode: u64,
        handle: u64,
    ) -> Result<(OwnedFd, Stat, OpenFile), Fault> {
        let opened = self.access.file(inode, handle)?;
        match self.resolve(inode) {
            Ok((fd, stat, Kind::File)) => Ok((fd, stat, opened)),
            _ => {
                // A handle once observed outside the selected tree never becomes usable again.
                self.access.remove(handle);
                Err(Fault::Stale)
            }
        }
    }

    fn resolve(&self, inode: u64) -> Result<(OwnedFd, Stat, Kind), Fault> {
        let node = self.nodes.get(&inode).ok_or(Fault::Stale)?;
        self.mark(inode);
        let (fd, stat, kind) = self.root.resolve(&node.path)?;
        if kind != node.kind || Identity::from(&stat) != node.identity {
            return Err(Fault::Stale);
        }
        Ok((fd, stat, kind))
    }

    fn child(&mut self, parent: u64, name: Name) -> Result<Attr, Fault> {
        let (_, path) = self.child_path(parent, &name)?;
        let (_, stat, kind) = self.root.resolve(&path)?;
        self.resolve(parent)?;
        let identity = Identity::from(&stat);
        let key = (parent, name);
        let inode = if let Some(id) = self.children.get(&key).filter(|id| {
            self.nodes
                .get(id)
                .is_some_and(|node| node.identity == identity && node.kind == kind)
        }) {
            *id
        } else {
            self.make_room()?;
            let id = increment(&mut self.next_node)?;
            self.nodes.insert(
                id,
                Node {
                    path: path.into_boxed_path(),
                    kind,
                    identity,
                    parent,
                    used: Cell::new(self.clock),
                },
            );
            self.children.insert(key, id);
            id
        };
        self.mark(inode);
        attributes(inode, &stat, kind)
    }

    /// This one is in use, and so is every folder above it.
    fn mark(&self, mut inode: u64) {
        while let Some(node) = self.nodes.get(&inode)
            && node.used.replace(self.clock) != self.clock
        {
            inode = node.parent;
        }
    }

    /// A place for one more. When there is none, the quarter used longest ago is let go of: a folder of projects holds more files
    /// than are known at a time, and a share that refused every new one stayed useless until it was mounted again. The other
    /// device is told that a number let go of is stale, and its system finds the file again by its path. Never let go of are the
    /// root, a file that is open and what this very operation names.
    fn make_room(&mut self) -> Result<(), Fault> {
        if self.nodes.len() < MAX_NODES {
            return Ok(());
        }
        let open = self.access.open_nodes();
        let mut old: Vec<_> = self
            .nodes
            .iter()
            .filter(|(id, node)| **id != ROOT && node.used.get() < self.clock && !open.contains(id))
            // A folder was used whenever something in it was; between the two, what is inside goes first.
            .map(|(id, node)| {
                let depth = node.path.components().count();
                (node.used.get(), Reverse(depth), *id)
            })
            .collect();
        old.sort_unstable();
        old.truncate(MAX_NODES / 4);
        if old.is_empty() {
            return Err(Fault::Busy);
        }
        for (_, _, id) in old {
            self.nodes.remove(&id);
        }
        self.forget_missing();
        // A table that things were taken out of doubles before it is full again; one made anew does not.
        self.nodes = std::mem::take(&mut self.nodes).into_iter().collect();
        self.children = std::mem::take(&mut self.children).into_iter().collect();
        Ok(())
    }

    /// Nothing is kept about a node that is no longer known.
    fn forget_missing(&mut self) {
        self.children.retain(|_, id| self.nodes.contains_key(id));
        self.access.retain(|inode| self.nodes.contains_key(&inode));
        self.cookies
            .retain(|_, cursor| self.nodes.contains_key(&cursor.directory));
    }

    fn page(&mut self, inode: u64, after: u64) -> Result<Answer, Fault> {
        let (path, info, kind) = self.resolve(inode)?;
        if kind != Kind::Directory {
            return Err(Fault::NotDirectory);
        }
        let revision = Change::from(&info);
        let parent = self.nodes.get(&inode).ok_or(Fault::Stale)?.parent;
        let resume = if after == 0 {
            None
        } else {
            let cursor = self
                .cookies
                .get(&after)
                .filter(|cursor| cursor.directory == inode && cursor.change == revision)
                .ok_or(Fault::Stale)?;
            let Some(offset) = cursor.offset else {
                return Ok(Answer::Directory {
                    parent,
                    entries: Vec::new(),
                    next: after,
                    eof: true,
                });
            };
            Some(offset)
        };
        let fd = fs::openat(
            &path,
            ".",
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(fault)?;
        if let Some(offset) = resume {
            fs::seek(
                &fd,
                fs::SeekFrom::Start(offset.try_into().map_err(|_| Fault::Stale)?),
            )
            .map_err(fault)?;
        }
        let mut directory = Dir::new(fd).map_err(fault)?;
        let mut entries = Vec::new();
        let mut eof = false;
        let mut scanned = None;
        for _ in 0..MAX_SCANNED_PER_PAGE {
            let Some(entry) = directory.read() else {
                eof = true;
                break;
            };
            let entry = entry.map_err(fault)?;
            scanned = Some(entry.offset());
            let Ok(name) = Name::new(entry.file_name().to_bytes().to_vec()) else {
                continue;
            };
            let attr = match self.child(inode, name.clone()) {
                Ok(attr) => attr,
                Err(Fault::Access | Fault::NotFound | Fault::Unsupported) => continue,
                Err(other) => return Err(other),
            };
            let cookie = self.cursor(inode, revision, Some(entry.offset()))?;
            entries.push(Entry { name, attr, cookie });
            if entries.len() == MAX_PAGE {
                break;
            }
        }
        let (_, now, _) = self.resolve(inode)?;
        if Change::from(&now) != revision {
            return Err(Fault::Stale);
        }
        let next = match (eof, entries.last()) {
            (true, _) => self.cursor(inode, revision, None)?,
            (false, Some(entry)) => entry.cookie,
            (false, None) => self.cursor(inode, revision, Some(scanned.ok_or(Fault::Io)?))?,
        };
        Ok(Answer::Directory {
            parent,
            entries,
            next,
            eof,
        })
    }

    fn cursor(
        &mut self,
        directory: u64,
        change: Change,
        offset: Option<i64>,
    ) -> Result<u64, Fault> {
        let cookie = increment(&mut self.next_cookie)?;
        if self.cookies.len() >= MAX_COOKIES {
            self.cookies.pop_first();
        }
        self.cookies.insert(
            cookie,
            Cursor {
                directory,
                offset,
                change,
            },
        );
        Ok(cookie)
    }
}

fn access_mode(mode: OpenMode) -> OFlags {
    match mode {
        OpenMode::Read => OFlags::RDONLY,
        OpenMode::Write => OFlags::WRONLY,
        OpenMode::ReadWrite => OFlags::RDWR,
    }
}

fn timestamp(seconds: i64, nanos: u64) -> Result<Timestamp, Fault> {
    let stamp = Timestamp {
        seconds,
        nanos: u32::try_from(nanos).map_err(|_| Fault::Io)?,
    };
    stamp.valid().then_some(stamp).ok_or(Fault::Io)
}

fn increment(counter: &mut u64) -> Result<u64, Fault> {
    *counter = counter
        .checked_add(1)
        .filter(|next| *next <= i64::MAX as u64 - 2)
        .ok_or(Fault::Busy)?;
    Ok(*counter)
}

fn attributes(inode: u64, stat: &Stat, kind: Kind) -> Result<Attr, Fault> {
    Ok(Attr {
        inode,
        kind,
        size: stat.st_size.try_into().map_err(|_| Fault::Io)?,
        blocks: stat.st_blocks.try_into().map_err(|_| Fault::Io)?,
        modified: timestamp(stat.st_mtime, stat.st_mtime_nsec)?,
        accessed: timestamp(stat.st_atime, stat.st_atime_nsec)?,
        changed: timestamp(stat.st_ctime, stat.st_ctime_nsec)?,
        executable: kind == Kind::File && stat.st_mode & 0o100 != 0,
    })
}

#[cfg(test)]
mod tests;
