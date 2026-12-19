//! System Back, Escape and shortcuts, including those received outside the window.
use super::Act;
use crate::{
    Page,
    native::{App, chord},
    view,
};
use peersus_api::chord::Chord;
use peersus_core::{
    bindings::{AppAction, BindTarget},
    model::Command,
};
use std::time::{Duration, Instant};
use xen::{Event, KeyValue, Keystroke, NamedKey, Render};

impl App {
    pub(in crate::native) fn first_key(&mut self, key: &Keystroke<'_>) -> Option<bool> {
        let escape = key.key == KeyValue::Named(NamedKey::Escape) && key.modifiers.is_empty();
        if self.chrome.tour.is_some() {
            if escape && self.editor().is_none() {
                self.back(false);
                return Some(true);
            }
            return Some(false);
        }
        if self.choosing || self.chrome.shielded() {
            if escape {
                self.back(false);
                return Some(true);
            }
            // Do not hand a key or paste to the editor behind a menu. Tab and Enter still
            // use the controls of the current modal scene.
            return Some(false);
        }
        if self.chrome.sheet() {
            if escape && self.editor().is_none() {
                self.back(false);
                return Some(true);
            }
            return Some(self.sheet_key(key));
        }
        None
    }
    pub(in crate::native) fn root_key(&mut self, key: &Keystroke<'_>) -> bool {
        if key.key == KeyValue::Named(NamedKey::Escape)
            && key.modifiers.is_empty()
            && self.editor().is_none()
            && self.back(false)
        {
            return true;
        }
        if self.chrome.held || self.chrome.practice || self.chrome.stopped {
            return false;
        }
        if (key.modifiers.control() || key.modifiers.meta())
            && !key.modifiers.alt()
            && let KeyValue::Character(text) = key.key
            && self.chrome.zoom(text)
        {
            return true;
        }
        chord(key).is_some_and(|key| self.run_chord(key))
    }
    // Key events carry no timestamp. A press after an idle gap can be far
    // from the last paint, and two presses can arrive between paints.
    fn key_time(&mut self) -> Instant {
        #[cfg(test)]
        if let Some(at) = self.chrome.key_event_time.take() {
            return at;
        }
        Instant::now()
    }

