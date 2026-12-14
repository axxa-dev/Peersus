//! Extension pages are discovered from their declarations. The frontend renders generic API
//! elements; extensions supply their content, styling and interaction logic.
use crate::{
    PublishedView,
    field::Profile,
    i18n,
    link::Link,
    render_budget::{Paint as BudgetPaint, Phase as DrawPhase, RenderBudgets},
    theme::Palette,
    tutorial::Anchor,
    view::View,
};
use freya::animation::*;
use freya::engine::prelude::{
    Canvas, Paint, PaintCap, PaintJoin, PaintStyle, SkColor, SkPath, SkRect,
};
use freya::prelude::*;
use peersus_api::{
    contributions::{Page, Placement, Surface},
    elements::{
        Colour, Event, Length, LineOverflow, Node, Observe, Placed, PointerPhase, Shape, Style,
        Tone,
    },
    platform::OperatingSystem,
};
use peersus_core::{
    model::{Command, PluginInfo, PluginStatus, Standing},
    plugins::PluginId,
};
use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

fn extension_has_pages(plugin: &PluginInfo) -> bool {
    plugin.agreed && plugin.standing == Standing::Ready && plugin.status == PluginStatus::Running
}

fn page_is_here(page: &Page, here: Option<OperatingSystem>) -> bool {
    page.surface.is_some()
        && (page.platforms.is_empty() || here.is_some_and(|os| page.platforms.contains(&os)))
}

/// The pages of running extensions placed at `placement` on this system, in the order of the
/// extensions and of their pages. Nothing of an extension whose agreement the person has not accepted (`agreed`) is shown.
pub fn pages_here(view: &View, placement: Placement) -> Vec<(&PluginInfo, &Page)> {
    let here = OperatingSystem::current();
    view.plugins
        .iter()
        .filter(|plugin| extension_has_pages(plugin))
        .flat_map(|plugin| {
            plugin
                .manifest
                .contributions
                .pages
                .iter()
                .filter(|page| page.placement == placement && page_is_here(page, here))
                .map(move |page| (plugin, page))
        })
        .collect()
}

/// What is drawn for one extension page, whatever placed it.
#[derive(PartialEq)]
pub struct Body {
    pub link: Link,
    pub view: PublishedView,
    pub plugin: PluginInfo,
    pub page: Page,
    pub palette: Palette,
    pub pictures: crate::shelf::Held,
    /// Drawn inside a card (a page placed in Settings) rather than as a whole page: it is as tall as its content. A whole
    /// page is drawn inside the application's page frame, as the application's own pages are.
    pub embedded: bool,
}

impl Component for Body {
    fn render(&self) -> impl IntoElement {
        let content = elements(
            &self.link,
            &self.view,
            &self.plugin,
            &self.page,
            &self.pictures,
            self.palette,
            self.embedded,
        );
        if self.embedded {
            content
        } else {
            page_column(fills_the_room(&self.view, &self.plugin, &self.page))
                .child(content)
                .into_element()
        }
    }
}

/// The content of one extension page: the elements its extension drew, as the owner checked them.
fn elements(
    link: &Link,
    view: &View,
    plugin: &PluginInfo,
    page: &Page,
    pictures: &crate::shelf::Held,
    palette: Palette,
    embedded: bool,
) -> Element {
    match page.surface {
        Some(Surface::Elements) => Elements {
            link: link.clone(),
            plugin: plugin.id.clone(),
            page: page.id.clone(),
            measurement_page: measurement_page(&plugin.manifest.contributions.pages, page),
            view: page_view(view, plugin, page),
            avatars: Avatars::of(view),
            pictures: pictures.clone(),
            palette,
            embedded,
        }
        .into_element(),
        None => rect().into_element(),
    }
}

// A placement has its own event address, but an embedded copy and its primary copy
// measure the same template. Restore the visible copy's dimensions when its sibling unmounts.
fn measurement_page(pages: &[Page], page: &Page) -> String {
    if page.source.is_some() {
        let mut templates = pages.iter().filter(|p| {
            p.placement == Placement::Settings
                && p.source == page.source
                && p.surface == page.surface
                && p.platforms == page.platforms
                && p.capability == page.capability
        });
        if let Some(template) = templates.next()
            && templates.next().is_none()
        {
            return template.id.clone();
        }
    }
    page.id.clone()
}

/// What the extension last drew for its page, if anything.
fn page_view(view: &View, plugin: &PluginInfo, page: &Page) -> Option<Node> {
    view.page_views
        .iter()
        .find(|shown| shown.plugin == plugin.id && shown.page == page.id)
        .map(|shown| shown.view.clone())
}

/// Whether a whole page fills the room under the header instead of being as tall as its content (a pad, a canvas).
fn fills_the_room(view: &View, plugin: &PluginInfo, page: &Page) -> bool {
    page_view(view, plugin, page).is_some_and(|node| shares_the_room(&as_page(&node)))
}

/// What a whole contribution is laid out in. A page that fills the room is as tall as the viewport less the document's
/// padding and the window bar's clearance, so it fits without the document scrolling.
fn page_column(fills: bool) -> Rect {
    rect().width(Size::fill()).maybe(fills, |column| {
        let height = try_consume_context::<PageRoom>()
            .and_then(|room| (*room.room.read()).map(|area| Size::px(area.filling_height)))
            .unwrap_or_else(Size::fill);
        column.height(height).content(Content::flex())
    })
}

/// The page chosen in the one place of the main navigation the extensions' pages share when the person chose so
/// (`extension_pages_together`). Which one is chosen in the header, in the Extensions place ([`Chooser`]); the choice is kept by
/// whoever draws both, so leaving the place and coming back keeps it, and a choice whose page went away falls to the first.
#[derive(PartialEq)]
pub struct Shared {
    pub link: Link,
    pub view: PublishedView,
    pub palette: Palette,
    pub pictures: crate::shelf::Held,
    /// The chosen page, by its extension and its own id.
    pub chosen: Option<(PluginId, String)>,
}

impl Component for Shared {
    fn render(&self) -> impl IntoElement {
        let pages = pages_here(&self.view, Placement::Primary);
        let shown = chosen_index(
            pages
                .iter()
                .map(|(plugin, page)| (&plugin.id, page.id.as_str())),
            &self.chosen,
        );
        let Some((plugin, page)) = pages.get(shown) else {
            return rect().into_element();
        };
        page_column(fills_the_room(&self.view, plugin, page))
            .child(elements(
                &self.link,
                &self.view,
                plugin,
                page,
                &self.pictures,
                self.palette,
                false,
            ))
            .into_element()
    }
}

/// One page the shared place can show, as the chooser lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub plugin: peersus_core::plugins::PluginId,
    pub page: String,
    pub label: String,
    pub icon: Option<String>,
}

/// The pages the shared place can show, in the order of the extensions and of their pages.
pub fn choices(view: &View) -> Vec<Choice> {
    pages_here(view, Placement::Primary)
        .into_iter()
        .map(|(plugin, page)| Choice {
            plugin: plugin.id.clone(),
            page: page.id.clone(),
            label: page.label.clone(),
            icon: page.icon.clone(),
        })
        .collect()
}

/// Which of `pages` is shown: the chosen one while it is there, else the first.
fn chosen_index<'a>(
    pages: impl Iterator<Item = (&'a peersus_core::plugins::PluginId, &'a str)>,
    chosen: &Option<(peersus_core::plugins::PluginId, String)>,
) -> usize {
    chosen
        .as_ref()
        .and_then(|(plugin, page)| {
            pages
                .enumerate()
                .find(|(_, (p, g))| *p == plugin && *g == page.as_str())
                .map(|(index, _)| index)
        })
        .unwrap_or(0)
}

/// The one way to choose which extension page the shared place shows: the chosen page's picture and name in the open
/// Extensions tab on a desktop, or beside the application's mark on a phone, and under it, once pressed, a menu of the others, as a device is chosen on a page. Only drawn while
/// the shared place is open and has more than one page.
#[derive(PartialEq)]
pub struct Chooser {
    pub choices: Vec<Choice>,
    pub chosen: Option<(PluginId, String)>,
    pub on_choose: EventHandler<(PluginId, String)>,
    pub on_toggle: Option<EventHandler<bool>>,
    pub palette: Palette,
    pub prefer_above: bool,
    /// Picture over name, for a place in a phone's bar of places; beside it in a desktop tab.
    pub stacked: bool,
}

impl Component for Chooser {
    fn render(&self) -> impl IntoElement {
        let selected = chosen_index(
            self.choices
                .iter()
                .map(|choice| (&choice.plugin, choice.page.as_str())),
            &self.chosen,
        );
        let choices = self.choices.clone();
        let choose = self.on_choose.clone();
        Switcher {
            options: self
                .choices
                .iter()
                .map(|choice| (choice.label.clone(), choice.icon.clone()))
                .collect(),
            selected,
            palette: self.palette,
            prefer_above: self.prefer_above,
            stacked: self.stacked,
            on_choose: EventHandler::new(move |index: usize| {
                if let Some(choice) = choices.get(index) {
                    choose.call((choice.plugin.clone(), choice.page.clone()));
                }
            }),
            on_toggle: self.on_toggle.clone(),
        }
    }
}

/// Shared visual switcher. Only a caller's callback decides what selecting a page does.
#[derive(PartialEq)]
pub(crate) struct Switcher {
    pub(crate) options: Vec<(String, Option<String>)>,
    pub(crate) selected: usize,
    pub(crate) palette: Palette,
    pub(crate) prefer_above: bool,
    pub(crate) stacked: bool,
    pub(crate) on_choose: EventHandler<usize>,
    pub(crate) on_toggle: Option<EventHandler<bool>>,
}

impl Component for Switcher {
    fn render(&self) -> impl IntoElement {
        let palette = self.palette;
        let mut open = use_state(|| false);
        let informed = self.on_toggle.clone();
        let toggle = EventHandler::new(move |show: bool| {
            open.set_if_modified(show);
            if let Some(informed) = &informed {
                informed.call(show);
            }
        });
        crate::back::use_back(open(), {
            let toggle = toggle.clone();
            EventHandler::new(move |()| toggle.call(false))
        });
        let placing = use_placing();
        let shown = self.selected;
        let face = |(label_text, icon): &(String, Option<String>)| {
            rect()
                .horizontal()
                .spacing(8.)
                .cross_align(Alignment::center())
                .child(crate::glyph::picture_on(
                    crate::glyph::known_or_generic(icon.as_deref()),
                    crate::glyph::BAR,
                    palette.send,
                    palette.text,
                    palette.surface,
                ))
                .child(crate::sliding_line::scroll(
                    label()
                        .text(label_text.clone())
                        .color(palette.text)
                        // A page's name may be 80 characters: it is cut, never wider than the header's piece.
                        .max_width(Size::px(160.)),
                ))
        };
        let Some(current) = self.options.get(shown) else {
            return rect().into_element();
        };
        let button = Button::new()
            .on_pointer_down(|e: freya::prelude::Event<PointerEventData>| e.stop_propagation())
            .on_press({
                let toggle = toggle.clone();
                move |_| {
                    let showing = *open.peek();
                    toggle.call(!showing);
                }
            })
            .child(if self.stacked {
                let (label_text, icon) = current;
                rect()
                    .center()
                    .spacing(4.)
                    .child(crate::glyph::picture_on(
                        crate::glyph::known_or_generic(icon.as_deref()),
                        crate::glyph::BAR,
                        palette.send,
                        palette.text,
                        palette.surface,
                    ))
                    .child(
                        rect()
                            .horizontal()
                            .spacing(2.)
                            .cross_align(Alignment::center())
                            .child(crate::sliding_line::scroll(
                                label()
                                    .text(label_text.clone())
                                    .color(palette.text)
                                    .font_size(11.)
                                    // One share of the bar of places: cut, read whole by sliding.
                                    .max_width(Size::px(56.)),
                            ))
                            .child(label().text("▾").color(palette.muted).font_size(11.)),
                    )
            } else {
                face(current).child(label().text("▾").color(palette.muted))
            });
        // The menu holds the OTHER pages: the one shown is already on the button, and choosing it again would go nowhere.
        let menu = open().then(|| {
            let mut menu = menu_rows();
            let others = self
                .options
                .iter()
                .enumerate()
                .filter(|(index, _)| *index != shown);
            let mut count = 0;
            for (index, choice) in others {
                let on_choose = self.on_choose.clone();
                let toggle = toggle.clone();
                let row = Button::new()
                    .width(Size::fill_minimum())
                    .on_press(move |_| {
                        on_choose.call(index);
                        toggle.call(false);
                    })
                    .child(rect().width(Size::fill()).child(face(choice)));
                menu = menu.child(row);
                count += 1;
            }
            (menu, count)
        });
        dropdown(
            button,
            menu,
            self.prefer_above,
            // In a bar of places the button is one share of the bar: the menu is placed in the window, as wide as its names.
            self.stacked,
            palette,
            placing,
            Some((Anchor::SwitcherButton, Anchor::SwitcherMenu)),
        )
    }
}

/// The page's last layout in logical window pixels. A chooser outside this context (the
/// dock's own chooser) can use the window, not the page's inset menu bounds.
#[derive(Clone, Copy)]
pub(crate) struct PageRoom {
    pub(crate) room: State<Option<PageArea>>,
    pub(crate) wide: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct PageArea {
    pub(crate) menu_bounds: [f32; 4],
    pub(crate) filling_height: f32,
}

/// What a chooser measured of itself, to place its menu: its button, and the rows of its menu once they were laid out, in the
/// window's logical pixels.
#[derive(Clone, Copy)]
pub(crate) struct Placing {
    button: State<Option<[f32; 4]>>,
    rows: State<Option<(f32, f32)>>,
}

/// The state a chooser keeps for [`dropdown`]; called in every render of the chooser, open or not.
pub(crate) fn use_placing() -> Placing {
    Placing {
        button: use_state(|| None),
        rows: use_state(|| None),
    }
}

/// Between a chooser's button and its menu.
const MENU_GAP: f32 = 4.;
/// The padding inside a menu's frame, around its rows.
const MENU_PADDING: f32 = 6.;
/// How tall a menu's row is guessed to be before the menu was laid out once: a button and the space under it.
const MENU_ROW: f32 = 48.;

/// Where a menu opens, decided by [`menu_place`].
#[derive(Clone, Copy, Debug, PartialEq)]
struct MenuPlace {
    /// Over the button rather than under it.
    above: bool,
    /// Its right edge on the button's right edge rather than its left edge on the button's left edge.
    from_right: bool,
    /// The most it may be tall, when it does not fit whole on the side it opens to: it is scrolled within that.
    most_height: Option<f32>,
}

/// Where a menu of `size` (width, height) opens for a button at `button`, inside `room`, all `[left, top, right, bottom]` in
/// the same pixels: under the button when it fits there, over it when it fits there and not under it; the page's wish
/// (`prefer_above`, a chooser at its foot) only decides which of the two is tried first. When it fits on neither side it
/// opens on the side with more room and is never taller than that room. It starts at the button's left edge, unless that
/// would carry it out of the room's right edge and ending at the button's right edge does not carry it out of the left one.
fn menu_place(button: [f32; 4], size: (f32, f32), room: [f32; 4], prefer_above: bool) -> MenuPlace {
    let over = button[1] - room[1] - MENU_GAP;
    let under = room[3] - button[3] - MENU_GAP;
    let fits = |space: f32| space >= size.1;
    let above = if prefer_above {
        fits(over) || (!fits(under) && over > under)
    } else {
        !fits(under) && (fits(over) || over > under)
    };
    let space = if above { over } else { under };
    MenuPlace {
        above,
        from_right: button[0] + size.0 > room[2] && button[2] - size.0 >= room[0],
        most_height: (!fits(space)).then_some(space.max(0.)),
    }
}

/// A chooser: its button and, while it is open, its menu (the frame from [`menu_frame`] with its rows, and how many rows).
/// The menu opens over the page, out of every piece it is in, where [`menu_place`] finds room for it in the page frame
/// ([`PageRoom`]) or the window, wherever the chooser is on whatever page. It hangs from a box of no height on the button's
/// top or bottom edge, so how tall the chooser's own box is laid out never moves it. Until the menu was laid out once its
/// size is guessed from its rows; the measure then places it again.
pub(crate) fn dropdown(
    button: impl IntoElement,
    menu: Option<(Rect, usize)>,
    prefer_above: bool,
    wide: bool,
    palette: Palette,
    placing: Placing,
    anchors: Option<(Anchor, Anchor)>,
) -> Element {
    let Placing {
        button: mut measured_button,
        rows: mut measured_rows,
    } = placing;
    let (button_anchor, menu_anchor) = anchors.unzip();
    let observe = button_anchor
        .as_ref()
        .and_then(|anchor| anchor.measure(CornerRadius::default()));
    let button = rect()
        .on_sized(move |e: freya::prelude::Event<SizedEventData>| {
            let area = [
                e.area.min_x(),
                e.area.min_y(),
                e.area.max_x(),
                e.area.max_y(),
            ];
            if *measured_button.peek() != Some(area) {
                measured_button.set(Some(area));
            }
            if let Some(observe) = &observe {
                observe.call(e);
            }
        })
        .child(button);
    let button = button.map(button_anchor, |button, anchor| anchor.tag(button));
    let Some((rows, count)) = menu else {
        // Closed: the next opening measures its rows again, which may have changed meanwhile.
        measured_rows.set_if_modified(None);
        return rect().child(button).into_element();
    };
    let window = Platform::get().current_window();
    let root = *window.root_size.read();
    let page = try_consume_context::<PageRoom>();
    let bounded = page.is_some_and(|page| page.wide);
    let room = page
        .and_then(|page| (*page.room.read()).map(|area| area.menu_bounds))
        .unwrap_or([0., 0., root.width, root.height]);
    let original = (*measured_button.read()).unwrap_or([0., 0., 0., 0.]);
    let mut at = original;
    if bounded {
        // The scroller still paints under the dock; a floating list must not follow a
        // button into that band. Hang it off the closest edge of the usable page instead.
        at[1] = at[1].clamp(room[1], room[3]);
        at[3] = at[3].clamp(room[1], room[3]);
    }
    let size = (*measured_rows.read())
        .map(|(width, height)| (width + 2. * MENU_PADDING, height + 2. * MENU_PADDING))
        .unwrap_or((
            at[2] - at[0],
            count.max(1) as f32 * MENU_ROW + 2. * MENU_PADDING,
        ));
    let place = menu_place(at, size, room, prefer_above);
    let available = if place.above {
        at[1] - room[1] - MENU_GAP
    } else {
        room[3] - at[3] - MENU_GAP
    };
    if bounded && available <= 2. * MENU_PADDING {
        return rect().child(button).into_element();
    }
    let height = size.1.min(place.most_height.unwrap_or(f32::MAX));
    // More rows than the room holds: they scroll in a view exactly as tall as the room (a view of no height of its own in a frame
    // sized by its content took the height of one or two rows) and exactly as wide as the rows were laid out unscrolled (a view of
    // no width of its own spread them over the whole window). Until they were laid out once, unscrolled, they are not scrolled,
    // and only that layout is kept as their size.
    let scrolled = place
        .most_height
        .zip(*measured_rows.read())
        .map(|(most, (width, _))| (most, width));
    let measuring = scrolled.is_none();
    let rows = rows.on_sized(move |e: freya::prelude::Event<SizedEventData>| {
        let size = (e.area.width(), e.area.height());
        if measuring && *measured_rows.peek() != Some(size) {
            measured_rows.set(Some(size));
        }
    });
    let content: Element = match scrolled {
        Some((most, width)) => ScrollView::new()
            .width(Size::px(width))
            .height(Size::px((most - 2. * MENU_PADDING).max(0.)))
            .child(rows)
            .into(),
        None => rows.into(),
    };
    let mut hang = Position::new_absolute();
    hang = if place.above {
        hang.bottom(MENU_GAP + original[1] - at[1])
    } else {
        hang.top(MENU_GAP + at[3] - original[3])
    };
    hang = if place.from_right {
        hang.right(0.)
    } else {
        hang.left(0.)
    };
    let frame = rect()
        .layer(if bounded {
            crate::window_chrome::PAGE_POPUP_LAYER
        } else {
            Layer::Overlay
        })
        .maybe(bounded, |el| {
            // Bound even the frame in which the rows' actual height is first measured.
            el.overflow(Overflow::Clip)
                .max_height(Size::px(if wide && place.above {
                    height
                } else {
                    available
                }))
        })
        .padding(MENU_PADDING)
        .corner_radius(12.)
        .background(palette.raised)
        .border(
            Border::new()
                .fill(palette.border)
                .width(1.)
                .alignment(BorderAlignment::Inner),
        )
        .child(content);
    let frame = frame.map(menu_anchor, |frame, anchor| anchor.mark(frame));
    if wide {
        // Placed in the window from where the button was measured, and not hung from a box as wide as the button: the room of a box
        // is all the width its rows may take, and the rows of this menu are as wide as their names, which a button is not.
        let left = if place.from_right {
            at[2] - size.0
        } else {
            at[0]
        };
        let top = if place.above {
            at[1] - MENU_GAP - height
        } else {
            at[3] + MENU_GAP
        };
        // A positioned box is still laid out in its parent's room: the frame hangs from a strip as wide as the window, so that its
        // rows are as wide as their words and not as the piece the chooser is in.
        let frame = frame.position(Position::new_absolute().left(left.clamp(
            room[0] + 2. * MENU_GAP,
            (room[2] - size.0 - 2. * MENU_GAP).max(room[0] + 2. * MENU_GAP),
        )));
        let strip = rect()
            .position(Position::new_global().left(0.).top(top.max(room[1])))
            .width(Size::window_percent(100.))
            .height(Size::px(0.))
            .child(frame);
        return rect().child(button).child(strip).into_element();
    }
    // As wide as the button, never `fill`: a box that fills makes the chooser as wide as all the room it is given, which in the
    // header pushed the places and the window's buttons over each other while the menu was open.
    let anchor = rect()
        .width(Size::px((at[2] - at[0]).max(0.)))
        .height(Size::px(0.))
        .child(frame.position(hang));
    let chooser = rect();
    if place.above {
        chooser.child(anchor).child(button)
    } else {
        chooser.child(button).child(anchor)
    }
    .into_element()
}

/// A chooser of a page (the devices, a choice of the extension's): its menu placed in the window over everything of the page,
/// never clipped by the piece or the scrolled list the chooser is in, on whichever side of the button has room (the page's wish
/// only decides which is tried first), and scrolled within that room when it holds more rows than fit. While it is open a layer
/// as large as the window lies under it: a press anywhere else closes it, as Back and Escape do.
pub(crate) fn page_chooser(
    button: impl IntoElement,
    menu: Option<(Rect, usize)>,
    prefer_above: bool,
    palette: Palette,
    placing: Placing,
    mut open: State<bool>,
) -> Element {
    let wide = try_consume_context::<PageRoom>().is_some_and(|page| page.wide);
    let close = EventHandler::new(move |()| open.set(false));
    #[cfg(not(target_os = "android"))]
    crate::window_chrome::use_page_backdrop_dismissal(wide && open(), close.clone());
    let shown = menu.is_some() && open();
    let chooser = dropdown(button, menu, prefer_above, true, palette, placing, None);
    if !shown {
        return chooser;
    }
    rect()
        .child(
            rect()
                .layer(if wide {
                    crate::window_chrome::PAGE_POPUP_BACKDROP_LAYER
                } else {
                    Layer::Overlay
                })
                .position(Position::new_global().top(0.).left(0.))
                .width(Size::window_percent(100.))
                .height(Size::window_percent(100.))
                .on_press(move |_| close.call(())),
        )
        .child(chooser)
        .into_element()
}

/// The rows of a chooser's menu, the same for every chooser of the application; [`dropdown`] puts them in their frame.
pub(crate) fn menu_rows() -> Rect {
    // Laid out to fit its rows, each as wide as the widest: one column of equal rows, not a ragged edge.
    rect().spacing(4.).content(Content::fit())
}

/// The application's word for how a device is reachable, and its colour: the same the device cards say.
fn presence_of(
    palette: Palette,
    presence: peersus_api::elements::Presence,
) -> (&'static str, (u8, u8, u8)) {
    use peersus_api::elements::Presence as Said;
    palette.of_presence(&match presence {
        Said::Online => crate::view::Presence::Online,
        Said::Sleeping => crate::view::Presence::Sleeping,
        Said::Offline => crate::view::Presence::Offline,
    })
}

/// The words a refused device of a chooser says instead of how it is reachable.
fn refusal_words(refusal: peersus_api::elements::Refusal) -> Option<&'static str> {
    use peersus_api::elements::Refusal;
    match refusal {
        Refusal::Presence => None,
        Refusal::NotAllowed => Some("NOT ALLOWED"),
        Refusal::NotThere => Some("NOT READY THERE"),
        Refusal::NoStatus => Some("NO STATUS"),
        Refusal::StatusNotAllowed => Some("STATUS NOT ALLOWED"),
    }
}

