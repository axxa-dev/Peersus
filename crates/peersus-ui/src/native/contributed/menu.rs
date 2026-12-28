//! A chooser's menu belongs to the page, not the scrolled piece holding its button. Once open,
//! the menu owns the backdrop, keyboard and scroll until it is dismissed or its button goes away.
use super::input::Area;
use super::*;
use peersus_api::elements::{DeviceEntry, Presence, Refusal, Show, THIS_DEVICE};
use xen::{Align, Key};
use xen_kit::{PopupPlacement, PopupSide};

#[derive(Default)]
pub(super) struct Menu {
    open: Option<u16>,
    pub anchor: Option<(usize, Rect)>,
    pub(super) rows: Viewport,
}
impl Menu {
    pub fn begin(&mut self) {
        self.anchor = None;
    }
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }
    pub fn toggle(&mut self, index: u16) {
        let open = self.open != Some(index);
        self.close();
        if open {
            self.open = Some(index);
        }
    }
    pub fn close(&mut self) -> bool {
        self.rows = Viewport::default();
        self.anchor = None;
        self.open.take().is_some()
    }
    pub fn scroll(&mut self, by: Scroll) -> bool {
        self.rows.scroll(by)
    }
}

fn menu_panel(anchor: Rect, room: Rect, width: f32, count: usize, above: bool) -> Rect {
    let placement = PopupPlacement {
        side: if above {
            PopupSide::Above
        } else {
            PopupSide::Below
        },
        align: Align::Start,
        gap: 4.,
    };
    let width = (width + 2. * (MENU_PADDING + MENU_SIDE)).max(anchor.w);
    let height = count as f32 * MENU_ROW + 2. * MENU_PADDING;
    placement.place(anchor, (width, height), room)
}

fn surface(
    frame: &mut Frame<'_>,
    panel: Rect,
    back: Action,
    scroll: Action,
    rows: &mut Viewport,
    count: usize,
) -> Rect {
    let p = frame.palette;
    let scene = &mut *frame.scene;
    scene.modal(|s| {
        s.hit(frame.bounds, back);
        s.on_key(Key::Back, back);
        s.clip_rounded(panel, 12., |s| s.inert(panel, |_| {}));
        s.quad(panel, 12., ink(p.border));
        s.quad(panel.inset(1., 1.), 11., ink(p.raised));
    });
    let viewport = panel.inset(MENU_PADDING, MENU_PADDING);
    let mut origin = viewport;
    rows.content(
        scene,
        viewport,
        MENU_ROW * count as f32,
        MENU_ROW,
        scroll,
        |_, body| origin = body,
    );
    origin
}

fn row(frame: &mut Frame<'_>, rect: Rect, action: Option<Action>, name: &str) {
    let p = frame.palette;
    let description = Description::new(Role::Button, rect).name(name);
    if let Some(action) = action {
        let hover = frame.scene.feedback.hovered == Some(action);
        let focus = frame.scene.feedback.focused == Some(action);
        frame.scene.describe(description.target(action), |s| {
            s.control(rect, action);
            let fill = if hover { p.surface } else { p.raised };
            s.quad(rect, 8., ink(if focus { p.send } else { fill }));
            if focus {
                s.quad(rect.inset(1., 1.), 7., ink(fill));
            }
        });
    } else {
        // A disabled item never receives a press, but the menu may still scroll from it.
        frame
            .scene
            .inert(rect, |scene| scene.describe(description, |_| {}));
    }
}

thread_local! {
    // The navigation switcher has no retained widget. Its scroll belongs to the one window on this thread.
    static CHOOSER: std::cell::RefCell<Viewport> = Default::default();
}
impl Pages {
    pub(in crate::native) fn chooser_scroll(&mut self, event: xen::Event) -> bool {
        CHOOSER.with_borrow_mut(|state| state.input(event))
    }
}

