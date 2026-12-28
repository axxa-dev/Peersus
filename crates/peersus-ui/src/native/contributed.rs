//! A page an extension described as elements, laid out and painted by the window. The extension owns what the page says
//! and what a press means; the window places the elements, shows the finished frames of its canvases and sends back what
//! the person did, in the order they did it.
mod controls;
mod drawing;
mod input;
mod layout;
mod menu;
mod observe;
mod paint;
mod reorder;

#[cfg(test)]
pub(super) mod tests;

use self::{
    controls::Controls,
    drawing::Drawings,
    input::{Delivery, InputState, Kind, Targets},
    layout::{Plan, Room},
    menu::Menu,
    observe::{Observers, Window},
    paint::Painter,
};
use super::{
    Action,
    canvas::{Canvases, Metrics},
    flow::{BUTTON, Flow, PageArea, WHEEL_STEP},
    icons,
    lent::Lent,
    shell::{Frame, NAME_WIDTH, Rgb, Tab, ink, mixed},
};
use crate::native::scrollbar::Viewport;
use crate::{Page, glyph, link::Link, navigation::tab_key, theme::Palette, view::View};
use peersus_api::{
    contributions::Placement,
    elements::{Colour, Event, Length, LineOverflow, Node, Observe, PointerPhase, Style, Tone},
};
use peersus_core::{
    model::{Command, PluginInfo},
    plugins::PluginId,
};
use std::{
    collections::HashMap,
    rc::Rc,
    time::{Duration, Instant},
};
use xen::{Description, Editor, Element, ListState, Rect, Role, Scene, Scroll};

const COLUMN_GAP: f32 = 10.;
const ROW_GAP: f32 = 8.;
const FIELD: f32 = 40.;
const SWITCH: (f32, f32) = (40., 22.);
const SWITCH_GAP: f32 = 12.;
const EMBEDDED_HEIGHT: f32 = 360.;
const BUSY: &str = "That page is being used too fast";
const INVALID: &str = "That input was not understood";

/// One copy of a page. An embedded copy never borrows the other copy's keyboard, targets or captures.
#[derive(Default)]
pub(super) struct Pages {
    pub(super) canvases: Canvases,
    route: Option<Route>,
    shown: Option<(PluginId, String, bool)>,
    window: Window,
    delivery: Delivery,
    drawings: Drawings,
    page: Document,
}

/// All state with the lifetime of the currently mounted tree.
#[derive(Default)]
struct Document {
    tree: Option<Rc<Node>>,
    plan: Plan,
    targets: Targets,
    input: InputState,
    controls: Controls,
    observers: Observers,
    menu: Menu,
    notice: Option<&'static str>,
    scroll_by: f32,
}

/// What the pages need of the window besides the scene.
pub(super) struct Guests<'a> {
    pub(super) pages: &'a mut Pages,
    pub(super) lent: &'a mut Lent,
    pub(super) link: Option<&'a Link>,
    pub(super) metrics: Metrics,
}

#[derive(Clone, Copy)]
struct Route {
    instance: u16,
    action: fn(u16, u16) -> Action,
}

impl Pages {
    /// Settings cards each have an instance of their own and dispatch through the card's action.
    pub(super) fn route(&mut self, action: fn(u16, u16) -> Action, instance: u16) {
        self.route = Some(Route { instance, action });
    }

    fn action(&self, index: u16) -> Action {
        match self.route {
            Some(route) => (route.action)(route.instance, index),
            None => Action::Element(index),
        }
    }

    pub(super) fn away(&mut self) {
        self.unmount(false);
    }

    /// A clipped card loses input, observers and readers. Its fields keep the
    /// same target IDs (and unsent edits) until the card is removed.
    pub(super) fn suspend(&mut self) {
        self.unmount(true);
    }

    fn unmount(&mut self, keep_fields: bool) {
        if self.shown.is_some() {
            self.page.targets.begin();
            self.page
                .input
                .cancel_missing(&self.page.targets, &mut self.delivery);
            self.page.observers.depart(&mut self.delivery);
            self.delivery.flush(self.shown.as_ref(), None);
            self.delivery.leave();
            self.shown = None;
            let old = std::mem::take(&mut self.page);
            if keep_fields && !old.controls.fields.is_empty() {
                self.page.targets = old.targets;
                self.page.controls.fields = old.controls.fields;
            } else {
                self.page.targets.next = old.targets.next;
            }
            self.canvases.clear();
            self.drawings.leave();
        }
    }

    #[cfg(test)]
    pub(super) fn said(&self) -> &[Event] {
        &self.delivery.said
    }

