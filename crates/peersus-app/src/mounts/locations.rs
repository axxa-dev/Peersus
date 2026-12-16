//! A mount replaces exactly a verified empty selection or a link this application left at it, and a mount that nothing
//! can resume gives that place back as an empty folder.
use super::{MAX_SLOTS, SLOT_PREFIX};
use peersus_api::extension_data::ScopeId;
use rustix::{
    fd::OwnedFd,
    fs::{self, AtFlags, CWD, Dir, FileType, Mode, OFlags, RenameFlags, ResolveFlags},
};
use std::{
    collections::HashSet,
    ffi::{OsStr, OsString},
    io::{self, Read, Write},
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::MetadataExt,
    },
    path::{Path, PathBuf},
};

pub(crate) const BAD_LOCATION: &str =
    "The mount location is no longer an empty folder of yours or its own previous mount";
const MAX_MOUNTINFO: u64 = 256 * 1024;
const SLOTS: &str = ".slots";
/// Where each shown slot is noted, beside the slots: the one record of which chosen folder a slot stands behind.
const SHOWN: &str = ".shown";
const MAX_LOCATION: u64 = 4096;

pub(crate) fn choose_location(path: &Path) -> Result<PathBuf, &'static str> {
    if !path.is_absolute() {
        return Err(BAD_LOCATION);
    }
    let file = path.file_name().ok_or(BAD_LOCATION)?;
    let parent =
        std::fs::canonicalize(path.parent().ok_or(BAD_LOCATION)?).map_err(|_| BAD_LOCATION)?;
    Ok(parent.join(file))
}

/// The remembered mount a location is checked for: its id, and the slot of the live mount it was saved from when that
/// mount was remembered only after it started, so its slot is not named after the record.
#[derive(Clone, Copy)]
pub(crate) struct Resuming<'a> {
    pub(crate) id: &'a ScopeId,
    pub(crate) slot: Option<&'a str>,
}

pub(crate) fn validate_location(
    location: &Path,
    base: &Path,
    remembered: Option<Resuming<'_>>,
) -> Result<Option<PathBuf>, &'static str> {
    let (parent, name) = parent(location).map_err(|_| BAD_LOCATION)?;
    let stat = fs::statat(&parent, name, AtFlags::SYMLINK_NOFOLLOW).map_err(|_| BAD_LOCATION)?;
    match FileType::from_raw_mode(stat.st_mode) {
        FileType::Directory => {
            empty_own_folder(&parent, name).map_err(|_| BAD_LOCATION)?;
            Ok(None)
        }
        FileType::Symlink if stat.st_uid == rustix::process::geteuid().as_raw() => {
            let target = read_link(&parent, name).map_err(|_| BAD_LOCATION)?;
            let slots = base.join(".slots");
            let ours = target.parent() == Some(slots.as_path())
                && target.file_name().is_some_and(|slot| match remembered {
                    // A saved mount resumes only at the link it left: its own slot, or the one slot of the mount it was
                    // saved from, once nothing is attached behind it.
                    Some(saved) => {
                        owned_slot(slot, saved.id)
                            || saved.slot.is_some_and(|kept| {
                                slot == OsStr::new(kept)
                                    && slot_owner(slot).is_some()
                                    && detached(&slots, &target)
                            })
                    }
                    // The person choosing this folder again takes back whatever link the application left in it: one of a
                    // mount that an owner or extension restart ended, with nothing attached behind it any more.
                    None => slot_owner(slot).is_some() && detached(&slots, &target),
                });
            ours.then_some(Some(target)).ok_or(BAD_LOCATION)
        }
        _ => Err(BAD_LOCATION),
    }
}

fn owned_slot(name: &OsStr, id: &ScopeId) -> bool {
    name.to_str()
        .and_then(|name| name.strip_prefix(SLOT_PREFIX))
        .and_then(|name| name.strip_prefix(id.as_str()))
        .and_then(|tail| tail.strip_prefix('-'))
        .is_some_and(valid_suffix)
}

/// Whose slot a name is: a saved mount's (its id), or none for a mount that no restart resumes. Nothing for another name.
fn slot_owner(name: &OsStr) -> Option<Option<&str>> {
    let tail = name.to_str()?.strip_prefix(SLOT_PREFIX)?;
    valid_suffix(tail).then(|| tail.split_once('-').map(|(id, _)| id))
}

