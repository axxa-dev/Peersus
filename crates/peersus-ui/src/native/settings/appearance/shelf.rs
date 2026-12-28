//! Themes others made. The owner fetches them when the person asks; each is shown in its own colours, tried with a press, and
//! kept only when the person saves it to their library.
#[cfg(test)]
mod tests;

use super::{Act, Appearance, Fields, Flow, Frame, Job, Link, View, icons, id, ink};
use crate::{
    native::{flow::BUTTON, settings::about::tab::Notice},
    theme::Palette,
};
use peersus_app::runtime::Reply;
use peersus_core::{config::NamedTheme, model::Command, themes::read_offer};
use xen::{Description, Element, Rect, Redraw, Role, Value};

const CARD: f32 = 62.;
const LEAST_WIDTH: f32 = 148.;
const GAP: f32 = 10.;

#[derive(Default)]
pub(super) struct Shelf {
    pub(super) themes: Vec<NamedTheme>,
    /// The owner's revision they were read at.
    revision: u64,
    reading: Job<(u64, Vec<NamedTheme>)>,
    /// The one that was pressed last: what the person is told about it stands beside it, and not with the editor's words.
    pub(super) trying: Option<String>,
    pub(super) share: Notice,
}

impl Shelf {
    /// Reads what the owner holds, once for each time it changed.
    pub(super) fn prepare(&mut self, view: &View, link: Option<&Link>, redraw: Option<&Redraw>) {
        if let Some(read) = self.reading.take() {
            (self.revision, self.themes) = read;
        }
        let revision = view.themes.revision;
        let Some(link) = link.filter(|_| revision != self.revision && !self.reading.busy()) else {
            return;
        };
        let client = link.client().clone();
        self.reading.start(link, redraw, async move {
            let themes = match client.command(Command::ThemesText {}).await {
                Ok(Reply::ThemesText(text)) => read_offer(text.as_bytes()).unwrap_or_default(),
                _ => Vec::new(),
            };
            (revision, themes)
        });
    }
}

impl Frame<'_> {
    pub(super) fn theme_shelf(
        &mut self,
        flow: &mut Flow,
        view: &View,
        app: &mut Appearance,
        fields: &Fields,
        (preview, writable): (bool, bool),
    ) {
        self.section(flow, "MORE THEMES");
        flow.gap(8.);
        self.setting_note(
            flow,
            "Themes others made. The list is fetched only when you ask for it. Press one to try it: nothing is kept until you save it.",
        );
        let count = app.shelf.themes.len();
        let per = (((flow.w + GAP) / (LEAST_WIDTH + GAP)) as usize).max(1);
        let width = (flow.w - GAP * (per - 1) as f32) / per as f32;
        let trying = app.shelf.trying.as_ref().and_then(|name| {
            app.shelf
                .themes
                .iter()
                .position(|theme| theme.name == *name)
        });
        for first in (0..count).step_by(per) {
            flow.gap(GAP);
            let row = flow.take(CARD);
            if flow.draw && self.scene.visible(row).h > 0. {
                let of_row = app.shelf.themes.iter().enumerate().skip(first).take(per);
                for (index, theme) in of_row {
                    let at = (index - first) as f32 * (width + GAP);
                    let chosen = preview && trying == Some(index);
                    self.theme_card(row.at(at, 0., width, CARD), theme, index, chosen);
                }
            }
            if trying.is_some_and(|index| (first..first + per).contains(&index)) {
                self.theme_trial(flow, app, fields, preview);
            }
        }
        let state = &view.themes;
        let said = app.shelf.share.read().or(state.error.as_deref());
        let said = said.or(state.fetching.then_some("Looking for themes…"));
        if let Some(words) = said {
            flow.gap(GAP);
            self.setting_note(flow, words);
        }
        let look = if count == 0 {
            "Show themes"
        } else {
            "Check again"
        };
        self.shelf_buttons(
            flow,
            [
                (look, Act::Look, writable && !state.fetching),
                ("Share a theme (opens browser)", Act::Share, writable),
            ],
        );
    }

    /// Small buttons beside each other, on as many rows as they need.
    fn shelf_buttons(&mut self, flow: &mut Flow, buttons: [(&str, Act, bool); 2]) {
        let (mut row, mut x) = (Rect::new(0., 0., 0., 0.), f32::INFINITY);
        for (english, act, enabled) in buttons {
            let text = self.tr(english);
            let width = self.button_width(text).min(flow.w);
            if x + width > flow.w {
                flow.gap(GAP);
                (row, x) = (flow.take(BUTTON), 0.);
            }
            if flow.draw {
                self.button(row.at(x, 0., width, row.h), text, id(act), enabled);
            }
            x += width + GAP;
        }
    }

    /// What can be done with the theme that is tried, right under it.
    fn theme_trial(&mut self, flow: &mut Flow, app: &Appearance, fields: &Fields, preview: bool) {
        if let Some(note) = app.note {
            flow.gap(GAP);
            self.setting_note(flow, note.text());
        }
        if !preview {
            return;
        }
        let save = if app.confirming(fields) {
            "Confirm replace existing theme"
        } else {
            "Save named theme"
        };
        self.shelf_buttons(
            flow,
            [
                (save, Act::Keep, !app.save.busy()),
                ("Discard changes", Act::Back, true),
            ],
        );
    }

    fn theme_card(&mut self, rect: Rect, theme: &NamedTheme, index: usize, chosen: bool) {
        let p = Palette::custom(&theme.palette);
        let target = id(Act::Try(index));
        let line = if chosen {
            self.palette.send
        } else if self.scene.feedback.hovered == Some(target) {
            self.palette.muted
        } else {
            self.palette.border
        };
        let face = &self.faces.regular;
        let card = Description::new(Role::Button, rect)
            .target(target)
            .name(&theme.name)
            .value(Value::Selected(chosen));
        self.scene.describe(card, |s| {
            s.quad(rect, 10., ink(p.background));
            icons::ring(s, rect, 10., line);
            if chosen {
                icons::ring(s, rect.inset(1., 1.), 9., line);
            }
            let name = rect.at(12., 7., (rect.w - 24.).max(0.), 24.);
            s.clip(name, |s| {
                face.label(&theme.name, 14., ink(p.text))
                    .shrink_to_fit(10.)
                    .paint(s, name);
            });
            for (at, colour) in [p.send, p.receive, p.good, p.warning, p.bad]
                .into_iter()
                .enumerate()
            {
                s.quad(
                    rect.at(12. + 17. * at as f32, 39., 11., 11.),
                    5.5,
                    ink(colour),
                );
            }
            s.quad(rect.at(rect.w - 40., 37., 28., 15.), 5., ink(p.button));
            s.control(rect, target);
        });
    }
}