pub(super) fn pages(frame: &mut Frame<'_>, anchor: Rect, switcher: &Switcher<'_>) {
    let room = frame.bounds.inset(MENU_GAP, MENU_GAP);
    let count = switcher.pages.len().saturating_sub(1);
    let widest = switcher
        .others()
        .map(|(_, p)| frame.width(&p.label, 14., false).min(NAME_WIDTH))
        .fold(0., f32::max);
    let panel = menu_panel(
        anchor,
        room,
        glyph::BAR + 8. + widest,
        count,
        anchor.y > room.y + room.h / 2.,
    );
    if panel.h <= 2. * MENU_PADDING || panel.w <= 2. * MENU_PADDING {
        return;
    }
    let origin = CHOOSER.with_borrow_mut(|scroll| {
        surface(
            frame,
            panel,
            Action::Chooser,
            Action::Chooser,
            scroll,
            count,
        )
    });
    let clip = panel.inset(MENU_PADDING, MENU_PADDING);
    frame.watch_scroll(clip, Action::Chooser);
    frame.clipped(clip, |frame| {
        for (i, (index, page)) in switcher.others().enumerate() {
            let rect = origin.band(MENU_ROW * i as f32, MENU_ROW - 4.);
            if rect.y > clip.y + clip.h {
                break;
            }
            if rect.y + rect.h < clip.y {
                continue;
            }
            let Ok(index) = u16::try_from(index) else {
                break;
            };
            let p = frame.palette;
            row(frame, rect, Some(Action::Choose(index)), &page.label);
            let icon = rect.at(
                MENU_SIDE,
                (rect.h - glyph::BAR) / 2.,
                glyph::BAR,
                glyph::BAR,
            );
            let open = frame.near(Action::Choose(index));
            icons::on(
                frame.scene,
                icon,
                glyph::known_or_generic(page.icon.as_deref()),
                (p.send, p.text, p.raised),
                open,
            );
            let start = MENU_SIDE + glyph::BAR + 8.;
            frame.cut_line(
                rect.at(start, 0., rect.w - start - MENU_SIDE, rect.h),
                &page.label,
                14.,
                p.text,
            );
        }
    });
    CHOOSER.with_borrow_mut(|state| frame.scrollbar(clip, state, Action::Chooser));
}

