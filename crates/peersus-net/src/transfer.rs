//! Built-in transfer data plane. Receiving begins only after local acceptance.
use crate::{
    parts::{Part, Parts},
    transport,
};
use iroh::endpoint::{ReadError, ReadExactError, RecvStream, SendStream, VarInt, WriteError};
use peersus_core::model::{MAX_TRANSFER_TEXT_BYTES, PeerId, TransferKind, TransferText};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    io::{self, SeekFrom},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

const CHUNK: usize = 64 * 1024;
const STALL: Duration = Duration::from_secs(30);
pub const RESUME_MIN: u64 = peersus_core::config::RESUME_MIN_BYTES;
/// What a sender resets its stream with when its person pauses the transfer: the receiver keeps its part as for a break.
/// Any other reset is the sender letting go of the transfer.
const PAUSED: VarInt = VarInt::from_u32(1);
/// A part being received is forced to disk, and its record brought up to it, no more often than this and this many bytes.
const SYNC_EVERY: Duration = Duration::from_secs(2);
const SYNC_BYTES: u64 = 4 * 1024 * 1024;

/// How long the other device may take to say what the bytes it already holds are: it reads them all back from its disk.
fn prefix_wait(from: u64) -> Duration {
    STALL + Duration::from_secs(from / (4 * 1024 * 1024))
}

/// The slowest the end of a file may travel. A write to the other device returns when the transport has taken the bytes, not
/// when they arrived, and the transport takes up to [`transport::SEND_WINDOW`] of them ahead: once the last byte is handed
/// over there is no write left to stall, and what is still on its way is waited for at no less than this.
const SLOWEST: u64 = 16 * 1024;

/// How long the bytes still on their way may take to arrive, when `handed` of them were handed to the transport by this sending.
fn arrival_wait(handed: u64) -> Duration {
    STALL + Duration::from_secs(handed.min(transport::SEND_WINDOW) / SLOWEST)
}

/// How long the other device may take, once it has every byte, to say that it kept the file: it writes out what it holds
/// unread, forces the file to disk and publishes it. Counted as [`prefix_wait`] is, for the same disk.
pub(crate) fn kept_wait(bytes: u64) -> Duration {
    prefix_wait(bytes)
}
pub const MAX_FILE_BYTES: u64 = 1 << 40;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Offer {
    pub id: String,
    pub name: String,
    pub bytes: u64,
    /// Required on the wire; a sender-provided name cannot classify a payload.
    pub kind: TransferKind,
    /// Folders this file sits in, outermost first, each one portable basename.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<Vec<String>>,
}
impl Offer {
    pub fn validate(&self) -> Result<(), Error> {
        if self.id.len() != 32 || !self.id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Error::InvalidOffer);
        }
        match self.kind {
            TransferKind::File if self.bytes <= MAX_FILE_BYTES => {
                self.validate_name()?;
                self.validate_folders()
            }
            TransferKind::Text
                if self.bytes <= MAX_TRANSFER_TEXT_BYTES as u64
                    && self.folder.is_none()
                    && self.name.is_empty() =>
            {
                Ok(())
            }
            _ => Err(Error::InvalidOffer),
        }
    }

    /// The rule for ONE name, a file's or a folder's: the same text as before folders existed, so what a file may be called did not
    /// change.
    fn validate_name(&self) -> Result<(), Error> {
        // A portable basename is stricter than Path::file_name on any single OS.
        if self.name.is_empty()
            || self.name.len() > 240
            || self.name == "."
            || self.name == ".."
            || self.name.ends_with(['.', ' '])
            || self.name.chars().any(|c| {
                c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
            })
        {
            return Err(Error::InvalidOffer);
        }
        let stem = self
            .name
            .split('.')
            .next()
            .unwrap_or_default()
            .to_ascii_uppercase();
        if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || ((stem.starts_with("COM") || stem.starts_with("LPT"))
                && stem.len() == 4
                && matches!(stem.as_bytes()[3], b'1'..=b'9'))
        {
            return Err(Error::InvalidOffer);
        }
        Ok(())
    }
}

/// The deepest a folder may be inside what was sent. A sender that nests without end is a sender writing paths for the receiver.
pub const MAX_FOLDER_DEPTH: usize = 32;
/// The most characters in all the names of one path, so that what is built from them stays a path every system accepts.
pub const MAX_FOLDER_CHARS: usize = 1024;

impl Offer {
    /// Whether `name` is one name of a path: judged by exactly the rule a file's own name is, so that a folder is never named with
    /// anything a file could not be (no separator, no `.` or `..`, no device name, no trailing dot or space).
    pub(crate) fn is_one_name(name: &str) -> bool {
        Offer {
            id: "0".repeat(32),
            name: name.to_owned(),
            bytes: 0,
            kind: TransferKind::File,
            folder: None,
        }
        .validate_name()
        .is_ok()
    }

    /// The folders this file sits in, inside what was sent, as a list of names and never as one string with separators: there is
    /// then nothing to split and no way to write a step up. Empty for a file that was sent alone.
    pub fn folders(&self) -> &[String] {
        self.folder.as_deref().unwrap_or(&[])
    }

    /// Whether the folders of this offer can be built under a folder the person chose: each is one name by the rule of a file's
    /// name, there are not too many, and they are not too long all together.
    fn validate_folders(&self) -> Result<(), Error> {
        let folders = self.folders();
        if folders.len() > MAX_FOLDER_DEPTH
            || folders
                .iter()
                .map(|name| name.chars().count())
                .sum::<usize>()
                > MAX_FOLDER_CHARS
            || !folders.iter().all(|name| Self::is_one_name(name))
        {
            return Err(Error::InvalidOffer);
        }
        Ok(())
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid transfer offer")]
    InvalidOffer,
    #[error("file changed while being sent")]
    Changed,
    #[error("transfer was interrupted or timed out")]
    Interrupted,
    /// The other device let go of the transfer while the connection to it stood: its person stopped it, or it could not go on
    /// (no room, a file in the way). Not a fault of the network, and said apart from one.
    #[error("the other device stopped the transfer")]
    Stopped,
    /// The sending device's person paused it: what arrived is kept as for a break, to go on when that person asks.
    #[error("the transfer was paused by the device sending it")]
    Paused,
    #[error("transfer checksum did not match; nothing was published")]
    Integrity,
    #[error("received text is not valid UTF-8")]
    InvalidText,
    #[error("destination already exists; it was not overwritten")]
    Exists,
    #[error("could not read or write the selected file")]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Control(#[from] transport::Error),
}

/// How a write to the other device ended. It stopped reading while the connection stood: it let go of the transfer. Anything
/// else, a stall included, is an interruption.
fn wrote(ended: Result<Result<(), WriteError>, tokio::time::error::Elapsed>) -> Result<(), Error> {
    match ended {
        Ok(Ok(())) => Ok(()),
        Ok(Err(WriteError::Stopped(_))) => Err(Error::Stopped),
        _ => Err(Error::Interrupted),
    }
}

/// How a read from the other device ended. Its stream ended before all the bytes it offered, or was reset, while the connection
/// stood: it let go of the transfer (a stream that is let go of ends; it is not left open).
fn took(
    ended: Result<Result<(), ReadExactError>, tokio::time::error::Elapsed>,
) -> Result<(), Error> {
    match ended {
        Ok(Ok(())) => Ok(()),
        Ok(Err(ReadExactError::ReadError(ReadError::Reset(code)))) if code == PAUSED => {
            Err(Error::Paused)
        }
        Ok(Err(
            ReadExactError::FinishedEarly(_) | ReadExactError::ReadError(ReadError::Reset(_)),
        )) => Err(Error::Stopped),
        _ => Err(Error::Interrupted),
    }
}

enum Payload {
    File(tokio::fs::File),
    Text(TransferText),
}

/// Keep an opened file so path replacement cannot redirect it, or hold bounded text in memory.
pub struct Source {
    payload: Payload,
    pub offer: Offer,
}
impl Source {
    pub fn text(text: TransferText) -> Self {
        let offer = Offer {
            id: hex::encode(rand::random::<[u8; 16]>()),
            kind: TransferKind::Text,
            name: String::new(),
            bytes: text.as_str().len() as u64,
            folder: None,
        };
        Self {
            payload: Payload::Text(text),
            offer,
        }
    }

