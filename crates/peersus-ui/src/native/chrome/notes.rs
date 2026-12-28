//! Messages expire by deadline. A posted notification belongs to the owner until answered.
use super::{Act, State, bar::Slot};
use crate::native::scrollbar::Viewport;
use crate::{
    i18n,
    native::{
        Action, App,
        flow::Flow,
        icons,
        shell::{FLOAT_SHADOW, Frame, NOTICE_SHADOW, Rgb, ink, mixed},
    },
    view::{self, KeptList, NotificationCard, View},
};
use peersus_core::model::Command;
use std::time::{Duration, Instant};
use xen::{Align, Description, Progress, Rect, Role};

const LIFETIME: Duration = Duration::from_secs(7);
const FADE: Duration = Duration::from_millis(view::Motion::DURATION_MS);
struct Toast {
    id: u64,
    text: String,
    shown: Instant,
    expires: Instant,
}
struct Posted {
    card: NotificationCard,
    since: Instant,
    left: Option<Instant>,
}
pub(super) struct Notes {
    seen: Vec<String>,
    count: u64,
    next: u64,
    live: Vec<Toast>,
    posted: Vec<Posted>,
    pub(super) open: bool,
    pub(super) touched: Instant,
    progress: Progress,
    pub(super) kept: Viewport,
    pub(super) scroll: Viewport,
}
impl Notes {
    pub(super) fn new(view: Option<&View>) -> Self {
        let seen = view.map_or_else(Vec::new, |v| {
            view::notices_already_said(&v.errors, v.errors.len())
        });
        Self {
            seen,
            count: view.map_or(0, |v| v.errors_said),
            next: 0,
            live: Vec::new(),
            posted: Vec::new(),
            open: false,
            touched: Instant::now(),
            progress: Default::default(),
            kept: Default::default(),
            scroll: Default::default(),
        }
    }
    pub(super) fn follow(&mut self, v: &View, now: Instant) {
        let mut said = v.errors.clone();
        said.extend(view::extension_health_notices(
            &v.plugins,
            &v.store,
            i18n::shown(&v.languages).language,
        ));
        for words in
            view::fresh_notices(&self.seen, self.count, &said, v.errors.len(), v.errors_said)
        {
            self.say(words, now);
        }
        self.seen = said;
        self.count = v.errors_said;
        if v.kept.is_empty() {
            self.open = false;
        }
        for old in &mut self.posted {
            if !v.notifications.iter().any(|c| c.id == old.card.id) {
                old.left.get_or_insert(now);
            }
        }
        for card in &v.notifications {
            if let Some(old) = self.posted.iter_mut().find(|p| p.card.id == card.id) {
                if old.card != *card {
                    old.card.clone_from(card);
                }
                old.left = None;
            } else {
                self.posted.push(Posted {
                    card: card.clone(),
                    since: now,
                    left: None,
                });
            }
        }
        let excess = self
            .posted
            .len()
            .saturating_sub(2 * view::MOST_NOTIFICATION_CARDS);
        if excess != 0 {
            self.posted.drain(..excess);
        }
    }
    pub(super) fn say(&mut self, text: String, now: Instant) {
        if let Some(live) = self.live.iter_mut().find(|t| t.text == text) {
            live.expires = now + LIFETIME;
            return;
        }
        if self.live.len() >= view::MOST_NOTIFICATION_CARDS {
            self.live.remove(0);
        }
        self.next = self.next.wrapping_add(1);
        self.live.push(Toast {
            id: self.next,
            text,
            shown: now,
            expires: now + LIFETIME,
        });
    }
    pub(super) fn dismiss(&mut self, id: u64, now: Instant) -> bool {
        let Some(t) = self.live.iter_mut().find(|t| t.id == id) else {
            return false;
        };
        t.expires = now;
        true
    }
}

impl App {
    pub(super) fn notification_command(&self, act: Act) -> Option<Command> {
        let view = self.view.as_ref()?;
        let posted = |id| view.notifications.iter().find(|n| n.id == id);
        match act {
            Act::Answer(id, index) => {
                let card = posted(id)?;
                let button = if index == u16::MAX {
                    None
                } else {
                    Some(card.buttons.get(usize::from(index))?.id.clone())
                };
                Some(Command::AnswerNotification { id, button })
            }
            Act::Open(id) => posted(id)?
                .opens
                .then_some(Command::OpenNotification { id }),
            Act::Remove(id) => view
                .kept
                .iter()
                .find(|c| c.id == id)
                .map(view::KeptCard::removal),
            Act::Clear => (!view.kept.is_empty()).then(KeptList::clear),
            _ => None,
        }
    }
}

