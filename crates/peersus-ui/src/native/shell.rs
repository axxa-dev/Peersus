//! The window itself: the bar with the mark, the places and the window's buttons, and the page under it.
use super::{
    Action, Faces,
    contributed::{Guests, Switcher},
    flow::{Flow, PageArea},
    icons,
    pictures::Pictures,
    room::Rooms,
};
use crate::native::scrollbar::Viewport;
use crate::{
    Page, glyph, i18n,
    navigation::NavEntry,
    theme::Palette,
    view::{Form, Headline, View},
};
use peersus_core::plugins::PluginId;
use xen::{Align, Description, Element, Label, Rect, Role, Scene, Shadow, WindowCommand};

pub(super) type Rgb = (u8, u8, u8);

/// A colour of the palette as the engine takes it.
pub(super) const fn ink((r, g, b): Rgb) -> u32 {
    ((r as u32) << 16) | ((g as u32) << 8) | b as u32
}

pub(super) const fn outer_shadow(y: f32, blur: f32, spread: f32, color: u32, alpha: u8) -> Shadow {
    Shadow {
        offset: (0., y),
        blur,
        spread,
        color,
        opacity: alpha as f32 / 255.,
        inset: false,
    }
}

pub(super) const NOTICE_SHADOW: Shadow = outer_shadow(4., 16., 0., 0, 90);
pub(super) const FLOAT_SHADOW: Shadow = outer_shadow(6., 20., 0., 0, 80);

/// `over` drawn on `under` at `alpha` (of 255), for a tint on a known ground.
pub(super) fn mixed(over: Rgb, under: Rgb, alpha: f32) -> Rgb {
    let part = (alpha / 255.).clamp(0., 1.);
    let mix = |a: u8, b: u8| (f32::from(a) * part + f32::from(b) * (1. - part)).round() as u8;
    (
        mix(over.0, under.0),
        mix(over.1, under.1),
        mix(over.2, under.2),
    )
}

/// The widest a page's name is written in the bar and in the list of the pages: a name may be 80 characters.
pub(super) const NAME_WIDTH: f32 = 160.;

/// One frame being composed: where it draws, in which colours and words, for which shape of window.
/// What the shared place of the extensions shows, and whether the list of its pages is open.
#[derive(Clone, Copy)]
pub(super) struct Shared<'a> {
    pub(super) chosen: &'a Option<(PluginId, String)>,
    pub(super) choosing: bool,
}

/// What one place of the bar shows and what a press on it means.
pub(super) struct Tab<'t> {
    pub(super) action: Action,
    pub(super) icon: &'t str,
    pub(super) caption: &'t str,
    pub(super) accent: Rgb,
    pub(super) active: bool,
    /// Whether the place lists others, said by a mark after its words.
    pub(super) more: bool,
}

pub(super) struct Frame<'a> {
    pub(super) scene: &'a mut Scene<Action>,
    pub(super) palette: Palette,
    pub(super) language: i18n::Language,
    pub(super) form: Form,
    pub(super) reduced: bool,
    pub(super) bounds: Rect,
    pub(super) faces: &'a Faces,
    pub(super) pictures: &'a Pictures,
}

