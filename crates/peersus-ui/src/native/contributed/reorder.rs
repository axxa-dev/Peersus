//! Reordering uses original, unshifted spans. Only siblings observing reorder participate.
use super::*;
use xen_kit::motion::Slide;

struct Row {
    id: Rc<str>,
    parent: usize,
    slot: usize,
    top: f32,
    height: f32,
}
struct Drag {
    id: Rc<str>,
    from: f32,
    at: f32,
    until: Option<Instant>,
}
struct Shift {
    start: Instant,
    from: f32,
    to: f32,
    value: f32,
}
#[derive(Default)]
pub(super) struct Order {
    current: Vec<Row>,
    previous: Vec<Row>,
    drag: Option<Drag>,
    offsets: HashMap<Rc<str>, f32>,
    slides: HashMap<Rc<str>, Shift>,
}

impl Order {
    pub fn begin(&mut self, now: Instant) {
        std::mem::swap(&mut self.current, &mut self.previous);
        self.current.clear();
        if self
            .drag
            .as_ref()
            .and_then(|d| d.until)
            .is_some_and(|until| now >= until)
        {
            self.drag = None;
        }
        self.offsets.clear();
        let Some(drag) = &self.drag else {
            self.slides.clear();
            return;
        };
        let Some(moved) = self.previous.iter().find(|r| r.id == drag.id) else {
            self.drag = None;
            return;
        };
        let mut rows = self.previous.iter().filter(|r| r.parent == moved.parent);
        let Some(first) = rows.next() else {
            return;
        };
        let mut last = first;
        let mut gap = f32::INFINITY;
        for row in rows {
            gap = gap.min((row.top - last.top - last.height).max(0.));
            last = row;
        }
        let mut top = first.top;
        let mut placed = false;
        for row in self
            .previous
            .iter()
            .filter(|r| r.parent == moved.parent && r.id != drag.id)
        {
            if !placed && drag.at < row.top + row.height / 2. {
                self.offsets.insert(moved.id.clone(), top - moved.top);
                placed = true;
                top += moved.height + gap;
            }
            self.offsets.insert(row.id.clone(), top - row.top);
            top += row.height + gap;
        }
        if !placed {
            self.offsets.insert(moved.id.clone(), top - moved.top);
        }
        if drag.until.is_none() {
            self.offsets.insert(moved.id.clone(), drag.at - drag.from);
        }
        self.slides.retain(|id, _| self.offsets.contains_key(id));
    }

    pub fn carried(&self, id: &str) -> bool {
        self.drag.as_ref().is_some_and(|d| &*d.id == id)
    }
    pub fn carrying(&self, id: &str) -> bool {
        self.drag
            .as_ref()
            .is_some_and(|d| &*d.id == id && d.until.is_none())
    }
    pub fn drag(&mut self, id: Rc<str>, from: f32, at: f32) {
        self.drag = Some(Drag {
            id,
            from,
            at,
            until: None,
        });
    }
    pub fn laid(&mut self, id: Rc<str>, parent: usize, slot: usize, rect: Rect) {
        self.current.push(Row {
            id,
            parent,
            slot,
            top: rect.y,
            height: rect.h,
        });
    }

    pub fn shift(&mut self, scene: &mut Scene<Action>, id: &str, reduced: bool) -> f32 {
        let Some((key, &to)) = self.offsets.get_key_value(id) else {
            return 0.;
        };
        let now = scene.now();
        let instant = reduced || self.carrying(id);
        let slide = self.slides.entry(key.clone()).or_insert(Shift {
            start: now,
            from: 0.,
            to,
            value: 0.,
        });
        if slide.to != to {
            slide.from = slide.value;
            slide.to = to;
            slide.start = now;
        }
        if instant || slide.from == to {
            slide.value = to;
        } else {
            // The whole row (including its hits) moves, not just a painted marker.
            let t = scene.entrance(slide.start, Slide::default().timing.duration);
            slide.value = to + (slide.from - to) * (1. - t);
        }
        slide.value
    }
    pub fn release(&mut self, y: f32, cancel: bool, now: Instant, out: &mut Delivery) {
        let Some(drag) = &mut self.drag else {
            return;
        };
        drag.until = now.checked_add(Duration::from_millis(1500));
        drag.at = if cancel { drag.from } else { y };
        if cancel {
            return;
        }
        let Some(moved) = self.current.iter().find(|row| row.id == drag.id) else {
            return;
        };
        let rows = self.current.iter().filter(|r| r.parent == moved.parent);
        let next = rows
            .clone()
            .skip_while(|r| r.id != drag.id)
            .nth(1)
            .map(|r| &r.id);
        let before = rows
            .filter(|r| r.id != drag.id)
            .find(|r| y < r.top + r.height / 2.)
            .map(|r| &r.id);
        if next != before {
            out.emit(Event::Reorder {
                id: drag.id.to_string(),
                before: before.map(ToString::to_string),
            });
        }
    }
    pub fn finish(&mut self, scene: &mut Scene<Action>) {
        // A lifted row paints last. Landing and list-change detection still use document order.
        self.current.sort_unstable_by_key(|row| row.slot);
        let Some(drag) = &self.drag else {
            return;
        };
        let order = |r: &Row| (r.parent, r.id.clone());
        if !self.current.iter().any(|r| r.id == drag.id)
            || drag.until.is_some()
                && !self
                    .current
                    .iter()
                    .map(order)
                    .eq(self.previous.iter().map(order))
        {
            self.drag = None;
            self.slides.clear();
            scene.request_frame_in(Duration::ZERO);
        } else if let Some(until) = drag.until {
            scene.request_frame_in(until.saturating_duration_since(scene.now()));
        }
    }
}

#[test]
fn replacing_siblings_while_dragging_retires_their_slides() {
    use super::tests::{DESKTOP, centre, host, node, region, replace};
    use serde_json::json;
    use xen::Pointer;
    let tree = |id: &str| {
        let row = |id: &str| {
            json!({"k":"box", "id":id, "observe":["press", "reorder"],
            "style":{"width":{"unit":"px","value":260}, "height":{"unit":"px","value":56}}})
        };
        node(json!({"k":"column", "children":[row(id),row("held")]}))
    };
    let mut h = host(tree("original"), DESKTOP);
    let (x, y) = centre(region(&h, Role::Button, "held"));
    h.press(Pointer::Mouse, x, y);
    h.move_to(Pointer::Mouse, x, y - 70.);
    h.frame();
    for sibling in ["second", "third", "last"] {
        replace(&mut h, tree(sibling));
        h.frame();
        let order = &h.app().pages.page.input.order;
        assert!(order.carrying("held"));
        assert!(order.slides.contains_key(sibling));
        assert_eq!(order.slides.len(), 2);
    }
    h.leave(Pointer::Mouse, x, y - 70.);
}