    #[cfg(test)]
    pub(super) fn targets_len(&self) -> usize {
        self.page.targets.len()
    }
}

fn chosen_index<'a>(
    pages: impl Iterator<Item = (&'a PluginId, &'a str)>,
    chosen: &Option<(PluginId, String)>,
) -> usize {
    chosen
        .as_ref()
        .and_then(|(plugin, page)| {
            pages
                .into_iter()
                .position(|(id, name)| id == plugin && name == page)
        })
        .unwrap_or_default()
}

fn needs_open_on_mount(node: &Node) -> bool {
    match node {
        Node::Canvas { .. } => true,
        Node::Box { observe, .. }
            if observe.contains(&peersus_api::elements::Observe::Visibility) =>
        {
            true
        }
        _ => node.children().iter().any(needs_open_on_mount),
    }
}

/// The page of an extension that this place of the navigation shows.
fn page_of<'a>(
    view: &'a View,
    open: Page,
    chosen: &Option<(PluginId, String)>,
) -> Option<(&'a PluginId, &'a str)> {
    let pages = crate::navigation::pages_here(view, Placement::Primary);
    let (plugin, page) = match open {
        Page::Contributed(key) => pages
            .into_iter()
            .find(|(plugin, page)| tab_key(plugin.id.as_str(), &page.id) == key),
        Page::Extensions => {
            let shown = chosen_index(
                pages
                    .iter()
                    .map(|(plugin, page)| (&plugin.id, page.id.as_str())),
                chosen,
            );
            pages.into_iter().nth(shown)
        }
        _ => None,
    }?;
    Some((&plugin.id, &page.id))
}

/// Through what only wraps another element.
fn unwrapped(node: &Node) -> &Node {
    match node {
        Node::Interval { child, .. } | Node::Tip { child, .. } => unwrapped(child),
        node => node,
    }
}

fn style_of(node: &Node) -> Option<&Style> {
    match unwrapped(node) {
        Node::Box { style, .. } | Node::Canvas { style, .. } | Node::View { style, .. } => {
            Some(style)
        }
        _ => None,
    }
}

/// Placed over its parent rather than after its siblings.
fn floats(node: &Node) -> bool {
    style_of(node).is_some_and(|style| style.overlay || style.at.is_some())
}

/// Drawn over its siblings and pressed before them, wherever it stands among them. One that only has a place of its own
/// (`at`) keeps its turn: what comes after it lies over it.
fn raised(node: &Node) -> bool {
    style_of(node).is_some_and(|style| style.overlay)
}

/// The share of the room left along its parent's direction that this child asks for.
fn share(node: &Node, horizontal: bool) -> Option<f32> {
    let style = style_of(node)?;
    match if horizontal {
        style.width
    } else {
        style.height
    } {
        Length::Flex(weight) => Some(f32::from(weight)),
        _ => None,
    }
}

/// A hundredth of a percent of `room`.
fn part(room: f32, percent: u16) -> f32 {
    room * f32::from(percent) / 10_000.
}

/// The ink of a scrim and how much of what is under it is hidden, out of 255.
const SCRIM: Rgb = (0, 0, 0);
const SCRIM_ALPHA: f32 = 180.;

fn colour(palette: Palette, colour: Colour, ground: Rgb) -> Option<Rgb> {
    Some(match colour {
        Colour::Transparent => return None,
        Colour::Surface => palette.surface,
        Colour::Raised => palette.raised,
        Colour::Text => palette.text,
        Colour::Muted => palette.muted,
        Colour::Border => palette.border,
        Colour::Scrim => mixed(SCRIM, ground, SCRIM_ALPHA),
        Colour::Accent => palette.receive,
        Colour::Success => palette.good,
        Colour::Danger => palette.bad,
    })
}

/// The words of a text as they stand in `width`: wrapped, and cut with an ellipsis after the lines its extension keeps.
/// A text kept on one line that would glide is cut the same way while it does not.
fn laid<'t>(
    face: &xen::Typeface,
    text: &'t str,
    size: f32,
    width: f32,
    lines: Option<u8>,
    overflow: LineOverflow,
) -> std::borrow::Cow<'t, str> {
    match (overflow, lines) {
        (LineOverflow::Ellipsis, None) => face.wrap(text, size, width),
        (LineOverflow::Ellipsis, Some(lines)) => face.clamp(text, size, width, usize::from(lines)),
        _ => face.clamp(text, size, width, 1),
    }
}

