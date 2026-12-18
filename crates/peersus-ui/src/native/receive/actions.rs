//! One way to answer an incoming transfer, in the offer, on a card or from a key.
use super::super::room::Cx;
use crate::{
    i18n,
    link::{self, Link, Platform},
    view,
};
use peersus_core::model::{Command, TransferText};
use peersus_net::folder_picked::Destination;
use std::path::{Path, PathBuf};

const FAILED: &str = "Could not accept transfer";
const NO_PICKER: &str = "Choosing a folder is not available on this device.";
const LOST: &str = "The folder chosen for incoming files is gone. Choose another.";
const DOWNLOADS: &str = "No folder was chosen, so the file is saved in Download/Peersus.";

/// The owner's current record, not a row number from an old drawing, decides
/// which transfers are still waiting and which of them need a destination.
/// Some decisions have an intermediate message while a folder is being chosen,
/// or tell the person where the platform put a file after they backed out.
pub(crate) fn answer(
    cx: &Cx<'_>,
    platform: Option<&Platform>,
    ids: &[String],
    notice: Option<Box<dyn Fn(&'static str) + Send + Sync>>,
    callback: impl FnOnce(Result<(), String>) + Send + 'static,
) {
    let Some(link) = cx.link else {
        return callback(Err(FAILED.to_owned()));
    };
    if link.read_only() {
        return callback(Err(link::READ_ONLY.to_owned()));
    }
    let snapshot = link.client().snapshot();
    let mut files = Vec::new();
    let mut texts = Vec::new();
    for id in ids {
        if let Some(item) = snapshot
            .transfers
            .iter()
            .find(|t| t.id == *id && t.awaits_answer())
        {
            if item.item.is_file() {
                files.push(id.clone());
            } else {
                texts.push(id.clone());
            }
        }
    }
    if files.is_empty() && texts.is_empty() {
        return callback(if ids.is_empty() {
            Ok(())
        } else {
            Err(FAILED.to_owned())
        });
    }
    let auto_save = snapshot.settings.auto_save;
    let chosen = snapshot.settings.save_folder.clone();
    let language = i18n::shown(&snapshot.languages).language;
    let sink = platform.and_then(|platform| platform.folder_sink.clone());
    let connection = link.clone();
    link.executor().spawn(async move {
        let client = connection.client();
        let mut failure = None;
        for transfer in texts {
            if let Err(reason) = client
                .command(Command::AcceptTextTransfer { transfer })
                .await
            {
                failure.get_or_insert(reason);
            }
        }
        if let Some(first) = files.first() {
            let target = match destination(
                &connection,
                auto_save,
                chosen,
                sink.as_ref(),
                first,
                language,
                notice.as_deref(),
            )
            .await
            {
                Ok(target) => target,
                Err(reason) => return callback(Err(reason.to_owned())),
            };
            for transfer in files {
                let directory = match target.prepare(&transfer).await {
                    Ok(directory) => directory,
                    Err(reason) => {
                        failure.get_or_insert(reason);
                        continue;
                    }
                };
                if let Err(reason) = client
                    .command(Command::AcceptTransfer {
                        transfer: transfer.clone(),
                        directory,
                    })
                    .await
                {
                    if let Some(sink) = &sink {
                        sink.picked.forget(&transfer);
                    }
                    failure.get_or_insert(reason);
                }
            }
            if failure.is_none()
                && target.downloads()
                && let Some(say) = notice
            {
                say(DOWNLOADS);
            }
        }
        callback(failure.map_or(Ok(()), |reason| Err(reason.to_owned())));
    });
}

/// Only an owner-local practice endpoint accepts a file without a directory.
enum Target<'a> {
    Local,
    Folder(PathBuf),
    Staged(&'a link::FolderSink, Destination),
}

impl Target<'_> {
    fn downloads(&self) -> bool {
        matches!(self, Self::Staged(_, Destination::Downloads))
    }

    async fn prepare(&self, id: &str) -> Result<PathBuf, &'static str> {
        let directory = match self {
            Self::Local => return Ok(PathBuf::new()),
            Self::Folder(path) if !cfg!(target_os = "android") => path.clone(),
            Self::Folder(path) => staging_path(path, id)?,
            Self::Staged(sink, _) => staging_path(&sink.staging, id)?,
        };
        tokio::fs::create_dir_all(&directory)
            .await
            .map_err(|_| FAILED)?;
        if let Self::Staged(sink, destination) = self {
            sink.picked.destined(id, destination.clone());
        }
        Ok(directory)
    }
}

