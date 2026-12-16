use keyboard_types::{
    Key,
    NamedKey,
};
use ragnarok::{
    Area,
    CursorPoint,
    EventsMeasurer,
    PotentialEvents,
};

use crate::{
    data::Interactive,
    element::EventMeasurementContext,
    events::{
        data::MouseButton,
        emittable::EmmitableEvent,
        name::EventName,
        platform::{
            KeyboardEventName,
            MouseEventName,
            PlatformEvent,
        },
    },
    node_id::NodeId,
    tree::Tree,
};

pub struct EventsMeasurerAdapter<'a> {
    pub tree: &'a mut Tree,
    pub scale_factor: f64,
}

impl EventsMeasurerAdapter<'_> {
    fn has_listener(&self, node_id: &NodeId, name: &EventName) -> bool {
        self.tree
            .elements
            .get(node_id)
            .and_then(|element| element.events_handlers())
            .is_some_and(|handlers| handlers.contains_key(name))
    }

    fn keyboard_scroll_fallback(&self, focused: NodeId, key: &Key) -> Option<NodeId> {
        // Use the scroll fallback only when no element has focus.
        if focused != NodeId::ROOT {
            return None;
        }
        match key {
            Key::Named(
                NamedKey::ArrowUp
                | NamedKey::ArrowDown
                | NamedKey::ArrowLeft
                | NamedKey::ArrowRight
                | NamedKey::PageUp
                | NamedKey::PageDown
                | NamedKey::Home
                | NamedKey::End,
            ) => self.tree.last_pressed_scrollable.filter(|node| {
                self.has_listener(node, &EventName::KeyDown)
                    && self
                        .tree
                        .layout
                        .get(node)
                        .is_some_and(|layout| !layout.hidden)
            }),
            _ => None,
        }
    }
}

impl EventsMeasurer for EventsMeasurerAdapter<'_> {
    type Key = NodeId;
    type Name = EventName;
    type Source = PlatformEvent;
    type Emmitable = EmmitableEvent;

    fn get_listeners_of(&self, name: &Self::Name) -> impl Iterator<Item = &Self::Key> {
        self.tree
            .listeners
            .get(name)
            .map(|l| l.iter())
            .unwrap_or_else(|| [].iter())
    }

    fn is_listening_to(&self, key: &Self::Key, name: &Self::Name) -> bool {
        // Keep the KeyDown target when only an ancestor listens for the bubbled event.
        let listening = if *name == EventName::KeyDown {
            std::iter::successors(Some(*key), |node| self.tree.parents.get(node).copied())
                .any(|node| self.has_listener(&node, name))
        } else {
            self.tree
                .listeners
                .get(name)
                .is_some_and(|listeners| listeners.contains(key))
        };
        // Patch (Peersus): Ragnarok checks this on the focused target before it dispatches an unlocated
        // key/IME event. Global navigation and spatial listeners keep their normal path.
        listening
            && (!matches!(name, EventName::KeyDown | EventName::KeyUp | EventName::ImePreedit)
                || self.tree.focus_input_is_visible(*key))
    }

    fn get_layers(&self) -> impl Iterator<Item = (&i16, impl Iterator<Item = &Self::Key>)> {
        self.tree
            .layers
            .iter()
            .map(|(layer, nodes)| (layer, nodes.iter()))
    }

    fn is_point_inside(&self, key: &Self::Key, cursor: CursorPoint) -> bool {
        let Some(layout_node) = self.tree.layout.get(key) else {
            return false;
        };

        if layout_node.hidden {
            return false;
        }

        if !layout_node.visible_area().contains(cursor.to_f32()) {
            return false;
        }

        let Some(element) = self.tree.elements.get(key) else {
            return false;
        };

        // Make sure the cursor is inside the element
        if !element.is_point_inside(EventMeasurementContext {
            cursor,
            layout_node,
            scale_factor: self.scale_factor,
        }) {
            return false;
        }

        let effect_state = self.tree.effect_state.get(key);

        if let Some(effect_state) = effect_state {
            // Make sure the cursor is inside all the inherited clips of the element
            for node_id in effect_state.clips.iter() {
                let element = self.tree.elements.get(node_id).unwrap();
                let layout_node = self.tree.layout.get(node_id).unwrap();
                if !element.is_point_inside(EventMeasurementContext {
                    cursor,
                    layout_node,
                    scale_factor: self.scale_factor,
                }) {
                    return false;
                }
            }
        }

        true
    }

    fn is_node_parent_of(&self, key: &Self::Key, parent: Self::Key) -> bool {
        let mut head = Some(key);
        while let Some(id) = head.take() {
            if let Some(parent_id) = self.tree.parents.get(id) {
                if *parent_id == parent {
                    return true;
                }

                head = Some(parent_id)
            }
        }
        false
    }

    fn is_node_transparent(&self, key: &Self::Key) -> bool {
        let element = self.tree.elements.get(key).unwrap();
        element.is_transparent()
    }

    fn is_node_interactive(&self, key: &Self::Key) -> bool {
        self.tree
            .effect_state
            .get(key)
            .map(|effect_state| effect_state.interactive == Interactive::Yes)
            .unwrap_or(true)
    }

    fn try_area_of(&self, key: &Self::Key) -> Option<Area> {
        self.tree
            .layout
            .get(key)
            .map(|layout| layout.visible_area())
    }

    fn prepare_potential_events(
        &mut self,
        source_events: &[PlatformEvent],
        potential_events: &mut PotentialEvents<NodeId, EventName, PlatformEvent>,
    ) {
        let [mouse_downs, key_downs] =
            potential_events.get_disjoint_mut([&EventName::MouseDown, &EventName::KeyDown]);
        let mut key_downs = key_downs.into_iter().flatten();

        for source in source_events {
            match source {
                PlatformEvent::Mouse {
                    name: MouseEventName::MouseDown,
                    button: Some(MouseButton::Left),
                    ..
                } => {
                    self.tree.last_pressed_scrollable = mouse_downs
                        .as_deref()
                        .and_then(|hits| hits.iter().rev().find(|hit| &hit.source_event == source))
                        .and_then(|hit| self.tree.effect_state.get(&hit.node_key))
                        .and_then(|effect| {
                            // Start with the innermost scrollable on the hit path.
                            effect
                                .scrollables
                                .iter()
                                .rev()
                                .copied()
                                .find(|node| self.has_listener(node, &EventName::KeyDown))
                        });
                }
                PlatformEvent::Keyboard {
                    name: KeyboardEventName::KeyDown,
                    key,
                    ..
                } => {
                    if let Some(event) = key_downs.next()
                        && let Some(target) = self.keyboard_scroll_fallback(event.node_key, key)
                    {
                        debug_assert_eq!(event.node_key, NodeId::ROOT);
                        event.node_key = target;
                    }
                }
                _ => {}
            }
        }
    }

    fn new_emmitable_event(
        &self,
        key: Self::Key,
        name: Self::Name,
        source: Self::Source,
        area: Option<Area>,
    ) -> Self::Emmitable {
        EmmitableEvent::new(key, name, source, area, self.scale_factor)
    }
}
