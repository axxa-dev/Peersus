//! Layout and mounting are independent of painting. In particular a scrolled-out box still
//! reports its visibility, and a mounted non-box interval still owns its clock.
use super::*;
use super::{
    controls::{self, Caption},
    input::Area,
};
use peersus_api::{
    canvas::{CanvasA11y, CanvasRole},
    elements::THIS_DEVICE,
};
use xen::Align;
use xen_kit::{PopupPlacement, PopupSide, Tooltip};

pub(super) fn picture(view: &View, device: &str) -> Option<peersus_core::profile::Digest> {
    if device == THIS_DEVICE {
        view.profile_picture
    } else {
        view.devices
            .iter()
            .find(|peer| peer.id == device)
            .and_then(|peer| peer.picture)
    }
}

fn background(frame: &mut Frame<'_>, style: &Style, r: Rect, masked: bool) {
    let p = frame.palette;
    let radii = style.radius.map(f32::from);
    if let Some(fill) = colour(p, style.background, p.background) {
        let (fill, alpha) = if style.background == Colour::Scrim {
            (SCRIM, SCRIM_ALPHA / 255.)
        } else {
            (fill, 1.)
        };
        // A clipped group already applies the outside coverage once at composition.
        let corners = if masked { [0.; 4] } else { radii };
        frame.scene.veil(r, corners, ink(fill), alpha);
    }
    edge(frame, style, r);
}

/// Its border, which goes over what stands in the box where that has no corners of its own.
fn edge(frame: &mut Frame<'_>, style: &Style, r: Rect) {
    let p = frame.palette;
    let radii = style.radius.map(f32::from);
    if style.border {
        if radii.iter().all(|x| *x == radii[0]) {
            icons::ring(frame.scene, r, radii[0], p.border);
        } else {
            // Unlike fills, Outline::rect still takes a single radius. Keep the
            // stroke transparent inside, including over a picture or scrim.
            for (i, radius) in radii.into_iter().enumerate() {
                let left = if i == 1 || i == 2 { r.w / 2. } else { 0. };
                let top = if i >= 2 { r.h / 2. } else { 0. };
                frame.scene.clip(r.at(left, top, r.w / 2., r.h / 2.), |s| {
                    icons::ring(s, r, radius, p.border)
                });
            }
        }
    }
}

fn visible(rect: Rect) -> bool {
    rect.w > 0. && rect.h > 0.
}

pub(super) struct Painter<'a, 'b> {
    frame: &'a mut Frame<'b>,
    pages: &'a mut Pages,
    /// The views other applications lend: only for the extension's own page.
    lent: Option<&'a mut Lent>,
    plan: &'a Plan,
    view: &'a View,
    link: Option<&'a Link>,
    metrics: Metrics,
    room: Rect,
}

