//! English is built in. Other languages come from the owner, including a new revision of a file already shown.
#[cfg(test)]
mod tests;

use super::{
    super::{
        Action,
        flow::{BUTTON, Flow, Overflow},
        room::Cx,
        shell::{Frame, ink},
    },
    about::tab::Notice,
};
use crate::{
    glyph, i18n,
    link::{LanguagePicker, Link, Platform, UrlOpener},
    view::{self, LanguageChoice, View},
};
use peersus_core::{
    config::{Language, SettingsPatch},
    model::{Command, LanguageState, LanguageStatus},
};
use xen::{Align, Description, Editor, Element, Event, Keystroke, Rect, Redraw, Role, RowFlow};
use xen_kit::{GlideState, OverflowLine};

const CHECK: &str = "Check again";
const IMPORT: &str = "Import a language file…";
#[cfg(not(target_os = "android"))]
const SAVE: &str = "Save the template…";
const SHARE: &str = "Share a translation (opens browser)";
const MACHINE: &str = "AI translated";
const GAP: f32 = 10.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Follow,
    Use(Language),
    Remove(Language, bool),
    Name(Language),
    Badge(Language),
    Check,
    Import,
    #[cfg(not(target_os = "android"))]
    Save,
    Share,
}

fn action(act: Act) -> Action {
    Action::Settings(super::Act::Languages(act))
}

struct Entry {
    choice: LanguageChoice,
    percent: String,
    size: Option<String>,
    name: GlideState,
}

/// The same catalog and coverage words can serve both layout passes and every frame during a glide.
struct Catalog {
    source: LanguageState,
    shown: i18n::Shown,
    wanted: Language,
    selected: Language,
    device: String,
    rows: Vec<Entry>,
}

impl Catalog {
    fn new(source: &LanguageState, shown: i18n::Shown, wanted: Language) -> Self {
        let language = shown.language;
        let choices = view::language_choices(source, i18n::messages());
        let selected = view::choice_of(&choices, wanted).map_or(wanted, |choice| choice.language);
        let device = match source.device {
            Some(device) => {
                let name = view::choice_of(&choices, device)
                    .map_or_else(|| device.tag(), |choice| choice.name.as_str());
                i18n::format(
                    language,
                    "This device is set to {language}.",
                    &[("language", name)],
                )
            }
            None => i18n::translate(
                language,
                "This device names no language, so English is used.",
            )
            .to_owned(),
        };
        let rows = choices
            .into_iter()
            .map(|choice| Entry {
                percent: i18n::format(
                    language,
                    "{percent}% translated",
                    &[("percent", &choice.percent.to_string())],
                ),
                size: choice.size_words(),
                choice,
                name: GlideState::default(),
            })
            .collect();
        Self {
            source: source.clone(),
            shown,
            wanted,
            selected,
            device,
            rows,
        }
    }
}

#[derive(Default)]
pub(crate) struct State {
    catalog: Option<Catalog>,
    note: Notice,
    picker: Option<LanguagePicker>,
    opener: Option<UrlOpener>,
    read_only: bool,
    background: bool,
}

impl State {
    pub(in super::super) fn platform(&mut self, platform: &Platform) {
        self.picker.clone_from(&platform.language_picker);
        self.opener.clone_from(&platform.open_url);
    }

    pub(in super::super) fn focus(&mut self, focused: bool) {
        self.background = !focused;
    }

    /// The window's snapshot subscription follows the shown file, including revisions made while this tab is closed.
    pub(in super::super) fn mounted(&mut self, _redraw: Redraw, link: Option<&Link>) {
        self.read_only = link.is_some_and(|link| link.external_input_error().is_some());
    }

    pub(in super::super) fn refreshed(&mut self, view: &View, _link: Option<&Link>) {
        if self
            .catalog
            .as_ref()
            .is_some_and(|catalog| catalog.source != view.languages)
        {
            self.catalog = None;
        }
    }

