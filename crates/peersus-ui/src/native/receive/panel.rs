//! The Linux announcement is a separate window attached beside the other
//! sessions. It never starts an owner or advertises itself as the front window.
use super::super::{Faces, chrome, flow::Flow, pictures::Pictures, shell::ink};
use super::{Act, Action, Cx, Frame, Page, View, Wish, offer::Offer, view};
use crate::native::scrollbar::Viewport;
use crate::{appearance_of, i18n, link::Session};
use peersus_core::{
    config::{NoticePlace, Theme},
    model::Command,
};
use std::{
    cell::Cell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use xen::{Drag, DragPhase, Event, Rect, Redraw, Render, Scene, WindowCommand};

const WIDTH: f32 = 440.;
const FIRST_HEIGHT: f32 = 150.;
const CORNER: f32 = 16.;
const CARRY_FROM: f32 = 4.;

pub(crate) fn run_panel(session: Arc<Session>) -> Result<(), String> {
    let panel = Panel::new(session)?;
    let renderer = crate::renderer_settings::engine_renderer(panel.view.settings.renderer);
    let monitor = panel.stand.monitor.clone();
    let edge = panel.view.settings.notice_place;
    let options = xen::WindowOptions::new("Peersus")
        .app_id(crate::APPLICATION_ID)
        .renderer(renderer)
        .size(WIDTH, FIRST_HEIGHT)
        .min_size(None)
        .max_size(None)
        .resizable(false)
        .decorations(false)
        .transparent(true)
        .level(xen::WindowLevel::AlwaysOnTop)
        .kind(xen::WindowKind::Popup)
        .place(move |screen| {
            monitor.set(Some(screen));
            origin(edge, screen, screen.scale, (WIDTH, FIRST_HEIGHT))
        });
    xen::run_with_options(options, panel)
}

/// A system bar needs more clearance on a horizontal edge. Keep placement
/// in physical desktop pixels, including the origin of a rotated monitor.
fn origin(
    edge: NoticePlace,
    screen: xen::Monitor,
    scale: f32,
    size: (f32, f32),
) -> Option<(i32, i32)> {
    let margin = match edge {
        NoticePlace::Top | NoticePlace::Bottom => 56.,
        NoticePlace::Left | NoticePlace::Right => 16.,
    };
    let pixels = |logical: f32| (logical * scale).round().max(1.) as u32;
    Some(view::panel_origin(
        edge,
        (screen.position?, screen.size),
        (pixels(size.0), pixels(size.1)),
        pixels(margin),
    ))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Button {
    Carry,
    Scroll,
}

struct Hold {
    point: (f32, f32),
    moving: bool,
}

/// The chosen edge applies anew when it changes. A move lasts only as long
/// as this announcement, and growing the list keeps a carried panel in place.
#[derive(Default)]
struct Stand {
    edge: Option<NoticePlace>,
    monitor: Rc<Cell<Option<xen::Monitor>>>,
    position: Option<(i32, i32)>,
    scale: f32,
    measured: Option<(f32, f32)>,
    resize: Option<(f32, f32)>,
    move_to: Option<(i32, i32)>,
    carried: bool,
    hold: Option<Hold>,
}

impl Stand {
    fn place(&mut self, edge: NoticePlace, size: (f32, f32)) {
        let changed = self.edge != Some(edge);
        if changed {
            self.edge = Some(edge);
            self.carried = false;
            self.hold = None;
        }
        let resized = self.measured != Some(size);
        if resized {
            self.measured = Some(size);
            self.resize = Some(size);
        }
        if (changed || resized)
            && !self.carried
            && let Some(screen) = self.monitor.get()
        {
            let scale = if self.scale > 0. {
                self.scale
            } else {
                screen.scale
            };
            self.move_to =
                origin(edge, screen, scale, size).filter(|at| Some(*at) != self.position);
        }
    }

    fn command(&mut self) -> Option<WindowCommand> {
        if let Some((w, h)) = self.resize.take() {
            return Some(WindowCommand::Size(
                w.round().max(1.) as u32,
                h.round().max(1.) as u32,
            ));
        }
        self.move_to
            .take()
            .map(|(x, y)| WindowCommand::Position(x, y))
    }

    /// A release at the end of a carry must not also answer a notification or
    /// accept a file, even when the pointer took hold of it on a button.
    fn drag(&mut self, drag: Drag) -> bool {
        match drag.phase {
            DragPhase::Start => {
                self.hold = Some(Hold {
                    point: drag.point,
                    moving: false,
                });
            }
            DragPhase::Cancel => self.hold = None,
            DragPhase::Move | DragPhase::End => {
                let Some(hold) = &mut self.hold else {
                    return false;
                };
                let dx = drag.point.0 - hold.point.0;
                let dy = drag.point.1 - hold.point.1;
                if hold.moving || dx.abs().max(dy.abs()) >= CARRY_FROM {
                    hold.moving = true;
                    self.carried = true;
                    // The pointer is relative to the window. After the
                    // previous move the window has caught up with it.
                    if let Some((x, y)) = self.position {
                        self.move_to = Some((
                            x.saturating_add((dx * self.scale).round() as i32),
                            y.saturating_add((dy * self.scale).round() as i32),
                        ));
                    }
                }
                if drag.phase == DragPhase::End {
                    let pressed = !hold.moving && drag.bounds.contains(drag.point.0, drag.point.1);
                    self.hold = None;
                    return pressed;
                }
            }
        }
        false
    }
}

pub(crate) struct Panel {
    session: Arc<Session>,
    faces: Faces,
    pictures: Pictures,
    view: View,
    cards: Vec<view::NotificationCard>,
    offer: Offer,
    stand: Stand,
    square: bool,
    scroll: Viewport,
    stale: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
    redraw: Option<Redraw>,
    watchers: Option<[tokio::task::AbortHandle; 2]>,
    began: Option<Instant>,
    command: Option<WindowCommand>,
}

impl Drop for Panel {
    fn drop(&mut self) {
        if let Some(watchers) = self.watchers.take() {
            for watcher in watchers {
                watcher.abort();
            }
        }
    }
}

impl Panel {
    pub(crate) fn new(session: Arc<Session>) -> Result<Self, String> {
        let link = session
            .link
            .as_ref()
            .map_err(|_| "The application is not running")?;
        let first = link.client().snapshot();
        let view = View::of(&first);
        let mut offer = Offer::default();
        offer.refresh(view::offered_now(&view), &view);
        Ok(Self {
            session,
            faces: Faces::load()?,
            pictures: Pictures::default(),
            view,
            cards: view::outside_cards(&first),
            offer,
            square: false,
            stand: Stand::default(),
            scroll: Viewport::default(),
            stale: Arc::default(),
            closed: Arc::default(),
            redraw: None,
            watchers: None,
            began: None,
            command: None,
        })
    }

    fn follow(&mut self) {
        if self.closed.load(Ordering::Acquire) {
            self.command = Some(WindowCommand::Close);
        }
        if self.stale.swap(false, Ordering::AcqRel)
            && let Ok(link) = &self.session.link
        {
            let latest = link.client().snapshot();
            view::refresh(&mut self.view, &latest);
            self.cards = view::outside_cards(&latest);
            self.offer
                .refresh(view::offered_now(&self.view), &self.view);
        }
        let mut wishes = Vec::new();
        self.offer.settled(
            &Cx {
                page: &mut Page::Receive,
                window: &mut self.command,
                view: Some(&self.view),
                link: self.session.link.as_ref().ok(),
                redraw: self.redraw.as_ref(),
            },
            None,
            &mut wishes,
        );
        for Wish::Notice(line) in wishes {
            self.offer.said = Some(line);
        }
    }

    fn command_for(&self, action: chrome::Act) -> Option<Command> {
        let card = |id| self.cards.iter().find(|card| card.id == id);
        match action {
            chrome::Act::Open(id) if card(id)?.opens => Some(Command::OpenNotification { id }),
            chrome::Act::Answer(id, index) => {
                let card = card(id)?;
                let button = if index == u16::MAX {
                    None
                } else {
                    Some(card.buttons.get(usize::from(index))?.id.clone())
                };
                Some(Command::AnswerNotification { id, button })
            }
            _ => None,
        }
    }
}

impl Render for Panel {
    type Action = Action;

    fn mounted(&mut self, redraw: Redraw) {
        self.redraw = Some(redraw.clone());
        let Ok(link) = &self.session.link else { return };
        let mut theme = self.session.system_theme.clone();
        let theme_wake = redraw.clone();
        let appearance = link.executor().spawn(async move {
            while theme.changed().await.is_ok() {
                theme_wake.request();
            }
        });
        let owner = link.client().clone();
        let mut updates = owner.subscribe();
        let (stale, closed) = (self.stale.clone(), self.closed.clone());
        let snapshots = link.executor().spawn(async move {
            loop {
                let snapshot = updates.borrow_and_update().clone();
                i18n::follow(&owner, &snapshot.languages).await;
                stale.store(true, Ordering::Release);
                redraw.request();
                if updates.changed().await.is_err() {
                    break;
                }
            }
            closed.store(true, Ordering::Release);
            redraw.request();
        });
        self.watchers = Some([appearance.abort_handle(), snapshots.abort_handle()]);
    }

    fn caption_height(&self) -> Option<f32> {
        Some(0.)
    }

    fn window_changed(&mut self, state: &xen::WindowState) -> bool {
        self.stand.position = state.position;
        let square = state.maximized || state.fullscreen;
        if self.stand.scale == state.scale && self.square == square {
            return false;
        }
        self.square = square;
        self.stand.scale = state.scale;
        self.stand.measured = None;
        true
    }

    fn take_window_command(&mut self) -> Option<WindowCommand> {
        self.command.take().or_else(|| self.stand.command())
    }

    fn event(&mut self, target: Action, event: Event) -> bool {
        let event = if let Event::Drag(drag) = event
            && !matches!(target, Action::Scrollbar(_))
        {
            if !self.stand.drag(drag) {
                return true;
            }
            Event::Press
        } else {
            event
        };
        let cx = Cx {
            view: Some(&self.view),
            link: self.session.link.as_ref().ok(),
            page: &mut Page::Receive,
            window: &mut self.command,
            redraw: self.redraw.as_ref(),
        };
        match (target.content(), event) {
            (Action::Receive(Act::Offer(revision, button)), event) => {
                self.offer.event(revision, button, event, &cx, None)
            }
            (
                Action::Chrome(chrome::Act::NoticesScroll)
                | Action::Receive(Act::Panel(Button::Scroll)),
                event,
            ) => self.scroll.input(event),
            (Action::Chrome(action), Event::Press) => {
                if let Some(command) = self.command_for(action)
                    && let Ok(link) = &self.session.link
                {
                    link.send(command);
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    fn render(&mut self, scene: &mut Scene<Action>, bounds: Rect) -> Option<Duration> {
        self.follow();
        self.faces.begin(scene);
        let settings = &self.view.settings;
        let system_dark = (*self.session.system_theme.borrow()).unwrap_or(true);
        let custom = (settings.theme == Theme::Custom).then_some(&settings.custom_theme);
        let palette = appearance_of(settings.theme, custom, system_dark, settings.accent).0;
        // A non-compositing presenter needs real pixels under the corners.
        scene.quad(bounds, 0., ink(palette.background));
        let radius = if self.square { 0. } else { CORNER };
        let language = i18n::shown(&self.view.languages).language;
        let now = scene.now();
        let age = now.saturating_duration_since(*self.began.get_or_insert(now));
        let period = Duration::from_millis(view::Popup::DURATION_MS);
        let arrival = if settings.reduced_motion || age >= period {
            view::Popup::still()
        } else {
            scene.request_frame_in(Duration::from_millis(16));
            view::Popup::at(age.as_secs_f32() / period.as_secs_f32())
        };
        let mut frame = Frame {
            scene,
            palette,
            language,
            form: view::Form::Wide,
            reduced: settings.reduced_motion,
            bounds,
            faces: &self.faces,
            pictures: &self.pictures,
        };
        let screen = self.stand.monitor.get();
        let scale = frame.scene.system_scale;
        let width = screen
            .map_or(bounds.w, |m| m.size.0 as f32 / scale)
            .min(WIDTH);
        let available = screen.map_or(bounds.h, |m| m.size.1 as f32 / scale);
        let mut measured = Flow {
            x: 0.,
            y: 0.,
            w: width,
            draw: false,
        };
        for card in &self.cards {
            frame.posted(&mut measured, card, arrival.opacity);
        }
        let limit = if self.cards.is_empty() {
            available
        } else {
            available * 0.65
        };
        let layout = frame.offer_layout(&self.offer, width, limit);
        let offer_height = layout.height;
        let height = (offer_height + measured.y).ceil().min(available);
        if !self.square && height > 0. && screen.is_some() {
            self.stand.place(settings.notice_place, (width, height));
        }
        let panel = bounds.at(0., arrival.lift, width, height);
        frame
            .scene
            .hit(panel, Action::Receive(Act::Panel(Button::Carry)));
        frame.offer_bar(
            &mut self.offer,
            panel.band(0., offer_height),
            layout,
            Some(radius),
        );
        if arrival.opacity < 1. {
            frame.scene.veil(
                panel.band(0., offer_height),
                radius,
                ink(palette.background),
                1. - arrival.opacity,
            );
        }
        if !self.cards.is_empty() {
            let place = panel.band(offer_height, panel.h - offer_height);
            frame.scrolled_by(
                place,
                (0., 0.),
                &mut self.scroll,
                Action::Receive(Act::Panel(Button::Scroll)),
                |frame, flow| {
                    if offer_height > 0. {
                        flow.gap(8.);
                    }
                    for card in &self.cards {
                        frame.posted(flow, card, arrival.opacity);
                    }
                    // posted includes the gap after each card. The offer
                    // already reserved the gap above the first one.
                    if offer_height > 0. {
                        flow.gap(-8.);
                    }
                },
            );
        }
        if !self.square {
            frame.scene.window_outline(radius);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popup_uses_logical_size_and_physical_monitor_origin_and_keeps_a_carried_position() {
        let mut screen = xen::Monitor::new((1920, 1080), 1.5);
        let size = (WIDTH, FIRST_HEIGHT);
        assert_eq!(origin(NoticePlace::Top, screen, screen.scale, size), None);
        screen.position = Some((-1920, 100));
        assert_eq!(
            origin(NoticePlace::Top, screen, screen.scale, size),
            Some((-1290, 184))
        );
        let mut stand = Stand {
            scale: screen.scale,
            ..Stand::default()
        };
        stand.monitor.set(Some(screen));
        stand.place(NoticePlace::Bottom, size);
        assert_eq!(stand.command(), Some(WindowCommand::Size(440, 150)));
        assert_eq!(stand.command(), Some(WindowCommand::Position(-1290, 871)));
        stand.position = Some((-1290, 871));
        let bounds = Rect::new(0., 0., WIDTH, FIRST_HEIGHT);
        assert!(!stand.drag(Drag::new(DragPhase::Start, (15., 10.), bounds)));
        assert!(!stand.drag(Drag::new(DragPhase::End, (23., 16.), bounds)));
        assert_eq!(stand.command(), Some(WindowCommand::Position(-1278, 880)));
        stand.place(NoticePlace::Bottom, (WIDTH, 220.));
        assert_eq!(stand.command(), Some(WindowCommand::Size(440, 220)));
        assert_eq!(stand.command(), None);
        stand.place(NoticePlace::Right, (WIDTH, 220.));
        assert_eq!(stand.command(), Some(WindowCommand::Position(-684, 475)));
        assert_eq!(stand.command(), None);
    }
}
