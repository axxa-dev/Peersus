//! Desktop bindings. Recording consumes the keys before the window can run what they used to do.
#[cfg(test)]
mod tests;

use super::super::{
    Action,
    flow::Flow,
    icons,
    room::Cx,
    shell::{Frame, ink},
};
use crate::native::scrollbar::Viewport;
use crate::{
    i18n,
    link::Link,
    view::{self, BindRefusal, BindRow, View},
};
use peersus_api::chord::Chord;
use peersus_core::{config::SettingsPatch, model::Command};
use std::cell::RefCell;
use xen::{
    Align, Description, Editor, Element, Event, KeyValue, Keystroke, NamedKey, Redraw, Role,
    RowFlow,
};

const OUTSIDE: &str = "Also while the window is not in front";
const OUTSIDE_NOTE: &str =
    "The desktop asks you to approve the keys, and may give another key where one is taken.";
const HELP: &str = "A key runs what its row says while the window is in front. Press + and then the keys together to add one, up to three; press a binding to change it, then Backspace to remove it or Escape to leave it.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Outside,
    Help(usize),
    Record(Slot),
}

/// The plus button replaces nothing; a chord button replaces that chord, not its position in a changing list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Slot {
    row: usize,
    replaces: Option<Chord>,
}

fn action(act: Act) -> Action {
    Action::Settings(super::Act::Binds(act))
}

struct DisplayRow {
    title: String,
    keys: Vec<String>,
    help: RefCell<Viewport>,
}

#[derive(Default)]
pub(crate) struct State {
    rows: Vec<BindRow>,
    display: Vec<DisplayRow>,
    language: Option<i18n::Shown>,
    dirty: bool,
    recording: Option<Slot>,
    live: Option<String>,
    refused: Option<String>,
    drawn: bool,
}

impl State {
    pub(in super::super) fn mounted(&mut self, _redraw: Redraw, _link: Option<&Link>) {}

    pub(in super::super) fn refreshed(&mut self, _view: &View, _link: Option<&Link>) {
        // Construct the rows only while the tab is in use.
        self.dirty = true;
    }

    fn prepare(&mut self, view: &View, shown: i18n::Shown) {
        if !std::mem::take(&mut self.dirty) && self.language == Some(shown) {
            return;
        }
        let rows = view::bind_rows(view);
        if let Some(slot) = self.recording {
            // A device can disappear, or another action can take this place while the keys are held.
            let same = self
                .rows
                .get(slot.row)
                .zip(rows.get(slot.row))
                .is_some_and(|(old, new)| {
                    old.target == new.target
                        && slot.replaces.is_none_or(|key| new.chords.contains(&key))
                });
            if !same {
                self.stop();
            }
        }
        if self.rows != rows || self.language != Some(shown) {
            self.display = rows
                .iter()
                .map(|row| DisplayRow {
                    title: row_words(row, shown.language),
                    keys: row.chords.iter().map(ToString::to_string).collect(),
                    help: RefCell::default(),
                })
                .collect();
            self.rows = rows;
        }
        self.language = Some(shown);
    }

    pub(in super::super) fn event(&mut self, act: Act, event: Event, cx: &mut Cx<'_>) -> bool {
        if cfg!(target_os = "android") {
            return false;
        }
        match (act, event) {
            (Act::Help(index), event) => self
                .display
                .get_mut(index)
                .is_some_and(|entry| entry.help.get_mut().input(event)),
            (Act::Outside, Event::Press) if cfg!(target_os = "linux") => {
                let Some(view) = cx.view else { return false };
                cx.ask(Command::PatchSettings {
                    patch: Box::new(SettingsPatch {
                        bindings_outside: Some(!view.settings.bindings_outside),
                        ..Default::default()
                    }),
                });
                true
            }
            (Act::Record(slot), Event::Press) => {
                let Some(row) = self.rows.get(slot.row) else {
                    return false;
                };
                if !slot
                    .replaces
                    .map_or_else(|| !row.full(), |key| row.chords.contains(&key))
                {
                    return false;
                }
                self.refused = None;
                self.live = None;
                self.recording = (self.recording != Some(slot)).then_some(slot);
                true
            }
            _ => false,
        }
    }

    pub(in super::super) fn editor(&mut self) -> Option<(Act, &mut Editor)> {
        None
    }

    /// The root suppresses both in-window and desktop bindings while this is true.
    pub(in super::super) fn recording(&self) -> bool {
        self.recording.is_some()
    }

    pub(super) fn stop(&mut self) {
        self.recording = None;
        self.live = None;
    }