    pub(in super::super) fn event(&mut self, act: Act, event: Event, cx: &mut Cx<'_>) -> bool {
        if let Act::Name(language) = act {
            return self
                .catalog
                .as_mut()
                .and_then(|catalog| {
                    catalog
                        .rows
                        .iter_mut()
                        .find(|row| row.choice.language == language)
                })
                .is_some_and(|entry| OverflowLine::changed(&event, &mut entry.name));
        }
        let (Event::Press, Some(view)) = (event, cx.view) else {
            return false;
        };
        let patch = |language| {
            cx.ask(Command::PatchSettings {
                patch: Box::new(SettingsPatch {
                    language: Some(language),
                    ..Default::default()
                }),
            })
        };
        match act {
            Act::Follow => patch(
                view.settings
                    .language
                    .is_none()
                    .then(|| view::wanted_language(None, &view.languages)),
            ),
            Act::Use(language) => {
                self.note.set(None);
                patch(Some(language));
            }
            Act::Remove(language, imported) => {
                let Some(link) = cx.link else { return false };
                let client = link.client().clone();
                self.note.run(cx, async move {
                    client
                        .command(Command::LanguageRemove { language, imported })
                        .await
                        .err()
                });
            }
            Act::Check => {
                self.note.set(None);
                cx.ask(Command::LanguagesRefresh {});
            }
            Act::Import if !self.read_only => {
                if let Some(picker) = &self.picker {
                    self.note.set((picker.0)().err());
                } else {
                    #[cfg(not(target_os = "android"))]
                    if let Some(link) = cx.link {
                        let shown = i18n::shown(&view.languages).language;
                        let previous = self.note.read();
                        let link = link.clone();
                        self.note
                            .run(cx, async move { import(link, shown).await.or(previous) });
                    }
                }
            }
            #[cfg(not(target_os = "android"))]
            Act::Save if !self.read_only => {
                let Some(link) = cx.link else { return false };
                let previous = self.note.read();
                let shown = i18n::shown(&view.languages).language;
                let link = link.clone();
                self.note
                    .run(cx, async move { save(link, shown).await.or(previous) });
            }
            Act::Share if !self.read_only => {
                self.note.open(
                    cx,
                    self.opener.as_ref(),
                    peersus_app::languages::SHARE_URL,
                    "Could not open a browser.",
                );
            }
            _ => return false,
        }
        true
    }

    pub(in super::super) fn editor(&mut self) -> Option<(Act, &mut Editor)> {
        None
    }
    pub(in super::super) fn key(&mut self, _key: &Keystroke<'_>, _cx: &mut Cx<'_>) -> bool {
        false
    }
}

#[cfg(not(target_os = "android"))]
async fn import(link: Link, language: Language) -> Option<&'static str> {
    let file = rfd::AsyncFileDialog::new()
        .add_filter(i18n::translate(language, "Language file"), &["po"])
        .pick_file()
        .await?;
    import_file(link, file.path().to_owned()).await
}

#[cfg(not(target_os = "android"))]
async fn import_file(link: Link, path: std::path::PathBuf) -> Option<&'static str> {
    let read = link
        .blocking(move || {
            use std::io::Read;
            let mut text = String::new();
            std::fs::File::open(path)
                .ok()?
                .take(peersus_api::language::MAX_FILE_BYTES as u64 + 1)
                .read_to_string(&mut text)
                .ok()?;
            Some(text)
        })
        .await;
    let Ok(Some(text)) = read else {
        return Some("The language file could not be read.");
    };
    Some(
        match link
            .client()
            .command(Command::LanguageImport { text })
            .await
        {
            Ok(_) => "The language file was imported.",
            Err(reason) => reason,
        },
    )
}

#[cfg(not(target_os = "android"))]
async fn save(link: Link, language: Language) -> Option<&'static str> {
    let file = rfd::AsyncFileDialog::new()
        .set_file_name("messages.pot")
        .add_filter(i18n::translate(language, "Language template"), &["pot"])
        .save_file()
        .await?;
    save_template(link, file.path().to_owned()).await
}

#[cfg(not(target_os = "android"))]
async fn save_template(link: Link, path: std::path::PathBuf) -> Option<&'static str> {
    Some(
        match link
            .blocking(move || std::fs::write(path, i18n::TEMPLATE_TEXT))
            .await
        {
            Ok(Ok(())) => "The template was saved.",
            _ => "The template could not be saved.",
        },
    )
}

