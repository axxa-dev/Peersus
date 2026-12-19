//! Window-local requests and the answers of the owner and the platform. A producer outlives
//! its presentation: leaving Send drops its mailbox, not the owner's queued files.
use super::{SendNotice, State};
use crate::{
    Page, intake,
    link::{self, Link},
    native::room::Cx,
    view::{self, View},
};
use peersus_api::contributions::MediaClass;
use peersus_app::platform_services::selected_media;
use peersus_core::model::{FileDestination, PeerId, TransferText};
use std::{path::PathBuf, sync::Arc, time::Duration};
use tokio::task::AbortHandle;
use xen::{Redraw, Replies};

const STOPPED: &str = "The file producer stopped before finishing the selection.";
const NO_CODE: &str = "The file producer stopped before creating a code.";
const UNREADABLE: &str = "Could not read the clipboard";

/// Desktop paths or an Android registry guard. A single intake never contains both.
#[derive(Default)]
pub(super) struct Files {
    pub(super) paths: view::Waiting,
    pub(super) held: Option<link::Gathered>,
    pub(super) names: Vec<String>,
}

impl Files {
    pub(super) fn add(&mut self, paths: Vec<PathBuf>) {
        self.paths.add(paths);
        self.names = view::names_listed(self.paths.files(), &[]);
    }

    fn gather(&mut self, picked: link::Gathered) {
        if let Some(held) = &mut self.held {
            held.absorb(picked);
        } else {
            self.held = Some(picked);
        }
        self.names = self
            .held
            .as_ref()
            .map(link::Gathered::names)
            .unwrap_or_default();
    }

    pub(super) fn remove(&mut self, at: usize) -> bool {
        if let Some(held) = &mut self.held {
            if !held.remove(at) {
                return false;
            }
            self.names = held.names();
            if self.names.is_empty() {
                self.held = None;
            }
        } else if self.paths.remove(at) {
            self.names = view::names_listed(self.paths.files(), &[]);
        } else {
            return false;
        }
        true
    }

    pub(super) fn single_path(&self) -> Option<&PathBuf> {
        match self.paths.files() {
            [path] if self.held.is_none() => Some(path),
            _ => None,
        }
    }

    pub(super) fn single_held(&self) -> Option<&(u64, String)> {
        self.held
            .as_ref()
            .filter(|_| self.paths.is_empty())?
            .single_file()
    }
}

/// Keep a second guard only while an unscanned invitation could still give way to a device.
#[derive(Default)]
pub(super) struct Code {
    pub(super) ready: Option<link::ReadyCode>,
    pub(super) made_at: Duration,
    pub(super) names: Vec<String>,
    pub(super) includes_text: bool,
    kept: Option<(Files, Option<TransferText>)>,
    withdrawing: bool,
    asked: bool,
    /// A scan can win a race against withdrawal: retain the producer's answer until we know.
    finished_while_withdrawing: Option<Option<u32>>,
}

impl Code {
    pub(super) fn generation(&self) -> Option<u64> {
        self.ready.as_ref().map(|ready| ready.generation)
    }

    pub(super) fn state(&self, view: &View, now: Duration) -> Option<view::CodeCircle> {
        let ready = self.ready.as_ref()?;
        let state = view::code_circle_selection(
            ready.generation,
            view.files_code,
            &view.transfers,
            ready.total as usize,
        );
        Some(
            if state == view::CodeCircle::Code
                && view::code_expired(ready.expires_at, now.as_secs())
            {
                view::CodeCircle::Gone
            } else {
                state
            },
        )
    }
}