    pub(in super::super) fn key_up(&mut self, key: &Keystroke<'_>) -> bool {
        if !self.recording() {
            return false;
        }
        let held = held_words(key, false);
        let changed = self.live != held;
        self.live = held;
        changed
    }

    pub(in super::super) fn key(&mut self, key: &Keystroke<'_>, cx: &mut Cx<'_>) -> bool {
        let Some(slot) = self.recording else {
            return false;
        };
        let Some(view) = cx.view else {
            self.stop();
            return true;
        };
        let bindings = &view.settings.bindings;
        if key.modifiers.is_empty() {
            match key.key {
                KeyValue::Named(NamedKey::Escape) => {
                    self.stop();
                    return true;
                }
                KeyValue::Named(NamedKey::Backspace | NamedKey::Delete) => {
                    if let Some(chord) = slot.replaces {
                        cx.ask(Command::SetBindings {
                            bindings: view::unbound(bindings, chord),
                        });
                    }
                    self.stop();
                    return true;
                }
                _ => {}
            }
        }
        let Some(chord) = crate::native::chord(key) else {
            self.live = held_words(key, true);
            return true;
        };
        self.stop();
        if slot.replaces == Some(chord) {
            return true;
        }
        let Some(row) = self.rows.get(slot.row) else {
            return true;
        };
        let without = slot.replaces.map(|old| view::unbound(bindings, old));
        match view::rebound(
            without.as_ref().unwrap_or(bindings),
            &self.rows,
            chord,
            &row.target,
        ) {
            Ok(bindings) => cx.ask(Command::SetBindings { bindings }),
            Err(refusal) => {
                let language = i18n::shown(&view.languages).language;
                self.refused = Some(match refusal {
                    BindRefusal::Taken(held) => i18n::format(
                        language,
                        "{chord} already runs {what}.",
                        &[
                            ("chord", &chord.to_string()),
                            ("what", &row_words(&held, language)),
                        ],
                    ),
                    BindRefusal::Full => i18n::format(
                        language,
                        "{what} has three key bindings already.",
                        &[("what", &row_words(row, language))],
                    ),
                });
            }
        }
        true
    }
}

/// The modifiers reported for a key event can precede the event. The key itself settles its own state.
fn held_words(key: &Keystroke<'_>, down: bool) -> Option<String> {
    let mods = key.modifiers;
    let mut held = [mods.control(), mods.alt(), mods.shift(), mods.meta()];
    match key.key {
        KeyValue::Named(NamedKey::Control) => held[0] = down,
        KeyValue::Named(NamedKey::Alt) => held[1] = down,
        KeyValue::Named(NamedKey::Shift) => held[2] = down,
        KeyValue::Named(NamedKey::Meta | NamedKey::Super) => held[3] = down,
        _ => {}
    }
    let mut words = String::new();
    for (on, name) in held.into_iter().zip(["ctrl+", "alt+", "shift+", "super+"]) {
        if on {
            words.push_str(name);
        }
    }
    if words.is_empty() {
        return None;
    }
    words.push('…');
    Some(words)
}

fn row_words(row: &BindRow, language: i18n::Language) -> String {
    let mut title = match &row.from {
        None => i18n::translate(language, &row.label).to_owned(),
        Some(from) => format!("{from}: {}", row.label),
    };
    if let Some(device) = &row.device {
        title.push_str(" (");
        title.push_str(device);
        title.push(')');
    }
    title
}

