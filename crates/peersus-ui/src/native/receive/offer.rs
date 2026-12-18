//! One answerable queue over every page and in the desktop panel. Selection
//! belongs to transfer ids; arrival order and the list's height may both change.
use super::super::shell::ink;
use super::{Act, Action, Cx, Frame, Platform, Replies, View, Wish, answer, view};
use crate::i18n;
use crate::native::scrollbar::Viewport;
use peersus_core::{bindings::AppAction, model::Command};
use std::{
    collections::BTreeSet,
    time::{Duration, Instant, SystemTime},
};
use xen::{Align, Description, Element, Event, Rect, Role};

const BUTTON: f32 = 38.;
const ROW: f32 = 46.;

pub(super) fn now() -> Duration {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Button {
    View,
    Accept,
    Cancel,
    Toggle(usize),
    Scroll,
    Summary,
}

#[derive(Default)]
struct Row {
    name: String,
    size: String,
    wrapped: Option<String>,
    size_width: f32,
    top: f32,
    height: f32,
}

impl Row {
    fn label(&self) -> &str {
        self.wrapped.as_deref().unwrap_or(&self.name)
    }

    /// A long path must be readable all the way to its final component.
    /// The countdown does not change a line break or a row's position.
    fn measure(&mut self, frame: &Frame<'_>, width: f32, top: f32) {
        self.top = top;
        self.size_width = frame.width(&self.size, 12., false).min(width / 3.) + 4.;
        let name_width = (width - self.size_width - 64.).max(1.);
        let face = &frame.faces.regular;
        self.wrapped = match face.wrap(&self.name, 14. * frame.scene.text_scale, name_width) {
            std::borrow::Cow::Borrowed(_) => None,
            std::borrow::Cow::Owned(words) => Some(words),
        };
        self.height = (face
            .label(self.label(), 14., 0)
            .measure_in(frame.scene)
            .height
            + 8.)
            .max(ROW);
    }
}

/// The owner's deadline is absolute. Anchor it to the scene clock so every
/// redraw within one second reads the same number, including a virtual host.
struct Countdown {
    start: Instant,
    wall: Duration,
    displayed: Option<(u64, i18n::Language)>,
    words: String,
}

impl Countdown {
    fn paint(&mut self, frame: &mut Frame<'_>, rect: Rect, end: u64) {
        let elapsed = self
            .wall
            .saturating_add(frame.scene.now().saturating_duration_since(self.start));
        let Some(left) = view::time_left(Some(end), elapsed.as_secs()) else {
            return;
        };
        let reading = (left, frame.language);
        if self.displayed != Some(reading) {
            self.displayed = Some(reading);
            self.words = i18n::format(
                frame.language,
                "ENDS IN {time}",
                &[("time", &view::clock_words(left))],
            );
        }
        if left > 0 {
            frame.scene.request_frame_in(
                Duration::from_secs(1) - Duration::from_nanos(u64::from(elapsed.subsec_nanos())),
            );
        }
        let colour = if left <= 10 {
            frame.palette.bad
        } else {
            frame.palette.muted
        };
        frame.line(rect, &self.words, 12., colour, false, Align::Start);
    }
}

enum Answer {
    Notice(&'static str),
    Finished(Result<(), String>),
}

#[derive(Default)]
pub(super) struct Offer {
    current: Option<view::Offered>,
    revision: u64,
    listing: bool,
    unticked: BTreeSet<String>,
    scroll: Viewport,
    summary: Viewport,
    language: Option<i18n::Language>,
    rows: Vec<Row>,
    measured_at: Option<(f32, f32)>,
    title: String,
    queue: Option<String>,
    toggle: &'static str,
    countdown: Option<Countdown>,
    answer: Replies<Answer>,
    pending: bool,
    pub(super) said: Option<String>,
}

impl Offer {
    pub(super) fn accepted(&self, after: &[view::Progress]) -> bool {
        self.current
            .as_ref()
            .is_some_and(|before| view::accepted_between(&before.files, after))
    }

    pub(super) fn refresh(&mut self, offered: Option<view::Offered>, view: &View) {
        let language = i18n::shown(&view.languages).language;
        if self.current == offered && self.language == Some(language) {
            return;
        }
        self.language = Some(language);
        if self.current.as_ref().map(|o| &o.files) != offered.as_ref().map(|o| &o.files) {
            self.revision = self.revision.wrapping_add(1);
        }
        let previous = std::mem::replace(&mut self.current, offered);
        let Some(shown) = &self.current else {
            self.listing = false;
            self.unticked.clear();
            self.scroll = Viewport::default();
            self.summary = Viewport::default();
            self.rows.clear();
            self.said = None;
            self.countdown = None;
            return;
        };
        if previous
            .as_ref()
            .is_none_or(|old| old.offer.id != shown.offer.id)
        {
            self.said = None;
            self.summary = Viewport::default();
            self.countdown = None;
        }
        self.unticked
            .retain(|id| shown.files.iter().any(|file| file.id == *id));
        self.title = view::offer_words_in(language, &shown.offer);
        self.queue = view::offer_queue_words_in(language, shown);
        self.toggle = if shown.files.iter().all(|file| file.item.is_file()) {
            "View files"
        } else {
            "View items"
        };
        self.rows.clear();
        self.measured_at = None;
        for file in &shown.files {
            let mut name = String::new();
            if file.item.is_file() {
                for folder in &file.folders {
                    name.push_str(folder);
                    name.push('/');
                }
            }
            name.push_str(file.name_in(language));
            self.rows.push(Row {
                name,
                size: view::size_in_words(file.bytes),
                ..Row::default()
            });
        }
    }

    fn request(&mut self, ids: &[String], cx: &Cx<'_>, platform: Option<&Platform>) -> bool {
        if self.pending || ids.is_empty() {
            return false;
        }
        self.said = None;
        self.pending = true;
        let receive = self.answer.start(cx.redraw);
        let note = receive.clone();
        answer(
            cx,
            platform,
            ids,
            Some(Box::new(move |message| note(Answer::Notice(message)))),
            move |result| receive(Answer::Finished(result)),
        );
        true
    }

    pub(super) fn settled(
        &mut self,
        cx: &Cx<'_>,
        platform: Option<&Platform>,
        wishes: &mut Vec<Wish>,
    ) -> bool {
        let mut changed = false;
        while let Some(answer) = self.answer.take() {
            changed = true;
            match answer {
                Answer::Notice(message) => wishes.push(Wish::Notice(message.to_owned())),
                Answer::Finished(result) => {
                    self.pending = false;
                    if let Err(message) = result {
                        if self.current.is_some() {
                            self.said = Some(message)
                        } else {
                            wishes.push(Wish::Notice(message));
                        }
                    }
                }
            }
        }
        if self.current.is_some()
            && let Some(buttons) = platform.and_then(|p| p.offer_buttons.as_ref())
        {
            if (buttons.take_view)() {
                self.listing = true;
                changed = true;
            }
            if !self.pending {
                let requested = (buttons.take_accepts)();
                if !requested.is_empty() {
                    changed |= self.request(&requested, cx, platform);
                }
            }
        }
        changed
    }

    /// A bound Accept answers the entire waiting queue, not just the visible
    /// rows. The offer's own button respects the person's selection.
    pub(super) fn bound(
        &mut self,
        action: AppAction,
        cx: &Cx<'_>,
        platform: Option<&Platform>,
    ) -> bool {
        match action {
            AppAction::AcceptOffer => self.accept(cx, platform, true),
            AppAction::DeclineOffer => self.decline(cx),
            _ => false,
        }
    }

    fn accept(&mut self, cx: &Cx<'_>, platform: Option<&Platform>, all: bool) -> bool {
        let Some(offered) = &self.current else {
            return false;
        };
        let ids: Vec<_> = if offered.files.len() <= 1 {
            vec![offered.offer.id.clone()]
        } else {
            offered
                .files
                .iter()
                .filter(|file| all || !self.unticked.contains(&file.id))
                .map(|file| file.id.clone())
                .collect()
        };
        self.request(&ids, cx, platform)
    }

    fn decline(&self, cx: &Cx<'_>) -> bool {
        let Some(offered) = &self.current else {
            return false;
        };
        if offered.files.is_empty() {
            cx.ask(Command::CancelTransfer {
                transfer: offered.offer.id.clone(),
            });
        }
        for file in &offered.files {
            cx.ask(Command::CancelTransfer {
                transfer: file.id.clone(),
            });
        }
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
        if revision != self.revision {
            return false;
        }
        let Some(offered) = &self.current else {
            return false;
        };
        match (button, event) {
            (Button::Summary, event) => self.summary.input(event),
            (Button::Scroll, event) => self.scroll.input(event),
            (Button::Toggle(index), Event::Press) if self.listing => {
                let Some(file) = offered.files.get(index) else {
                    return false;
                };
                if !self.unticked.remove(&file.id) {
                    self.unticked.insert(file.id.clone());
                }
                true
            }
            (Button::View, Event::Press) if offered.files.len() > 1 => {
                self.listing = !self.listing;
                true
            }
            (Button::Cancel, Event::Press) => self.decline(cx),
            (Button::Accept, Event::Press) => self.accept(cx, platform, false),
            _ => false,
        }
    }
}

/// The controls stay outside the scrolling portion. A translated middle
/// button may need a line of its own on a phone.
#[derive(Default)]
pub(in crate::native) struct Layout {
    pub(in crate::native) height: f32,
    padding: f32,
    gap: f32,
    details: f32,
    heading: f32,
    name: f32,
    queue: f32,
    stacked: bool,
    buttons: f32,
    listing: bool,
    rows: f32,
}

impl Frame<'_> {
    pub(super) fn offer_layout(&self, offer: &Offer, width: f32, limit: f32) -> Layout {
        let Some(shown) = &offer.current else {
            return Layout::default();
        };
        let (padding, gap) = if self.form.header_hides_on_scroll() {
            (16., 10.)
        } else {
            (14., 8.)
        };
        let w = (width - 2. * padding).max(0.);
        let several = shown.files.len() > 1;
        let listing = several && offer.listing;
        let stacked = several
            && self.button_width(self.tr("Cancel")).max(82.)
                + self.button_width(self.tr(offer.toggle))
                + (self.button_width(self.tr("Accept")) + 10.).max(92.)
                + gap * 2.
                > w;
        let buttons = if stacked { BUTTON * 2. + gap } else { BUTTON };
        // The name and sender belong to the decision. Let even a long one
        // be read in full, scrolling only the details if the space runs out.
        let line = |text: &str, size: f32, bold: bool| {
            let face = if bold {
                &self.faces.bold
            } else {
                &self.faces.regular
            };
            let words = face.wrap(text, size * self.scene.text_scale, w);
            face.label(&words, size, 0).measure_in(self.scene).height + 3.
        };
        let heading = line(&offer.title, 16., true);
        let name = if listing {
            0.
        } else {
            line(shown.offer.name_in(self.language), 14., false)
        };
        let queue = offer
            .queue
            .as_deref()
            .map_or(0., |text| line(text, 12., false));
        let mut details = heading + name + queue;
        if shown.offer.expires_at.is_some() {
            details += 18.;
        }
        if let Some(message) = &offer.said {
            details += line(self.tr(message), 13., false) + 4.;
        }
        let fixed = 2. * padding + buttons + gap;
        let list = if listing {
            (shown.files.len() as f32 * ROW).min(ROW * 6.)
        } else {
            0.
        };
        let space = (limit - fixed).max(0.);
        let rows = list.min((space - details).max(if listing { ROW.min(space * 0.5) } else { 0. }));
        let height = (fixed + details + rows).min(limit);
        Layout {
            height,
            padding,
            gap,
            details,
            heading,
            name,
            queue,
            stacked,
            buttons,
            listing,
            rows,
        }
    }

    pub(super) fn offer_bar(
        &mut self,
        offer: &mut Offer,
        rect: Rect,
        layout: Layout,
        panel_radius: Option<f32>,
    ) {
        if rect.h <= 0. || offer.current.is_none() {
            return;
        }
        let (palette, language, form, bounds, faces, pictures) = (
            self.palette,
            self.language,
            self.form,
            self.bounds,
            self.faces,
            self.pictures,
        );
        self.scene.inert(rect, |_| {});
        #[cfg(target_os = "linux")]
        if panel_radius.is_some() {
            self.scene.hit(
                rect,
                Action::Receive(Act::Panel(super::panel::Button::Carry)),
            );
        }
        let radius = panel_radius.unwrap_or(0.);
        let name = self.tr("RECEIVE");
        self.scene
            .describe(Description::new(Role::Group, rect).name(name), |scene| {
                scene.quad(rect, radius, ink(palette.receive));
                scene.quad(
                    rect.inset(1., 1.),
                    (radius - 1.).max(0.),
                    ink(palette.surface),
                );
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
                frame.offer_contents(offer, rect.inset(layout.padding, layout.padding), layout);
            });
    }

    fn offer_contents(&mut self, offer: &mut Offer, body: Rect, layout: Layout) {
        let Some(shown) = &offer.current else { return };
        let revision = offer.revision;
        let action = |button| Action::Receive(Act::Offer(revision, button));
        let gap = layout.gap;
        let details = body.band(0., (body.h - layout.buttons - gap - layout.rows).max(0.));
        let mut summary = |frame: &mut Frame<'_>, area: Rect| {
            let mut y = 0.;
            let scale = frame.scene.text_scale;
            let title = frame.faces.bold.wrap(&offer.title, 16. * scale, area.w);
            frame.line(
                area.band(y, layout.heading),
                &title,
                16.,
                frame.palette.text,
                true,
                Align::Start,
            );
            y += layout.heading;
            if !layout.listing {
                let name = shown.offer.name_in(frame.language);
                let words = frame.faces.regular.wrap(name, 14. * scale, area.w);
                frame.line(
                    area.band(y, layout.name),
                    &words,
                    14.,
                    frame.palette.muted,
                    false,
                    Align::Start,
                );
                y += layout.name;
            }
            if let Some(queue) = &offer.queue {
                let queue = frame.faces.regular.wrap(queue, 12. * scale, area.w);
                frame.line(
                    area.band(y, layout.queue),
                    &queue,
                    12.,
                    frame.palette.muted,
                    false,
                    Align::Start,
                );
                y += layout.queue;
            }
            if let Some(end) = shown.offer.expires_at {
                offer
                    .countdown
                    .get_or_insert_with(|| Countdown {
                        start: frame.scene.now(),
                        wall: now(),
                        displayed: None,
                        words: String::new(),
                    })
                    .paint(frame, area.band(y, 18.), end);
                y += 18.;
            }
            if let Some(message) = &offer.said {
                let words = frame
                    .faces
                    .regular
                    .wrap(frame.tr(message), 13. * scale, area.w);
                frame.line(
                    area.band(y + 4., area.h - y - 4.),
                    &words,
                    13.,
                    frame.palette.bad,
                    false,
                    Align::Start,
                );
            }
        };
        let (palette, language, form, bounds, faces, pictures) = (
            self.palette,
            self.language,
            self.form,
            self.bounds,
            self.faces,
            self.pictures,
        );
        self.watch_scroll(details, action(Button::Summary));
        offer.summary.content(
            self.scene,
            details,
            layout.details,
            ROW,
            action(Button::Summary),
            |scene, area| {
                summary(
                    &mut Frame {
                        scene,
                        palette,
                        language,
                        form,
                        reduced: self.reduced,
                        bounds,
                        faces,
                        pictures,
                    },
                    area,
                );
            },
        );
        self.scrollbar(details, &mut offer.summary, action(Button::Summary));
        if layout.listing && layout.rows > 0. {
            let list = body.band(details.h, layout.rows);
            let metrics = (list.w, self.scene.text_scale);
            if offer.measured_at != Some(metrics) {
                let mut top = 0.;
                for data in &mut offer.rows {
                    data.measure(self, list.w, top);
                    top += data.height;
                }
                offer.measured_at = Some(metrics);
            }
            let height = offer.rows.last().map_or(0., |row| row.top + row.height);
            let mut theme = self.kit();
            theme.accent = ink(palette.receive);
            theme.accent_hover = ink(super::super::shell::mixed(
                palette.receive,
                palette.text,
                225.,
            ));
            theme.accent_pressed = ink(super::super::shell::mixed(
                palette.receive,
                palette.background,
                200.,
            ));
            theme.on_accent = ink(crate::glyph::ink_on(palette.receive));
            self.watch_scroll(list, action(Button::Scroll));
            self.scene.describe(
                Description::new(Role::List, list)
                    .target(action(Button::Scroll))
                    .name(self.tr(offer.toggle)),
                |scene| {
                    offer.scroll.content(
                        scene,
                        list,
                        height,
                        ROW,
                        action(Button::Scroll),
                        |scene, content| {
                            let first = offer
                                .rows
                                .partition_point(|row| row.top + row.height <= list.y - content.y);
                            for (index, data) in offer.rows.iter().enumerate().skip(first) {
                                let row = content.band(data.top, data.height);
                                if row.y >= list.y + list.h {
                                    break;
                                }
                                let Some(file) = shown.files.get(index) else {
                                    break;
                                };
                                let on = !offer.unticked.contains(&file.id);
                                let toggle = action(Button::Toggle(index));
                                scene.hit(row, toggle);
                                xen_kit::Switch::new(toggle, on, &theme)
                                    .named(&data.name)
                                    .paint(scene, row.at(0., (row.h - 24.) / 2., 42., 24.));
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
                                let size = data.size_width;
                                let name = row.at(54., 0., row.w - size - 64., row.h);
                                frame.line(
                                    name,
                                    data.label(),
                                    14.,
                                    palette.text,
                                    false,
                                    Align::Start,
                                );
                                frame.line(
                                    row.at(row.w - size, 0., size, row.h),
                                    &data.size,
                                    12.,
                                    palette.muted,
                                    false,
                                    Align::End,
                                );
                            }
                        },
                    );
                },
            );
            self.scrollbar(list, &mut offer.scroll, action(Button::Scroll));
        }
        let mut buttons = body.band(body.h - layout.buttons, layout.buttons);
        let several = shown.files.len() > 1;
        if layout.stacked {
            self.button(
                buttons.band(0., BUTTON),
                self.tr(offer.toggle),
                action(Button::View),
                true,
            );
            buttons = buttons.band(BUTTON + gap, BUTTON);
        }
        let cancel = self.tr("Cancel");
        let accept = self.tr("Accept");
        let w_cancel = self
            .button_width(cancel)
            .max(82.)
            .min((buttons.w - gap) / 2.);
        let w_accept = (self.button_width(accept) + 10.)
            .max(92.)
            .min((buttons.w - gap) / 2.);
        self.button(
            buttons.at(0., 0., w_cancel, BUTTON),
            cancel,
            action(Button::Cancel),
            true,
        );
        if several && !layout.stacked {
            let title = self.tr(offer.toggle);
            let w = self
                .button_width(title)
                .min(buttons.w - w_cancel - w_accept - 2. * gap);
            self.button(
                buttons.at(w_cancel + gap, 0., w, BUTTON),
                title,
                action(Button::View),
                true,
            );
        }
        let target = action(Button::Accept);
        let enabled = !offer.pending && (!several || offer.unticked.len() < shown.files.len());
        self.answer_button(
            buttons.at(buttons.w - w_accept, 0., w_accept, BUTTON),
            accept,
            target,
            enabled,
        );
    }

    pub(super) fn answer_button(&mut self, place: Rect, text: &str, action: Action, enabled: bool) {
        let theme = self.kit();
        let label = theme
            .strong_label(
                text,
                if enabled {
                    theme.on_accent
                } else {
                    theme.muted
                },
            )
            .align(Align::Center);
        xen_kit::Button::new(action, label, &theme)
            .named(text)
            .primary()
            .enabled(enabled)
            .paint(self.scene, place);
    }
}