    pub async fn open(path: &Path) -> Result<Self, Error> {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or(Error::InvalidOffer)?
            .to_owned();
        Self::from_file(std::fs::File::open(path)?, &name).await
    }

    /// A file that is already open, offered under `name`. The `File` is kept and read where it is: nothing is
    /// copied and nothing is opened a second time, so it does not matter that it has no path, as a file the system
    /// handed over as a descriptor has none (and a provider may hand over a pipe, which no path could open).
    /// `name` is judged by the same rule as any other offer, and a handle on anything but a file is refused.
    pub async fn from_file(file: std::fs::File, name: &str) -> Result<Self, Error> {
        Self::from_file_in(file, name, None).await
    }

    pub(crate) async fn from_file_in(
        file: std::fs::File,
        name: &str,
        folder: Option<Vec<String>>,
    ) -> Result<Self, Error> {
        let file = tokio::fs::File::from_std(file);
        let metadata = file.metadata().await?;
        if !metadata.is_file() {
            return Err(Error::InvalidOffer);
        }
        let offer = Offer {
            id: hex::encode(rand::random::<[u8; 16]>()),
            kind: TransferKind::File,
            name: name.to_owned(),
            bytes: metadata.len(),
            // None for a file sent alone.
            folder: folder.filter(|names| !names.is_empty()),
        };
        offer.validate()?;
        Ok(Self {
            payload: Payload::File(file),
            offer,
        })
    }

    /// Tell the other device that the transfer on `stream` is paused, not let go of, so that it keeps what arrived.
    pub(crate) fn pause(stream: &mut SendStream) {
        // A stream already closed has nothing to tell.
        let _ = stream.reset(PAUSED);
    }

    /// Whether a part of this could be kept by the device it is sent to, so that it is worth holding on to when a connection breaks.
    pub fn resumable(&self) -> bool {
        matches!(self.payload, Payload::File(_)) && self.offer.bytes >= RESUME_MIN
    }

    /// Transfer exactly the offered bytes, followed by their SHA-256 digest. The source is kept: the same offer can be sent again.
    ///
    /// `resume` is what the other device answered when it holds the beginning of this very offer: how many bytes, and the stream it
    /// says their digest on. The same bytes are read here and their digest compared: equal, only the rest is sent; not equal (the
    /// file changed, or the part did), it is told to start over and everything is sent. Either way the digest at the end is of the
    /// whole file, on both devices, so that a part can never make a file that is not the one offered.
    pub async fn send(
        &mut self,
        stream: &mut SendStream,
        resume: Option<(u64, &mut RecvStream)>,
        mut progress: impl FnMut(u64),
    ) -> Result<(), Error> {
        let total = self.offer.bytes;
        let file = match &mut self.payload {
            Payload::File(file) => file,
            Payload::Text(text) => {
                if resume.is_some() {
                    return Err(Error::InvalidOffer);
                }
                let bytes = text.as_str().as_bytes();
                wrote(tokio::time::timeout(STALL, stream.write_all(bytes)).await)?;
                return finish_send(stream, Sha256::digest(bytes).into(), total).await;
            }
        };
        file.seek(SeekFrom::Start(0)).await?;
        let mut buffer = vec![0; CHUNK];
        let mut digest = Sha256::new();
        let mut sent = 0;
        if let Some((from, answers)) = resume {
            if from == 0 || from > total {
                return Err(Error::InvalidOffer);
            }
            let mut left = from;
            while left > 0 {
                let wanted = left.min(CHUNK as u64) as usize;
                let count = file.read(&mut buffer[..wanted]).await?;
                if count == 0 {
                    return Err(Error::Changed);
                }
                digest.update(&buffer[..count]);
                left -= count as u64;
            }
            let mut theirs = [0; 32];
            took(tokio::time::timeout(prefix_wait(from), answers.read_exact(&mut theirs)).await)?;
            let same = theirs == <[u8; 32]>::from(digest.clone().finalize());
            wrote(tokio::time::timeout(STALL, stream.write_all(&[u8::from(same)])).await)?;
            if same {
                sent = from;
                progress(sent);
            } else {
                file.seek(SeekFrom::Start(0)).await?;
                digest = Sha256::new();
            }
        }
        let resumed = sent;
        while sent < total {
            let wanted = (total - sent).min(CHUNK as u64) as usize;
            let count = file.read(&mut buffer[..wanted]).await?;
            if count == 0 {
                return Err(Error::Changed);
            }
            wrote(tokio::time::timeout(STALL, stream.write_all(&buffer[..count])).await)?;
            digest.update(&buffer[..count]);
            sent += count as u64;
            // Handed to the transport, which is ahead of the other device: the last byte is not counted here. Whoever hears
            // that the file was kept counts the whole of it.
            progress(sent.min(total - 1));
        }
        if file.read(&mut buffer[..1]).await? != 0 {
            return Err(Error::Changed);
        }
        finish_send(stream, digest.finalize().into(), total - resumed).await
    }
}

/// The digest and the end of the stream, and then the wait for the other device to have every byte: `handed` of them were
/// handed to the transport by this sending.
///
/// WHY THE WAIT IS HERE. The word that the file was kept was waited for from the moment the last byte was handed over, for a
/// fixed time, while megabytes could still be on their way: on a path that carries less than that in the time, a transfer that
/// was moving ended at the sender as timed out, with every byte counted as sent. A device that stops taking the bytes ends
/// the wait too, and so does a connection that breaks: the word, read after this, says which.
async fn finish_send(stream: &mut SendStream, hash: [u8; 32], handed: u64) -> Result<(), Error> {
    wrote(tokio::time::timeout(STALL, stream.write_all(&hash)).await)?;
    stream.finish().map_err(|_| Error::Interrupted)?;
    tokio::time::timeout(arrival_wait(handed), stream.stopped())
        .await
        .map(|_| ())
        .map_err(|_| Error::Interrupted)
}

/// The name of a file being received: its own, that nothing else has.
fn part_name() -> String {
    format!(".peersus-{}.part", hex::encode(rand::random::<[u8; 8]>()))
}

/// A name read back from the record of kept parts is used only as one name inside its folder.
fn one_part_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\', '\0'])
}

/// A folder that is open, and that every step after it is made RELATIVE to.
///
/// WHY A HANDLE AND NOT A PATH. A path is looked at and then used, and in between anyone who can write in the folder the person chose
/// can put a link where a level was: a path checked one moment is another path the next. A handle on an open folder does not
/// change when its name does. So the chosen folder is opened once, and each level is then opened inside the one before, with the
/// link refused at that very open (`NOFOLLOW`), and what is made, written and published is made inside the last handle: there is
/// no path left to swap. The answer a person is given at the end is a path, for them to read; nothing is done with it.
struct Folder {
    #[cfg(unix)]
    handle: std::os::fd::OwnedFd,
    /// Windows has no `openat`: `cap-std` reaches every name relative to this handle and never
    /// out of it, and the levels are opened without following a link or junction.
    #[cfg(windows)]
    handle: cap_std::fs::Dir,
}

