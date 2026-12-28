//! Confirmed controls: the extension owns every selection. The window owns the editor and the
//! animation between two answers, not an optimistic copy of the value.
use super::input::{Area, Target};
use super::*;
use crate::native::flow::glide;
use peersus_api::elements::{ChoiceOption, MAX_FIELD, SwitchOption, SwitchSide};
use xen::{Align, InputKind};
use xen_kit::{
    Gesture, Interaction, Seat, SegmentLook, Switch, SwitchLook, SwitchState, Tabs,
    motion::{self, Marker, Pull, Slime},
};

#[derive(Default)]
pub(super) struct Controls {
    pub active: Option<u16>,
    pub fields: HashMap<u16, Written>,
    pub lines: HashMap<u16, Line>,
    pub expanded: Option<(usize, Rect)>,
    segments: HashMap<Rc<str>, Strip>,
    pulls: HashMap<Rc<str>, FixedSwitch>,
    #[cfg(test)]
    pub(super) pull_motion: Option<&'static dyn motion::Style<Action>>,
}

pub(super) struct Written {
    pub editor: Editor,
    pub live: bool,
    asked: u32,
    sent: String,
    valid: String,
}

struct Strip {
    chosen: String,
    selected: usize,
    marker: Marker,
    lock: Option<Instant>,
    actions: [Option<u16>; 4],
    drawn: bool,
}
#[derive(Default)]
struct FixedSwitch {
    chosen: String,
    pending: Option<Rc<str>>,
    state: SwitchState,
    on: bool,
    confirmed: bool,
    drawn: bool,
}

impl Controls {
    pub fn begin(&mut self) {
        self.expanded = None;
        for strip in self.segments.values_mut() {
            strip.drawn = false;
        }
        for pull in self.pulls.values_mut() {
            pull.drawn = false;
        }
        for line in self.lines.values_mut() {
            line.drawn = false;
        }
    }
    pub fn finish(&mut self, targets: &Targets) {
        self.fields
            .retain(|index, _| targets.get(*index).is_some_and(|t| t.kind == Kind::Field));
        self.lines.retain(|index, l| {
            targets
                .get(*index)
                .is_some_and(|t| l.drawn || t.kind == Kind::DeviceText)
        });
        self.segments.retain(|_, strip| strip.drawn);
        self.pulls.retain(|_, pull| pull.drawn);
        if self.active.is_some_and(|i| !self.fields.contains_key(&i)) {
            self.active = None;
        }
    }
    pub fn selectable(&self, index: u16, now: Instant) -> bool {
        self.segments.values().any(|strip| {
            strip.actions.contains(&Some(index)) && strip.lock.is_none_or(|until| now >= until)
        })
    }
    pub fn pull_event(&mut self, target: &Target, event: &xen::Event, out: &mut Delivery) -> bool {
        let Some(pull) = self.pulls.get_mut(&target.id) else {
            return false;
        };
        let mut next = pull.on;
        let consumed = pull.state.handle(event, &mut next);
        // A captured start isn't a request. Only the extension's next tree can commit one.
        if next != pull.on
            && let Some(option) = &target.option
            && out.emit(Event::Select {
                id: target.id.to_string(),
                option: option.to_string(),
            })
        {
            pull.pending = Some(option.clone());
        }
        consumed
    }
    pub fn edited(&mut self, index: u16, id: &str, out: &mut Delivery) -> bool {
        let Some(field) = self.fields.get_mut(&index) else {
            return false;
        };
        let text = field.editor.text();
        if text.len() > 4 * MAX_FIELD
            || text.chars().count() > MAX_FIELD
            || text.chars().any(char::is_control)
        {
            field.editor.set(field.valid.clone());
            out.invalid();
            return true;
        }
        if text != field.valid {
            field.valid.clear();
            field.valid.push_str(text);
        }
        if field.live
            && text != field.sent
            && out.emit(Event::Edit {
                id: id.to_owned(),
                text: text.to_owned(),
            })
        {
            field.sent.clear();
            field.sent.push_str(text);
        }
        true
    }
    pub fn submit(&mut self, targets: &Targets, id: &str, out: &mut Delivery) -> bool {
        let Some(index) = targets.index(Kind::Field, id, None, 0) else {
            return false;
        };
        let Some(field) = self.fields.get_mut(&index) else {
            return false;
        };
        let mut text = field.editor.text().to_owned();
        if let Some(range) = field.editor.composing()
            && text.get(range.clone()).is_some()
        {
            text.replace_range(range, "");
        }
        if out.emit(Event::Submit {
            id: id.to_owned(),
            text,
        }) {
            field.editor.set(String::new());
            field.sent.clear();
            field.valid.clear();
            self.active = Some(index);
        }
        true
    }
}

