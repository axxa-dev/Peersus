//! The record of files that were being received when their connection broke, kept so that one can go on from where it stopped.
//!
//! THE ONE RULE. A kept part may exist on disk only while this record has a line for it. The line is written, and forced to disk,
//! BEFORE the file it names is made ([`Parts::reserve`]); the file is removed BEFORE its line is ([`Parts::release`]). Whenever the
//! program dies between two steps, what is left is a line without a file, never a file without a line, and a line without a file
//! is dropped at the next start ([`Parts::sweep`]). Nothing that this record does not know stays behind.
//!
//! WHAT A LINE IS FOUND BY. The device it came from, the offer, and the folders it sits in: never the name and the size alone, which
//! two different files can share. The name and the size are kept to refuse an offer that says otherwise ([`Parts::find`]).
//!
//! WHAT IT DOES NOT DO. It opens no file being received and reads no content: what is in a part is proved by the two devices when
//! the transfer goes on (see `transfer`), and `durable` is only how far the bytes were forced to disk, not a promise about them.
use peersus_core::model::PeerId;
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{self, Read},
    path::PathBuf,
};

/// More kept parts than this are not taken: a device that breaks every transfer cannot fill the record.
pub const MAX_PARTS: usize = 256;
/// How long a part is kept without being touched, in seconds: seven days.
pub const MAX_AGE: u64 = 7 * 24 * 60 * 60;
const MAX_BYTES: u64 = 1024 * 1024;

/// One file that was being received: where its bytes are and what they are part of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Part {
    /// The device it was coming from.
    pub peer: PeerId,
    /// The offer's own identifier, which the sender keeps when it offers the same file again.
    pub offer: String,
    /// The folders it sits in inside what was sent, outermost first.
    pub folders: Vec<String>,
    /// The file's name and whole length, as offered: an offer that says otherwise is another file.
    pub name: String,
    pub bytes: u64,
    /// The folder the person chose for it, and the name of the staging file inside the offer's folders there.
    pub directory: PathBuf,
    pub staged: String,
    /// How many bytes of it were forced to disk. Going on starts from here, never from the file's length.
    pub durable: u64,
    /// When it was last written to, in Unix seconds.
    pub touched: u64,
}

impl Part {
    fn is(&self, peer: &PeerId, offer: &str, folders: &[String]) -> bool {
        &self.peer == peer && self.offer == offer && self.folders == folders
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    version: u32,
    parts: Vec<Part>,
}

/// What a start found and let go of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Swept {
    /// Lines whose file was not there.
    pub missing: usize,
    /// Parts not touched for longer than they are kept.
    pub expired: usize,
}

pub struct Parts {
    path: PathBuf,
    parts: Vec<Part>,
}