#[cfg(unix)]
impl Folder {
    /// Open `base`, the folder the person chose, and make and enter each of `names` inside it, one level at a time. A level that is
    /// there must be a real folder, and a link is refused where it is opened. A folder that is there is used, not refused: two
    /// folders sent into the same place meet in it, and what they hold stays protected, since a file is published without replacing
    /// one that exists. The names were judged by [`Offer::validate`] and are judged again here, because this is what touches the disk.
    ///
    /// With `make` false nothing is made: a level that is not there is an error, for looking at what an earlier run left.
    fn walk(base: &Path, names: &[String], make: bool) -> Result<Self, Error> {
        use rustix::fs::{Mode, OFlags, mkdirat, openat};
        let directory = OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::RDONLY;
        // The chosen folder itself is followed if it is a link: the person chose it, and it is the one thing not named by the sender.
        let chosen = std::fs::File::open(base)?;
        if !chosen.metadata()?.is_dir() {
            return Err(Error::InvalidOffer);
        }
        let mut handle: std::os::fd::OwnedFd = chosen.into();
        for name in names {
            if !Offer::is_one_name(name) {
                return Err(Error::InvalidOffer);
            }
            if make {
                match mkdirat(&handle, name.as_str(), Mode::from_raw_mode(0o755)) {
                    Ok(()) => {}
                    Err(error) if error == rustix::io::Errno::EXIST => {}
                    Err(error) => return Err(Error::Io(error.into())),
                }
            }
            // Opened as a folder and without following: whatever is at this name now (a link, a file, another thing) is refused
            // here, on the way in, and the handle that comes back is a real folder.
            handle = openat(&handle, name.as_str(), directory, Mode::empty())
                .map_err(|_| Error::InvalidOffer)?;
        }
        Ok(Self { handle })
    }

    /// A new file for the bytes as they arrive, with a name of its own that nothing else has: made inside this folder and refused if
    /// there is anything by that name already, and never through a link.
    fn open(base: &Path, names: &[String]) -> Result<Self, Error> {
        Self::walk(base, names, true)
    }

    #[cfg(test)]
    fn stage(&self) -> Result<Staged<'_>, Error> {
        self.stage_as(part_name(), true)
    }

    /// The file `name` inside this folder, never through a link. `new`: made here and refused if anything has that name. Not
    /// `new`: the part an earlier connection left, which must be there and be a plain file.
    fn stage_as(&self, name: String, new: bool) -> Result<Staged<'_>, Error> {
        use rustix::fs::{Mode, OFlags, openat};
        if !one_part_name(&name) {
            return Err(Error::InvalidOffer);
        }
        let mut flags = OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        if new {
            flags |= OFlags::CREATE | OFlags::EXCL;
        }
        let file = openat(
            &self.handle,
            name.as_str(),
            flags,
            Mode::from_raw_mode(0o600),
        )
        .map_err(|error| Error::Io(error.into()))?;
        let file = std::fs::File::from(file);
        if !new && !file.metadata()?.is_file() {
            return Err(Error::InvalidOffer);
        }
        Ok(Staged {
            folder: self,
            name,
            file: Some(file),
            published: false,
            kept: false,
        })
    }

    /// Remove the file `name` from this folder. One that is not there is no error.
    fn remove(&self, name: &str) -> io::Result<()> {
        if !one_part_name(name) {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        match rustix::fs::unlinkat(&self.handle, name, rustix::fs::AtFlags::empty()) {
            Ok(()) => Ok(()),
            Err(error) if error == rustix::io::Errno::NOENT => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    /// How long the plain file `name` in this folder is; `None` when there is none, or what is there is not a plain file.
    fn length(&self, name: &str) -> Option<u64> {
        use rustix::fs::{Mode, OFlags, openat};
        if !one_part_name(name) {
            return None;
        }
        let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
        let file = std::fs::File::from(openat(&self.handle, name, flags, Mode::empty()).ok()?);
        let metadata = file.metadata().ok()?;
        metadata.is_file().then_some(metadata.len())
    }
}

#[cfg(windows)]
impl Folder {
    /// As on Unix: the chosen folder followed, each level made and entered inside the one before,
    /// a link or junction at a level refused where it is opened.
    fn walk(base: &Path, names: &[String], make: bool) -> Result<Self, Error> {
        use cap_fs_ext::DirExt;
        use cap_std::{ambient_authority, fs::Dir};
        if !std::fs::metadata(base)?.is_dir() {
            return Err(Error::InvalidOffer);
        }
        let mut handle = Dir::open_ambient_dir(base, ambient_authority())?;
        for name in names {
            if !Offer::is_one_name(name) {
                return Err(Error::InvalidOffer);
            }
            if make {
                match handle.create_dir(name) {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(error) => return Err(Error::Io(error)),
                }
            }
            handle = handle
                .open_dir_nofollow(name)
                .map_err(|_| Error::InvalidOffer)?;
        }
        Ok(Self { handle })
    }

    /// A new file of its own name, refused if anything is there already, never through a link.
    fn open(base: &Path, names: &[String]) -> Result<Self, Error> {
        Self::walk(base, names, true)
    }

    #[cfg(test)]
    fn stage(&self) -> Result<Staged<'_>, Error> {
        self.stage_as(part_name(), true)
    }

    /// As on Unix: made new and refused if the name is taken, or the plain file an earlier connection left; never through a link.
    fn stage_as(&self, name: String, new: bool) -> Result<Staged<'_>, Error> {
        use cap_fs_ext::{FollowSymlinks, OpenOptionsFollowExt};
        if !one_part_name(&name) {
            return Err(Error::InvalidOffer);
        }
        let mut options = cap_std::fs::OpenOptions::new();
        options
            .read(true)
            .write(true)
            .create_new(new)
            .follow(FollowSymlinks::No);
        let file = self
            .handle
            .open_with(&name, &options)
            .map_err(Error::Io)?
            .into_std();
        if !new && !file.metadata()?.is_file() {
            return Err(Error::InvalidOffer);
        }
        Ok(Staged {
            folder: self,
            name,
            file: Some(file),
            published: false,
            kept: false,
        })
    }

    fn remove(&self, name: &str) -> io::Result<()> {
        if !one_part_name(name) {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        match self.handle.remove_file(name) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    fn length(&self, name: &str) -> Option<u64> {
        if !one_part_name(name) {
            return None;
        }
        let metadata = self.handle.symlink_metadata(name).ok()?;
        metadata.is_file().then_some(metadata.len())
    }
}

/// A file being received, inside a folder. Unless it was published it is removed when this goes away, for whatever reason (an error,
/// a cancel, a task that is dropped), so that a transfer that does not finish leaves nothing behind.
struct Staged<'a> {
    folder: &'a Folder,
    name: String,
    file: Option<std::fs::File>,
    published: bool,
    /// Left where it is for a later connection to go on from: only ever set once the record of kept parts says how much of it holds.
    kept: bool,
}

impl Staged<'_> {
    /// The file to write to, handed over once.
    fn take_file(&mut self) -> Result<std::fs::File, Error> {
        self.file.take().ok_or(Error::Interrupted)
    }

    /// Publish without replacing an existing file, relative to the directory already opened.
    /// Android app storage forbids hard links; Linux's atomic no-replace rename preserves the same guarantee.
    #[cfg(unix)]
    fn publish(&mut self, name: &str) -> Result<(), Error> {
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        use rustix::fs::{AtFlags, unlinkat};
        #[cfg(any(target_os = "linux", target_os = "android"))]
        let published = rustix::fs::renameat_with(
            &self.folder.handle,
            self.name.as_str(),
            &self.folder.handle,
            name,
            rustix::fs::RenameFlags::NOREPLACE,
        );
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        let published = rustix::fs::linkat(
            &self.folder.handle,
            self.name.as_str(),
            &self.folder.handle,
            name,
            AtFlags::empty(),
        );
        match published {
            Ok(()) => {}
            Err(error) if error == rustix::io::Errno::EXIST => return Err(Error::Exists),
            Err(error) => return Err(Error::Io(error.into())),
        }
        self.published = true;
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        let _ = unlinkat(&self.folder.handle, self.name.as_str(), AtFlags::empty());
        Ok(())
    }

    /// Windows: a hard link inside the open folder, which is refused when the name is taken, then
    /// the staging name removed. (A volume without hard links, such as FAT, refuses to publish.)
    #[cfg(windows)]
    fn publish(&mut self, name: &str) -> Result<(), Error> {
        let folder = &self.folder.handle;
        match folder.hard_link(&self.name, folder, name) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(Error::Exists);
            }
            Err(error) => return Err(Error::Io(error)),
        }
        self.published = true;
        let _ = folder.remove_file(&self.name);
        Ok(())
    }
}