#[derive(Clone, Copy)]
struct Device<'a> {
    key: Option<&'a str>,
    name: &'a str,
    presence: Presence,
    refused: Option<Refusal>,
    statuses: &'a [String],
}
impl<'a> Device<'a> {
    fn own(view: &'a View) -> Self {
        Self {
            key: None,
            name: &view.settings.device_name,
            presence: Presence::Online,
            refused: None,
            statuses: &[],
        }
    }
    fn of(entry: &'a DeviceEntry) -> Self {
        Self {
            key: Some(&entry.device),
            name: &entry.name,
            presence: entry.presence,
            refused: entry.refused,
            statuses: &entry.statuses,
        }
    }
    fn words(self, frame: &Frame<'_>, show: Show) -> (&'static str, Rgb) {
        let p = frame.palette;
        let (presence, colour) = p.of_presence(&match self.presence {
            Presence::Online => crate::view::Presence::Online,
            Presence::Sleeping => crate::view::Presence::Sleeping,
            Presence::Offline => crate::view::Presence::Offline,
        });
        let word = match self.refused {
            Some(Refusal::NotAllowed) => "NOT ALLOWED",
            Some(Refusal::NotThere) => "NOT READY THERE",
            Some(Refusal::NoStatus) => "NO STATUS",
            Some(Refusal::StatusNotAllowed) => "STATUS NOT ALLOWED",
            Some(Refusal::Presence) => presence,
            None if self.key.is_some() && show.presence => presence,
            None => "",
        };
        (word, colour)
    }
    fn width(self, frame: &Frame<'_>, show: Show) -> f32 {
        let (word, _) = self.words(frame, show);
        let why = if word.is_empty() {
            0.
        } else {
            frame.width(frame.tr(word), 11., false) + 8.
        };
        let info = if show.statuses {
            self.statuses
                .iter()
                .map(|s| frame.width(s, 11., false).min(140.) + 8.)
                .sum::<f32>()
        } else {
            0.
        };
        32. + if show.dot { 16. } else { 0. }
            + frame.width(self.name, 15., false).min(180.)
            + why
            + info
    }
    fn draw(
        self,
        frame: &mut Frame<'_>,
        pages: &mut Pages,
        owner: Option<u16>,
        view: &View,
        show: Show,
        rect: Rect,
    ) {
        let p = frame.palette;
        let (word, colour) = self.words(frame, show);
        let muted = self.refused.is_some();
        let mut left = 0.;
        if show.dot {
            frame
                .scene
                .quad(rect.at(0., (rect.h - 8.) / 2., 8., 8.), 4., ink(colour));
            left += 16.;
        }
        let picture = super::paint::picture(view, self.key.unwrap_or(THIS_DEVICE));
        frame.avatar(
            rect.at(left, (rect.h - 24.) / 2., 24., 24.),
            picture,
            self.name,
        );
        left += 32.;
        let said = if word.is_empty() { "" } else { frame.tr(word) };
        let remaining = (rect.w - left).max(0.);
        let why = if said.is_empty() {
            0.
        } else {
            (frame.width(said, 11., false) + 8.).min(remaining * 0.65)
        };
        let statuses = if show.statuses { self.statuses } else { &[] };
        let room = (remaining - why).max(0.);
        let name_w = frame
            .width(self.name, 15., false)
            .min(180.)
            .min(if statuses.is_empty() {
                room
            } else {
                room * 0.60
            });
        // The entire row takes a press. An overflowing part gets its own horizontal wheel
        // identity without introducing a tab stop or intercepting the row's activation.
        let mut words =
            |frame: &mut Frame<'_>, n: usize, rect: Rect, text: &str, size: f32, colour: Rgb| {
                let laid = frame.faces.regular.clamp(
                    text,
                    size * frame.scene.text_scale,
                    rect.w.max(1.),
                    1,
                );
                if let Some(owner) = owner
                    && matches!(laid, std::borrow::Cow::Owned(_))
                {
                    let slot =
                        usize::from(owner) * (1 + peersus_api::elements::MAX_DEVICE_STATUSES) + n;
                    let at = Area {
                        slot,
                        rect,
                        owner: Some(owner),
                        scroll: None,
                    };
                    let key = pages.page.targets.register(Kind::DeviceText, "", None, at);
                    super::controls::Caption {
                        text,
                        laid: &laid,
                        size,
                        colour,
                        bold: false,
                        overflow: LineOverflow::Scroll,
                        align: Align::Start,
                    }
                    .paint(
                        frame,
                        pages,
                        Area {
                            owner: Some(key),
                            ..at
                        },
                    );
                } else {
                    frame.cut_line(rect, &laid, size, colour);
                }
            };
        words(
            frame,
            0,
            rect.at(left, 0., name_w, rect.h),
            self.name,
            15.,
            if muted { p.muted } else { p.text },
        );
        left += name_w;
        if !said.is_empty() {
            frame.cut_line(
                rect.at(left + 8., 0., why - 8., rect.h),
                said,
                11.,
                if muted && self.refused != Some(Refusal::Presence) {
                    p.muted
                } else {
                    colour
                },
            );
            left += why;
        }
        for (i, status) in statuses.iter().enumerate() {
            let width = ((rect.w - left) / (statuses.len() - i) as f32).min(148.);
            words(
                frame,
                i + 1,
                rect.at(left + 8., 0., width - 8., rect.h),
                status,
                11.,
                p.muted,
            );
            left += width;
        }
        if muted {
            frame.scene.veil(rect, 5., ink(p.raised), 0.45);
        }
    }
}