pub(super) fn field(
    frame: &mut Frame<'_>,
    pages: &mut Pages,
    node: &Node,
    at: Area,
    visible: Rect,
) {
    let Node::Field {
        id,
        placeholder,
        value,
        focus,
        live,
        ..
    } = node
    else {
        return;
    };
    let index = pages.page.targets.register(Kind::Field, id, None, at);
    let submit = pages.page.targets.register(Kind::Submit, id, None, at);
    let action = pages.action(index);
    let submit = pages.action(submit);
    let controls = &mut pages.page.controls;
    let field = controls.fields.entry(index).or_insert_with(|| Written {
        editor: Editor::new(InputKind::Text, value),
        asked: *focus,
        live: *live,
        sent: value.clone(),
        valid: value.clone(),
    });
    if field.asked != *focus {
        field.asked = *focus;
        controls.active = Some(index);
        let dy = if at.rect.y < visible.y {
            at.rect.y - visible.y
        } else {
            (at.rect.y + at.rect.h - visible.y - visible.h).max(0.)
        };
        if dy != 0. {
            if !at
                .scroll
                .and_then(|key| pages.page.input.boxes.get_mut(&key))
                .and_then(|b| b.scroll.as_mut())
                .is_some_and(|s| s.reveal(dy))
            {
                pages.page.scroll_by += dy;
            }
            frame.scene.request_frame_in(Duration::ZERO);
        }
    }
    let changed = !field.live && *live;
    field.live = *live;
    let rect = at.rect;
    let side = (rect.h - 8.).clamp(0., 36.).min((rect.w * 0.4).max(0.));
    let button = rect.at(rect.w - side - 4., (rect.h - side) / 2., side, side);
    let name = placeholder.as_str();
    let active = controls.active == Some(index);
    let p = frame.palette;
    let send = frame.tr("Send");
    frame.clipped(visible, |frame| {
        let right = rect.at((rect.w - side - 17.).max(0.), 0., side + 17., rect.h);
        let line = if active { p.send } else { p.border };
        frame.scene.quad(rect, 10., ink(line));
        frame.scene.quad(rect.inset(1., 1.), 9., ink(p.raised));
        frame.field(
            rect.at(0., 0., (rect.w - side - 6.).max(0.), rect.h),
            action,
            &mut field.editor,
            name,
            active,
        );
        frame.scene.quad(right.inset(2., 1.), 8., ink(p.raised));
        let fill = if frame.scene.feedback.hovered == Some(submit) {
            mixed(p.text, p.send, 40.)
        } else {
            p.send
        };
        let open = frame.near(submit);
        frame.scene.describe(
            Description::new(Role::Button, button)
                .target(submit)
                .name(send),
            |scene| {
                scene.control(button, submit);
                scene.quad(button, side / 2., ink(fill));
                icons::plain(
                    scene,
                    button.inset(side * 0.25, side * 0.25),
                    "message-send",
                    glyph::ink_on(fill),
                    open,
                );
            },
        );
    });
    if changed {
        controls.edited(index, id, &mut pages.delivery);
    }
}