impl<'a, 'b> Painter<'a, 'b> {
    #[expect(
        clippy::too_many_arguments,
        reason = "all a page is painted with, each borrowed on its own"
    )]
    pub fn new(
        frame: &'a mut Frame<'b>,
        pages: &'a mut Pages,
        lent: Option<&'a mut Lent>,
        plan: &'a Plan,
        view: &'a View,
        link: Option<&'a Link>,
        metrics: Metrics,
        room: Rect,
    ) -> Self {
        Self {
            frame,
            pages,
            lent,
            plan,
            view,
            link,
            metrics,
            room,
        }
    }
    pub fn document(&mut self, node: Option<&Node>, origin: Rect, clip: Rect) {
        let clip = self.frame.scene.visible(clip);
        if let Some(node) = node {
            let root = self.plan.cell(0).rect;
            self.visit(
                node,
                Area {
                    rect: origin.at(0., 0., root.w, root.h),
                    ..Area::default()
                },
                clip,
                usize::MAX,
            );
        } else if self.pages.page.notice.is_none() {
            let p = self.frame.palette;
            let prompt = self.frame.tr("Loading…");
            self.frame.clipped(clip, |frame| {
                frame.cut_line(origin.band(0., 32.), prompt, 14., p.muted)
            });
        }
    }

    fn visit(&mut self, node: &Node, mut at: Area, mut clip: Rect, parent: usize) {
        let cell = self.plan.cell(at.slot);
        let mut alpha = 1.;
        let mut rounded = None;
        if let Node::Box { style, .. } | Node::Canvas { style, .. } | Node::View { style, .. } =
            node
        {
            alpha = style.opacity.map_or(1., |a| f32::from(a) / 10000.) * cell.reveal;
            if cell.reveal < 1. {
                clip = clip.intersect(at.rect);
                at.rect.h = cell.natural;
            }
            if let Node::Box {
                id: Some(id),
                observe,
                ..
            } = node
                && observe.contains(&Observe::Reorder)
            {
                let key = self.pages.page.targets.register(Kind::Box, id, None, at);
                let Some(name) = self.pages.page.targets.id(key) else {
                    return;
                };
                let input = &mut self.pages.page.input;
                input.order.laid(name, parent, at.slot, at.rect);
                at.rect.y += input.order.shift(self.frame.scene, id, input.reduced);
                if input.order.carried(id) {
                    alpha *= 0.9;
                }
            }
            // An unbounded box permits overflow. Do not mask it or skip the visit of
            // an off-screen subtree: its intervals and visibility observers stay mounted.
            if (style.clip
                || cell.scroll
                || matches!(node, Node::Canvas { .. } | Node::View { .. }))
                && style.radius != [0; 4]
                && visible(self.frame.scene.visible_bounds(at.rect.intersect(clip)))
            {
                rounded = Some(style.radius.map(f32::from));
            }
        }
        if alpha < 1. || rounded.is_some() {
            let Self {
                frame,
                pages,
                lent,
                plan,
                view,
                link,
                metrics,
                room,
            } = self;
            frame.with_scene(
                |scene, draw| {
                    scene.opacity(alpha, |s| match rounded {
                        Some(radii) => s.clip_rounded(at.rect, radii, draw),
                        None => draw(s),
                    });
                },
                |frame| {
                    let lent = lent.as_deref_mut();
                    let mut nested =
                        Painter::new(frame, pages, lent, plan, view, *link, *metrics, *room);
                    nested.node(node, at, clip, parent);
                },
            );
        } else {
            self.node(node, at, clip, parent);
        }
    }

    fn node(&mut self, node: &Node, at: Area, clip: Rect, parent: usize) {
        let cell = self.plan.cell(at.slot);
        let rect = at.rect;
        let shown = visible(rect.intersect(clip));
        if shown
            && matches!(
                node,
                Node::Field { .. }
                    | Node::Button { .. }
                    | Node::Toggle { .. }
                    | Node::Segments { .. }
                    | Node::PullSwitch { .. }
                    | Node::Devices { .. }
                    | Node::Choice { .. }
                    | Node::View { .. }
            )
        {
            self.pages
                .page
                .input
                .raw_hits
                .push(self.frame.scene, rect.intersect(clip), None);
        }
        let raster = matches!(
            node,
            Node::Picture {
                digest: Some(_),
                ..
            } | Node::Avatar { .. }
                | Node::Icon { .. }
        );
        if shown
            && raster
            && let Some((plugin, _, _)) = &self.pages.shown
            && !self.pages.drawings.reserve(
                plugin,
                rect,
                self.frame.scene.system_scale * self.frame.scene.ui_scale,
            )
        {
            return;
        }
        match node {
            Node::Box {
                id,
                style,
                children,
                observe,
            } => {
                let mut context = at;
                let inner = rect.inset(f32::from(style.padding), f32::from(style.padding));
                if shown {
                    self.frame.clipped(clip, |frame| {
                        background(frame, style, rect, style.clip || cell.scroll)
                    });
                }
                let clip = if style.clip || cell.scroll {
                    clip.intersect(rect)
                } else {
                    clip
                };
                let mut origin = inner;
                if id.is_some() || cell.scroll {
                    let index = self.container(
                        at,
                        clip,
                        id.as_deref().unwrap_or(""),
                        observe,
                        style,
                        false,
                    );
                    let input = &mut self.pages.page.input;
                    if let Some(b) = input.boxes.get_mut(&index) {
                        if cell.scroll {
                            let scroll = b.scroll.get_or_insert_default();
                            let [x, y] = scroll.place(inner, cell.content, style.bottom);
                            origin.x -= x;
                            origin.y -= y;
                            context.scroll = Some(index);
                        } else {
                            b.scroll = None;
                        }
                    }
                    if id.is_some() {
                        context.owner = Some(index);
                    }
                    if observe.contains(&Observe::Size)
                        && let Some(id) = self.pages.page.targets.id(index)
                    {
                        self.pages.page.observers.measure(
                            &id,
                            rect,
                            None,
                            &mut self.pages.delivery,
                        );
                    }
                }
                self.children(children, context, origin, clip);
                // Paint last inside this box's ancestor masks, not in a window-wide overlay.
                if shown
                    && cell.scroll
                    && let Some(index) = context.scroll
                {
                    let action = self.pages.action(index);
                    if let Some(scroll) = self
                        .pages
                        .page
                        .input
                        .boxes
                        .get_mut(&index)
                        .and_then(|b| b.scroll.as_mut())
                    {
                        self.frame
                            .clipped(clip, |frame| scroll.bars(frame, inner, action));
                    }
                }
            }
            Node::Canvas {
                id,
                style,
                observe,
                a11y,
            } => {
                if shown {
                    self.frame
                        .clipped(clip, |frame| background(frame, style, rect, true));
                }
                let clip = clip.intersect(rect);
                let index = self.container(at, clip, id, observe, style, true);
                self.canvas(index, at, clip, style, observe, a11y);
            }
            Node::View { id, style } => {
                if shown {
                    self.frame
                        .clipped(clip, |frame| background(frame, style, rect, true));
                    self.lent(id, style, at, clip.intersect(rect));
                    self.frame.clipped(clip, |frame| edge(frame, style, rect));
                }
            }
            Node::Column { children } | Node::Row { children } => {
                self.children(children, at, rect, clip)
            }
            Node::Interval {
                id,
                milliseconds,
                child,
            } => {
                let index = self.pages.page.targets.register(Kind::Clock, id, None, at);
                let enabled = self.pages.window.shown
                    && (!matches!(child.as_ref(), Node::Box { .. }) || shown);
                self.pages.page.observers.interval(
                    self.frame.scene,
                    &mut self.pages.delivery,
                    index,
                    id,
                    *milliseconds,
                    enabled,
                );
                self.visit(
                    child,
                    Area {
                        slot: cell.first,
                        ..at
                    },
                    clip,
                    parent,
                );
            }
            Node::Tip { text, child } => {
                let mut child_at = Area {
                    slot: cell.first,
                    ..at
                };
                if shown
                    && at.owner.is_none()
                    && !matches!(
                        unwrapped(child),
                        Node::Button { .. }
                            | Node::Toggle { .. }
                            | Node::Field { .. }
                            | Node::Choice { .. }
                            | Node::Devices { .. }
                            | Node::Segments { .. }
                            | Node::PullSwitch { .. }
                    )
                {
                    let index = self.pages.page.targets.register(Kind::Tip, "", None, at);
                    let action = self.pages.action(index);
                    self.frame.scene.clip(clip, |scene| {
                        scene.describe(
                            Description::new(Role::Group, rect)
                                .target(action)
                                .name(text),
                            |s| s.control(rect, action),
                        )
                    });
                    child_at.owner = Some(index);
                }
                self.visit(child, child_at, clip, parent);
                let feedback = self.frame.scene.feedback;
                if shown && let Some(action) = feedback.focused.or(feedback.hovered) {
                    let under = self
                        .frame
                        .scene
                        .described()
                        .iter()
                        .rev()
                        .any(|d| d.target == Some(action) && visible(rect.intersect(d.bounds)));
                    if under {
                        self.frame.tip(action, rect.intersect(clip), text);
                    }
                }
            }
            Node::Field { .. } => controls::field(self.frame, self.pages, node, at, clip),
            Node::Devices { .. } | Node::Choice { .. } => {
                let lead = if let Node::Choice { lead: Some(_), .. } = node {
                    self.plan.cell(cell.first).rect
                } else {
                    Rect::default()
                };
                self.frame.clipped(clip, |frame| {
                    menu::closed(frame, self.pages, self.view, node, at, lead.w)
                });
                if let Node::Choice {
                    lead: Some(item), ..
                } = node
                {
                    self.visit(
                        item,
                        Area {
                            slot: cell.first,
                            rect: rect.at(12., (rect.h - lead.h) / 2., lead.w, lead.h),
                            ..at
                        },
                        clip.intersect(rect),
                        at.slot,
                    );
                }
            }
            Node::Segments {
                id,
                options,
                chosen,
            } => self.frame.clipped(clip, |frame| {
                controls::segments(frame, self.pages, at, id, options, chosen)
            }),
            Node::PullSwitch {
                id,
                options,
                chosen,
                side,
            } => self.frame.clipped(clip, |frame| {
                controls::pull(frame, self.pages, at, id, options, chosen, *side)
            }),
            Node::Button { label, .. } | Node::Toggle { label, .. } => {
                let laid = self.plan.text(at.slot, label);
                self.frame.clipped(clip, |frame| {
                    controls::button(frame, self.pages, node, at, laid)
                });
            }
            Node::Text {
                text,
                tone,
                size,
                overflow,
                ..
            } => {
                if !shown {
                    return;
                }
                let (size, colour, bold) = layout::words(self.frame.palette, *tone, *size);
                let laid = self.plan.text(at.slot, text);
                self.frame.clipped(clip, |frame| {
                    Caption {
                        text,
                        laid,
                        size,
                        colour,
                        bold,
                        overflow: *overflow,
                        align: Align::Start,
                    }
                    .paint(frame, self.pages, at)
                });
            }
            Node::Icon { name, .. } => self.frame.scene.clip(clip, |s| {
                icons::plain(
                    s,
                    rect,
                    glyph::known_or_generic(Some(name)),
                    self.frame.palette.text,
                    0.,
                )
            }),
            Node::Avatar { device, name, .. } => {
                if shown {
                    self.frame.clipped(clip, |frame| {
                        frame.avatar(rect, picture(self.view, device), name)
                    });
                }
            }
            Node::Picture { radius, digest, .. } => {
                if shown && let Some(digest) = digest.as_deref().and_then(|d| d.parse().ok()) {
                    let scale = self.frame.scene.system_scale * self.frame.scene.ui_scale;
                    let px = |n: f32| (n * scale).round() as u32;
                    if let Some(image) = self.frame.pictures.covering(
                        digest,
                        (px(rect.w), px(rect.h)),
                        px(f32::from(*radius)),
                    ) {
                        self.frame.scene.clip(clip, |s| (&image).paint(s, rect));
                    }
                }
            }
            Node::Divider => self
                .frame
                .scene
                .clip(clip, |s| s.quad(rect, 0., ink(self.frame.palette.border))),
            Node::Drawing { .. } => {
                if shown && let Some((plugin, _, _)) = &self.pages.shown {
                    self.frame.clipped(clip.intersect(rect), |frame| {
                        self.pages.drawings.paint(frame, plugin, rect, node)
                    });
                }
            }
        }
    }
    fn children(&mut self, children: &[Node], at: Area, origin: Rect, clip: Rect) {
        let first = self.plan.cell(at.slot).first;
        for layer in 0..3 {
            for (i, child) in children.iter().enumerate() {
                let carried = matches!(child,Node::Box{id:Some(id),..} if self.pages.page.input.order.carried(id));
                let level = if carried {
                    2
                } else {
                    usize::from(raised(child))
                };
                if level != layer {
                    continue;
                }
                let slot = first + i;
                let r = self.plan.cell(slot).rect;
                self.visit(
                    child,
                    Area {
                        slot,
                        rect: origin.at(r.x, r.y, r.w, r.h),
                        ..at
                    },
                    clip,
                    at.slot,
                );
            }
        }
    }

    fn container(
        &mut self,
        at: Area,
        clip: Rect,
        id: &str,
        observe: &[Observe],
        style: &Style,
        canvas: bool,
    ) -> u16 {
        let index = self.pages.page.targets.register(Kind::Box, id, None, at);
        let action = self.pages.action(index);
        let cell = self.plan.cell(at.slot);
        let inset = 2. * f32::from(style.padding);
        let scrolling = cell.scroll
            && (cell.content.0 > at.rect.w - inset || cell.content.1 > at.rect.h - inset);
        let state = &mut self.pages.page;
        let box_input = state.input.boxes.entry(index).or_default();
        box_input.configure(observe, style.follow.filter(|_| canvas));
        let rect = at.rect;
        if !id.is_empty() || scrolling {
            // A scroller needs the normal drag stream unless it explicitly owns two contacts.
            let raw = (!id.is_empty()
                && !box_input.pressed
                && !box_input.reorder
                && (!scrolling && at.scroll.is_none()
                    || box_input.pinch
                    || box_input.rotate
                    || canvas))
                .then_some(index);
            state
                .input
                .raw_hits
                .push(self.frame.scene, rect.intersect(clip), raw);
        }
        if scrolling {
            self.frame.watch_scroll(rect.intersect(clip), action);
        }
        self.frame.scene.clip(clip, |scene| {
            if box_input.wheel || scrolling && cell.content.0 > rect.w - inset {
                scene.on_wheel(rect, action);
            }
            if scrolling {
                scene.on_scroll(rect, action);
            }
            if !id.is_empty() {
                let role = if box_input.pressed {
                    Role::Button
                } else if canvas {
                    Role::Image
                } else {
                    Role::Group
                };
                scene.describe(
                    Description::new(role, rect).target(action).name(id),
                    |scene| {
                        if box_input.pressed {
                            scene.control(rect, action);
                        } else {
                            scene.hit(rect, action);
                        }
                    },
                );
            } else if scrolling {
                scene.hit(rect, action);
            }
        });
        if observe.contains(&Observe::Visibility)
            && let Some(id) = state.targets.id(index)
        {
            state.observers.visibility(
                &id,
                visible(clip.intersect(rect)),
                self.pages.window.foreground,
                &mut self.pages.delivery,
            );
        }
        index
    }
    /// A view another application lends, or on a settings card where it is to be found.
    fn lent(&mut self, id: &str, style: &Style, at: Area, clip: Rect) {
        let edge = f32::from(style.padding) + if style.border { 1. } else { 0. };
        let area = at.rect.inset(edge, edge);
        let Some((plugin, _, _)) = &self.pages.shown else {
            return;
        };
        let Some(lent) = self.lent.as_deref_mut() else {
            let (p, says) = (
                self.frame.palette,
                "This is shown on the extension's own page.",
            );
            let says = self.frame.tr(says);
            self.frame.clipped(clip, |frame| {
                frame.cut_line(area.band(0., 32.).inset(8., 0.), says, 14., p.muted)
            });
            return;
        };
        let key = (plugin.clone(), id.to_owned());
        let writes = self.pages.page.controls.active.is_some();
        self.frame
            .clipped(clip, |frame| lent.paint(frame, &key, area, writes));
    }

    fn canvas(
        &mut self,
        index: u16,
        at: Area,
        clip: Rect,
        style: &Style,
        observe: &[Observe],
        a11y: &[CanvasA11y],
    ) {
        let Some((plugin, page, _)) = &self.pages.shown else {
            return;
        };
        let Some(id) = self.pages.page.targets.id(index) else {
            return;
        };
        let live = self.pages.canvases.frame(self.link, (plugin, page, &id));
        if live.refused {
            self.pages.page.notice = Some(INVALID);
        }
        if live.ready && observe.contains(&Observe::Size) {
            self.pages.page.observers.measure(
                &id,
                at.rect,
                Some((self.metrics, style.padding)),
                &mut self.pages.delivery,
            );
        }
        let padding = f32::from(style.padding);
        let mut area = at.rect.inset(padding, padding);
        let clip = clip.intersect(area);
        let Some(input) = self.pages.page.input.boxes.get_mut(&index) else {
            return;
        };
        let origin = (area.x, area.y);
        if let Some(motion) = &input.motion {
            motion.set_origin(origin);
        }
        let Some(surface) = live.surface.cloned() else {
            return;
        };
        if let Some(motion) = &input.motion {
            let pose = motion.for_frame(live.settled);
            area = area.at(pose.x, pose.y, area.w * pose.scale, area.h * pose.scale);
        }
        self.frame
            .scene
            .clip(clip, |scene| surface.paint(scene, area));
        // Semantic bounds stay in the original viewport while the bitmap previews a gesture.
        for item in a11y {
            let local = item.rect;
            let rect = Rect::new(
                origin.0 + local.x as f32 / 1000.,
                origin.1 + local.y as f32 / 1000.,
                local.width as f32 / 1000.,
                local.height as f32 / 1000.,
            );
            if !visible(rect.intersect(clip)) {
                continue;
            }
            let (role, actionable) = match item.role {
                CanvasRole::Button => (Role::Button, true),
                CanvasRole::Link => (Role::Link, true),
                CanvasRole::Text => (Role::Text, false),
                CanvasRole::Group => (Role::Group, false),
                CanvasRole::Image => (Role::Image, false),
            };
            let action = actionable.then(|| {
                self.pages
                    .page
                    .input
                    .raw_hits
                    .push(self.frame.scene, rect.intersect(clip), None);
                let target = self.pages.page.targets.register(
                    Kind::CanvasAction,
                    &item.id,
                    Some(&id),
                    Area { rect, ..at },
                );
                self.pages.action(target)
            });
            let mut description = Description::new(role, rect).name(&item.label);
            if let Some(action) = action {
                description = description.target(action);
            }
            let ink = self.frame.palette.text;
            self.frame.scene.clip(clip, |scene| {
                scene.describe(description, |s| {
                    if let Some(action) = action {
                        s.control(rect, action);
                        if s.feedback.focused == Some(action) {
                            icons::ring(s, rect, 2., ink);
                        }
                    }
                })
            });
        }
    }

    pub fn finish(&mut self, root: Option<&Node>) {
        // Floating and carried rows paint last. That must not change who takes a file or Back.
        if let Some(node) = root {
            let page = &mut self.pages.page;
            node.visit(&mut |node| {
                let (id, observed) = match node {
                    Node::Box {
                        id: Some(id),
                        observe,
                        ..
                    }
                    | Node::Canvas { id, observe, .. } => (id, observe),
                    _ => return,
                };
                if observed.contains(&Observe::Back) {
                    page.observers.back = page.targets.index(Kind::Box, id, None, 0);
                }
                if matches!(node, Node::Box { .. }) && observed.contains(&Observe::File) {
                    page.observers.files = page.targets.index(Kind::Box, id, None, 0);
                }
            });
        }
        if self.pages.page.observers.back.is_some() {
            let key = self
                .pages
                .page
                .targets
                .register(Kind::Back, "", None, Area::default());
            self.frame
                .scene
                .on_key(xen::Key::Back, self.pages.action(key));
        }
        let embedded = self.pages.route.is_some();
        if !embedded && let Some(root) = root {
            expanded(
                self.frame,
                &self.pages.page.controls,
                self.plan,
                root,
                self.room,
            );
        }
        if !embedded
            && let Some((slot, anchor)) = self.pages.page.menu.anchor
            && let Some(node) = root.and_then(|n| find(n, 0, self.plan, slot))
        {
            menu::popup(
                self.frame,
                self.pages,
                self.view,
                node,
                anchor,
                self.frame.scene.visible(self.room),
            );
        } else if self.pages.page.menu.anchor.is_none() && self.pages.page.menu.is_open() {
            self.pages.page.menu.close();
        }
        if let Some(message) = self
            .pages
            .drawings
            .notice
            .or(self.pages.page.notice)
            .or_else(|| self.pages.delivery.problem())
        {
            if self.pages.delivery.problem().is_some() {
                self.frame.scene.request_frame_in(Duration::from_secs(2));
            }
            let room = self.room;
            let p = self.frame.palette;
            let text = self.frame.tr(message);
            let paused = self.pages.drawings.paused;
            let resume = self.frame.tr("Resume");
            let label = self.frame.faces.regular.wrap(
                text,
                14. * self.frame.scene.text_scale,
                (room.w - 20.).max(1.),
            );
            let h = self
                .frame
                .faces
                .regular
                .label(&label, 14., 0)
                .measure_in(self.frame.scene)
                .height;
            let panel = room.band(0., h + 20. + if paused { BUTTON + 6. } else { 0. });
            self.frame.clipped(room, |frame| {
                frame
                    .scene
                    .inert(panel, |s| s.quad(panel, 8., ink(p.raised)));
                frame.line(
                    panel.at(10., 10., panel.w - 20., h),
                    &label,
                    14.,
                    p.text,
                    false,
                    Align::Start,
                );
                if paused {
                    let button = panel.at(10., h + 16., frame.button_width(resume), BUTTON);
                    let key = self.pages.page.targets.register(
                        Kind::Resume,
                        "",
                        None,
                        Area {
                            rect: button,
                            ..Default::default()
                        },
                    );
                    frame.button(button, resume, self.pages.action(key), true);
                }
            });
        }
        let page = &mut self.pages.page;
        page.input
            .finish(&page.targets, &mut self.pages.delivery, self.frame.scene);
        page.targets.finish(embedded && page.menu.is_open());
        page.controls.finish(&page.targets);
        page.observers.finish(&mut self.pages.delivery);
        self.pages
            .delivery
            .flush(self.pages.shown.as_ref(), self.link);
        self.pages.canvases.composed();
    }
}