fn current<'a>(view: &'a View, node: &'a Node) -> Option<Device<'a>> {
    let Node::Devices {
        entries,
        this_device,
        chosen,
        ..
    } = node
    else {
        return None;
    };
    match chosen {
        Some(key) => entries.iter().find(|e| e.device == *key).map(Device::of),
        None if *this_device => Some(Device::own(view)),
        None => None,
    }
}
pub(super) fn device_width(frame: &Frame<'_>, view: &View, node: &Node) -> f32 {
    let Node::Devices { show, .. } = node else {
        return 0.;
    };
    current(view, node).map_or_else(
        || frame.width(frame.tr("Choose a device"), 15., false),
        |d| d.width(frame, *show),
    ) + 44.
}

pub(super) fn closed(
    frame: &mut Frame<'_>,
    pages: &mut Pages,
    view: &View,
    node: &Node,
    at: Area,
    lead: f32,
) {
    let (id, caption, can_open) = match node {
        Node::Choice {
            id,
            options,
            chosen,
            ..
        } => (
            id,
            options
                .iter()
                .find(|o| o.id == *chosen)
                .map_or("", |o| o.label.as_str()),
            options.len() > 1,
        ),
        Node::Devices {
            id,
            entries,
            this_device,
            ..
        } => {
            let selected = current(view, node);
            let count = entries.len() + usize::from(*this_device);
            (
                id,
                selected.map_or_else(|| frame.tr("Choose a device"), |d| d.name),
                count == 0 || count > usize::from(selected.is_some()),
            )
        }
        _ => return,
    };
    let index = pages.page.targets.register(Kind::Open, id, None, at);
    let action = pages.action(index);
    let open = can_open && pages.page.menu.open == Some(index);
    if open {
        pages.page.menu.anchor = Some((at.slot, at.rect));
    }
    let p = frame.palette;
    let rect = at.rect;
    let fill = if frame.scene.feedback.hovered == Some(action) {
        p.surface
    } else {
        p.raised
    };
    frame.scene.describe(
        Description::new(Role::Button, rect)
            .target(action)
            .name(caption),
        |s| {
            let border = if s.feedback.focused == Some(action) || open {
                p.send
            } else {
                p.border
            };
            s.quad(rect, 9., ink(border));
            s.quad(rect.inset(1., 1.), 8., ink(fill));
            s.control(rect, action);
        },
    );
    let lead = if lead > 0. { lead + 8. } else { 0. };
    let words = rect.at(12. + lead, 0., (rect.w - 44. - lead).max(0.), rect.h);
    if let Node::Devices { show, .. } = node
        && let Some(device) = current(view, node)
    {
        frame.clipped(words, |frame| {
            device.draw(frame, pages, Some(index), view, *show, words)
        });
    } else {
        let short =
            frame
                .faces
                .regular
                .clamp(caption, 15. * frame.scene.text_scale, words.w.max(1.), 1);
        frame.cut_line(words, &short, 15., p.text);
    }
    let near = frame.near(action);
    icons::plain(
        frame.scene,
        rect.at(rect.w - 24., (rect.h - 14.) / 2., 14., 14.),
        if open { "chevron-up" } else { "chevron-down" },
        p.muted,
        near,
    );
}