/// A page's device chooser, drawn by the application from what the owner filled in: the chosen device's picture and name in a frame,
/// and, once pressed, the application's menu of the devices, the refused ones dimmed with the word for why. Only a device that can
/// be chosen sends anything, and what it sends is the owner's key, which the owner turns into the extension's own name for it.
#[derive(PartialEq)]
struct DevicesNode {
    id: String,
    chosen: Option<String>,
    show: peersus_api::elements::Show,
    above: bool,
    this_device: bool,
    entries: Vec<peersus_api::elements::DeviceEntry>,
    palette: Palette,
    context: Context,
}

impl Component for DevicesNode {
    fn render(&self) -> impl IntoElement {
        use peersus_api::elements::{DeviceEntry, Presence};
        let palette = self.palette;
        let mut open = use_state(|| false);
        crate::back::use_back(open(), EventHandler::new(move |()| open.set(false)));
        let placing = use_placing();
        let context = &self.context;
        let show = self.show;
        // This device, by its own picture and name, as the first row: it is always there and reachable, so it says no word.
        let own = self.this_device.then(|| DeviceEntry {
            device: peersus_api::elements::THIS_DEVICE.to_owned(),
            name: context.avatars.name.clone(),
            presence: Presence::Online,
            statuses: Vec::new(),
            refused: None,
        });
        // Picture and name always; the dot, the word and the statuses as the page asked. A refused device says why instead.
        let face = |entry: &DeviceEntry, itself: bool| {
            let ink = palette.text;
            let (word, colour) = presence_of(palette, entry.presence);
            let why = entry.refused.and_then(refusal_words);
            let mut face = rect()
                .horizontal()
                .spacing(8.)
                .cross_align(Alignment::center())
                .maybe(entry.refused.is_some(), |face| face.opacity(0.45));
            if show.dot {
                face = face.child(
                    rect()
                        .width(Size::px(8.))
                        .height(Size::px(8.))
                        .corner_radius(4.)
                        .background(colour),
                );
            }
            face = face
                .child(crate::avatar_view::Avatar {
                    picture: context
                        .avatars
                        .digest_of(&entry.device)
                        .and_then(|digest| context.pictures.get(&digest)),
                    name: entry.name.clone(),
                    size: 24.,
                    palette,
                })
                .child(crate::sliding_line::scroll(
                    label()
                        .text(entry.name.clone())
                        .color(ink)
                        .max_width(Size::px(180.)),
                ));
            let said = match why {
                Some(why) => Some((why, palette.muted)),
                None if itself => None,
                // Refused for how it is reachable: the word says it, whether or not the page shows words.
                None if show.presence || entry.refused.is_some() => Some((word, colour)),
                None => None,
            };
            if let Some((said, colour)) = said {
                face = face.child(
                    label()
                        .text(i18n::tr(said).to_owned())
                        .color(colour)
                        .font_size(11.)
                        .max_lines(1),
                );
            }
            for status in &entry.statuses {
                face = face.child(crate::sliding_line::scroll(
                    label()
                        .text(status.clone())
                        .color(palette.muted)
                        .font_size(11.)
                        .max_width(Size::px(140.)),
                ));
            }
            face
        };
        // The row chosen now: the device named, else this device when it is offered, else none.
        let current: Option<(Option<&str>, &DeviceEntry)> = match &self.chosen {
            Some(chosen) => self
                .entries
                .iter()
                .find(|entry| entry.device == *chosen)
                .map(|entry| (Some(entry.device.as_str()), entry)),
            None => own.as_ref().map(|own| (None, own)),
        };
        let closed = match current {
            Some((key, entry)) => face(entry, key.is_none()),
            None => rect().child(
                label()
                    .text(i18n::tr("Choose a device").to_owned())
                    .color(palette.text),
            ),
        }
        .child(
            label()
                .text(if open() { "▴" } else { "▾" })
                .color(palette.muted),
        );
        let button = Button::new()
            .on_press(move |e: freya::prelude::Event<PressEventData>| {
                e.stop_propagation();
                open.set(!open());
            })
            .child(closed);
        // The device chosen now is in the button: the menu offers only the others, and there is no menu when there is none but it.
        let rows: Vec<_> = own
            .iter()
            .map(|own| (None, own))
            .chain(
                self.entries
                    .iter()
                    .map(|entry| (Some(entry.device.as_str()), entry)),
            )
            .filter(|(key, _)| current.is_none_or(|(chosen, _)| chosen != *key))
            .collect();
        let nothing_paired = self.entries.is_empty() && own.is_none();
        let menu = (open() && (nothing_paired || !rows.is_empty())).then(|| {
            let mut menu = menu_rows();
            if nothing_paired {
                menu = menu.child(
                    label()
                        .text(i18n::tr("No device is paired").to_owned())
                        .color(palette.muted),
                );
            }
            let count = rows.len();
            for (key, entry) in rows {
                // The row's face starts at its left edge, as a list's rows do, however wide the widest row made it.
                let mut item = Button::new()
                    .width(Size::fill_minimum())
                    .child(rect().width(Size::fill()).child(face(entry, key.is_none())));
                if entry.refused.is_none() {
                    let (send, id, device) = (
                        context.send.handler.clone(),
                        self.id.clone(),
                        key.map(str::to_owned),
                    );
                    item = item.on_press(move |_| {
                        open.set(false);
                        send.call(Event::Choose {
                            id: id.clone(),
                            device: device.clone(),
                        });
                    });
                }
                menu = menu.child(item);
            }
            (menu, count.max(1))
        });
        page_chooser(button, menu, self.above, palette, placing, open)
    }
}

/// A page's choice of one of several options, drawn as every chooser of the application: the page's small picture, the chosen
/// option's words and the chevron in one button, and, once it is pressed anywhere, the menu of the other options, each row as wide
/// as its words. Choosing one sends its id; what shows as chosen is what the extension answers with next.
#[derive(PartialEq)]
struct ChoiceNode {
    id: String,
    options: Vec<peersus_api::elements::ChoiceOption>,
    chosen: String,
    above: bool,
    lead: Option<Node>,
    palette: Palette,
    context: Context,
}

impl Component for ChoiceNode {
    fn render(&self) -> impl IntoElement {
        let palette = self.palette;
        let mut open = use_state(|| false);
        crate::back::use_back(open(), EventHandler::new(move |()| open.set(false)));
        let placing = use_placing();
        let words = |option: &str| {
            label()
                .text(option.to_owned())
                .color(palette.text)
                .max_lines(1)
        };
        let shown = self
            .options
            .iter()
            .find(|option| option.id == self.chosen)
            .map_or("", |option| option.label.as_str());
        let closed = rect()
            .horizontal()
            .cross_align(Alignment::center())
            .maybe_child(
                self.lead
                    .as_ref()
                    .map(|lead| draw(lead, palette, &self.context)),
            )
            .child(words(shown))
            .child(
                label()
                    .text(if open() { "▴" } else { "▾" })
                    .color(palette.muted)
                    .margin((0., 0., 0., 8.)),
            );
        let button = Button::new()
            .on_press(move |e: freya::prelude::Event<PressEventData>| {
                e.stop_propagation();
                open.set(!open());
            })
            .child(closed);
        // The option chosen now is in the button: the menu offers only the others, and there is no menu without another.
        let others: Vec<_> = self
            .options
            .iter()
            .filter(|option| option.id != self.chosen)
            .collect();
        let menu = (open() && !others.is_empty()).then(|| {
            let mut menu = menu_rows();
            for option in &others {
                let (send, id, picked) = (
                    self.context.send.handler.clone(),
                    self.id.clone(),
                    option.id.clone(),
                );
                let item = Button::new()
                    .width(Size::fill_minimum())
                    .on_press(move |_| {
                        open.set(false);
                        send.call(Event::Select {
                            id: id.clone(),
                            option: picked.clone(),
                        });
                    })
                    .child(rect().width(Size::fill()).child(words(&option.label)));
                menu = menu.child(item);
            }
            (menu, others.len())
        });
        page_chooser(button, menu, self.above, palette, placing, open)
    }
}

/// An extension's own content: asked for when the page opens, drawn from what the owner checked,
/// and every action on it sent back as a typed event.
#[derive(PartialEq)]
pub struct Elements {
    pub link: Link,
    pub plugin: peersus_core::plugins::PluginId,
    pub page: String,
    pub measurement_page: String,
    pub view: Option<Node>,
    pub avatars: Avatars,
    pub pictures: crate::shelf::Held,
    pub palette: Palette,
    pub embedded: bool,
}

/// What a page's avatars are drawn from: the picture each device showed, by its id. Small and
/// comparable, so an unchanged page is not drawn again for a change elsewhere in the window.
#[derive(Clone, PartialEq, Default)]
pub struct Avatars {
    pub profile: Option<peersus_core::profile::Digest>,
    /// This device's own name: what a chooser that offers this device calls it.
    pub name: String,
    pub devices: Vec<(String, Option<peersus_core::profile::Digest>)>,
}

impl Avatars {
    pub fn of(view: &View) -> Self {
        Self {
            profile: view.profile_picture,
            name: view.settings.device_name.clone(),
            devices: view
                .devices
                .iter()
                .map(|d| (d.id.clone(), d.picture))
                .collect(),
        }
    }
    fn digest_of(&self, device: &str) -> Option<peersus_core::profile::Digest> {
        if device == peersus_api::elements::THIS_DEVICE {
            return self.profile;
        }
        self.devices
            .iter()
            .find(|(id, _)| id == device)
            .and_then(|(_, p)| *p)
    }
}

/// The handler a page's events go through. A handler compares equal to no other, which would have
/// every node of the page drawn again on every snapshot: two are equal here when they reach the
/// same page of the same extension, which is all a node's handler does.
#[derive(Clone)]
struct Send {
    handler: std::rc::Rc<EventHandler<Event>>,
    plugin: peersus_core::plugins::PluginId,
    page: String,
    measurement_page: String,
}

impl PartialEq for Send {
    fn eq(&self, other: &Self) -> bool {
        self.plugin == other.plugin && self.page == other.page
    }
}

/// What every node of a page is drawn with. Equal between two renders of an unchanged page.
#[derive(Clone, PartialEq)]
struct Context {
    send: Send,
    avatars: Avatars,
    /// Decorative motion turned off: boxes that reveal themselves appear at once.
    reduced: bool,
    pictures: crate::shelf::Held,
}

/// Where a file a person drops on a page, or pastes there, goes: the page's box that takes one ([`Observe::File`]). Two are
/// equal when they name the same box of the same page.
#[derive(Clone)]
struct Files {
    link: Link,
    plugin: PluginId,
    page: String,
    id: String,
}

impl PartialEq for Files {
    fn eq(&self, other: &Self) -> bool {
        self.plugin == other.plugin && self.page == other.page && self.id == other.id
    }
}

/// The page's [`Files`] as it is now, for what is drawn inside the page: read when a key is pressed, never while drawing, so
/// that a field does not have to be drawn again when the page starts or stops taking files.
#[derive(Clone, Copy)]
struct PageFiles(State<Option<Files>>);

/// How long a field waits for the clipboard to say whether it holds files before it pastes its text: the answer normally
/// comes at once, and a clipboard whose owner is slow must not hold the window.
const PASTE_PATIENCE: Duration = Duration::from_millis(80);

impl Files {
    /// Hand the page what was dropped or pasted. The owner takes exactly one file, opens it itself and says why not otherwise.
    fn take(&self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        self.link.send(Command::PageFile {
            plugin: self.plugin.clone(),
            page: self.page.clone(),
            id: self.id.clone(),
            paths,
        });
    }

    /// The paste command with no field being written in: the files the clipboard lists, if any, are the page's. Read on the
    /// program's executor, since the clipboard's owner may take its time; text is never read as a path
    /// (see `intake::pasted`).
    fn paste(&self) {
        let reading = self.link.blocking(crate::clipboard_files::read);
        let files = self.clone();
        spawn(async move {
            if let Ok(found) = reading.await {
                files.take(found);
            }
        });
    }

    /// The paste command in a field of the page: whether the clipboard lists files, which are then the page's and not the
    /// field's. The field has to know before it pastes its text, so the answer is waited for here, briefly
    /// ([`PASTE_PATIENCE`]): none in time is none, and the text is pasted as in every field.
    fn paste_in_field(&self) -> bool {
        let (say, heard) = std::sync::mpsc::sync_channel(1);
        drop(self.link.blocking(move || {
            let _ = say.send(crate::clipboard_files::read());
        }));
        match heard.recv_timeout(PASTE_PATIENCE) {
            Ok(found) if !found.is_empty() => {
                self.take(found);
                true
            }
            _ => false,
        }
    }
}

/// The id of the page's box that takes a file: the newest one, the last in the tree.
fn file_box(node: &Node) -> Option<&str> {
    node.children()
        .iter()
        .rev()
        .find_map(file_box)
        .or(match node {
            Node::Box {
                id: Some(id),
                observe,
                ..
            } if observe.contains(&Observe::File) => Some(id.as_str()),
            _ => None,
        })
}

/// The lists of a page whose boxes are put in another order by dragging one of them ([`Observe::Reorder`]), shared by the
/// page's boxes: the page writes which boxes stand in one list when its tree changes, each box where it is laid out, and the
/// box let go reads both. Nothing in it is drawn, so writing it draws nothing again.
#[derive(Clone, Default)]
struct Lists(Rc<std::cell::RefCell<ListsOf>>);

#[derive(Default)]
struct ListsOf {
    /// For each box that is dragged, the boxes of its list in the tree's order, itself among them.
    of: std::collections::HashMap<String, Rc<[String]>>,
    /// Where each is laid out: its top and its bottom in the window, in logical pixels.
    spans: std::collections::HashMap<String, (f32, f32)>,
}

impl Lists {
    /// The lists of `tree`: the boxes that observe `reorder` among the children of each element. Whether any list is not
    /// what it was: its boxes, or their order.
    fn of_tree(&self, tree: Option<&Node>) -> bool {
        fn walk(node: &Node, of: &mut std::collections::HashMap<String, Rc<[String]>>) {
            let list: Rc<[String]> = node
                .children()
                .iter()
                .filter_map(|child| match child {
                    Node::Box {
                        id: Some(id),
                        observe,
                        ..
                    } if observe.contains(&Observe::Reorder) => Some(id.clone()),
                    _ => None,
                })
                .collect();
            for id in list.iter() {
                of.insert(id.clone(), list.clone());
            }
            node.children().iter().for_each(|child| walk(child, of));
        }
        let mut of = std::collections::HashMap::new();
        if let Some(tree) = tree {
            walk(tree, &mut of);
        }
        let mut lists = self.0.borrow_mut();
        let changed = lists.of != of;
        lists.of = of;
        let ListsOf { of, spans } = &mut *lists;
        spans.retain(|id, _| of.contains_key(id));
        changed
    }

    fn laid_out(&self, id: &str, top: f32, bottom: f32) {
        self.0
            .borrow_mut()
            .spans
            .insert(id.to_owned(), (top, bottom));
    }

    /// Where `id`, let go with the pointer at `y`, lands: before the first other box of its list whose middle is below the
    /// pointer, or after the last of them (`Some(None)`). `None` when that is where it stands already.
    fn landing(&self, id: &str, y: f32) -> Option<Option<String>> {
        let lists = self.0.borrow();
        let list = lists.of.get(id)?;
        let at = list.iter().position(|other| other == id)?;
        let before = list
            .iter()
            .filter(|other| *other != id)
            .find(|other| {
                lists
                    .spans
                    .get(other.as_str())
                    .is_some_and(|(top, bottom)| y < (top + bottom) / 2.)
            })
            .cloned();
        (before.as_ref() != list.get(at + 1)).then_some(before)
    }

    /// How far each box of `moved`'s list stands from where it is laid out, were `moved` let go with the pointer at `y`
    /// ([`Lists::landing`]): the others make room for it, each its own height and the gap between them, and it takes the
    /// room made. Empty while a box of the list has not been laid out.
    fn shifts(&self, moved: &str, y: f32) -> std::collections::HashMap<String, f32> {
        let lists = self.0.borrow();
        let mut shifts = std::collections::HashMap::new();
        let Some(list) = lists.of.get(moved) else {
            return shifts;
        };
        let Some(spans) = list
            .iter()
            .map(|id| lists.spans.get(id).copied())
            .collect::<Option<Vec<(f32, f32)>>>()
        else {
            return shifts;
        };
        let (Some(at), Some(first)) = (list.iter().position(|id| id == moved), spans.first())
        else {
            return shifts;
        };
        let gap = spans
            .windows(2)
            .map(|pair| (pair[1].0 - pair[0].1).max(0.))
            .reduce(f32::min)
            .unwrap_or(0.);
        let mut order: Vec<usize> = (0..list.len()).filter(|i| *i != at).collect();
        let to = order
            .iter()
            .position(|i| y < (spans[*i].0 + spans[*i].1) / 2.)
            .unwrap_or(order.len());
        order.insert(to, at);
        let mut top = first.0;
        for i in order {
            let (own_top, own_bottom) = spans[i];
            shifts.insert(list[i].clone(), top - own_top);
            top += own_bottom - own_top + gap;
        }
        shifts
    }
}

/// One box of a list being dragged, by the pointer that pressed it: where the pointer pressed and where it is now, in the
/// window's logical pixels. Let go (`settling`), the box goes where it was let go and the others stay where they made room for
/// it, until the page's next tree puts them there.
#[derive(Clone, PartialEq)]
struct Drag {
    id: String,
    from: f32,
    at: f32,
    settling: bool,
    serial: u64,
}

/// The number of the next [`Drag`]: what a drag let go waits on, so that a later drag is not ended by it.
static DRAGS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// How long a box let go waits for the page's tree that puts it where it was let go: then it goes back to where it stands.
const SETTLE_MS: u64 = 1500;

/// The page's [`Lists`], and the box of one of them dragged now. `settled` ends a drag let go when the page does not answer
/// with a new order in [`SETTLE_MS`].
#[derive(Clone)]
struct Reordering {
    lists: Lists,
    drag: State<Option<Drag>>,
    settled: Rc<dyn Fn(u64)>,
}

impl Reordering {
    /// Whether a box is being dragged now: the boxes that scroll then leave the finger to it.
    fn dragging(&self) -> bool {
        self.drag.read().as_ref().is_some_and(|drag| !drag.settling)
    }
}

/// How tall a page that would fill the screen is inside a settings card.
const EMBEDDED_HEIGHT: f32 = 360.;