impl Frame<'_> {
    /// Settings calls this outside the height-limited cards. A card can be no taller than its
    /// chooser button; the popup must use the viewport, never the card's clipping rectangle.
    pub(in crate::native) fn embedded_over(&mut self, view: &View, pages: &mut Pages, room: Rect) {
        if pages.page.menu.anchor.is_none() && pages.page.controls.expanded.is_none() {
            return;
        }
        let Some(root) = pages.page.tree.clone() else {
            return;
        };
        expanded(self, &pages.page.controls, &pages.page.plan, &root, room);
        let Some((slot, anchor)) = pages.page.menu.anchor else {
            return;
        };
        let Some(node) = find(&root, 0, &pages.page.plan, slot) else {
            return;
        };
        menu::popup(self, pages, view, node, anchor, self.scene.visible(room));
        pages.page.targets.finish(false);
    }
}

/// A reduced-motion touch reveals the entire label without relaying out its siblings.
fn expanded(frame: &mut Frame<'_>, controls: &Controls, plan: &Plan, root: &Node, room: Rect) {
    let Some((slot, anchor)) = controls.expanded else {
        return;
    };
    let room = frame.scene.visible(room).inset(4., 4.);
    if !visible(room.intersect(anchor)) || room.w <= 16. || room.h <= 16. {
        return;
    }
    let (text, (size, colour, bold)) = match find(root, 0, plan, slot) {
        Some(Node::Text {
            text, tone, size, ..
        }) => (text, layout::words(frame.palette, *tone, *size)),
        Some(Node::Button { label, .. }) => (label, (14., frame.palette.text, false)),
        Some(Node::Toggle { label, .. }) => (label, (15., frame.palette.text, false)),
        _ => return,
    };
    let face = if bold {
        &frame.faces.bold
    } else {
        &frame.faces.regular
    };
    let anchor = frame.scene.visible(anchor);
    let width = anchor.w.max(160.).min(room.w - 16.);
    let placement = PopupPlacement {
        side: PopupSide::Below,
        align: Align::Start,
        gap: 4.,
    };
    let mut words = face.wrap(text, size * frame.scene.text_scale, width);
    let height = face
        .label(&words, size, 0)
        .measure_at_height(frame.scene, room.h - 16.)
        .height
        + 16.;
    if width < room.w - 16. && placement.place(anchor, (width + 16., height), room).h < height {
        words = face.wrap(text, size * frame.scene.text_scale, room.w - 16.);
    }
    let theme = frame.tooltip_theme(8.);
    Tooltip::new(anchor, text, placement, (8., 8.), &theme)
        .label(face.label(&words, size, ink(colour)))
        .paint(frame.scene, room);
}