impl Frame<'_> {
    pub(in super::super) fn settings_binds_in(
        &mut self,
        view: &View,
        flow: &mut Flow,
        state: &mut State,
    ) {
        if cfg!(target_os = "android") {
            return;
        }
        state.prepare(view, self.tab_language(view));
        state.drawn |= flow.draw;
        let palette = self.palette;
        self.section(flow, "KEY BINDINGS");
        let wide = self.form == crate::view::Form::Wide;
        flow.gap(if wide { 14. } else { 10. });
        self.words(flow, self.tr(HELP), 13., palette.muted, false);
        if cfg!(target_os = "linux") {
            flow.gap(14.);
            self.tab_toggle(
                flow,
                OUTSIDE,
                self.tr(OUTSIDE_NOTE),
                view.settings.bindings_outside,
                super::Act::Binds(Act::Outside),
                true,
            );
        }
        if let Some(refused) = &state.refused {
            flow.gap(12.);
            self.words(flow, refused, 13., palette.bad, false);
        }
        for (index, (row, display)) in state.rows.iter().zip(&state.display).enumerate() {
            flow.gap(if wide && index == 0 { 14. } else { 10. });
            self.padded_card(flow, if wide { 14. } else { 16. }, |frame, flow| {
                let top = flow.y;
                let width = flow.w;
                let beside = !wide && width >= 600.;
                if beside {
                    flow.w = width * 0.60;
                }
                frame.words(flow, &display.title, 15., palette.text, !wide);
                if let Some(help) = &row.help {
                    flow.gap(if wide { 6. } else { 5. });
                    let words = if row.from.is_some() {
                        help.as_str()
                    } else {
                        frame.tr(help)
                    };
                    if help.chars().count() > 140 {
                        let area = flow.take(54.);
                        if flow.draw {
                            let label = frame.faces.regular.wrap(words, 13., (area.w - 8.).max(1.));
                            let label = frame.label(&label, 13., palette.muted, false);
                            let height = label.measure_in(frame.scene).height;
                            if height > area.h {
                                frame.scene.describe(
                                    Description::new(Role::List, area)
                                        .name(words)
                                        .target(action(Act::Help(index))),
                                    |scene| {
                                        display.help.borrow_mut().content(
                                            scene,
                                            area,
                                            height,
                                            18.,
                                            action(Act::Help(index)),
                                            |scene, body| {
                                                label.paint(scene, body);
                                            },
                                        );
                                    },
                                );
                                frame.scrollbar(
                                    crate::native::flow::PageArea::pinned(area),
                                    &mut display.help.borrow_mut(),
                                    action(Act::Help(index)),
                                );
                            } else {
                                label.paint(frame.scene, area);
                            }
                        }
                    } else {
                        frame.words(flow, words, 13., palette.muted, false);
                    }
                }
                let description_end = flow.y;
                let mut strip = if beside {
                    let left = flow.w + 20.;
                    RowFlow::new(
                        (
                            flow.x + left,
                            top + (description_end - top - 30.).max(0.) / 2.,
                        ),
                        width - left,
                        8.,
                        8.,
                    )
                } else {
                    RowFlow::new((flow.x, flow.y + 10.), width, 8., 8.)
                };
                flow.w = width;
                for slot in 0..row.chords.len() + usize::from(!row.full()) {
                    let replaces = row.chords.get(slot).copied();
                    let id = Slot {
                        row: index,
                        replaces,
                    };
                    let recording = state.recording == Some(id);
                    let prompt;
                    let label = if recording {
                        let held = state
                            .live
                            .as_deref()
                            .unwrap_or_else(|| frame.tr("press the keys…"));
                        if replaces.is_some() {
                            prompt = i18n::format(
                                frame.language,
                                "{held} · Backspace removes",
                                &[("held", held)],
                            );
                            &prompt
                        } else {
                            held
                        }
                    } else {
                        display.keys.get(slot).map_or("+", String::as_str)
                    };
                    let place = frame.tab_button_place(&mut strip, label);
                    if !flow.draw {
                        continue;
                    }
                    let target = action(Act::Record(id));
                    if recording || replaces.is_none() {
                        let faces = frame.faces;
                        let lines = faces.regular.wrap(label, 14., (place.w - 22.).max(1.));
                        let colour = if recording {
                            crate::glyph::ink_on(palette.send)
                        } else {
                            palette.send
                        };
                        frame.scene.describe(
                            Description::new(Role::Button, place)
                                .name(label)
                                .target(target),
                            |s| {
                                if recording {
                                    s.quad(place, 8., ink(palette.send));
                                } else if wide || s.feedback.hovered == Some(target) {
                                    s.quad(place, 8., ink(palette.raised));
                                }
                                icons::ring(
                                    s,
                                    place,
                                    8.,
                                    if s.feedback.focused == Some(target) {
                                        palette.text
                                    } else if wide && !recording {
                                        palette.border
                                    } else {
                                        palette.send
                                    },
                                );
                                faces
                                    .regular
                                    .label(&lines, 14., ink(colour))
                                    .align(Align::Center)
                                    .paint(s, place);
                                s.control(place, target);
                            },
                        );
                    } else {
                        frame.tab_button(place, label, target, true);
                    }
                }
                flow.y = strip.bottom().max(description_end);
            });
        }
    }

    /// A binding left mid-recording must not intercept keys on the next page.
    pub(in super::super) fn settings_binds_over(&mut self, _view: &View, state: &mut State) {
        if !std::mem::take(&mut state.drawn) {
            state.stop();
            state.refused = None;
        }
    }
}
