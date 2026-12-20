//! Each embedded page has its own captive inputs, canvas readers and event addresses. Pages in one card
//! share just their scrolling area, which cannot grow beyond the application's maximum.
use super::*;
use crate::native::contributed::Pages;
use peersus_api::contributions::Placement;

pub(super) const HEIGHT: f32 = 560.;

struct PageSlot {
    drawn: bool,
    /// Width, text scale and measured height while clipped. Never a source of
    /// trusted content: a draw still mounts and validates the incoming tree.
    measured: Option<(f32, f32, f32)>,
    visible: Rect,
    plugin: PluginId,
    page: String,
    instance: u16,
    state: Pages,
}

#[derive(Default)]
pub(super) struct Embedded {
    activity: Option<tokio::sync::watch::Receiver<link::Activity>>,
    focused: Option<bool>,
    slots: Vec<PageSlot>,
    scrolls: HashMap<PluginId, Viewport>,
    next: u16,
    active: Option<u16>,
    dirty: bool,
    invalid: BTreeSet<PluginId>,
}
impl State {
    pub(in crate::native) fn guest_bar(
        &mut self,
        instance: u16,
        index: u16,
        axis: xen::ScrollAxis,
        event: Event,
    ) -> bool {
        self.pages
            .slots
            .iter_mut()
            .find(|slot| slot.instance == instance)
            .is_some_and(|slot| slot.state.bar(index, axis, event))
    }
}

fn route(instance: u16, index: u16) -> Action {
    target(Act::Guest(instance, index))
}

impl Embedded {
    pub(super) fn platform(&mut self, platform: &link::Platform) {
        self.activity.clone_from(&platform.activity);
        for slot in &mut self.slots {
            slot.state.activity(self.activity.clone());
        }
    }

    pub(super) fn focus(&mut self, focused: bool) -> bool {
        self.focused = Some(focused);
        let mut changed = false;
        for slot in &mut self.slots {
            changed |= slot.state.focus_changed(focused);
        }
        changed
    }

    pub(super) fn over(&mut self, frame: &mut Frame<'_>, view: &View, room: Rect) {
        for slot in self
            .slots
            .iter_mut()
            .filter(|slot| slot.visible.w > 0. && slot.visible.h > 0.)
        {
            frame.embedded_over(view, &mut slot.state, room);
        }
    }

    pub(super) fn wheel(
        &mut self,
        instance: u16,
        index: u16,
        point: (f32, f32),
        delta: (f32, f32),
        precise: bool,
        link: Option<&Link>,
    ) -> bool {
        self.slots
            .iter_mut()
            .find(|slot| slot.instance == instance && slot.visible.contains(point.0, point.1))
            .is_some_and(|slot| slot.state.wheel(index, point, delta, precise, link))
    }

    pub(super) fn raw_touch(
        &mut self,
        id: u64,
        phase: peersus_api::elements::PointerPhase,
        point: (f32, f32),
        link: Option<&Link>,
    ) -> bool {
        self.slots
            .iter_mut()
            .rev()
            .filter(|slot| slot.visible.w > 0. && slot.visible.h > 0.)
            .any(|slot| slot.state.raw_touch(id, phase, point, link))
    }

    pub(super) fn back(&mut self, cx: &mut Cx<'_>) -> bool {
        self.slots
            .iter_mut()
            .rev()
            .filter(|slot| slot.visible.h > 0.)
            .any(|slot| slot.state.back(cx))
    }

    pub(super) fn drop_wanted(&self, (x, y): (f32, f32), link: Option<&Link>) -> bool {
        self.slots
            .iter()
            .rev()
            .find(|slot| slot.visible.contains(x, y))
            .is_some_and(|slot| slot.state.drop_wanted(link))
    }

    pub(super) fn dropped(
        &mut self,
        paths: &[PathBuf],
        (x, y): (f32, f32),
        cx: &mut Cx<'_>,
    ) -> bool {
        self.slots
            .iter_mut()
            .rev()
            .find(|slot| slot.visible.contains(x, y))
            .is_some_and(|slot| slot.state.dropped(paths, cx))
    }

    pub(super) fn changed(&mut self) {
        self.dirty = true;
    }

    pub(super) fn prepare(&mut self, view: &View, cards: &cards::Cards, owner: &Owner) {
        if !std::mem::take(&mut self.dirty) {
            return;
        }
        let mut previous = std::mem::take(&mut self.slots);
        self.invalid.clear();
        for (plugin, page) in crate::navigation::pages_here(view, Placement::Settings) {
            if !cards.includes(view, &plugin.id) {
                continue;
            }
            let known = previous
                .iter()
                .position(|slot| slot.plugin == plugin.id && slot.page == page.id);
            let slot = if let Some(index) = known {
                let mut slot = previous.swap_remove(index);
                slot.measured = None;
                slot
            } else {
                if self.slots.len() + previous.len() >= usize::from(u16::MAX) {
                    self.invalid.insert(plugin.id.clone());
                    continue;
                }
                while previous
                    .iter()
                    .chain(&self.slots)
                    .any(|s| s.instance == self.next)
                {
                    self.next = self.next.wrapping_add(1);
                }
                let instance = self.next;
                self.next = self.next.wrapping_add(1);
                let mut state = Pages::default();
                state.route(route, instance);
                state.activity(self.activity.clone());
                if let Some(focused) = self.focused {
                    state.focus_changed(focused);
                }
                if let Some(redraw) = &owner.redraw {
                    state.canvases.mounted(redraw.clone());
                }
                PageSlot {
                    plugin: plugin.id.clone(),
                    page: page.id.clone(),
                    instance,
                    state,
                    drawn: false,
                    measured: None,
                    visible: Rect::default(),
                }
            };
            self.slots.push(slot);
        }
        for mut slot in previous {
            slot.state.away();
        }
        self.scrolls
            .retain(|id, _| self.slots.iter().any(|slot| &slot.plugin == id));
    }