impl Frame<'_> {
    pub(in super::super) fn settings_languages_in(
        &mut self,
        view: &View,
        flow: &mut Flow,
        state: &mut State,
    ) {
        let palette = self.palette;
        let source = &view.languages;
        let shown = self.tab_language(view);
        let wanted = view::wanted_language(view.settings.language, source);
        if state
            .catalog
            .as_ref()
            .is_some_and(|catalog| catalog.shown != shown || catalog.wanted != wanted)
        {
            state.catalog = None;
        }
        let catalog = state
            .catalog
            .get_or_insert_with(|| Catalog::new(source, shown, wanted));
        let selected = catalog.selected;
        self.section(flow, "LANGUAGE");
        flow.gap(if self.form == crate::view::Form::Wide {
            14.
        } else {
            10.
        });
        self.words(flow, self.tr("English is built in. Any other language is a file downloaded for this version; whatever it does not translate is shown in English."), 13., palette.muted, false);
        flow.gap(14.);
        self.tab_toggle(
            flow,
            "Use the device's language",
            &catalog.device,
            view.settings.language.is_none(),
            super::Act::Languages(Act::Follow),
            true,
        );
        let status = match source.status {
            LanguageStatus::Fetching => Some(("Looking for languages…", palette.muted)),
            LanguageStatus::Failed => Some((
                source
                    .error
                    .as_deref()
                    .unwrap_or("The languages could not be fetched"),
                palette.bad,
            )),
            LanguageStatus::Idle if source.offered.is_empty() => Some((
                "No other language is offered for this version yet.",
                palette.muted,
            )),
            LanguageStatus::Idle => None,
        };
        if let Some((text, colour)) = status {
            flow.gap(12.);
            self.words(flow, self.tr(text), 13., colour, false);
        }
        flow.gap(14.);
        let columns = if self.form.settings_places_come_from_the_top() {
            1
        } else {
            2
        };
        let width = if columns == 1 {
            flow.w
        } else {
            (flow.w - GAP).max(0.) / 2.
        };
        let reduced = view.settings.reduced_motion || state.background;
        for pair in catalog.rows.chunks_mut(columns) {
            let height = pair
                .iter()
                .map(|entry| {
                    let mut measured = Flow {
                        x: 0.,
                        y: 0.,
                        w: (width - 28.).max(0.),
                        draw: false,
                    };
                    self.language_actions(&mut measured, entry, selected);
                    measured.y + 58.
                })
                .fold(0., f32::max);
            let row = flow.take(height);
            flow.gap(GAP);
            if !flow.draw || self.scene.visible(row).h <= 0. {
                continue;
            }
            for (index, entry) in pair.iter_mut().enumerate() {
                let card = row.at(index as f32 * (width + GAP), 0., width, height);
                let active = entry.choice.language == selected;
                self.scene.quad(
                    card,
                    12.,
                    ink(if active { palette.send } else { palette.border }),
                );
                self.scene
                    .quad(card.inset(1., 1.), 11., ink(palette.surface));
                let inside = card.inset(14., 14.);
                self.language_heading(inside.band(0., 22.), entry, reduced);
                self.language_actions(
                    &mut Flow {
                        x: inside.x,
                        y: inside.y + 30.,
                        w: inside.w,
                        draw: true,
                    },
                    entry,
                    selected,
                );
            }
        }
        if let Some(words) = state.note.read() {
            flow.gap(4.);
            self.words(flow, self.tr(words), 13., palette.muted, false);
        }
        flow.gap(12.);
        self.section(flow, "TRANSLATE");
        flow.gap(8.);
        self.words(flow, self.tr("Save the template, translate it in any PO editor, import it here to see it at once, then share it so it can be offered to everyone."), 13., palette.muted, false);
        flow.gap(12.);
        let enabled = !state.read_only;
        let actions = [
            (CHECK, action(Act::Check), true),
            (IMPORT, action(Act::Import), enabled),
            #[cfg(not(target_os = "android"))]
            (SAVE, action(Act::Save), enabled),
            (SHARE, action(Act::Share), enabled),
        ];
        #[cfg(target_os = "android")]
        if state.picker.is_none() {
            self.tab_actions(flow, &[actions[0], actions[2]]);
            return;
        }
        self.tab_actions(flow, &actions);
    }

    fn language_actions(&mut self, flow: &mut Flow, entry: &Entry, selected: Language) {
        let choice = &entry.choice;
        let language = choice.language;
        let mut row = RowFlow::new((flow.x, flow.y), flow.w, 8., 8.);
        if language == selected {
            let words = self.tr("IN USE");
            let area = row.place(self.width(words, 12., true) + 1., BUTTON);
            if flow.draw {
                self.line(area, words, 12., self.palette.send, true, Align::Start);
            }
        } else {
            let text = self.tr(if choice.available_here() {
                "Use"
            } else {
                "Download and use"
            });
            let place = self.tab_button_place(&mut row, text);
            if flow.draw {
                let id = action(Act::Use(language));
                if choice.available_here() || place.h > BUTTON {
                    self.tab_button(place, text, id, true);
                } else {
                    let theme = self.button_theme();
                    let label = self
                        .faces
                        .regular
                        .label(text, 14., theme.on_accent)
                        .align(Align::Center);
                    xen_kit::Button::new(id, label, &theme)
                        .named(text)
                        .primary()
                        .paint(self.scene, place);
                }
            }
        }
        if choice.has_local_file() {
            let text = self.tr("Remove");
            let place = self.tab_button_place(&mut row, text);
            if flow.draw {
                self.tab_button(
                    place,
                    text,
                    action(Act::Remove(language, choice.imported)),
                    true,
                );
            }
        }
        for words in entry
            .size
            .as_deref()
            .into_iter()
            .chain(choice.imported.then(|| self.tr("Imported")))
        {
            let area = row.place(self.width(words, 13., false) + 1., BUTTON);
            if flow.draw {
                self.line(area, words, 13., self.palette.muted, false, Align::Start);
            }
        }
        flow.y = row.bottom();
    }

    /// Only the name yields space. The coverage and machine mark stay next to it even after a language change.
    fn language_heading(&mut self, rect: Rect, entry: &mut Entry, reduced: bool) {
        let choice = &entry.choice;
        let mark = if choice.machine {
            glyph::LANGUAGE_MARK + 8.
        } else {
            0.
        };
        let percent =
            (self.width(&entry.percent, 13., false) + 2.).min((rect.w - mark - 24.).max(0.));
        let width =
            (self.width(&choice.name, 15., false) + 2.).min((rect.w - percent - mark - 8.).max(0.));
        let name = rect.at(0., 0., width, rect.h);
        let id = action(Act::Name(choice.language));
        Overflow {
            text: &choice.name,
            size: 15.,
            colour: self.palette.text,
            bold: false,
            automatic: false,
            reduced,
        }
        .paint(self, name, id, &mut entry.name);
        if reduced {
            self.tip(id, name, &choice.name);
        }
        let label = self.label(&entry.percent, 13., self.palette.muted, false);
        label
            .shrink_to_fit(10.)
            .paint(self.scene, rect.at(width + 8., 0., percent, rect.h));
        if choice.machine {
            let right = rect.x + rect.w;
            let rect = rect.at(
                if self.form == crate::view::Form::Wide {
                    rect.w - glyph::LANGUAGE_MARK
                } else {
                    width + percent + 16.
                },
                (rect.h - glyph::LANGUAGE_MARK) / 2.,
                glyph::LANGUAGE_MARK,
                glyph::LANGUAGE_MARK,
            );
            let id = action(Act::Badge(choice.language));
            let title = self.tr(MACHINE);
            let colour = ink(self.palette.muted);
            self.scene.describe(
                Description::new(Role::Image, rect).target(id).name(title),
                |s| {
                    s.shape(rect, sparkles(), colour);
                    s.control(rect, id);
                },
            );
            // Centre the tip in the spare part of the row so it does not cover the download action below.
            let tip_area = Rect::new(rect.x, rect.y, (right - rect.x).max(rect.w), rect.h);
            self.tip(id, tip_area, title);
        }
    }

    pub(in super::super) fn settings_languages_over(&mut self, view: &View, state: &mut State) {
        match self.scene.feedback.pressed {
            Some(id @ Action::Settings(super::Act::Languages(Act::Name(_))))
                if view.settings.reduced_motion =>
            {
                self.held_tip(id)
            }
            Some(id @ Action::Settings(super::Act::Languages(Act::Badge(_)))) => self.held_tip(id),
            _ => {}
        }
        if let Some(catalog) = &mut state.catalog {
            for row in &mut catalog.rows {
                row.name.finish_frame();
            }
        }
    }
}

fn sparkles() -> &'static xen::Shape {
    static MARK: std::sync::OnceLock<xen::Shape> = std::sync::OnceLock::new();
    MARK.get_or_init(|| {
        let mut outline = xen::Outline::new();
        for (x, y, radius) in [(7., 9., 7.), (14., 2., 2.), (2., 2., 1.5)] {
            outline = outline
                .move_to(x, y - radius)
                .quad_to(x, y, x + radius, y)
                .quad_to(x, y, x, y + radius)
                .quad_to(x, y, x - radius, y)
                .quad_to(x, y, x, y - radius)
                .close();
        }
        xen::Shape::builder(Rect::new(0., 0., 16., 16.))
            .fill(&outline, xen::Fill::NonZero)
            .build()
    })
}