pub(super) fn segments(
    frame: &mut Frame<'_>,
    pages: &mut Pages,
    at: Area,
    id: &str,
    options: &[ChoiceOption],
    chosen: &str,
) {
    let Some(selected) = options.iter().position(|o| o.id == chosen) else {
        return;
    };
    let reduced = pages.page.input.reduced;
    let now = frame.scene.now();
    let mut keys = [None; 4];
    let mut actions = [Action::Element(0); 4];
    let mut labels: [&str; 4] = [""; 4];
    for (i, item) in options.iter().enumerate() {
        let key = pages
            .page
            .targets
            .register(Kind::Segment, id, Some(&item.id), at);
        if i != selected {
            keys[i] = Some(key);
        }
        actions[i] = pages.action(key);
        labels[i] = &item.label;
    }
    let strips = &mut pages.page.controls.segments;
    if !strips.contains_key(id) {
        strips.insert(
            Rc::from(id),
            Strip {
                chosen: chosen.to_owned(),
                selected,
                marker: Marker::default(),
                lock: None,
                actions: keys,
                drawn: true,
            },
        );
    }
    let Some(strip) = strips.get_mut(id) else {
        return;
    };
    strip.drawn = true;
    strip.actions = keys;
    if strip.chosen == chosen && strip.selected != selected {
        // A reordering of the options, not a selection change.
        strip.marker.reset();
        strip.lock = None;
    }
    strip.selected = selected;
    if strip.chosen != chosen {
        strip.lock = options
            .iter()
            .any(|o| o.id == strip.chosen)
            .then(|| now + Slime::DEFAULT.timing.duration);
        strip.chosen = chosen.to_owned();
    }
    if reduced {
        strip.lock = None;
    }
    let theme = frame.kit();
    let start = frame.scene.primitives.len();
    Tabs::segmented(
        &labels[..options.len()],
        selected,
        &mut strip.marker,
        &theme,
    )
    .reduced_motion(reduced)
    .on_select(|i| actions[i])
    .paint(frame.scene, at.rect);
    // Keep the full label for accessibility. Only the glyph run painted in the segment is shortened.
    let look = SegmentLook::default();
    let size = theme.text_size * look.scale;
    let width = ((at.rect.w - 2. * look.pad) / options.len() as f32 - 2. * theme.stroke).max(0.);
    for primitive in &mut frame.scene.primitives[start..] {
        if let xen::Primitive::Text { range, x, clip, .. } = primitive
            && let Some(text) = frame.scene.text.get(range.clone())
        {
            let short = frame
                .faces
                .regular
                .clamp(text, size * frame.scene.text_scale, width, 1);
            if let std::borrow::Cow::Owned(short) = short {
                let w = frame
                    .faces
                    .regular
                    .width(&short, size * frame.scene.text_scale);
                *x = clip.x + ((clip.w - w) / 2.).max(0.);
                let first = frame.scene.text.len();
                frame.scene.text.push_str(&short);
                *range = first..frame.scene.text.len();
            }
        }
    }
}

fn describe(option: &SwitchOption) -> String {
    use std::fmt::Write;
    let mut text = option.label.clone();
    if let Some(n) = option.count {
        let _ = write!(text, " {n}");
    }
    if let Some(n) = option.badge.filter(|n| *n > 0) {
        let _ = write!(text, ", {n}");
    }
    text
}
fn number(n: u32) -> String {
    if n > 99 {
        "99+".to_owned()
    } else {
        n.to_string()
    }
}