/// A measured box of a page: its extension, its page and its id.
type MeasureKey = (peersus_core::plugins::PluginId, String, String);
/// How one drawn box says its size again.
type SayAgain = std::rc::Rc<dyn Fn()>;
/// The drawn boxes of each measured page id: their numbers and how each says its size again, the last drawn last.
type Measured = std::collections::HashMap<MeasureKey, Vec<(u64, SayAgain)>>;
/// Bounds as the toolkit measured them, in thousandths of a pixel: x, y, width, height.
type Bounds = (i32, i32, u32, u32);

/// How many times in a row a box's size may come back to one of its last few sizes (A, B, A or A, B, C, A) and still be said.
const SIZE_SWINGS: u8 = 2;
/// How many of the last sizes said a return is looked for in.
const SIZE_RECENT: usize = 4;

/// What was said of one box's measure: the last, the sizes said just before it, and how many times in a row a new size came back
/// to one of them. An extension whose page answers a size with something that changes that size again (a label that shows the
/// width, in the row that sets the width) would otherwise have the window measure and say, and the extension answer and be drawn
/// again, at every frame for as long as its page is mounted: whatever the extension does, the window must not spend a core on it.
/// Past [`SIZE_SWINGS`] such a return is no longer said; a size that is none of them is said as always, and so is anything said
/// before input from the box.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct SizeSaid {
    last: Option<Bounds>,
    recent: [Option<(u32, u32)>; SIZE_RECENT],
    returns: u8,
}

impl SizeSaid {
    /// Whether a box's measure is said to its extension now: the first time, when its size changed (unless it only keeps coming
    /// back, as above), or (`input`) when pointer or wheel input from it is about to be said and it changed or moved since it was
    /// last said, so the input is read against where the box is. A move alone is not said: a page that scrolls moves every box on
    /// it at every frame, and each move said was a call to the extension, its whole page answered and drawn again, which made
    /// scrolling such a page lag.
    fn wants(self, measured: Bounds, input: bool) -> bool {
        let Some(said) = self.last else {
            return true;
        };
        if input {
            return said != measured;
        }
        size_of(said) != size_of(measured)
            && !(self.returns >= SIZE_SWINGS && self.recent.contains(&Some(size_of(measured))))
    }

    /// `bounds` was said.
    fn said(&mut self, bounds: Bounds) {
        let size = size_of(bounds);
        let changed = self.last.is_some_and(|last| size_of(last) != size);
        if !changed {
            self.last = Some(bounds);
            return;
        }
        self.returns = if self.recent.contains(&Some(size)) {
            self.returns.saturating_add(1)
        } else {
            0
        };
        self.recent.rotate_right(1);
        self.recent[0] = self.last.map(size_of);
        self.last = Some(bounds);
    }
}

fn size_of(bounds: Bounds) -> (u32, u32) {
    (bounds.2, bounds.3)
}

