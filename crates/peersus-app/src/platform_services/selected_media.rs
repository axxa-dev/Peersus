//! What a file staged on Send is, told from its first bytes and never from its name: what an extension action's `accepts`
//! is checked against, and the `mime` and `class` the extension is handed.
use super::{OUTSIDE_LIMIT, SelectedInput};
use peersus_api::contributions::MediaClass;
use std::{fs::File, io, path::Path, time::Duration};

/// All that is ever read of a file to tell what it is: the leading bytes, which hold every signature the detector knows.
const PREFIX_BYTES: usize = 8 * 1024;
const FILE_UNAVAILABLE: &str = "Selected file is unavailable";

/// The class of a staged path, for the window's preview. File I/O belongs on a worker.
pub fn path_class(path: &Path) -> MediaClass {
    open_path(path).map_or(MediaClass::Other, |file| file_class(&file))
}

/// The class of an open file, for the window's preview. On Unix, positional reads
/// leave the picker descriptor undisturbed. On Windows the caller owns its reader.
pub fn file_class(file: &File) -> MediaClass {
    sniff(file).map_or(MediaClass::Other, MediaClass::from_mime)
}

/// Probe the file the action will redeem, off the owner thread. A slow provider's
/// read can outlive the wait, but holds its worker permit until it actually returns.
///
/// A path is opened once here and the open file is what the action later redeems, so the bytes that were
/// looked at are the bytes the extension receives, whatever the path comes to name in the meantime.
pub(crate) async fn prepare(
    input: SelectedInput,
) -> Result<(SelectedInput, &'static str), &'static str> {
    if matches!(input, SelectedInput::TextFile(_)) {
        return Ok((input, "text/plain"));
    }
    static WORKERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    let probe = async {
        let permit = WORKERS.acquire().await.map_err(|_| FILE_UNAVAILABLE)?;
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            match input {
                SelectedInput::Path(path) => {
                    let (file, name) = open_named_path(&path)?;
                    let mime = sniff(&file)?;
                    Ok((SelectedInput::OpenedFile { file, name }, mime))
                }
                SelectedInput::Held {
                    ref registry,
                    number,
                    ..
                } => {
                    let file = registry
                        .clone_for_inspection(number)
                        .ok_or(FILE_UNAVAILABLE)?;
                    let mime = sniff(&file)?;
                    Ok((input, mime))
                }
                _ => Err(FILE_UNAVAILABLE),
            }
        })
        .await
        .map_err(|_| FILE_UNAVAILABLE)?
    };
    tokio::time::timeout(Duration::from_secs(2), probe)
        .await
        .map_err(|_| FILE_UNAVAILABLE)?
}

pub(super) fn open_named_path(path: &Path) -> Result<(File, String), &'static str> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("Invalid selected filename")?
        .to_owned();
    let file = open_path(path).map_err(|_| FILE_UNAVAILABLE)?;
    Ok((file, name))
}

#[cfg(unix)]
fn open_path(path: &Path) -> io::Result<File> {
    use rustix::fs::{Mode, OFlags, open};
    // A path could have changed since selection; opening a FIFO must not wait for a writer.
    Ok(open(
        path,
        OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NONBLOCK,
        Mode::empty(),
    )?
    .into())
}

#[cfg(windows)]
fn open_path(path: &Path) -> io::Result<File> {
    File::open(path)
}

/// The MIME type of a regular file from its first `PREFIX_BYTES` bytes: a known signature, else plain text, else
/// `application/octet-stream`. Reads by position, so the file's own cursor is never moved.
fn sniff(file: &File) -> Result<&'static str, &'static str> {
    if !file.metadata().map_err(|_| FILE_UNAVAILABLE)?.is_file() {
        return Err(OUTSIDE_LIMIT);
    }
    let mut prefix = [0; PREFIX_BYTES];
    let mut count = 0;
    while count < prefix.len() {
        let offset = count as u64;
        let rest = &mut prefix[count..];
        #[cfg(unix)]
        let read = std::os::unix::fs::FileExt::read_at(file, rest, offset);
        #[cfg(windows)]
        let read = std::os::windows::fs::FileExt::seek_read(file, rest, offset);
        match read {
            Ok(0) => break,
            Ok(n) => count += n,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(FILE_UNAVAILABLE),
        }
    }
    let prefix = &prefix[..count];
    Ok(match infer::get(prefix) {
        Some(kind) => kind.mime_type(),
        None if is_text(prefix, count == PREFIX_BYTES) => "text/plain",
        None => MediaClass::UNKNOWN_MIME,
    })
}

