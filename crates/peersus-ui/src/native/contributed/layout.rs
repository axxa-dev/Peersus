//! One bounded layout pass. Siblings occupy contiguous slots; changing the width of a row never
//! remeasures the subtree beneath every sibling. Even the deepest legal tree costs one visit per node.
use super::*;
use peersus_api::{canvas, contributions, elements as api};
use xen::RowFlow;

/// The owner's enrichment is not valid extension input. Check it separately, then check precisely
/// the tree the extension was allowed to write. Never clone an unchecked recursion or unbounded list.
pub(super) fn checked(node: &Node) -> bool {
    #[derive(Default)]
    struct Count {
        nodes: usize,
        bytes: usize,
        fields: usize,
        extras: usize,
        enriched: bool,
    }
    fn walk(node: &Node, depth: usize, count: &mut Count) -> bool {
        count.nodes += 1;
        if count.nodes > api::MAX_NODES
            || depth > api::MAX_DEPTH
            || node.children().len() > api::MAX_NODES
        {
            return false;
        }
        let small =
            |text: &str| text.len() <= 4 * api::MAX_TEXT && !text.chars().any(char::is_control);
        let bytes = match node {
            Node::Box { id, observe, .. } => {
                if observe.len() > 7 {
                    return false;
                }
                id.as_ref().map_or(0, String::len)
            }
            Node::Canvas {
                id, observe, a11y, ..
            } => {
                if observe.len() > 7 || a11y.len() > canvas::MAX_CANVAS_A11Y {
                    return false;
                }
                id.len()
                    + a11y
                        .iter()
                        .map(|item| item.id.len() + item.label.len())
                        .sum::<usize>()
            }
            Node::Text { text, .. } | Node::Tip { text, .. } => text.len(),
            Node::Button { id, label, .. } | Node::Toggle { id, label, .. } => {
                id.len() + label.len()
            }
            Node::Field {
                id,
                placeholder,
                value,
                ..
            } => {
                count.fields += 1;
                if count.fields > 32 {
                    return false;
                }
                id.len() + placeholder.len() + value.len()
            }
            Node::Drawing { layers, shapes, .. } => {
                if layers.len() > api::MAX_PLACED || shapes.len() > api::MAX_SHAPES {
                    return false;
                }
                layers.iter().map(|p| p.id.len()).sum::<usize>()
                    + shapes.iter().map(|s| s.path.len()).sum::<usize>()
            }
            Node::Picture { id, digest, .. } => {
                if let Some(digest) = digest {
                    if digest.len() > 128
                        || digest.parse::<peersus_core::profile::Digest>().is_err()
                    {
                        return false;
                    }
                    count.enriched = true;
                }
                id.len()
            }
            Node::Avatar { device, name, .. } => device.len() + name.len(),
            Node::Icon { name, .. } => name.len(),
            Node::Devices {
                id,
                chosen,
                entries,
                pick,
                ..
            } => {
                if entries.len() > api::MAX_DEVICES || pick.presence.len() > 3 {
                    return false;
                }
                count.enriched |= !entries.is_empty();
                for entry in entries {
                    if entry.device.is_empty()
                        || entry.device.len() > 256
                        || !small(&entry.device)
                        || !small(&entry.name)
                        || entry.statuses.len() > api::MAX_DEVICE_STATUSES
                        || !entry.statuses.iter().all(|s| small(s))
                    {
                        return false;
                    }
                    count.extras += entry.device.len()
                        + entry.name.len()
                        + entry.statuses.iter().map(String::len).sum::<usize>();
                }
                id.len()
                    + chosen.as_ref().map_or(0, String::len)
                    + pick.accepts.as_ref().map_or(0, String::len)
                    + pick
                        .status
                        .as_ref()
                        .map_or(0, |s| s.plugin.len() + s.id.as_ref().map_or(0, String::len))
            }
            Node::Choice {
                id,
                options,
                chosen,
                ..
            }
            | Node::Segments {
                id,
                options,
                chosen,
            } => {
                if options.len() > contributions::MAX_CHOICES {
                    return false;
                }
                id.len()
                    + chosen.len()
                    + options
                        .iter()
                        .map(|o| o.id.len() + o.label.len())
                        .sum::<usize>()
            }
            Node::PullSwitch {
                id,
                options,
                chosen,
                ..
            } => {
                id.len()
                    + chosen.len()
                    + options
                        .iter()
                        .map(|o| o.id.len() + o.label.len())
                        .sum::<usize>()
            }
            Node::Interval { id, .. } => id.len(),
            Node::Divider | Node::Row { .. } | Node::Column { .. } => 0,
        };
        // MAX_BYTES is enforced on the wire by the owner; do not reserialize normalized defaults or
        // count the owner's device rows and picture digests against the extension's JSON allowance.
        count.bytes += bytes;
        count.bytes <= api::MAX_BYTES
            && count.extras <= 8 * api::MAX_BYTES
            && node.children().iter().all(|n| walk(n, depth + 1, count))
    }
    fn strip(node: &mut Node) {
        match node {
            Node::Devices { entries, .. } => entries.clear(),
            Node::Picture { digest, .. } => *digest = None,
            _ => {}
        }
        node.children_mut().iter_mut().for_each(strip);
    }
    let mut count = Count::default();
    if !walk(node, 1, &mut count) {
        return false;
    }
    if !count.enriched {
        return node.validate().is_ok();
    }
    let mut plain = node.clone();
    strip(&mut plain);
    plain.validate().is_ok()
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Room {
    pub width: f32,
    pub height: Option<f32>,
    pub embedded: bool,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Cell {
    pub rect: Rect,
    pub first: usize,
    pub content: (f32, f32),
    pub natural: f32,
    pub reveal: f32,
    pub scroll: bool,
}

#[derive(Default)]
pub(super) struct Plan {
    cells: Vec<Cell>,
    wrapped: Vec<Option<String>>,
    starts: HashMap<usize, (Option<String>, Instant)>,
    cached: Option<(Room, f32, bool)>,
    height: f32,
    used: usize,
}

pub(super) fn words(p: Palette, tone: Tone, size: Option<u8>) -> (f32, Rgb, bool) {
    let (usual, ink) = match tone {
        Tone::Title => (22., p.text),
        Tone::Body => (15., p.text),
        Tone::Muted => (13., p.muted),
        Tone::Figure => (40., p.text),
    };
    (size.map_or(usual, f32::from), ink, tone == Tone::Figure)
}

impl Plan {
    pub fn invalidate(&mut self) {
        self.cached = None;
    }
    pub fn height(&self) -> f32 {
        self.height
    }
    pub fn cell(&self, slot: usize) -> Cell {
        self.cells[slot]
    }
    pub fn text<'a>(&'a self, slot: usize, original: &'a str) -> &'a str {
        self.wrapped[slot].as_deref().unwrap_or(original)
    }

    pub fn measure(&mut self, frame: &mut Frame<'_>, node: &Node, room: Room, view: &View) {
        let cached = (room, frame.scene.text_scale, view.settings.reduced_motion);
        if self.cached == Some(cached) {
            return;
        }
        self.cached = Some(cached);
        self.used = 0;
        self.reserve(1);
        let shares = style_of(node)
            .is_some_and(|s| matches!(s.height, Length::Flex(_) | Length::Percent(_)));
        let outer_scroll = !room.embedded && shares && style_of(node).is_some_and(|s| s.scroll);
        let height = room.height.filter(|_| shares && !outer_scroll);
        let mut layout = Layout {
            plan: self,
            frame,
            view,
        };
        let root = layout.place(0, node, (room.width.max(0.), height), outer_scroll);
        self.height = if room.embedded && shares {
            EMBEDDED_HEIGHT
        } else {
            root.h
        };
        self.starts.retain(|slot, _| *slot < self.used);
        self.wrapped.truncate(self.used);
        self.cells.truncate(self.used);
    }

    fn reserve(&mut self, count: usize) -> usize {
        let start = self.used;
        self.used += count;
        if self.cells.len() < self.used {
            self.cells.resize(self.used, Cell::default());
            self.wrapped.resize_with(self.used, || None);
        }
        start
    }
}

struct Layout<'a, 'b> {
    plan: &'a mut Plan,
    frame: &'a mut Frame<'b>,
    view: &'a View,
}

type Space = (f32, Option<f32>);

impl Layout<'_, '_> {
    fn label(
        &mut self,
        slot: usize,
        text: &str,
        width: f32,
        style: (f32, bool, Option<u8>, LineOverflow),
    ) -> (f32, f32) {
        let (size, bold, lines, overflow) = style;
        let face = if bold {
            &self.frame.faces.bold
        } else {
            &self.frame.faces.regular
        };
        let shown = laid(
            face,
            text,
            size * self.frame.scene.text_scale,
            width.max(1.),
            lines,
            overflow,
        );
        let measured = face.label(&shown, size, 0).measure_in(self.frame.scene);
        if let std::borrow::Cow::Owned(text) = shown {
            self.plan.wrapped[slot] = Some(text);
        }
        let w = if overflow == LineOverflow::Glide || self.plan.wrapped[slot].is_some() {
            width
        } else {
            measured.width.min(width)
        };
        (w, measured.height)
    }

    fn place(&mut self, slot: usize, node: &Node, space: Space, outer_scroll: bool) -> Rect {
        let first = self.plan.reserve(node.children().len());
        let mut cell = Cell {
            first,
            reveal: 1.,
            ..Cell::default()
        };
        self.plan.wrapped[slot] = None;
        let width = space.0;
        let mut revealing = false;
        let size = match node {
            Node::Column { children } | Node::Row { children } => {
                let row = matches!(node, Node::Row { .. });
                let w = if row {
                    cell_width(
                        width,
                        children.iter().filter(|child| !floats(child)).count(),
                    )
                } else {
                    width
                };
                let mut h = 0_f32;
                for (column, (i, child)) in children
                    .iter()
                    .enumerate()
                    .filter(|(_, child)| !floats(child))
                    .enumerate()
                {
                    let item = self.place(first + i, child, (w, None), false);
                    let rect = &mut self.plan.cells[first + i].rect;
                    if row {
                        rect.x = (w + ROW_GAP) * column as f32;
                        h = h.max(item.h);
                    } else {
                        if column > 0 {
                            h += COLUMN_GAP;
                        }
                        rect.y = h;
                        h += item.h;
                    }
                }
                for (i, child) in children
                    .iter()
                    .enumerate()
                    .filter(|(_, child)| floats(child))
                {
                    self.place(first + i, child, (width, Some(h)), false);
                    let [x, y] = style_of(child).and_then(|s| s.at).unwrap_or_default();
                    let rect = &mut self.plan.cells[first + i].rect;
                    rect.x = x as f32 / 1000.;
                    rect.y = y as f32 / 1000.;
                }
                (width, h)
            }
            Node::Interval { child, .. } | Node::Tip { child, .. } => {
                let child = self.place(first, child, space, outer_scroll);
                (child.w, child.h)
            }
            Node::Text {
                text,
                tone,
                size,
                lines,
                overflow,
            } => {
                let (size, _, bold) = words(self.frame.palette, *tone, *size);
                self.label(slot, text, width, (size, bold, *lines, *overflow))
            }
            Node::Button {
                label, overflow, ..
            } => {
                let (w, h) = self.label(
                    slot,
                    label,
                    (width - 26.).max(0.),
                    (14., false, None, *overflow),
                );
                ((w + 26.).min(width), (h + 10.).max(BUTTON))
            }
            Node::Toggle {
                label, overflow, ..
            } => {
                let (_, h) = self.label(
                    slot,
                    label,
                    (width - SWITCH.0 - SWITCH_GAP).max(0.),
                    (15., false, None, *overflow),
                );
                (width, h.max(SWITCH.1))
            }
            Node::Icon { size, .. } | Node::Avatar { size, .. } => {
                let side = f32::from(*size).min(width);
                (side, side)
            }
            Node::Picture {
                width: w, height, ..
            }
            | Node::Drawing {
                width: w, height, ..
            } => (f32::from(*w).min(width), f32::from(*height)),
            Node::Field { height, .. } => (width, height.map_or(FIELD, f32::from)),
            Node::Divider => (width, 1.),
            Node::Choice {
                options,
                chosen,
                lead,
                ..
            } => {
                let label = options
                    .iter()
                    .find(|o| o.id == *chosen)
                    .map_or("", |o| o.label.as_str());
                let lead = lead.as_deref().map_or(Rect::default(), |child| {
                    self.place(first, child, ((width - 54.).max(0.), None), false)
                });
                (
                    (lead.w
                        + self.frame.width(label, 15., false).ceil()
                        + 46.
                        + if lead.w > 0. { 8. } else { 0. })
                    .min(width),
                    (lead.h + 12.).max(40.),
                )
            }
            Node::Devices { .. } => (
                menu::device_width(self.frame, self.view, node).min(width),
                42.,
            ),
            Node::Segments { .. } => (width, 48.),
            Node::PullSwitch { .. } => (width, xen_kit::Switch::CARRY_HEIGHT),
            Node::Box { style, .. } | Node::Canvas { style, .. } => {
                cell.scroll = style.scroll && !outer_scroll;
                let (size, content) =
                    self.container(style, node.children(), first, space, cell.scroll);
                cell.content = content;
                revealing = style.reveal && !self.view.settings.reduced_motion;
                if revealing {
                    let id = match node {
                        Node::Box { id, .. } => id.as_deref(),
                        Node::Canvas { id, .. } => Some(id.as_str()),
                        _ => None,
                    };
                    let now = self.frame.scene.now();
                    let start = self
                        .plan
                        .starts
                        .entry(slot)
                        .or_insert_with(|| (id.map(str::to_owned), now));
                    if start.0.as_deref() != id {
                        *start = (id.map(str::to_owned), now);
                    }
                    cell.reveal = self
                        .frame
                        .scene
                        .entrance(start.1, Duration::from_millis(220));
                    if cell.reveal < 1. {
                        self.plan.invalidate();
                    }
                }
                size
            }
        };
        if !revealing {
            self.plan.starts.remove(&slot);
        }
        cell.natural = size.1;
        cell.rect = Rect::new(0., 0., size.0, size.1 * cell.reveal);
        self.plan.cells[slot] = cell;
        cell.rect
    }

    fn container(
        &mut self,
        style: &Style,
        children: &[Node],
        first: usize,
        room: Space,
        scroll: bool,
    ) -> ((f32, f32), (f32, f32)) {
        let padding = f32::from(style.padding);
        let gap = f32::from(style.gap);
        let row = style.horizontal;
        let wrap = row && style.wrap;
        let w = match style.width {
            Length::Px(px) => f32::from(px).min(room.0),
            Length::Percent(p) => part(room.0, p),
            _ => room.0,
        };
        let h = match style.height {
            Length::Px(px) => Some(f32::from(px)),
            Length::Percent(p) => room.1.map(|h| part(h, p)),
            Length::Flex(_) => room.1,
            _ => None,
        };
        let inner = (
            (w - 2. * padding).max(0.),
            h.map(|h| (h - 2. * padding).max(0.)),
        );
        let minimum = |child: &Node| {
            style_of(child)
                .is_some_and(|s| (if row { s.height } else { s.width }) == Length::FillMinimum)
        };
        let fit = !wrap && children.iter().any(minimum);
        let whole = if row { Some(inner.0) } else { inner.1 };
        let flex = |child: &Node| {
            if wrap || fit || whole.is_none() {
                None
            } else {
                share(child, row)
            }
        };
        let mut weight = 0.;
        let mut taken = 0.;
        // Wrap measures against the full line, not the sliver at its end. Horizontal scrollers
        // allow a fixed-width child to extend beyond the viewport, unlike ordinary card rows.
        for (count, (i, child)) in children
            .iter()
            .enumerate()
            .filter(|(_, c)| !floats(c))
            .enumerate()
        {
            if count > 0 {
                taken += gap;
            }
            if let Some(n) = flex(child) {
                weight += n;
                continue;
            }
            let available = if row
                && !wrap
                && !scroll
                && !fit
                && !matches!(style_of(child).map(|s| s.width), Some(Length::Percent(_)))
            {
                (inner.0 - taken).max(0.)
            } else {
                inner.0
            };
            let available = if scroll && row && !wrap {
                match style_of(child).map(|s| s.width) {
                    Some(Length::Px(px)) => f32::from(px),
                    _ => available,
                }
            } else {
                available
            };
            let size = self.place(first + i, child, (available, inner.1), false);
            taken += if row { size.w } else { size.h };
        }
        let spare = (whole.unwrap_or(taken) - taken).max(0.);
        let mut wrapped = wrap.then(|| RowFlow::new((0., 0.), inner.0, gap, gap));
        let mut content = (0_f32, 0_f32);
        for (count, (i, child)) in children
            .iter()
            .enumerate()
            .filter(|(_, c)| !floats(c))
            .enumerate()
        {
            if let Some(n) = flex(child) {
                let portion = spare * n / weight;
                let available = if row {
                    (portion, inner.1)
                } else {
                    (inner.0, Some(portion))
                };
                self.place(first + i, child, available, false);
            }
            let r = &mut self.plan.cells[first + i].rect;
            let before = if count == 0 { 0. } else { gap };
            if let Some(flow) = &mut wrapped {
                *r = flow.place(r.w, r.h);
            } else if row {
                (r.x, r.y) = (content.0 + before, 0.);
            } else {
                (r.x, r.y) = (0., content.1 + before);
            }
            content.0 = content.0.max(r.x + r.w);
            content.1 = content.1.max(r.y + r.h);
        }
        let width = if matches!(style.width, Length::Auto | Length::FillMinimum) && !scroll {
            (content.0 + 2. * padding).min(w)
        } else {
            w
        };
        let height = h.unwrap_or(content.1 + 2. * padding);
        let area = Rect::new(0., 0., width, height).inset(padding, padding);
        let free = ((area.w - content.0).max(0.), (area.h - content.1).max(0.));
        for (i, child) in children.iter().enumerate() {
            if floats(child) {
                self.place(first + i, child, (area.w, Some(area.h)), false);
                let [x, y] = style_of(child).and_then(|s| s.at).unwrap_or_default();
                let r = &mut self.plan.cells[first + i].rect;
                r.x = x as f32 / 1000.;
                r.y = y as f32 / 1000.;
            } else {
                let item = &mut self.plan.cells[first + i];
                let r = &mut item.rect;
                if fit && minimum(child) {
                    if row {
                        r.h = content.1;
                        item.natural = content.1;
                    } else {
                        r.w = content.0;
                    }
                }
                if style.center {
                    r.x += if row {
                        free.0 / 2.
                    } else {
                        ((area.w - r.w) / 2.).max(0.)
                    };
                    r.y += if row && !wrap {
                        ((area.h - r.h) / 2.).max(0.)
                    } else {
                        free.1 / 2.
                    };
                }
                if style.bottom {
                    if row && !scroll {
                        r.x += free.0 * if style.center { 0.5 } else { 1. };
                    } else {
                        r.y += free.1 * if style.center { 0.5 } else { 1. };
                    }
                }
            }
        }
        ((width, height), content)
    }
}