thread_local! {
    /// Every measured box drawn now, by page and id, each able to say its size again. One page can be drawn in two places at
    /// once (in its settings and in its own place) and its extension keeps one measure per id: whichever said its size last
    /// won, and when that place went away (the settings closed) the page kept a measure of a place nobody saw, with cards
    /// laid out for it (a column of narrow cards on a phone). The box that stays says its size again then.
    static MEASURED: std::cell::RefCell<Measured> = Default::default();
    static VIEWS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// A number for one drawn box, different from every other's.
fn next_view() -> u64 {
    VIEWS.with(|views| {
        let next = views.get().wrapping_add(1);
        views.set(next);
        next
    })
}

/// Keep (or renew) how the box `serial` says the size of `key` again.
fn remember_measure(key: &MeasureKey, serial: u64, again: std::rc::Rc<dyn Fn()>) {
    MEASURED.with(|measured| {
        let mut measured = measured.borrow_mut();
        let boxes = measured.entry(key.clone()).or_default();
        match boxes.iter_mut().find(|(view, _)| *view == serial) {
            Some(entry) => entry.1 = again,
            None => boxes.push((serial, again)),
        }
    });
}

/// The box `serial` of `key` is no longer drawn: the last other box of the same page and id still drawn says its size again,
/// so the extension is left with the measure of a place a person sees.
fn forget_measure(key: &MeasureKey, serial: u64) {
    let again = MEASURED.with(|measured| {
        let mut measured = measured.borrow_mut();
        let boxes = measured.get_mut(key)?;
        boxes.retain(|(view, _)| *view != serial);
        let again = boxes.last().map(|(_, again)| again.clone());
        if boxes.is_empty() {
            measured.remove(key);
        }
        again
    });
    // Outside the registry's borrow: saying the size sends a command, which may come back here.
    if let Some(again) = again {
        again();
    }
}

/// The window owns the accounting; only a phase change notifies Freya subscribers.
#[derive(Clone)]
struct DrawingWindow {
    accounts: Rc<RefCell<RenderBudgets>>,
    revision: State<u64>,
    frame: Rc<Cell<u64>>,
}

impl PartialEq for DrawingWindow {
    fn eq(&self, other: &Self) -> bool {
        self.revision == other.revision
    }
}

impl DrawingWindow {
    fn new() -> Self {
        let frame = Rc::new(Cell::new(0_u64));
        let ticker = RenderingTicker::get();
        let count = frame.clone();
        // The renderer ticks after the whole frame, not after each drawing callback.
        spawn_in_window(async move {
            loop {
                ticker.tick().await;
                count.set(count.get().wrapping_add(1));
            }
        });
        Self {
            accounts: Rc::default(),
            revision: State::create_in_scope(0, ScopeId::ROOT),
            frame,
        }
    }

    fn phase(&self, plugin: &PluginId) -> Option<DrawPhase> {
        let _revision = self.revision.read();
        self.accounts.borrow().phase(plugin)
    }

    fn begin(&self, plugin: &PluginId, now: Instant) -> bool {
        let paint = self
            .accounts
            .borrow_mut()
            .begin(plugin, self.frame.get(), now);
        if paint == BudgetPaint::JustPaused {
            self.changed();
        }
        paint == BudgetPaint::Draw
    }

    fn changed(&self) {
        let mut revision = self.revision;
        if let Some(mut revision) = revision.try_write() {
            *revision = revision.wrapping_add(1);
        }
    }

    fn expire(&self, plugin: &PluginId, until: Instant) {
        let expired = self
            .accounts
            .borrow_mut()
            .expire(plugin, until, Instant::now());
        if expired {
            self.changed();
        }
    }

    fn resume(&self, plugin: &PluginId) {
        let resumed = self.accounts.borrow_mut().resume(plugin);
        if resumed {
            self.changed();
        }
    }
}

/// Forget accounts when pages cease to be available, not when the person switches tabs.
pub(crate) fn forget_drawings_without_pages(view: &View) {
    let Some(window) = try_consume_root_context::<DrawingWindow>() else {
        return;
    };
    let here = OperatingSystem::current();
    let removed = window.accounts.borrow_mut().retain(|id| {
        view.plugins.iter().any(|plugin| {
            &plugin.id == id
                && extension_has_pages(plugin)
                && plugin
                    .manifest
                    .contributions
                    .pages
                    .iter()
                    .any(|page| page_is_here(page, here))
        })
    });
    if removed {
        window.changed();
    }
}

#[derive(Clone)]
struct DrawingPage {
    window: DrawingWindow,
    phase: Memo<Option<DrawPhase>>,
}

#[derive(PartialEq)]
struct DrawingNotice {
    window: DrawingWindow,
    plugin: PluginId,
    phase: Option<DrawPhase>,
    palette: Palette,
}

impl Component for DrawingNotice {
    fn render(&self) -> impl IntoElement {
        let until = use_reactive(&match self.phase {
            Some(DrawPhase::CoolingUntil(until)) => Some(until),
            _ => None,
        });
        use_future({
            let (window, plugin) = (self.window.clone(), self.plugin.clone());
            move || {
                let (window, plugin, until) = (window.clone(), plugin.clone(), *until.read());
                async move {
                    if let Some(until) = until {
                        let _ = crate::link::after(until.saturating_duration_since(Instant::now()))
                            .await;
                        window.expire(&plugin, until);
                    }
                }
            }
        });
        let message = if self.phase.is_some() {
            i18n::tr("This extension draws too much and was paused to keep Peersus responsive.")
        } else {
            i18n::tr("This window cannot manage any more extension drawings.")
        };
        rect()
            .width(Size::fill())
            // Above even nested extension overlays, without escaping the page's clip.
            .layer(crate::window_chrome::GUEST_DRAWING_NOTICE_LAYER)
            .padding(10.)
            .spacing(6.)
            .background(self.palette.raised)
            .child(
                label()
                    .width(Size::fill())
                    .text(message.to_owned())
                    .color(self.palette.text),
            )
            .maybe_child(self.phase.map(|_| {
                let (window, plugin) = (self.window.clone(), self.plugin.clone());
                Button::new()
                    .child(i18n::tr("Resume").to_owned())
                    .on_press(move |_| window.resume(&plugin))
            }))
    }
}

/// Whether a page's root asks for a share of the room around it rather than its own height.
fn shares_the_room(node: &Node) -> bool {
    match node {
        Node::Interval { child, .. } | Node::Tip { child, .. } => shares_the_room(child),
        Node::Box { style, .. } | Node::Canvas { style, .. } => {
            matches!(style.height, Length::Percent(_) | Length::Flex(_))
        }
        _ => false,
    }
}

/// A whole page as it is drawn in the application's page frame, which scrolls as every page of the application does and
/// hides the header as it is read down. A root that asks to scroll and to be as tall as the room is asking for what the
/// frame already does: it is laid out as tall as its content, and the frame's scroll is its scroll. Anything else is
/// unchanged, a box that scrolls inside the page included.
fn as_page(node: &Node) -> Node {
    match node {
        Node::Interval {
            id,
            milliseconds,
            child,
        } => Node::Interval {
            id: id.clone(),
            milliseconds: *milliseconds,
            child: Box::new(as_page(child)),
        },
        Node::Tip { text, child } => Node::Tip {
            text: text.clone(),
            child: Box::new(as_page(child)),
        },
        Node::Box {
            id,
            style,
            children,
            observe,
        } if style.scroll && matches!(style.height, Length::Percent(_) | Length::Flex(_)) => {
            Node::Box {
                id: id.clone(),
                style: Style {
                    scroll: false,
                    height: Length::Auto,
                    ..style.clone()
                },
                children: children.clone(),
                observe: observe.clone(),
            }
        }
        other => other.clone(),
    }
}

fn needs_open_on_mount(node: &Node) -> bool {
    match node {
        Node::Canvas { .. } => true,
        Node::Box { observe, .. } if observe.contains(&Observe::Visibility) => true,
        _ => node.children().iter().any(needs_open_on_mount),
    }
}

impl Component for Elements {
    /// One page is one instance: drawn in the same place after another page (the shared Extensions place switches them), it
    /// starts afresh and asks for its own content, instead of keeping the other page's state and waiting for nothing.
    fn render_key(&self) -> DiffKey {
        DiffKey::from(&(
            std::any::TypeId::of::<Self>(),
            self.plugin.as_str(),
            self.page.as_str(),
        ))
    }

    fn render(&self) -> impl IntoElement {
        let window = use_provide_root_context(DrawingWindow::new);
        use_hook(|| {
            let phase = {
                let mut accounts = window.accounts.borrow_mut();
                accounts.track(&self.plugin);
                accounts.phase(&self.plugin)
            };
            if let Some(DrawPhase::CoolingUntil(until)) = phase {
                window.expire(&self.plugin, until);
            }
        });
        let phase = use_memo({
            let (window, plugin) = (window.clone(), self.plugin.clone());
            move || window.phase(&plugin)
        });
        use_provide_context(|| DrawingPage {
            window: window.clone(),
            phase,
        });
        provide_context(crate::canvas_view::Source(self.link.clone()));
        let paused = phase();
        let shows_notice = paused != Some(DrawPhase::Active);

        let send = {
            let (link, plugin, page) = (self.link.clone(), self.plugin.clone(), self.page.clone());
            let handler = EventHandler::new({
                let (plugin, page) = (plugin.clone(), page.clone());
                move |event: Event| {
                    link.send(Command::PageEvent {
                        plugin: plugin.clone(),
                        page: page.clone(),
                        event,
                    })
                }
            });
            Send {
                handler: std::rc::Rc::new(handler),
                measurement_page: self.measurement_page.clone(),
                plugin,
                page,
            }
        };
        let reduced = self.link.client().snapshot().settings.reduced_motion;
        let context = Context {
            send: send.clone(),
            avatars: self.avatars.clone(),
            pictures: self.pictures.clone(),
            reduced,
        };
        // The page's boxes dragged into another order, by the lists of the tree shown now. A box let go stays where it was let
        // go until the tree that puts it there comes, or for SETTLE_MS when none comes.
        let mut drag = use_state(|| None::<Drag>);
        let reordering = use_provide_context(|| {
            let link = self.link.clone();
            Reordering {
                lists: Lists::default(),
                drag,
                settled: Rc::new(move |serial| {
                    let deadline = {
                        let _entered = link.executor().enter();
                        tokio::time::sleep(Duration::from_millis(SETTLE_MS))
                    };
                    spawn(async move {
                        deadline.await;
                        if drag.peek().as_ref().is_some_and(|d| d.serial == serial) {
                            drag.set(None);
                        }
                    });
                }),
            }
        });
        if reordering.lists.of_tree(self.view.as_ref())
            && drag.peek().as_ref().is_some_and(|d| d.settling)
        {
            drag.set(None);
        }
        // Where a dropped or pasted file goes, on a system that has such a gesture and in a window that may act outside
        // itself. Kept as a state the page's fields read when the paste command is pressed in one of them.
        let mut files = use_state(|| None::<Files>);
        use_provide_context(|| PageFiles(files));
        let over_page = try_consume_context::<crate::back::BackStack>();
        files.set_if_modified(
            self.view
                .as_ref()
                .and_then(file_box)
                .filter(|_| {
                    !cfg!(target_os = "android") && self.link.external_input_error().is_none()
                })
                .map(|id| Files {
                    link: self.link.clone(),
                    plugin: self.plugin.clone(),
                    page: self.page.clone(),
                    id: id.to_owned(),
                }),
        );
        // Open a new showing before the cached canvas or visibility observers mount.
        // An uncached page needs the same call to get its tree, including after worker restart.
        let had_view = use_hook(|| Rc::new(Cell::new(None)));
        let mut opening = use_state(|| false);
        let has_view = self.view.is_some();
        if !*opening.peek() && {
            let before = had_view.replace(Some(has_view));
            before != Some(false) && !has_view
                || before.is_none() && self.view.as_ref().is_some_and(needs_open_on_mount)
        } {
            opening.set(true);
            let client = self.link.client().clone();
            let command = Command::PageEvent {
                plugin: self.plugin.clone(),
                page: self.page.clone(),
                event: Event::Open,
            };
            let deadline = {
                let _entered = self.link.executor().enter();
                tokio::time::sleep(std::time::Duration::from_secs(1))
            };
            // Wait only for the owner to enqueue Open, never for the guest to answer.
            // It serializes page calls, so the mounted canvas's first CanvasSize
            // cannot pass Open. An unresponsive owner must not hold the UI here.
            spawn(async move {
                tokio::select! {
                    _ = client.command(command) => {}
                    _ = deadline => {}
                }
                opening.set(false);
            });
        }
        // Inside a card that is as tall as what it holds, "the room left" depends on the card itself: embedded, a page is
        // as wide as the card and as tall as its content; a page whose root asks for a share of the room (so that it fills
        // a whole page) is given a fixed one here, since a card has no room to share. A whole page is drawn in the
        // application's page frame (`as_page`): as tall as its content, which the frame scrolls, or the room's height when
        // its root shares the room (laid out in a `page_column` as tall as the room).
        let node = if *opening.read() {
            None
        } else if self.embedded {
            self.view.clone()
        } else {
            self.view.as_ref().map(as_page)
        };
        let shares = node.as_ref().is_some_and(shares_the_room);
        let fills = !self.embedded && shares;
        let body = rect()
            .width(Size::fill())
            .maybe(self.embedded && shares, |el| {
                el.height(Size::px(EMBEDDED_HEIGHT))
            })
            .maybe(fills, |el| {
                el.height(Size::flex(1.)).content(Content::flex())
            })
            .maybe(self.embedded || fills || shows_notice, |el| {
                el.overflow(Overflow::Clip)
            })
            // Dropping a file anywhere on the page, and the paste command, hand it to the page's box that takes one.
            .on_drag_over(move |e: freya::prelude::Event<DragEventData>| {
                if files.peek().is_some() && e.data().data.has_files() {
                    e.data().accept(DropAction::Copy);
                }
            })
            .on_drop(move |e: freya::prelude::Event<DragEventData>| {
                let Some(files) = files.peek().clone() else {
                    return;
                };
                let data = e.data().data.clone();
                spawn(async move {
                    if let Ok(paths) = data.read_files().await {
                        files.take(paths);
                    }
                });
            })
            .on_global_key_down(move |e: freya::prelude::Event<KeyboardEventData>| {
                // A field being written in answers its own paste (`FieldNode`), and what the application opened over the
                // page is not the page.
                if crate::intake::is_paste(e.code, e.modifiers)
                    && !crate::field::editing_text()
                    && !over_page.is_some_and(crate::back::BackStack::covered)
                    && let Some(files) = files.peek().as_ref()
                {
                    files.paste();
                }
            });
        let mut content = match &node {
            Some(node) => draw(node, self.palette, &context),
            None => label()
                .text(i18n::tr("Loading…").to_owned())
                .color(self.palette.muted)
                .into_element(),
        };
        // An explicit key keeps the page's controls mounted when the notice is inserted.
        // Healthy pages have no extra layout nodes for the notice.
        let key = match &mut content {
            Element::Element { key, .. } | Element::Component { key, .. } => key,
        };
        if matches!(key, DiffKey::None | DiffKey::DefaultU64(_)) {
            *key = DiffKey::from(&(node.as_ref().map(std::mem::discriminant), &*key));
        }
        body.maybe_child(shows_notice.then(|| DrawingNotice {
            window,
            plugin: self.plugin.clone(),
            phase: paused,
            palette: self.palette,
        }))
        .child(content)
    }
}

#[cfg(all(test, feature = "headless", unix, not(target_os = "android")))]
mod tests;

/// The caption of a button or toggle: wrapped as a plain label with [`LineOverflow::Ellipsis`] (nothing limits its lines), or
/// the application's one line that scrolls or glides.
fn caption_of(words: Label, overflow: LineOverflow) -> Element {
    match overflow {
        LineOverflow::Ellipsis => words.into(),
        overflow => crate::sliding_line::line(words, overflow),
    }
}

fn draw(node: &Node, palette: Palette, context: &Context) -> Element {
    draw_with_visibility(node, palette, context, None)
}

fn select_option(context: &Context, id: &str) -> EventHandler<String> {
    let send = context.send.handler.clone();
    let id = id.to_owned();
    EventHandler::new(move |option| {
        send.call(Event::Select {
            id: id.clone(),
            option,
        })
    })
}

fn draw_with_visibility(
    node: &Node,
    palette: Palette,
    context: &Context,
    visibility_sink: Option<State<bool>>,
) -> Element {
    let send = &context.send.handler;
    match node {
        Node::Column { children } => children
            .iter()
            .fold(rect().width(Size::fill()).spacing(10.), |column, child| {
                column.child(draw(child, palette, context))
            })
            .into(),
        Node::Row { children } => children
            .iter()
            .fold(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .spacing(8.),
                |row, child| {
                    row.child(
                        rect()
                            .width(Size::flex(1.))
                            .child(draw(child, palette, context)),
                    )
                },
            )
            .into(),
        Node::Text {
            text,
            tone,
            lines,
            size,
            overflow,
        } => {
            let (usual_size, colour) = match tone {
                Tone::Title => (22., palette.text),
                Tone::Body => (15., palette.text),
                Tone::Muted => (13., palette.muted),
                Tone::Figure => (40., palette.text),
            };
            let words = label()
                .text(text.clone())
                .font_size(size.map_or(usual_size, f32::from))
                .font_weight(if *tone == Tone::Figure {
                    FontWeight::BOLD
                } else {
                    FontWeight::NORMAL
                })
                .color(colour);
            match overflow {
                LineOverflow::Ellipsis => words
                    .max_lines(lines.map(usize::from))
                    .maybe(lines.is_some(), |label| {
                        label.text_overflow(TextOverflow::Ellipsis)
                    })
                    .into(),
                // One line that scrolls or glides: the application's one line, which its own cut texts use too.
                overflow => crate::sliding_line::line(words, *overflow),
            }
        }
        Node::Button {
            id,
            label: caption,
            overflow,
        } => {
            let (send, id) = (send.clone(), id.clone());
            Button::new()
                .child(caption_of(label().text(caption.clone()), *overflow))
                .on_press(move |_| send.call(Event::Press { id: id.clone() }))
                .into()
        }
        Node::Toggle {
            id,
            label: caption,
            on,
            overflow,
        } => {
            let (send, id) = (send.clone(), id.clone());
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .cross_align(Alignment::center())
                .child(
                    rect().width(Size::flex(1.)).child(caption_of(
                        label()
                            .text(caption.clone())
                            .color(palette.text)
                            .font_size(15.),
                        *overflow,
                    )),
                )
                .child(Switch::new(WritableSetter::new(*on, move |on| {
                    send.call(Event::Toggle { id: id.clone(), on })
                })))
                .into()
        }
        Node::Field {
            id,
            placeholder,
            value,
            height,
            live,
            focus,
        } => FieldNode {
            id: id.clone(),
            placeholder: placeholder.clone(),
            value: value.clone(),
            height: *height,
            live: *live,
            focus: *focus,
            send: send.as_ref().clone(),
            palette,
        }
        .into(),
        Node::Divider => rect()
            .width(Size::fill())
            .height(Size::px(1.))
            .background(palette.border)
            .into(),
        Node::Box {
            id,
            style,
            children,
            observe,
        } => BoxNode {
            id: id.clone(),
            style: style.clone(),
            children: children.clone(),
            observe: observe.clone(),
            palette,
            canvas: None,
            visibility_sink,
            context: context.clone(),
        }
        .into(),
        Node::Avatar { device, name, size } => crate::avatar_view::Avatar {
            picture: context
                .avatars
                .digest_of(device)
                .and_then(|digest| context.pictures.get(&digest)),
            name: name.clone(),
            size: f32::from(*size),
            palette,
        }
        .into(),
        Node::Icon { name, size } => crate::glyph::draw(
            crate::glyph::by_name(crate::glyph::known_or_generic(Some(name))),
            f32::from(*size),
            palette.text,
        ),
        Node::Interval {
            id,
            milliseconds,
            child,
        } => IntervalNode {
            id: id.clone(),
            milliseconds: *milliseconds,
            child: child.as_ref().clone(),
            palette,
            context: context.clone(),
        }
        .into(),
        Node::Tip { text, child } => {
            // The keyboard's focus on a captioned control shows its tip: the control is recognised by its caption.
            let focus_name = match child.as_ref() {
                Node::Button { label, .. } | Node::Toggle { label, .. } => label.clone(),
                _ => text.clone(),
            };
            crate::tooltip::tip_named(
                palette,
                text.clone(),
                focus_name,
                crate::tooltip::Side::Below,
                draw_with_visibility(child, palette, context, visibility_sink),
            )
        }
        Node::Drawing {
            width,
            height,
            layers,
            shapes,
        } => {
            // What the window keeps of each of them, of this extension alone: a layer it has not kept draws nothing.
            let kept = if layers.is_empty() {
                None
            } else {
                try_consume_context::<crate::layers::KeptHandle>()
                    .map(|handle| handle.0.read().clone())
            };
            drawing_with_layers(
                *width,
                *height,
                layers,
                Some(&context.send.plugin),
                kept.as_ref(),
                shapes,
                palette,
            )
        }
        Node::Picture {
            width,
            height,
            radius,
            digest,
            ..
        } => {
            // Only a digest the owner wrote names a picture, and only one this window holds is drawn.
            let picture = digest
                .as_deref()
                .and_then(|digest| digest.parse().ok())
                .and_then(|digest| {
                    try_consume_context::<crate::shelf::KeptPictures>()
                        .and_then(|kept| kept.0.read().get(&digest))
                });
            crate::picture_view::PictureView {
                picture,
                width: f32::from(*width),
                height: f32::from(*height),
                radius: f32::from(*radius),
            }
            .into()
        }
        Node::Canvas {
            id,
            style,
            observe,
            a11y,
        } => CanvasBox {
            key: peersus_app::ipc::FrameKey {
                plugin: context.send.plugin.clone(),
                page: context.send.page.clone(),
                canvas: id.clone(),
            },
            a11y: a11y.clone().into(),
            shell: BoxNode {
                id: Some(id.clone()),
                style: Style {
                    clip: true,
                    ..style.clone()
                },
                children: Vec::new(),
                observe: observe.clone(),
                palette,
                context: context.clone(),
                canvas: None,
                visibility_sink: None,
            },
        }
        .into(),
        Node::Devices {
            id,
            chosen,
            pick: _,
            show,
            above,
            this_device,
            entries,
        } => DevicesNode {
            id: id.clone(),
            chosen: chosen.clone(),
            show: *show,
            above: *above,
            this_device: *this_device,
            entries: entries.clone(),
            palette,
            context: context.clone(),
        }
        .into(),
        Node::Choice {
            id,
            options,
            chosen,
            above,
            lead,
        } => ChoiceNode {
            id: id.clone(),
            options: options.clone(),
            chosen: chosen.clone(),
            above: *above,
            lead: lead.as_deref().cloned(),
            palette,
            context: context.clone(),
        }
        .into(),
        Node::PullSwitch {
            id,
            options,
            chosen,
            side,
        } => crate::segments::PullSwitch {
            options: options.clone(),
            chosen: chosen.clone(),
            side: *side,
            palette,
            reduced_motion: context.reduced,
            on_select: select_option(context, id),
        }
        .into(),
        // The application's own selector, the same as Settings > Copy settings. What shows as chosen is what the extension
        // answers with: the slime flows when the next tree names another option.
        Node::Segments {
            id,
            options,
            chosen,
        } => {
            crate::segments::Segments {
                options: options
                    .iter()
                    .map(|option| (option.id.clone(), option.label.clone()))
                    .collect(),
                chosen: chosen.clone(),
                enabled: true,
                // As wide as the place the page gives it, each option an equal share, words that do not fit cut with an ellipsis:
                // a phone never has options standing off its edge, whatever their words in whatever language.
                fill: true,
                ink: None,
                palette,
                reduced_motion: context.reduced,
                on_select: select_option(context, id),
            }
            .into()
        }
    }
}

/// A colour with its opacity.
type Rgba = (u8, u8, u8, u8);

fn rgba((r, g, b): (u8, u8, u8)) -> Rgba {
    (r, g, b, 255)
}

/// The theme's colour for a semantic one; `None` for transparent.
fn paint(palette: Palette, colour: Colour) -> Option<Rgba> {
    Some(match colour {
        Colour::Transparent => return None,
        Colour::Surface => rgba(palette.surface),
        Colour::Raised => rgba(palette.raised),
        Colour::Text => rgba(palette.text),
        Colour::Muted => rgba(palette.muted),
        Colour::Border => rgba(palette.border),
        Colour::Scrim => (0, 0, 0, 180),
        Colour::Accent => rgba(palette.receive),
        Colour::Success => rgba(palette.good),
        Colour::Danger => rgba(palette.bad),
    })
}

/// A shape of a drawing, ready to paint: an outline in the drawing's pixels, and how the person's colours say it is stroked and filled.
struct Painted {
    path: SkPath,
    fill: Option<Rgba>,
    stroke: Option<Rgba>,
    opacity: f32,
    pen: Paint,
    /// Width of the stroke in drawing pixels (zero: no stroke).
    line: f32,
}

impl Painted {
    /// `shape` with `path` as its outline; `None` for an outline no parser reads.
    fn of(path: Option<SkPath>, shape: &Shape, palette: Palette) -> Option<Self> {
        let mut pen = Paint::default();
        pen.set_anti_alias(true);
        if shape.round {
            pen.set_stroke_cap(PaintCap::Round);
            pen.set_stroke_join(PaintJoin::Round);
        }
        pen.set_stroke_width(f32::from(shape.line) / 10.);
        Some(Painted {
            path: path?,
            fill: paint(palette, shape.fill),
            stroke: paint(palette, shape.stroke).filter(|_| shape.line != 0),
            opacity: shape
                .opacity
                .map_or(1., |opacity| f32::from(opacity) / 10_000.),
            pen,
            line: f32::from(shape.line) / 10.,
        })
    }
}

/// The outline of a shape as the parser reads it. Node validation already permits only SVG path characters; the parser's own
/// precondition is kept for internal callers too, because a byte of zero would make it refuse rather than fail.
fn outline(path: &str) -> Option<SkPath> {
    (!path.as_bytes().contains(&0))
        .then(|| SkPath::from_svg(path))
        .flatten()
}

/// The shapes of a drawing, all of them read again: what a drawing without kept layers paints.
fn painted(shapes: &[Shape], palette: Palette) -> Vec<Painted> {
    shapes
        .iter()
        .filter_map(|shape| Painted::of(outline(&shape.path), shape, palette))
        .collect()
}

/// Draw `painted` in the canvas's current transform: fill and stroke overlap before the opacity of a shape is applied, and only that
/// translucent combination is drawn in a layer, which covers what `area` says of the shape (in the canvas's current units) at most.
fn stroke_painted(canvas: &Canvas, painted: &[Painted], area: impl Fn(&Painted) -> SkRect) {
    let color = |(r, g, b, a): Rgba| SkColor::from_argb(a, r, g, b);
    for drawn in painted {
        if drawn.opacity == 0. {
            continue;
        }
        let fill = drawn.fill.map(color);
        let stroke = drawn.stroke.map(color);
        let group = (drawn.opacity < 1. && fill.is_some() && stroke.is_some())
            .then(|| canvas.save_layer_alpha_f(area(drawn), drawn.opacity));
        let alpha = if group.is_some() { 1. } else { drawn.opacity };
        let mut pen = drawn.pen.clone();
        for (color, style) in [(fill, PaintStyle::Fill), (stroke, PaintStyle::Stroke)] {
            if let Some(color) = color {
                pen.set_color(color)
                    .set_alpha_f(f32::from(color.a()) / 255. * alpha)
                    .set_style(style);
                canvas.draw_path(&drawn.path, &pen);
            }
        }
        if let Some(saved) = group {
            canvas.restore_to_count(saved);
        }
    }
}

/// One kept layer placed on a drawing, ready to paint: the outlines the window parsed for it once, and where it goes.
struct PlacedPaint {
    painted: Vec<Painted>,
    /// Millionths: a million draws the layer as it was kept.
    scale: f32,
    /// Thousandths of a pixel of the drawing.
    at: (f32, f32),
}

/// A drawing of `shapes` and of the kept layers placed on it, under them, `width` by `height` pixels: the outlines are parsed once for
/// each change of the drawing and painted straight into Freya's canvas, so scaling the page does not scale a cached bitmap.
#[cfg(all(test, feature = "headless"))]
pub(crate) fn drawing_view(width: u16, height: u16, shapes: &[Shape], palette: Palette) -> Element {
    drawing_with_layers(width, height, &[], None, None, shapes, palette)
}

/// [`drawing_view`] with the kept layers the page places: `kept` is what the window holds for `plugin`, and a layer it has not kept (or
/// that was let go of) draws nothing. A placed layer's stroke width is pixels of the drawing, whatever its scale.
pub(crate) fn drawing_with_layers(
    width: u16,
    height: u16,
    placed: &[Placed],
    plugin: Option<&peersus_core::plugins::PluginId>,
    kept: Option<&crate::layers::Kept>,
    shapes: &[Shape],
    palette: Palette,
) -> Element {
    let background = rect()
        .width(Size::px(f32::from(width)))
        .height(Size::px(f32::from(height)))
        .interactive(false);
    let page = plugin.and_then(|_| try_consume_context::<DrawingPage>());
    if let Some(page) = &page
        && (page.phase)() != Some(DrawPhase::Active)
    {
        // A drawing has no separate background color. Leave its backdrop and layout alone,
        // without parsing paths, preparing layers, or installing a paint callback.
        return background.into();
    }
    let meter = page
        .zip(plugin.cloned())
        .map(|(page, plugin)| (page.window, plugin));
    let own = painted(shapes, palette);
    let budget = kept.map(crate::layers::Kept::budget);
    let layers: Vec<PlacedPaint> = placed
        .iter()
        .filter_map(|placed| {
            let layer = kept?.layer(plugin?, &placed.id)?;
            let scale = placed.scale as f32 / 1_000_000.;
            if scale <= 0. {
                return None;
            }
            let paths = layer.paths(budget);
            let painted = paths
                .iter()
                .zip(&layer.shapes)
                .filter_map(|(path, shape)| Painted::of(path.clone(), shape, palette))
                .map(|mut paint| {
                    // Placement moves the outline, but its stroke is measured in drawing pixels.
                    paint.pen.set_stroke_width(paint.line / scale);
                    paint
                })
                .collect();
            Some(PlacedPaint {
                painted,
                scale,
                at: (placed.at[0] as f32 / 1000., placed.at[1] as f32 / 1000.),
            })
        })
        .collect();
    let drawing = SkRect::from_wh(f32::from(width), f32::from(height));
    background
        .background(Fill::Callback(RenderCallback::new(move |context| {
            let RenderTarget::Background { canvas, .. } = &context.target else {
                return;
            };
            let started = if let Some((meter, plugin)) = &meter {
                let now = Instant::now();
                if !meter.begin(plugin, now) {
                    // The same frame can contain older callbacks for this extension.
                    return;
                }
                Some(Instant::now())
            } else {
                None
            };
            // The kept layers in the order they are placed, and over them the drawing's own shapes. The canvas is already at the
            // drawing's top-left corner and clipped to it, so a layer placed away from it is not drawn at all.
            for layer in &layers {
                if layer.painted.is_empty() {
                    continue;
                }
                // What of the drawing the layer may paint, in the layer's own units: what a translucent shape's layer covers.
                let inside = SkRect::new(
                    (drawing.left() - layer.at.0) / layer.scale,
                    (drawing.top() - layer.at.1) / layer.scale,
                    (drawing.right() - layer.at.0) / layer.scale,
                    (drawing.bottom() - layer.at.1) / layer.scale,
                );
                let saved = canvas.save();
                canvas.translate((layer.at.0, layer.at.1));
                canvas.scale((layer.scale, layer.scale));
                stroke_painted(canvas, &layer.painted, |painted| {
                    covered(painted, layer.scale, inside)
                });
                canvas.restore_to_count(saved);
            }
            // A translucent shape's layer covers that shape, never the whole drawing: a full-surface layer per shape was most of
            // a zoom's frame (measured, `cargo xtask bench --map-zoom`).
            stroke_painted(canvas, &own, |painted| covered(painted, 1., drawing));
            if let Some(((meter, plugin), started)) = meter.as_ref().zip(started) {
                let elapsed = started.elapsed();
                meter.accounts.borrow_mut().charge(plugin, elapsed);
            }
        })))
        .into()
}

/// What a shape paints, its stroke included, within `inside`, in units where a stroke pixel is `scale`: the most a translucent shape's
/// layer has to cover. Empty when the shape is wholly outside.
fn covered(painted: &Painted, scale: f32, inside: SkRect) -> SkRect {
    let bounds = painted.path.bounds();
    // A sharp corner's miter reaches out up to the miter limit times half the stroke; a round join or cap only half of it.
    let reach = if painted.pen.stroke_join() == PaintJoin::Miter {
        painted.pen.stroke_miter().max(1.)
    } else {
        1.
    };
    let half = painted.line / 2. * reach / scale;
    let mut covered = SkRect::new(
        bounds.left() - half,
        bounds.top() - half,
        bounds.right() + half,
        bounds.bottom() + half,
    );
    if covered.intersect(inside) {
        covered
    } else {
        SkRect::new_empty()
    }
}

/// A line the person writes, kept here while it is written and sent when they submit it; a live one also sends what it shows at each
/// change, the word the keyboard is still composing included, so that what is typed can go on while it is typed.
#[derive(PartialEq)]
struct FieldNode {
    id: String,
    placeholder: String,
    value: String,
    height: Option<u16>,
    live: bool,
    focus: u32,
    send: EventHandler<Event>,
    palette: Palette,
}

impl Component for FieldNode {
    fn render(&self) -> impl IntoElement {
        let mut editor = crate::field::editor(Profile::TEXT);
        let a11y_id = use_hook(AccessibilityId::new_unique);
        // A page's own keyboard button asks for the keyboard by changing `focus`: the field takes focus, which brings the keyboard
        // up. The number it was drawn with first asks nothing.
        let focus = use_reactive(&self.focus);
        let mut asked = use_state({
            let focus = self.focus;
            move || focus
        });
        use_side_effect(move || {
            let wanted = focus();
            if wanted != *asked.peek() {
                asked.set(wanted);
                a11y_id.request_focus();
            }
        });
        let value = self.value.clone();
        use_hook(move || crate::field::carry(&mut editor, &value));
        let (send, id) = (self.send.clone(), self.id.clone());
        // What a live field sent last: a change is sent once, and the field a submit empties sends nothing.
        let mut sent = use_state({
            let value = self.value.clone();
            move || value
        });
        let live = use_reactive(&self.live);
        {
            let (send, id) = (send.clone(), id.clone());
            use_side_effect(move || {
                let shown = editor.editor().read().rope().to_string();
                if live() && shown != *sent.peek() {
                    sent.set(shown.clone());
                    send.call(Event::Edit {
                        id: id.clone(),
                        text: shown,
                    });
                }
            });
        }
        let files = try_consume_context::<PageFiles>().filter(|_| !cfg!(target_os = "android"));
        // The application's one field with its Enter inside it, the same as every other field: Enter on the keyboard and
        // the button submit alike, and what was sent is cleared.
        let input = crate::field::field_over(Profile::TEXT, editor)
            .a11y_id(a11y_id)
            .placeholder(self.placeholder.clone());
        // On a page that takes files, the paste command in the field hands it the files the clipboard lists instead of
        // writing their paths; with none, the field pastes its text as ever. In a live field that holds nothing, Backspace
        // erases where the page types: it is sent as an erase.
        let erase = (send.clone(), id.clone());
        let input = if files.is_some() || self.live {
            crate::field::keys_first(input, move |key| {
                if live()
                    && key.key == Key::Named(NamedKey::Backspace)
                    && editor.editor().peek().rope().len_chars() == 0
                {
                    erase.0.call(Event::Erase {
                        id: erase.1.clone(),
                    });
                    return true;
                }
                crate::field::is_paste(key)
                    && files.as_ref().is_some_and(|PageFiles(files)| {
                        files.peek().as_ref().is_some_and(Files::paste_in_field)
                    })
            })
        } else {
            input
        };
        crate::field::submit(
            input,
            crate::field::Submit {
                on_submit: EventHandler::new(move |()| {
                    let text = editor.editor().peek().committed_text();
                    sent.set(String::new());
                    crate::field::empty(&mut editor);
                    send.call(Event::Submit {
                        id: id.clone(),
                        text,
                    });
                }),
                button: true,
                enabled: true,
                colour: self.palette.send.into(),
            },
        )
        .width(Size::fill())
        .height(
            self.height
                .map(|n| Size::px(f32::from(n)))
                .unwrap_or_default(),
        )
    }
}

fn dimension(length: Length) -> Size {
    match length {
        Length::Auto => Size::auto(),
        Length::Px(value) => Size::px(f32::from(value)),
        Length::Percent(value) => Size::percent(f32::from(value) / 100.),
        Length::Flex(value) => Size::flex(f32::from(value)),
        Length::FillMinimum => Size::fill_minimum(),
    }
}
/// Whether a child of a box asks to be as large as its largest sibling across the box: its height in a row, its width
/// in a column.
fn matches_largest_sibling(horizontal: bool, children: &[Node]) -> bool {
    children.iter().any(|child| match child {
        Node::Box { style, .. } | Node::Canvas { style, .. } => {
            (if horizontal {
                style.height
            } else {
                style.width
            }) == Length::FillMinimum
        }
        _ => false,
    })
}

#[derive(PartialEq)]
struct CanvasBox {
    key: peersus_app::ipc::FrameKey,
    a11y: Rc<[peersus_api::canvas::CanvasA11y]>,
    shell: BoxNode,
}

impl Component for CanvasBox {
    fn render_key(&self) -> DiffKey {
        DiffKey::from(&(std::any::TypeId::of::<Self>(), &self.key))
    }

    fn render(&self) -> impl IntoElement {
        BoxNode {
            canvas: Some(crate::canvas_view::mount(&self.key, self.a11y.clone())),
            ..self.shell.clone()
        }
    }
}

thread_local! {
    /// The press a pressed box (observing `press`) took last, by the toolkit's dispatch of it: the boxes around it see the same
    /// press go by and leave it to that box. Weak, so it names nothing once the dispatch is over.
    static PRESS_TAKEN: std::cell::RefCell<std::rc::Weak<std::cell::RefCell<bool>>> =
        const { std::cell::RefCell::new(std::rc::Weak::new()) };
}

/// Whether a pressed box inside this one already took this press: the toolkit hands every box on the way out the one dispatch.
fn pressed_inside(e: &freya::prelude::Event<PointerEventData>) -> bool {
    let this = e.get_prevent_default();
    PRESS_TAKEN.with_borrow(|taken| {
        taken
            .upgrade()
            .is_some_and(|taken| std::rc::Rc::ptr_eq(&taken, &this))
    })
}

fn take_press(e: &freya::prelude::Event<PointerEventData>) {
    let this = e.get_prevent_default();
    PRESS_TAKEN.with_borrow_mut(|taken| *taken = std::rc::Rc::downgrade(&this));
}

#[derive(Clone, PartialEq)]
struct BoxNode {
    id: Option<String>,
    style: Style,
    children: Vec<Node>,
    observe: Vec<Observe>,
    palette: Palette,
    context: Context,
    canvas: Option<crate::canvas_view::Mounted>,
    visibility_sink: Option<State<bool>>,
}

impl Component for BoxNode {
    fn render_key(&self) -> DiffKey {
        self.id
            .as_ref()
            .map(|id| DiffKey::from(&(std::any::TypeId::of::<Self>(), id)))
            .unwrap_or_else(|| self.default_key())
    }

    fn render(&self) -> impl IntoElement {
        let style = &self.style;
        let palette = self.palette;
        // A box that reveals itself opens from nothing to its own height: measured once drawn,
        // then grown to it. The hooks run for every box, so their order never depends on the style;
        // only a revealing box runs its animation, every other one starts finished and draws nothing more.
        let natural = use_state(|| None::<f32>);
        let preview = use_hook(|| {
            self.canvas
                .is_some()
                .then(|| (crate::follow::Motion::default(), State::create(0_u32)))
        });
        let following = style.follow.zip(preview);
        let opening = use_animation_with_dependencies(
            &(self.context.reduced, style.reveal),
            |conf, (reduced, reveal)| {
                conf.on_creation(if *reveal && !*reduced {
                    OnCreation::Run
                } else {
                    OnCreation::Finish
                });
                AnimNum::new(0., 1.)
                    .time(220)
                    .function(Function::Cubic)
                    .ease(Ease::Out)
            },
        );
        // A scrolling box that sits on its lower edge opens on its newest content and stays there while
        // more arrives, unless the person scrolled away from the end (a conversation, a log). Every
        // scrolling box is given this controller: the toolkit's view makes its own hook when it has none,
        // so a box drawn where another stood, one with and one without, would change its hooks.
        let anchored = style.scroll && style.bottom;
        let mut scroll = use_scroll_controller(ScrollConfig::default);
        let laid_out = use_hook(|| std::rc::Rc::new(std::cell::Cell::new(None::<(f64, f64)>)));
        // Room left above content shorter than the viewport, so that it rests on the lower edge. (A
        // minimum height with end alignment offsets the content by the whole minimum in the toolkit.)
        let mut room_above = use_state(|| 0_f32);
        use_side_effect_with_deps(&(anchored, style.gap), {
            let laid_out = laid_out.clone();
            move |&(anchored, gap)| {
                let Some((content, viewport)) = *scroll.bounds.read() else {
                    return;
                };
                let before = laid_out.replace(Some((content.height, viewport.height)));
                if !anchored {
                    room_above.set_if_modified(0.);
                    return;
                }
                let gap = f64::from(gap);
                // The spacer and the gap after it are not content.
                let shown = f64::from(*room_above.peek());
                let natural = content.height - if shown > 0. { shown + gap } else { 0. };
                let room = (viewport.height - natural - gap).max(0.).floor() as f32;
                room_above.set_if_modified(room);
                let follow = match before {
                    None => true,
                    Some((old_content, old_viewport)) => {
                        content.height > old_content
                            && (scroll.position().read().y - (old_content - old_viewport).max(0.))
                                .abs()
                                < 2.
                    }
                };
                if follow {
                    scroll.scroll_to(ScrollPosition::End, Direction::Vertical);
                }
            }
        });
        // A box that scrolls is as tall as its content inside the room it is given. A box of a fixed width is never wider than the
        // room it is in: on a phone or in a narrow card it is cut to that room instead of standing off its edge, clipped.
        let mut node = rect()
            .width(if style.scroll {
                Size::fill()
            } else {
                dimension(style.width)
            })
            .height(if style.scroll {
                Size::auto()
            } else {
                dimension(style.height)
            })
            .padding(f32::from(style.padding))
            .spacing(f32::from(style.gap))
            .corner_radius((
                f32::from(style.radius[0]),
                f32::from(style.radius[1]),
                f32::from(style.radius[2]),
                f32::from(style.radius[3]),
            ));
        if matches!(style.width, Length::Px(_)) && !style.scroll {
            node = node.max_width(Size::percent(100.));
        }
        if style.horizontal {
            node = node.horizontal();
        }
        if style.center {
            node = node.center();
        }
        if style.bottom && !style.scroll {
            node = node.main_align(Alignment::end());
        }
        if style.border {
            node = node.border(Border::new().fill(palette.border).width(1.));
        }
        if let Some(colour) = paint(palette, style.background) {
            node = node.background(colour);
        }
        if style.overlay {
            // Above its siblings, but inside every clip of its ancestors: the toolkit's own overlay layer clears inherited
            // clipping, and an extension's box then painted over the header and the navigation, outside its page. The toolkit
            // paints every element one layer above its parent, so a sibling's text nested a few boxes deep sat higher than an
            // overlay raised by one and showed through it (a pad's "Left click" over an open menu): raised above the deepest
            // subtree a page can hold instead.
            node = node
                .position(Position::new_absolute().top(0.).left(0.))
                .layer(Layer::Relative(crate::window_chrome::GUEST_OVERLAY_RAISE));
        }
        if let Some([x, y]) = style.at {
            node = node.position(
                Position::new_absolute()
                    .left(x as f32 / 1000.)
                    .top(y as f32 / 1000.),
            );
        }
        if style.clip {
            node = node.overflow(Overflow::Clip);
        }
        if let Some(opacity) = style.opacity {
            node = node.opacity(f32::from(opacity) / 10000.);
        }
        // Capture is generic and reports raw coordinates; interpretation belongs to the extension.
        // Cell state never holds a reactive borrow across an application callback.
        // Which pointer pressed this element: the mouse (`Some(None)`) or one finger. With several
        // fingers down, each element follows only its own, so a finger held on one element is not
        // let go when another finger lifts elsewhere (hold a button, drag with another finger).
        let active = use_state(|| std::cell::Cell::new(None::<Option<u64>>));
        // A box observing `press` judges the touch here instead of sending it: a tap, a hold, or (dragged) nothing. Whether the
        // mouse's other button pressed it, which is a hold however short.
        let pressed = self.observe.contains(&Observe::Press);
        let touch = use_state(|| std::cell::Cell::new(crate::view::Hold::default()));
        let other_button = use_state(|| std::cell::Cell::new(false));
        // A box observing `reorder` is judged here too, and dragged to another place in its list: with the mouse at once, with a
        // finger after it was held. Where the press began and whether the mouse made it.
        let reordering = try_consume_context::<Reordering>()
            .filter(|_| self.id.is_some() && self.observe.contains(&Observe::Reorder));
        let judged = pressed || reordering.is_some();
        let began = use_state(|| std::cell::Cell::new(None::<(f32, f32)>));
        let by_mouse = use_state(|| std::cell::Cell::new(false));
        // Where it is drawn, from where it is laid out: under the pointer while it is dragged, out of the way of the box dragged
        // in its list, or where it was let go. Slid there, but for the box under the pointer and once the page's tree has put
        // every box in its place.
        let (shift, follows) = match (&reordering, &self.id) {
            (Some(reordering), Some(id)) => match &*reordering.drag.read() {
                Some(drag) if drag.id == *id && !drag.settling => (drag.at - drag.from, true),
                Some(drag) => (
                    reordering
                        .lists
                        .shifts(&drag.id, drag.at)
                        .get(id)
                        .copied()
                        .unwrap_or(0.),
                    false,
                ),
                None => (0., true),
            },
            _ => (0., true),
        };
        let shown = use_hook(|| Rc::new(std::cell::Cell::new(0_f32)));
        let slide = use_animation_with_dependencies(&(shift, follows, self.context.reduced), {
            let shown = shown.clone();
            move |conf, (to, at_once, reduced)| {
                conf.on_creation(OnCreation::Finish);
                conf.on_change(OnChange::Rerun);
                AnimNum::new(shown.get(), *to)
                    .time(if *at_once || *reduced { 1 } else { 180 })
                    .function(Function::Cubic)
                    .ease(Ease::Out)
            }
        });
        let shift = slide.get().value();
        shown.set(shift);
        // A box observing `back` takes Back while it is on the page, once what the application opened over it is closed: told
        // by the id it has now, which the extension may change while it keeps taking Back.
        let back_id = self
            .id
            .as_ref()
            .filter(|_| self.observe.contains(&Observe::Back))
            .cloned();
        let back_to = use_hook(|| std::rc::Rc::new(std::cell::RefCell::new(None::<String>)));
        back_to.replace(back_id.clone());
        crate::back::use_page_back(
            back_id.is_some(),
            EventHandler::new({
                let (back_to, send) = (back_to.clone(), self.context.send.handler.clone());
                move |()| {
                    if let Some(id) = back_to.borrow().clone() {
                        send.call(Event::Back { id });
                    }
                }
            }),
        );
        // Only a box explicitly requesting pinch may capture two contacts.
        let contacts = use_state(|| std::cell::Cell::new([None::<(u64, i32, i32)>; 2]));
        let initial_distance = use_state(|| std::cell::Cell::new(0_f64));
        // The two-touch line's last angle (radians) and how far it has turned since the second touch, unwrapped past a half turn.
        let turned = use_state(|| std::cell::Cell::new((0_f64, 0_f64)));
        // What this box last measured, and what its extension was last told, shared with the registry below (never the
        // toolkit's own storage, which another component's removal must not touch).
        let measured = use_hook(|| std::rc::Rc::new(std::cell::Cell::new(None::<Bounds>)));
        let reported = use_hook(|| std::rc::Rc::new(std::cell::Cell::new(SizeSaid::default())));
        let serial = use_hook(next_view);
        let registered = use_hook(|| std::rc::Rc::new(std::cell::RefCell::new(None::<MeasureKey>)));
        let own_visibility = use_state(|| {
            // A replacement box starts unmeasured, even if the interval's previous child was visible.
            if let Some(mut sink) = self.visibility_sink {
                sink.set_if_modified(false);
            }
            false
        });
        let mut visible = self.visibility_sink.unwrap_or(own_visibility);
        let visibility_id = self
            .id
            .as_ref()
            .filter(|_| self.observe.contains(&Observe::Visibility))
            .cloned();
        let observed = visibility_id.is_some();
        let foreground = observed && crate::foreground::active();
        let visibility_send = self.context.send.handler.clone();
        let is_visible = observed && *visible.read();
        use_side_effect_with_deps(&(visibility_id.clone(), is_visible, foreground), {
            let send = visibility_send.clone();
            move |(id, visible, foreground)| {
                if let Some(id) = id {
                    send.call(Event::Visibility {
                        id: id.clone(),
                        visible: *visible,
                        foreground: *foreground,
                    });
                }
            }
        });
        use_drop(move || {
            if let Some(id) = &visibility_id {
                visibility_send.call(Event::Visibility {
                    id: id.clone(),
                    visible: false,
                    foreground: false,
                });
            }
        });
        if observed || self.visibility_sink.is_some() {
            // Toolkit visibility follows ancestor clipping (including scroll viewports).
            node = node
                .on_visible(move |_| visible.set_if_modified(true))
                .on_hidden(move |_| visible.set_if_modified(false));
        }
        use_drop({
            let registered = registered.clone();
            move || {
                if let Some(key) = registered.borrow_mut().take() {
                    forget_measure(&key, serial);
                }
            }
        });
        // A previewed canvas needs distinct timestamps to match gestures to frame acknowledgments.
        let next_at = {
            let motion = following.as_ref().map(|(_, (motion, _))| motion.clone());
            move || {
                let now = crate::monotonic_ms();
                motion
                    .as_ref()
                    .map_or(now, |motion| motion.gestures().stamp(now))
            }
        };
        if let Some(id) = &self.id {
            // Says the box's measure if `SizeSaid::wants` it: `input` before pointer or wheel input is said.
            let say: Option<std::rc::Rc<dyn Fn(bool)>> =
                self.observe.contains(&Observe::Size).then(|| {
                    let is_canvas = self.canvas.is_some();
                    let metrics = self.canvas.as_ref().and_then(|canvas| {
                        canvas.measure(palette, || reported.set(SizeSaid::default()))
                    });
                    let padding = style.padding;
                    let (send, id) = (self.context.send.handler.as_ref().clone(), id.clone());
                    let (measured, reported) = (measured.clone(), reported.clone());
                    std::rc::Rc::new(move |input: bool| {
                        let Some(bounds) = measured.get() else {
                            return;
                        };
                        if (!is_canvas || metrics.is_some()) && reported.get().wants(bounds, input)
                        {
                            let mut said = reported.get();
                            said.said(bounds);
                            reported.set(said);
                            send.call(match metrics {
                                Some(metrics) => metrics.event(id.clone(), bounds, padding),
                                None => Event::Size {
                                    id: id.clone(),
                                    x: bounds.0,
                                    y: bounds.1,
                                    width: bounds.2,
                                    height: bounds.3,
                                },
                            });
                        }
                    }) as std::rc::Rc<dyn Fn(bool)>
                });
            if let Some(say) = &say {
                let key = (
                    self.context.send.plugin.clone(),
                    if self.canvas.is_some() {
                        self.context.send.page.clone()
                    } else {
                        self.context.send.measurement_page.clone()
                    },
                    id.clone(),
                );
                remember_measure(&key, serial, {
                    let (say, reported) = (say.clone(), reported.clone());
                    std::rc::Rc::new(move || {
                        // Said again whatever was said before: another place of the same page may have said its own.
                        reported.set(SizeSaid::default());
                        say(false);
                    })
                });
                if let Some(previous) = registered.borrow_mut().replace(key.clone())
                    && previous != key
                {
                    forget_measure(&previous, serial);
                }
                if self.canvas.is_some() {
                    say(false);
                }
                let (say, measured) = (say.clone(), measured.clone());
                node = node.on_sized(move |e: freya::prelude::Event<SizedEventData>| {
                    measured.set(Some((
                        (e.area.min_x() * 1000.) as i32,
                        (e.area.min_y() * 1000.) as i32,
                        (e.area.width() * 1000.) as u32,
                        (e.area.height() * 1000.) as u32,
                    )));
                    say(false);
                });
            } else if let Some(previous) = registered.borrow_mut().take() {
                forget_measure(&previous, serial);
            }
            if self.observe.contains(&Observe::Wheel) {
                let (send, id, say) = (
                    self.context.send.handler.as_ref().clone(),
                    id.clone(),
                    say.clone(),
                );
                let (following, next_at) = (following.clone(), next_at.clone());
                node = node.on_wheel(move |e: freya::prelude::Event<WheelEventData>| {
                    e.stop_propagation();
                    if let Some(say) = &say {
                        say(true);
                    }
                    let at = next_at();
                    let x = (e.global_location.x * 1000.) as i32;
                    let y = (e.global_location.y * 1000.) as i32;
                    let dy = (e.delta_y * 1000.) as i32;
                    if let Some((follow, (motion, moved))) = &following {
                        let about = motion.about(x as f32 / 1000., y as f32 / 1000.);
                        motion
                            .gestures()
                            .wheel(at, *follow, f64::from(dy) / 1000., about);
                        let mut moved = *moved;
                        let next = moved.peek().wrapping_add(1);
                        moved.set(next);
                    }
                    send.call(Event::Wheel {
                        id: id.clone(),
                        x,
                        y,
                        dx: (e.delta_x * 1000.) as i32,
                        dy,
                        at,
                    });
                });
            }
            let emit = {
                let (send, id) = (self.context.send.handler.as_ref().clone(), id.clone());
                let (following, next_at) = (following.clone(), next_at.clone());
                let reordering = reordering.clone();
                EventHandler::new(move |(phase, x, y): (PointerPhase, i32, i32)| {
                    if let Some(say) = &say {
                        say(true);
                    }
                    if judged {
                        let window = (x as f32 / 1000., y as f32 / 1000.);
                        let now = crate::monotonic_ms();
                        let mut gesture = touch.peek().get();
                        // A drag of a box of a list moves the box, and is neither a press nor a hold.
                        if let Some(reordering) = &reordering {
                            let mut drag = reordering.drag;
                            let mine = drag
                                .peek()
                                .as_ref()
                                .filter(|drag| drag.id == id && !drag.settling)
                                .cloned();
                            let from = began.peek().get();
                            match phase {
                                PointerPhase::Down => began.peek().set(Some(window)),
                                PointerPhase::Move if mine.is_some() => {
                                    drag.set(mine.map(|mine| Drag {
                                        at: window.1,
                                        ..mine
                                    }));
                                    return;
                                }
                                PointerPhase::Move => {
                                    let strays = from.is_some_and(|from| {
                                        (window.0 - from.0).hypot(window.1 - from.1)
                                            > crate::view::TAP_SLOP
                                    });
                                    let takes = !other_button.peek().get()
                                        && (by_mouse.peek().get() || gesture.is_holding(now));
                                    if strays
                                        && takes
                                        && let Some(from) = from
                                    {
                                        gesture.cancel();
                                        touch.peek().set(gesture);
                                        drag.set(Some(Drag {
                                            id: id.clone(),
                                            from: from.1,
                                            at: window.1,
                                            settling: false,
                                            serial: DRAGS
                                                .fetch_add(1, std::sync::atomic::Ordering::Relaxed),
                                        }));
                                        return;
                                    }
                                }
                                PointerPhase::Up | PointerPhase::Cancel if mine.is_some() => {
                                    began.peek().set(None);
                                    gesture.cancel();
                                    touch.peek().set(gesture);
                                    let Some(mine) = mine else {
                                        return;
                                    };
                                    // Let go, it goes where it was let go and waits there for the page's tree; taken away,
                                    // it goes back where it stood.
                                    let at = if phase == PointerPhase::Up {
                                        window.1
                                    } else {
                                        mine.from
                                    };
                                    let serial = mine.serial;
                                    drag.set(Some(Drag {
                                        at,
                                        settling: true,
                                        ..mine
                                    }));
                                    if phase == PointerPhase::Up
                                        && let Some(before) = reordering.lists.landing(&id, at)
                                    {
                                        send.call(Event::Reorder {
                                            id: id.clone(),
                                            before,
                                        });
                                    }
                                    (reordering.settled)(serial);
                                    return;
                                }
                                PointerPhase::Up | PointerPhase::Cancel => began.peek().set(None),
                            }
                        }
                        let ended = match phase {
                            PointerPhase::Down => {
                                gesture.down(window, now);
                                None
                            }
                            PointerPhase::Move => {
                                gesture.moved(window);
                                None
                            }
                            // Not a palm-sized circle: any lifted touch that was not dragged counts, a quick click too.
                            PointerPhase::Up => Some(gesture.up_after(window, now, 0)),
                            PointerPhase::Cancel => {
                                gesture.cancel();
                                None
                            }
                        };
                        touch.peek().set(gesture);
                        let id = id.clone();
                        match ended {
                            Some(_) if !pressed => {}
                            Some(crate::view::Ended::Tap) if !other_button.peek().get() => {
                                send.call(Event::Press { id });
                            }
                            Some(crate::view::Ended::Tap | crate::view::Ended::Hold) => {
                                send.call(Event::Hold { id });
                            }
                            _ => {}
                        }
                        return;
                    }
                    let at = next_at();
                    if let Some((follow, (motion, moved))) = &following {
                        let mut gestures = motion.gestures();
                        match phase {
                            PointerPhase::Down => {
                                if follow.drag {
                                    gestures.press(x, y);
                                }
                            }
                            PointerPhase::Move => {
                                if follow.drag {
                                    gestures.drag(at, x, y);
                                }
                            }
                            PointerPhase::Up | PointerPhase::Cancel => gestures.release(),
                        }
                        drop(gestures);
                        let mut moved = *moved;
                        let next = moved.peek().wrapping_add(1);
                        moved.set(next);
                    }
                    send.call(Event::Pointer {
                        id: id.clone(),
                        phase,
                        x,
                        y,
                        at,
                    });
                })
            };
            let position = |e: &PointerEventData| {
                let p = e.global_location();
                ((p.x * 1000.) as i32, (p.y * 1000.) as i32)
            };
            let finger = |e: &PointerEventData| match e {
                PointerEventData::Touch(touch) => Some(touch.finger_id),
                PointerEventData::Mouse(_) => None,
            };
            let pinch = self.observe.contains(&Observe::Pinch);
            let rotate = self.observe.contains(&Observe::Rotate);
            // Two touches are followed for either gesture; each is sent only to a box that asked for it.
            let two_touches = pinch || rotate;
            let pinch_event = {
                let (id, send) = (id.clone(), self.context.send.handler.as_ref().clone());
                let (following, next_at) = (following.clone(), next_at.clone());
                EventHandler::new(move |begin: bool| {
                    let [Some((_, ax, ay)), Some((_, bx, by))] = contacts.peek().get() else {
                        return;
                    };
                    let (dx, dy) = (f64::from(bx) - f64::from(ax), f64::from(by) - f64::from(ay));
                    let distance = dx.hypot(dy).max(1.);
                    if begin {
                        initial_distance.peek().set(distance);
                    }
                    let (x, y) = (ax.midpoint(bx), ay.midpoint(by));
                    let at = next_at();
                    if pinch {
                        let scale = (10000. * distance / initial_distance.peek().get())
                            .round()
                            .max(1.) as u32;
                        if let Some((follow, (motion, moved))) = &following
                            && follow.pinch
                        {
                            let about = motion.about(x as f32 / 1000., y as f32 / 1000.);
                            motion.gestures().pinch(at, scale, begin, about);
                            let mut moved = *moved;
                            let next = moved.peek().wrapping_add(1);
                            moved.set(next);
                        }
                        send.call(Event::Pinch {
                            id: id.clone(),
                            x,
                            y,
                            scale,
                            begin,
                            at,
                        });
                    }
                    if rotate {
                        // Screen y grows downwards, so a growing angle is a clockwise turn.
                        let angle = dy.atan2(dx);
                        let (last, total) = turned.peek().get();
                        let total = if begin {
                            0.
                        } else {
                            let step = (angle - last + std::f64::consts::PI)
                                .rem_euclid(std::f64::consts::TAU)
                                - std::f64::consts::PI;
                            total + step
                        };
                        turned.peek().set((angle, total));
                        let turn = (total.to_degrees() * 100.)
                            .round()
                            .clamp(f64::from(i32::MIN), f64::from(i32::MAX))
                            as i32;
                        // Its own `at`, later than the pinch's: every gesture event of a box is later than the one before it.
                        let at = if pinch { next_at() } else { at };
                        send.call(Event::Rotate {
                            id: id.clone(),
                            x,
                            y,
                            turn,
                            begin,
                            at,
                        });
                    }
                })
            };
            node = node
                .on_pointer_down({
                    let emit = emit.clone();
                    let pinch_event = pinch_event.clone();
                    move |e: freya::prelude::Event<PointerEventData>| {
                        // A press a pressed box inside this one took is not this box's too. A pressed box lets the press go on,
                        // so that the box that scrolls around it starts a drag; every other box keeps it to itself.
                        if pressed_inside(&e) {
                            return;
                        }
                        if judged {
                            take_press(&e);
                            other_button.peek().set(matches!(
                                e.data(),
                                PointerEventData::Mouse(mouse) if mouse.button == Some(MouseButton::Right)
                            ));
                        } else {
                            e.stop_propagation();
                        }
                        // An element pressed by one finger stays that finger's until it lifts; the
                        // mouse, whose release may be lost outside the window, can always press again.
                        let pointer = finger(&e);
                        if two_touches && let Some(id) = pointer {
                            let mut slots = contacts.peek().get();
                            if slots.iter().flatten().any(|s| s.0 == id) {
                                return;
                            }
                            let Some(slot) = slots.iter_mut().find(|s| s.is_none()) else {
                                return;
                            };
                            let (x, y) = position(&e);
                            *slot = Some((id, x, y));
                            contacts.peek().set(slots);
                            if slots.iter().all(Option::is_some) {
                                active.peek().set(None);
                                emit.call((PointerPhase::Cancel, x, y));
                                pinch_event.call(true);
                                return;
                            }
                        }
                        if let (Some(Some(holder)), Some(new)) = (active.peek().get(), pointer)
                            && holder != new
                        {
                            return;
                        }
                        active.peek().set(Some(pointer));
                        by_mouse.peek().set(pointer.is_none());
                        let (x, y) = position(&e);
                        emit.call((PointerPhase::Down, x, y));
                    }
                })
                .on_capture_global_pointer_move({
                    let emit = emit.clone();
                    move |e: freya::prelude::Event<PointerEventData>| {
                        if two_touches && let Some(id) = finger(&e) {
                            let mut slots = contacts.peek().get();
                            if let Some(slot) = slots.iter_mut().flatten().find(|s| s.0 == id) {
                                let (x, y) = position(&e);
                                *slot = (id, x, y);
                                contacts.peek().set(slots);
                                if slots.iter().all(Option::is_some) {
                                    pinch_event.call(false);
                                    return;
                                }
                            }
                        }
                        if active.peek().get() == Some(finger(&e)) {
                            let (x, y) = position(&e);
                            emit.call((PointerPhase::Move, x, y));
                        }
                    }
                })
                .on_global_pointer_up({
                    let emit = emit.clone();
                    move |e: freya::prelude::Event<PointerEventData>| {
                        if two_touches && let Some(id) = finger(&e) {
                            contacts
                                .peek()
                                .set(contacts.peek().get().map(|s| s.filter(|t| t.0 != id)));
                        }
                        if active.peek().get() == Some(finger(&e)) {
                            active.peek().set(None);
                            let (x, y) = position(&e);
                            emit.call((PointerPhase::Up, x, y));
                        }
                    }
                })
                .on_touch_cancel(move |e: freya::prelude::Event<TouchEventData>| {
                    if two_touches {
                        contacts.peek().set(
                            contacts
                                .peek()
                                .get()
                                .map(|s| s.filter(|t| t.0 != e.finger_id)),
                        );
                    }
                    if active.peek().get() == Some(Some(e.finger_id)) {
                        active.peek().set(None);
                        emit.call((PointerPhase::Cancel, 0, 0));
                    }
                });
        }
        if let Some(canvas) = &self.canvas {
            node = node.child(canvas.bitmap(
                following.map(|(_, preview)| preview),
                self.context.send.handler.clone(),
            ));
        } else {
            let content = if style.wrap {
                Content::wrap_spacing(f32::from(style.gap))
            } else if matches_largest_sibling(style.horizontal, &self.children) {
                // The toolkit sizes a child to its largest sibling only in a box laid out to fit them.
                Content::fit()
            } else {
                Content::flex()
            };
            let room = *room_above.read();
            node = node
                .content(content)
                .maybe_child((anchored && room > 0.).then(|| rect().height(Size::px(room))))
                .children(
                    self.children
                        .iter()
                        .map(|child| draw(child, palette, &self.context)),
                );
        }
        let node: Element = if style.scroll {
            // While a box of the page is dragged into another place, the finger is that box's, not the scroll's.
            let dragging =
                try_consume_context::<Reordering>().is_some_and(|reordering| reordering.dragging());
            ScrollView::new_controlled(scroll)
                .width(dimension(style.width))
                .height(dimension(style.height))
                .drag_scrolling(!dragging)
                .child(node)
                .into()
        } else {
            node.into()
        };
        // A box of a list is laid out where it stands in the list, and drawn where it is dragged or makes room, the one dragged
        // above the others; where it stands is what it is let go against.
        let node: Element = match (&reordering, &self.id) {
            (Some(reordering), Some(id)) => {
                let carried = reordering
                    .drag
                    .peek()
                    .as_ref()
                    .is_some_and(|drag| drag.id == *id);
                let (lists, id) = (reordering.lists.clone(), id.clone());
                rect()
                    .width(dimension(style.width))
                    .offset_y(shift)
                    .maybe(carried, |el| {
                        el.layer(Layer::Relative(crate::window_chrome::GUEST_OVERLAY_RAISE))
                            .opacity(0.9)
                    })
                    .on_sized(move |e: freya::prelude::Event<SizedEventData>| {
                        lists.laid_out(&id, e.area.min_y(), e.area.max_y());
                    })
                    .child(node)
                    .into()
            }
            _ => node,
        };
        if style.reveal {
            let progress = opening.get().value();
            let measured = rect()
                .width(if style.width == Length::Auto {
                    Size::auto()
                } else {
                    Size::fill()
                })
                .on_sized(move |e: freya::prelude::Event<SizedEventData>| {
                    let mut natural = natural;
                    natural.set_if_modified(Some(e.area.height()));
                })
                .child(node);
            // Grown from nothing while it opens; then its own height, free to change with its content.
            let height = match *natural.read() {
                _ if progress >= 1. => Size::auto(),
                Some(full) => Size::px(full * progress),
                None => Size::px(0.),
            };
            return rect()
                .width(dimension(style.width))
                .height(height)
                .overflow(Overflow::Clip)
                .opacity(progress)
                .child(measured)
                .into();
        }
        node
    }
}

#[derive(PartialEq)]
struct IntervalNode {
    id: String,
    milliseconds: u16,
    child: Node,
    palette: Palette,
    context: Context,
}

impl Component for IntervalNode {
    fn render(&self) -> impl IntoElement {
        let visible = use_state(|| false);
        let tracks_box = matches!(self.child, Node::Box { .. });
        let can_tick =
            move |tracks_box: bool| crate::foreground::shown() && (!tracks_box || visible());
        let running = use_state(|| Cell::new(false));
        let clock = use_reactive(&(
            self.id.clone(),
            self.milliseconds,
            self.context.send.clone(),
            tracks_box,
        ));
        use_future(move || {
            let (id, milliseconds, send, tracks_box) = clock.read().clone();
            let enabled = can_tick(tracks_box);
            let was_running = running.peek().replace(enabled);
            async move {
                if !enabled {
                    return;
                }
                let mut ticks = crate::link::clock(
                    crate::monotonic_ms,
                    std::time::Duration::from_millis(u64::from(milliseconds)),
                );
                let emit = |at| send.handler.call(Event::Tick { id: id.clone(), at });
                // Cadence changes replace the clock without another immediate tick.
                if !was_running {
                    let at = *ticks.borrow_and_update();
                    emit(at);
                }
                while ticks.changed().await.is_ok() && can_tick(tracks_box) {
                    let at = *ticks.borrow_and_update();
                    emit(at);
                }
            }
        });
        draw_with_visibility(
            &self.child,
            self.palette,
            &self.context,
            tracks_box.then_some(visible),
        )
    }
}

#[cfg(all(test, feature = "headless"))]
mod interval_tests {
    use super::*;
    use crate::foreground::Activity;
    use freya_testing::TestingRunner;
    use std::time::Duration;
    use tokio::sync::watch;

    const AWAKE: Activity = Activity {
        resumed: true,
        screen_on: true,
    };

    #[derive(Clone, Copy)]
    struct Inputs {
        focus: State<bool>,
        drawable: State<bool>,
        milliseconds: State<u16>,
    }

    struct Fixture {
        window: TestingRunner,
        inputs: Inputs,
        activity: watch::Sender<Activity>,
        ticks: Rc<Cell<u32>>,
    }

    impl Fixture {
        fn new(
            milliseconds: u16,
            child: Node,
            wrap: impl Fn(Element) -> Element + 'static,
            activity: Option<Activity>,
        ) -> Self {
            let (lifecycle, source) = watch::channel(activity.unwrap_or(AWAKE));
            let ticks = Rc::new(Cell::new(0));
            let sink = ticks.clone();
            let (window, inputs) = TestingRunner::new(
                move || {
                    let inputs = use_consume::<Inputs>();
                    if activity.is_some() {
                        crate::foreground::fixture(inputs.focus, inputs.drawable, source.clone());
                    }
                    let sink = sink.clone();
                    wrap(
                        IntervalNode {
                            id: "clock".into(),
                            milliseconds: (inputs.milliseconds)(),
                            child: child.clone(),
                            palette: crate::theme::DARK,
                            context: Context {
                                send: Send {
                                    handler: Rc::new(EventHandler::new(move |event| {
                                        if let Event::Tick { id, .. } = event {
                                            assert_eq!(id, "clock");
                                            sink.set(sink.get() + 1);
                                        }
                                    })),
                                    plugin: PluginId::new("fixture").unwrap(),
                                    page: "page".into(),
                                    measurement_page: "page".into(),
                                },
                                avatars: Avatars::default(),
                                reduced: true,
                                pictures: crate::shelf::Held(Default::default()),
                            },
                        }
                        .into(),
                    )
                },
                (200., 200.).into(),
                |runner| {
                    runner.provide_root_context(|| Inputs {
                        focus: State::create(true),
                        drawable: State::create(true),
                        milliseconds: State::create(milliseconds),
                    })
                },
                1.,
            );
            Self {
                window,
                inputs,
                activity: lifecycle,
                ticks,
            }
        }

        fn settle(&mut self) {
            self.window.poll_n(Duration::ZERO, 8);
        }

        fn wait_for_ticks(&mut self, count: u32) {
            let deadline = Instant::now() + Duration::from_secs(2);
            while self.ticks.get() < count {
                assert!(Instant::now() < deadline, "expected at least {count} ticks");
                self.window.poll_n(Duration::from_millis(5), 1);
            }
        }

        fn expect_quiet(&mut self, duration: Duration, message: &str) {
            self.settle();
            let before = self.ticks.get();
            self.window.poll(Duration::from_millis(5), duration);
            assert_eq!(self.ticks.get(), before, "{message}");
        }
    }

    fn clock_box() -> Node {
        Node::Box {
            id: None,
            style: Style {
                width: Length::Px(120),
                height: Length::Px(60),
                ..Style::default()
            },
            children: Vec::new(),
            observe: Vec::new(),
        }
    }

    #[test]
    fn an_open_pages_tick_cadence_changes_without_reopening_it() {
        let child = Node::parse(&serde_json::json!({"k":"text","text":"Clock"})).unwrap();
        let mut fixture = Fixture::new(5_000, child, std::convert::identity, Some(AWAKE));
        fixture.settle();
        let before = fixture.ticks.get();
        fixture.inputs.milliseconds.set(100);
        fixture.wait_for_ticks(before + 2);
        fixture.inputs.milliseconds.set(5_000);
        fixture.expect_quiet(
            Duration::from_millis(450),
            "the previous fast clock is still running",
        );
    }

    #[test]
    fn an_interval_pauses_when_scrolled_out_and_ticks_on_partial_return() {
        let mut fixture = Fixture::new(
            250,
            clock_box(),
            |clock| {
                ScrollView::new()
                    .width(Size::px(150.))
                    .height(Size::px(100.))
                    .child(clock)
                    .child(rect().height(Size::px(400.)))
                    .into()
            },
            Some(AWAKE),
        );
        fixture.wait_for_ticks(1);
        fixture.window.scroll_at((40., 40.), (0., -200.));
        fixture.expect_quiet(
            Duration::from_millis(350),
            "the clipped interval kept ticking",
        );

        let before = fixture.ticks.get();
        // Of the 60-pixel box, only the bottom 30 pixels are back in the viewport.
        fixture.window.scroll_at((40., 40.), (0., 170.));
        fixture.settle();
        assert_eq!(
            fixture.ticks.get(),
            before + 1,
            "no immediate tick on return"
        );
        fixture.wait_for_ticks(before + 2);
    }

    #[test]
    fn an_interval_pauses_while_its_window_is_not_shown() {
        let mut fixture = Fixture::new(100, clock_box(), std::convert::identity, Some(AWAKE));
        fixture.wait_for_ticks(1);
        for (hidden, message) in [
            (
                Activity {
                    resumed: false,
                    ..AWAKE
                },
                "the activity is suspended",
            ),
            (
                Activity {
                    screen_on: false,
                    ..AWAKE
                },
                "the screen is off",
            ),
        ] {
            fixture.activity.send_replace(hidden);
            fixture.expect_quiet(Duration::from_millis(200), message);
            let before = fixture.ticks.get();
            fixture.activity.send_replace(AWAKE);
            fixture.settle();
            assert_eq!(fixture.ticks.get(), before + 1, "no immediate tick on wake");
        }

        let mut size = fixture
            .window
            .run_in(|| Platform::get().current_window().root_size);
        size.set(Size2D::new(0., 200.));
        fixture.expect_quiet(Duration::from_millis(200), "the window has zero width");
    }

    #[test]
    fn an_interval_keeps_ticking_when_its_window_loses_focus() {
        let mut fixture = Fixture::new(100, clock_box(), std::convert::identity, Some(AWAKE));
        fixture.wait_for_ticks(1);
        fixture.inputs.focus.set(false);
        // The desktop also clears the foreground drawable flag on focus loss.
        fixture.inputs.drawable.set(false);
        fixture.wait_for_ticks(fixture.ticks.get() + 2);
    }

    #[test]
    fn an_interval_does_not_tick_in_a_standalone_measurement() {
        let mut fixture = Fixture::new(100, clock_box(), std::convert::identity, None);
        fixture.expect_quiet(Duration::from_millis(200), "there is no foreground context");
        assert_eq!(fixture.ticks.get(), 0);
    }
}

#[cfg(all(test, feature = "headless", not(target_os = "android")))]
#[test]
fn an_observed_box_follows_native_focus_minimize_activity_and_screen_transitions() {
    use crate::link::Activity;
    use std::{
        cell::RefCell,
        rc::Rc,
        time::{Duration, Instant},
    };

    let awake = Activity {
        resumed: true,
        screen_on: true,
    };
    let (activity, source) = tokio::sync::watch::channel(awake);
    let observed = Rc::new(RefCell::new(Vec::new()));
    let sink = observed.clone();
    let (mut window, (mut focus, mut drawable)) = freya_testing::TestingRunner::new(
        move || {
            let &(focus, drawable) = &use_consume::<(State<bool>, State<bool>)>();
            crate::foreground::fixture(focus, drawable, source.clone());
            let sink = sink.clone();
            BoxNode {
                id: Some("observed".into()),
                style: Style {
                    width: Length::Px(130),
                    height: Length::Px(44),
                    ..Style::default()
                },
                children: Vec::new(),
                observe: vec![Observe::Visibility],
                palette: crate::theme::DARK,
                canvas: None,
                visibility_sink: None,
                context: Context {
                    send: Send {
                        handler: Rc::new(EventHandler::new(move |event| {
                            sink.borrow_mut().push(event)
                        })),
                        plugin: peersus_core::plugins::PluginId::new("fixture").unwrap(),
                        page: "page".into(),
                        measurement_page: "page".into(),
                    },
                    avatars: Avatars::default(),
                    reduced: true,
                    pictures: crate::shelf::Held(Default::default()),
                },
            }
        },
        (200., 200.).into(),
        |runner| runner.provide_root_context(|| (State::create(true), State::create(true))),
        1.,
    );
    let mut expect = |wanted| {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            window.poll_n(Duration::from_millis(5), 2);
            if observed.borrow().last().is_some_and(|e| matches!(e, Event::Visibility { visible:true, foreground,.. } if *foreground==wanted)) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "expected foreground {wanted}: {:?}",
                observed.borrow()
            );
        }
        observed.borrow_mut().clear();
    };
    expect(true);
    focus.set(false);
    expect(false);
    focus.set(true);
    expect(true);
    drawable.set(false);
    expect(false);
    drawable.set(true);
    expect(true);
    activity.send_replace(Activity {
        resumed: false,
        ..awake
    });
    expect(false);
    activity.send_replace(awake);
    expect(true);
    activity.send_replace(Activity {
        screen_on: false,
        ..awake
    });
    expect(false);
    activity.send_replace(awake);
    expect(true);
}