pub(super) const MENU_GAP: f32 = 4.;
pub(super) const MENU_PADDING: f32 = 6.;
const MENU_ROW: f32 = 48.;
const MENU_SIDE: f32 = 12.;

/// The pages the shared place can show, where there is more than one to choose from, and the one it shows.
pub(super) struct Switcher<'a> {
    pages: Vec<(&'a PluginInfo, &'a peersus_api::contributions::Page)>,
    shown: usize,
}

impl<'a> Switcher<'a> {
    pub(super) fn of(
        view: &'a View,
        open: Page,
        chosen: &Option<(PluginId, String)>,
    ) -> Option<Self> {
        if open != Page::Extensions {
            return None;
        }
        let pages = crate::navigation::pages_here(view, Placement::Primary);
        let shown = chosen_index(
            pages
                .iter()
                .map(|(plugin, page)| (&plugin.id, page.id.as_str())),
            chosen,
        );
        (pages.len() > 1).then_some(Self { pages, shown })
    }

    /// The pages that are not the one shown, each with its place among all of them.
    fn others(&self) -> impl Iterator<Item = (usize, &'a peersus_api::contributions::Page)> + '_ {
        let pages = self.pages.iter().enumerate();
        pages
            .filter(|(index, _)| *index != self.shown)
            .map(|(index, (_, page))| (index, *page))
    }
}

impl Frame<'_> {
    /// The shared place while it is the open one: the page it shows, and a mark that it lists others.
    pub(super) fn switcher(
        &mut self,
        cell: Rect,
        dense: bool,
        switcher: &Switcher<'_>,
        reading: Option<(Action, std::time::Instant)>,
    ) -> Rect {
        let Some((_, page)) = switcher.pages.get(switcher.shown) else {
            return cell;
        };
        let tab = Tab {
            action: Action::Chooser,
            icon: glyph::known_or_generic(page.icon.as_deref()),
            caption: &page.label,
            accent: Page::Extensions.accent(&self.palette),
            active: true,
            more: true,
        };
        self.navigation_place(cell, tab, dense, reading)
    }

    /// A shared navigation menu, on whichever side of its anchor has room.
    pub(super) fn choices(&mut self, anchor: Rect, switcher: &Switcher<'_>) {
        menu::pages(self, anchor, switcher);
    }
}

fn cell_width(width: f32, cells: usize) -> f32 {
    ((width - ROW_GAP * cells.saturating_sub(1) as f32) / cells.max(1) as f32).max(0.)
}