pub(super) fn popup(
    frame: &mut Frame<'_>,
    pages: &mut Pages,
    view: &View,
    node: &Node,
    anchor: Rect,
    room: Rect,
) {
    let current = current(view, node);
    let device_rows = || {
        let (entries, own): (&[DeviceEntry], bool) = match node {
            Node::Devices {
                entries,
                this_device,
                ..
            } => (entries, *this_device),
            _ => (&[], false),
        };
        own.then(|| Device::own(view))
            .into_iter()
            .chain(entries.iter().map(Device::of))
            .filter(|d| current.is_none_or(|c| c.key != d.key))
    };
    let empty = frame.tr("No device is paired");
    let (id, above, count, width, title) = match node {
        Node::Choice {
            id,
            above,
            chosen,
            options,
            ..
        } => {
            let width = options
                .iter()
                .map(|o| frame.width(&o.label, 15., false))
                .fold(0., f32::max);
            (
                id,
                *above,
                options.len() - 1,
                width,
                options
                    .iter()
                    .find(|o| o.id == *chosen)
                    .map_or("", |o| o.label.as_str()),
            )
        }
        Node::Devices {
            id, above, show, ..
        } => {
            let count = device_rows().count();
            let width = if count == 0 {
                frame.width(empty, 15., false)
            } else {
                device_rows()
                    .map(|d| d.width(frame, *show))
                    .fold(0., f32::max)
            };
            (id, *above, count.max(1), width, frame.tr("Choose a device"))
        }
        _ => {
            pages.page.menu.close();
            return;
        }
    };
    let panel = menu_panel(anchor, room, width + 2., count, above);
    if panel.h <= 2. * MENU_PADDING || panel.w <= 2. * MENU_PADDING {
        pages.page.menu.close();
        return;
    }
    let at = Area {
        rect: panel,
        ..Default::default()
    };
    let close = pages.page.targets.register(Kind::Close, id, None, at);
    let rows = pages.page.targets.register(Kind::Rows, id, None, at);
    let scroll = pages.action(rows);
    let origin = surface(
        frame,
        panel,
        pages.action(close),
        scroll,
        &mut pages.page.menu.rows,
        count,
    );
    let clip = panel.inset(MENU_PADDING, MENU_PADDING);
    frame.scene.describe(
        Description::new(Role::List, panel)
            .name(title)
            .target(scroll),
        |_| {},
    );
    frame.watch_scroll(clip, scroll);
    frame.clipped(clip, |frame| {
        let area = |i: usize| origin.band(i as f32 * MENU_ROW, MENU_ROW - 4.);
        let p = frame.palette;
        match node {
            Node::Choice {
                options, chosen, ..
            } => {
                for (i, option) in options.iter().filter(|o| o.id != *chosen).enumerate() {
                    let r = area(i);
                    if frame.scene.visible(r).h <= 0. {
                        continue;
                    }
                    let key = pages.page.targets.register(
                        Kind::Choice,
                        id,
                        Some(&option.id),
                        Area { rect: r, ..at },
                    );
                    row(frame, r, Some(pages.action(key)), &option.label);
                    let words = r.inset(MENU_SIDE, 0.);
                    let label = frame.faces.regular.clamp(
                        &option.label,
                        15. * frame.scene.text_scale,
                        words.w.max(1.),
                        1,
                    );
                    frame.line(words, &label, 15., p.text, false, Align::Start);
                }
            }
            Node::Devices { show, .. } => {
                if device_rows().next().is_none() {
                    frame.cut_line(area(0).inset(MENU_SIDE, 0.), empty, 15., p.muted);
                }
                for (i, device) in device_rows().enumerate() {
                    let r = area(i);
                    if frame.scene.visible(r).h <= 0. {
                        continue;
                    }
                    let key = device.refused.is_none().then(|| {
                        pages.page.targets.register(
                            Kind::Device,
                            id,
                            device.key,
                            Area { rect: r, ..at },
                        )
                    });
                    let action = key.map(|key| pages.action(key));
                    row(frame, r, action, device.name);
                    if action.is_none() {
                        frame.scene.on_scroll(r, scroll);
                    }
                    let words = r.inset(MENU_SIDE, 0.);
                    frame.clipped(words, |frame| {
                        device.draw(frame, pages, key, view, *show, words)
                    });
                }
            }
            _ => {}
        }
    });
    frame.scrollbar(clip, &mut pages.page.menu.rows, scroll);
}