pub(super) fn pull(
    frame: &mut Frame<'_>,
    pages: &mut Pages,
    at: Area,
    id: &str,
    options: &[SwitchOption; 2],
    chosen: &str,
    side: SwitchSide,
) {
    let selected = usize::from(options[1].id == chosen);
    let free = 1 - selected;
    let key = pages
        .page
        .targets
        .register(Kind::Pull, id, Some(&options[free].id), at);
    let action = pages.action(key);
    let reduced = pages.page.input.reduced;
    let style: &dyn motion::Style<Action> = &Pull::DEFAULT;
    #[cfg(test)]
    let style = pages.page.controls.pull_motion.unwrap_or(style);
    let pulls = &mut pages.page.controls.pulls;
    if !pulls.contains_key(id) {
        pulls.insert(Rc::from(id), FixedSwitch::default());
    }
    let Some(pull) = pulls.get_mut(id) else {
        return;
    };
    pull.drawn = true;
    let seat = match side {
        SwitchSide::Left => Seat::Left,
        SwitchSide::Right => Seat::Right,
    };
    if pull.chosen != chosen {
        pull.confirmed =
            pull.pending.take().as_deref() == Some(chosen) && options[free].id == pull.chosen;
        pull.chosen = chosen.to_owned();
    } else if pull.on != (selected == 1) {
        // Reordering the same choice isn't a transfer.
        pull.confirmed = false;
    }
    pull.on = selected == 1;
    let name = crate::i18n::format(
        frame.language,
        "Showing {current}. Switch to {other}.",
        &[
            ("current", &describe(&options[selected])),
            ("other", &describe(&options[free])),
        ],
    );
    let theme = frame.kit();
    let look = SwitchLook::default();
    let room = at.rect.w / 2. - look.pad;
    let labels = options.each_ref().map(|item| {
        let count = item.count.filter(|_| room >= 60.).map(number);
        let badge = item.badge.filter(|n| *n > 0 && room >= 90.);
        let tail = if badge.is_some() { "     " } else { "" };
        let extras = match count {
            Some(n) => format!(" {n}{tail}"),
            None => tail.to_owned(),
        };
        let size = look.scale * theme.text_size * frame.scene.text_scale;
        let wide = frame.faces.bold.width(&extras, size);
        let mut label = frame
            .faces
            .bold
            .clamp(&item.label, size, (room - 16. - wide).max(1.), 1)
            .into_owned();
        label.push_str(&extras);
        label
    });
    let gesture = Gesture::default();
    let zoom = pages.page.input.zoom;
    Switch::new(action, pull.on, &theme)
        .state(&mut pull.state)
        .interaction(Interaction::Both)
        .gesture(Gesture {
            distance: gesture.distance * zoom,
            tap_slop: gesture.tap_slop * zoom,
            dominance: 1.,
            settle: Pull::DEFAULT.timing.duration,
            ..gesture
        })
        .labels([&labels[0], &labels[1]])
        .carry(seat)
        .free_only()
        .motion(style)
        .named(&name)
        .reduced_motion(reduced || !pull.confirmed)
        .paint(frame.scene, at.rect);
    if room >= 90. {
        for (i, item) in options.iter().enumerate() {
            let Some(badge) = item.badge.filter(|n| *n > 0) else {
                continue;
            };
            let right = (i == selected) == (side == SwitchSide::Right);
            let x = if right { at.rect.w } else { at.rect.w / 2. };
            let disc = at.rect.at(x - 31., 5., 22., 22.);
            let inked = frame.palette.warning;
            frame.scene.quad(disc, 11., ink(inked));
            frame.line(
                disc,
                &number(badge),
                11.,
                glyph::ink_on(inked),
                true,
                Align::Center,
            );
        }
    }
}

