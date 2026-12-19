//! Targets are identities, not positions. Keep the same identity when a guest replaces its whole
//! tree during a gesture. A new occupant of the same rectangle must never inherit the old press.
use super::*;
use crate::view::{Ended, Hold, TAP_SLOP};
use peersus_api::elements::Follow;
use peersus_app::page_views::{MOST_PER_SECOND, MOST_SAMPLES_PER_SECOND};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::sync::mpsc;
use xen::{Drag, DragPhase, Input, KeyValue, Keystroke, NamedKey};

const WAITING: usize = 256;

#[derive(Default)]
pub(super) struct Delivery {
    pub said: Vec<Event>,
    sender: Option<mpsc::Sender<Command>>,
    samples: VecDeque<Instant>,
    actions: VecDeque<Instant>,
    failed: Arc<AtomicBool>,
    refused: Option<Instant>,
    reason: Option<&'static str>,
    now: Option<Instant>,
    reading: Arc<AtomicBool>,
    #[cfg(test)]
    pub clipboard_files: Option<Vec<PathBuf>>,
}

impl Delivery {
    pub fn begin(&mut self, now: Instant, link: Option<&Link>, redraw: Option<xen::Redraw>) {
        self.now = Some(now);
        if self.failed.swap(false, Ordering::Relaxed) {
            self.refuse();
        }
        if self.sender.is_none()
            && let Some(link) = link
        {
            let (sender, mut queue) = mpsc::channel::<Command>(WAITING);
            let client = link.client().clone();
            let failed = self.failed.clone();
            link.executor().spawn(async move {
                while let Some(command) = queue.recv().await {
                    let send = async {
                        if matches!(
                            &command,
                            Command::PageEvent {
                                event: Event::Visibility { .. },
                                ..
                            }
                        ) {
                            client.observe_page(command).await
                        } else {
                            client.command(command).await
                        }
                    };
                    if !matches!(
                        tokio::time::timeout(Duration::from_secs(1), send).await,
                        Ok(Ok(_))
                    ) && !failed.swap(true, Ordering::Relaxed)
                        && let Some(redraw) = &redraw
                    {
                        redraw.request();
                    }
                }
            });
            self.sender = Some(sender);
        }
    }

    pub fn now(&self) -> Instant {
        self.now.unwrap_or_else(Instant::now)
    }

    pub fn problem(&self) -> Option<&'static str> {
        self.refused
            .filter(|since| {
                self.now
                    .unwrap_or_else(Instant::now)
                    .saturating_duration_since(*since)
                    < Duration::from_secs(2)
            })
            .map(|_| self.reason.unwrap_or(BUSY))
    }

    pub fn refuse(&mut self) {
        self.reason = None;
        self.refused = self.now.or_else(|| Some(Instant::now()));
    }
    pub fn invalid(&mut self) {
        self.refuse();
        self.reason = Some(INVALID);
    }
    fn multiple_files(&mut self) {
        self.refuse();
        self.reason = Some("This page takes one file at a time");
    }

    fn accepts(&mut self, sample: bool) -> bool {
        let now = self.now.unwrap_or_else(Instant::now).max(Instant::now());
        let (times, limit) = if sample {
            (&mut self.samples, MOST_SAMPLES_PER_SECOND)
        } else {
            (&mut self.actions, MOST_PER_SECOND)
        };
        while times
            .front()
            .is_some_and(|t| now.saturating_duration_since(*t) >= Duration::from_secs(1))
        {
            times.pop_front();
        }
        if times.len() >= limit {
            self.refuse();
            return false;
        }
        times.push_back(now);
        true
    }

    pub fn emit(&mut self, event: Event) -> bool {
        // Files are never fabricated by the window. Only the owner can issue a file context.
        if event.validate().is_err() || matches!(event, Event::File { .. }) {
            self.refuse();
            return false;
        }
        let sample = matches!(
            event,
            Event::Pointer {
                phase: PointerPhase::Move,
                ..
            } | Event::Pinch { begin: false, .. }
                | Event::Rotate { begin: false, .. }
                | Event::Size { .. }
                | Event::CanvasSize { .. }
                | Event::Visibility { .. }
                | Event::Tick { .. }
                | Event::Wheel { .. }
        );
        if !self.accepts(sample) {
            return false;
        }
        if self.said.len() >= WAITING {
            if self.sender.is_some() {
                self.refuse();
                return false;
            }
            self.said.remove(0);
        }
        self.said.push(event);
        true
    }

    pub fn flush(&mut self, shown: Option<&(PluginId, String, bool)>, link: Option<&Link>) {
        if self.sender.is_none() && link.is_some() {
            self.begin(self.now(), link, None);
        }
        let (Some((plugin, page, _)), Some(sender)) = (shown, self.sender.as_ref()) else {
            return;
        };
        for event in self.said.drain(..) {
            if sender
                .try_send(Command::PageEvent {
                    plugin: plugin.clone(),
                    page: page.clone(),
                    event,
                })
                .is_err()
            {
                self.failed.store(true, Ordering::Relaxed);
                break;
            }
        }
    }

    pub fn leave(&mut self) {
        self.said.clear();
        self.actions.clear();
        self.samples.clear();
        self.refused = None;
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Button,
    Toggle(bool),
    Field,
    Submit,
    Box,
    Open,
    Choice,
    Device,
    DeviceText,
    Segment,
    Pull,
    Caption,
    Tip,
    Clock,
    Rows,
    Close,
    Resume,
    Back,
    CanvasAction,
}