impl<'a> Frame<'a> {
    pub(super) fn tr<'t>(&self, english: &'t str) -> &'t str {
        i18n::translate(self.language, english)
    }

    /// Settings and the last tutorial screen teach the same Back gesture: the disc slides in
    /// from the edge, stays, and leaves the way it came, or stands still with reduced motion.
    /// Paints it `elapsed` ms into a showing and asks for the frame that next moves it;
    /// `false` once the showing is over.
    pub(super) fn back_hint(&mut self, elapsed: u64, reduced: bool) -> bool {
        use crate::view::{BackHint, HintTimes};
        let times = HintTimes::NORMAL;
        let hold = times.come_ms + times.hold_ms;
        let (hint, wait) = if reduced && elapsed < times.still_ms {
            (BackHint::still(), times.still_ms - elapsed)
        } else if reduced || elapsed >= hold + times.go_ms {
            return false;
        } else if elapsed < times.come_ms {
            (BackHint::at(elapsed as f32 / times.come_ms as f32), 16)
        } else if elapsed < hold {
            (BackHint::still(), hold - elapsed)
        } else {
            let left = (elapsed - hold) as f32 / times.go_ms as f32;
            (BackHint::at(1. - left), 16)
        };
        self.scene
            .request_frame_in(std::time::Duration::from_millis(wait));
        let side = BackHint::SIZE;
        let disc = self
            .bounds
            .at(hint.left, (self.bounds.h - side) / 2., side, side);
        let p = self.palette;
        let r = side / 2.;
        self.scene.opacity(hint.opacity, |s| {
            s.shadow(disc, r, outer_shadow(0., 0., 2., ink(p.send), 200));
            s.shadow(disc, r, outer_shadow(0., 28., 6., ink(p.receive), 150));
            s.quad(disc, r, ink(p.send));
            s.quad(disc.inset(3., 3.), r - 3., ink(p.raised));
            icons::plain(s, disc.inset(12., 12.), "back", p.text, 0.);
        });
        true
    }

    /// A run of the application's typeface, regular or bold.
    pub(super) fn label<'t>(&self, text: &'t str, size: f32, colour: Rgb, bold: bool) -> Label<'t>
    where
        'a: 't,
    {
        let face = if bold {
            &self.faces.bold
        } else {
            &self.faces.regular
        };
        face.label(text, size, ink(colour))
    }

    pub(super) fn width(&self, text: &str, size: f32, bold: bool) -> f32 {
        self.label(text, size, (0, 0, 0), bold)
            .measure_at_height(self.scene, f32::INFINITY)
            .width
    }

    /// Xen caps scaled labels at height / 1.36. A natural one-line advance
    /// can be smaller, so leave enough room for the requested size.
    pub(super) fn label_height(&self, size: f32, natural: f32) -> f32 {
        if self.scene.text_scale == 1. {
            natural
        } else {
            natural.max(size * self.scene.text_scale * 1.36)
        }
    }

    /// Both portals use the same headline: an upright first line and a slanted accent.
    pub(super) fn headline(&mut self, flow: &mut Flow, first: &str, last: &str, accent: Rgb) {
        let largest = first.chars().count().max(last.chars().count());
        let size = Headline::size_in(self.form, flow.w, largest);
        let lines = [
            (&self.faces.bold, first, ink(self.palette.text)),
            (&self.faces.emphasis, last, ink(accent)),
        ];
        let wide = self.form == Form::Wide;
        let size = if wide {
            size
        } else {
            // The lean can extend ink beyond the final advance without changing that advance.
            let widths = lines.map(|(face, text, colour)| {
                face.label(text, size, colour).measure_in(self.scene).width
            });
            // Only the slanted second line leans out by its slant; the upright first line does not.
            let width =
                widths[0].max(widths[1] + size * 12_f32.to_radians().tan()) * self.scene.text_scale;
            size * (flow.w / width.max(1.)).min(1.)
        };
        for (face, text, colour) in lines {
            let label = face.label(text, size, colour);
            let natural = label.measure_at_height(self.scene, f32::INFINITY).height;
            let height = self.label_height(size, natural);
            let step = size * self.scene.text_scale * Self::HEADLINE_STEP;
            let line = flow.take(step);
            if flow.draw {
                if wide {
                    let text = face.clamp(text, size * self.scene.text_scale, flow.w, 1);
                    face.label(&text, size, colour)
                        .paint(self.scene, line.band((natural - height) / 2., height));
                } else {
                    label.paint(self.scene, line.band((line.h - height) / 2., height));
                }
            }
        }
    }

    /// One line of text, centred on `rect`'s height and placed along its width as `align` says.
    /// Painted in its own height, which with separately scaled text is enough for Xen to
    /// draw it at the whole scaled size.
    pub(super) fn line(
        &mut self,
        rect: Rect,
        text: &str,
        size: f32,
        colour: Rgb,
        bold: bool,
        align: Align,
    ) {
        let label = self.label(text, size, colour, bold).align(align);
        let natural = label.measure_at_height(self.scene, f32::INFINITY).height;
        let height = self.label_height(size, natural);
        let place = Rect::new(rect.x, rect.y + (rect.h - height) / 2., rect.w, height);
        label.paint(self.scene, place);
    }

    /// The whole window: the page, then the bar in front of it. With no reading there is no page, only why.
    #[expect(
        clippy::too_many_arguments,
        reason = "parts share this fixed frame contract"
    )]
    pub(super) fn paint(
        mut self,
        open: Page,
        view: Option<&View>,
        offline: Option<(String, String)>,
        scroll: &mut Viewport,
        guests: Guests<'_>,
        shared: Shared<'_>,
        mut rooms: Rooms<'_>,
    ) {
        let mut slot = self.window_layout(open, view, rooms.chrome);
        let viewport = slot.page.viewport;
        // The offer occupies a row opposite the desktop dock. Measure it once
        // against the same safe body as the header, prompts and Settings.
        let offer = self.window_offer(rooms.receive, slot.body);
        let height = offer.height.min(viewport.h);
        let above = rooms.chrome.caption_height() == 0. && self.form == Form::Wide;
        let start = if above { height } else { 0. };
        let row = slot
            .body
            .band(if above { 0. } else { slot.body.h - height }, height);
        slot.page.viewport = viewport.band(start, viewport.h - height);
        if let Some(view) = view {
            let sheet = rooms.chrome.sheet();
            let room = slot.body.band(start, slot.body.h - height);
            rooms.peers.prompt = self.question_stack(view, room);
            guests.lent.corner = Self::bell(view, &slot, rooms.chrome);
            let entrance = self.page_entrance(rooms.chrome);
            let rise = if self.form == Form::Wide {
                8. * (1. - entrance)
            } else {
                0.
            };
            if sheet && matches!(open, Page::Extensions | Page::Contributed(_)) {
                guests.pages.away();
            } else {
                self.with_scene(
                    |scene, draw| {
                        scene.transform(
                            xen::Transform {
                                scale: 1.,
                                translation: (0., rise),
                            },
                            |s| {
                                s.opacity(0.65 + 0.35 * entrance, draw);
                            },
                        );
                    },
                    |frame| {
                        frame.page(
                            open,
                            view,
                            slot.page,
                            scroll,
                            Guests {
                                pages: guests.pages,
                                lent: &mut *guests.lent,
                                ..guests
                            },
                            shared.chosen,
                            &mut rooms,
                        )
                    },
                );
            }
            let marked = if sheet { Page::Settings } else { open };
            let switcher = Switcher::of(view, marked, shared.chosen);
            let anchor = self.header(&slot, marked, true, rooms.chrome, switcher.as_ref());
            if let (true, Some(anchor), Some(switcher)) = (shared.choosing, anchor, &switcher) {
                self.choices(anchor, switcher);
            }
            let page = slot.page.clear();
            if !sheet {
                self.send_over(page, rooms.send);
                self.peers_over(view, rooms.peers);
                self.transfers_over(view, rooms.transfers);
            }
            self.settings_layer(view, &slot, &mut rooms);
            self.settings_over(view, rooms.settings);
            if !rooms.manage.modal() {
                self.manage_over(view, rooms.manage, if sheet { slot.body } else { page });
            }
            if !sheet {
                self.notices(view, &slot, rooms.chrome);
                self.kept(view, &slot, rooms.chrome);
            }
            self.quick_menu(&slot, rooms.chrome);
            // An offer occupies its own row below the page, behind the sheet.
            // A text receipt is modal and always stays in front.
            self.receive_over(rooms.receive, (!sheet).then_some((row, offer)));
        } else {
            guests.pages.away();
            if let Some((title, detail)) = offline {
                self.unreachable(slot.page, &title, &detail, rooms.chrome, scroll);
            }
            self.header(&slot, open, false, rooms.chrome, None);
        }
        if rooms.manage.modal()
            && let Some(view) = view
        {
            self.manage_over(view, rooms.manage, slot.page.clear());
        }
        self.tips();
    }

    /// One piece of the bar: a pill, square where it meets the window's edge, with a line where it meets the page.
    pub(super) fn piece(&mut self, rect: Rect, at_left_edge: bool, at_right_edge: bool) {
        let round = rect.h / 2.;
        let bottom = rect.y > self.bounds.y + self.bounds.h / 2.;
        let left = if at_left_edge { 0. } else { 1. };
        let right = if at_right_edge { 0. } else { 1. };
        let split = self.form.header_hides_on_scroll();
        let corners = |radius| {
            let (l, r) = (left * radius, right * radius);
            [l, r, r, l]
        };
        let inside = rect.at(
            left,
            if bottom { 1. } else { 0. },
            rect.w - left - right,
            rect.h - 1.,
        );
        let (border, fill) = (ink(self.palette.border), ink(self.palette.header));
        // Register each painted piece before its controls, leaving the gaps to the page.
        let shield = |s: &mut Scene<Action>| {
            s.inert(rect, |_| {});
            s.window_drag(rect);
            s.cursor(rect, xen::Cursor::Grab);
        };
        if split {
            shield(self.scene);
        } else {
            self.scene.clip_rounded(rect, corners(round), shield);
        }
        self.scene.quad(rect, corners(round), border);
        self.scene.quad(inside, corners(round - 1.), fill);
    }

    /// One set of navigation places, in the header or a strip along the phone's edge.
    pub(super) fn bar(
        &mut self,
        rect: Rect,
        active: Page,
        tabs: &[NavEntry],
        switcher: Option<&Switcher<'_>>,
        reading: Option<(Action, std::time::Instant)>,
    ) -> Option<Rect> {
        if tabs.is_empty() {
            return None;
        }
        let side = self.form.places_are_at_the_side();
        let dense = self.bounds.w < 420. + tabs.len() as f32 * 160.;
        let mut anchor = None;
        let gap = if self.form != Form::Wide {
            0.
        } else if dense {
            6.
        } else {
            10.
        };
        let along = if side { rect.h } else { rect.w + gap } / tabs.len() as f32;
        for (index, entry) in tabs.iter().enumerate() {
            let cell = if side {
                rect.band(index as f32 * along, along)
            } else {
                rect.at(index as f32 * along, 0., along - gap, rect.h)
            };
            match switcher.filter(|_| entry.page == Page::Extensions) {
                Some(switcher) => anchor = Some(self.switcher(cell, dense, switcher, reading)),
                None => self.tab(cell, entry, entry.page == active, dense, reading),
            }
        }
        anchor
    }

    pub(super) fn window_dot(
        &mut self,
        dot: Rect,
        command: WindowCommand,
        colour: Rgb,
        mark: &str,
        name: &str,
        amount: f32,
    ) {
        let action = Action::Window(command);
        let dimmed = (colour.0 / 5 * 4, colour.1 / 5 * 4, colour.2 / 5 * 4);
        let fill = mixed(dimmed, colour, 255. * amount);
        let name = self.tr(name);
        self.scene.describe(
            Description::new(Role::Button, dot)
                .target(action)
                .name(name),
            |scene| {
                scene.quad(dot, dot.w / 2., ink(fill));
                let side = glyph::WINDOW;
                let place = Rect::new(
                    dot.x + (dot.w - side) / 2.,
                    dot.y + (dot.h - side) / 2.,
                    side,
                    side,
                );
                icons::plain(scene, place, mark, glyph::ink_on(colour), amount);
                scene.cursor(dot, xen::Cursor::Pointer);
                scene.control(dot, action);
            },
        );
        self.tip(action, dot, name);
    }

    /// One place of the bar, as the navigation names it.
    fn tab(
        &mut self,
        cell: Rect,
        entry: &NavEntry,
        active: bool,
        dense: bool,
        reading: Option<(Action, std::time::Instant)>,
    ) {
        let caption = if matches!(entry.page, Page::Contributed(_)) {
            entry.caption.as_str()
        } else {
            self.tr(&entry.caption)
        };
        let tab = Tab {
            action: Action::Open(entry.page),
            icon: entry.icon,
            caption,
            accent: entry.page.accent(&self.palette),
            active,
            more: false,
        };
        self.navigation_place(cell, tab, dense, reading);
    }

    /// One line that starts at the left of `rect` and is cut where `rect` ends.
    pub(super) fn cut_line(&mut self, rect: Rect, text: &str, size: f32, colour: Rgb) {
        let label = self.label(text, size, colour, false);
        let measured = label.measure_at_height(self.scene, f32::INFINITY);
        let height = self.label_height(size, measured.height);
        let place = Rect::new(
            rect.x,
            rect.y + (rect.h - height) / 2.,
            measured.width + 2.,
            height,
        );
        self.scene
            .clip(Rect::new(rect.x, rect.y, rect.w + 2., rect.h), |scene| {
                label.paint(scene, place)
            });
    }

    /// The page under the bar.
    #[expect(
        clippy::too_many_arguments,
        reason = "each part borrows only its own state and shared services"
    )]
    fn page(
        &mut self,
        page: Page,
        view: &View,
        area: PageArea,
        scroll: &mut Viewport,
        guests: Guests<'_>,
        chosen: &Option<(PluginId, String)>,
        rooms: &mut Rooms<'_>,
    ) {
        if !matches!(page, Page::Contributed(_) | Page::Extensions) {
            guests.pages.away();
        }
        let range = match page {
            Page::Send => self.send(view, area, rooms.send),
            Page::Receive => self.receive(view, area, rooms.receive),
            Page::Peers => self.peers(view, area, scroll, rooms.peers),
            Page::Transfers => self.transfers(view, area, rooms.transfers),
            Page::Settings => self.settings(view, area, rooms.settings, rooms.manage),
            Page::Contributed(_) | Page::Extensions => {
                self.contributed(page, view, area, scroll, guests, chosen)
            }
        };
        rooms.chrome.scrolled(range.offset);
    }
}
