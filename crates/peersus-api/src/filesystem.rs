//! Scoped directories, provider mounts and duplex lanes. No OS descriptors, ambient
//! paths or authenticated peer identities cross these interfaces.

use crate::extension_data::ScopeId;
use serde::{Deserialize, Serialize};

pub const DIRECTORIES: &str = "peersus.directories";
pub const DIRECTORY_READ: &str = "directories.read";
pub const DIRECTORY_WRITE: &str = "directories.write";
pub const SET_LEVEL: &str = "set-level";
pub const STOP_NOW: &str = "stop-now";
/// Opens one of the caller's own shared folders or mount locations in this device's file manager. The application
/// resolves the folder from its own records; the extension names only its share (`volume`) or mount (`mount`/`saved`).
pub const REVEAL: &str = "reveal";
/// Saves (`remember: true`) or drops (`false`) the application's record of one of the caller's own live shares
/// (`volume`) or mounts (`mount`), so that it is restored after a restart, without changing what is live now. Saving
/// asks the person first; dropping does not.
pub const REMEMBER: &str = "remember";
/// A denied or timed-out native confirmation left the publication unchanged.
pub const SHARE_ACCESS_UNCHANGED: &str = "share-access-unchanged";
pub const MOUNTS: &str = "peersus.mounts";
pub const MOUNT_PROVIDE: &str = "mounts.provide";
/// An automatic mount was refused because the saved folder is no longer safe to use.
pub const MOUNT_LOCATION_CHANGED: &str = "mount-location-changed";
/// Linux adapter source and subtype, reserved to prevent recursive provider exports.
pub const MOUNT_SOURCE: &str = "peersus-provider";
pub const OPEN_DUPLEX: &str = "open-duplex";
pub const CLOSE_DUPLEX: &str = "close-duplex";
pub const PEER_SEND: &str = "peers.send";
pub const RECEIVE_DUPLEX: &str = "receive-duplex";
/// Prefix consumed by the dialing worker before its lease carries any guest bytes.
pub const LANE_READY: &[u8; 4] = b"PSL1";
/// Maximum JSON header; file data travels in a separate, bounded binary payload.
pub const MAX_HEADER: usize = 32 * 1024;
/// An attached local directory or mount stream is usable after this byte.
pub const ATTACHED: u8 = 1;
pub const MAX_READ: u32 = 64 * 1024;
pub const MAX_WRITE: u32 = 64 * 1024;
/// An open handle may finish after narrowing; only progress in the withdrawn direction renews it.
pub const DRAIN_IDLE_SECONDS: u64 = 30;
pub const MAX_OPEN_FILES: usize = 64;
/// Requests on one filesystem stream are ordered and may have this many in flight.
pub const MAX_IN_FLIGHT: usize = 4;
pub const MAX_PAGE: usize = 16;
pub const ROOT: u64 = 1;
/// One absolute deadline for a request from the kernel to a provider.
pub const OPERATION_SECONDS: u64 = 4;

/// One raw Linux basename. Case, non-UTF-8 bytes and backslashes have no special meaning.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(try_from = "Vec<u8>")]
pub struct Name(Vec<u8>);

impl Name {
    pub fn new(bytes: Vec<u8>) -> Result<Self, Fault> {
        Self::try_from(bytes)
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0
    }
}

impl TryFrom<Vec<u8>> for Name {
    type Error = Fault;

    fn try_from(bytes: Vec<u8>) -> Result<Self, Self::Error> {
        if !(1..=255).contains(&bytes.len())
            || matches!(bytes.as_slice(), b"." | b"..")
            || bytes.iter().any(|b| matches!(b, b'/' | 0))
        {
            return Err(Fault::Invalid);
        }
        Ok(Self(bytes))
    }
}

/// The maximum access authorized for a share, lane, or provider mount.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Access {
    ReadOnly,
    ReadWrite,
}