#[derive(Clone)]
pub(super) struct Target {
    pub id: Rc<str>,
    pub option: Option<Rc<str>>,
    pub kind: Kind,
    pub owner: Option<u16>,
    pub parent: Option<u16>,
    pub slot: usize,
    pub rect: Rect,
    drawn: bool,
}

#[derive(Default)]
pub(super) struct Targets {
    pub next: u16,
    slots: HashMap<u16, Target>,
    named: HashMap<Rc<str>, Vec<u16>>,
}

impl Targets {
    pub fn begin(&mut self) {
        for target in self.slots.values_mut() {
            target.drawn = false;
        }
    }
    pub fn get(&self, index: u16) -> Option<&Target> {
        self.slots.get(&index)
    }
    pub fn id(&self, index: u16) -> Option<Rc<str>> {
        self.get(index).map(|t| t.id.clone())
    }
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.slots.len()
    }
    pub fn index(&self, kind: Kind, id: &str, option: Option<&str>, slot: usize) -> Option<u16> {
        self.named.get(id)?.iter().copied().find(|index| {
            self.slots.get(index).is_some_and(|t| {
                std::mem::discriminant(&t.kind) == std::mem::discriminant(&kind)
                    && t.option.as_deref() == option
                    && (!id.is_empty() || t.slot == slot)
            })
        })
    }

    pub fn register(&mut self, kind: Kind, id: &str, option: Option<&str>, at: Area) -> u16 {
        let key = self.index(kind, id, option, at.slot).unwrap_or_else(|| {
            // Every legal tree and its predecessor fit together (at most four controls per node,
            // four canvases of 512 actions and one open chooser). Skip live keys on wrap-around.
            for _ in 0..=self.slots.len() {
                let key = self.next;
                self.next = key.wrapping_add(1);
                if !self.slots.contains_key(&key) {
                    return key;
                }
            }
            self.next
        });
        let target = self.slots.entry(key).or_insert_with(|| {
            let name: Rc<str> = Rc::from(id);
            self.named.entry(name.clone()).or_default().push(key);
            Target {
                id: name,
                option: option.map(Rc::from),
                kind,
                slot: at.slot,
                owner: None,
                parent: None,
                rect: at.rect,
                drawn: true,
            }
        });
        target.kind = kind;
        target.drawn = true;
        target.slot = at.slot;
        target.rect = at.rect;
        target.owner = at.owner;
        target.parent = at.scroll;
        key
    }

    pub fn finish(&mut self, popup_pending: bool) {
        self.slots.retain(|_, t| {
            t.drawn
                || popup_pending
                    && matches!(
                        t.kind,
                        Kind::Rows | Kind::Choice | Kind::Device | Kind::DeviceText | Kind::Close
                    )
        });
        self.named.retain(|_, ids| {
            ids.retain(|i| self.slots.contains_key(i));
            !ids.is_empty()
        });
    }
}

/// The nearest scroll viewport and, for passive captions, the control underneath them.
#[derive(Clone, Copy, Default)]
pub(super) struct Area {
    pub slot: usize,
    pub rect: Rect,
    pub scroll: Option<u16>,
    pub owner: Option<u16>,
}

#[derive(Default)]
pub(super) struct Scroller {
    axes: [Viewport; 2],
    bottom: bool,
}

impl Scroller {
    pub fn place(&mut self, area: Rect, content: (f32, f32), bottom: bool) -> [f32; 2] {
        let [x, y] = &mut self.axes;
        let old = y.limit();
        let at_end = old - y.offset() < 2.;
        x.fit(area.w, content.0, WHEEL_STEP);
        if y.fit(area.h, content.1, WHEEL_STEP) {
            if bottom && (!self.bottom || at_end && y.limit() > old) {
                y.scroll(Scroll::End);
            }
            self.bottom = bottom;
        }
        [x.offset(), y.offset()]
    }
    pub(super) fn bars(&mut self, frame: &mut Frame<'_>, area: Rect, action: Action) {
        let [x, y] = &mut self.axes;
        frame.box_bar(area, x, action, xen::ScrollAxis::Horizontal);
        frame.box_bar(area, y, action, xen::ScrollAxis::Vertical);
    }