impl Frame<'_> {
    /// One extension's page in a settings card. Measuring a card starts no reader and sends no event.
    pub(super) fn embedded(
        &mut self,
        view: &View,
        flow: &mut Flow,
        plugin: &PluginId,
        page: &str,
        pages: &mut Pages,
        link: Option<&Link>,
    ) {
        let incoming = tree(view, plugin, page);
        let room = Room {
            width: flow.w,
            height: Some(EMBEDDED_HEIGHT),
            embedded: true,
        };
        let metrics = super::canvas::metrics(
            f64::from(self.scene.system_scale * self.scene.ui_scale),
            self.palette,
        );
        if !flow.draw {
            let height = incoming
                .filter(|node| pages.admissible(node))
                .map_or(32., |node| {
                    if pages.page.tree.as_deref() != Some(node) {
                        let mut measuring = Plan::default();
                        measuring.measure(self, node, room, view);
                        return measuring.height();
                    }
                    pages.page.plan.measure(self, node, room, view);
                    pages.page.plan.height()
                });
            flow.take(height);
            return;
        }
        let node = pages.mount(self, view, link, (plugin, page), incoming);
        let mut plan = std::mem::take(&mut pages.page.plan);
        let height = node.as_deref().map_or(32., |node| {
            plan.measure(self, node, room, view);
            plan.height()
        });
        let rect = flow.take(height);
        let mut painter = Painter::new(self, pages, None, &plan, view, link, metrics, rect);
        painter.document(node.as_deref(), rect, rect);
        painter.finish(node.as_deref());
        pages.page.plan = plan;
    }

    /// An extension can fill the clear room or scroll a longer document behind the bar.
    pub(super) fn contributed(
        &mut self,
        open: Page,
        view: &View,
        area: PageArea,
        scroll: &mut Viewport,
        guests: Guests<'_>,
        chosen: &Option<(PluginId, String)>,
    ) -> super::flow::PageRange {
        let Guests {
            pages,
            lent,
            link,
            metrics,
        } = guests;
        let Some((plugin, page)) = page_of(view, open, chosen) else {
            pages.away();
            return Default::default();
        };
        let incoming = tree(view, plugin, page);
        let node = pages.mount(self, view, link, (plugin, page), incoming);
        let margin = (
            self.form.page_side_margin(),
            self.form.page_vertical_padding(),
        );
        let rect = area.clear();
        let body = rect.inset(margin.0, margin.1);
        let mut plan = std::mem::take(&mut pages.page.plan);
        if let Some(node) = node.as_deref() {
            plan.measure(
                self,
                node,
                Room {
                    width: body.w,
                    height: Some(body.h),
                    embedded: false,
                },
                view,
            );
        }
        let fills = node.as_deref().is_some_and(|node| {
            style_of(node).is_some_and(|s| {
                matches!(s.height, Length::Flex(_) | Length::Percent(_)) && !s.scroll
            })
        });
        let mut origin = body;
        let mut clip = self.scene.visible(area.viewport);
        let mut range = Default::default();
        if !fills && node.is_some() {
            if pages.page.scroll_by != 0. {
                scroll.scroll(Scroll::Pixels(std::mem::take(&mut pages.page.scroll_by)));
            }
            let height = area.top + plan.height() + 2. * margin.1 + area.bottom;
            scroll.fit(area.viewport.h, height, self.wheel_step());
            scroll.follow(rect);
            // Register the document's own scroller first. Nested registrations take precedence.
            self.watch_scroll(area.viewport, Action::PageScroll);
            scroll.content(
                self.scene,
                area.viewport,
                height,
                self.wheel_step(),
                Action::PageScroll,
                |scene, moved| {
                    origin.y = moved.y + area.top + margin.1;
                    clip = scene.visible(area.viewport);
                },
            );
            range = (&*scroll).into();
        } else if fills {
            clip = clip.intersect(body);
        }
        let lent = Some(lent);
        let before = self.faces.written.take();
        let mut painter = Painter::new(self, pages, lent, &plan, view, link, metrics, rect);
        painter.document(node.as_deref(), origin, clip);
        painter.finish(node.as_deref());
        if !fills && node.is_some() {
            self.keep_written(scroll, rect, before);
            self.scrollbar(area.viewport, scroll, Action::PageScroll);
        }
        pages.page.plan = plan;
        range
    }
}

fn tree<'a>(view: &'a View, plugin: &PluginId, page: &str) -> Option<&'a Node> {
    view.page_views
        .iter()
        .find(|shown| &shown.plugin == plugin && shown.page == page)
        .map(|shown| &shown.view)
}

impl Pages {
    fn admissible(&self, node: &Node) -> bool {
        self.page.tree.as_deref() == Some(node) || layout::checked(node)
    }

    /// Open goes into the same bounded FIFO as measurements and input, before the first of either.
    fn mount(
        &mut self,
        frame: &mut Frame<'_>,
        view: &View,
        link: Option<&Link>,
        (plugin, page): (&PluginId, &str),
        incoming: Option<&Node>,
    ) -> Option<Rc<Node>> {
        let before = self
            .shown
            .as_ref()
            .and_then(|(old, of, had)| (old == plugin && of == page).then_some(*had));
        if before.is_none() {
            self.away();
            self.shown = Some((plugin.clone(), page.to_owned(), incoming.is_some()));
            self.page
                .observers
                .mount(view, plugin, page, self.canvases.redraw());
        } else if let Some((_, _, had)) = self.shown.as_mut() {
            *had = incoming.is_some();
        }
        self.window.update(frame, link, self.canvases.redraw());
        self.delivery
            .begin(self.window.now(), link, self.canvases.redraw());
        self.page.notice = self.delivery.problem();
        self.page
            .input
            .begin(frame.scene, view.settings.reduced_motion);
        self.page.observers.begin();
        self.page.targets.begin();
        self.page.controls.begin();
        self.page.menu.begin();
        let changed = self.page.tree.as_deref() != incoming;
        if changed && incoming.is_some_and(|node| !layout::checked(node)) {
            self.page.notice = Some(INVALID);
            return None;
        }
        if before != Some(false) && incoming.is_none()
            || before.is_none() && incoming.is_some_and(needs_open_on_mount)
        {
            self.delivery.emit(Event::Open);
        }
        let ready =
            self.drawings
                .begin(frame, view, plugin, incoming, link, self.canvases.redraw());
        if incoming.is_none() {
            self.page.tree = None;
        } else if ready && changed {
            self.page.plan.invalidate();
            self.page.tree = incoming.cloned().map(Rc::new);
        }
        self.page.tree.clone()
    }
}