struct Card<'a> {
    from: Option<&'a str>,
    words: &'a str,
    tint: Rgb,
    close: Act,
    posted: Option<&'a NotificationCard>,
    live: bool,
    amount: f32,
}
impl Frame<'_> {
    /// The same notification, including its answer ids, in a window or the desktop offer panel.
    pub(crate) fn posted(&mut self, flow: &mut Flow, card: &NotificationCard, amount: f32) {
        self.posted_row(flow, card, amount, true);
    }
    fn posted_row(&mut self, flow: &mut Flow, c: &NotificationCard, amount: f32, live: bool) {
        let words = if c.from.is_none() {
            self.tr(&c.text)
        } else {
            &c.text
        };
        self.note_row(
            flow,
            Card {
                from: c.from.as_deref(),
                words,
                tint: if c.warning {
                    self.palette.warning
                } else {
                    self.palette.send
                },
                close: Act::Answer(c.id, u16::MAX),
                posted: Some(c),
                live,
                amount,
            },
        );
    }
    pub(in crate::native) fn notices(&mut self, v: &View, slot: &Slot, state: &mut State) {
        let notes = &mut state.notes;
        let now = self.scene.now();
        let fade = if state.reduced { Duration::ZERO } else { FADE };
        notes.live.retain(|t| now < t.expires + fade);
        notes
            .posted
            .retain(|p| p.left.is_none_or(|left| now < left + fade));
        if notes.live.is_empty() && notes.posted.is_empty() {
            return;
        }
        let mut room = slot.page.clear().inset(12., 12.);
        if !v.kept.is_empty() {
            let by = KeptList::BUTTON + KeptList::GAP;
            room = room.band(if state.dock.opens_up() { 0. } else { by }, room.h - by);
        }
        let narrow = room.w < 780. && !v.approvals.is_empty();
        if narrow {
            room = room.band(room.h * 0.5, room.h * 0.5);
        }
        let width = room.w.min(380.);
        let x = if v.approvals.is_empty() || narrow {
            room.x + room.w - width
        } else {
            room.x
        };
        for t in &notes.live {
            if t.expires > now {
                self.scene.request_frame_in(t.expires - now);
            }
        }
        let amount = |since: Instant, until: Option<Instant>| {
            if fade.is_zero() {
                return 1.;
            }
            let age = until.map_or_else(
                || now.saturating_duration_since(since),
                |end| {
                    if now < end {
                        now.saturating_duration_since(since)
                    } else {
                        (end + fade).saturating_duration_since(now)
                    }
                },
            );
            view::Popup::at(age.as_secs_f32() / fade.as_secs_f32()).opacity
        };
        let stack = |frame: &mut Frame<'_>, flow: &mut Flow| {
            for toast in &notes.live {
                let (name, sentence) = view::owner_sentence(&toast.text, |id| {
                    v.plugins
                        .iter()
                        .find(|p| p.id.as_str() == id)
                        .and_then(|p| p.package.as_ref())
                        .map_or_else(|| id.to_owned(), |p| p.name.clone())
                });
                frame.note_row(
                    flow,
                    Card {
                        from: name.as_deref(),
                        words: frame.tr(sentence),
                        tint: frame.palette.bad,
                        close: Act::Dismiss(toast.id),
                        posted: None,
                        live: now < toast.expires,
                        amount: amount(toast.shown, Some(toast.expires)),
                    },
                );
            }
            for item in &notes.posted {
                let progress = amount(item.since, item.left);
                if item.left.is_none() {
                    frame.posted(flow, &item.card, progress);
                } else {
                    frame.posted_row(flow, &item.card, progress, false);
                }
            }
        };
        let mut flow = Flow {
            x,
            w: width,
            y: 0.,
            draw: false,
        };
        stack(self, &mut flow);
        let h = flow.y.min(room.h);
        let y = if cfg!(target_os = "android") && !narrow {
            room.y
        } else {
            room.y + room.h - h
        };
        self.floating_stack(
            Rect::new(x, y, width, h),
            &mut notes.scroll,
            Action::Chrome(Act::NoticesScroll),
            stack,
        );
    }
    fn note_row(&mut self, flow: &mut Flow, card: Card<'_>) {
        if flow.draw && card.amount < 1. {
            self.opacity(card.amount, |frame| frame.card_contents(flow, &card));
        } else {
            self.card_contents(flow, &card);
        }
    }

    fn card_contents(&mut self, flow: &mut Flow, card: &Card<'_>) {
        let p = self.palette;
        let text = |frame: &mut Frame<'_>, line: &mut Flow| {
            if let Some(name) = card.from {
                frame.words(line, name, 12., p.text, true);
                line.gap(2.);
            }
            frame.words(line, card.words, 13., p.text, false);
        };
        let mut measured = Flow {
            x: flow.x + 14.,
            w: (flow.w - 62.).max(0.),
            y: flow.y + 10.,
            draw: false,
        };
        text(self, &mut measured);
        let buttons = card.posted.map_or(&[][..], |c| c.buttons.as_slice());
        let row = buttons.len() > 1
            && card.posted.is_some_and(NotificationCard::buttons_in_a_row)
            && buttons
                .iter()
                .map(|b| self.button_width(&b.label) + 6.)
                .sum::<f32>()
                < flow.w - 28.;
        let lines = if row { 1 } else { buttons.len() };
        let rect = flow.take((measured.y - flow.y + 10.).max(46.) + lines as f32 * 38.);
        flow.gap(8.);
        if !flow.draw || self.scene.visible(rect).h <= 0. {
            return;
        }
        if card.amount < 1. {
            self.scene.request_frame_in(Duration::from_millis(16));
        }
        let rect = rect.at(0., (1. - card.amount) * 8., rect.w, rect.h);
        let tint = mixed(card.tint, p.surface, 85.);
        self.scene.shadow(rect, 10., NOTICE_SHADOW);
        self.scene.quad(rect, 10., ink(tint));
        self.scene.inert(rect, |_| {});
        // The panel can be carried from a message. The window scrolls the stack, never the page behind it.
        let action = Action::Chrome(Act::NoticesScroll);
        self.scene.on_scroll(rect, action);
        if card.posted.is_some() && card.live {
            self.scene.hit(rect, action);
        }
        if let Some(c) = card.posted.filter(|c| c.opens && card.live) {
            let target = Action::Chrome(Act::Open(c.id));
            self.scene.describe(
                Description::new(Role::Button, rect)
                    .target(target)
                    .name(card.words),
                |s| s.control(rect, target),
            );
        }
        let mut line = Flow {
            y: rect.y + 10.,
            draw: true,
            ..measured
        };
        text(self, &mut line);
        self.round_button(
            rect.at(rect.w - 40., 7., 32., 32.),
            card.close,
            "close",
            "Close",
            tint,
            p.text,
        );
        if let Some(c) = card.posted {
            let mut x = rect.x + 14.;
            let mut y = line.y + 8.;
            for (index, b) in c.buttons.iter().enumerate() {
                let Ok(index) = u16::try_from(index) else {
                    break;
                };
                let w = if row {
                    self.button_width(&b.label)
                } else {
                    rect.w - 28.
                };
                let label = self.faces.regular.clamp(
                    &b.label,
                    14. * self.scene.text_scale,
                    (w - 8.).max(1.),
                    1,
                );
                let action = Action::Chrome(Act::Answer(c.id, index));
                let r = Rect::new(x, y, w, 30.);
                self.button(r, &label, action, card.live);
                if label != b.label {
                    self.tip(action, r, &b.label);
                }
                if row {
                    x += w + 6.;
                } else {
                    y += 38.;
                }
            }
        }
        if !card.live {
            self.scene.inert(rect, |_| {});
        }
    }

    fn kept_button(&mut self, area: Rect, act: Act, name: &str, label: &str, size: f32) {
        let id = Action::Chrome(act);
        let name = self.tr(name);
        let p = self.palette;
        self.scene.describe(
            Description::new(Role::Button, area).name(name).target(id),
            |s| {
                s.control(area, id);
                s.cursor(area, xen::Cursor::Pointer);
                if s.feedback.focused == Some(id) {
                    icons::ring(s, area, 8., p.send);
                    icons::ring(s, area.inset(1., 1.), 7., p.send);
                }
            },
        );
        self.line(area, label, size, p.text, false, xen::Align::Center);
        if name != label {
            self.tip(id, area, name);
        }
    }

    /// What a press on the bell reaches, over every page while something is kept.
    pub(in crate::native) fn bell(v: &View, slot: &Slot, state: &State) -> Option<Rect> {
        let (room, size) = (slot.body, KeptList::TARGET);
        let foot = KeptList::button_inset(state.dock);
        let x = room.w - KeptList::GAP + KeptList::OVERHANG - size;
        let y = if state.dock.opens_up() {
            room.h - foot - size
        } else {
            foot
        };
        (!v.kept.is_empty()).then_some(room.at(x, y, size, size))
    }

    pub(in crate::native) fn kept(&mut self, v: &View, slot: &Slot, state: &mut State) {
        let target = Self::bell(v, slot, state);
        let notes = &mut state.notes;
        let Some(target) = target else {
            notes.open = false;
            return;
        };
        let now = self.scene.now();
        if notes.open {
            let idle = Duration::from_millis(KeptList::IDLE_MS);
            let left = idle.saturating_sub(now.saturating_duration_since(notes.touched));
            if left.is_zero() {
                notes.open = false;
            } else {
                self.scene.request_frame_in(left);
            }
        }
        let amount = self.motion(&mut notes.progress, notes.open, state.reduced);
        let p = self.palette;
        let up = state.dock.opens_up();
        let room = slot.body;
        let bell = KeptList::BUTTON;
        let w = KeptList::width_in(room.w);
        let icon = target.inset(KeptList::OVERHANG, KeptList::OVERHANG);
        let (x, y) = (icon.x + bell, icon.y);
        let wide = self.form == view::Form::Wide;
        let list = |frame: &mut Frame<'_>, flow: &mut Flow| {
            for (index, card) in v.kept.iter().enumerate() {
                let count = (wide && card.count > 1).then(|| format!("×{}", card.count));
                let count_width = count
                    .as_ref()
                    .map_or(0., |text| frame.width(text, 12., false) + 8.);
                let close_width = if wide {
                    frame.width("×", 14., false) + 16.
                } else {
                    32.
                };
                let mut line = Flow {
                    x: flow.x + 12.,
                    w: (flow.w
                        - if wide {
                            24. + 8. + count_width + close_width
                        } else {
                            66.
                        })
                    .max(1.),
                    y: flow.y + 8.,
                    draw: false,
                };
                let text = |frame: &mut Frame<'_>, line: &mut Flow| {
                    if let Some(name) = &card.from {
                        frame.words(line, name, 12., p.text, true);
                        if wide {
                            line.gap(2.);
                        }
                    }
                    frame.words(line, card.text_in(frame.language), 13., p.text, false);
                    if !wide && card.count > 1 {
                        frame.words(line, &format!("×{}", card.count), 12., p.muted, false);
                    }
                };
                text(frame, &mut line);
                let row =
                    flow.take((line.y - flow.y + 8.).max(if wide { 14. + 4. + 16. } else { 42. }));
                if flow.draw && frame.scene.visible(row).h > 0. {
                    frame.scene.quad(row, 10., ink(p.surface));
                    frame.scene.describe(
                        Description::new(Role::ListItem, row).name(card.text_in(frame.language)),
                        |_| {},
                    );
                    line.y = row.y + 8.;
                    line.draw = true;
                    text(frame, &mut line);
                    if wide {
                        let cross = row.at(
                            row.w - 12. - close_width,
                            (row.h - 22.) / 2.,
                            close_width,
                            22.,
                        );
                        if let Some(text) = &count {
                            frame.line(
                                row.at(cross.x - row.x - count_width, 0., count_width, row.h),
                                text,
                                12.,
                                p.muted,
                                false,
                                xen::Align::Start,
                            );
                        }
                        frame.kept_button(cross, Act::Remove(card.id), "Close", "×", 14.);
                    } else {
                        frame.round_button(
                            row.at(row.w - 40., (row.h - 32.) / 2., 32., 32.),
                            Act::Remove(card.id),
                            "close",
                            "Close",
                            p.surface,
                            p.text,
                        );
                    }
                }
                if !wide || index + 1 < v.kept.len() {
                    flow.gap(6.);
                }
            }
        };
        if notes.open || amount > 0. {
            let mut measure = Flow {
                x: 0.,
                w: w - 16.,
                y: 0.,
                draw: false,
            };
            list(self, &mut measure);
            let h = (measure.y + bell + 8.).min(KeptList::height_in(room.h, state.dock));
            let shape = KeptList::at(amount, w, h);
            let panel = Rect::new(
                x - shape.width,
                if up { y + bell - shape.height } else { y },
                shape.width,
                shape.height,
            );
            let title = self.tr("Notifications");
            if notes.open {
                let bounds = self.bounds;
                self.scene.modal(|s| {
                    s.hit(bounds, Action::Chrome(Act::Bell));
                    s.clip_rounded(panel, shape.radius, |s| {
                        s.inert(panel, |_| {});
                        s.on_hover(panel, Action::Chrome(Act::KeepScroll));
                    });
                });
            }
            self.scene.shadow(panel, shape.radius, FLOAT_SHADOW);
            self.scene.quad(panel, shape.radius, ink(p.raised));
            icons::ring(self.scene, panel, shape.radius, p.border);
            self.scene
                .describe(Description::new(Role::List, panel).name(title), |_| {});
            self.with_scene(
                |s, draw| s.clip_rounded(panel, shape.radius, |s| s.opacity(shape.content, draw)),
                |frame| {
                    let top = panel.band(if up { panel.h - bell } else { 0. }, bell);
                    let clear = frame.tr("Clear all");
                    if wide {
                        let size = frame.width(clear, 13., false) + 24.;
                        frame.line(
                            top.at(12., 0., top.w - bell - size - 20., bell),
                            title,
                            13.,
                            p.text,
                            true,
                            xen::Align::Start,
                        );
                        let control = top.at(top.w - bell - size, (bell - 28.) / 2., size, 28.);
                        frame.scene.quad(control, 8., ink(p.surface));
                        frame.kept_button(control, Act::Clear, clear, clear, 13.);
                    } else {
                        let size = frame.button_width(clear);
                        frame.cut_line(
                            top.at(12., 0., top.w - bell - size - 32., bell),
                            title,
                            13.,
                            p.text,
                        );
                        frame.button(
                            top.at(top.w - bell - size - 8., 5., size, 30.),
                            clear,
                            Action::Chrome(Act::Clear),
                            true,
                        );
                    }
                    let rows =
                        panel.band(if up { 8. } else { bell }, (panel.h - bell - 8.).max(0.));
                    frame.scrolled_by(
                        rows,
                        (8., 0.),
                        &mut notes.kept,
                        Action::Chrome(Act::KeepScroll),
                        list,
                    );
                },
            );
            if !notes.open {
                self.scene
                    .clip_rounded(panel, shape.radius, |s| s.inert(panel, |_| {}));
            }
        }
        let count = v.kept.len();
        let title = KeptList::button_name_in(self.language, count);
        let a = Action::Chrome(Act::Bell);
        let open = self.near(a);
        self.scene.describe(
            Description::new(Role::Button, target)
                .name(&title)
                .target(a),
            |s| {
                if !notes.open && amount == 0. {
                    s.shadow(icon, 20., FLOAT_SHADOW);
                }
                if !wide || amount == 0. {
                    s.quad(icon, 20., ink(p.raised));
                    icons::ring(s, icon, 20., p.border);
                }
                icons::plain(
                    s,
                    icon.inset(10., 10.),
                    "bell",
                    crate::glyph::resting_ink(&p),
                    open,
                );
                s.cursor(target, xen::Cursor::Pointer);
                s.control(target, a);
            },
        );
        let badge = icon.at(
            if count > 9 { 20. } else { 26. },
            -4.,
            if count > 9 { 24. } else { 18. },
            18.,
        );
        self.scene.quad(badge, 9., ink(p.send));
        self.line(
            badge,
            &KeptList::badge(count),
            10.,
            crate::glyph::ink_on(p.send),
            true,
            Align::Center,
        );
        if !notes.open {
            self.tip(a, target, &title);
        }
    }
}