    pub fn horizontal(&self) -> bool {
        self.axes[0].limit() > 0.
    }
    fn move_by(&mut self, axis: usize, by: Scroll) -> bool {
        self.axes[axis].scroll(by)
    }
    pub fn reveal(&mut self, dy: f32) -> bool {
        self.move_by(1, Scroll::Pixels(dy))
    }
    fn scroll(&mut self, by: Scroll) -> bool {
        self.move_by(usize::from(self.axes[1].limit() > 0.), by)
    }
}

#[derive(Default)]
pub(super) struct BoxInput {
    pub pressed: bool,
    pub reorder: bool,
    pub wheel: bool,
    pub pinch: bool,
    pub rotate: bool,
    pub follow: Option<Follow>,
    pub motion: Option<crate::follow::Motion>,
    pub scroll: Option<Scroller>,
    contacts: Contacts,
}

impl BoxInput {
    pub fn configure(&mut self, observe: &[Observe], follow: Option<Follow>) {
        self.pressed = observe.contains(&Observe::Press);
        self.reorder = observe.contains(&Observe::Reorder);
        self.wheel = observe.contains(&Observe::Wheel);
        self.pinch = observe.contains(&Observe::Pinch);
        self.rotate = observe.contains(&Observe::Rotate);
        if self.follow != follow {
            self.motion = follow.map(|_| crate::follow::Motion::default());
            self.follow = follow;
        }
    }
    fn cancel_contacts(&mut self, id: &str, out: &mut Delivery) {
        if let Some(key) = self.contacts.primary.take()
            && let Some((_, x, y)) = self
                .contacts
                .slots
                .iter()
                .flatten()
                .find(|(k, _, _)| *k == key)
                .copied()
        {
            self.pointer(
                id,
                (x as f32 / 1000., y as f32 / 1000.),
                PointerPhase::Cancel,
                out,
            );
        }
        self.contacts = Contacts::default();
    }
    fn stamp(&mut self) -> u64 {
        let now = observe::milliseconds();
        self.motion
            .as_ref()
            .map_or(now, |motion| motion.gestures().stamp(now))
    }
    fn pointer(&mut self, id: &str, point: (f32, f32), phase: PointerPhase, out: &mut Delivery) {
        let (x, y) = milli(point);
        let at = self.stamp();
        if out.emit(Event::Pointer {
            id: id.to_owned(),
            x,
            y,
            phase,
            at,
        }) && self.follow.is_some_and(|f| f.drag)
            && let Some(motion) = &self.motion
        {
            let mut gestures = motion.gestures();
            match phase {
                PointerPhase::Down => gestures.press(x, y),
                PointerPhase::Move => gestures.drag(at, x, y),
                PointerPhase::Up | PointerPhase::Cancel => gestures.release(),
            }
        }
    }
}

fn milli((x, y): (f32, f32)) -> (i32, i32) {
    ((x * 1000.) as i32, (y * 1000.) as i32)
}

#[derive(Default)]
struct Contacts {
    slots: [Option<(u64, i32, i32)>; 2],
    primary: Option<u64>,
    distance: f64,
    angle: f64,
    turn: f64,
}

struct Held {
    index: u16,
    start: (f32, f32),
    last: (f32, f32),
    gesture: Hold,
    moved: bool,
    touch: bool,
    raw: bool,
}

/// A raw contact is offered before Xen hit-testing. Keep the same rounded masks for
/// that first contact; captured moves and releases still belong to the original box.
#[derive(Default)]
pub(super) struct RawHits {
    regions: Vec<(Rect, Option<u16>, std::ops::Range<usize>)>,
    masks: Vec<(Rect, xen::Radii)>,
}

impl RawHits {
    pub fn push(&mut self, scene: &Scene<Action>, rect: Rect, key: Option<u16>) {
        if rect.w <= 0. || rect.h <= 0. {
            return;
        }
        let start = self.masks.len();
        self.masks.extend(scene.rounded_clips());
        self.regions.push((rect, key, start..self.masks.len()));
    }

    fn at(&self, (x, y): (f32, f32)) -> Option<u16> {
        self.regions
            .iter()
            .rev()
            .find(|(r, _, masks)| {
                r.contains(x, y)
                    && self.masks[masks.clone()]
                        .iter()
                        .all(|(rect, radii)| rect.contains_rounded(*radii, x, y))
            })
            .and_then(|(_, key, _)| *key)
    }
}

#[derive(Default)]
pub(super) struct InputState {
    pub boxes: HashMap<u16, BoxInput>,
    pub order: super::reorder::Order,
    pub raw_hits: RawHits,
    held: Option<Held>,
    pub reduced: bool,
    pub zoom: f32,
}