/// Plain text: UTF-8 with no control character but ordinary whitespace. A prefix that filled the whole read may end inside a
/// character the file goes on to finish, which is no reason to call the file binary.
fn is_text(prefix: &[u8], maybe_cut: bool) -> bool {
    let text = match std::str::from_utf8(prefix) {
        Ok(text) => text,
        Err(error) if maybe_cut && error.error_len().is_none() => {
            std::str::from_utf8(&prefix[..error.valid_up_to()]).unwrap_or_default()
        }
        Err(_) => return false,
    };
    !text.is_empty()
        && !text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r' | '\x0c'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn class_of(bytes: &[u8], name: &str) -> MediaClass {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(name);
        std::fs::File::create(&path)
            .unwrap()
            .write_all(bytes)
            .unwrap();
        path_class(&path)
    }

    fn padded(mut head: Vec<u8>) -> Vec<u8> {
        head.resize(head.len().max(64) + 512, 0);
        head
    }

    /// A stored ZIP, as a real file is laid out: local headers first, the directory and end record last.
    fn zip(entries: &[(&str, Vec<u8>)]) -> Vec<u8> {
        let le16 = |n: usize| (n as u16).to_le_bytes();
        let le32 = |n: usize| (n as u32).to_le_bytes();
        let (mut out, mut central) = (Vec::new(), Vec::new());
        for (name, data) in entries {
            let offset = out.len();
            for (bytes, header) in [(&mut out, true), (&mut central, false)] {
                bytes.extend_from_slice(if header { b"PK\x03\x04" } else { b"PK\x01\x02" });
                if !header {
                    bytes.extend_from_slice(&le16(20)); // made by
                }
                bytes.extend_from_slice(&le16(20));
                bytes.extend_from_slice(&[0; 4]); // flags, stored
                bytes.extend_from_slice(&[0, 0, 0x21, 0]); // time, date
                bytes.extend_from_slice(&[0; 4]); // crc: not read by a detector
                bytes.extend_from_slice(&le32(data.len()));
                bytes.extend_from_slice(&le32(data.len()));
                bytes.extend_from_slice(&le16(name.len()));
                if header {
                    bytes.extend_from_slice(&le16(0));
                } else {
                    // extra and comment lengths, disk, internal and external attributes
                    bytes.extend_from_slice(&[0; 12]);
                    bytes.extend_from_slice(&le32(offset));
                }
                bytes.extend_from_slice(name.as_bytes());
                if header {
                    bytes.extend_from_slice(data);
                }
            }
        }
        let start = out.len();
        out.extend_from_slice(&central);
        out.extend_from_slice(b"PK\x05\x06\0\0\0\0");
        out.extend_from_slice(&le16(entries.len()));
        out.extend_from_slice(&le16(entries.len()));
        out.extend_from_slice(&le32(central.len()));
        out.extend_from_slice(&le32(start));
        out.extend_from_slice(&[0; 2]);
        out
    }

    fn filler(length: usize) -> Vec<u8> {
        (0..length).map(|i| b'a' + (i % 23) as u8).collect()
    }

    #[test]
    fn an_mp4_by_its_ftyp_box_is_a_video_whatever_its_name() {
        let mut bytes = vec![0, 0, 0, 0x18];
        bytes.extend_from_slice(b"ftypisom\0\0\x02\0isomiso2");
        assert_eq!(class_of(&padded(bytes), "notes.txt"), MediaClass::Video);
    }

    #[test]
    fn an_mp3_behind_an_id3_tag_is_audio() {
        let mut bytes = b"ID3\x03\0\0\0\0\0\x0a".to_vec();
        bytes.extend_from_slice(&[0; 10]);
        for _ in 0..8 {
            bytes.extend_from_slice(&[0xFF, 0xFB, 0x90, 0x64]);
            bytes.extend_from_slice(&[0; 413]);
        }
        assert_eq!(class_of(&bytes, "picture.png"), MediaClass::Audio);
    }

    #[test]
    fn a_webm_by_its_ebml_doctype_is_a_video() {
        let mut bytes = vec![
            0x1A, 0x45, 0xDF, 0xA3, 0x9F, 0x42, 0x86, 0x81, 0x01, 0x42, 0xF7, 0x81, 0x01,
        ];
        bytes.extend_from_slice(&[
            0x42, 0xF2, 0x81, 0x04, 0x42, 0xF3, 0x81, 0x08, 0x42, 0x82, 0x84,
        ]);
        bytes.extend_from_slice(b"webm");
        bytes.extend_from_slice(&[0x42, 0x87, 0x81, 0x02, 0x42, 0x85, 0x81, 0x02]);
        assert_eq!(class_of(&padded(bytes), "clip.mp3"), MediaClass::Video);
    }

    #[test]
    fn a_png_named_like_audio_is_an_image() {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        bytes.extend_from_slice(&[0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0]);
        assert_eq!(class_of(&padded(bytes), "song.mp3"), MediaClass::Image);
    }

    /// A real archive is far larger than what is read of it, and its directory is at its end: only its first bytes can tell it.
    #[test]
    fn archives_and_office_files_are_told_by_their_first_bytes_however_large_they_are() {
        let types = b"<Types/>".repeat(100);
        let rels = b"<Relationships/>".repeat(20);
        let office = |part: &str| {
            zip(&[
                ("[Content_Types].xml", types.clone()),
                ("_rels/.rels", rels.clone()),
                (&format!("{part}/_rels/main.xml.rels"), rels.clone()),
                (&format!("{part}/main.xml"), filler(60_000)),
            ])
        };
        let open_document = |kind: &str| {
            zip(&[
                ("mimetype", kind.as_bytes().to_vec()),
                ("META-INF/manifest.xml", filler(500)),
                ("content.xml", filler(60_000)),
            ])
        };
        for (what, bytes, class) in [
            ("docx", office("word"), MediaClass::Document),
            ("xlsx", office("xl"), MediaClass::Document),
            ("pptx", office("ppt"), MediaClass::Document),
            (
                "odt",
                open_document("application/vnd.oasis.opendocument.text"),
                MediaClass::Document,
            ),
            (
                "epub",
                open_document("application/epub+zip"),
                MediaClass::Document,
            ),
            (
                "zip",
                zip(&[("a.txt", filler(40_000)), ("b.txt", filler(20_000))]),
                MediaClass::Archive,
            ),
            (
                "gzip",
                [vec![0x1F, 0x8B, 0x08, 0], vec![0x55; 30_000]].concat(),
                MediaClass::Archive,
            ),
        ] {
            assert!(
                bytes.len() > 3 * PREFIX_BYTES,
                "{what} is not larger than what is read"
            );
            // Named as a picture, for every one: the name is not looked at.
            assert_eq!(class_of(&bytes, "picture.png"), class, "{what}");
        }
    }

    #[test]
    fn text_is_text_even_when_what_is_read_ends_inside_a_character() {
        // Three bytes a character: the 8 KiB that are read end after the second byte of one.
        let long = "漢".repeat(20_000).into_bytes();
        assert_ne!(PREFIX_BYTES % 3, 0);
        assert_eq!(class_of(&long, "data.bin"), MediaClass::Text);
        assert_eq!(
            class_of(b"plain words\r\n\tand more\n", "x.dat"),
            MediaClass::Text
        );
        // Not text: a control character, bytes that are not UTF-8, a file with nothing in it.
        assert_eq!(
            class_of(b"text\0with a nul", "notes.txt"),
            MediaClass::Other
        );
        assert_eq!(
            class_of(&[0xC3, 0x28, b'a'], "notes.txt"),
            MediaClass::Other
        );
        assert_eq!(class_of(b"", "notes.txt"), MediaClass::Other);
        // A character cut off at the very end of a SHORT file is a broken file, not a read that stopped.
        assert_eq!(
            class_of(&"é".as_bytes()[..1], "notes.txt"),
            MediaClass::Other
        );
    }

    #[test]
    fn a_directory_a_missing_file_and_a_fifo_are_other_and_a_fifo_is_not_waited_for() {
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(path_class(folder.path()), MediaClass::Other);
        assert_eq!(
            path_class(&folder.path().join("gone.png")),
            MediaClass::Other
        );
        #[cfg(target_os = "linux")]
        {
            use rustix::fs::{CWD, FileType, Mode, mknodat};
            let fifo = folder.path().join("pipe.png");
            mknodat(CWD, &fifo, FileType::Fifo, Mode::RUSR | Mode::WUSR, 0).unwrap();
            // Opened for reading with nobody to write, a blocking open would never return: a regression fails instead of hanging.
            let (done, answer) = std::sync::mpsc::channel();
            std::thread::spawn(move || done.send(path_class(&fifo)));
            assert_eq!(
                answer.recv_timeout(Duration::from_secs(10)),
                Ok(MediaClass::Other)
            );
        }
    }

    /// Every type the detector (infer 0.22.0, its own table) can name, with the class a person would expect of it, so that
    /// no file lands in a class by accident and moving to a newer detector is a decision made about these lines. Some it
    /// files under archives are documents to a person (PDF, RTF, PostScript), and others are not archives at all.
    #[test]
    fn every_type_the_detector_can_name_has_the_class_a_person_would_expect() {
        use MediaClass::*;
        for (mime, class) in [
            // Applications, disks and certificates.
            ("application/wasm", Other),
            ("application/x-executable", Other),
            ("application/vnd.microsoft.portable-executable", Other),
            ("application/java", Other),
            ("application/x-llvm", Other),
            ("application/x-mach-binary", Other),
            ("application/vnd.android.dex", Other),
            ("application/vnd.android.dey", Other),
            ("application/x-x509-ca-cert", Other),
            ("application/x-qemu-disk", Other),
            // Books and documents.
            ("application/epub+zip", Document),
            ("application/x-mobipocket-ebook", Document),
            ("application/pdf", Document),
            ("application/rtf", Document),
            ("application/postscript", Document),
            ("application/msword", Document),
            (
                "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
                Document,
            ),
            ("application/vnd.ms-excel", Document),
            (
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                Document,
            ),
            ("application/vnd.ms-powerpoint", Document),
            (
                "application/vnd.openxmlformats-officedocument.presentationml.presentation",
                Document,
            ),
            ("application/vnd.oasis.opendocument.text", Document),
            ("application/vnd.oasis.opendocument.spreadsheet", Document),
            ("application/vnd.oasis.opendocument.presentation", Document),
            // Pictures.
            ("image/jpeg", Image),
            ("image/jp2", Image),
            ("image/png", Image),
            ("image/gif", Image),
            ("image/webp", Image),
            ("image/x-canon-cr2", Image),
            ("image/tiff", Image),
            ("image/bmp", Image),
            ("image/vnd.ms-photo", Image),
            ("image/vnd.adobe.photoshop", Image),
            ("image/vnd.microsoft.icon", Image),
            ("image/heif", Image),
            ("image/avif", Image),
            ("image/jxl", Image),
            ("image/openraster", Image),
            ("image/vnd.djvu", Image),
            ("image/vnd.dwg", Image),
            // Video.
            ("video/mp4", Video),
            ("video/x-m4v", Video),
            ("video/x-matroska", Video),
            ("video/webm", Video),
            ("video/quicktime", Video),
            ("video/x-msvideo", Video),
            ("video/x-ms-wmv", Video),
            ("video/mpeg", Video),
            ("video/x-flv", Video),
            // Audio.
            ("audio/midi", Audio),
            ("audio/mpeg", Audio),
            ("audio/m4a", Audio),
            ("audio/opus", Audio),
            ("audio/ogg", Audio),
            ("audio/x-flac", Audio),
            ("audio/x-wav", Audio),
            ("audio/amr", Audio),
            ("audio/aac", Audio),
            ("audio/x-aiff", Audio),
            ("audio/x-dsf", Audio),
            ("audio/x-ape", Audio),
            // Archives and compressed files.
            ("application/zip", Archive),
            ("application/x-tar", Archive),
            ("application/vnd.rar", Archive),
            ("application/gzip", Archive),
            ("application/x-bzip2", Archive),
            ("application/vnd.bzip3", Archive),
            ("application/x-7z-compressed", Archive),
            ("application/x-xz", Archive),
            ("application/vnd.ms-cab-compressed", Archive),
            ("application/x-unix-archive", Archive),
            ("application/x-compress", Archive),
            ("application/x-lzip", Archive),
            ("application/zstd", Archive),
            ("application/x-lz4", Archive),
            ("application/x-cpio", Archive),
            // Text.
            ("text/html", Text),
            ("text/xml", Text),
            ("text/x-shellscript", Text),
            // Fonts, packages, databases, recovery data and what has no type of its own.
            ("application/font-woff", Other),
            ("application/font-sfnt", Other),
            ("application/x-par2", Other),
            ("application/x-shockwave-flash", Other),
            ("application/vnd.sqlite3", Other),
            ("application/x-nintendo-nes-rom", Other),
            ("application/x-google-chrome-extension", Other),
            ("application/vnd.debian.binary-package", Other),
            ("application/x-rpm", Other),
            ("application/dicom", Other),
            ("application/x-ole-storage", Other),
            ("application/octet-stream", Other),
        ] {
            assert_eq!(MediaClass::from_mime(mime), class, "{mime}");
        }
    }
}