#[cfg(test)]
mod measure_tests {
    use super::*;

    #[test]
    fn when_one_place_of_a_page_goes_the_place_that_stays_says_its_size_again() {
        let template: Page = serde_json::from_value(serde_json::json!({
            "id":"mon","placement":"settings","label":"Info","surface":"elements",
            "source":{"service":"info.page","method":"view"}
        }))
        .unwrap();
        let copy = Page {
            id: "show-info".into(),
            placement: Placement::Primary,
            ..template.clone()
        };
        let pages = [template.clone(), copy.clone()];
        let key: MeasureKey = (
            peersus_core::plugins::PluginId::new("monitor").unwrap(),
            measurement_page(&pages, &template),
            "width".into(),
        );
        let said = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let place = |name: &'static str| -> std::rc::Rc<dyn Fn()> {
            let said = said.clone();
            std::rc::Rc::new(move || said.borrow_mut().push(name))
        };
        let (page, settings) = (next_view(), next_view());
        let primary_key = (
            key.0.clone(),
            measurement_page(&pages, &copy),
            key.2.clone(),
        );
        remember_measure(&primary_key, page, place("page"));
        remember_measure(&key, settings, place("settings"));
        // Drawn again: renewed, not added twice.
        remember_measure(&key, settings, place("settings"));
        // The settings close: the page says its size again, once.
        forget_measure(&key, settings);
        assert_eq!(*said.borrow(), ["page"]);
        // The page goes too: nobody is left to say anything, and nothing is kept for the page.
        forget_measure(&key, page);
        assert_eq!(*said.borrow(), ["page"]);
        assert!(MEASURED.with(|measured| !measured.borrow().contains_key(&key)));
    }

    #[test]
    fn a_translucent_shapes_layer_covers_its_sharp_corner_and_no_more_of_the_drawing() {
        let shape = |round| Shape {
            // A thin wedge whose tip at x=100 is sharp: a mitred stroke reaches well past it.
            path: "M0 0 L100 5 L0 10 Z".into(),
            stroke: Colour::Border,
            line: 100,
            fill: Colour::Accent,
            opacity: Some(5000),
            round,
        };
        let drawing = SkRect::from_wh(1000., 1000.);
        let sharp = Painted::of(
            outline(&shape(false).path),
            &shape(false),
            crate::theme::DARK,
        )
        .unwrap();
        let area = covered(&sharp, 1., drawing);
        // Ten pixels of stroke with Skia's miter limit of four: the tip may reach twenty pixels past the outline.
        assert!(area.right() >= 120., "the miter tip is cut: {area:?}");
        assert!(
            area.width() < drawing.width(),
            "the layer must not cover the whole drawing"
        );
        let round =
            Painted::of(outline(&shape(true).path), &shape(true), crate::theme::DARK).unwrap();
        assert!((covered(&round, 1., drawing).right() - 105.).abs() < 0.01);
        // Wholly outside: nothing to cover.
        assert!(covered(&sharp, 1., SkRect::new(500., 500., 600., 600.)).is_empty());
    }

    #[test]
    fn a_box_that_only_moves_is_not_said_until_input_from_it_needs_where_it_is() {
        let said = |bounds: Bounds| {
            let mut said = SizeSaid::default();
            said.said(bounds);
            said
        };
        let first = (0, 100_000, 200_000, 120_000);
        assert!(SizeSaid::default().wants(first, false), "the first measure");
        // Scrolled: the same box, lower. Not said on its own, however many frames the scroll takes.
        let scrolled = (0, 40_000, 200_000, 120_000);
        assert!(!said(first).wants(scrolled, false));
        // Touched after it moved: said first, so the touch is read against where the box is.
        assert!(said(first).wants(scrolled, true));
        assert!(!said(scrolled).wants(scrolled, true), "nothing moved");
        // A change of size is said.
        assert!(said(scrolled).wants((0, 40_000, 180_000, 120_000), false));
    }

    #[test]
    fn a_size_that_swings_back_and_forth_stops_being_said_and_a_new_one_is_said_again() {
        let (wide, narrow) = ((0, 0, 212_000, 120_000), (0, 0, 209_000, 120_000));
        let mut state = SizeSaid::default();
        let mut sent = 0;
        // The page answers each width with the other one, for as long as it is asked: a frame each time.
        for frame in 0..100 {
            let measured = if frame % 2 == 0 { wide } else { narrow };
            if state.wants(measured, false) {
                state.said(measured);
                sent += 1;
            }
        }
        assert_eq!(
            sent,
            2 + usize::from(SIZE_SWINGS),
            "said a few times, then no more"
        );
        // The window is resized: a width that is neither is said, and the count starts again.
        let resized = (0, 0, 400_000, 120_000);
        assert!(state.wants(resized, false));
        state.said(resized);
        assert!(state.wants(wide, false));
        // Three sizes in turn are caught the same way.
        let mut cycle = SizeSaid::default();
        let mut sent = 0;
        for frame in 0..99u32 {
            let measured = (0, 0, (200 + frame % 3) * 1000, 120_000);
            if cycle.wants(measured, false) {
                cycle.said(measured);
                sent += 1;
            }
        }
        assert_eq!(sent, 3 + usize::from(SIZE_SWINGS));
        // Input from the box is always read against where it is, however it swung.
        assert!(cycle.wants((5, 0, 201_000, 120_000), true));
        // A box that only grows is said every time: each size is new.
        let mut growing = SizeSaid::default();
        for width in 1..50u32 {
            let measured = (0, 0, width * 1000, 120_000);
            assert!(growing.wants(measured, false));
            growing.said(measured);
        }
    }
}