impl InputState {
    pub fn begin(&mut self, scene: &Scene<Action>, reduced: bool) {
        self.zoom = scene.ui_scale.max(0.25);
        self.reduced = reduced;
        self.raw_hits.regions.clear();
        self.raw_hits.masks.clear();
        self.order.begin(scene.now());
    }
    pub fn finish(&mut self, targets: &Targets, out: &mut Delivery, scene: &mut Scene<Action>) {
        self.order.finish(scene);
        self.cancel_missing(targets, out);
        self.boxes
            .retain(|index, _| targets.get(*index).is_some_and(|target| target.drawn));
    }
    pub fn cancel_missing(&mut self, targets: &Targets, out: &mut Delivery) {
        if let Some(held) = self.held.as_ref()
            && targets.get(held.index).is_none_or(|t| !t.drawn)
        {
            if held.raw
                && let Some(id) = targets.id(held.index)
                && let Some(area) = self.boxes.get_mut(&held.index)
            {
                area.pointer(&id, held.last, PointerPhase::Cancel, out);
            }
            self.held = None;
        }
        for (index, area) in &mut self.boxes {
            if targets.get(*index).is_none_or(|t| !t.drawn)
                && let Some(id) = targets.id(*index)
            {
                area.cancel_contacts(&id, out);
            }
        }
    }
}

impl Pages {
    pub(in crate::native) fn editor(&mut self) -> Option<(Action, &mut Editor)> {
        let index = self.page.controls.active?;
        let action = self.action(index);
        Some((
            action,
            &mut self.page.controls.fields.get_mut(&index)?.editor,
        ))
    }

    fn activate(&mut self, index: u16, target: &Target) -> bool {
        let id = || target.id.to_string();
        let page = &mut self.page;
        match target.kind {
            Kind::Button | Kind::CanvasAction => self.delivery.emit(Event::Press { id: id() }),
            Kind::Toggle(on) => self.delivery.emit(Event::Toggle { id: id(), on: !on }),
            Kind::Field => {
                page.controls.active = Some(index);
                true
            }
            Kind::Submit => page
                .controls
                .submit(&page.targets, &target.id, &mut self.delivery),
            Kind::Open => {
                page.menu.toggle(index);
                true
            }
            Kind::Close => page.menu.close(),
            Kind::Pull => page
                .controls
                .pull_event(target, &xen::Event::Press, &mut self.delivery),
            Kind::Choice | Kind::Segment => {
                let Some(option) = target.option.as_deref() else {
                    return false;
                };
                if target.kind == Kind::Choice && !page.menu.close() {
                    return false;
                }
                if target.kind == Kind::Segment
                    && !page.controls.selectable(index, self.window.now())
                {
                    return false;
                }
                self.delivery.emit(Event::Select {
                    id: id(),
                    option: option.to_owned(),
                })
            }
            Kind::Device => {
                if !page.menu.close() {
                    return false;
                }
                self.delivery.emit(Event::Choose {
                    id: id(),
                    device: target.option.as_deref().map(str::to_owned),
                })
            }
            Kind::Box if page.input.boxes.get(&index).is_some_and(|b| b.pressed) => {
                self.delivery.emit(Event::Press { id: id() })
            }
            Kind::Tip | Kind::Caption => target
                .owner
                .and_then(|owner| page.targets.get(owner).cloned().map(|t| (owner, t)))
                .is_some_and(|(owner, t)| self.activate(owner, &t)),
            Kind::Back => self.take_back(),
            Kind::Resume => self
                .shown
                .as_ref()
                .is_some_and(|(plugin, _, _)| self.drawings.resume(plugin)),
            Kind::Rows | Kind::Clock | Kind::Box | Kind::DeviceText => false,
        }
    }

    pub(in crate::native) fn event(
        &mut self,
        index: u16,
        event: xen::Event,
        link: Option<&Link>,
    ) -> bool {
        let Some(target) = self.page.targets.get(index).cloned() else {
            return false;
        };
        let handled = match event {
            xen::Event::Press => self.activate(index, &target),
            xen::Event::Drag(_) if target.kind == Kind::Pull => {
                self.page
                    .controls
                    .pull_event(&target, &event, &mut self.delivery)
            }
            xen::Event::Drag(drag) => self.drag(index, &target, drag),
            xen::Event::Hover { phase, .. } => self
                .page
                .controls
                .lines
                .get_mut(&index)
                .is_some_and(|line| {
                    let here = phase != xen::HoverPhase::Leave;
                    std::mem::replace(&mut line.hovered, here) != here
                }),
            xen::Event::Secondary { .. } => {
                let owner = if target.kind == Kind::Box {
                    index
                } else {
                    target.owner.unwrap_or(index)
                };
                if self.page.input.boxes.get(&owner).is_some_and(|b| b.pressed)
                    && let Some(id) = self.page.targets.id(owner)
                {
                    self.page.observers.before_input(&id, &mut self.delivery);
                    self.delivery.emit(Event::Hold { id: id.to_string() })
                } else {
                    false
                }
            }
            xen::Event::Input(input) if target.kind == Kind::Field => match input {
                Input::Blur | Input::Cancel | Input::Dismiss => {
                    if self.page.controls.active == Some(index) {
                        self.page.controls.active = None;
                    }
                    true
                }
                Input::Type => self
                    .page
                    .controls
                    .edited(index, &target.id, &mut self.delivery),
                Input::Submit => {
                    self.page
                        .controls
                        .submit(&self.page.targets, &target.id, &mut self.delivery)
                }
                _ => false,
            },
            xen::Event::Scroll(by) => self.scroll(index, by),
            xen::Event::Swipe { dx } => self.drag_scroll(Some(index), [-dx, 0.]),
            _ => false,
        };
        self.delivery.flush(self.shown.as_ref(), link);
        handled
    }