impl Drop for Staged<'_> {
    fn drop(&mut self) {
        // Published: the staging name is gone already. Not published: the file is removed, and a name that is not there is no error.
        if !self.published && !self.kept {
            #[cfg(unix)]
            let _ = rustix::fs::unlinkat(
                &self.folder.handle,
                self.name.as_str(),
                rustix::fs::AtFlags::empty(),
            );
            #[cfg(windows)]
            {
                // Windows cannot remove a file that is still open: close it first.
                drop(self.file.take());
                let _ = self.folder.handle.remove_file(&self.name);
            }
        }
    }
}

/// The parts this device keeps of files whose connection broke, and the ones being written to now. One for the whole program.
pub struct Kept {
    parts: Mutex<Parts>,
    /// The staging names open now: a part is never written by two streams, whatever a device offers twice at once.
    busy: Mutex<BTreeSet<String>>,
}

impl Kept {
    pub fn new(parts: Parts) -> Arc<Self> {
        Arc::new(Self {
            parts: Mutex::new(parts),
            busy: Mutex::default(),
        })
    }

    /// Work on the record. It writes to disk: not for the loop that pumps events.
    pub fn with<T>(&self, work: impl FnOnce(&mut Parts) -> T) -> T {
        work(&mut self.parts.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// What a start does before any transfer: lines without a file dropped, parts kept too long removed.
    pub fn sweep(&self, now: u64) -> io::Result<crate::parts::Swept> {
        self.with(|parts| parts.sweep(now, part_exists, remove_part))
    }

    /// Let go of every part kept of what `peer` was sending, files first. A part being written to now is left to its transfer.
    pub fn forget_peer(&self, peer: &PeerId) -> io::Result<()> {
        let busy = self.busy.lock().unwrap_or_else(PoisonError::into_inner);
        self.with(|parts| {
            let of_peer: Vec<Part> = parts
                .entries()
                .iter()
                .filter(|part| &part.peer == peer && !busy.contains(&part.staged))
                .cloned()
                .collect();
            for part in of_peer {
                parts.release(&part.peer, &part.offer, &part.folders, remove_part)?;
            }
            Ok(())
        })
    }
}

/// Whether the file of a kept part is there, looked for without making or following anything.
pub fn part_exists(part: &Part) -> bool {
    Folder::walk(&part.directory, &part.folders, false)
        .ok()
        .and_then(|folder| folder.length(&part.staged))
        .is_some()
}

/// Remove the file of a kept part. A file, or a folder of its way, that is not there any more is no error: there is nothing to remove.
pub fn remove_part(part: &Part) -> io::Result<()> {
    match Folder::walk(&part.directory, &part.folders, false) {
        Ok(folder) => folder.remove(&part.staged),
        Err(_) => Ok(()),
    }
}

/// Whose parts are kept, and where: given to a transfer that may keep one.
#[derive(Clone)]
pub struct Keeping {
    pub kept: Arc<Kept>,
    pub peer: PeerId,
}

/// One staging name marked as open, until this goes away.
struct Busy(Arc<Kept>, String);

impl Drop for Busy {
    fn drop(&mut self) {
        self.0
            .busy
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.1);
    }
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// A file that is about to be received: its folder is open and it is known whether a part of it is held.
pub struct Receiving {
    folder: Folder,
    offer: Offer,
    directory: PathBuf,
    /// `Some` when this transfer has a line in the record of kept parts, written before its file is made.
    keeping: Option<(Keeping, Busy)>,
    staged: String,
    from: u64,
}

/// Open the folder a file goes in (the chosen one, with the offer's folders made inside it) and see whether the beginning of this
/// very offer is held from a connection that broke. It touches the disk, so it is done where blocking is allowed.
///
/// `keeping` is `None` when parts are not kept. A record that cannot be written never fails the transfer: it is then received as
/// one whose part is not kept.
pub async fn prepare(
    offer: &Offer,
    directory: &Path,
    keeping: Option<Keeping>,
) -> Result<Receiving, Error> {
    offer.validate()?;
    if offer.kind != TransferKind::File {
        return Err(Error::InvalidOffer);
    }
    let keeping = keeping.filter(|_| offer.bytes >= RESUME_MIN);
    let (offer, directory) = (offer.clone(), directory.to_owned());
    tokio::task::spawn_blocking(move || {
        let folder = Folder::open(&directory, offer.folders())?;
        let mut receiving = Receiving {
            folder,
            offer,
            directory,
            keeping: None,
            staged: part_name(),
            from: 0,
        };
        if let Some(keeping) = keeping {
            receiving.plan(keeping);
        }
        Ok(receiving)
    })
    .await
    .map_err(|_| Error::Interrupted)?
}

impl Receiving {
    /// How many bytes of the file are held already; zero when it is received from its beginning.
    pub fn from(&self) -> u64 {
        self.from
    }

    /// Find the part held for this offer, or write the line for a new one. Left without `keeping` when neither can be done.
    fn plan(&mut self, keeping: Keeping) {
        let (offer, folders) = (&self.offer, self.offer.folders());
        let mut busy = keeping
            .kept
            .busy
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let planned = keeping.kept.with(|parts| {
            if let Some(part) = parts.of(&keeping.peer, &offer.id, folders) {
                // Being written to by another stream of the same offer: that one keeps it, this one keeps nothing.
                if busy.contains(&part.staged) {
                    return Err(io::Error::from(io::ErrorKind::ResourceBusy));
                }
                if part.name == offer.name
                    && part.bytes == offer.bytes
                    && part.directory == self.directory
                    && part.durable > 0
                    && self
                        .folder
                        .length(&part.staged)
                        .is_some_and(|length| length >= part.durable)
                {
                    return Ok((part.staged.clone(), part.durable));
                }
                // A line for this offer that cannot be gone on from: its file goes first, then the line.
                parts.release(&keeping.peer, &offer.id, folders, remove_part)?;
            }
            let staged = part_name();
            parts.reserve(Part {
                peer: keeping.peer.clone(),
                offer: offer.id.clone(),
                folders: folders.to_vec(),
                name: offer.name.clone(),
                bytes: offer.bytes,
                directory: self.directory.clone(),
                staged: staged.clone(),
                durable: 0,
                touched: now(),
            })?;
            Ok((staged, 0))
        });
        if let Ok((staged, from)) = planned {
            busy.insert(staged.clone());
            drop(busy);
            self.keeping = Some((keeping.clone(), Busy(keeping.kept, staged.clone())));
            (self.staged, self.from) = (staged, from);
        }
    }

    /// Stage in the destination filesystem, validate digest and FIN, publish without replacing existing files.
    ///
    /// WHAT IS LEFT BEHIND. Nothing, with one exception: when the CONNECTION broke (and only then: not a refusal, a cancel, a
    /// digest that did not match, a file in the way or a full disk) and parts are kept, the bytes that arrived are forced to disk,
    /// the record is told how many, and the staging file stays for the same offer to go on from. Dropping or cancelling this
    /// removes the staging file as it always did.
    ///
    /// `answers` is the stream this device answers the offer on: when a part is held, the digest of its bytes is said there, and
    /// the sender says on `stream` whether its file begins with the same bytes (go on) or not (start over).
    pub async fn receive(
        self,
        stream: &mut RecvStream,
        answers: Option<&mut SendStream>,
        mut progress: impl FnMut(u64),
    ) -> Result<PathBuf, Error> {
        let Self {
            folder,
            offer,
            directory,
            keeping,
            staged,
            from,
        } = self;
        let keeps = keeping.as_ref().map(|(keeping, _)| keeping);
        let mut written = from;
        let outcome = match folder.stage_as(staged, from == 0) {
            Ok(mut staged) => {
                let mut outcome = match staged.take_file() {
                    Ok(file) => {
                        let mut file = tokio::fs::File::from_std(file);
                        let mut outcome = fill(
                            stream,
                            answers,
                            &offer,
                            &mut file,
                            keeps,
                            &mut written,
                            &mut progress,
                        )
                        .await;
                        if outcome.is_ok() {
                            outcome = file.sync_all().await.map_err(Error::Io);
                        }
                        if matches!(outcome, Err(Error::Interrupted | Error::Paused))
                            && let Some(keeping) = keeps
                            && file.sync_data().await.is_ok()
                            && note(keeping, &offer, written).await.is_ok()
                        {
                            // The one way a staging file outlives its transfer: the record says how much of it holds.
                            staged.kept = true;
                            return outcome.map(|()| PathBuf::new());
                        }
                        drop(file);
                        outcome
                    }
                    Err(error) => Err(error),
                };
                if outcome.is_ok() {
                    outcome = staged.publish(&offer.name);
                }
                outcome
            }
            Err(error) => Err(error),
        };
        // Published or removed: the staging file is gone (`Staged` saw to it), and now its line goes too. If that cannot be
        // written the line stays without a file, which the next start drops.
        let offer = match keeping {
            Some((keeping, busy)) => tokio::task::spawn_blocking(move || {
                let _ = keeping.kept.with(|parts| {
                    parts.release(&keeping.peer, &offer.id, offer.folders(), |part| {
                        folder.remove(&part.staged)
                    })
                });
                drop(busy);
                offer
            })
            .await
            .map_err(|_| Error::Interrupted)?,
            None => offer,
        };
        // What a person reads: the chosen folder, the folders of the offer, and the name. Nothing is done with this path.
        outcome.map(|()| destination(&directory, &offer))
    }
}

fn destination(directory: &Path, offer: &Offer) -> PathBuf {
    let mut destination = directory.to_owned();
    destination.extend(offer.folders());
    destination.push(&offer.name);
    destination
}

/// Tell the record how many bytes of a part were forced to disk.
async fn note(keeping: &Keeping, offer: &Offer, durable: u64) -> io::Result<()> {
    let (keeping, offer) = (keeping.clone(), offer.clone());
    tokio::task::spawn_blocking(move || {
        keeping
            .kept
            .with(|parts| parts.advance(&keeping.peer, &offer.id, offer.folders(), durable, now()))
    })
    .await
    .map_err(io::Error::other)?
}

/// Take the bytes of `offer` into `file`, which holds `*written` of them already, and check the digest of the whole.
async fn fill(
    stream: &mut RecvStream,
    answers: Option<&mut SendStream>,
    offer: &Offer,
    file: &mut tokio::fs::File,
    keeping: Option<&Keeping>,
    written: &mut u64,
    progress: &mut impl FnMut(u64),
) -> Result<(), Error> {
    let mut buffer = vec![0; CHUNK];
    let mut digest = Sha256::new();
    let from = *written;
    if from > 0 {
        // Only what the record says was forced to disk counts: anything after it is cut off and received again.
        file.set_len(from).await?;
        let mut left = from;
        while left > 0 {
            let wanted = left.min(CHUNK as u64) as usize;
            file.read_exact(&mut buffer[..wanted]).await?;
            digest.update(&buffer[..wanted]);
            left -= wanted as u64;
        }
        // A part is only ever held for an offer answered on a stream of its own; without one there is nowhere to say its digest.
        let answers = answers.ok_or(Error::InvalidOffer)?;
        let held: [u8; 32] = digest.clone().finalize().into();
        wrote(tokio::time::timeout(STALL, answers.write_all(&held)).await)?;
        let mut same = [0];
        took(tokio::time::timeout(prefix_wait(from), stream.read_exact(&mut same)).await)?;
        match same[0] {
            1 => progress(from),
            0 => {
                // Not the same beginning: the record forgets it BEFORE the file does, so that it never says more than is held.
                if let Some(keeping) = keeping {
                    let (keeping, offer) = (keeping.clone(), offer.clone());
                    tokio::task::spawn_blocking(move || {
                        keeping.kept.with(|parts| {
                            parts.restart(&keeping.peer, &offer.id, offer.folders(), now())
                        })
                    })
                    .await
                    .map_err(io::Error::other)??;
                }
                *written = 0;
                file.set_len(0).await?;
                file.seek(SeekFrom::Start(0)).await?;
                digest = Sha256::new();
            }
            _ => return Err(Error::InvalidOffer),
        }
    }
    let (mut synced, mut since) = (*written, tokio::time::Instant::now());
    while *written < offer.bytes {
        let wanted = (offer.bytes - *written).min(CHUNK as u64) as usize;
        took(tokio::time::timeout(STALL, stream.read_exact(&mut buffer[..wanted])).await)?;
        digest.update(&buffer[..wanted]);
        file.write_all(&buffer[..wanted]).await?;
        *written += wanted as u64;
        progress(*written);
        if let Some(keeping) = keeping
            && *written - synced >= SYNC_BYTES
            && since.elapsed() >= SYNC_EVERY
        {
            file.sync_data().await?;
            // A record that cannot be brought up says less than the disk holds, which is safe: the transfer goes on.
            let _ = note(keeping, offer, *written).await;
            (synced, since) = (*written, tokio::time::Instant::now());
        }
    }
    verify_end(stream, digest.finalize().into()).await
}

/// [`prepare`] and [`Receiving::receive`] for a file whose part is never kept and never held: received from its beginning.
pub async fn receive(
    stream: &mut RecvStream,
    offer: &Offer,
    directory: &Path,
    progress: impl FnMut(u64),
) -> Result<PathBuf, Error> {
    prepare(offer, directory, None)
        .await?
        .receive(stream, None, progress)
        .await
}

/// Receive exactly the advertised bytes, validate them, and keep text out of the downloads filesystem.
pub async fn receive_text(
    stream: &mut RecvStream,
    offer: &Offer,
    mut progress: impl FnMut(u64),
) -> Result<TransferText, Error> {
    offer.validate()?;
    if offer.kind != TransferKind::Text {
        return Err(Error::InvalidOffer);
    }
    let size = usize::try_from(offer.bytes).map_err(|_| Error::InvalidOffer)?;
    let mut bytes = vec![0; size];
    took(tokio::time::timeout(STALL, stream.read_exact(&mut bytes)).await)?;
    progress(offer.bytes);
    verify_end(stream, Sha256::digest(&bytes).into()).await?;
    let text = String::from_utf8(bytes).map_err(|_| Error::InvalidText)?;
    TransferText::try_from(text).map_err(|_| Error::InvalidOffer)
}

async fn verify_end(stream: &mut RecvStream, actual: [u8; 32]) -> Result<(), Error> {
    let mut expected = [0; 32];
    took(tokio::time::timeout(STALL, stream.read_exact(&mut expected)).await)?;
    if actual != expected {
        return Err(Error::Integrity);
    }
    // Reject extra data: the offered size is a hard framing contract.
    let extra = tokio::time::timeout(STALL, stream.read(&mut [0]))
        .await
        .map_err(|_| Error::Interrupted)?
        .map_err(|_| Error::Interrupted)?;
    if extra.is_some() {
        return Err(Error::InvalidOffer);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::{self, ALPN};
    use iroh::SecretKey;
    use peersus_core::NetworkSettings;

    #[test]
    fn remote_names_cannot_escape_or_target_platform_devices() {
        for name in [
            "../a", "a/b", "a\\b", "C:foo", "CON", "nul.txt", "COM1.log", "a.", "a ",
        ] {
            assert!(
                Offer {
                    id: "a".repeat(32),
                    kind: TransferKind::File,
                    name: name.into(),
                    bytes: 0,
                    folder: None,
                }
                .validate()
                .is_err()
            );
        }
    }

    #[test]
    fn offer_requires_an_explicit_kind_and_refuses_invalid_text_metadata() {
        let wire = |details: serde_json::Value| {
            let mut value = serde_json::json!({
                "id": "a".repeat(32), "name": "", "bytes": 12
            });
            value
                .as_object_mut()
                .unwrap()
                .extend(details.as_object().unwrap().clone());
            serde_json::from_value::<Offer>(value).and_then(|offer| {
                offer.validate().map_err(serde::de::Error::custom)?;
                Ok(offer)
            })
        };
        assert!(wire(serde_json::json!({"kind": "text"})).is_ok());
        assert!(
            wire(serde_json::json!({"kind": "text", "bytes": MAX_TRANSFER_TEXT_BYTES})).is_ok()
        );
        assert!(wire(serde_json::json!({"kind": "file", "name": "text.txt"})).is_ok());
        for invalid in [
            serde_json::json!({}),
            serde_json::json!({"kind": "unknown"}),
            serde_json::json!({"kind": "file"}),
            serde_json::json!({"kind": "text", "name": "text.txt"}),
            serde_json::json!({"kind": "text", "folder": ["subdir"]}),
            serde_json::json!({"kind": "text", "folder": []}),
            serde_json::json!({"kind": "text", "bytes": MAX_TRANSFER_TEXT_BYTES + 1}),
            serde_json::json!({"kind": "text", "unexpected": true}),
        ] {
            assert!(wire(invalid.clone()).is_err(), "{invalid}");
        }
    }

    fn offer_in(folder: Option<Vec<&str>>) -> Offer {
        Offer {
            id: "a".repeat(32),
            kind: TransferKind::File,
            name: "photo.jpg".into(),
            bytes: 1,
            folder: folder.map(|names| names.into_iter().map(str::to_owned).collect()),
        }
    }

    #[test]
    fn a_folder_of_an_offer_is_judged_name_by_name_and_none_can_step_out_or_name_a_device() {
        assert!(offer_in(Some(vec!["pictures", "2024"])).validate().is_ok());
        // Every trick that a file's name is refused for, in any place of the path: a step up, a separator inside one name (so that
        // one name could be a whole path), a drive, a device, a trailing dot or space, nothing at all, a control character.
        for bad in [
            "..", ".", "a/b", "a\\b", "C:", "CON", "nul", "COM1", "a.", "a ", "", "x\0y", "a*b",
            "a?b",
        ] {
            for place in 0..3 {
                let mut names = vec!["one", "two", "three"];
                names[place] = bad;
                assert!(
                    offer_in(Some(names)).validate().is_err(),
                    "{bad:?} was taken as a folder name at place {place}"
                );
            }
        }
    }

    #[test]
    fn a_path_cannot_be_made_of_endless_or_endlessly_long_folders() {
        let names = |count: usize| vec!["d".to_owned(); count];
        let with = |names: Vec<String>| Offer {
            folder: Some(names),
            ..offer_in(None)
        };
        assert!(with(names(MAX_FOLDER_DEPTH)).validate().is_ok());
        assert!(
            with(names(MAX_FOLDER_DEPTH + 1)).validate().is_err(),
            "a path deeper than the limit was taken"
        );
        // Few names, but together past the length that is allowed: each is a good name alone.
        let long = vec!["n".repeat(200); MAX_FOLDER_CHARS / 200 + 1];
        assert!(
            with(long).validate().is_err(),
            "a path longer than the limit was taken"
        );
    }

    #[test]
    fn file_offers_round_trip_with_an_explicit_kind_and_only_send_folders_when_present() {
        for folders in [None, Some(vec!["a", "b"])] {
            let wire = serde_json::to_value(offer_in(folders.clone())).unwrap();
            assert_eq!(wire.get("kind"), Some(&serde_json::json!("file")));
            assert_eq!(
                wire.get("folder").cloned(),
                folders.as_ref().map(|path| serde_json::json!(path))
            );
            let offer: Offer = serde_json::from_value(wire).unwrap();
            assert_eq!(offer.kind, TransferKind::File);
            assert_eq!(offer.folders(), folders.unwrap_or_default());
            assert!(offer.validate().is_ok());
        }
    }

    #[test]
    fn an_offer_still_refuses_a_field_it_does_not_know() {
        // A new field must not open a way for anything else to ride along: the offer is still strict about what it holds.
        let wrong = format!(
            r#"{{"id":"{}","name":"a.txt","bytes":1,"kind":"file","path":"../x"}}"#,
            "a".repeat(32)
        );
        assert!(
            serde_json::from_str::<Offer>(&wrong).is_err(),
            "an unknown field was accepted in an offer"
        );
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| (*name).to_owned()).collect()
    }

    /// Write `bytes` as a file called `name` inside `folder`, the way `receive` does, and publish it.
    fn put(folder: &Folder, name: &str, bytes: &[u8]) -> Result<(), Error> {
        use std::io::Write;
        let mut staged = folder.stage()?;
        staged.take_file()?.write_all(bytes)?;
        staged.publish(name)
    }

    #[test]
    fn the_folders_of_an_offer_are_made_inside_the_chosen_one_and_a_real_folder_that_is_there_is_used()
     {
        let base = tempfile::tempdir().unwrap();
        put(
            &Folder::open(base.path(), &names(&["pictures", "2024"])).unwrap(),
            "a.jpg",
            b"a",
        )
        .unwrap();
        assert_eq!(
            std::fs::read(base.path().join("pictures").join("2024").join("a.jpg")).unwrap(),
            b"a"
        );
        // A second file in the same folders finds them and uses them.
        put(
            &Folder::open(base.path(), &names(&["pictures", "2024"])).unwrap(),
            "b.jpg",
            b"b",
        )
        .unwrap();
        assert_eq!(
            std::fs::read_dir(base.path().join("pictures").join("2024"))
                .unwrap()
                .count(),
            2
        );
        // A file sent alone has no folders: it goes in the chosen one itself.
        put(&Folder::open(base.path(), &[]).unwrap(), "alone.txt", b"x").unwrap();
        assert!(base.path().join("alone.txt").is_file());
    }

    #[cfg(windows)]
    #[test]
    fn a_junction_where_a_folder_should_be_is_refused_and_nothing_is_written_through_it() {
        let base = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(base.path().join("pictures"))
            .arg(elsewhere.path())
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
        assert!(
            Folder::open(base.path(), &names(&["pictures", "2024"])).is_err(),
            "a path went through a junction"
        );
        assert_eq!(std::fs::read_dir(elsewhere.path()).unwrap().count(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_where_a_folder_should_be_is_refused_and_nothing_is_written_through_it() {
        let base = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        // A link to a real folder somewhere the person never chose, placed in the folder they chose.
        std::os::unix::fs::symlink(elsewhere.path(), base.path().join("pictures")).unwrap();
        assert!(
            Folder::open(base.path(), &names(&["pictures", "2024"])).is_err(),
            "a path went through a link"
        );
        assert_eq!(
            std::fs::read_dir(elsewhere.path()).unwrap().count(),
            0,
            "something was made on the other side of the link"
        );
        // A link to a file, and a link that points nowhere: refused as well.
        let file = base.path().join("a-file");
        std::fs::write(&file, b"x").unwrap();
        std::os::unix::fs::symlink(&file, base.path().join("to-file")).unwrap();
        std::os::unix::fs::symlink(base.path().join("not-there"), base.path().join("dangling"))
            .unwrap();
        for link in ["to-file", "dangling"] {
            assert!(
                Folder::open(base.path(), &names(&[link])).is_err(),
                "{link} was taken as a folder"
            );
        }
        // And a link in the MIDDLE of a path, under a folder that is real.
        std::fs::create_dir(base.path().join("real")).unwrap();
        std::os::unix::fs::symlink(elsewhere.path(), base.path().join("real").join("inner"))
            .unwrap();
        assert!(Folder::open(base.path(), &names(&["real", "inner", "deeper"])).is_err());
        assert_eq!(
            std::fs::read_dir(elsewhere.path()).unwrap().count(),
            0,
            "something was made through a link in the middle"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_level_replaced_by_a_link_after_it_is_open_changes_where_nothing_is_written() {
        // The case a checked path cannot hold: the folder is looked at and opened, and THEN someone swaps it for a link to somewhere
        // else, before the file is made and published. The handle is on the folder that was opened, so the file lands in it, and
        // not on the other side of the link that stands where it was.
        let base = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let folder = Folder::open(base.path(), &names(&["pictures", "2024"])).unwrap();
        let moved = base.path().join("moved-away");
        std::fs::rename(base.path().join("pictures"), &moved).unwrap();
        std::os::unix::fs::symlink(elsewhere.path(), base.path().join("pictures")).unwrap();
        put(&folder, "a.jpg", b"for the real folder").unwrap();
        assert_eq!(
            std::fs::read_dir(elsewhere.path()).unwrap().count(),
            0,
            "a file was written through a link that was put there after the open"
        );
        assert_eq!(
            std::fs::read(moved.join("2024").join("a.jpg")).unwrap(),
            b"for the real folder",
            "the file did not land in the folder that was opened"
        );
    }

    #[test]
    fn a_file_where_a_folder_should_be_is_refused_and_a_name_that_is_not_one_name_is_never_followed()
     {
        let base = tempfile::tempdir().unwrap();
        std::fs::write(base.path().join("taken"), b"x").unwrap();
        assert!(
            Folder::open(base.path(), &names(&["taken"])).is_err(),
            "a file was taken for a folder"
        );
        // The disk is touched only with names that are one name: a step up or a separator is refused before any level is made.
        for bad in ["..", "a/b", "a\\b", "", "."] {
            assert!(
                Folder::open(base.path(), &names(&["fine", bad])).is_err(),
                "{bad:?} reached the disk"
            );
        }
        assert_eq!(
            std::fs::read_dir(base.path()).unwrap().count(),
            2,
            "something was made outside what was asked"
        );
    }

    #[test]
    fn a_file_is_published_without_replacing_one_and_a_file_that_is_not_finished_leaves_nothing() {
        let base = tempfile::tempdir().unwrap();
        let folder = Folder::open(base.path(), &[]).unwrap();
        put(&folder, "x.txt", b"first").unwrap();
        assert!(
            matches!(put(&folder, "x.txt", b"second"), Err(Error::Exists)),
            "a file was replaced"
        );
        assert_eq!(std::fs::read(base.path().join("x.txt")).unwrap(), b"first");
        // A file begun and dropped (a cancel, an error, a task that is dropped) is removed with nothing else left in the folder.
        {
            let mut staged = folder.stage().unwrap();
            std::io::Write::write_all(&mut staged.take_file().unwrap(), b"half").unwrap();
        }
        assert_eq!(
            std::fs::read_dir(base.path()).unwrap().count(),
            1,
            "a file that was not finished was left behind"
        );
    }

    #[tokio::test]
    async fn a_file_of_a_folder_is_offered_with_the_folders_it_sits_in_and_a_file_alone_with_none()
    {
        let base = tempfile::tempdir().unwrap();
        let path = base.path().join("a.jpg");
        std::fs::write(&path, b"abc").unwrap();
        let inside = Source::from_file_in(
            std::fs::File::open(&path).unwrap(),
            "a.jpg",
            Some(names(&["pictures", "2024"])),
        )
        .await
        .unwrap();
        assert_eq!(inside.offer.folders(), ["pictures", "2024"]);
        assert_eq!(inside.offer.bytes, 3);
        // A file chosen on its own has no folders, and no field for them on the wire.
        let alone = Source::open(&path).await.unwrap();
        assert!(alone.offer.folders().is_empty());
        assert!(
            !serde_json::to_string(&alone.offer)
                .unwrap()
                .contains("folder")
        );
        // An empty list is the same as none: nothing is written for it.
        let none = Source::from_file_in(
            std::fs::File::open(&path).unwrap(),
            "a.jpg",
            Some(Vec::new()),
        )
        .await
        .unwrap();
        assert!(
            !serde_json::to_string(&none.offer)
                .unwrap()
                .contains("folder")
        );
        // And a folder name that cannot be one is refused before anything is sent.
        assert!(
            Source::from_file_in(
                std::fs::File::open(&path).unwrap(),
                "a.jpg",
                Some(names(&["fine", ".."]))
            )
            .await
            .is_err()
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_link_put_where_a_file_was_is_refused_at_the_open_and_what_it_points_at_is_not_sent()
    {
        let base = tempfile::tempdir().unwrap();
        let secret = tempfile::tempdir().unwrap();
        std::fs::write(secret.path().join("private.key"), b"do not send").unwrap();
        let path = base.path().join("photo.jpg");
        // The walk saw a plain file here; before it is opened someone replaces it with a link to something private.
        std::fs::write(&path, b"photo").unwrap();
        let found = crate::walk::Walk::new(base.path()).unwrap().next().unwrap();
        std::fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(secret.path().join("private.key"), &path).unwrap();
        assert!(found.open().is_err(), "a link was followed at the open");
        // A file chosen on its own that IS a link is still followed, because the person chose it: that is the other rule.
        assert!(Source::open(&path).await.is_ok());
        // And a folder in the place of a file is refused by its handle.
        let folder = base.path().join("was-a-file");
        std::fs::create_dir(&folder).unwrap();
        assert!(
            Source::from_file_in(
                std::fs::File::open(&folder).unwrap(),
                "was-a-file",
                Some(names(&["pictures"]))
            )
            .await
            .is_err()
        );
    }

    #[tokio::test]
    async fn encrypted_file_delivery_checks_content_and_refuses_overwrite() {
        let source_dir = tempfile::tempdir().unwrap();
        let destination_dir = tempfile::tempdir().unwrap();
        let path = source_dir.path().join("sample.bin");
        let data: Vec<u8> = (0..180_000).map(|n| (n % 251) as u8).collect();
        tokio::fs::write(&path, &data).await.unwrap();
        let policy = NetworkSettings {
            bind: Some("127.0.0.1".parse().unwrap()),
            allow_relay: false,
            ..NetworkSettings::default()
        };
        let a = transport::bind(SecretKey::generate(), &policy)
            .await
            .unwrap();
        let b = transport::bind(SecretKey::generate(), &policy)
            .await
            .unwrap();
        let (a_conn, b_conn) = tokio::join!(a.connect(b.addr(), ALPN), async {
            b.accept().await.unwrap().await
        });
        let a_conn = a_conn.unwrap();
        let b_conn = b_conn.unwrap();
        for attempt in 0..2 {
            let mut source = Source::open(&path).await.unwrap();
            let offer = source.offer.clone();
            let (sent, received) = tokio::join!(
                async {
                    let mut stream = a_conn.open_uni().await.unwrap();
                    source.send(&mut stream, None, |_| {}).await
                },
                async {
                    let mut stream = b_conn.accept_uni().await.unwrap();
                    receive(&mut stream, &offer, destination_dir.path(), |_| {}).await
                }
            );
            sent.unwrap();
            if attempt == 0 {
                received.unwrap();
            } else {
                assert!(matches!(received, Err(Error::Exists)));
            }
            assert_eq!(
                tokio::fs::read(destination_dir.path().join("sample.bin"))
                    .await
                    .unwrap(),
                data
            );
        }
        a_conn.close(0_u32.into(), b"done");
        b_conn.close(0_u32.into(), b"done");
        a.close().await;
        b.close().await;
    }

    #[tokio::test]
    async fn a_file_with_no_path_is_sent_as_it_is_held_and_nothing_is_copied() {
        use std::io::{Seek, Write};
        let destination_dir = tempfile::tempdir().unwrap();
        // A file the system could have handed over: it exists only as an open file. It has no name in any directory,
        // so nothing can open it a second time, and the only way to send it is to read this very handle.
        let mut held = tempfile::tempfile().unwrap();
        let data: Vec<u8> = (0..180_000).map(|n| (n % 241) as u8).collect();
        held.write_all(&data).unwrap();
        held.rewind().unwrap();
        let mut source = Source::from_file(held, "holiday.bin").await.unwrap();
        assert_eq!(source.offer.bytes, data.len() as u64);
        assert_eq!(
            source.offer.name, "holiday.bin",
            "the name is the one given"
        );
        let policy = NetworkSettings {
            bind: Some("127.0.0.1".parse().unwrap()),
            allow_relay: false,
            ..NetworkSettings::default()
        };
        let a = transport::bind(SecretKey::generate(), &policy)
            .await
            .unwrap();
        let b = transport::bind(SecretKey::generate(), &policy)
            .await
            .unwrap();
        let (a_conn, b_conn) = tokio::join!(a.connect(b.addr(), ALPN), async {
            b.accept().await.unwrap().await
        });
        let (a_conn, b_conn) = (a_conn.unwrap(), b_conn.unwrap());
        let offer = source.offer.clone();
        let (sent, received) = tokio::join!(
            async {
                let mut stream = a_conn.open_uni().await.unwrap();
                source.send(&mut stream, None, |_| {}).await
            },
            async {
                let mut stream = b_conn.accept_uni().await.unwrap();
                receive(&mut stream, &offer, destination_dir.path(), |_| {}).await
            }
        );
        sent.unwrap();
        received.unwrap();
        assert_eq!(
            tokio::fs::read(destination_dir.path().join("holiday.bin"))
                .await
                .unwrap(),
            data
        );
        a_conn.close(0_u32.into(), b"done");
        b_conn.close(0_u32.into(), b"done");
        a.close().await;
        b.close().await;
    }

    #[tokio::test]
    async fn an_offer_from_an_open_file_is_refused_for_a_name_the_rule_refuses_and_for_a_folder() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.bin");
        std::fs::write(&path, b"data").unwrap();
        for name in [
            "",
            ".",
            "..",
            "../x",
            "a/b",
            "a\\b",
            "a:b",
            "a*b",
            "trailing.",
            "trailing ",
            &"n".repeat(241),
        ] {
            let file = std::fs::File::open(&path).unwrap();
            assert!(
                Source::from_file(file, name).await.is_err(),
                "{name:?} was accepted as a name"
            );
        }
        // A handle on a folder is not a file, whatever it is called. (Windows opens a folder as a
        // file only when asked to with a flag `File::open` does not pass.)
        #[cfg(unix)]
        {
            let folder = std::fs::File::open(dir.path()).unwrap();
            assert!(matches!(
                Source::from_file(folder, "folder").await,
                Err(Error::InvalidOffer)
            ));
        }
        // And an ordinary name is accepted.
        assert!(
            Source::from_file(std::fs::File::open(&path).unwrap(), "ok.bin")
                .await
                .is_ok()
        );
        // `open` is the case where the name is the path's own, and judges it the same way.
        assert_eq!(Source::open(&path).await.unwrap().offer.name, "x.bin");
    }

    #[tokio::test]
    async fn malformed_payloads_leave_no_published_or_staged_file() {
        let directory = tempfile::tempdir().unwrap();
        let policy = NetworkSettings {
            bind: Some("127.0.0.1".parse().unwrap()),
            allow_relay: false,
            ..NetworkSettings::default()
        };
        let a = transport::bind(SecretKey::generate(), &policy)
            .await
            .unwrap();
        let b = transport::bind(SecretKey::generate(), &policy)
            .await
            .unwrap();
        let (left, right) = tokio::join!(a.connect(b.addr(), ALPN), async {
            b.accept().await.unwrap().await
        });
        let left = left.unwrap();
        let right = right.unwrap();
        let offer = Offer {
            id: "a".repeat(32),
            kind: TransferKind::File,
            name: "payload.bin".into(),
            bytes: 4,
            folder: None,
        };
        let digest: [u8; 32] = Sha256::digest(b"data").into();
        let valid = [b"data".as_slice(), digest.as_slice()].concat();
        let cases = [
            b"dat".to_vec(),
            [b"data".as_slice(), &[0; 32]].concat(),
            [valid.as_slice(), b"extra"].concat(),
        ];
        for (index, payload) in cases.into_iter().enumerate() {
            let ((), received) = tokio::join!(
                async {
                    let mut stream = left.open_uni().await.unwrap();
                    stream.write_all(&payload).await.unwrap();
                    stream.finish().unwrap();
                },
                async {
                    let mut stream = right.accept_uni().await.unwrap();
                    receive(&mut stream, &offer, directory.path(), |_| {}).await
                }
            );
            match index {
                // A stream that ends before the bytes it offered, with the connection standing: the other device let go of it.
                0 => assert!(matches!(received, Err(Error::Stopped)), "{received:?}"),
                1 => assert!(matches!(received, Err(Error::Integrity))),
                _ => assert!(matches!(received, Err(Error::InvalidOffer))),
            }
            assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
        }
        left.close(0_u32.into(), b"done");
        right.close(0_u32.into(), b"done");
        a.close().await;
        b.close().await;
    }
}