/// Whether nothing is attached at a slot: it is gone, or it is still the folder made beside the other slots. A mounted
/// filesystem is another device, and one whose helper died cannot be read at all, so both count as attached.
fn detached(slots: &Path, slot: &Path) -> bool {
    match (
        std::fs::symlink_metadata(slot),
        std::fs::symlink_metadata(slots),
    ) {
        (Err(error), _) => error.kind() == io::ErrorKind::NotFound,
        (Ok(slot), Ok(folder)) => {
            slot.is_dir()
                && slot.dev() == folder.dev()
                && slot.uid() == rustix::process::geteuid().as_raw()
        }
        _ => false,
    }
}

fn valid_suffix(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 80
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

fn parent(location: &Path) -> io::Result<(OwnedFd, &OsStr)> {
    if !location.is_absolute() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let name = location.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    let parent = fs::openat2(
        CWD,
        location.parent().ok_or(io::ErrorKind::InvalidInput)?,
        OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::NO_SYMLINKS,
    )?;
    Ok((parent, name))
}

fn empty_own_folder(parent: &OwnedFd, name: &OsStr) -> io::Result<()> {
    let fd = fs::openat(
        parent,
        name,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW,
        Mode::empty(),
    )?;
    if fs::fstat(&fd)?.st_uid != rustix::process::geteuid().as_raw() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let mut directory = Dir::new(fd)?;
    while let Some(entry) = directory.read() {
        if !matches!(entry?.file_name().to_bytes(), b"." | b"..") {
            return Err(io::ErrorKind::DirectoryNotEmpty.into());
        }
    }
    Ok(())
}

fn read_link(parent: &OwnedFd, name: &OsStr) -> io::Result<PathBuf> {
    Ok(OsString::from_vec(fs::readlinkat(parent, name, Vec::new())?.into_bytes()).into())
}

fn old_link(parent: &OwnedFd, name: &OsStr, expected: &Path) -> io::Result<()> {
    if read_link(parent, name)? != expected
        || fs::statat(parent, name, AtFlags::SYMLINK_NOFOLLOW)?.st_uid
            != rustix::process::geteuid().as_raw()
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

pub(super) fn replace_location(
    location: &Path,
    target: &Path,
    previous: Option<&Path>,
) -> io::Result<()> {
    let (parent, name) = parent(location)?;
    let remove_old = |old: &OsStr| -> io::Result<()> {
        let flags = if let Some(previous) = previous {
            old_link(&parent, old, previous)?;
            AtFlags::empty()
        } else {
            empty_own_folder(&parent, old)?;
            AtFlags::REMOVEDIR
        };
        fs::unlinkat(&parent, old, flags)?;
        Ok(())
    };
    if let Some(previous) = previous {
        old_link(&parent, name, previous)?;
    } else {
        empty_own_folder(&parent, name)?;
    }
    let staging = format!(".peersus-mount-{:016x}", rand::random::<u64>());
    fs::symlinkat(target, &parent, &staging)?;
    swap(&parent, name, &staging, AtFlags::empty(), remove_old)
}

/// Gives the chosen place back as an empty folder, where it is still this application's link to `slot`.
pub(super) fn restore_location(location: &Path, slot: &Path) -> io::Result<()> {
    let (parent, name) = parent(location)?;
    old_link(&parent, name, slot)?;
    let staging = format!(".peersus-mount-{:016x}", rand::random::<u64>());
    fs::mkdirat(&parent, &staging, Mode::RWXU)?;
    swap(&parent, name, &staging, AtFlags::REMOVEDIR, |old| {
        old_link(&parent, old, slot)?;
        fs::unlinkat(&parent, old, AtFlags::empty())?;
        Ok(())
    })
}

fn swap(
    parent: &OwnedFd,
    chosen: &OsStr,
    draft: &str,
    discard: AtFlags,
    remove_old: impl FnOnce(&OsStr) -> io::Result<()>,
) -> io::Result<()> {
    let exchange = || fs::renameat_with(parent, draft, parent, chosen, RenameFlags::EXCHANGE);
    if let Err(error) = exchange() {
        let _ = fs::unlinkat(parent, draft, discard);
        return Err(error.into());
    }
    // Never delete a replacement we didn't authorize. Roll the exchange back if
    // the displaced object changed since validation or is no longer empty.
    if let Err(error) = remove_old(OsStr::new(draft)) {
        if exchange().is_ok() {
            let _ = fs::unlinkat(parent, draft, discard);
        }
        return Err(error);
    }
    Ok(())
}

fn base_of(slot: &Path) -> Option<(&Path, &OsStr)> {
    Some((slot.parent()?.parent()?, slot.file_name()?))
}

/// Notes where a slot is about to be shown, so that a later start can give that place back when nothing resumes the mount.
pub(super) fn note_shown(slot: &Path, location: &Path) -> io::Result<()> {
    let (base, name) = base_of(slot).ok_or(io::ErrorKind::InvalidInput)?;
    let place = location.as_os_str().as_bytes();
    if !location.is_absolute() || place.len() as u64 > MAX_LOCATION {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let folder = base.join(SHOWN);
    crate::private_fs::private_folders().create(&folder)?;
    crate::private_fs::new_file(0o600)
        .open(folder.join(name))?
        .write_all(place)
}

pub(super) fn forget_shown(slot: &Path) {
    if let Some((base, name)) = base_of(slot) {
        let _ = std::fs::remove_file(base.join(SHOWN).join(name));
    }
}

/// A private folder of the mounts, when it is still this user's and nobody else can change it.
fn own_folder(base: &Path, name: &str) -> Option<PathBuf> {
    let folder = base.join(name);
    let meta = std::fs::symlink_metadata(&folder).ok()?;
    (meta.is_dir() && meta.uid() == rustix::process::geteuid().as_raw() && meta.mode() & 0o022 == 0)
        .then_some(folder)
}

fn slot_folder(base: &Path) -> Option<PathBuf> {
    own_folder(base, SLOTS)
}

/// Whether nothing can resume the mount of a slot name: it was not saved, or its saved record is gone when `saved` lists
/// the records that remain.
fn stale(name: &OsStr, saved: Option<&HashSet<ScopeId>>) -> bool {
    match slot_owner(name) {
        Some(None) => true,
        Some(Some(id)) => saved.is_some_and(|saved| !saved.iter().any(|kept| kept.as_str() == id)),
        None => false,
    }
}

/// Gives back the chosen folder of every mount nothing can resume, and removes its slot. Three things must hold, and
/// what fails any of them is left exactly as it is for a later start: the mount is stale; its slot is this application's
/// own empty folder with nothing attached (only `rmdir` removes it, so a slot something still holds attached, or one
/// with content, stays); and the chosen place is still this application's link to exactly that slot, so anything the
/// person put there since stays.
fn give_back(base: &Path, slots: &Path, saved: Option<&HashSet<ScopeId>>) {
    let Some(shown) = own_folder(base, SHOWN) else {
        return;
    };
    let Ok(notes) = std::fs::read_dir(&shown) else {
        return;
    };
    for note in notes.take(MAX_SLOTS).flatten() {
        let name = note.file_name();
        if !stale(&name, saved) {
            continue;
        }
        let slot = slots.join(&name);
        let _ = std::fs::remove_dir(&slot);
        if !std::fs::symlink_metadata(&slot)
            .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
        {
            continue;
        }
        let mut place = Vec::new();
        if crate::private_fs::read_no_follow(&note.path())
            .and_then(|file| file.take(MAX_LOCATION + 1).read_to_end(&mut place))
            .is_ok_and(|read| read as u64 <= MAX_LOCATION)
        {
            let _ = restore_location(Path::new(OsStr::from_bytes(&place)), &slot);
        }
        let _ = std::fs::remove_file(note.path());
    }
}

pub(super) fn recoverable_slots(base: &Path) -> Vec<PathBuf> {
    let Some(folder) = slot_folder(base) else {
        return Vec::new();
    };
    let mut table = Vec::new();
    if std::fs::File::open("/proc/self/mountinfo")
        .and_then(|file| file.take(MAX_MOUNTINFO + 1).read_to_end(&mut table))
        .is_err()
        || table.len() as u64 > MAX_MOUNTINFO
    {
        return Vec::new();
    }
    let Ok(folder) = std::fs::canonicalize(folder) else {
        return Vec::new();
    };
    slots_in(&table, &folder)
}

/// Once at a start: gives back the chosen folder of every mount nothing can resume, then removes their empty slots so
/// slots do not run out. Stale is every mount that was not saved, and a saved one whose record is gone when `saved`
/// lists the records that remain. Only `rmdir` for a slot, so an attached slot and anything with content stay.
pub(super) fn discard_slots(base: &Path, saved: Option<&HashSet<ScopeId>>) {
    let Some(folder) = slot_folder(base) else {
        return;
    };
    give_back(base, &folder, saved);
    let Ok(entries) = std::fs::read_dir(&folder) else {
        return;
    };
    for entry in entries.take(MAX_SLOTS).flatten() {
        if stale(&entry.file_name(), saved) {
            let _ = std::fs::remove_dir(entry.path());
        }
    }
}

fn slots_in(table: &[u8], folder: &Path) -> Vec<PathBuf> {
    let own = peersus_api::filesystem::MOUNT_SOURCE.as_bytes();
    table
        .split(|byte| *byte == b'\n')
        .filter_map(|line| {
            let mut fields = line.split(|byte| *byte == b' ');
            let mount = fields.nth(4)?;
            fields.by_ref().find(|field| *field == b"-")?;
            let kind = fields.next()?;
            let source = fields.next()?;
            if (kind != b"fuse" && kind.strip_prefix(b"fuse.") != Some(own)) || source != own {
                return None;
            }
            let path = PathBuf::from(OsString::from_vec(unescape(mount)?));
            let name = path.file_name()?.to_str()?.strip_prefix(SLOT_PREFIX)?;
            (path.parent() == Some(folder) && valid_suffix(name)).then_some(path)
        })
        .take(MAX_SLOTS)
        .collect()
}

fn unescape(field: &[u8]) -> Option<Vec<u8>> {
    let mut rest = field;
    let mut out = Vec::with_capacity(field.len());
    while let Some((&byte, tail)) = rest.split_first() {
        if byte == b'\\' {
            let digits = tail.get(..3)?;
            let mut value = 0u16;
            for digit in digits {
                if !(b'0'..=b'7').contains(digit) {
                    return None;
                }
                value = value * 8 + u16::from(digit - b'0');
            }
            let decoded = u8::try_from(value).ok()?;
            if decoded == 0 {
                return None;
            }
            out.push(decoded);
            rest = &tail[3..];
        } else {
            out.push(byte);
            rest = tail;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn recovery_only_selects_owned_provider_mounts_in_the_private_slot_folder() {
        let folder = Path::new("/a b/.slots");
        let table = b"1 0 0:4 / /a\\040b/.slots/slot-abcdef rw - fuse.peersus-provider peersus-provider rw\n2 0 0:5 / /a\\040b/.slots/slot-other rw - fuse.example example rw\n3 0 0:6 / /else/slot-other rw - fuse.peersus-provider peersus-provider rw\n";
        assert_eq!(slots_in(table, folder), [folder.join("slot-abcdef")]);
    }

    #[test]
    fn remembered_location_accepts_its_own_link_but_not_another_mount_or_any_file() {
        let base = tempfile::tempdir().unwrap();
        let path = base.path().join("visible");
        let id = crate::extension_data::random_scope();
        let other = crate::extension_data::random_scope();
        let target = base
            .path()
            .join(".slots")
            .join(format!("slot-{}-abcdef", id.as_str()));
        std::fs::create_dir(&path).unwrap();
        assert!(
            validate_location(
                &path,
                base.path(),
                Some(Resuming {
                    id: &id,
                    slot: None
                })
            )
            .unwrap()
            .is_none()
        );
        std::fs::write(path.join("keep"), b"content").unwrap();
        assert!(
            validate_location(
                &path,
                base.path(),
                Some(Resuming {
                    id: &id,
                    slot: None
                })
            )
            .is_err()
        );
        assert!(replace_location(&path, &target, None).is_err());
        assert_eq!(std::fs::read(path.join("keep")).unwrap(), b"content");
        std::fs::remove_file(path.join("keep")).unwrap();
        replace_location(&path, &target, None).unwrap();
        assert_eq!(
            validate_location(
                &path,
                base.path(),
                Some(Resuming {
                    id: &id,
                    slot: None
                })
            )
            .unwrap(),
            Some(target.clone())
        );
        assert!(
            validate_location(
                &path,
                base.path(),
                Some(Resuming {
                    id: &other,
                    slot: None
                })
            )
            .is_err()
        );
        restore_location(&path, &target).unwrap();
        assert!(std::fs::symlink_metadata(path).unwrap().is_dir());
    }

    /// A mount remembered after it started left a link to a slot not named after its record: a resume takes back exactly
    /// that link once nothing is attached behind it, and no other slot's.
    #[test]
    fn a_mount_remembered_after_it_started_resumes_at_the_link_of_the_slot_it_was_saved_from() {
        let base = tempfile::tempdir().unwrap();
        let slots = base.path().join(".slots");
        std::fs::create_dir(&slots).unwrap();
        let path = base.path().join("visible");
        let id = crate::extension_data::random_scope();
        let started = slots.join("slot-abcdef");
        std::os::unix::fs::symlink(&started, &path).unwrap();
        let resume = |slot| validate_location(&path, base.path(), Some(Resuming { id: &id, slot }));
        // Without the slot noted, the record knows only its own slots, as before.
        assert!(resume(None).is_err());
        assert!(resume(Some("slot-ghijkl")).is_err());
        assert_eq!(resume(Some("slot-abcdef")).unwrap(), Some(started.clone()));
        // The empty slot folder the ended mount left is taken back too; anything else behind the link is not.
        std::fs::create_dir(&started).unwrap();
        assert_eq!(resume(Some("slot-abcdef")).unwrap(), Some(started.clone()));
        std::fs::remove_dir(&started).unwrap();
        std::fs::write(&started, b"not a folder").unwrap();
        assert!(resume(Some("slot-abcdef")).is_err());
    }

    #[test]
    fn a_chosen_folder_takes_back_a_link_this_application_left_and_nothing_else() {
        let base = tempfile::tempdir().unwrap();
        let slots = base.path().join(".slots");
        std::fs::create_dir(&slots).unwrap();
        let path = base.path().join("visible");
        let link = |target: &Path| {
            let _ = std::fs::remove_file(&path);
            std::os::unix::fs::symlink(target, &path).unwrap();
        };
        let chosen = || validate_location(&path, base.path(), None);
        // A mount that was not saved and that a restart ended: its guarded slot is still behind the link.
        let unsaved = slots.join("slot-abcdef");
        std::fs::create_dir(&unsaved).unwrap();
        std::fs::set_permissions(&unsaved, std::fs::Permissions::from_mode(0o000)).unwrap();
        link(&unsaved);
        assert_eq!(chosen().unwrap(), Some(unsaved.clone()));
        replace_location(&path, &slots.join("slot-ghijkl"), Some(&unsaved)).unwrap();
        assert_eq!(
            std::fs::read_link(&path).unwrap(),
            slots.join("slot-ghijkl")
        );
        // The slot was removed at a later start: the link points at nothing and is still the application's.
        assert_eq!(chosen().unwrap(), Some(slots.join("slot-ghijkl")));
        // The link a saved mount left, when its folder is chosen again.
        let saved = slots.join(format!(
            "slot-{}-abcdef",
            crate::extension_data::random_scope().as_str()
        ));
        link(&saved);
        assert_eq!(chosen().unwrap(), Some(saved.clone()));
        // Not a slot of the application: something that is not a folder where the slot was, another name, a deeper
        // path, a place outside the slots.
        std::fs::write(&saved, b"written through the link").unwrap();
        assert!(chosen().is_err());
        for other in [
            slots.join("other-abcdef"),
            slots.join("slot-abc.def"),
            unsaved.join("inner"),
            base.path().join("slot-abcdef"),
        ] {
            link(&other);
            assert!(chosen().is_err(), "{other:?}");
        }
        assert_eq!(std::fs::read(&saved).unwrap(), b"written through the link");
        std::fs::set_permissions(&unsaved, std::fs::Permissions::from_mode(0o700)).unwrap();
    }

    #[test]
    fn a_filesystem_still_attached_at_a_slot_is_not_taken_for_a_leftover() {
        let base = tempfile::tempdir().unwrap();
        // Another mounted filesystem stands in for an attached slot: it is a folder on another device.
        assert!(!detached(base.path(), Path::new("/proc")));
        assert!(detached(base.path(), &base.path().join("gone")));
        std::fs::create_dir(base.path().join("slot")).unwrap();
        assert!(detached(base.path(), &base.path().join("slot")));
    }

    #[test]
    fn a_start_removes_only_the_empty_slots_that_nothing_can_resume() {
        let base = tempfile::tempdir().unwrap();
        let slots = base.path().join(".slots");
        std::fs::create_dir(&slots).unwrap();
        let kept = crate::extension_data::random_scope();
        let forgotten = crate::extension_data::random_scope();
        let unsaved = slots.join("slot-abcdef");
        let resumable = slots.join(format!("slot-{}-abcdef", kept.as_str()));
        let orphan = slots.join(format!("slot-{}-abcdef", forgotten.as_str()));
        let written = slots.join("slot-ghijkl");
        let foreign = slots.join("other");
        for folder in [&unsaved, &resumable, &orphan, &written, &foreign] {
            std::fs::create_dir(folder).unwrap();
        }
        std::fs::write(written.join("keep"), b"content").unwrap();
        std::fs::set_permissions(&unsaved, std::fs::Permissions::from_mode(0o000)).unwrap();

        discard_slots(base.path(), None);
        assert!(!unsaved.exists());
        for folder in [&resumable, &orphan, &written, &foreign] {
            assert!(folder.exists(), "{folder:?}");
        }

        discard_slots(base.path(), Some(&HashSet::from([kept])));
        assert!(!orphan.exists());
        for folder in [&resumable, &written, &foreign] {
            assert!(folder.exists(), "{folder:?}");
        }
        assert_eq!(std::fs::read(written.join("keep")).unwrap(), b"content");
    }

    #[test]
    fn a_start_gives_back_the_folder_of_a_mount_nothing_resumes_and_nothing_else() {
        let base = tempfile::tempdir().unwrap();
        let slots = base.path().join(".slots");
        std::fs::create_dir(&slots).unwrap();
        let kept = crate::extension_data::random_scope();
        let shown = |slot: &str, place: &str| {
            let slot = slots.join(slot);
            let place = base.path().join(place);
            std::fs::create_dir(&slot).unwrap();
            std::fs::create_dir(&place).unwrap();
            note_shown(&slot, &place).unwrap();
            replace_location(&place, &slot, None).unwrap();
            (slot, place)
        };
        let (unsaved_slot, unsaved) = shown("slot-abcdef", "unsaved");
        let (saved_slot, saved) = shown(&format!("slot-{}-abcdef", kept.as_str()), "saved");
        let (changed_slot, changed) = shown("slot-ghijkl", "changed");
        // The person replaced the link one ended mount left with a folder of their own.
        std::fs::remove_file(&changed).unwrap();
        std::fs::create_dir(&changed).unwrap();
        std::fs::write(changed.join("keep"), b"content").unwrap();
        // A slot that is not empty stands for one something still holds: neither it nor its link is touched.
        let (held_slot, held) = shown("slot-mnopqr", "held");
        std::fs::write(held_slot.join("keep"), b"content").unwrap();

        discard_slots(base.path(), Some(&HashSet::from([kept])));

        assert!(std::fs::symlink_metadata(&unsaved).unwrap().is_dir());
        assert_eq!(std::fs::read_dir(&unsaved).unwrap().count(), 0);
        assert!(!unsaved_slot.exists());
        assert_eq!(std::fs::read_link(&saved).unwrap(), saved_slot);
        assert!(saved_slot.exists());
        assert_eq!(std::fs::read(changed.join("keep")).unwrap(), b"content");
        assert!(!changed_slot.exists());
        assert_eq!(std::fs::read_link(&held).unwrap(), held_slot);
        assert_eq!(std::fs::read(held_slot.join("keep")).unwrap(), b"content");
        // The mount that can still resume and the slot that is still held stay noted, for a later start.
        let mut noted: Vec<_> = std::fs::read_dir(base.path().join(".shown"))
            .unwrap()
            .map(|note| note.unwrap().file_name())
            .collect();
        noted.sort();
        let mut expected = [
            saved_slot.file_name().unwrap(),
            held_slot.file_name().unwrap(),
        ];
        expected.sort();
        assert_eq!(noted, expected);
    }
}