    pub(in crate::native) fn bar(
        &mut self,
        index: u16,
        axis: xen::ScrollAxis,
        event: xen::Event,
    ) -> bool {
        let Some(target) = self.page.targets.get(index) else {
            return false;
        };
        if target.kind == Kind::Rows {
            return self.page.menu.rows.input(event);
        }
        self.page
            .input
            .boxes
            .get_mut(&index)
            .and_then(|b| b.scroll.as_mut())
            .is_some_and(|scroll| {
                if matches!(event, xen::Event::Hover { .. }) {
                    let [x, y] = &mut scroll.axes;
                    return x.input(event) | y.input(event);
                }
                scroll.axes[usize::from(axis == xen::ScrollAxis::Vertical)].input(event)
            })
    }

    fn scroll(&mut self, index: u16, by: Scroll) -> bool {
        if self
            .page
            .targets
            .get(index)
            .is_some_and(|t| t.kind == Kind::Rows)
        {
            return self.page.menu.scroll(by);
        }
        let mut next = Some(index);
        for _ in 0..=peersus_api::elements::MAX_DEPTH {
            let Some(i) = next else {
                break;
            };
            if let Some(line) = self.page.controls.lines.get_mut(&i)
                && line.scroll(by)
            {
                return true;
            }
            if let Some(scroll) = self
                .page
                .input
                .boxes
                .get_mut(&i)
                .and_then(|b| b.scroll.as_mut())
                && scroll.scroll(by)
            {
                return true;
            }
            next = self.page.targets.get(i).and_then(|t| t.parent);
        }
        false
    }

    fn drag_scroll(&mut self, mut next: Option<u16>, delta: [f32; 2]) -> bool {
        let axis = usize::from(delta[1].abs() >= delta[0].abs());
        for _ in 0..=peersus_api::elements::MAX_DEPTH {
            let Some(i) = next else {
                break;
            };
            if let Some(scroll) = self
                .page
                .input
                .boxes
                .get_mut(&i)
                .and_then(|b| b.scroll.as_mut())
                && scroll.move_by(axis, Scroll::Pixels(delta[axis]))
            {
                return true;
            }
            next = self.page.targets.get(i).and_then(|t| t.parent);
        }
        if axis == 1 && self.route.is_none() {
            self.page.scroll_by += delta[1];
            return true;
        }
        false
    }

    fn drag(&mut self, index: u16, target: &Target, drag: Drag) -> bool {
        let zoom = self.page.input.zoom;
        let point = (drag.point.0 / zoom, drag.point.1 / zoom);
        let touch = matches!(drag.pointer, xen::Pointer::Touch(_));
        let now = drag.time.as_millis() as u64;
        let kind = target.kind;
        let line = self.page.controls.lines.contains_key(&index);
        let box_input = self.page.input.boxes.get(&index);
        let raw = box_input.is_some_and(|b| !target.id.is_empty() && !b.pressed && !b.reorder);
        let judged = box_input.is_some_and(|b| b.pressed || b.reorder);
        let scroll = if box_input.is_some_and(|b| b.scroll.is_some()) {
            Some(index)
        } else {
            target.parent
        };
        let horizontal = scroll
            .and_then(|i| self.page.input.boxes.get(&i))
            .and_then(|b| b.scroll.as_ref())
            .is_some_and(Scroller::horizontal);
        if drag.phase == DragPhase::Start {
            if kind == Kind::Rows || !(raw || judged || line || horizontal) {
                return false;
            }
            let mut gesture = Hold::default();
            gesture.down(point, now);
            self.page.input.held = Some(Held {
                index,
                start: point,
                last: point,
                gesture,
                moved: false,
                touch,
                raw,
            });
            if let Some(line) = self.page.controls.lines.get_mut(&index) {
                line.down(touch);
            }
        }
        let Some(mut held) = self.page.input.held.take() else {
            return false;
        };
        if held.index != index {
            self.page.input.held = Some(held);
            return false;
        }
        let delta = [held.last.0 - point.0, held.last.1 - point.1];
        let distance = (point.0 - held.start.0, point.1 - held.start.1);
        held.last = point;
        let finish = matches!(drag.phase, DragPhase::End | DragPhase::Cancel);
        if held.raw || judged {
            self.page
                .observers
                .before_input(&target.id, &mut self.delivery);
        }
        if held.raw {
            if let Some(area) = self.page.input.boxes.get_mut(&index) {
                let phase = match drag.phase {
                    DragPhase::Start => PointerPhase::Down,
                    DragPhase::Move => PointerPhase::Move,
                    DragPhase::End => PointerPhase::Up,
                    DragPhase::Cancel => PointerPhase::Cancel,
                };
                area.pointer(&target.id, point, phase, &mut self.delivery);
                if drag.phase == DragPhase::Move
                    && scroll.is_some()
                    && area.follow.is_none()
                    && !area.pinch
                    && !area.rotate
                    && distance.0.hypot(distance.1) > TAP_SLOP
                {
                    self.drag_scroll(scroll, delta);
                }
            }
        } else if drag.phase == DragPhase::Move {
            let strays = distance.0.hypot(distance.1) > TAP_SLOP;
            let order = &mut self.page.input.order;
            if box_input.is_some_and(|b| b.reorder)
                && (order.carrying(&target.id)
                    || strays && (!held.touch || held.gesture.is_holding(now)))
            {
                order.drag(target.id.clone(), held.start.1, point.1);
                held.gesture.cancel();
                held.moved = true;
            } else {
                held.gesture.moved(point);
                held.moved |= strays;
                if held.moved {
                    if line && distance.0.abs() > distance.1.abs() {
                        if let Some(line) = self.page.controls.lines.get_mut(&index) {
                            line.scroll(Scroll::Pixels(delta[0]));
                        }
                    } else {
                        self.drag_scroll(scroll, delta);
                    }
                }
            }
        } else if finish {
            if let Some(line) = self.page.controls.lines.get_mut(&index) {
                line.up();
            }
            if self.page.input.order.carrying(&target.id) {
                self.page.input.order.release(
                    point.1,
                    drag.phase == DragPhase::Cancel,
                    self.window.now(),
                    &mut self.delivery,
                );
            } else if drag.phase == DragPhase::End {
                let ended = held.gesture.up_after(point, now, 0);
                if judged && box_input.is_some_and(|b| b.pressed) && ended == Ended::Hold {
                    self.delivery.emit(Event::Hold {
                        id: target.id.to_string(),
                    });
                } else if ended == Ended::Tap || !judged && ended == Ended::Hold {
                    self.activate(index, target);
                }
            }
        }
        if !finish {
            self.page.input.held = Some(held);
        }
        true
    }