#[cfg(test)]
mod menu_place_tests {
    use super::*;

    /// A phone's page frame, 400 wide, from under the header (80) to over the navigation (760).
    const ROOM: [f32; 4] = [0., 80., 400., 760.];

    #[test]
    fn a_chooser_at_the_foot_of_a_page_opens_over_its_button_whatever_the_page_asked() {
        // Remote's chooser, over the pad's lower left corner: a menu of five rows has no room under it.
        let button = [12., 640., 212., 690.];
        for prefer_above in [true, false] {
            let place = menu_place(button, (230., 260.), ROOM, prefer_above);
            assert_eq!(
                place,
                MenuPlace {
                    above: true,
                    from_right: false,
                    most_height: None
                },
                "prefer_above = {prefer_above}"
            );
        }
    }

    #[test]
    fn a_chooser_at_the_top_of_a_page_opens_under_its_button_whatever_the_page_asked() {
        // Monitor's chooser, at the top: no room over it.
        let button = [12., 96., 212., 146.];
        for prefer_above in [true, false] {
            assert!(!menu_place(button, (230., 260.), ROOM, prefer_above).above);
        }
    }

    #[test]
    fn the_page_wish_decides_only_when_both_sides_have_room() {
        let button = [12., 400., 212., 450.];
        assert!(menu_place(button, (230., 120.), ROOM, true).above);
        assert!(!menu_place(button, (230., 120.), ROOM, false).above);
    }