impl Access {
    pub const fn writable(self) -> bool {
        matches!(self, Self::ReadWrite)
    }

    /// Two independent approvals can only restrict each other.
    pub const fn limited_to(self, other: Self) -> Self {
        if self.writable() && other.writable() {
            Self::ReadWrite
        } else {
            Self::ReadOnly
        }
    }
}

/// Publication ceiling set at the publisher. `Off` is never an offer or a mount mode.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ShareLevel {
    #[default]
    Off,
    ReadOnly,
    ReadWrite,
}

impl ShareLevel {
    pub const fn access(self) -> Option<Access> {
        match self {
            Self::Off => None,
            Self::ReadOnly => Some(Access::ReadOnly),
            Self::ReadWrite => Some(Access::ReadWrite),
        }
    }

    /// The device grant is independent of the publication, and can never be raised by it.
    pub const fn effective(self, device: Option<Access>) -> Option<Access> {
        match (self.access(), device) {
            (Some(level), Some(device)) => Some(level.limited_to(device)),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShareLevelRequest {
    pub volume: ScopeId,
    pub level: ShareLevel,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DirectoryBind {
    pub directory: u64,
    pub lane: u64,
}

/// Access on one open handle, independent of the lane's maximum access.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OpenMode {
    Read,
    Write,
    ReadWrite,
}

impl OpenMode {
    pub const fn writable(self) -> bool {
        !matches!(self, Self::Read)
    }

    pub const fn readable(self) -> bool {
        !matches!(self, Self::Write)
    }
}

/// POSIX time: signed whole seconds and a positive fraction of that second.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Timestamp {
    pub seconds: i64,
    pub nanos: u32,
}

impl Timestamp {
    pub const fn valid(self) -> bool {
        self.nanos < 1_000_000_000
    }
}

/// A timestamp selected by the client or the publisher's own current time.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "time", rename_all = "kebab-case", deny_unknown_fields)]
pub enum SetTime {
    Now,
    Exact { stamp: Timestamp },
}

impl SetTime {
    const fn valid(self) -> bool {
        match self {
            Self::Now => true,
            Self::Exact { stamp } => stamp.valid(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Directory,
    File,
}

/// Attributes carry no imported uid, gid or set-id bits. Only regular files can
/// advertise that their owner may execute them.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Attr {
    pub inode: u64,
    pub kind: Kind,
    pub size: u64,
    pub blocks: u64,
    pub modified: Timestamp,
    pub accessed: Timestamp,
    pub changed: Timestamp,
    pub executable: bool,
}

impl Attr {
    fn valid(&self) -> bool {
        self.inode != 0
            && (self.inode != ROOT || self.kind == Kind::Directory)
            && self.size <= i64::MAX as u64
            && self.modified.valid()
            && self.accessed.valid()
            && self.changed.valid()
            && (!self.executable || self.kind == Kind::File)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub name: Name,
    pub attr: Attr,
    /// A positive, lease-local, ordered continuation position. Zero starts enumeration.
    pub cookie: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Space {
    pub blocks: u64,
    pub blocks_free: u64,
    pub blocks_available: u64,
    pub files: u64,
    pub files_free: u64,
    pub block_size: u32,
    pub fragment_size: u32,
    pub name_length: u32,
}

impl Space {
    fn valid(&self) -> bool {
        self.blocks_available <= self.blocks_free
            && self.blocks_free <= self.blocks
            && self.files_free <= self.files
            && self.block_size != 0
            && self.fragment_size != 0
            && (1..=255).contains(&self.name_length)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Fault {
    Invalid,
    NotFound,
    NotDirectory,
    IsDirectory,
    Access,
    ReadOnly,
    AlreadyExists,
    NotEmpty,
    NoSpace,
    Quota,
    TooLarge,
    Busy,
    Stale,
    Unsupported,
    Disconnected,
    Io,
}

impl std::fmt::Display for Fault {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(out, "{self:?}")
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Op {
    Lookup {
        parent: u64,
        name: Name,
    },
    Getattr {
        inode: u64,
    },
    ReadDir {
        inode: u64,
        after: u64,
    },
    Open {
        inode: u64,
        mode: OpenMode,
        append: bool,
    },
    Read {
        inode: u64,
        handle: u64,
        offset: u64,
        size: u32,
    },
    Write {
        inode: u64,
        handle: u64,
        offset: u64,
        size: u32,
    },
    Create {
        parent: u64,
        name: Name,
        mode: OpenMode,
        append: bool,
        executable: bool,
    },
    Mkdir {
        parent: u64,
        name: Name,
    },
    Unlink {
        parent: u64,
        name: Name,
    },
    Rmdir {
        parent: u64,
        name: Name,
    },
    Rename {
        parent: u64,
        name: Name,
        new_parent: u64,
        new_name: Name,
        replace: bool,
    },
    Setattr {
        inode: u64,
        handle: Option<u64>,
        size: Option<u64>,
        modified: Option<SetTime>,
        accessed: Option<SetTime>,
    },
    Flush {
        inode: u64,
        handle: u64,
    },
    Fsync {
        inode: u64,
        handle: u64,
        datasync: bool,
    },
    Release {
        inode: u64,
        handle: u64,
    },
    Statfs {
        inode: u64,
    },
}

impl Op {
    /// Does this request need write authority on both ends of a lane?
    pub const fn requires_write(&self) -> bool {
        match self {
            Self::Open { mode, .. } => mode.writable(),
            Self::Write { .. }
            | Self::Create { .. }
            | Self::Mkdir { .. }
            | Self::Unlink { .. }
            | Self::Rmdir { .. }
            | Self::Rename { .. }
            | Self::Setattr { .. } => true,
            Self::Lookup { .. }
            | Self::Getattr { .. }
            | Self::ReadDir { .. }
            | Self::Read { .. }
            | Self::Flush { .. }
            | Self::Fsync { .. }
            | Self::Release { .. }
            | Self::Statfs { .. } => false,
        }
    }
}

fn valid_handle(inode: u64, handle: u64) -> bool {
    inode != 0 && handle != 0
}

fn valid_range(inode: u64, handle: u64, offset: u64, size: u32, limit: u32) -> bool {
    valid_handle(inode, handle)
        && (1..=limit).contains(&size)
        && offset
            .checked_add(u64::from(size))
            .is_some_and(|end| end <= i64::MAX as u64)
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub id: u64,
    pub epoch: u64,
    pub op: Op,
}

impl Request {
    /// Check bounds before work is queued or a read buffer is allocated.
    pub fn valid(&self) -> bool {
        self.id != 0
            && self.epoch != 0
            && match &self.op {
                Op::Lookup { parent, .. }
                | Op::Mkdir { parent, .. }
                | Op::Unlink { parent, .. }
                | Op::Rmdir { parent, .. } => *parent != 0,
                Op::Getattr { inode } | Op::Statfs { inode } => *inode != 0,
                Op::Open {
                    inode,
                    mode,
                    append,
                } => *inode != 0 && (!*append || mode.writable()),
                Op::Create {
                    parent,
                    mode,
                    append,
                    ..
                } => *parent != 0 && (!*append || mode.writable()),
                Op::ReadDir { inode, after } => *inode != 0 && *after <= i64::MAX as u64 - 2,
                Op::Read {
                    inode,
                    handle,
                    offset,
                    size,
                } => valid_range(*inode, *handle, *offset, *size, MAX_READ),
                Op::Write {
                    inode,
                    handle,
                    offset,
                    size,
                } => valid_range(*inode, *handle, *offset, *size, MAX_WRITE),
                Op::Rename {
                    parent, new_parent, ..
                } => *parent != 0 && *new_parent != 0,
                Op::Setattr {
                    inode,
                    handle,
                    size,
                    modified,
                    accessed,
                } => {
                    *inode != 0
                        && *handle != Some(0)
                        && size.is_none_or(|size| size <= i64::MAX as u64)
                        && (size.is_some() || modified.is_some() || accessed.is_some())
                        && modified.is_none_or(SetTime::valid)
                        && accessed.is_none_or(SetTime::valid)
                }
                Op::Release { inode, handle }
                | Op::Flush { inode, handle }
                | Op::Fsync { inode, handle, .. } => valid_handle(*inode, *handle),
            }
    }

    /// The number of bytes immediately after an admitted request header.
    pub fn data_len(&self) -> usize {
        match self.op {
            Op::Write { size, .. } => size as usize,
            _ => 0,
        }
    }

    pub fn reply(&self, answer: Answer) -> Response {
        Response {
            id: self.id,
            epoch: self.epoch,
            answer,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Answer {
    Error {
        fault: Fault,
    },
    Attributes {
        attr: Attr,
    },
    Directory {
        parent: u64,
        entries: Vec<Entry>,
        next: u64,
        eof: bool,
    },
    Opened {
        handle: u64,
    },
    Created {
        attr: Attr,
        handle: u64,
    },
    Written {
        len: u32,
    },
    Completed,
    Data {
        len: u32,
    },
    Released,
    Space {
        space: Space,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Response {
    pub id: u64,
    pub epoch: u64,
    pub answer: Answer,
}

/// Publisher-authoritative state for one attachment, independent of the kernel mount mode.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DirectoryStatus {
    /// Rights on this binding, which cannot exceed the mode of its initial bind.
    pub access: Option<Access>,
    /// Rights a new authenticated bind could get now, before the mounter's own consent.
    pub next_mount: Option<Access>,
    pub draining: u16,
}

impl DirectoryStatus {
    pub const fn valid(self) -> bool {
        self.draining as usize <= MAX_OPEN_FILES
            && match (self.access, self.next_mount) {
                (Some(access), Some(next)) => !access.writable() || next.writable(),
                (None, _) => true,
                (Some(_), None) => false,
            }
    }
}

/// Frames on the publisher's local directory stream. Only a result can carry binary data.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
pub enum DirectoryMessage {
    Result { response: Response },
    Status { status: DirectoryStatus },
}

impl Response {
    /// Match the exact admitted operation and lease, before reading any binary payload.
    pub fn matches(&self, request: &Request) -> bool {
        self.id == request.id
            && self.epoch == request.epoch
            && request.valid()
            && match (&request.op, &self.answer) {
                (_, Answer::Error { .. }) | (Op::Release { .. }, Answer::Released) => true,
                (Op::Lookup { parent, .. }, Answer::Attributes { attr }) => {
                    attr.valid() && attr.inode != ROOT && attr.inode != *parent
                }
                (Op::Mkdir { parent, .. }, Answer::Attributes { attr }) => {
                    attr.valid()
                        && attr.kind == Kind::Directory
                        && attr.inode != ROOT
                        && attr.inode != *parent
                }
                (Op::Create { parent, .. }, Answer::Created { attr, handle }) => {
                    attr.valid()
                        && attr.kind == Kind::File
                        && attr.inode != ROOT
                        && attr.inode != *parent
                        && *handle != 0
                }
                (
                    Op::Getattr { inode } | Op::Setattr { inode, .. },
                    Answer::Attributes { attr },
                ) => attr.valid() && *inode == attr.inode,
                (Op::Open { .. }, Answer::Opened { handle }) => *handle != 0,
                (Op::Read { size, .. }, Answer::Data { len }) => len <= size,
                (Op::Write { size, .. }, Answer::Written { len }) => (1..=*size).contains(len),
                (
                    Op::Unlink { .. }
                    | Op::Rmdir { .. }
                    | Op::Rename { .. }
                    | Op::Flush { .. }
                    | Op::Fsync { .. },
                    Answer::Completed,
                ) => true,
                (Op::Statfs { .. }, Answer::Space { space }) => space.valid(),
                (
                    Op::ReadDir { inode, after },
                    Answer::Directory {
                        parent,
                        entries,
                        next,
                        eof,
                    },
                ) => {
                    let mut previous = *after;
                    let mut names = std::collections::BTreeSet::new();
                    *parent != 0
                        && (*inode != ROOT || *parent == ROOT)
                        && entries.len() <= MAX_PAGE
                        && *next <= i64::MAX as u64 - 2
                        && (if let Some(last) = entries.last() {
                            last.cookie <= *next
                        } else if *eof {
                            *next >= *after
                        } else {
                            *next > *after
                        })
                        && entries.iter().all(|entry| {
                            let valid = entry.attr.valid()
                                && entry.attr.inode != ROOT
                                && entry.attr.inode != *inode
                                && names.insert(&entry.name)
                                && entry.cookie > previous
                                && entry.cookie <= i64::MAX as u64 - 2;
                            previous = entry.cookie;
                            valid
                        })
                }
                _ => false,
            }
    }

    pub fn data_len(&self) -> usize {
        match self.answer {
            Answer::Data { len } => len as usize,
            _ => 0,
        }
    }
}

/// Typed directory operations use a fresh request index within one authenticated lease.
#[derive(Debug)]
pub struct Sequence {
    epoch: u64,
    last: u64,
}

impl Sequence {
    pub fn new(epoch: u64) -> Self {
        Self { epoch, last: 0 }
    }

    pub fn admit(&mut self, request: &Request) -> bool {
        if request.epoch != self.epoch || request.id <= self.last || !request.valid() {
            return false;
        }
        self.last = request.id;
        true
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MountState {
    Starting,
    MountedReadOnly,
    MountedReadWrite,
    Disconnected,
    Revoked,
    Unavailable,
    Unmounted,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ConnectionPath {
    Direct,
    Relay,
    #[default]
    Unknown,
}

/// An admitted provider attachment; the kernel and protected location are not ready yet.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MountStart {
    pub mount: u64,
    pub epoch: u64,
    pub claim: u64,
    pub saved: Option<ScopeId>,
    pub access: Access,
    /// An ended mount of this caller at the same chosen location, retired only on publication.
    pub replaces: Option<u64>,
}

impl MountStart {
    pub const fn valid(&self) -> bool {
        self.mount != 0
            && self.epoch != 0
            && self.claim != 0
            && match self.replaces {
                Some(previous) => previous != 0 && previous != self.mount,
                None => true,
            }
    }
}

/// User-visible mount state is independent of the current path of a bound lane.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MountStatus {
    pub state: MountState,
    pub path: ConnectionPath,
    pub location: Option<String>,
}

/// One local publication, whether it is offered, held off, or finishing old handles. `location` is the shared folder on
/// this device, shown to this device's own person; it is never sent to another device.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalShare {
    pub volume: ScopeId,
    pub directory: Option<u64>,
    pub label: String,
    pub location: Option<String>,
    pub level: ShareLevel,
    pub remembered: bool,
    pub state: ShareState,
    pub draining: ShareDrain,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ShareState {
    Ready,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShareDrain {
    pub read_only: u16,
    pub stops: u16,
}

/// A live local reference with the maximum rights for this lane's authenticated device.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DirectoryOffer {
    pub directory: u64,
    pub access: Access,
}

/// No stable device key is returned. `device` is this run's caller-scoped alias. `location` is the local folder the
/// mount appears in, shown to this device's own person; it is never sent to another device.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedMount {
    pub id: ScopeId,
    pub volume: ScopeId,
    pub device: Option<String>,
    pub label: String,
    pub location: Option<String>,
    pub requested_access: Access,
}