    fn take_back(&mut self) -> bool {
        if self.page.menu.close() {
            return true;
        }
        if self.page.controls.active.is_some() {
            return false;
        }
        let Some(id) = self
            .page
            .observers
            .back
            .and_then(|index| self.page.targets.id(index))
        else {
            return false;
        };
        self.delivery.emit(Event::Back { id: id.to_string() })
    }
    pub(in crate::native) fn back(&mut self, cx: &mut super::super::room::Cx<'_>) -> bool {
        let taken = self.take_back();
        self.delivery.flush(self.shown.as_ref(), cx.link);
        taken
    }
    pub(in crate::native) fn key(&mut self, key: &Keystroke<'_>, link: Option<&Link>) -> bool {
        let modifiers = key.modifiers;
        if matches!(
            key.key,
            KeyValue::Named(NamedKey::GoBack | NamedKey::Escape | NamedKey::BrowserBack)
        ) && modifiers.is_empty()
        {
            let taken = !key.repeat && self.take_back();
            self.delivery.flush(self.shown.as_ref(), link);
            return taken;
        }
        if self.page.menu.is_open() {
            let by = match key.key {
                KeyValue::Named(NamedKey::ArrowUp) => Scroll::Lines(-1.),
                KeyValue::Named(NamedKey::ArrowDown) => Scroll::Lines(1.),
                KeyValue::Named(NamedKey::PageUp) => Scroll::Pages(-1.),
                KeyValue::Named(NamedKey::PageDown) => Scroll::Pages(1.),
                KeyValue::Named(NamedKey::Home) => Scroll::Home,
                KeyValue::Named(NamedKey::End) => Scroll::End,
                _ => return false,
            };
            self.page.menu.scroll(by);
            return true;
        }
        let paste = matches!(key.key,KeyValue::Character(v) if v.eq_ignore_ascii_case("v"))
            && (modifiers.control() || modifiers.meta())
            && !modifiers.alt()
            || key.key == KeyValue::Named(NamedKey::Paste);
        if paste
            && !key.repeat
            && let Some(link) = link
            && let Some(request) = self.files(link)
        {
            return self.paste(link, request);
        }
        if key.key == KeyValue::Named(NamedKey::Backspace)
            && let Some(index) = self.page.controls.active
            && self
                .page
                .controls
                .fields
                .get(&index)
                .is_some_and(|f| f.live && f.editor.text().is_empty())
            && let Some(id) = self.page.targets.id(index)
        {
            self.delivery.emit(Event::Erase { id: id.to_string() });
            self.delivery.flush(self.shown.as_ref(), link);
            return true;
        }
        false
    }
}

