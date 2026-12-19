//! One received text at a time. Opening, copying and dismissing are distinct
//! actions; drawing a link is never permission to visit it or read a clipboard.
use super::super::shell::ink;
use super::{Act, Action, Cx, Frame, Platform, Replies, View, text_action, view};
use crate::i18n;
use crate::native::scrollbar::Viewport;
use peersus_core::model::{Command, TransferText};
use xen::{Description, Element, Event, Key, Rect, Role};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Button {
    Scroll,
    Open,
    Copy,
    Close,
}

type ResultLine = Result<Option<&'static str>, &'static str>;

struct Arrival {
    id: String,
    text: TransferText,
    primary: view::TextAction,
    secondary: Option<view::TextAction>,
    scroll: Viewport,
    wrap_width: f32,
    wrapped: Option<String>,
    starts: Vec<usize>,
    replies: Replies<ResultLine>,
    said: Option<(&'static str, bool)>,
}

#[derive(Default)]
pub(super) struct Receipt {
    arrival: Option<Arrival>,
    title: String,
    revision: u64,
    language: Option<i18n::Language>,
}

impl Receipt {
    pub(super) fn open(&self) -> bool {
        self.arrival.is_some()
    }

    pub(super) fn clear(&mut self) {
        // Keep the revision: a later arrival must not inherit a stale press.
        self.arrival = None;
        self.title.clear();
    }

    pub(super) fn refresh(&mut self, view: &View) {
        let language = i18n::shown(&view.languages).language;
        let Some(row) = view::text_on_arrival(&view.transfers) else {
            self.clear();
            return;
        };
        if let Some(shown) = &mut self.arrival
            && row.id == shown.id
        {
            if self.language != Some(language) {
                self.language = Some(language);
                self.title = view::text_sender_in(language, row.from.as_deref());
            }
            return;
        }
        let Some(received) = row.received_text() else {
            return;
        };
        self.revision = self.revision.wrapping_add(1);
        self.language = Some(language);
        let (primary, secondary) = view::text_actions(received.text.as_str());
        self.title = view::text_sender_in(language, row.from.as_deref());
        self.arrival = Some(Arrival {
            id: row.id.clone(),
            text: received.text.clone(),
            primary,
            secondary,
            scroll: Viewport::default(),
            wrap_width: -1.,
            wrapped: None,
            starts: Vec::new(),
            replies: Replies::default(),
            said: None,
        });
    }

    pub(super) fn settled(&mut self) -> bool {
        let Some(arrival) = &mut self.arrival else {
            return false;
        };
        let Some(result) = arrival.replies.take() else {
            return false;
        };
        arrival.said = match result {
            Ok(message) => message.map(|line| (line, true)),
            Err(reason) => Some((reason, false)),
        };
        true
    }

    pub(super) fn close(&mut self, cx: &Cx<'_>) -> bool {
        let Some(arrival) = &self.arrival else {
            return false;
        };
        cx.ask(Command::DismissReceivedText {
            transfer: arrival.id.clone(),
        });
        true
    }

    pub(super) fn event(
        &mut self,
        revision: u64,
        button: Button,
        event: Event,
        cx: &Cx<'_>,
        platform: Option<&Platform>,
    ) -> bool {
        if self.revision != revision {
            return false;
        }
        let Some(arrival) = &mut self.arrival else {
            return false;
        };
        match (button, event) {
            (Button::Scroll, event) => arrival.scroll.input(event),
            (Button::Close, Event::Press) => self.close(cx),
            (Button::Open | Button::Copy, Event::Press) => {
                let act = std::iter::once(&arrival.primary)
                    .chain(arrival.secondary.as_ref())
                    .find(|act| button_for(act) == button);
                let Some(act) = act else { return false };
                arrival.said = None;
                text_action(
                    cx,
                    platform,
                    &arrival.text,
                    act.clone(),
                    arrival.replies.start(cx.redraw),
                );
                true
            }
            _ => false,
        }
    }
}

fn button_for(action: &view::TextAction) -> Button {
    match action {
        view::TextAction::Open(_) => Button::Open,
        view::TextAction::Copy => Button::Copy,
    }
}

impl Frame<'_> {
    pub(super) fn arrival(&mut self, receipt: &mut Receipt) {
        let Some(arrival) = &mut receipt.arrival else {
            return;
        };
        let rev = receipt.revision;
        let compact = self.form == view::Form::Compact;
        let inset = if compact { 10. } else { 18. };
        let room = self.bounds.inset(inset, inset);
        let width = room.w.min(if compact { 520. } else { 680. });
        let height = (room.h * if compact { 0.80 } else { 0.88 }).min(560.);
        let top = if compact {
            room.h - height
        } else {
            (room.h - height) / 2.
        };
        let panel = room.at((room.w - width) / 2., top, width, height);
        let (palette, language, form, bounds, faces, pictures) = (
            self.palette,
            self.language,
            self.form,
            self.bounds,
            self.faces,
            self.pictures,
        );
        self.scene.modal(|scene| {
            scene.veil(bounds, 0., 0, 160. / 255.);
            scene.on_key(Key::Back, Action::Receive(Act::Text(rev, Button::Close)));
            let description = Description::new(Role::Dialog, panel).name(&receipt.title);
            scene.describe(description, |scene| {
                scene.quad(panel, 16., ink(palette.receive));
                scene.quad(panel.inset(2., 2.), 14., ink(palette.raised));
                let padding = if compact { 16. } else { 24. };
                let mut frame = Frame {
                    scene,
                    palette,
                    language,
                    form,
                    reduced: self.reduced,
                    bounds,
                    faces,
                    pictures,
                };
                frame.received_text(
                    panel.inset(padding, padding),
                    &receipt.title,
                    arrival,
                    rev,
                    compact,
                );
            });
        });
    }

