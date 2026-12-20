//! Shared keyboard and pointer affordances of the window.
mod bar;
mod input;
mod layers;
mod notes;
mod owner;
mod startup;
mod state;
#[cfg(test)]
mod tests;
mod tutorial;

use super::{
    Action,
    shell::{Frame, ink},
};
#[cfg(not(target_os = "android"))]
pub(super) use startup::launch;
pub use startup::window_options;
pub(crate) use state::{Act, State};
use std::time::Duration;
use xen::{Align, Element, Rect};
use xen_kit::{PopupPlacement, PopupSide, Theme, Tooltip};

/// One conversion for recording a binding and for using it. The contract, not the event,
/// decides whether the modifiers are sufficient to make this something other than text.
pub(crate) fn chord(key: &xen::Keystroke<'_>) -> Option<peersus_api::chord::Chord> {
    use peersus_api::chord::{Chord, ChordKey as K, Modifiers};
    use xen::{
        KeyValue::{Character, Named},
        NamedKey as N,
    };
    let mods = key.modifiers;
    let held = Modifiers {
        control: mods.control(),
        alt: mods.alt(),
        shift: mods.shift(),
        system: mods.meta(),
    };
    let pressed = match key.key {
        Character(" ") => K::Space,
        Character(text) if text.len() == 1 && text.as_bytes()[0].is_ascii_alphabetic() => {
            K::Letter(char::from(text.as_bytes()[0].to_ascii_lowercase()))
        }
        Character(text) if text.len() == 1 && text.as_bytes()[0].is_ascii_digit() => {
            K::Digit(text.as_bytes()[0] - b'0')
        }
        // A shifted digit may print punctuation, and a non-Latin or dead key
        // may not print a letter in the shortcut alphabet at all.
        Character(_) | xen::KeyValue::Dead(_) | xen::KeyValue::Unidentified => {
            use xen::KeyCode::*;
            let code = key.code?;
            let digits = [
                Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
            ];
            if let Some(n) = digits.iter().position(|k| *k == code) {
                K::Digit(n as u8)
            } else {
                let letters = [
                    KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM,
                    KeyN, KeyO, KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ,
                ];
                K::Letter(char::from(
                    b'a' + letters.iter().position(|k| *k == code)? as u8,
                ))
            }
        }
        Named(N::Enter) => K::Enter,
        Named(N::Tab) => K::Tab,
        Named(N::Escape) => K::Escape,
        Named(N::ArrowUp) => K::Up,
        Named(N::ArrowDown) => K::Down,
        Named(N::ArrowLeft) => K::Left,
        Named(N::ArrowRight) => K::Right,
        Named(N::Home) => K::Home,
        Named(N::End) => K::End,
        Named(N::Delete) => K::Delete,
        Named(key) => K::Function(
            [
                N::F1,
                N::F2,
                N::F3,
                N::F4,
                N::F5,
                N::F6,
                N::F7,
                N::F8,
                N::F9,
                N::F10,
                N::F11,
                N::F12,
            ]
            .iter()
            .position(|k| *k == key)? as u8
                + 1,
        ),
    };
    Chord::new(held, pressed)
}

impl Frame<'_> {
    /// Full-travel duration and frame cadence shared by Peersus panels.
    /// Xen scales the return time by the distance already travelled.
    pub(crate) fn motion(
        &mut self,
        progress: &mut xen::Progress,
        open: bool,
        reduced: bool,
    ) -> f32 {
        let ms = crate::view::Motion::duration_ms(0., 1., reduced);
        progress.update(
            self.scene,
            open,
            Duration::from_millis(ms),
            Some(Duration::from_millis(16)),
        )
    }

    /// A tip is registered alongside the control and drawn once all clips have been left.
    pub(crate) fn tip(&mut self, action: Action, bounds: Rect, text: &str) {
        self.faces
            .tips
            .borrow_mut()
            .offer(self.scene, action, bounds, text);
    }

    pub(crate) fn tooltip_theme(&self, radius: f32) -> Theme {
        Theme {
            surface: ink(self.palette.raised),
            radius,
            ..self.kit()
        }
    }

    pub(super) fn tips(&mut self) {
        let mut tips = self.faces.tips.borrow_mut();
        let Some((anchor, text)) =
            tips.finish(self.scene, Duration::from_millis(450), Duration::ZERO)
        else {
            return;
        };
        let room = self.bounds.inset(8., 8.);
        let wide = self.form == crate::view::Form::Wide;
        let theme = self.tooltip_theme(if wide { 7. } else { 8. });
        let size = if wide { 12. } else { 13. };
        let padding = if wide { (9., 4.) } else { (10., 6.) };
        let face = &self.faces.regular;
        let lines = face.wrap(
            text,
            size * self.scene.text_scale,
            if wide && text.chars().count() > 40 {
                (self.bounds.w * 0.34 - 18.).max(1.)
            } else {
                (room.w - 20.).clamp(1., 300.)
            },
        );
        let placement = PopupPlacement {
            side: if wide
                && self.scene.feedback.hovered == Some(Action::Chrome(Act::Bell))
                && anchor.y > room.h / 2.
            {
                PopupSide::Above
            } else {
                PopupSide::Below
            },
            align: Align::Center,
            gap: if wide { 5. } else { 8. },
        };
        Tooltip::new(anchor, text, placement, padding, &theme)
            .label(face.label(&lines, size, theme.text))
            .paint(self.scene, room);
    }

    /// Reveal the full caption while held, without moving neighbouring controls.
    pub(crate) fn held_tip(&mut self, id: Action) {
        let Some(region) = self
            .scene
            .described()
            .iter()
            .find(|region| region.target == Some(id) && !region.blocked)
        else {
            return;
        };
        let anchor = region.bounds;
        let text = self.scene.name(region).into_owned();
        let room = self.bounds.inset(8., 8.);
        let theme = self.tooltip_theme(9.);
        let face = &self.faces.regular;
        let lines = face.wrap(
            &text,
            14. * self.scene.text_scale,
            (room.w - 24.).clamp(1., 360.),
        );
        let placement = PopupPlacement {
            side: PopupSide::Above,
            align: Align::Start,
            gap: 6.,
        };
        Tooltip::new(anchor, &text, placement, (12., 8.), &theme)
            .label(face.label(&lines, 14., theme.text))
            .paint(self.scene, room);
    }
}