struct Files {
    plugin: PluginId,
    page: String,
    id: String,
}
impl Files {
    fn command(self, paths: Vec<PathBuf>) -> Command {
        Command::PageFile {
            plugin: self.plugin,
            page: self.page,
            id: self.id,
            paths,
        }
    }
}
impl Pages {
    /// The owner alone rechecks both the page's declaration and its current file permission
    /// before opening a file. Never expose a clipboard path to a guest.
    pub(in crate::native) fn drop_wanted(&self, link: Option<&Link>) -> bool {
        !cfg!(target_os = "android")
            && !self.page.menu.is_open()
            && self.shown.is_some()
            && self.page.observers.files.is_some()
            && link.is_some_and(|link| link.external_input_error().is_none())
    }

    fn files(&self, link: &Link) -> Option<Files> {
        if !self.drop_wanted(Some(link)) {
            return None;
        }
        let (plugin, page, _) = self.shown.as_ref()?;
        let id = self.page.targets.id(self.page.observers.files?)?;
        Some(Files {
            plugin: plugin.clone(),
            page: page.clone(),
            id: id.to_string(),
        })
    }

    // The window routes here before Send. A multi-file gesture is consumed in full, never
    // forwarded as a Send draft or silently reduced to its first path.
    pub(in crate::native) fn dropped(
        &mut self,
        paths: &[PathBuf],
        cx: &mut super::super::room::Cx<'_>,
    ) -> bool {
        let Some(request) = cx.link.and_then(|link| self.files(link)) else {
            return false;
        };
        if paths.is_empty() {
            return false;
        }
        if paths.len() != 1 {
            self.delivery.multiple_files();
            return true;
        }
        if !self.delivery.accepts(false) {
            return true;
        }
        if let Some(sender) = &self.delivery.sender
            && sender.try_send(request.command(paths.to_vec())).is_err()
        {
            self.delivery.refuse();
        }
        true
    }

    fn paste(&mut self, link: &Link, request: Files) -> bool {
        let Some(sender) = self.delivery.sender.clone() else {
            return false;
        };
        let reading = self.delivery.reading.clone();
        if !self.delivery.accepts(false) || reading.swap(true, Ordering::AcqRel) {
            return true;
        }
        let (reply, received) = std::sync::mpsc::sync_channel(1);
        let field = self.page.controls.active.is_some();
        let failed = self.delivery.failed.clone();
        #[cfg(test)]
        let injected = self.delivery.clipboard_files.take();
        drop(link.blocking(move || {
            #[cfg(test)]
            let paths = injected.unwrap_or_else(crate::clipboard_files::read);
            #[cfg(not(test))]
            let paths = crate::clipboard_files::read();
            reading.store(false, Ordering::Release);
            if field {
                let _ = reply.send((request, paths));
            } else if !paths.is_empty()
                && (paths.len() != 1 || sender.try_send(request.command(paths)).is_err())
            {
                failed.store(true, Ordering::Relaxed);
            }
        }));
        if !field {
            return true;
        }
        // On a slow clipboard only the normal text paste may still run. A late file result is dropped.
        let Ok((request, paths)) = received.recv_timeout(Duration::from_millis(80)) else {
            return false;
        };
        if paths.is_empty() {
            return false;
        }
        if paths.len() != 1 {
            self.delivery.multiple_files();
            return true;
        }
        if self
            .delivery
            .sender
            .as_ref()
            .is_none_or(|tx| tx.try_send(request.command(paths)).is_err())
        {
            self.delivery.refuse();
        }
        true
    }
}

// Only an actual wheel offers position and both deltas; scroll keys and flings do not.
impl Pages {
    pub(in crate::native) fn wheel(
        &mut self,
        index: u16,
        point: (f32, f32),
        delta: (f32, f32),
        precise: bool,
        link: Option<&Link>,
    ) -> bool {
        if ![point.0, point.1, delta.0, delta.1]
            .iter()
            .all(|n| n.is_finite())
        {
            return false;
        }
        if let Some(line) = self.page.controls.lines.get_mut(&index) {
            let by = if delta.0.abs() > delta.1.abs() {
                delta.0
            } else {
                delta.1
            };
            return by != 0.
                && line.scroll(if precise {
                    Scroll::Pixels(by)
                } else {
                    Scroll::Lines(by)
                });
        }
        // A traditional wheel sends notches, as opposed to a precise scene-pixel trackpad.
        let delta = if precise {
            delta
        } else {
            (delta.0 * 53., delta.1 * 53.)
        };
        let mut next = Some(index);
        for _ in 0..=peersus_api::elements::MAX_DEPTH {
            let Some(key) = next else {
                return false;
            };
            let Some(target) = self.page.targets.get(key) else {
                return false;
            };
            if let Some(area) = self.page.input.boxes.get_mut(&key) {
                if area.wheel {
                    let (x, y) = milli(point);
                    let (dx, dy) = milli(delta);
                    self.page
                        .observers
                        .before_input(&target.id, &mut self.delivery);
                    let at = area.stamp();
                    if self.delivery.emit(Event::Wheel {
                        id: target.id.to_string(),
                        x,
                        y,
                        dx,
                        dy,
                        at,
                    }) && let (Some(motion), Some(follow)) = (&area.motion, area.follow)
                    {
                        let about = motion.about(x as f32 / 1000., y as f32 / 1000.);
                        motion
                            .gestures()
                            .wheel(at, follow, f64::from(dy) / 1000., about);
                    }
                    self.delivery.flush(self.shown.as_ref(), link);
                    return true;
                }
                if let Some(scroll) = &mut area.scroll
                    && delta.0 != 0.
                    && scroll.move_by(0, Scroll::Pixels(delta.0))
                {
                    return true;
                }
            }
            next = target.owner.or(target.parent);
        }
        false
    }