impl Parts {
    /// Read the record. One that cannot be read is an error and not an empty record: an empty one would let go of every line,
    /// and the files they name would stay behind with nothing that knows them.
    pub fn open(path: impl Into<PathBuf>) -> io::Result<Self> {
        let path = path.into();
        let parts = match File::open(&path) {
            Ok(file) => {
                let mut bytes = Vec::new();
                file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
                if bytes.len() as u64 > MAX_BYTES {
                    return Err(invalid());
                }
                let document: Document = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
                if document.version != 1 || document.parts.len() > MAX_PARTS {
                    return Err(invalid());
                }
                document.parts
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(error),
        };
        Ok(Self { path, parts })
    }

    pub fn entries(&self) -> &[Part] {
        &self.parts
    }

    /// The line for this offer from this device in these folders, whatever it says of the file.
    pub fn of(&self, peer: &PeerId, offer: &str, folders: &[String]) -> Option<&Part> {
        self.parts.iter().find(|part| part.is(peer, offer, folders))
    }

    /// The part kept for this offer from this device in these folders, if what the offer says of the file is what was kept. An
    /// offer of another name or length is not this file, whatever its identifier says.
    pub fn find(
        &self,
        peer: &PeerId,
        offer: &str,
        folders: &[String],
        name: &str,
        bytes: u64,
    ) -> Option<&Part> {
        self.of(peer, offer, folders)
            .filter(|part| part.name == name && part.bytes == bytes && part.durable <= bytes)
    }

    /// Say that nothing of a part holds any more: its file is about to be emptied and received from its beginning. Called BEFORE the
    /// file is emptied, so that the record never says more than the disk holds.
    pub fn restart(
        &mut self,
        peer: &PeerId,
        offer: &str,
        folders: &[String],
        now: u64,
    ) -> io::Result<()> {
        let mut candidate = self.parts.clone();
        let part = candidate
            .iter_mut()
            .find(|part| part.is(peer, offer, folders))
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        part.durable = 0;
        part.touched = now;
        self.persist(candidate)
    }

    /// Write the line for a part that is ABOUT to be made. Only once this returns may its file be created. Refused when a line
    /// for the same offer is there (its file must be let go of first) and when the record is full.
    pub fn reserve(&mut self, part: Part) -> io::Result<()> {
        if part.durable > part.bytes
            || self
                .parts
                .iter()
                .any(|kept| kept.is(&part.peer, &part.offer, &part.folders))
        {
            return Err(io::Error::from(io::ErrorKind::AlreadyExists));
        }
        if self.parts.len() >= MAX_PARTS {
            return Err(io::Error::from(io::ErrorKind::QuotaExceeded));
        }
        let mut candidate = self.parts.clone();
        candidate.push(part);
        self.persist(candidate)
    }

    /// Note how far a part was forced to disk. Called AFTER the bytes were, so that the record never says more than the disk holds.
    pub fn advance(
        &mut self,
        peer: &PeerId,
        offer: &str,
        folders: &[String],
        durable: u64,
        now: u64,
    ) -> io::Result<()> {
        let mut candidate = self.parts.clone();
        let part = candidate
            .iter_mut()
            .find(|part| part.is(peer, offer, folders))
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        if durable > part.bytes || durable < part.durable {
            return Err(invalid());
        }
        part.durable = durable;
        part.touched = now;
        self.persist(candidate)
    }

    /// Let go of a part: `remove` takes its file away first (a file that is not there is no error for it to report), and only
    /// when that worked is the line removed. If the file cannot be removed the line stays, so that it is tried again.
    pub fn release(
        &mut self,
        peer: &PeerId,
        offer: &str,
        folders: &[String],
        remove: impl FnOnce(&Part) -> io::Result<()>,
    ) -> io::Result<()> {
        let Some(index) = self
            .parts
            .iter()
            .position(|part| part.is(peer, offer, folders))
        else {
            return Ok(());
        };
        remove(&self.parts[index])?;
        let mut candidate = self.parts.clone();
        candidate.remove(index);
        self.persist(candidate)
    }

    /// What a start does before any transfer: a line whose file is not there is dropped, and a part not touched for longer than
    /// [`MAX_AGE`] is removed, file first. A part whose file cannot be removed keeps its line and is tried at the next start.
    pub fn sweep(
        &mut self,
        now: u64,
        exists: impl Fn(&Part) -> bool,
        remove: impl Fn(&Part) -> io::Result<()>,
    ) -> io::Result<Swept> {
        let mut swept = Swept::default();
        let mut kept = Vec::with_capacity(self.parts.len());
        for part in &self.parts {
            if !exists(part) {
                swept.missing += 1;
            } else if now.saturating_sub(part.touched) > MAX_AGE && remove(part).is_ok() {
                swept.expired += 1;
            } else {
                kept.push(part.clone());
            }
        }
        if swept != Swept::default() {
            self.persist(kept)?;
        }
        Ok(swept)
    }

    /// The whole candidate is on disk before it is what this record says.
    fn persist(&mut self, candidate: Vec<Part>) -> io::Result<()> {
        let bytes = serde_json::to_vec(&Document {
            version: 1,
            parts: candidate,
        })
        .map_err(|_| invalid())?;
        crate::atomic::write_private(&self.path, &bytes)?;
        let Document { parts, .. } = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        self.parts = parts;
        Ok(())
    }
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid kept parts")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(peer: &str, offer: &str, name: &str, bytes: u64) -> Part {
        Part {
            peer: PeerId(peer.into()),
            offer: offer.into(),
            folders: Vec::new(),
            name: name.into(),
            bytes,
            directory: "/chosen".into(),
            staged: format!(".peersus-{offer}.part"),
            durable: 0,
            touched: 1_000,
        }
    }

    fn opened() -> (tempfile::TempDir, Parts) {
        let directory = tempfile::tempdir().unwrap();
        let parts = Parts::open(directory.path().join("parts.json")).unwrap();
        (directory, parts)
    }

    #[test]
    fn a_line_is_on_disk_before_reserve_returns_and_is_read_back_at_the_next_start() {
        let (directory, mut parts) = opened();
        parts.reserve(part("a", "one", "film.mkv", 100)).unwrap();
        let again = Parts::open(directory.path().join("parts.json")).unwrap();
        assert_eq!(again.entries(), parts.entries());
        assert_eq!(again.entries().len(), 1);
    }