    #[test]
    fn a_menu_taller_than_both_sides_opens_on_the_larger_one_and_is_cut_to_it() {
        let button = [12., 500., 212., 550.];
        let place = menu_place(button, (230., 900.), ROOM, false);
        assert!(place.above);
        assert_eq!(place.most_height, Some(500. - 80. - MENU_GAP));
    }

    #[test]
    fn a_menu_squeezed_on_both_sides_never_overhangs_the_room() {
        // A chooser filling a room barely taller than itself: less than one row free on either side.
        let room = [0., 80., 400., 200.];
        let button = [12., 100., 212., 180.];
        let place = menu_place(button, (230., 260.), room, true);
        let most = place.most_height.expect("cut to the room");
        let side = if place.above {
            button[1] - room[1] - MENU_GAP
        } else {
            room[3] - button[3] - MENU_GAP
        };
        assert!(most <= side.max(0.), "{most} > {side}");
    }

    #[test]
    fn a_menu_that_would_leave_the_right_edge_ends_at_the_buttons_right_edge() {
        let button = [250., 96., 390., 146.];
        assert!(menu_place(button, (230., 100.), ROOM, false).from_right);
        // Left-aligned when right-aligning would leave the left edge instead.
        let wide = [250., 96., 390., 146.];
        assert!(!menu_place(wide, (420., 100.), ROOM, false).from_right);
    }
}