    // The window offers contacts before Xen recognises a gesture. A claimed contact must
    // remain in its original box until it ends, even when it leaves that box's bounds.
    pub(in crate::native) fn raw_touch(
        &mut self,
        finger: u64,
        phase: PointerPhase,
        point: (f32, f32),
        link: Option<&Link>,
    ) -> bool {
        if !point.0.is_finite() || !point.1.is_finite() {
            return false;
        }
        let begin = phase == PointerPhase::Down;
        let input = &mut self.page.input;
        let index = if begin {
            if self.page.menu.is_open() {
                return false;
            }
            input.raw_hits.at(point)
        } else {
            input
                .boxes
                .iter()
                .find(|(_, b)| {
                    b.contacts
                        .slots
                        .iter()
                        .flatten()
                        .any(|(key, _, _)| *key == finger)
                })
                .map(|(key, _)| *key)
        };
        let Some(index) = index else {
            return false;
        };
        let Some(id) = self.page.targets.id(index) else {
            return false;
        };
        let Some(area) = self.page.input.boxes.get_mut(&index) else {
            return false;
        };
        if begin {
            self.page.controls.active = None;
        }
        self.page.observers.before_input(&id, &mut self.delivery);
        let (x, y) = milli(point);
        let known = area
            .contacts
            .slots
            .iter()
            .position(|c| c.is_some_and(|(key, _, _)| key == finger));
        if matches!(phase, PointerPhase::Up | PointerPhase::Cancel) {
            if let Some(slot) = known {
                area.contacts.slots[slot] = None;
            }
            if area.contacts.primary == Some(finger) {
                area.contacts.primary = None;
                area.pointer(&id, point, phase, &mut self.delivery);
                self.delivery.flush(self.shown.as_ref(), link);
            }
            return known.is_some();
        }
        let first = area.contacts.slots.iter().all(Option::is_none);
        if begin && !first && !area.pinch && !area.rotate {
            return true;
        }
        let slot = if begin && known.is_none() {
            area.contacts.slots.iter().position(Option::is_none)
        } else if !begin {
            known
        } else {
            None
        };
        let Some(slot) = slot else {
            return begin;
        };
        area.contacts.slots[slot] = Some((finger, x, y));
        if first {
            area.contacts.primary = Some(finger);
        }
        let [Some((_, ax, ay)), Some((_, bx, by))] = area.contacts.slots else {
            if area.contacts.primary == Some(finger) {
                area.pointer(&id, point, phase, &mut self.delivery);
                self.delivery.flush(self.shown.as_ref(), link);
            }
            return true;
        };
        if begin && area.contacts.primary.take().is_some() {
            area.pointer(&id, point, PointerPhase::Cancel, &mut self.delivery);
        }
        let dx = f64::from(bx) - f64::from(ax);
        let dy = f64::from(by) - f64::from(ay);
        let distance = dx.hypot(dy).max(1.);
        let angle = dy.atan2(dx);
        let (x, y) = (ax.midpoint(bx), ay.midpoint(by));
        if begin {
            area.contacts.distance = distance;
            area.contacts.turn = 0.;
        } else {
            area.contacts.turn += (angle - area.contacts.angle + std::f64::consts::PI)
                .rem_euclid(std::f64::consts::TAU)
                - std::f64::consts::PI;
        }
        area.contacts.angle = angle;
        if area.pinch {
            let scale = (10000. * distance / area.contacts.distance).round().max(1.) as u32;
            let at = area.stamp();
            if self.delivery.emit(Event::Pinch {
                id: id.to_string(),
                x,
                y,
                scale,
                begin,
                at,
            }) && area.follow.is_some_and(|follow| follow.pinch)
                && let Some(motion) = &area.motion
            {
                let about = motion.about(x as f32 / 1000., y as f32 / 1000.);
                motion.gestures().pinch(at, scale, begin, about);
            }
        }
        if area.rotate {
            let at = area.stamp();
            let turn = (area.contacts.turn.to_degrees() * 100.).round() as i32;
            self.delivery.emit(Event::Rotate {
                id: id.to_string(),
                x,
                y,
                turn,
                begin,
                at,
            });
        }
        self.delivery.flush(self.shown.as_ref(), link);
        true
    }
}