    fn received_text(
        &mut self,
        area: Rect,
        sender: &str,
        arrival: &mut Arrival,
        revision: u64,
        compact: bool,
    ) {
        let action = |button| Action::Receive(Act::Text(revision, button));
        let title = self.faces.bold.clamp(sender, 22., area.w, 2);
        let heading = self.label(&title, 22., self.palette.text, true);
        let h = heading.measure_in(self.scene).height;
        heading.paint(self.scene, area.band(0., h));
        let mut bottom = area.h;
        if let Some((line, good)) = arrival.said {
            let words = self.faces.regular.wrap(self.tr(line), 13., area.w);
            let label = self.label(
                &words,
                13.,
                if good {
                    self.palette.good
                } else {
                    self.palette.bad
                },
                false,
            );
            let height = label.measure_in(self.scene).height;
            bottom -= height;
            label.paint(self.scene, area.band(bottom, height));
            bottom -= 6.;
        }
        let open = arrival.secondary.is_some();
        let commands = [
            (Button::Open, self.tr("Open")),
            (Button::Copy, self.tr("Copy")),
            (Button::Close, self.tr("Close")),
        ];
        let buttons = &commands[usize::from(!open)..];
        let total: f32 = buttons
            .iter()
            .map(|(_, text)| self.button_width(text).max(86.) + 8.)
            .sum::<f32>()
            - 8.;
        let stack = compact || total > area.w;
        let height = if stack {
            buttons.len() as f32 * 48. - 8.
        } else {
            40.
        };
        let buttons_top = bottom - height;
        let mut x = 0.;
        for (index, &(button, label)) in buttons.iter().enumerate() {
            let place = if stack {
                area.band(buttons_top + index as f32 * 48., 40.)
            } else {
                let width = self.button_width(label).max(86.);
                let rect = area.at(x, buttons_top, width, 40.);
                x += width + 8.;
                rect
            };
            if index == 0 {
                self.answer_button(place, label, action(button), true);
            } else {
                self.button(place, label, action(button), true);
            }
        }
        let body = area.band(h + 14., buttons_top - h - 28.);
        self.scene.quad(body, 10., ink(self.palette.surface));
        let room = body.inset(12., 12.);
        // A receipt can contain 64 KiB. Wrap it once per width, then hand
        // only visible lines to the scene and keep Copy tied to the original.
        let width = room.w / self.scene.text_scale;
        let face = &self.faces.regular;
        if width != arrival.wrap_width {
            arrival.wrap_width = width;
            // A tab is spacing, not a glyph. Expand only the display copy;
            // the clipboard and URL validator use the unmodified receipt.
            let raw = arrival.text.as_str();
            let expanded = raw.contains('\t').then(|| raw.replace('\t', "    "));
            arrival.wrapped = match face.wrap(expanded.as_deref().unwrap_or(raw), 16., width) {
                std::borrow::Cow::Owned(text) => Some(text),
                std::borrow::Cow::Borrowed(_) => expanded,
            };
            let words = arrival.wrapped.as_deref().unwrap_or(arrival.text.as_str());
            arrival.starts.clear();
            arrival.starts.push(0);
            arrival
                .starts
                .extend(words.match_indices('\n').map(|(at, _)| at + 1));
        }
        let words = arrival.wrapped.as_deref().unwrap_or(arrival.text.as_str());
        let height = face.label("M", 16., 0).measure_in(self.scene).height;
        let colour = ink(self.palette.text);
        let id = action(Button::Scroll);
        self.watch_scroll(room, id);
        self.scene.describe(
            Description::new(Role::Text, room)
                .target(id)
                .name(self.tr("Text")),
            |scene| {
                let starts = &arrival.starts;
                arrival.scroll.paint(
                    scene,
                    room,
                    starts.len(),
                    height,
                    id,
                    |scene, index, line| {
                        let end = starts.get(index + 1).copied().unwrap_or(words.len());
                        let value = words[starts[index]..end].trim_end_matches(['\r', '\n']);
                        face.label(value, 16., colour).paint(scene, line);
                    },
                );
            },
        );
        self.scrollbar(room, &mut arrival.scroll, id);
    }
}