    #[test]
    fn two_offers_of_the_same_name_and_length_never_share_a_part() {
        let (_directory, mut parts) = opened();
        parts.reserve(part("a", "one", "film.mkv", 100)).unwrap();
        parts.reserve(part("a", "two", "film.mkv", 100)).unwrap();
        let (peer, other) = (PeerId("a".into()), PeerId("b".into()));
        let found = |offer: &str, peer: &PeerId, folders: &[String]| {
            parts
                .find(peer, offer, folders, "film.mkv", 100)
                .map(|part| part.staged.clone())
        };
        assert_eq!(found("one", &peer, &[]).unwrap(), ".peersus-one.part");
        assert_eq!(found("two", &peer, &[]).unwrap(), ".peersus-two.part");
        // The same offer from another device, or in another folder of what was sent, is another file.
        assert_eq!(found("one", &other, &[]), None);
        assert_eq!(found("one", &peer, &["inside".to_owned()]), None);
        // The same offer saying another name or length is refused.
        assert!(parts.find(&peer, "one", &[], "other.mkv", 100).is_none());
        assert!(parts.find(&peer, "one", &[], "film.mkv", 101).is_none());
    }

    #[test]
    fn a_second_line_for_the_same_offer_is_refused_until_the_first_is_let_go_of() {
        let (_directory, mut parts) = opened();
        parts.reserve(part("a", "one", "film.mkv", 100)).unwrap();
        assert_eq!(
            parts
                .reserve(part("a", "one", "film.mkv", 100))
                .unwrap_err()
                .kind(),
            io::ErrorKind::AlreadyExists
        );
        parts
            .release(&PeerId("a".into()), "one", &[], |_| Ok(()))
            .unwrap();
        parts.reserve(part("a", "one", "film.mkv", 100)).unwrap();
    }

    #[test]
    fn a_part_whose_file_cannot_be_removed_keeps_its_line() {
        let (directory, mut parts) = opened();
        parts.reserve(part("a", "one", "film.mkv", 100)).unwrap();
        let refused = parts.release(&PeerId("a".into()), "one", &[], |_| {
            Err(io::Error::from(io::ErrorKind::PermissionDenied))
        });
        assert!(refused.is_err());
        assert_eq!(parts.entries().len(), 1);
        assert_eq!(
            Parts::open(directory.path().join("parts.json"))
                .unwrap()
                .entries()
                .len(),
            1
        );
    }

    #[test]
    fn how_far_it_is_durable_only_grows_and_never_past_the_file() {
        let (_directory, mut parts) = opened();
        let peer = PeerId("a".into());
        parts.reserve(part("a", "one", "film.mkv", 100)).unwrap();
        parts.advance(&peer, "one", &[], 64, 2_000).unwrap();
        assert!(parts.advance(&peer, "one", &[], 32, 2_001).is_err());
        assert!(parts.advance(&peer, "one", &[], 101, 2_001).is_err());
        let kept = parts.find(&peer, "one", &[], "film.mkv", 100).unwrap();
        assert_eq!((kept.durable, kept.touched), (64, 2_000));
    }

    #[test]
    fn a_start_drops_lines_without_a_file_and_removes_parts_kept_too_long() {
        let (directory, mut parts) = opened();
        parts.reserve(part("a", "gone", "a.bin", 10)).unwrap();
        parts.reserve(part("a", "old", "b.bin", 10)).unwrap();
        parts.reserve(part("a", "fresh", "c.bin", 10)).unwrap();
        parts.reserve(part("a", "stuck", "d.bin", 10)).unwrap();
        let now = 1_000 + MAX_AGE + 1;
        parts
            .advance(&PeerId("a".into()), "fresh", &[], 5, now - 10)
            .unwrap();
        let removed = std::cell::RefCell::new(Vec::new());
        let swept = parts
            .sweep(
                now,
                |part| part.offer != "gone",
                |part| {
                    if part.offer == "stuck" {
                        return Err(io::Error::from(io::ErrorKind::PermissionDenied));
                    }
                    removed.borrow_mut().push(part.offer.clone());
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(
            swept,
            Swept {
                missing: 1,
                expired: 1
            }
        );
        assert_eq!(*removed.borrow(), ["old"]);
        let left: Vec<_> = Parts::open(directory.path().join("parts.json"))
            .unwrap()
            .entries()
            .iter()
            .map(|part| part.offer.clone())
            .collect();
        assert_eq!(left, ["fresh", "stuck"]);
    }

    #[test]
    fn a_record_that_cannot_be_read_is_an_error_and_not_an_empty_record() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("parts.json");
        std::fs::write(&path, b"{ not json").unwrap();
        assert!(Parts::open(&path).is_err());
        std::fs::write(&path, br#"{"version":2,"parts":[]}"#).unwrap();
        assert!(Parts::open(&path).is_err());
    }

    #[test]
    fn the_record_takes_no_more_parts_than_its_limit() {
        let (_directory, mut parts) = opened();
        for index in 0..MAX_PARTS {
            parts
                .reserve(part("a", &format!("offer-{index}"), "x.bin", 1))
                .unwrap();
        }
        assert_eq!(
            parts
                .reserve(part("a", "one-more", "x.bin", 1))
                .unwrap_err()
                .kind(),
            io::ErrorKind::QuotaExceeded
        );
    }
}