/// The person owns a line once it was dragged or wheeled. A hover opens it afresh, a touch
/// asks for one trip, and both end rests set one deadline rather than animating a still line.
#[derive(Default)]
pub(super) struct Line {
    drawn: bool,
    pub hovered: bool,
    opened: Option<Instant>,
    once: bool,
    held: bool,
    manual: bool,
    range: ListState,
    glide: bool,
}
impl Line {
    pub fn down(&mut self, touch: bool) {
        if self.glide || !touch {
            self.manual = true;
        } else {
            self.once = true;
            self.opened = None;
            self.manual = false;
        }
        self.held = true;
    }
    pub fn up(&mut self) {
        self.held = false;
        if self.manual {
            self.once = false;
        }
    }
    pub fn scroll(&mut self, by: Scroll) -> bool {
        if self.range.limit() < 0.5 {
            return false;
        }
        self.range.scroll(by);
        self.manual = true;
        true
    }
    fn position(&mut self, scene: &mut Scene<Action>, hovered: bool, moving: bool) -> Option<f32> {
        if !hovered && !self.glide && !self.once && !self.held {
            self.manual = false;
            self.opened = None;
            self.range.scroll(Scroll::Home);
            return None;
        }
        if self.manual {
            return Some(self.range.offset());
        }
        if !moving {
            self.opened = None;
            self.range.scroll(Scroll::Home);
            return Some(0.);
        }
        let start = *self.opened.get_or_insert_with(|| scene.now());
        let Some(offset) = glide(self.glide).sample(scene, start, self.range.limit(), self.once)
        else {
            self.once = false;
            self.opened = None;
            self.range.scroll(Scroll::Home);
            return None;
        };
        // A wheel or drag takes over from the pixel actually painted.
        self.range.scroll_to(offset.round());
        Some(self.range.offset())
    }
}

pub(super) struct Caption<'a> {
    pub text: &'a str,
    pub laid: &'a str,
    pub size: f32,
    pub colour: Rgb,
    pub bold: bool,
    pub overflow: LineOverflow,
    pub align: Align,
}
impl Caption<'_> {
    pub fn paint(self, frame: &mut Frame<'_>, pages: &mut Pages, at: Area) {
        let r = at.rect;
        let face = if self.bold {
            &frame.faces.bold
        } else {
            &frame.faces.regular
        };
        let mut offset = None;
        let mut wrap = false;
        let mut width = r.w;
        if self.overflow != LineOverflow::Ellipsis {
            width = face
                .label(self.text, self.size, 0)
                .measure_at_height(frame.scene, r.h)
                .width;
            let extra = (width - r.w).max(0.);
            if extra >= 0.5 {
                // Standalone lines have their own offset, even when several share a box.
                // Captions on a button or switch must not hide that control's press target.
                let control = at.owner.filter(|key| {
                    pages
                        .page
                        .targets
                        .get(*key)
                        .is_some_and(|target| target.kind != Kind::Box)
                });
                let index = control
                    .unwrap_or_else(|| pages.page.targets.register(Kind::Caption, "", None, at));
                let action = pages.action(index);
                // A passive line follows the pointer without adding a Tab stop. Do not let an
                // enclosing raw box take its touch before the line sees the drag offer.
                if control.is_none() {
                    frame.scene.on_hover(r, action);
                    pages
                        .page
                        .input
                        .raw_hits
                        .push(frame.scene, frame.scene.visible(r), None);
                    frame.scene.describe(
                        Description::new(Role::Text, r)
                            .target(action)
                            .name(self.text),
                        |s| s.hit(r, action),
                    );
                }
                // A manual wheel on the line moves it alone. Do not report vertical page
                // movement to the phone header, which would take the line out from under it.
                frame.scene.on_wheel(r, action);
                frame
                    .scene
                    .on_scroll_axis(r, action, xen::ScrollAxis::Horizontal);
                let hover_target = pages
                    .page
                    .targets
                    .get(index)
                    .filter(|target| target.kind == Kind::DeviceText)
                    .and_then(|target| target.owner)
                    .map_or(action, |key| pages.action(key));
                let line = pages.page.controls.lines.entry(index).or_default();
                line.drawn = true;
                line.range.fit(r.w, width, WHEEL_STEP);
                line.glide = self.overflow == LineOverflow::Glide;
                let hovered = line.hovered || frame.scene.feedback.hovered == Some(hover_target);
                let reduced = pages.page.input.reduced;
                wrap = reduced && line.held && !line.glide;
                if reduced {
                    line.once = false;
                }
                offset = line.position(
                    frame.scene,
                    hovered,
                    !reduced
                        && pages.window.foreground
                        && frame.scene.visible(r).h > 0.
                        && frame.scene.visible(r).w > 0.,
                );
            }
        }
        if wrap {
            // A wrapped line can be taller than its entire document. Paint the held words
            // above all rows, outside the short body clip and within the usable viewport.
            pages.page.controls.expanded = Some((at.slot, r));
        } else if let Some(offset) = offset {
            let label = face.label(self.text, self.size, ink(self.colour));
            // The height the width was measured at, so Xen does not shrink the size again.
            let measured = label.measure_at_height(frame.scene, r.h).height;
            let h = frame.label_height(self.size, measured).min(r.h);
            frame.scene.clip(r, |s| {
                label.paint(s, r.at(-offset, (r.h - h) / 2., width + 1., h))
            });
        } else {
            frame.line(r, self.laid, self.size, self.colour, self.bold, self.align);
        }
    }
}