#[cfg(all(test, feature = "headless"))]
#[test]
fn a_live_field_sends_what_it_shows_at_each_change_and_a_submit_empties_it_without_an_edit() {
    use freya_testing::prelude::{ImeEventName, KeyboardEventName, PlatformEvent};
    use std::{cell::RefCell, rc::Rc};

    for live in [true, false] {
        let events = Rc::new(RefCell::new(Vec::<Event>::new()));
        let seen = events.clone();
        let (mut window, ()) = freya_testing::TestingRunner::new(
            move || {
                let seen = seen.clone();
                let context = Context {
                    send: Send {
                        handler: Rc::new(EventHandler::new(move |event: Event| {
                            seen.borrow_mut().push(event)
                        })),
                        plugin: peersus_core::plugins::PluginId::new("fixture").unwrap(),
                        page: "main".into(),
                        measurement_page: "main".into(),
                    },
                    avatars: Avatars::default(),
                    reduced: true,
                    pictures: crate::shelf::Held(Default::default()),
                };
                let field = Node::Field {
                    id: "keyboard".into(),
                    placeholder: String::new(),
                    value: String::new(),
                    height: Some(48),
                    live,
                    focus: 0,
                };
                rect()
                    .width(Size::fill())
                    .child(draw(&field, crate::theme::DARK, &context))
            },
            (400., 100.).into(),
            |_| {},
            1.,
        );
        window.sync_and_update();
        window.click_at((100., 24.));
        window.sync_and_update();
        let preedit = |text: &str| PlatformEvent::ImePreedit {
            name: ImeEventName::Preedit,
            cursor: None,
            text: text.into(),
        };
        // The keyboard composes a word letter by letter, then commits it as it does: the composition ends and the word is typed.
        window.send_event(preedit("h"));
        window.sync_and_update();
        window.send_event(preedit("he"));
        window.sync_and_update();
        window.send_event(preedit(""));
        for name in [KeyboardEventName::KeyDown, KeyboardEventName::KeyUp] {
            window.send_event(PlatformEvent::Keyboard {
                name,
                key: Key::Character("hey".into()),
                code: Code::Unidentified,
                modifiers: Modifiers::empty(),
            });
        }
        window.sync_and_update();
        window.press_key(Key::Named(NamedKey::Enter));
        window.sync_and_update();
        let edits: Vec<String> = events
            .borrow()
            .iter()
            .filter_map(|event| match event {
                Event::Edit { id, text } if id == "keyboard" => Some(text.clone()),
                _ => None,
            })
            .collect();
        let submits: Vec<String> = events
            .borrow()
            .iter()
            .filter_map(|event| match event {
                Event::Submit { id, text } if id == "keyboard" => Some(text.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(submits, ["hey"]);
        if live {
            assert_eq!(edits.first().map(String::as_str), Some("h"), "{edits:?}");
            assert!(edits.contains(&"he".to_owned()), "{edits:?}");
            // The submit emptied the field and sent no edit of it.
            assert_eq!(edits.last().map(String::as_str), Some("hey"), "{edits:?}");
            assert!(!edits.contains(&String::new()), "{edits:?}");
            // What is typed next starts from the empty field.
            window.write_text("a");
            window.sync_and_update();
            let last = events.borrow().iter().rev().find_map(|event| match event {
                Event::Edit { text, .. } => Some(text.clone()),
                _ => None,
            });
            assert_eq!(last.as_deref(), Some("a"));
        } else {
            assert!(edits.is_empty(), "{edits:?}");
        }
    }
}

#[cfg(all(test, feature = "headless"))]
#[test]
fn text_size_changes_the_rendered_glyphs_without_changing_the_tone() {
    let palette = crate::theme::DARK;
    let (mut window, ()) = freya_testing::TestingRunner::new(
        move || {
            let context = Context {
                send: Send {
                    handler: Rc::new(EventHandler::new(|_: Event| {})),
                    plugin: peersus_core::plugins::PluginId::new("fixture").unwrap(),
                    page: "main".into(),
                    measurement_page: "main".into(),
                },
                avatars: Avatars::default(),
                reduced: true,
                pictures: crate::shelf::Held(Default::default()),
            };
            [None, Some(13), Some(9), Some(34)].into_iter().fold(
                rect()
                    .width(Size::fill())
                    .height(Size::fill())
                    .background(palette.surface),
                |page, size| {
                    let text = Node::Text {
                        text: "Canada".into(),
                        tone: Tone::Muted,
                        lines: Some(1),
                        size,
                        overflow: Default::default(),
                    };
                    page.child(
                        rect()
                            .height(Size::px(52.))
                            .width(Size::fill())
                            .child(draw(&text, palette, &context)),
                    )
                },
            )
        },
        (220., 208.).into(),
        |_| {},
        1.,
    );
    window.sync_and_update();
    let image = image::load_from_memory(window.render().as_bytes())
        .unwrap()
        .to_rgb8();
    let (r, g, b) = palette.surface;
    let rows = |start| {
        (start..start + 52)
            .filter(|&y| (0..220).any(|x| image.get_pixel(x, y).0 != [r, g, b]))
            .count()
    };
    assert_eq!(rows(0), rows(52));
    assert!(0 < rows(104) && rows(104) < rows(0) && rows(156) > 2 * rows(0));
    let (r, g, b) = palette.muted;
    assert!((156..208).any(|y| (0..220).any(|x| image.get_pixel(x, y).0 == [r, g, b])));
}

#[cfg(all(test, feature = "headless"))]
#[test]
fn two_touch_contacts_emit_pinch_instead_of_continuing_a_drag() {
    use freya_testing::TestingRunner;
    use freya_testing::prelude::{PlatformEvent, TouchEventName, TouchPhase};
    use std::{cell::RefCell, rc::Rc, time::Duration};

    let events = Rc::new(RefCell::new(Vec::<Event>::new()));
    let sink = events.clone();
    let (mut window, ()) = TestingRunner::new(
        move || {
            let sink = sink.clone();
            BoxNode {
                canvas: None,
                visibility_sink: None,
                id: Some("canvas".into()),
                style: Style {
                    width: Length::Px(200),
                    height: Length::Px(200),
                    ..Style::default()
                },
                children: Vec::new(),
                observe: vec![Observe::Pinch],
                palette: crate::theme::DARK,
                context: Context {
                    send: Send {
                        handler: Rc::new(EventHandler::new(move |event| {
                            sink.borrow_mut().push(event);
                        })),
                        plugin: peersus_core::plugins::PluginId::new("fixture").unwrap(),
                        page: "main".into(),
                        measurement_page: "main".into(),
                    },
                    avatars: Avatars::default(),
                    reduced: true,
                    pictures: crate::shelf::Held(Default::default()),
                },
            }
        },
        (200., 200.).into(),
        |_| {},
        1.,
    );
    window.poll_n(Duration::from_millis(2), 12);
    for (finger_id, phase, name, x) in [
        (1, TouchPhase::Started, TouchEventName::TouchStart, 60.),
        (2, TouchPhase::Started, TouchEventName::TouchStart, 140.),
        (1, TouchPhase::Moved, TouchEventName::TouchMove, 20.),
        (2, TouchPhase::Moved, TouchEventName::TouchMove, 180.),
        (1, TouchPhase::Moved, TouchEventName::TouchMove, 60.),
        (2, TouchPhase::Moved, TouchEventName::TouchMove, 140.),
        (2, TouchPhase::Ended, TouchEventName::TouchEnd, 140.),
        (1, TouchPhase::Ended, TouchEventName::TouchEnd, 60.),
    ] {
        window.send_event(PlatformEvent::Touch {
            name,
            location: (x, 100.).into(),
            finger_id,
            phase,
            force: None,
        });
        window.poll_n(Duration::from_millis(2), 4);
    }
    let events = events.borrow();
    assert!(matches!(
        events.first(),
        Some(Event::Pointer {
            phase: PointerPhase::Down,
            ..
        })
    ));
    assert!(matches!(
        events.get(1),
        Some(Event::Pointer {
            phase: PointerPhase::Cancel,
            ..
        })
    ));
    let scales: Vec<_> = events[2..]
        .iter()
        .map(|event| match event {
            Event::Pinch { scale, begin, .. } => (*begin, *scale),
            other => panic!("expected only two-contact samples after cancel, got {other:?}"),
        })
        .collect();
    assert_eq!(
        scales,
        [
            (true, 10000),
            (false, 15000),
            (false, 20000),
            (false, 15000),
            (false, 10000)
        ]
    );
}

#[cfg(all(test, feature = "headless"))]
#[test]
fn a_declarative_drawing_forwards_wheel_input_without_previewing_its_subtree() {
    use freya_testing::TestingRunner;
    use peersus_api::elements::Follow;
    use std::{cell::RefCell, rc::Rc, time::Duration};

    /// A filled square of `side` pixels at (x, y) of a drawing 200 by 200.
    fn square(x: i32, y: i32, side: i32) -> Shape {
        Shape {
            path: format!(
                "M{x} {y} L{} {y} L{} {} L{x} {} Z",
                x + side,
                x + side,
                y + side,
                y + side
            ),
            stroke: Colour::Transparent,
            line: 0,
            fill: Colour::Accent,
            opacity: None,
            round: false,
        }
    }

    let events = Rc::new(RefCell::new(Vec::<Event>::new()));
    let sink = events.clone();
    let (mut runner, mut answered) = TestingRunner::new(
        move || {
            let answered: State<bool> = use_consume();
            let sink = sink.clone();
            // The extension paints a different square only in its answer to the wheel event.
            let shapes = if answered() {
                vec![square(20, 20, 80)]
            } else {
                vec![square(60, 60, 40)]
            };
            BoxNode {
                canvas: None,
                visibility_sink: None,
                id: Some("canvas".into()),
                style: Style {
                    width: Length::Px(200),
                    height: Length::Px(200),
                    clip: true,
                    // Even an internally constructed box cannot activate the canvas-only preview.
                    follow: Some(Follow {
                        wheel_doubling: 100,
                        ..Follow::default()
                    }),
                    ..Style::default()
                },
                children: vec![Node::Drawing {
                    width: 200,
                    height: 200,
                    layers: Vec::new(),
                    shapes,
                }],
                observe: vec![Observe::Wheel],
                palette: crate::theme::DARK,
                context: Context {
                    send: Send {
                        handler: Rc::new(EventHandler::new(move |event| {
                            sink.borrow_mut().push(event);
                        })),
                        plugin: peersus_core::plugins::PluginId::new("fixture").unwrap(),
                        page: "map".into(),
                        measurement_page: "map".into(),
                    },
                    avatars: Avatars::default(),
                    reduced: true,
                    pictures: crate::shelf::Held(Default::default()),
                },
            }
        },
        (200., 200.).into(),
        |runner| runner.provide_root_context(|| State::create(false)),
        1.,
    );
    runner.sync_and_update();
    let before = image::load_from_memory(runner.render().as_bytes())
        .unwrap()
        .to_rgba8();
    assert_ne!(
        before.get_pixel(80, 80),
        before.get_pixel(10, 10),
        "the square the extension drew is not there to begin with"
    );
    // A wheel event reaches the extension, but the old declarative drawing must not move.
    runner.scroll_at((100., 100.), (0., -100.));
    runner.poll_n(Duration::from_millis(2), 4);
    runner.sync_and_update();
    let pending = image::load_from_memory(runner.render().as_bytes())
        .unwrap()
        .to_rgba8();
    assert_eq!(before, pending);
    assert!(matches!(&events.borrow()[..], [Event::Wheel { .. }]));
    answered.set(true);
    runner.sync_and_update();
    let after = image::load_from_memory(runner.render().as_bytes())
        .unwrap()
        .to_rgba8();
    assert_ne!(
        before, after,
        "the extension's new drawing was not rendered"
    );
    assert_ne!(after.get_pixel(40, 40), before.get_pixel(40, 40));
}

#[cfg(all(test, feature = "headless"))]
#[test]
fn a_nested_item_in_a_clipped_box_receives_the_whole_press() {
    use freya_testing::TestingRunner;
    use std::cell::RefCell;

    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    let (mut window, ()) = TestingRunner::new(
        move || {
            let sink = sink.clone();
            let tree = Node::parse(&serde_json::json!({
                "k":"box","id":"map","style":{
                    "width":{"unit":"px","value":200},"height":{"unit":"px","value":200},
                    "clip":true
                },
                "children":[{"k":"box","style":{"at":[-50000,-50000],
                    "width":{"unit":"px","value":300},"height":{"unit":"px","value":300}},
                    "children":[
                        {"k":"box","id":"tag1","style":{"at":[125000,92000],
                            "width":{"unit":"px","value":70},"height":{"unit":"px","value":30}},
                            "children":[{"k":"text","text":"A device","tone":"body"}]},
                        {"k":"box","id":"pin1","style":{"at":[90000,90000],
                            "width":{"unit":"px","value":32},"height":{"unit":"px","value":32},"clip":true},
                            "children":[{"k":"avatar","device":"fixture-device","name":"A device","size":32}]}
                    ]
                }]
            })).unwrap();
            let context = Context {
                send: Send {
                    handler: Rc::new(EventHandler::new(move |event| {
                        sink.borrow_mut().push(event)
                    })),
                    plugin: peersus_core::plugins::PluginId::new("fixture").unwrap(),
                    page: "map".into(),
                    measurement_page: "map".into(),
                },
                avatars: Avatars::default(),
                reduced: true,
                pictures: crate::shelf::Held(Default::default()),
            };
            draw(&tree, crate::theme::DARK, &context)
        },
        (200., 200.).into(),
        |_| (),
        1.,
    );
    window.sync_and_update();
    for cursor in [(56., 56.), (88., 56.)] {
        window.click_at(cursor);
        window.handle_events_immediately();
        window.sync_and_update();
    }
    let seen = events.borrow();
    let pointer: Vec<_> = seen
        .iter()
        .filter_map(|event| match event {
            Event::Pointer {
                id,
                phase: phase @ (PointerPhase::Down | PointerPhase::Up),
                ..
            } => Some((id.as_str(), *phase)),
            _ => None,
        })
        .collect();
    assert_eq!(
        pointer,
        [
            ("pin1", PointerPhase::Down),
            ("pin1", PointerPhase::Up),
            ("tag1", PointerPhase::Down),
            ("tag1", PointerPhase::Up)
        ]
    );
}

#[cfg(all(test, feature = "headless"))]
#[test]
fn a_pressed_box_is_told_a_tap_or_a_hold_and_the_box_around_it_nothing() {
    use freya_testing::{
        TestingRunner,
        prelude::{MouseEventName, PlatformEvent},
    };
    use std::cell::RefCell;

    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    let (mut window, ()) = TestingRunner::new(
        move || {
            let sink = sink.clone();
            // A box that follows the pointer itself, around a row that is only pressed.
            let tree = Node::parse(&serde_json::json!({
                "k":"box","id":"list","style":{
                    "width":{"unit":"px","value":200},"height":{"unit":"px","value":200}
                },
                "children":[{"k":"box","id":"row","observe":["press"],"style":{
                    "width":{"unit":"px","value":200},"height":{"unit":"px","value":80}},
                    "children":[{"k":"text","text":"Hello","tone":"body"}]}]
            }))
            .unwrap();
            let context = Context {
                send: Send {
                    handler: Rc::new(EventHandler::new(move |event| {
                        sink.borrow_mut().push(event)
                    })),
                    plugin: peersus_core::plugins::PluginId::new("fixture").unwrap(),
                    page: "list".into(),
                    measurement_page: "list".into(),
                },
                avatars: Avatars::default(),
                reduced: true,
                pictures: crate::shelf::Held(Default::default()),
            };
            draw(&tree, crate::theme::DARK, &context)
        },
        (200., 200.).into(),
        |_| (),
        1.,
    );
    window.sync_and_update();
    window.click_at((50., 40.));
    window.handle_events_immediately();
    window.sync_and_update();
    for name in [MouseEventName::MouseDown, MouseEventName::MouseUp] {
        window.send_event(PlatformEvent::Mouse {
            name,
            cursor: (60., 40.).into(),
            button: Some(MouseButton::Right),
        });
        window.handle_events_immediately();
        window.sync_and_update();
    }
    // Below the row the box around it still follows the pointer as before.
    window.click_at((50., 150.));
    window.handle_events_immediately();
    window.sync_and_update();
    let seen = events.borrow();
    let told: Vec<String> = seen
        .iter()
        .filter_map(|event| match event {
            Event::Press { id } => Some(format!("press {id}")),
            Event::Hold { id } => Some(format!("hold {id}")),
            Event::Pointer {
                id,
                phase: phase @ (PointerPhase::Down | PointerPhase::Up),
                ..
            } => Some(format!("{phase:?} {id}")),
            _ => None,
        })
        .collect();
    assert_eq!(told, ["press row", "hold row", "Down list", "Up list"]);
}

#[test]
fn the_boxes_of_a_list_make_room_for_the_one_dragged_by_their_own_heights_up_or_down() {
    let row = |id: &str| serde_json::json!({"k":"box","id":id,"observe":["reorder"]});
    let tree =
        Node::parse(&serde_json::json!({"k":"column","children":[row("a"), row("b"), row("c")]}))
            .unwrap();
    let lists = Lists::default();
    assert!(lists.of_tree(Some(&tree)));
    assert!(!lists.of_tree(Some(&tree)));
    // a is 40 tall, b 20, c 30, with 10 between them.
    for (id, top, bottom) in [("a", 0., 40.), ("b", 50., 70.), ("c", 80., 110.)] {
        lists.laid_out(id, top, bottom);
    }
    let shifts = |moved: &str, y: f32| {
        let shifts = lists.shifts(moved, y);
        ["a", "b", "c"].map(|id| shifts[id])
    };
    // c held above a: a and b go down by c's height and a gap, c takes a's place.
    assert_eq!(shifts("c", 5.), [40., 40., -80.]);
    // a held below c: b and c go up by a's height and a gap, a takes the room left under them.
    assert_eq!(shifts("a", 105.), [70., -50., -50.]);
    // Where it stands: nothing moves, and letting it go there says nothing.
    assert_eq!(shifts("b", 60.), [0., 0., 0.]);
    assert_eq!(lists.landing("b", 60.), None);
    // A new order of the same boxes is a change.
    let turned =
        Node::parse(&serde_json::json!({"k":"column","children":[row("c"), row("a"), row("b")]}))
            .unwrap();
    assert!(lists.of_tree(Some(&turned)));
}

#[cfg(all(test, feature = "headless"))]
#[test]
fn a_box_of_a_list_dragged_and_let_go_elsewhere_is_told_where_and_a_press_is_still_a_press() {
    // In a box that stands still and in one that scrolls, as a list of conversations does.
    dragged_in_a_list(false);
    dragged_in_a_list(true);
}

#[cfg(all(test, feature = "headless"))]
fn dragged_in_a_list(scroll: bool) {
    use freya_testing::TestingRunner;
    use std::cell::RefCell;

    let row = |id: &str| {
        serde_json::json!({"k":"box","id":id,"observe":["press","reorder"],"style":{
            "width":{"unit":"px","value":200},"height":{"unit":"px","value":50}},
            "children":[{"k":"text","text":id,"tone":"body"}]})
    };
    let tree = Node::parse(&serde_json::json!({"k":"box","style":{
        "width":{"unit":"px","value":200},"height":{"unit":"px","value":200},"scroll":scroll},
        "children":[row("a"), row("b"), row("c")]}))
    .unwrap();
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    let (mut window, _) = TestingRunner::new(
        move || {
            let sink = sink.clone();
            let context = Context {
                send: Send {
                    handler: Rc::new(EventHandler::new(move |event| {
                        sink.borrow_mut().push(event)
                    })),
                    plugin: peersus_core::plugins::PluginId::new("fixture").unwrap(),
                    page: "list".into(),
                    measurement_page: "list".into(),
                },
                avatars: Avatars::default(),
                reduced: true,
                pictures: crate::shelf::Held(Default::default()),
            };
            draw(&tree, crate::theme::DARK, &context)
        },
        (200., 200.).into(),
        |runner| {
            runner.provide_root_context(|| {
                let lists = Lists::default();
                lists.of_tree(Some(&tree_for_lists()));
                // No page answers here with a new order: a box let go is done with at once.
                let drag = State::create(None);
                Reordering {
                    lists,
                    drag,
                    settled: Rc::new(move |_| {
                        let mut drag = drag;
                        drag.set(None);
                    }),
                }
            })
        },
        1.,
    );
    fn tree_for_lists() -> Node {
        let row = |id: &str| serde_json::json!({"k":"box","id":id,"observe":["press","reorder"]});
        Node::parse(&serde_json::json!({"k":"box","children":[row("a"), row("b"), row("c")]}))
            .unwrap()
    }
    let settle = |window: &mut TestingRunner| {
        window.handle_events_immediately();
        window.sync_and_update();
    };
    settle(&mut window);
    let told = |window: &mut TestingRunner| -> Vec<String> {
        settle(window);
        events
            .borrow_mut()
            .drain(..)
            .filter_map(|event| match event {
                Event::Press { id } => Some(format!("press {id}")),
                Event::Hold { id } => Some(format!("hold {id}")),
                Event::Reorder { id, before } => Some(format!("{id} before {before:?}")),
                _ => None,
            })
            .collect()
    };
    let mouse = |window: &mut TestingRunner, path: &[(f64, f64)]| {
        window.press_at(path[0]);
        settle(window);
        for at in &path[1..] {
            window.move_cursor_to(*at);
            settle(window);
        }
        window.release_at(*path.last().unwrap());
    };

    // A click is a press, and a drag of no more than a tap's slop is one too.
    mouse(&mut window, &[(50., 75.), (54., 78.)]);
    assert_eq!(told(&mut window), ["press b"]);
    // Dragged with the mouse above the first: while it is held there the others make room under it, and let go it is
    // before them, with no press.
    let top = |window: &TestingRunner, text: &str| {
        window
            .find(|node, _| {
                (node.text().as_deref() == Some(text)).then(|| node.layout().area.min_y())
            })
            .unwrap()
    };
    let before: Vec<f32> = ["a", "b", "c"].map(|t| top(&window, t)).to_vec();
    window.press_at((50., 125.));
    settle(&mut window);
    for at in [(50., 100.), (50., 10.)] {
        window.move_cursor_to(at);
        settle(&mut window);
    }
    window.poll_n(std::time::Duration::from_millis(2), 8);
    let during: Vec<f32> = ["a", "b", "c"].map(|t| top(&window, t)).to_vec();
    assert!(
        (during[0] - before[0] - 50.).abs() < 1. && (during[1] - before[1] - 50.).abs() < 1.,
        "a and b did not make room: {before:?} {during:?}"
    );
    assert!(
        during[2] < before[0] + 1.,
        "c is not under the pointer: {before:?} {during:?}"
    );
    window.release_at((50., 10.));
    assert_eq!(told(&mut window), ["c before Some(\"a\")"]);
    window.poll_n(std::time::Duration::from_millis(2), 8);
    assert_eq!(["a", "b", "c"].map(|t| top(&window, t)).to_vec(), before);
    // Let go where it stands already: nothing.
    mouse(&mut window, &[(50., 25.), (50., 45.)]);
    assert_eq!(told(&mut window), Vec::<String>::new());
    // Below the last: after all of them.
    mouse(&mut window, &[(50., 25.), (50., 120.), (50., 190.)]);
    assert_eq!(told(&mut window), ["a before None"]);

    // A finger drags only what it held first; a finger that moves at once drags nothing and presses nothing.
    window.press_touch_at((50., 75.));
    settle(&mut window);
    window.move_touch_to((50., 140.));
    settle(&mut window);
    window.release_touch_at((50., 140.));
    assert_eq!(told(&mut window), Vec::<String>::new());
    let hold = std::time::Duration::from_millis(crate::view::HOLD_MS + 80);
    window.press_touch_at((50., 75.));
    settle(&mut window);
    std::thread::sleep(hold);
    window.move_touch_to((50., 110.));
    settle(&mut window);
    window.move_touch_to((50., 160.));
    settle(&mut window);
    window.release_touch_at((50., 160.));
    assert_eq!(told(&mut window), ["b before None"]);
    // Held and lifted without moving: the hold it always was.
    window.press_touch_at((50., 75.));
    settle(&mut window);
    std::thread::sleep(hold);
    window.release_touch_at((50., 75.));
    assert_eq!(told(&mut window), ["hold b"]);
}

#[cfg(all(test, feature = "headless", not(target_os = "android")))]
#[test]
fn pausing_a_page_skips_its_paint_and_preparation_and_resume_restores_it() {
    use crate::{
        layers::{Kept, KeptHandle},
        render_budget::{LIMIT, SUSTAIN_WINDOWS, WINDOW},
    };
    use freya_testing::TestingRunner;
    use peersus_core::model::LayerContent;
    use std::time::Duration;

    let palette = crate::theme::DARK;
    let plugin = PluginId::new("fixture").unwrap();
    let session = crate::link::Session::demo(&crate::demo::parse(&[]).unwrap()).unwrap();
    let link = session.link.as_ref().unwrap().clone();
    let drawing = Node::parse(&serde_json::json!({
        "k":"drawing", "width":160, "height":100,
        "layers":[{"id":"tile", "scale":1000000, "at":[0,0]}],
        "shapes":[{"path":"M90 10 L140 10 L140 60 L90 60 Z", "fill":"danger"}]
    }))
    .unwrap();
    let page = Node::Column {
        children: vec![
            drawing,
            Node::Button {
                id: "fixture-button".into(),
                label: "Fixture action".into(),
                overflow: Default::default(),
            },
        ],
    };
    let kept = |stamp| {
        Kept::of([(
            plugin.clone(),
            vec![LayerContent {
                id: "tile".into(),
                stamp,
                shapes: vec![Shape {
                    path: "M10 10 L60 10 L60 60 L10 60 Z".into(),
                    stroke: Colour::Transparent,
                    line: 0,
                    fill: Colour::Accent,
                    opacity: None,
                    round: false,
                }],
            }],
        )])
    };
    let initial = kept(1);
    let (mut runner, (window, mut shown, mut layers)) = TestingRunner::new(
        {
            let plugin = plugin.clone();
            move || {
                use_init_theme(move || crate::theme::theme(palette, true));
                let shown: State<bool> = use_consume();
                rect()
                    .expanded()
                    .overflow(Overflow::Clip)
                    .background(palette.surface)
                    .maybe_child(shown().then(|| Elements {
                        link: link.clone(),
                        plugin: plugin.clone(),
                        page: "main".into(),
                        measurement_page: "main".into(),
                        view: Some(page.clone()),
                        avatars: Avatars::default(),
                        pictures: crate::shelf::Held::default(),
                        palette,
                        embedded: false,
                    }))
            }
        },
        (380., 320.).into(),
        |runner| {
            let window = runner.provide_root_context(DrawingWindow::new);
            let shown = runner.provide_root_context(|| State::create(true));
            let layers = runner.provide_root_context(|| KeptHandle(State::create(initial)));
            (window, shown, layers.0)
        },
        1.,
    );
    let png = |runner: &mut TestingRunner| {
        image::load_from_memory(runner.render().as_bytes())
            .unwrap()
            .to_rgb8()
    };
    let rgb = |(r, g, b)| [r, g, b];
    runner.sync_and_update();
    let initial = png(&mut runner);
    assert_eq!(initial.get_pixel(20, 20).0, rgb(palette.receive));
    assert_eq!(initial.get_pixel(100, 20).0, rgb(palette.bad));

    shown.set(false);
    runner.sync_and_update();
    // A new instance after the owner removed its old page starts with a fresh account.
    window.accounts.borrow_mut().retain(|id| id != &plugin);
    shown.set(true);
    runner.sync_and_update();
    let focus = |runner: &TestingRunner| {
        runner.run_in(|| {
            *Platform::get()
                .current_window()
                .focused_accessibility_id
                .peek()
        })
    };
    let root_focus = focus(&runner);
    runner.press_key(Key::Named(NamedKey::Tab));
    runner.poll_n(Duration::ZERO, 4);
    let focused_control = focus(&runner);
    assert_ne!(
        focused_control, root_focus,
        "the extension's button should take focus"
    );

    // Put five costly seconds in the account, without relying on slow draws or sleeps.
    // The next real paint callback observes the completed window and initiates the pause.
    let start = Instant::now() - WINDOW * SUSTAIN_WINDOWS;
    for second in 0..SUSTAIN_WINDOWS {
        window.frame.set(u64::from(second));
        assert!(window.begin(&plugin, start + WINDOW * second));
        window
            .accounts
            .borrow_mut()
            .charge(&plugin, LIMIT + Duration::from_millis(1));
    }
    window.frame.set(u64::from(SUSTAIN_WINDOWS));
    let immediate = png(&mut runner);
    assert_eq!(immediate.get_pixel(20, 20).0, rgb(palette.surface));
    assert_eq!(immediate.get_pixel(100, 20).0, rgb(palette.surface));

    runner.poll_n(Duration::ZERO, 4);
    assert_eq!(
        focus(&runner),
        focused_control,
        "the notice replaced a focused control"
    );
    assert!(
        runner
            .find(|node, element| {
                let label = Label::try_downcast(element)?;
                let message =
                    "This extension draws too much and was paused to keep Peersus responsive.";
                (label.text == message && node.is_visible()).then_some(())
            })
            .is_some()
    );
    let replacement = kept(2);
    layers.set(replacement.clone());
    runner.sync_and_update();
    assert_eq!(
        replacement.budget().get(),
        0,
        "paused drawing parsed a new layer"
    );

    let paused = window.accounts.borrow().phase(&plugin);
    shown.set(false);
    runner.sync_and_update();
    assert_eq!(window.accounts.borrow().phase(&plugin), paused);
    shown.set(true);
    runner.sync_and_update();
    assert_eq!(
        replacement.budget().get(),
        0,
        "changing tabs lifted the pause"
    );

    let resume = runner
        .find(|node, element| {
            let label = Label::try_downcast(element)?;
            (label.text == "Resume" && node.is_visible()).then(|| node.layout().area.center())
        })
        .expect("the application should offer Resume");
    runner.click_at((f64::from(resume.x), f64::from(resume.y)));
    runner.poll_n(Duration::ZERO, 4);
    assert_eq!(
        window.accounts.borrow().phase(&plugin),
        Some(DrawPhase::Active)
    );
    let resumed = png(&mut runner);
    assert_eq!(resumed.get_pixel(20, 20).0, rgb(palette.receive));
    assert_eq!(resumed.get_pixel(100, 20).0, rgb(palette.bad));
}

#[cfg(all(test, feature = "headless", not(target_os = "android")))]
#[test]
fn a_scrolling_box_on_its_lower_edge_shows_its_newest_content() {
    use freya_testing::TestingRunner;

    let palette = crate::theme::DARK;
    let session = crate::link::Session::demo(&crate::demo::parse(&[]).unwrap()).unwrap();
    let link = session.link.as_ref().unwrap().clone();
    // A 300 px scrolling box on its lower edge holding `rows` 40 px rows, the last one red.
    let page = |rows: usize| {
        let row = |colour: &str| {
            serde_json::json!({"k":"box","style":{
                "width":{"unit":"percent","value":10000},"height":{"unit":"px","value":40},"background":colour}})
        };
        let mut children = vec![row("accent"); rows - 1];
        children.push(row("danger"));
        Node::parse(&serde_json::json!({"k":"box","style":{
            "width":{"unit":"percent","value":10000},"height":{"unit":"px","value":300},"scroll":true,"bottom":true,"gap":4},
            "children":children}))
        .unwrap()
    };
    let rgb = |(r, g, b)| [r, g, b];
    for (rows, top) in [(2, rgb(palette.surface)), (20, rgb(palette.receive))] {
        let view = page(rows);
        let link = link.clone();
        let (mut runner, ()) = TestingRunner::new(
            move || {
                use_init_theme(move || crate::theme::theme(palette, true));
                rect()
                    .expanded()
                    .background(palette.surface)
                    .child(Elements {
                        link: link.clone(),
                        plugin: PluginId::new("fixture").unwrap(),
                        page: "main".into(),
                        measurement_page: "main".into(),
                        view: Some(view.clone()),
                        avatars: Avatars::default(),
                        pictures: crate::shelf::Held::default(),
                        palette,
                        embedded: false,
                    })
            },
            (200., 300.).into(),
            |runner| {
                runner.provide_root_context(DrawingWindow::new);
            },
            1.,
        );
        runner.sync_and_update();
        runner.poll_n(std::time::Duration::from_millis(50), 12);
        let frame = image::load_from_memory(runner.render().as_bytes())
            .unwrap()
            .to_rgb8();
        // The newest row is at the bottom, whether the content is shorter or longer than the box;
        // short content leaves the room above empty, long content opens scrolled to its end.
        assert_eq!(frame.get_pixel(40, 290).0, rgb(palette.bad), "{rows} rows");
        assert_eq!(frame.get_pixel(40, 10).0, top, "{rows} rows");
    }
}

#[cfg(all(test, feature = "headless", not(target_os = "android")))]
#[test]
fn a_scrolling_box_drawn_where_another_stood_keeps_its_hooks() {
    use freya_testing::TestingRunner;

    // A list that scrolls from the top, then, in the same place, one that sits on its lower edge: an extension switching
    // from a list of conversations to one conversation. The toolkit's scroll view must not change its hooks between them.
    let palette = crate::theme::DARK;
    let session = crate::link::Session::demo(&crate::demo::parse(&[]).unwrap()).unwrap();
    let link = session.link.as_ref().unwrap().clone();
    let page = |bottom: bool| {
        Node::parse(&serde_json::json!({"k":"box","style":{"width":{"unit":"percent","value":10000}},"children":[
            {"k":"text","text":"Header"},
            {"k":"box","style":{"width":{"unit":"percent","value":10000},"height":{"unit":"px","value":200},
                "scroll":true,"bottom":bottom},"children":[{"k":"text","text":"Row"}]}]}))
        .unwrap()
    };
    let (list, conversation) = (page(false), page(true));
    let (mut runner, mut second) = TestingRunner::new(
        move || {
            use_init_theme(move || crate::theme::theme(palette, true));
            let second: State<bool> = use_consume();
            rect().expanded().child(Elements {
                link: link.clone(),
                plugin: PluginId::new("fixture").unwrap(),
                page: "main".into(),
                measurement_page: "main".into(),
                view: Some(if second() {
                    conversation.clone()
                } else {
                    list.clone()
                }),
                avatars: Avatars::default(),
                pictures: crate::shelf::Held::default(),
                palette,
                embedded: false,
            })
        },
        (200., 300.).into(),
        |runner| {
            runner.provide_root_context(DrawingWindow::new);
            runner.provide_root_context(|| State::create(false))
        },
        1.,
    );
    runner.sync_and_update();
    for shown in [true, false, true] {
        second.set(shown);
        runner.sync_and_update();
        runner.poll_n(std::time::Duration::from_millis(20), 3);
    }
}

/// An extension's [`Node::Tip`] and its one-line texts drawn by the application's own tooltip and line.
#[cfg(all(test, feature = "headless", not(target_os = "android")))]
mod tip_and_line_tests {
    use super::*;
    use freya_testing::TestingRunner;
    use std::cell::RefCell;

    const LONG: &str = "A caption far longer than the room it has";

    /// `tree` checked as an extension's answer is, drawn in a box `room` wide; what it sends is kept.
    fn window(tree: serde_json::Value, room: f32) -> (TestingRunner, Rc<RefCell<Vec<Event>>>) {
        let node = Node::parse(&tree).expect("the tree is a valid answer");
        let sent = Rc::new(RefCell::new(Vec::new()));
        let sink = sent.clone();
        let (mut window, ()) = TestingRunner::new(
            move || {
                let sink = sink.clone();
                let context = Context {
                    send: Send {
                        handler: Rc::new(EventHandler::new(move |event| {
                            sink.borrow_mut().push(event)
                        })),
                        plugin: PluginId::new("fixture").unwrap(),
                        page: "page".into(),
                        measurement_page: "page".into(),
                    },
                    avatars: Avatars::default(),
                    reduced: false,
                    pictures: crate::shelf::Held(Default::default()),
                };
                rect()
                    .padding(20.)
                    .child(rect().width(Size::px(room)).child(draw(
                        &node,
                        crate::theme::DARK,
                        &context,
                    )))
            },
            (400., 200.).into(),
            |_| {},
            1.,
        );
        window.set_fonts(std::collections::HashMap::from([(
            crate::font::FAMILY,
            crate::font::BYTES,
        )]));
        window.set_default_fonts(&[std::borrow::Cow::Borrowed(crate::font::FAMILY)]);
        window.sync_and_update();
        (window, sent)
    }

    fn label_area(window: &TestingRunner, text: &str) -> Option<Area> {
        window.find(|node, element| {
            Label::try_downcast(element)
                .filter(|label| label.text == text)
                .map(|_| node.layout().area)
        })
    }

    fn wait(window: &mut TestingRunner) {
        window.poll(
            std::time::Duration::from_millis(10),
            std::time::Duration::from_millis(150),
        );
        window.sync_and_update();
    }

    mod headless {
        use super::*;

        #[test]
        fn pull_switch_selects_only_the_free_id_and_does_not_change_before_confirmation() {
            for (side, free, selected) in [("right", 80., 240.), ("left", 240., 80.)] {
                let (mut runner, sent) = window(
                    serde_json::json!({
                        "k":"pull_switch", "id":"tabs", "chosen":"a", "side":side,
                        "options":[{"id":"a","label":"Inbox","count":8},{"id":"b","label":"Sent","badge":2}]
                    }),
                    280.,
                );
                runner.render_to_surface();
                runner.click_at((selected, 46.));
                runner.press_touch_at((free, 46.));
                runner.move_touch_to((free, 100.));
                runner.release_touch_at((free, 100.));
                wait(&mut runner);
                assert!(
                    sent.borrow().is_empty(),
                    "{side}: selected tap or vertical scroll"
                );
                let select = Event::Select {
                    id: "tabs".into(),
                    option: "b".into(),
                };
                runner.click_at((free, 46.));
                wait(&mut runner);
                assert_eq!(&*sent.borrow(), std::slice::from_ref(&select));
                runner.press_touch_at((free, 46.));
                runner.move_touch_to((selected, 46.));
                runner.release_touch_at((selected, 46.));
                wait(&mut runner);
                assert_eq!(&*sent.borrow(), &[select.clone(), select.clone()]);
                runner.press_key(Key::Named(NamedKey::Enter));
                wait(&mut runner);
                assert_eq!(&*sent.borrow(), &[select.clone(), select.clone(), select]);
            }
        }
    }

    #[test]
    fn an_extension_tip_shows_its_words_beside_its_child_after_the_pointer_rests_on_it() {
        let (mut window, sent) = window(
            serde_json::json!({"k":"tip","text":"Sends the chosen files","child":{"k":"button","id":"go","label":"Go"}}),
            300.,
        );
        let go = label_area(&window, "Go").expect("the child is drawn");
        assert!(label_area(&window, "Sends the chosen files").is_none());
        let at = (f64::from(go.center().x), f64::from(go.center().y));
        window.move_cursor_to(at);
        wait(&mut window);
        let tip = label_area(&window, "Sends the chosen files").expect("the tip is shown");
        assert!(tip.min_y() >= go.max_y(), "under its child: {tip:?} {go:?}");
        // The child is still the extension's control: a press reaches it, and takes the tip away.
        window.click_at(at);
        wait(&mut window);
        assert_eq!(*sent.borrow(), [Event::Press { id: "go".into() }]);
        assert!(label_area(&window, "Sends the chosen files").is_none());
    }

    #[test]
    fn an_extension_text_that_scrolls_rests_cut_and_shows_itself_whole_under_the_pointer() {
        let (mut window, _) = window(
            serde_json::json!({"k":"text","text":LONG,"overflow":"scroll"}),
            120.,
        );
        let rest = label_area(&window, LONG).expect("the text is drawn");
        assert!(rest.width() <= 120.5, "cut to its room: {rest:?}");
        window.move_cursor_to((f64::from(rest.min_x() + 5.), f64::from(rest.center().y)));
        wait(&mut window);
        let whole = label_area(&window, LONG).expect("the text is drawn");
        assert!(whole.width() > 120., "whole under the pointer: {whole:?}");
    }

    #[test]
    fn a_button_caption_keeps_to_one_line_when_asked_and_its_press_still_reaches_the_extension() {
        let wrapped = |overflow: Option<&str>| {
            let mut tree = serde_json::json!({"k":"button","id":"b","label":LONG});
            if let Some(overflow) = overflow {
                tree["overflow"] = serde_json::json!(overflow);
            }
            let (window, sent) = window(tree, 120.);
            let area = label_area(&window, LONG).expect("the caption is drawn");
            (window, sent, area)
        };
        let (_, _, plain) = wrapped(None);
        let (mut window, sent, one) = wrapped(Some("scroll"));
        assert!(
            one.height() < plain.height(),
            "one line, where the default wraps: {one:?} {plain:?}"
        );
        window.click_at((f64::from(one.center().x), f64::from(one.center().y)));
        wait(&mut window);
        assert_eq!(*sent.borrow(), [Event::Press { id: "b".into() }]);
    }
}