/// A transfer id can name only one child of the staging root.
fn staging_path(root: &Path, id: &str) -> Result<PathBuf, &'static str> {
    if Path::new(id).file_name() != Some(std::ffi::OsStr::new(id)) {
        return Err(FAILED);
    }
    Ok(root.join(id))
}

/// Probe a saved folder only at the press. The whole selection shares one
/// answer; a text item never opens this dialog or touches the disk.
async fn destination<'a>(
    link: &Link,
    auto_save: bool,
    chosen: Option<PathBuf>,
    sink: Option<&'a link::FolderSink>,
    first: &str,
    language: i18n::Language,
    notice: Option<&(dyn Fn(&'static str) + Send + Sync)>,
) -> Result<Target<'a>, &'static str> {
    if link.local() {
        return Ok(Target::Local);
    }
    let decision = link
        .blocking(move || {
            let status = chosen
                .as_deref()
                .filter(|_| auto_save)
                .map_or(view::Folder::Unusable, view::look_at);
            view::destination(auto_save, chosen.as_deref(), status)
        })
        .await
        .map_err(|_| FAILED)?;
    match decision {
        view::Destination::Save(directory) => return Ok(Target::Folder(directory)),
        view::Destination::Ask { lost } => {
            if sink.is_none()
                && lost.is_some()
                && let Some(say) = notice
            {
                say(LOST);
            }
        }
    }
    if let Some(sink) = sink {
        if auto_save && let Some(tree) = (sink.saved)() {
            return Ok(Target::Staged(sink, Destination::Tree(tree)));
        }
        if !sink.picked.opened(first) {
            return Err(
                "A folder is being chosen for another file. Finish that first, then accept this one.",
            );
        }
        (sink.choose)();
        let picked = link::await_folder(
            sink.picked.clone(),
            first.to_owned(),
            link::LOOK_EVERY,
            link::PICKER_PATIENCE,
        )
        .await
        .map_err(|_| {
            sink.picked.abandon(first);
            NO_PICKER
        })?;
        return Ok(Target::Staged(
            sink,
            picked.map_or(Destination::Downloads, Destination::Tree),
        ));
    }
    #[cfg(not(target_os = "android"))]
    {
        rfd::AsyncFileDialog::new()
            .set_title(i18n::translate(language, "Save the file in"))
            .pick_folder()
            .await
            .map(|folder| Target::Folder(folder.path().to_path_buf()))
            .ok_or("No folder was chosen, so the file was not accepted.")
    }
    #[cfg(target_os = "android")]
    {
        let _ = language;
        Err(NO_PICKER)
    }
}

/// The receipt and history use the same two explicit actions. The URL is the
/// validated, trimmed one; the clipboard gets the original, untrimmed text.
pub(crate) fn text_action(
    cx: &Cx<'_>,
    platform: Option<&Platform>,
    text: &TransferText,
    action: view::TextAction,
    callback: impl FnOnce(Result<Option<&'static str>, &'static str>) + Send + 'static,
) {
    let Some(link) = cx.link else {
        return callback(Err(link::READ_ONLY));
    };
    if let Some(reason) = link.external_input_error() {
        return callback(Err(reason));
    }
    match action {
        view::TextAction::Open(url) => {
            let opener = platform.and_then(|platform| platform.open_url.clone());
            link.executor().spawn(async move {
                let opened = match opener {
                    Some(opener) => opener.open(url.as_str()),
                    #[cfg(not(target_os = "android"))]
                    None => open_in_browser(url.as_str()).await,
                    #[cfg(target_os = "android")]
                    None => false,
                };
                callback(if opened {
                    Ok(None)
                } else {
                    Err("Could not open the link.")
                });
            });
        }
        view::TextAction::Copy => callback(copy_result(xen::clipboard::write(text.as_str()))),
    }
}

pub(super) fn copy_result(written: bool) -> Result<Option<&'static str>, &'static str> {
    if written {
        Ok(Some("Text copied."))
    } else {
        Err("Could not write to the clipboard")
    }
}

#[cfg(not(target_os = "android"))]
async fn open_in_browser(url: &str) -> bool {
    use std::{process::Stdio, time::Duration};
    use tokio::process::Command;
    #[cfg(target_os = "windows")]
    let mut open = {
        let mut command = Command::new("rundll32");
        command.arg("url.dll,FileProtocolHandler");
        command
    };
    #[cfg(target_os = "macos")]
    let mut open = Command::new("open");
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut open = Command::new("xdg-open");
    let opened = tokio::time::timeout(
        Duration::from_secs(10),
        open.arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .status(),
    )
    .await;
    matches!(opened, Ok(Ok(status)) if status.success())
}