enum Answer {
    #[cfg(not(target_os = "android"))]
    Chosen(Vec<PathBuf>),
    Intake(intake::Intake),
    Gathered(link::Gathered, u32),
    Class(view::Lap, MediaClass),
    Staged(Result<(), &'static str>),
    Shared(Result<(), &'static str>),
    Error(&'static str),
    Sent(usize, Option<u64>, Option<link::Sent>),
    Ready(view::Lap, Result<Option<link::ReadyCode>, &'static str>),
    Finished(view::Lap, u64, Option<u32>),
    Withdrawn(u64, bool),
}

#[cfg(test)]
type ClipboardOffer = Box<dyn FnOnce() -> (Vec<PathBuf>, Option<String>) + Send>;

#[derive(Default)]
pub(super) struct Bridge {
    pub(super) picker: Option<link::FilePicker>,
    pub(super) selected: Option<link::SelectedAction>,
    pub(super) shares: Option<link::SharedText>,
    pub(super) link: Option<Link>,
    #[cfg(test)]
    pub(super) clipboard: Option<ClipboardOffer>,
    watcher: Option<AbortHandle>,
    gathering: Option<AbortHandle>,
    redraw: Option<Redraw>,
    post: Option<Arc<dyn Fn(Answer) + Send + Sync>>,
    replies: Replies<Answer>,
}

impl Drop for Bridge {
    fn drop(&mut self) {
        if let Some(task) = self.watcher.take() {
            task.abort();
        }
        if let Some(task) = self.gathering.take() {
            task.abort();
        }
    }
}

impl Bridge {
    pub(super) fn mount(&mut self, redraw: Redraw, link: &Link) {
        if let Some(shared) = &self.shares {
            let mut arrivals = shared.arrivals.clone();
            let wake = redraw.clone();
            self.watcher = Some(
                link.executor()
                    .spawn(async move {
                        while arrivals.changed().await.is_ok() {
                            wake.request();
                        }
                    })
                    .abort_handle(),
            );
        }
        self.link = Some(link.clone());
        self.redraw = Some(redraw);
        self.open();
    }

    /// One mailbox per visit, shared by its file, clipboard and transfer jobs.
    fn open(&mut self) {
        self.post = Some(Arc::new(self.replies.start(self.redraw.as_ref())));
    }

    pub(super) fn leave(&mut self) {
        if let Some(task) = self.gathering.take() {
            task.abort();
        }
        if self.post.is_some() {
            self.open();
        }
    }

    fn gather(&mut self, picker: &link::FilePicker) {
        let (Some(link), Some(post)) = (&self.link, self.post.clone()) else {
            return;
        };
        if let Some(task) = self.gathering.take() {
            task.abort();
        }
        let mut batches = link::await_picked(
            picker.picked.clone(),
            link::LOOK_EVERY,
            link::PICKER_PATIENCE,
        );
        let mut gathered = link::Gathered::new(picker.picked.clone());
        self.gathering = Some(
            link.executor()
                .spawn(async move {
                    let mut refused = 0u32;
                    while let Some(taken) = batches.recv().await {
                        gathered.add(taken.files);
                        refused = refused.saturating_add(taken.refused);
                        if !taken.still_open {
                            break;
                        }
                    }
                    post(Answer::Gathered(gathered, refused));
                })
                .abort_handle(),
        );
    }

    fn stage(&self, text: Result<TransferText, &'static str>, expected: Option<u64>) {
        let (Some(link), Some(post)) = (&self.link, self.post.clone()) else {
            return;
        };
        let owner = link.clone();
        link.executor().spawn(async move {
            let result = match text {
                Ok(text) => owner.stage_text(text, expected).await,
                Err(reason) => Err(reason),
            };
            post(Answer::Shared(result));
        });
    }

    /// Inspection only affects the visible choices. The owner checks the actual input again.
    pub(super) fn inspect(&self, files: &Files, lap: view::Lap) {
        let (Some(link), Some(post)) = (&self.link, self.post.clone()) else {
            return;
        };
        let checked = if let Some(path) = files.single_path() {
            let path = path.clone();
            link.blocking(move || selected_media::path_class(&path))
        } else if let Some((number, _)) = files.single_held()
            && let Some(picker) = &self.picker
        {
            let (picked, number) = (picker.picked.clone(), *number);
            link.blocking(move || {
                picked
                    .clone_for_inspection(number)
                    .map_or(MediaClass::Other, |file| selected_media::file_class(&file))
            })
        } else {
            return;
        };
        link.executor().spawn(async move {
            post(Answer::Class(
                lap,
                checked.await.unwrap_or(MediaClass::Other),
            ));
        });
    }
}

impl State {
    pub(super) fn arrivals(&mut self, cx: &mut Cx<'_>) -> bool {
        if self.practice || cx.link.is_none() {
            return false;
        }
        let mut changed = false;
        if let Some(shared) = self
            .bridge
            .shares
            .as_ref()
            .and_then(|shares| (shares.take)())
        {
            *cx.page = Page::Send;
            let expected = cx.link.and_then(|link| {
                link.client()
                    .snapshot()
                    .staged_text
                    .as_ref()
                    .map(|text| text.serial)
            });
            self.bridge.stage(shared, expected);
            changed = true;
        }
        if let Some(picker) = self
            .bridge
            .picker
            .as_ref()
            .filter(|picker| picker.picked.has_external())
            .cloned()
        {
            *cx.page = Page::Send;
            let unavailable = cx.view.is_some_and(|view| {
                view.send_state(&self.chosen) == view::SendState::ChosenUnavailable
            });
            if !unavailable && picker.picked.take_external().is_some() {
                self.bridge.gather(&picker);
                changed = true;
            }
        }
        changed
    }

    pub(super) fn blocked(&mut self, link: Option<&Link>) -> bool {
        if let Some(reason) = link.and_then(Link::external_input_error) {
            self.notice = Some(SendNotice::Message(reason));
            true
        } else {
            false
        }
    }

    pub(super) fn choose(&mut self, link: Option<&Link>) {
        if self.unavailable() {
            return;
        }
        if self.practice {
            self.wishes.push(super::Wish::Pick);
            return;
        }
        if self.blocked(link) {
            return;
        }
        let (Some(link), Some(post)) = (link, self.bridge.post.clone()) else {
            return;
        };
        if let Some(picker) = self.bridge.picker.clone() {
            picker.picked.opened_streaming();
            (picker.open)(true);
            self.bridge.gather(&picker);
            return;
        }
        #[cfg(not(target_os = "android"))]
        link.executor().spawn(async move {
            if let Some(files) = rfd::AsyncFileDialog::new().pick_files().await {
                post(Answer::Chosen(
                    files.iter().map(|file| file.path().to_path_buf()).collect(),
                ));
            }
        });
        #[cfg(target_os = "android")]
        {
            let _ = link;
            post(Answer::Error("The file picker could not be opened"));
        }
    }

    pub(super) fn take_paths(&mut self, paths: &[PathBuf], cx: &mut Cx<'_>) -> bool {
        let Some(view) = cx.view else { return false };
        if paths.is_empty() || self.practice {
            return false;
        }
        *cx.page = Page::Send;
        if self.blocked(cx.link) {
            return true;
        }
        if let (Some(link), Some(post)) = (cx.link, self.bridge.post.clone()) {
            let paths = paths.to_vec();
            let checked = link.blocking(move || intake::accept(paths));
            link.executor().spawn(async move {
                post(checked.await.map_or(Answer::Error(STOPPED), Answer::Intake));
            });
        } else {
            self.accept(view, intake::accept(paths.to_vec()));
        }
        true
    }

    fn accept(&mut self, view: &View, intake: intake::Intake) {
        self.notice = SendNotice::intake(&intake);
        if intake.is_empty() {
            return;
        }
        self.files.add(intake.taken);
        self.new_choice(view);
    }

    pub(super) fn paste(&mut self, cx: &Cx<'_>) {
        if self.blocked(cx.link) {
            return;
        }
        let (Some(link), Some(post)) = (cx.link, self.bridge.post.clone()) else {
            return;
        };
        self.share_error = None;
        let owner = link.clone();
        let expected = link
            .client()
            .snapshot()
            .staged_text
            .as_ref()
            .map(|d| d.serial);
        // The native provider also serves the Android activity. A headless window's own
        // clipboard is thread-local and must be read here, not on a runtime worker.
        #[cfg(test)]
        let reading = {
            let offered = self.bridge.clipboard.take();
            let text = xen::clipboard::read();
            link.blocking(move || {
                let (paths, text) = offered.map_or((Vec::new(), text), |offer| offer());
                clipboard(paths, || text)
            })
        };
        #[cfg(not(test))]
        let reading =
            link.blocking(|| clipboard(crate::clipboard_files::read(), xen::clipboard::read));
        link.executor().spawn(async move {
            let reply = match reading.await {
                Ok(Clipboard::Files(files)) => Answer::Intake(files),
                Ok(Clipboard::Text(text)) => Answer::Staged(owner.stage_text(text, expected).await),
                Ok(Clipboard::Empty) => Answer::Error("There is no text on the clipboard."),
                Ok(Clipboard::Error(reason)) => Answer::Error(reason),
                Err(_) => Answer::Error(UNREADABLE),
            };
            post(reply);
        });
    }

    pub(super) fn answers(&mut self, cx: &mut Cx<'_>) -> bool {
        let Some(view) = cx.view else { return false };
        let mut changed = false;
        while let Some(reply) = self.bridge.replies.take() {
            changed = true;
            match reply {
                #[cfg(not(target_os = "android"))]
                Answer::Chosen(paths) => {
                    self.dropped(&paths, cx);
                }
                Answer::Intake(intake) => self.accept(view, intake),
                Answer::Gathered(held, refused) => {
                    if refused > 0 {
                        self.notice = Some(SendNotice::Refused(refused));
                    }
                    if !held.names().is_empty() {
                        self.files.gather(held);
                        self.new_choice(view);
                    }
                }
                Answer::Class(lap, class) if self.lap == lap => self.class = Some(class),
                Answer::Error(reason) => self.notice = Some(SendNotice::Message(reason)),
                Answer::Staged(result) => self.notice = result.err().map(SendNotice::Message),
                Answer::Shared(result) => self.share_error = result.err(),
                Answer::Sent(count, serial, sent) => {
                    self.handed = self.handed.saturating_sub(count);
                    if let Some(sent) = sent {
                        self.ids = view::ids_kept_on_new_choice(&view.transfers, &self.ids, None);
                        self.ids.extend(sent.transfers);
                        self.refused(sent.refused, serial.is_some());
                    } else {
                        self.notice = Some(SendNotice::Message(STOPPED));
                    }
                    self.release_text(view, serial);
                }
                Answer::Ready(lap, result) if self.lap == lap => match result {
                    Ok(Some(ready)) => {
                        if let Some(code) = self.code.as_mut() {
                            code.ready = Some(ready);
                        }
                    }
                    Ok(None) | Err(_) => {
                        self.code = None;
                        self.handing_text = None;
                        if let Err(reason) = result {
                            self.notice = Some(SendNotice::Message(reason));
                        }
                    }
                },
                Answer::Finished(lap, generation, refused) if self.lap == lap => {
                    self.finished(view, generation, refused);
                }
                Answer::Withdrawn(generation, taken) => self.restore(view, generation, taken),
                Answer::Class(..) | Answer::Ready(..) | Answer::Finished(..) => {}
            }
        }
        changed
    }

    fn finished(&mut self, view: &View, generation: u64, refused: Option<u32>) {
        let Some(code) = self
            .code
            .as_mut()
            .filter(|code| code.generation() == Some(generation))
        else {
            return;
        };
        if code.withdrawing {
            code.finished_while_withdrawing = Some(refused);
            return;
        }
        if let Some(refused) = refused {
            let includes_text = code.includes_text;
            if let Some(ready) = &mut code.ready {
                ready.total = ready.total.saturating_sub(refused);
                if ready.total == 0 {
                    self.code = None;
                }
            }
            self.refused(refused, includes_text);
        } else {
            self.notice = Some(SendNotice::Message(STOPPED));
        }
        self.release_text(view, self.handing_text);
    }

    fn refused(&mut self, refused: u32, text: bool) {
        if refused != 0 {
            self.notice = Some(if text {
                SendNotice::ItemsRefused(refused)
            } else {
                SendNotice::Refused(refused)
            });
        }
    }

    fn release_text(&mut self, view: &View, serial: Option<u64>) {
        // A watch can still show the just-consumed serial. It must not be sent twice.
        if self.handing_text == serial
            && let Some(link) = &self.bridge.link
            && link
                .client()
                .snapshot()
                .staged_text
                .as_ref()
                .map(|d| d.serial)
                == serial
            && view.staged_text.as_ref().map(|d| d.serial) == serial
        {
            self.handing_text = None;
        }
    }

    pub(super) fn withdraw(
        &mut self,
        stage: Option<&view::CodeCircle>,
        aim: &view::Aim,
        now: Duration,
    ) {
        let Some(code) = self.code.as_mut() else {
            return;
        };
        let Some(ready) = &code.ready else { return };
        if !matches!(stage, Some(view::CodeCircle::Code | view::CodeCircle::Gone))
            || view::code_expired(ready.expires_at, now.as_secs())
        {
            code.kept = None;
        } else if code.kept.is_some()
            && !code.asked
            && view::code_gives_way(stage, aim)
            && let (Some(link), Some(post)) = (&self.bridge.link, self.bridge.post.clone())
        {
            code.asked = true;
            code.withdrawing = true;
            let generation = ready.generation;
            let answer = link.withdraw_code(generation);
            link.executor().spawn(async move {
                post(Answer::Withdrawn(generation, answer.await.unwrap_or(false)));
            });
        }
    }

    fn restore(&mut self, view: &View, generation: u64, taken: bool) {
        let Some(code) = self
            .code
            .as_mut()
            .filter(|code| code.generation() == Some(generation))
        else {
            return;
        };
        code.withdrawing = false;
        if !taken {
            if let Some(refused) = code.finished_while_withdrawing.take() {
                self.finished(view, generation, refused);
            }
            return;
        }
        let Some((files, text)) = code.kept.take() else {
            return;
        };
        self.files = files;
        self.new_choice(view);
        if let Some(text) = text
            && let Some(link) = &self.bridge.link
            && link.client().snapshot().staged_text.is_none()
        {
            self.bridge.stage(Ok(text), None);
        }
    }

    /// Consume the selection before starting any producer, including a nearby handoff.
    pub(super) fn hand_over(
        &mut self,
        view: &View,
        destinations: Vec<FileDestination>,
        with_code: bool,
    ) -> bool {
        let (Some(link), Some(post)) = (self.bridge.link.clone(), self.bridge.post.clone()) else {
            return false;
        };
        if link.read_only() {
            self.blocked(Some(&link));
            return false;
        }
        let draft = self.draft(view).cloned();
        let count = self.count(view);
        if count == 0 {
            return false;
        }
        let serial = draft.as_ref().map(|d| d.serial);
        self.handing_text = serial;
        let mut files = std::mem::take(&mut self.files);
        self.class = None;
        self.inspected = false;
        self.menu.close();
        self.lap = self.lap.next();
        let lap = self.lap;
        self.result = None;
        self.portal.cancel();
        if with_code {
            let mut names = std::mem::take(&mut files.names);
            if serial.is_some() {
                names.push(
                    crate::i18n::translate(crate::i18n::shown(&view.languages).language, "Text")
                        .to_owned(),
                );
            }
            let text = draft.as_ref().map(|d| d.text.clone());
            let (production, kept) = if let Some(held) = files.held.take() {
                let spare = held.spare();
                let (production, sent) = link.send_gathered(destinations, true, held, draft);
                drop(sent);
                let kept = spare.map(|held| {
                    let mut files = Files::default();
                    files.gather(held);
                    (files, text)
                });
                (production, kept)
            } else {
                let production = link.code_paths(files.paths.files().to_vec(), draft);
                files.names = view::names_listed(files.paths.files(), &[]);
                (Some(production), Some((files, text)))
            };
            let Some(production) = production else {
                self.handing_text = None;
                self.notice = Some(SendNotice::Message(NO_CODE));
                return false;
            };
            self.code = Some(Code {
                names,
                includes_text: serial.is_some(),
                kept,
                ..Code::default()
            });
            link.executor().spawn(async move {
                let ready = production.ready.await.unwrap_or(Err(NO_CODE));
                let generation = ready
                    .as_ref()
                    .ok()
                    .and_then(Option::as_ref)
                    .map(|code| code.generation);
                post(Answer::Ready(lap, ready));
                if let Some(generation) = generation {
                    post(Answer::Finished(
                        lap,
                        generation,
                        production.finished.await.ok(),
                    ));
                }
            });
        } else {
            self.handed = self.handed.saturating_add(count);
            let answer = if let Some(held) = files.held.take() {
                link.send_gathered(destinations, false, held, draft).1
            } else {
                link.send_paths(destinations, files.paths.files().to_vec(), draft)
            };
            link.executor().spawn(async move {
                post(Answer::Sent(count, serial, answer.await.ok()));
            });
        }
        true
    }

    pub(super) fn near(&mut self, view: &View) {
        let waiting = !self.files.names.is_empty() && self.draft(view).is_none();
        let before = self
            .near_before
            .get_or_insert_with(|| view.strangers_near());
        *before = view.near_before_kept(before, waiting);
        if !waiting || self.bridge.link.as_ref().is_none_or(Link::read_only) {
            return;
        }
        let offered = if let Some(peer) =
            view.brought_near(&self.chosen, before, self.files.names.len())
        {
            (
                FileDestination::Nearby {
                    peer: peer.id.clone(),
                },
                "Offered to the device that was brought near. Each file is that person's to accept.",
            )
        } else if let Some(peer) = view.receiving_near(&self.chosen, true) {
            (
                FileDestination::Peer {
                    peer: PeerId(peer.id.clone()),
                },
                "Sent to the device held near with Receive open. Each file is that person's to accept.",
            )
        } else {
            return;
        };
        if self.hand_over(view, vec![offered.0], false) {
            self.notice = Some(SendNotice::Message(offered.1));
            self.near_before = Some(view.strangers_near());
        }
    }
}

enum Clipboard {
    Files(intake::Intake),
    Text(TransferText),
    Empty,
    Error(&'static str),
}

/// Only an explicit file list is a path source. Text which happens to look like a path is text.
fn clipboard(files: Vec<PathBuf>, text: impl FnOnce() -> Option<String>) -> Clipboard {
    if !files.is_empty() {
        return Clipboard::Files(intake::accept(files));
    }
    match text() {
        Some(text) => TransferText::try_from(text).map_or_else(Clipboard::Error, Clipboard::Text),
        None => Clipboard::Empty,
    }
}
