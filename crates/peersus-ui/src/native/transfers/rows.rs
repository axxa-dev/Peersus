//! What is going on under the circle on Send and Receive. Hiding these rows is local to that circle;
//! only Clear on the full Transfers page can take anything out of the owner's record.
use super::super::{
    Action,
    flow::{BUTTON, Flow},
    icons, receive,
    room::Cx,
    shell::{Frame, Rgb, ink},
};
use crate::native::scrollbar::Viewport;
use crate::{
    i18n, link,
    view::{self, BatchRow, HeaderAction, Phase, Progress, View},
};
use peersus_core::model::Command;
use std::{
    cell::RefCell,
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant, SystemTime},
};
use xen::{Align, Description, Element, Event, Rect, Role, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HereAct {
    Header(HeaderAction),
    Scroll,
    Row(u64, RowAct),
}

/// A slot is stable while the record moves, even if an earlier transfer is cleared between
/// pointer down and release. A missing or ambiguous identity must never activate a neighbour.
pub(super) fn slot(id: &str) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hash = DefaultHasher::new();
    id.hash(&mut hash);
    hash.finish()
}

/// What a press on the row of `item` does and the name a screen reader says for it ("Open: report.pdf"), if it does
/// anything on this device.
pub(super) fn press_name(
    frame: &Frame<'_>,
    item: &Progress,
) -> Option<(view::HistoryAction, String)> {
    let file = item.history_action(view::SHOWS_FOLDERS, view::OPENS_FILES)?;
    Some((
        file,
        format!(
            "{}: {}",
            frame.tr(file.label()),
            item.name_in(frame.language)
        ),
    ))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RowAct {
    Cancel,
    Pause,
    Continue,
    Accept,
    File(view::HistoryAction),
    OpenText,
    Copy,
}

impl RowAct {
    fn command(self, item: &Progress, resume: bool) -> Option<Command> {
        let id = || item.id.clone();
        Some(match self {
            Self::Cancel if item.stoppable() => Command::CancelTransfer { transfer: id() },
            Self::Pause if item.pausable(resume) => Command::PauseTransfer { transfer: id() },
            Self::Continue if item.resumable() => Command::ResumeTransfer { transfer: id() },
            // Each is asked only where the owner would serve it; the primary press of a row is the first of the two
            // (`Progress::history_action`), and its secondary press may ask for the folder beside an openable file.
            Self::File(view::HistoryAction::OpenFile) if item.file_openable(view::OPENS_FILES) => {
                Command::OpenReceivedFile { transfer: id() }
            }
            Self::File(view::HistoryAction::ShowFolder)
                if item.folder_showable(view::SHOWS_FOLDERS) =>
            {
                Command::ShowTransferFolder { transfer: id() }
            }
            _ => return None,
        })
    }
}

/// The counter is live, but its words change only on the next second. A moving card on screen
/// asks for that frame; neither an idle window nor a history row needs a clock task.
#[derive(Default)]
struct Movement {
    origin: Option<(Instant, Duration)>,
    at: Option<(u64, i18n::Language)>,
    lines: HashMap<String, String>,
}

impl Movement {
    fn line(&mut self, frame: &mut Frame<'_>, item: &Progress) -> Option<&str> {
        let now = frame.scene.now();
        let (start, wall) = *self.origin.get_or_insert_with(|| {
            (
                now,
                SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .unwrap_or_default(),
            )
        });
        let elapsed = wall.saturating_add(now.saturating_duration_since(start));
        let second = elapsed.as_secs();
        let at = Some((second, frame.language));
        if self.at != at {
            self.lines.clear();
            self.at = at;
        }
        if !self.lines.contains_key(&item.id) {
            let line = item.movement_words_in(frame.language, second)?;
            self.lines.insert(item.id.clone(), line);
        }
        frame.scene.request_frame_in(
            Duration::from_secs(1) - Duration::from_nanos(u64::from(elapsed.subsec_nanos())),
        );
        self.lines.get(&item.id).map(String::as_str)
    }
}

/// An answer belongs to the identity that was pressed. A new press replaces its slot; an
/// earlier answer arriving late cannot cover the one from the most recent request.
#[derive(Default)]
enum Answer {
    #[default]
    Quiet,
    Notice(&'static str),
    Said(&'static str),
    Failed(String),
}

#[derive(Default)]
pub(super) struct Rows {
    movement: RefCell<Movement>,
    platform: Option<link::Platform>,
    answers: HashMap<String, Arc<Mutex<Answer>>>,
}

impl Rows {
    pub(super) fn platform(&mut self, platform: &link::Platform) {
        self.platform = Some(platform.clone());
    }

    pub(super) fn retain(&mut self, items: &[Progress]) {
        self.answers
            .retain(|id, _| items.iter().any(|item| item.id == *id));
    }

    pub(super) fn note(&self, frame: &mut Frame<'_>, flow: &mut Flow, id: &str) {
        let Some(answer) = self.answers.get(id) else {
            return;
        };
        let answer = answer.lock().unwrap_or_else(PoisonError::into_inner);
        let (words, colour) = match &*answer {
            Answer::Quiet => return,
            Answer::Said(key) => (frame.tr(key), frame.palette.good),
            Answer::Notice(key) => (frame.tr(key), frame.palette.muted),
            Answer::Failed(key) => (frame.tr(key), frame.palette.bad),
        };
        flow.gap(6.);
        frame.words(flow, words, 13., colour, false);
    }

    fn answering(
        &mut self,
        cx: &Cx<'_>,
        id: &str,
    ) -> impl Fn(Answer) + Clone + Send + Sync + 'static {
        let slot = Arc::new(Mutex::new(Answer::Quiet));
        self.answers.insert(id.to_owned(), slot.clone());
        let redraw = cx.redraw.cloned();
        move |answer| {
            *slot.lock().unwrap_or_else(PoisonError::into_inner) = answer;
            if let Some(redraw) = &redraw {
                redraw.request();
            }
        }
    }

    /// The secondary press of a row whose file arrived: its folder, where this device shows folders.
    pub(super) fn show_folder(&mut self, index: u64, cx: &Cx<'_>) -> bool {
        self.press(index, RowAct::File(view::HistoryAction::ShowFolder), cx)
    }

    pub(super) fn press(&mut self, index: u64, act: RowAct, cx: &Cx<'_>) -> bool {
        let Some(view) = cx.view else { return false };
        let mut matches = view.transfers.iter().filter(|item| slot(&item.id) == index);
        let Some(item) = matches.next() else {
            return false;
        };
        if matches.next().is_some() {
            return false;
        }
        if let Some(command) = act.command(item, view.settings.resume_transfers) {
            cx.ask(command);
            return true;
        }
        self.retain(&view.transfers);
        match act {
            RowAct::Accept if item.acceptable() => {
                let done = self.answering(cx, &item.id);
                let transient = done.clone();
                receive::answer(
                    cx,
                    self.platform.as_ref(),
                    std::slice::from_ref(&item.id),
                    Some(Box::new(move |key| transient(Answer::Notice(key)))),
                    move |result| {
                        if let Err(reason) = result {
                            done(Answer::Failed(reason));
                        }
                    },
                );
            }
            RowAct::OpenText | RowAct::Copy => {
                let Some(received) = item.received_text() else {
                    return false;
                };
                let (primary, secondary) = view::text_actions(received.text.as_str());
                let Some(action) = std::iter::once(primary).chain(secondary).find(|action| {
                    matches!(
                        (act, action),
                        (RowAct::OpenText, view::TextAction::Open(_))
                            | (RowAct::Copy, view::TextAction::Copy)
                    )
                }) else {
                    return false;
                };
                let done = self.answering(cx, &item.id);
                receive::text_action(
                    cx,
                    self.platform.as_ref(),
                    &received.text,
                    action,
                    move |result| {
                        done(match result {
                            Ok(None) => Answer::Quiet,
                            Ok(Some(words)) => Answer::Said(words),
                            Err(words) => Answer::Failed(words.to_owned()),
                        });
                    },
                );
            }
            _ => return false,
        }
        true
    }
}

/// This is the batch the person actually saw, not whatever transfers have arrived since the press.
#[derive(Default)]
struct Shown {
    items: Vec<Progress>,
    rows: Vec<BatchRow>,
}

#[derive(Default)]
pub(crate) struct Here {
    folded: bool,
    put_away: Vec<String>,
    shown: RefCell<Shown>,
    scroll: RefCell<Viewport>,
    rows: Rows,
}

impl Here {
    /// Prepared items below this batch fold away with its transfer rows.
    pub(crate) fn folded(&self) -> bool {
        self.folded
    }

    pub(crate) fn platform(&mut self, platform: &link::Platform) {
        self.rows.platform(platform);
    }

    pub(crate) fn event(&mut self, act: HereAct, event: Event, cx: &mut Cx<'_>) -> bool {
        match (act, event) {
            (HereAct::Scroll, event) => self.scroll.get_mut().input(event),
            (HereAct::Row(index, act), Event::Press) => self.rows.press(index, act, cx),
            (
                HereAct::Row(index, RowAct::File(_)),
                Event::Secondary { .. } | Event::Hold { .. },
            ) => self.rows.show_folder(index, cx),
            (HereAct::Header(action), Event::Press) => {
                let shown = self.shown.get_mut();
                if view::header_action(&shown.items, &self.put_away, self.folded) != Some(action) {
                    return false;
                }
                match action {
                    HeaderAction::Minimize => self.folded = true,
                    HeaderAction::Expand => self.folded = false,
                    HeaderAction::Hide => {
                        self.put_away.extend(view::put_away_now(&shown.items));
                        self.put_away.sort_unstable();
                        self.put_away.dedup();
                        shown.items.clear();
                        shown.rows.clear();
                        *self.scroll.get_mut() = Viewport::default();
                    }
                }
                true
            }
            _ => false,
        }
    }
}

impl Frame<'_> {
    /// A page supplies its batch and wraps each target in its own action. There is no cross-page
    /// selection or scroll position, even when both pages show the same transfer.
    pub(crate) fn transfers_here(
        &mut self,
        view: &View,
        flow: &mut Flow,
        here: &Here,
        items: &[Progress],
        target: impl Fn(HereAct) -> Action,
    ) {
        let Some(header) = view::header_action(items, &here.put_away, here.folded) else {
            return;
        };
        let mut shown = here.shown.borrow_mut();
        if shown.items != items {
            items.clone_into(&mut shown.items);
            let visible: Vec<_> = view::not_put_away(items, &here.put_away)
                .into_iter()
                .cloned()
                .collect();
            shown.rows = view::batch_rows(&visible);
        }
        let text = self.tr(match header {
            HeaderAction::Minimize => "Minimize",
            HeaderAction::Expand => "Expand",
            HeaderAction::Hide => "\u{2715}",
        });
        let bar = flow.take(BUTTON);
        if flow.draw {
            let action = target(HereAct::Header(header));
            if header == HeaderAction::Hide {
                let icon = xen::element(|scene: &mut xen::Scene<Action>, rect: Rect| {
                    icons::plain(scene, rect.inset(6., 6.), "close", self.palette.text);
                });
                xen_kit::Button::new(action, icon, &self.kit())
                    .named(text)
                    .paint(self.scene, bar.at(bar.w - BUTTON, 0., BUTTON, BUTTON));
            } else {
                let width = self.button_width(text).min(bar.w);
                self.button(bar.at(bar.w - width, 0., width, BUTTON), text, action, true);
            }
        }
        flow.gap(10.);
        if here.folded
            && let Some(line) = view::folded_line(items)
        {
            self.words(flow, &line, 14., self.palette.muted, false);
            return;
        }
        let list = |frame: &mut Frame<'_>, body: &mut Flow| {
            for (position, row) in shown.rows.iter().enumerate() {
                if position > 0 {
                    body.gap(10.);
                }
                match row {
                    BatchRow::Transfer(item) => {
                        frame.transfer_card(view, body, item, &here.rows, |at, act| {
                            target(HereAct::Row(at, act))
                        });
                    }
                    BatchRow::Device { name, state, .. } => {
                        let (words, tone) = view::device_state_words_in(frame.language, state);
                        frame.words(body, name, 14., frame.palette.text, true);
                        frame.words(body, &words, 12., frame.palette.of_tone(tone), false);
                    }
                }
            }
        };
        if let Some(height) = view::transfer_list_height(items.len()) {
            let rect = flow.take(height);
            if flow.draw {
                self.scrolled_by(
                    crate::native::flow::PageArea::pinned(rect),
                    (0., 0.),
                    &mut here.scroll.borrow_mut(),
                    target(HereAct::Scroll),
                    list,
                );
            }
        } else {
            list(self, flow);
        }
    }

    pub(super) fn transfer_status(&self, item: &Progress) -> (String, Rgb) {
        let palette = self.palette;
        let (state, colour) = match &item.phase {
            Phase::Waiting => (self.tr("WAITING FOR APPROVAL").to_owned(), palette.muted),
            Phase::Moving => (format!("{}%", item.percent), palette.send),
            Phase::Done => (self.tr("DONE").to_owned(), palette.good),
            Phase::Cancelled => (self.tr("CANCELLED").to_owned(), palette.muted),
            Phase::Failed(reason) => (
                i18n::format(
                    self.language,
                    "FAILED · {reason}",
                    &[("reason", self.tr(reason))],
                ),
                palette.bad,
            ),
            Phase::Interrupted => (self.tr("WAITING TO CONTINUE").to_owned(), palette.muted),
            Phase::Paused => (self.tr("PAUSED").to_owned(), palette.muted),
        };
        let direction = self.tr(if item.incoming {
            "INCOMING"
        } else {
            "OUTGOING"
        });
        (format!("{direction} · {state}"), colour)
    }

    pub(super) fn transfer_card(
        &mut self,
        view: &View,
        flow: &mut Flow,
        item: &Progress,
        rows: &Rows,
        action: impl Fn(u64, RowAct) -> Action,
    ) {
        // The card of a file that arrived is the control that opens it. There is no button for it.
        let named = press_name(self, item);
        let press = named
            .as_ref()
            .map(|(file, name)| (action(slot(&item.id), RowAct::File(*file)), name.as_str()));
        self.pressable_card(flow, press, |frame, body| {
            let palette = frame.palette;
            let title = body.take(23.);
            let name = item.name_in(frame.language);
            if body.draw {
                let done = item.phase == Phase::Done;
                if done {
                    icons::plain(
                        frame.scene,
                        title.at(0., 1., 20., 20.),
                        "sent",
                        palette.good,
                    );
                }
                let inset = if done { 24. } else { 0. };
                let title = title.at(inset, 0., (title.w - inset).max(0.), title.h);
                let shown = frame.faces.bold.clamp(name, 16., title.w, 1);
                frame.line(title, &shown, 16., palette.text, true, Align::Start);
            }
            body.gap(5.);
            let (words, colour) = frame.transfer_status(item);
            frame.words(body, &words, 12., colour, false);
            body.gap(8.);
            let track = body.take(5.);
            if body.draw {
                let colour = match item.phase {
                    Phase::Done => palette.good,
                    Phase::Failed(_) => palette.bad,
                    _ if item.incoming => palette.receive,
                    _ => palette.send,
                };
                let value = f32::from(item.percent.min(100));
                frame.scene.describe(
                    Description::new(Role::Group, track)
                        .name(name)
                        .value(Value::Number {
                            value,
                            min: 0.,
                            max: 100.,
                        }),
                    |scene| {
                        scene.quad(track, 2.5, ink(palette.raised));
                        if value > 0. {
                            scene.quad(
                                track.at(0., 0., track.w * value / 100., track.h),
                                2.5,
                                ink(colour),
                            );
                        }
                    },
                );
            }
            if item.timing.is_some() && item.phase == Phase::Moving {
                body.gap(6.);
                let line = body.take(18.);
                if body.draw
                    && let Some(words) = rows.movement.borrow_mut().line(frame, item)
                {
                    frame.cut_line(line, words, 12., palette.muted);
                }
            }
            if !item.stoppable() {
                return;
            }
            body.gap(10.);
            let bar = body.take(BUTTON);
            rows.note(frame, body, &item.id);
            if !body.draw {
                return;
            }
            let at = slot(&item.id);
            let mut x = bar.x;
            for (label, act, offered) in [
                ("Cancel", RowAct::Cancel, item.stoppable()),
                (
                    "Pause",
                    RowAct::Pause,
                    item.pausable(view.settings.resume_transfers),
                ),
                ("Continue", RowAct::Continue, item.resumable()),
                ("Accept", RowAct::Accept, item.acceptable()),
            ] {
                if !offered {
                    continue;
                }
                let label = frame.tr(label);
                let width = frame.button_width(label).min((bar.x + bar.w - x).max(0.));
                frame.button(
                    Rect::new(x, bar.y, width, BUTTON),
                    label,
                    action(at, act),
                    true,
                );
                x += width + 10.;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_finished_batch_can_be_put_away_and_it_is_local_to_this_circle() {
        let mut view = View::of(&view::tests::empty_snapshot());
        let mut here = Here::default();
        let mut page = crate::Page::Receive;
        let mut window = None;
        let mut cx = Cx {
            view: Some(&view),
            link: None,
            page: &mut page,
            window: &mut window,
            redraw: None,
        };
        let press = |here: &mut Here, cx: &mut Cx<'_>, action| {
            here.event(HereAct::Header(action), Event::Press, cx)
        };
        let mut item = view::sample_offer(0).offer;
        item.id = "local".into();
        here.shown.get_mut().items.push(item.clone());
        assert!(!press(&mut here, &mut cx, HeaderAction::Hide));
        assert!(press(&mut here, &mut cx, HeaderAction::Minimize));
        assert!(here.folded);
        assert!(press(&mut here, &mut cx, HeaderAction::Expand));
        assert!(!here.folded);
        item.phase = Phase::Done;
        view.transfers.push(item.clone());
        here.shown.get_mut().items[0] = item;
        let mut cx = Cx {
            view: Some(&view),
            link: None,
            page: &mut page,
            window: &mut window,
            redraw: None,
        };
        assert!(press(&mut here, &mut cx, HeaderAction::Hide));
        assert!(view::not_put_away(&view.transfers, &here.put_away).is_empty());
        assert_eq!(
            view::not_put_away(&view.transfers, &Here::default().put_away),
            [&view.transfers[0]]
        );
    }
}