    #[cfg(test)]
    pub(super) fn said(&self, page: &str) -> Option<&[peersus_api::elements::Event]> {
        self.slots
            .iter()
            .find(|slot| slot.page == page)
            .map(|slot| slot.state.said())
    }

    pub(super) fn finish(&mut self) {
        for slot in &mut self.slots {
            if !std::mem::take(&mut slot.drawn) {
                slot.state.suspend();
                if self.active == Some(slot.instance) {
                    self.active = None;
                }
                slot.visible = Rect::default();
            }
        }
    }

    pub(super) fn away(&mut self) {
        for mut slot in self.slots.drain(..) {
            slot.state.away();
        }
        self.active = None;
        self.scrolls.clear();
        self.dirty = true;
    }

    pub(super) fn event(
        &mut self,
        instance: u16,
        index: u16,
        event: Event,
        link: Option<&Link>,
    ) -> bool {
        let Some(slot) = self
            .slots
            .iter_mut()
            .find(|slot| slot.instance == instance && slot.visible.w > 0. && slot.visible.h > 0.)
        else {
            return false;
        };
        let handled = slot.state.event(index, event, link);
        if handled && (slot.state.editor().is_some() || matches!(event, Event::Press)) {
            self.active = Some(instance);
        }
        handled
    }

    pub(super) fn key(&mut self, key: &Keystroke<'_>, link: Option<&Link>) -> bool {
        let mut candidates = self
            .slots
            .iter_mut()
            .filter(|slot| slot.visible.h > 0. && slot.visible.w > 0.);
        let current = if let Some(active) = self.active {
            candidates.find(|slot| slot.instance == active)
        } else {
            let first = candidates.next();
            if candidates.next().is_some() {
                return false;
            }
            first
        };
        current.is_some_and(|slot| slot.state.key(key, link))
    }

    pub(super) fn editor(&mut self) -> Option<(Act, &mut Editor)> {
        let slot = self
            .slots
            .iter_mut()
            .find(|slot| Some(slot.instance) == self.active)?;
        let (Action::Manage(act), editor) = slot.state.editor()? else {
            return None;
        };
        Some((act, editor))
    }
    pub(super) fn scroll(&mut self, index: Item, event: Event, view: &View) -> bool {
        index
            .resolve(&view.plugins)
            .and_then(|plugin| self.scrolls.get_mut(&plugin.id))
            .is_some_and(|scroll| scroll.input(event))
    }

    pub(super) fn body(
        &mut self,
        frame: &mut Frame<'_>,
        flow: &mut Flow,
        view: &View,
        owner: &Owner,
        index: usize,
    ) {
        let Some(info) = view.plugins.get(index) else {
            return;
        };
        if self.invalid.contains(&info.id) {
            flow.gap(8.);
            frame.words(
                flow,
                frame.tr(cards::INVALID),
                13.,
                frame.palette.bad,
                false,
            );
        }
        let mut measured = draw::measured(flow.w);
        let mut paint = |frame: &mut Frame<'_>, column: &mut Flow| {
            let mut first = true;
            for slot in self.slots.iter_mut().filter(|slot| slot.plugin == info.id) {
                if !first {
                    column.gap(12.);
                }
                first = false;
                let start = column.y;
                let scale = frame.scene.text_scale;
                if !column.draw
                    && let Some((width, text, height)) = slot.measured
                    && (width, text) == (column.w, scale)
                {
                    column.take(height);
                    continue;
                }
                frame.embedded(
                    view,
                    column,
                    &info.id,
                    &slot.page,
                    &mut slot.state,
                    owner.link.as_ref(),
                );
                slot.measured = (!column.draw).then_some((column.w, scale, column.y - start));
                slot.drawn |= column.draw;
                if column.draw {
                    slot.visible =
                        frame
                            .scene
                            .visible(Rect::new(column.x, start, column.w, column.y - start));
                }
                if column.draw && slot.state.editor().is_some() {
                    self.active = Some(slot.instance);
                }
            }
        };
        paint(frame, &mut measured);
        if measured.y <= 0. {
            return;
        }
        flow.gap(12.);
        let area = flow.take(measured.y.min(HEIGHT));
        if flow.draw {
            let scroll = self.scrolls.entry(info.id.clone()).or_default();
            frame.manager_scroll(
                area,
                measured.y,
                scroll,
                Act::Pages(Item::plugin(index, info)),
                paint,
            );
        }
    }
}