pub(super) fn button(frame: &mut Frame<'_>, pages: &mut Pages, node: &Node, at: Area, laid: &str) {
    let (id, kind, label, overflow, on) = match node {
        Node::Button {
            id,
            label,
            overflow,
        } => (id, Kind::Button, label, *overflow, None),
        Node::Toggle {
            id,
            label,
            on,
            overflow,
        } => (id, Kind::Toggle(*on), label, *overflow, Some(*on)),
        _ => return,
    };
    let index = pages.page.targets.register(kind, id, None, at);
    let action = pages.action(index);
    let (r, p) = (at.rect, frame.palette);
    let focus = frame.scene.feedback.focused == Some(action);
    let hover = frame.scene.feedback.hovered == Some(action);
    if let Some(on) = on {
        let w = SWITCH.0.min(r.w);
        let h = SWITCH.1.min(r.h);
        let track = r.at(r.w - w, (r.h - h) / 2., w, h);
        let accent = ink(p.active_icons);
        let theme = xen_kit::Theme {
            accent,
            accent_hover: accent,
            accent_pressed: accent,
            on_accent: ink(p.background),
            control: ink(p.surface),
            hover: ink(p.raised),
            pressed: ink(if hover { p.raised } else { p.surface }),
            text: ink(p.muted),
            ..frame.kit()
        };
        // The kit outlines a focused track itself. An unlit track also had a one-stroke
        // rim: give it the same nested round fills, not an antialiased vector overprint.
        let rim = if !on && !focus {
            frame.scene.quad(track, h / 2., ink(p.border));
            theme.stroke
        } else {
            0.
        };
        Switch::new(action, on, &theme)
            .named(label)
            .activation_bounds(r)
            .appearance(SwitchLook {
                thumb_inset: (3. - rim) / theme.stroke,
                ..SwitchLook::default()
            })
            .paint(frame.scene, track.inset(rim, rim));
    } else {
        let button = Description::new(Role::Button, r).target(action).name(label);
        frame.scene.describe(button, |scene| {
            scene.control(r, action);
            scene.quad(r, 8., ink(if focus { p.send } else { p.border }));
            scene.quad(
                r.inset(1., 1.),
                7.,
                ink(if hover { p.surface } else { p.raised }),
            );
        });
    }
    let rect = if on.is_some() {
        r.at(0., 0., r.w - SWITCH.0 - SWITCH_GAP, r.h)
    } else {
        r.inset(12., 2.)
    };
    Caption {
        text: label,
        laid,
        size: if on.is_some() { 15. } else { 14. },
        bold: false,
        colour: p.text,
        overflow,
        align: if on.is_some() {
            Align::Start
        } else {
            Align::Center
        },
    }
    .paint(
        frame,
        pages,
        Area {
            owner: Some(index),
            rect,
            ..at
        },
    );
}