    pub(super) fn run_chord(&mut self, key: Chord) -> bool {
        if self.settings.recording()
            || self.manage.modal()
            || self.receive.modal()
            || self.link().is_some_and(crate::link::Link::read_only)
        {
            return false;
        }
        let now = self.key_time();
        if self.chrome.last_chord.is_some_and(|(last, at)| {
            last == key && now.saturating_duration_since(at) < Duration::from_millis(300)
        }) {
            return true;
        }
        let Some(binding) = self
            .view
            .as_ref()
            .and_then(|v| v.settings.bindings.get(&key))
            .cloned()
        else {
            return false;
        };
        self.chrome.last_chord = Some((key, now));
        match binding {
            BindTarget::App {
                action: AppAction::ShowSend,
            } => self.navigate(Page::Send),
            BindTarget::App {
                action: AppAction::ShowReceive,
            } => self.navigate(Page::Receive),
            BindTarget::App { action } => return self.bound_offer(action),
            BindTarget::Plugin {
                plugin,
                action,
                peer,
            } => {
                let Some(link) = self.link() else {
                    return false;
                };
                link.send(Command::InvokeAction {
                    plugin,
                    action,
                    peer,
                });
            }
        }
        true
    }
    pub(in crate::native) fn back(&mut self, can_leave: bool) -> bool {
        let pressed = self.key_time();
        let since = self.chrome.back_since_ms.take();
        if self.manage.modal() || (self.receive.modal() && self.chrome.tour.is_none()) {
            return self.part_back();
        }
        if self.choosing {
            self.choosing = false;
            return true;
        }
        if self.chrome.notes.open {
            self.chrome.notes.open = false;
            return true;
        }
        if self.chrome.menu && !self.chrome.sheet() {
            self.chrome.menu = false;
            return true;
        }
        if self.chrome.bar.batch.is_some() {
            self.chrome.bar.close_batch();
            return true;
        }
        if let Some(tour) = &mut self.chrome.tour {
            tour.back();
            return true;
        }
        if self.part_back() {
            return true;
        }
        if self.chrome.sheet() {
            self.chrome.menu = false;
            return true;
        }
        let platform = self
            .session
            .as_ref()
            .and_then(|s| s.platform.back.as_ref())
            .filter(|_| can_leave);
        let twice = self
            .view
            .as_ref()
            .is_none_or(|v| v.settings.back_twice_to_leave);
        let now = pressed
            .saturating_duration_since(self.chrome.epoch)
            .as_millis() as u64;
        match view::back_step(
            self.page == Page::Send,
            platform.is_some(),
            twice,
            since,
            now,
        ) {
            view::BackStep::Home => self.navigate(Page::Send),
            view::BackStep::Again => {
                self.chrome.back_since_ms = Some(now);
                if let Some(back) = platform {
                    (back.hint)(crate::i18n::translate(
                        self.language(),
                        "Press Back again to leave",
                    ));
                }
            }
            view::BackStep::Leave => {
                if let Some(back) = platform {
                    (back.leave)();
                }
            }
            view::BackStep::Nothing => return false,
        }
        true
    }
    pub(in crate::native) fn chrome_event(&mut self, act: Act, event: Event) -> bool {
        if matches!(
            event,
            Event::Scroll(_) | Event::Drag(_) | Event::Hover { .. }
        ) {
            return match act {
                Act::MenuScroll => self.chrome.bar.menu_scroll.input(event),
                Act::RailScroll => self.chrome.bar.rail_scroll.input(event),
                Act::KeepScroll => {
                    self.chrome.notes.touched = self.chrome.now;
                    self.chrome.notes.kept.input(event)
                }
                Act::NoticesScroll => self.chrome.notes.scroll.input(event),
                _ => false,
            };
        }
        let secondary = matches!(event, Event::Secondary { .. } | Event::Hold { .. });
        if event != Event::Press
            && !(secondary && matches!(act, Act::Gear | Act::Quick | Act::Bell))
        {
            return false;
        }
        let now = self.chrome.now;
        match act {
            Act::Gear => {
                self.chrome.bar.close_batch();
                self.chrome.notes.open = false;
                if !secondary && !self.chrome.form.settings_places_come_from_the_top() {
                    self.navigate(Page::Settings);
                } else {
                    self.chrome.menu = !self.chrome.menu;
                    self.chrome.bar.menu_scroll = Default::default();
                    self.choosing = false;
                }
            }
            Act::Quick | Act::Sheet => self.chrome.menu = false,
            Act::Tab(tab) => self.settings_at(tab),
            Act::Brand => self.chrome.bar.toggle_brand(),
            Act::Approach => {
                let bar = &mut self.chrome.bar;
                if bar.pinned {
                    bar.close_batch();
                } else {
                    bar.batch.get_or_insert(now);
                    bar.pinned = true;
                }
            }
            Act::Previous => self.chrome.bar.first = self.chrome.bar.first.saturating_sub(1),
            Act::Next => {
                self.chrome.bar.first = (self.chrome.bar.first + 1).min(self.chrome.bar.last)
            }
            Act::Bell => {
                let notes = &mut self.chrome.notes;
                notes.open = !notes.open;
                notes.touched = now;
                if notes.open {
                    notes.kept = Default::default();
                }
            }
            Act::Dismiss(id) => return self.chrome.notes.dismiss(id, now),
            Act::Open(_) | Act::Answer(..) | Act::Remove(_) | Act::Clear => {
                let Some(command) = self.notification_command(act) else {
                    return false;
                };
                if let Some(link) = self.link() {
                    link.send(command);
                }
            }
            Act::Confirm | Act::Reset | Act::Restart => return self.recovery(act),
            _ => return false,
        }
        true
    }
}