fn find<'a>(node: &'a Node, slot: usize, plan: &Plan, wanted: usize) -> Option<&'a Node> {
    if slot == wanted {
        return Some(node);
    }
    let first = plan.cell(slot).first;
    node.children()
        .iter()
        .enumerate()
        .find_map(|(i, child)| find(child, first + i, plan, wanted))
}

#[test]
fn mixed_guest_layer_blends_its_overlapping_children_only_once() {
    use super::tests::{DESKTOP, PAGE, PHONE, capture, host, node, plugin, region, replace};
    use serde_json::json;
    // The title and drawing are opaque before the whole panel is faded. No green panel
    // (or red canvas beneath the drawing) may show through their fully covered pixels.
    let tree = |alpha: u16| {
        node(
            json!({"k":"box","style":{"background":"accent","padding":8},"children":[
                {"k":"box","id":"layer","observe":["press"],"style":{"background":"success","width":{"unit":"px","value":310},"height":{"unit":"px","value":170},"padding":12,"opacity":alpha},"children":[
                    {"k":"text","text":"Ink","size":42,"tone":"figure"},
                    {"k":"canvas","id":"paint","style":{"at":[0,60000],"width":{"unit":"px","value":170},"height":{"unit":"px","value":74}}},
                    {"k":"box","id":"vector","style":{"at":[94000,72000],"width":{"unit":"px","value":106},"height":{"unit":"px","value":50}},"children":[
                        {"k":"drawing","width":106,"height":50,"shapes":[{"path":"M0 0H106V50H0Z","fill":"text"}]}
                    ]},
                    {"k":"box","id":"nested","style":{"at":[224000,72000],"background":"danger","width":{"unit":"px","value":50},"height":{"unit":"px","value":50},"opacity":5000}}
                ]}
            ]}),
        )
    };
    for size in [DESKTOP, PHONE] {
        let mut h = host(tree(10000), size);
        h.app_mut()
            .pages
            .canvases
            .publish((&plugin(), PAGE, "paint"), 1, 1, [255, 0, 0, 255]);
        h.frame();
        let palette = h.app().palette();
        let ground = ink(palette.receive);
        let panel = region(&h, Role::Button, "layer");
        let canvas = region(&h, Role::Image, "paint");
        let vector = region(&h, Role::Group, "vector");
        let nested = region(&h, Role::Group, "nested");
        let at = |x: f32, y: f32| y as usize * size.0 as usize + x as usize;
        let pixels = h.pixels();
        let glyph = (0..55)
            .flat_map(|dy| {
                (0..120).map(move |dx| at(panel.x + 12. + dx as f32, panel.y + 12. + dy as f32))
            })
            .find(|&i| pixels[i] & 0xffffff == ink(palette.text))
            .expect("fully covered title ink");
        let over_canvas = at(vector.x + 20., vector.y + 20.);
        assert!(canvas.contains(vector.x + 20., vector.y + 20.));
        let samples = [
            glyph,
            at(panel.x + 270., panel.y + 30.),
            at(canvas.x + 20., canvas.y + 20.),
            over_canvas,
            at(nested.x + 20., nested.y + 20.),
        ];
        let full = samples.map(|i| pixels[i] & 0xffffff);
        assert_eq!(
            &full[..4],
            &[
                ink(palette.text),
                ink(palette.good),
                0xff0000,
                ink(palette.text)
            ]
        );
        let half = |actual: u32, front: u32, back: u32| {
            for shift in [0, 8, 16] {
                let a = (actual >> shift) & 255;
                let f = (front >> shift) & 255;
                let b = (back >> shift) & 255;
                assert!(
                    a.abs_diff((f + b) / 2) <= 1,
                    "{actual:06x} is not half {front:06x} over {back:06x}"
                );
            }
        };
        half(full[4], ink(palette.bad), ink(palette.good));
        replace(&mut h, tree(5000));
        let faded = h.pixels();
        for (i, opaque) in samples.into_iter().zip(full) {
            half(faded[i] & 0xffffff, opaque, ground);
        }
        capture(&mut h, "opacity", size);
        replace(&mut h, tree(0));
        let hidden = h.pixels();
        for i in samples {
            assert_eq!(hidden[i] & 0xffffff, ground);
        }
        h.click(panel.x + 270., panel.y + 30.);
        assert!(matches!(h.app().pages.said().last(),Some(Event::Press{id}) if id=="layer"));
    }
}
