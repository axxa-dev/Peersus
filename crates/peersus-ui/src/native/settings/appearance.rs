//! Appearance and the unsaved theme being tried. Preview, the named library, and the renderer
//! preference are three separate things: editing one must not save either of the others.
use super::{
    Act as PageAct, Field, Fields, Flow, Frame, Job, Preference, State, action, icons, ink, patch,
};
use crate::native::scrollbar::Viewport;
use crate::{
    appearance::ROLES,
    glyph, i18n,
    link::Link,
    native::room::Cx,
    theme::{self, ACCENTS, Palette},
    view::{SettingsTab, View},
};
use peersus_core::config::{
    CustomTheme, DesktopBarPosition, NamedTheme, Renderer, SettingsPatch, Theme, ThemeBase,
    ThemeColor, WindowButtons, WindowButtonsSide, valid_theme_name,
};
use serde::{Deserialize, Serialize};
use xen::{Align, Backend, Description, Element, Event, Rect, Role, Value};
use xen_kit::motion::Marker;

const MAX_THEME_BYTES: usize = 65_536;
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    version: u8,
    name: String,
    palette: CustomTheme,
}

/// What the editor has to say after an action. A value and not a text, so that it is said in the language in use at the moment it is
/// shown, and so that what reads a file on another thread needs no language.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Note {
    Name,
    NotExported,
    TooLarge,
    NotATheme,
    Version,
    BadName,
    Hex,
    Exists,
    Saved,
    NotSaved,
    Copied,
    InField,
    Imported,
    Discarded,
    #[cfg(not(target_os = "android"))]
    NotOpened,
    #[cfg(not(target_os = "android"))]
    NotRead,
    #[cfg(not(target_os = "android"))]
    Exported,
    Removed,
    NotRemoved,
}
impl Note {
    fn text(self) -> &'static str {
        match self {
            Note::Name => "Choose a theme name of 1–64 characters, without surrounding spaces.",
            Note::NotExported => "The theme could not be exported.",
            Note::TooLarge => "Theme files must be at most 64 KiB.",
            Note::NotATheme => "This is not a valid theme file.",
            Note::Version => "This theme format version is not supported.",
            Note::BadName => "The theme name is invalid.",
            Note::Hex => "Enter six hexadecimal RGB digits, such as #708090.",
            Note::Exists => {
                "This name already exists. Confirm replacement below, or use another name."
            }
            Note::Saved => "Theme saved in your library.",
            Note::NotSaved => "The theme could not be saved.",
            Note::Copied => "Theme copied. Paste it into a file or another installation.",
            Note::InField => {
                "Theme JSON is in the exchange field below; it can be selected and copied."
            }
            Note::Imported => "Imported for preview. Save to register this theme in your library.",
            Note::Discarded => "Changes discarded; saved preferences are unchanged.",
            #[cfg(not(target_os = "android"))]
            Note::NotOpened => "The theme file could not be opened.",
            #[cfg(not(target_os = "android"))]
            Note::NotRead => "The theme file could not be read.",
            #[cfg(not(target_os = "android"))]
            Note::Exported => "Theme exported.",
            Note::Removed => "Theme removed from your library.",
            Note::NotRemoved => "The theme could not be removed.",
        }
    }
}

fn encode(name: &str, palette: &CustomTheme) -> Result<String, Note> {
    if !valid_theme_name(name) {
        return Err(Note::Name);
    }
    serde_json::to_string_pretty(&Document {
        version: 1,
        name: name.to_owned(),
        palette: palette.clone(),
    })
    .map_err(|_| Note::NotExported)
}
fn decode(bytes: &[u8]) -> Result<NamedTheme, Note> {
    if bytes.len() > MAX_THEME_BYTES {
        return Err(Note::TooLarge);
    }
    let document: Document = serde_json::from_slice(bytes).map_err(|_| Note::NotATheme)?;
    if document.version != 1 {
        return Err(Note::Version);
    }
    if !valid_theme_name(&document.name) {
        return Err(Note::BadName);
    }
    Ok(NamedTheme {
        name: document.name,
        palette: document.palette,
    })
}
fn hex(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}
/// Six hexadecimal digits, with or without the `#`. Nothing else: a sign, which the integer parser would take, is not a digit.
fn rgb(text: &str) -> Option<[u8; 3]> {
    let text = text.trim();
    let text = text.strip_prefix('#').unwrap_or(text);
    if text.len() != 6 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let channel = |at: usize| u8::from_str_radix(&text[at..at + 2], 16).ok();
    Some([channel(0)?, channel(2)?, channel(4)?])
}
/// What the colour field shows for a role of a palette.
fn shown(theme: &CustomTheme, role: ThemeColor) -> String {
    hex(Palette::custom(theme).color(role))
}
/// The English name of a role, which is its message in the catalog.
fn title(role: ThemeColor) -> &'static str {
    ROLES
        .iter()
        .find(|(candidate, _)| *candidate == role)
        .map_or("", |(_, name)| *name)
}

/// Text and what it is read on. Only pairs that are always drawn together: a palette may be as odd as its maker likes anywhere else.
const READ_ON: &[(ThemeColor, ThemeColor)] = &[
    (ThemeColor::Text, ThemeColor::Background),
    (ThemeColor::Text, ThemeColor::Surface),
    (ThemeColor::PortalText, ThemeColor::Portal),
    (ThemeColor::ButtonText, ThemeColor::Button),
    (ThemeColor::Warning, ThemeColor::WarningBackground),
];
/// The least contrast at which ordinary text is still read, as the accessibility guidelines put it.
const READABLE: f32 = 4.5;
/// The first text of a palette that could not be read on what it is drawn on, with that surface.
fn unreadable(palette: Palette) -> Option<(ThemeColor, ThemeColor)> {
    let of = |role| {
        let [r, g, b] = palette.color(role);
        (r, g, b)
    };
    READ_ON
        .iter()
        .copied()
        .find(|&(text, surface)| crate::theme::contrast_ratio(of(text), of(surface)) < READABLE)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Theme(Theme),
    Accent(usize),
    Bar(DesktopBarPosition),
    Buttons(WindowButtons),
    Side(WindowButtonsSide),
    Renderer(Renderer),
    #[cfg(not(target_os = "android"))]
    Compare,
    #[cfg(not(target_os = "android"))]
    Cancel,
    Base(ThemeBase),
    Roles,
    Select(ThemeColor),
    Reset,
    Discard,
    Save,
    Load(usize),
    Forget(usize),
    Copy,
    Import,
    #[cfg(not(target_os = "android"))]
    ImportFile,
    #[cfg(not(target_os = "android"))]
    ExportFile,
}

fn id(act: Act) -> super::Action {
    action(PageAct::Appearance(act))
}

#[derive(Default)]
pub(super) struct Appearance {
    saved: Option<CustomTheme>,
    draft: CustomTheme,
    role: Option<ThemeColor>,
    roles: Viewport,
    overwrite: Option<(String, CustomTheme, CustomTheme)>,
    removing: Option<String>,
    note: Option<Note>,
    save: Job<Note>,
    #[cfg(not(target_os = "android"))]
    file: Job<Option<Result<NamedTheme, Note>>>,
    #[cfg(not(target_os = "android"))]
    export: Job<Option<Note>>,
    renderer: Job<bool>,
    failed: bool,
    theme: Marker,
    bar: Marker,
    buttons: Marker,
    side: Marker,
    backend: Marker,
    #[cfg(not(target_os = "android"))]
    comparison: bench::Comparison,
}

impl Appearance {
    pub(super) fn refresh(&mut self, view: &View, fields: &mut Fields) {
        let saved = &view.settings.custom_theme;
        if self.saved.as_ref() == Some(saved) {
            return;
        }
        if self.saved.as_ref().is_none_or(|old| &self.draft == old) {
            self.draft = saved.clone();
            self.fill(fields);
        }
        self.saved = Some(saved.clone());
    }

    pub(super) fn leave(&mut self) {
        #[cfg(not(target_os = "android"))]
        {
            self.comparison = Default::default();
        }
    }

    fn selected(&self) -> ThemeColor {
        self.role.unwrap_or(ThemeColor::Background)
    }
    fn fill(&self, fields: &mut Fields) {
        fields
            .get(Field::Colour)
            .set(shown(&self.draft, self.selected()));
    }

    pub(super) fn colour(&mut self, fields: &Fields, preview: &mut Option<CustomTheme>) {
        let Some(value) = rgb(fields.text(Field::Colour)) else {
            return;
        };
        let role = self.selected();
        if Palette::custom(&self.draft).color(role) != value {
            self.draft.colors.insert(role, value);
            *preview = Some(self.draft.clone());
        }
    }

    fn adopt(&mut self, theme: NamedTheme, fields: &mut Fields) {
        fields.get(Field::ThemeName).set(theme.name);
        self.draft = theme.palette;
        self.fill(fields);
        self.overwrite = None;
        self.removing = None;
    }

    fn confirming(&self, fields: &Fields) -> bool {
        self.overwrite.as_ref().is_some_and(|(name, _, next)| {
            name == fields.text(Field::ThemeName) && *next == self.draft
        })
    }

    fn save(&mut self, view: &View, fields: &Fields, cx: &Cx<'_>) {
        let name = fields.text(Field::ThemeName);
        if !valid_theme_name(name) {
            self.note = Some(Note::Name);
            return;
        }
        if let Some(previous) = view
            .settings
            .saved_themes
            .get(name)
            .filter(|old| **old != self.draft)
        {
            let replacement = (name.to_owned(), previous.clone(), self.draft.clone());
            if self.overwrite.as_ref() != Some(&replacement) {
                self.overwrite = Some(replacement);
                self.note = Some(Note::Exists);
                return;
            }
        }
        let Some(link) = cx.link else {
            self.note = Some(Note::NotSaved);
            return;
        };
        let update = link.patch_settings(SettingsPatch {
            theme: Some(Theme::Custom),
            custom_theme: Some(self.draft.clone()),
            save_theme: Some(NamedTheme {
                name: name.to_owned(),
                palette: self.draft.clone(),
            }),
            ..Default::default()
        });
        self.save.start(link, cx.redraw, async move {
            if update.await.is_ok() {
                Note::Saved
            } else {
                Note::NotSaved
            }
        });
    }

    fn forget(&mut self, index: usize, view: &View, cx: &Cx<'_>) {
        let Some(name) = view.settings.saved_themes.keys().nth(index) else {
            return;
        };
        if self.removing.as_ref() != Some(name) {
            self.removing = Some(name.clone());
            return;
        }
        self.removing = None;
        let Some(link) = cx.link else {
            self.note = Some(Note::NotRemoved);
            return;
        };
        let update = link.patch_settings(SettingsPatch {
            forget_theme: Some(name.clone()),
            ..Default::default()
        });
        self.save.start(link, cx.redraw, async move {
            if update.await.is_ok() {
                Note::Removed
            } else {
                Note::NotRemoved
            }
        });
    }
}

#[cfg(not(target_os = "android"))]
async fn import_file(link: Link, language: i18n::Language) -> Option<Result<NamedTheme, Note>> {
    let file = rfd::AsyncFileDialog::new()
        .add_filter(i18n::translate(language, "Theme JSON"), &["json"])
        .pick_file()
        .await?;
    let path = file.path().to_owned();
    Some(
        link.blocking(move || {
            use std::io::Read;
            let file = std::fs::File::open(path).map_err(|_| Note::NotOpened)?;
            let mut bytes = Vec::new();
            file.take(MAX_THEME_BYTES as u64 + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| Note::NotRead)?;
            decode(&bytes)
        })
        .await
        .unwrap_or(Err(Note::NotRead)),
    )
}

impl State {
    pub(super) fn prepare_appearance(&mut self, _view: &View) {
        let app = &mut self.appearance;
        if let Some(note) = app.save.take() {
            if note == Note::Saved {
                self.preview_theme = None;
                app.overwrite = None;
            }
            app.note = Some(note);
        }
        if let Some(success) = app.renderer.take() {
            app.failed = !success;
        }
        #[cfg(not(target_os = "android"))]
        {
            if let Some(result) = app.file.take().flatten() {
                match result {
                    Ok(theme) => {
                        app.adopt(theme, &mut self.fields);
                        self.preview_theme = Some(app.draft.clone());
                        app.note = Some(Note::Imported);
                    }
                    Err(note) => app.note = Some(note),
                }
            }
            if let Some(note) = app.export.take().flatten() {
                app.note = Some(note);
            }
            app.comparison.follow();
        }
    }

    pub(super) fn appearance_event(&mut self, act: Act, event: Event, cx: &Cx<'_>) -> bool {
        let app = &mut self.appearance;
        if act == Act::Roles {
            return app.roles.input(event);
        }
        if event != Event::Press {
            return false;
        }
        let Some(view) = cx.view else {
            return false;
        };
        let settings = &view.settings;
        let fields = &mut self.fields;
        let owner = cx.link.filter(|link| link.external_input_error().is_none());
        match act {
            Act::Theme(theme) => {
                self.preview_theme = None;
                patch(
                    cx,
                    SettingsPatch {
                        theme: Some(theme),
                        ..Default::default()
                    },
                );
            }
            Act::Accent(index) => {
                if let Some(accent) = ACCENTS.get(index) {
                    patch(
                        cx,
                        SettingsPatch {
                            accent: Some(accent.send),
                            ..Default::default()
                        },
                    );
                }
            }
            Act::Bar(edge) => patch(
                cx,
                SettingsPatch {
                    desktop_bar_position: Some(edge),
                    ..Default::default()
                },
            ),
            Act::Buttons(mode) => patch(
                cx,
                SettingsPatch {
                    window_buttons: Some(mode),
                    ..Default::default()
                },
            ),
            Act::Side(side) => patch(
                cx,
                SettingsPatch {
                    window_buttons_side: Some(side),
                    ..Default::default()
                },
            ),
            Act::Renderer(choice) => {
                if let Some(link) = owner
                    && !app.renderer.busy()
                    && choice != settings.renderer
                {
                    app.failed = false;
                    let request = link.patch_settings(SettingsPatch {
                        renderer: Some(choice),
                        ..Default::default()
                    });
                    app.renderer
                        .start(link, cx.redraw, async move { request.await.is_ok() });
                }
            }
            #[cfg(not(target_os = "android"))]
            Act::Compare => {
                if let (Some(link), Some(status)) = (owner, &self.renderer) {
                    app.comparison.start(status.active, link, cx.redraw);
                }
            }
            #[cfg(not(target_os = "android"))]
            Act::Cancel => app.comparison.cancel(),
            Act::Base(base) => {
                app.draft.base = base;
                app.fill(fields);
                self.preview_theme = Some(app.draft.clone());
            }
            Act::Select(role) => {
                app.role = Some(role);
                app.fill(fields);
            }
            Act::Reset => {
                app.draft.colors.remove(&app.selected());
                app.fill(fields);
                self.preview_theme = Some(app.draft.clone());
            }
            Act::Discard => {
                app.draft = settings.custom_theme.clone();
                app.fill(fields);
                self.preview_theme = None;
                app.overwrite = None;
                app.note = Some(Note::Discarded);
            }
            Act::Save => app.save(view, fields, cx),
            Act::Load(index) => {
                if let Some((name, palette)) = settings.saved_themes.iter().nth(index) {
                    app.adopt(
                        NamedTheme {
                            name: name.clone(),
                            palette: palette.clone(),
                        },
                        fields,
                    );
                    self.preview_theme = None;
                    app.note = None;
                    patch(
                        cx,
                        SettingsPatch {
                            theme: Some(Theme::Custom),
                            custom_theme: Some(palette.clone()),
                            ..Default::default()
                        },
                    );
                }
            }
            Act::Forget(index) => app.forget(index, view, cx),
            Act::Copy => match encode(fields.text(Field::ThemeName), &app.draft) {
                Err(reason) => app.note = Some(reason),
                Ok(document) => {
                    app.note = Some(if owner.is_some() && xen::clipboard::write(&document) {
                        Note::Copied
                    } else {
                        Note::InField
                    });
                    fields.get(Field::Exchange).set(document);
                }
            },
            Act::Import => match decode(fields.text(Field::Exchange).as_bytes()) {
                Ok(theme) => {
                    app.adopt(theme, fields);
                    self.preview_theme = Some(app.draft.clone());
                    app.note = Some(Note::Imported);
                }
                Err(reason) => app.note = Some(reason),
            },
            #[cfg(not(target_os = "android"))]
            Act::ImportFile => {
                if let Some(link) = owner {
                    app.file.start(
                        link,
                        cx.redraw,
                        import_file(link.clone(), i18n::shown(&view.languages).language),
                    );
                }
            }
            #[cfg(not(target_os = "android"))]
            Act::ExportFile => {
                if let Some(link) = owner {
                    match encode(fields.text(Field::ThemeName), &app.draft) {
                        Err(reason) => app.note = Some(reason),
                        Ok(json) => {
                            let language = i18n::shown(&view.languages).language;
                            let owner = link.clone();
                            app.export.start(link, cx.redraw, async move {
                                let file = rfd::AsyncFileDialog::new()
                                    .set_file_name("theme.json")
                                    .add_filter(i18n::translate(language, "Theme JSON"), &["json"])
                                    .save_file()
                                    .await?;
                                let path = file.path().to_owned();
                                let result =
                                    owner.blocking(move || std::fs::write(path, json)).await;
                                Some(if matches!(result, Ok(Ok(()))) {
                                    Note::Exported
                                } else {
                                    Note::NotExported
                                })
                            });
                        }
                    }
                }
            }
            Act::Roles => return false,
        }
        true
    }
}

fn backend_name(backend: Backend) -> &'static str {
    match backend {
        Backend::Vulkan => "Vulkan",
        Backend::OpenGl if cfg!(target_os = "android") => "OpenGL ES",
        Backend::OpenGl => "OpenGL",
        Backend::Software => "Software",
    }
}

impl Frame<'_> {
    pub(super) fn settings_appearance(&mut self, view: &View, flow: &mut Flow, state: &mut State) {
        let settings = &view.settings;
        let writable = state
            .link
            .as_ref()
            .and_then(Link::external_input_error)
            .is_none();
        let app = &mut state.appearance;
        let reduced = settings.reduced_motion;
        self.section(flow, "THEME");
        let wide = self.form == crate::view::Form::Wide;
        flow.gap(if wide { 14. } else { 12. });
        let row = flow.take(if wide { 47. } else { 44. });
        if flow.draw {
            let modes = [
                ("System", Theme::System),
                ("Light", Theme::Light),
                ("Dark", Theme::Dark),
                ("Custom", Theme::Custom),
            ];
            let current = modes
                .iter()
                .position(|(_, mode)| *mode == settings.theme)
                .unwrap_or_default();
            self.setting_choices(
                row,
                modes.map(|(name, mode)| (name, PageAct::Appearance(Act::Theme(mode)))),
                current,
                &mut app.theme,
                reduced,
                writable,
            );
        }
        flow.gap(14.);
        self.accent_swatches(flow, settings.accent);
        flow.gap(if wide { 14. } else { 16. });
        if self.form.header_has_window_buttons() {
            self.card(flow, |frame, flow| {
                frame.words(flow, frame.tr("Window"), 16., frame.palette.text, true);
                flow.gap(10.);
                frame.setting_note(
                    flow,
                    "As the system: the buttons at the left on macOS, at the right elsewhere.",
                );
                flow.gap(10.);
                let flags = (reduced, writable);
                frame.window_choice(
                    flow,
                    "Bar position",
                    [
                        ("Top", Act::Bar(DesktopBarPosition::Top)),
                        ("Bottom", Act::Bar(DesktopBarPosition::Bottom)),
                    ],
                    Act::Bar(settings.desktop_bar_position),
                    &mut app.bar,
                    flags,
                );
                flow.gap(10.);
                frame.window_choice(
                    flow,
                    "Buttons",
                    [
                        ("Always shown", Act::Buttons(WindowButtons::AlwaysShown)),
                        ("Show on approach", Act::Buttons(WindowButtons::OnApproach)),
                    ],
                    Act::Buttons(settings.window_buttons),
                    &mut app.buttons,
                    flags,
                );
                flow.gap(10.);
                frame.window_choice(
                    flow,
                    "Buttons side",
                    [
                        ("As the system", Act::Side(WindowButtonsSide::System)),
                        ("Left", Act::Side(WindowButtonsSide::Left)),
                        ("Right", Act::Side(WindowButtonsSide::Right)),
                    ],
                    Act::Side(settings.window_buttons_side),
                    &mut app.side,
                    flags,
                );
            });
            flow.gap(14.);
        }
        self.settings_renderer(flow, view, state.renderer.as_ref(), app, writable);
        flow.gap(18.);
        self.theme_editor(flow, view, app, &mut state.fields, writable);
        flow.gap(16.);
        if !cfg!(target_os = "android") {
            self.setting_toggle(
                flow,
                "Keep icons when the bar is closed",
                "A closed bar shows only its pictures. Off, a closed bar is not shown at all.",
                settings.collapse_to_icons,
                Preference::CollapseToIcons,
            );
        }
        self.setting_toggle(flow,"Each extension on its own page","On, each page an extension adds has its own place in the navigation. Off, they share one place, Extensions, which switches between them; a single page keeps its own place.",!settings.extension_pages_together,Preference::ExtensionPagesApart);
        self.setting_toggle(
            flow,
            "Reduce motion",
            "Turn off decorative animation.",
            settings.reduced_motion,
            Preference::ReducedMotion,
        );
    }

    fn window_choice<const N: usize>(
        &mut self,
        flow: &mut Flow,
        title: &str,
        choices: [(&str, Act); N],
        current: Act,
        marker: &mut Marker,
        (reduced, writable): (bool, bool),
    ) {
        let title = self.tr(title);
        let width = (choices
            .iter()
            .map(|(text, _)| self.choice_width(self.tr(text)))
            .sum::<f32>()
            + 8.)
            .min(flow.w);
        let stacked = self.width(title, 14., true) + 12. > flow.w - width;
        if stacked {
            self.words(flow, title, 14., self.palette.text, true);
            flow.gap(6.);
        }
        let row = flow.take(47.);
        if flow.draw {
            if !stacked {
                self.line(row, title, 14., self.palette.text, true, Align::Start);
            }
            let at = choices
                .iter()
                .position(|(_, choice)| *choice == current)
                .unwrap_or_default();
            self.setting_choices(
                row.at(row.w - width, 0., width, row.h),
                choices.map(|(title, act)| (title, PageAct::Appearance(act))),
                at,
                marker,
                reduced,
                writable,
            );
        }
    }

    fn accent_swatches(&mut self, flow: &mut Flow, selected: [u8; 3]) {
        self.setting_note(flow, "Accent colour");
        let wide = self.form == crate::view::Form::Wide;
        flow.gap(if wide { 10. } else { 8. });
        let p = self.palette;
        let width = ACCENTS
            .iter()
            .map(|accent| self.width(self.tr(accent.name), 12., false) + 14.)
            .fold(if wide { 54. } else { 66. }, f32::max)
            .min(flow.w.max(1.));
        let per = (((flow.w + if wide { 14. } else { 0. }) / width).floor() as usize).max(1);
        for (i, accent) in ACCENTS.iter().enumerate() {
            let rect = Rect::new(
                flow.x + (i % per) as f32 * width,
                flow.y,
                if wide { width - 14. } else { width },
                66.,
            );
            if flow.draw && self.scene.visible(rect).h > 0. {
                let active = selected == accent.send;
                let name = self.tr(accent.name);
                let target = id(Act::Accent(i));
                let rgb = |[r, g, b]: [u8; 3]| (r, g, b);
                let (send, receive) = if i == 0 {
                    (theme::DARK.send, theme::DARK.receive)
                } else {
                    (rgb(accent.send), rgb(accent.receive))
                };
                self.scene.describe(
                    Description::new(Role::Button, rect)
                        .target(target)
                        .name(name)
                        .value(Value::Selected(active)),
                    |s| {
                        let disc = rect.at((rect.w - 40.) / 2., 1., 40., 40.);
                        let line = if active {
                            p.text
                        } else if s.feedback.hovered == Some(target) {
                            p.muted
                        } else {
                            p.border
                        };
                        icons::ring(s, disc, 20., line);
                        if active {
                            icons::ring(s, disc.inset(1., 1.), 19., line);
                        }
                        let circle = disc.inset(5., 5.);
                        s.quad(circle, 15., ink(send));
                        s.clip(circle.at(15., 0., 15., 30.), |s| {
                            s.quad(circle, 15., ink(receive))
                        });
                        s.control(rect, target);
                    },
                );
                self.line(
                    rect.band(44., 20.),
                    name,
                    12.,
                    if active { p.text } else { p.muted },
                    false,
                    Align::Center,
                );
            }
            if (i + 1) % per == 0 || i + 1 == ACCENTS.len() {
                flow.gap(if wide && i + 1 == ACCENTS.len() {
                    61.
                } else {
                    70.
                });
            }
        }
    }

    fn settings_renderer(
        &mut self,
        flow: &mut Flow,
        view: &View,
        status: Option<&xen::RendererStatus>,
        app: &mut Appearance,
        writable: bool,
    ) {
        let p = self.palette;
        self.setting_title(flow, "Graphics renderer");
        let language = self.language;
        let name = |backend| i18n::translate(language, backend_name(backend));
        let words = |key: &str, value: &str| i18n::format(language, key, &[("renderer", value)]);
        match status {
            Some(status) => {
                self.words(
                    flow,
                    &words("In use now: {renderer}", name(status.active)),
                    14.,
                    p.text,
                    false,
                );
                for &(backend, failure) in &status.failures {
                    let note = match failure {
                        xen::RendererFailure::NotCompiled => {
                            "{renderer} is not included in this build."
                        }
                        xen::RendererFailure::SoftwareAdapter => {
                            "Automatic selection skipped the basic {renderer} software adapter."
                        }
                        xen::RendererFailure::Presentation => {
                            "{renderer} stopped working while this window was open."
                        }
                        _ => "{renderer} could not start on this display.",
                    };
                    self.words(flow, &words(note, name(backend)), 13., p.muted, false);
                }
            }
            None => self.setting_note(flow, "This window does not report a native renderer."),
        }
        let choices = [
            ("Automatic", Renderer::Auto),
            (backend_name(Backend::Vulkan), Renderer::Vulkan),
            (backend_name(Backend::OpenGl), Renderer::OpenGl),
            (backend_name(Backend::Software), Renderer::Software),
        ];
        let selected = choices
            .iter()
            .position(|(_, choice)| *choice == view.settings.renderer)
            .unwrap_or_default();
        self.words(
            flow,
            &words("Saved preference: {renderer}", self.tr(choices[selected].0)),
            13.,
            p.muted,
            false,
        );
        flow.gap(8.);
        let row = flow.take(44.);
        if flow.draw {
            self.setting_choices(
                row,
                choices.map(|(title, choice)| (title, PageAct::Appearance(Act::Renderer(choice)))),
                selected,
                &mut app.backend,
                view.settings.reduced_motion,
                writable && !app.renderer.busy(),
            );
        }
        flow.gap(8.);
        if app.failed {
            self.setting_note(
                flow,
                "The renderer preference could not be saved. Try again.",
            );
        }
        self.setting_note(
            flow,
            if cfg!(target_os = "android") {
                "Restart Peersus to apply renderer changes."
            } else {
                "Renderer changes apply the next time you open a window."
            },
        );
        let order = [Backend::Vulkan, Backend::OpenGl, Backend::Software]
            .map(name)
            .join(" · ");
        self.words(
            flow,
            &i18n::format(
                language,
                "Automatic tries these renderers in order: {renderers}",
                &[("renderers", &order)],
            ),
            13.,
            p.muted,
            false,
        );
        #[cfg(not(target_os = "android"))]
        if let Some(status) = status {
            app.comparison.draw(self, flow, status.active, writable);
        }
    }

    fn theme_editor(
        &mut self,
        flow: &mut Flow,
        view: &View,
        app: &mut Appearance,
        fields: &mut Fields,
        writable: bool,
    ) {
        let outer = self.palette;
        if theme::contrast_ratio(outer.text, outer.surface) < READABLE {
            self.palette = match app.draft.base {
                ThemeBase::Dark => theme::DARK,
                ThemeBase::Light => theme::LIGHT,
            };
        }
        let p = self.palette;
        // A bad palette must never hide the controls which repair it.
        let pad = 14.;
        let start = flow.y;
        let mut inner = Flow {
            x: flow.x + pad,
            w: (flow.w - 2. * pad).max(0.),
            y: start + pad,
            draw: false,
        };
        self.theme_in(&mut inner, view, app, fields, writable);
        let card = flow.take(inner.y - start + pad);
        if flow.draw && self.scene.visible(card).h > 0. {
            self.scene.quad(card, 12., ink(p.surface));
            inner.y = start + pad;
            inner.draw = true;
            self.theme_in(&mut inner, view, app, fields, writable);
        }
        self.palette = outer;
    }

    fn theme_in(
        &mut self,
        flow: &mut Flow,
        view: &View,
        app: &mut Appearance,
        fields: &mut Fields,
        writable: bool,
    ) {
        let p = self.palette;
        let palette = Palette::custom(&app.draft);
        self.setting_title(flow, "CUSTOM THEME");
        self.setting_note(flow,"Choose an element and type its colour. The preview and the whole interface follow as you type; nothing is saved until you save the theme.");
        if let Some(note) = app.note {
            flow.gap(10.);
            self.words(flow, self.tr(note.text()), 13., p.text, false);
        }
        if let Some((text, surface)) = unreadable(palette) {
            flow.gap(10.);
            let warning = i18n::format(
                self.language,
                "Low contrast: “{text}” on “{surface}” may be hard to read.",
                &[
                    ("text", self.tr(title(text))),
                    ("surface", self.tr(title(surface))),
                ],
            );
            self.words(flow, &warning, 13., p.warning, false);
        }
        flow.gap(12.);
        let base = flow.take(36.);
        if flow.draw {
            let w = (base.w.min(320.) - 8.) / 2.;
            for (i, (name, choice)) in [
                ("Dark base", ThemeBase::Dark),
                ("Light base", ThemeBase::Light),
            ]
            .into_iter()
            .enumerate()
            {
                let rect = base.at(i as f32 * (w + 8.), 0., w, base.h);
                self.button(rect, self.tr(name), id(Act::Base(choice)), true);
                if choice == app.draft.base {
                    icons::ring(self.scene, rect, 8., p.send);
                }
            }
        }
        flow.gap(10.);
        let roles = flow.take(190.);
        let selected = app.selected();
        if flow.draw {
            let language = self.language;
            let face = &self.faces.regular;
            self.watch_scroll(roles, id(Act::Roles));
            app.roles.paint(
                self.scene,
                roles,
                ROLES.len(),
                38.,
                id(Act::Roles),
                |s, i, row| {
                    let (role, label) = ROLES[i];
                    let label = i18n::translate(language, label);
                    let target = id(Act::Select(role));
                    let [r, g, b] = palette.color(role);
                    let chosen = selected == role;
                    s.describe(
                        Description::new(Role::Button, row)
                            .target(target)
                            .name(label)
                            .value(Value::Selected(chosen)),
                        |s| {
                            let rect = row.inset(0., 2.);
                            if chosen || s.feedback.hovered == Some(target) {
                                s.quad(rect, 8., ink(p.raised));
                            }
                            if chosen {
                                icons::ring(s, rect, 8., p.send);
                            }
                            let swatch = rect.at(10., 9., 16., 16.);
                            s.quad(swatch, 4., ink((r, g, b)));
                            icons::ring(s, swatch, 4., p.muted);
                            face.label(label, 14., ink(p.text))
                                .shrink_to_fit(10.)
                                .paint(s, rect.at(34., 0., rect.w - 42., rect.h));
                            s.control(row, target);
                        },
                    );
                },
            );
            self.scrollbar(roles, &mut app.roles, id(Act::Roles));
        }
        flow.gap(10.);
        let edit = i18n::format(
            self.language,
            "Editing: {element}",
            &[("element", self.tr(title(selected)))],
        );
        self.words(flow, &edit, 15., p.text, true);
        flow.gap(8.);
        self.setting_input(flow, fields, Field::Colour, "#RRGGBB");
        if rgb(fields.text(Field::Colour)).is_none() {
            flow.gap(6.);
            self.setting_note(flow, Note::Hex.text());
        }
        flow.gap(10.);
        self.theme_preview(flow, palette, selected);
        for (label, act) in [
            ("Reset selected element", Act::Reset),
            ("Discard changes", Act::Discard),
        ] {
            flow.gap(10.);
            self.button_row(flow, label, id(act), true);
        }
        flow.gap(12.);
        self.setting_input(flow, fields, Field::ThemeName, "Your theme name");
        flow.gap(8.);
        self.button_row(
            flow,
            if app.confirming(fields) {
                "Confirm replace existing theme"
            } else {
                "Save named theme"
            },
            id(Act::Save),
            !app.save.busy(),
        );
        flow.gap(14.);
        self.section(flow, "SAVED THEME LIBRARY");
        for (i, name) in view.settings.saved_themes.keys().enumerate() {
            flow.gap(8.);
            let load = i18n::format(self.language, "Load {name}", &[("name", name)]);
            let remove = self.tr(if app.removing.as_ref() == Some(name) {
                "Confirm removal"
            } else {
                "Remove"
            });
            let w = self.button_width(&load).min(flow.w);
            let other = self.button_width(remove).min(flow.w);
            let stacked = w + other + 8. > flow.w;
            let row = flow.take(if stacked { 68. } else { 30. });
            if flow.draw {
                self.button(row.at(0., 0., w, 30.), &load, id(Act::Load(i)), true);
                let (x, y) = if stacked { (0., 38.) } else { (w + 8., 0.) };
                self.button(
                    row.at(x, y, other, 30.),
                    remove,
                    id(Act::Forget(i)),
                    !app.save.busy(),
                );
            }
        }
        flow.gap(16.);
        self.section(flow, "IMPORT / EXPORT");
        flow.gap(10.);
        self.button_row(flow, "Export / copy theme JSON", id(Act::Copy), writable);
        flow.gap(10.);
        self.setting_input(
            flow,
            fields,
            Field::Exchange,
            "Paste exported theme JSON here",
        );
        flow.gap(10.);
        self.button_row(flow, "Import JSON for preview", id(Act::Import), true);
        #[cfg(not(target_os = "android"))]
        for (label, act) in [
            ("Import theme file…", Act::ImportFile),
            ("Export theme file…", Act::ExportFile),
        ] {
            flow.gap(10.);
            self.button_row(
                flow,
                label,
                id(act),
                writable && !app.file.busy() && !app.export.busy(),
            );
        }
    }

    fn theme_preview(&mut self, flow: &mut Flow, p: Palette, role: ThemeColor) {
        use ThemeColor::*;
        let height = if matches!(role, Portal | PortalText) {
            170.
        } else {
            104.
        };
        let area = flow.take(height);
        if !flow.draw || self.scene.visible(area).h <= 0. {
            return;
        }
        self.scene.quad(area, 10., ink(p.border));
        self.scene.quad(area.inset(2., 2.), 8., ink(p.background));
        let row = area.inset(12., 8.);
        let example = row.at(0., 26., row.w, row.h - 26.);
        let [r, g, b] = p.color(role);
        let colour = (r, g, b);
        let (caption, words, fill, fg) = match role {
            Header => (
                "Top header",
                "Header · navigation and window controls",
                p.header,
                p.text,
            ),
            Sidebar => ("Sidebar", "Appearance", p.sidebar, p.text),
            Icons | ActiveIcons => ("Navigation icon", "", p.background, colour),
            Minimise | Maximise | Close => ("Window control (preview only)", "", colour, p.text),
            Portal | PortalText => (
                "Portal disc and its text",
                "PORTAL",
                p.portal,
                p.portal_text,
            ),
            Button | ButtonText => ("Primary button", "Primary action", p.button, p.button_text),
            Warning | WarningBackground => (
                "Warning notice",
                "Warning: verify received files.",
                p.warning_background,
                p.warning,
            ),
            ScannerOutline => ("Camera detection marker", "", p.good, p.scanner_outline),
            Send | Receive | Good | Bad => (
                "Transfer or connection indicator",
                match role {
                    Send => "Sending →",
                    Receive => "← Receiving",
                    Good => "● Connected · Complete",
                    _ => "● Offline · Failed",
                },
                p.background,
                colour,
            ),
            Text | Muted => (
                "Text on the page",
                if role == Text {
                    "Primary text — names and headings"
                } else {
                    "Secondary text — descriptions and details"
                },
                p.background,
                colour,
            ),
            _ => (
                "Surface and border",
                "Panel / page content",
                if role == Border { p.surface } else { colour },
                p.text,
            ),
        };
        let heading = i18n::format(
            self.language,
            "PREVIEW — {element}",
            &[("element", self.tr(caption))],
        );
        self.cut_line(row.band(0., 22.), &heading, 12., p.text);
        let icon = glyph::name_of_tab(SettingsTab::Appearance);
        let tile = match role {
            Icons | ActiveIcons => {
                return icons::plain(self.scene, example.at(0., 10., 32., 32.), icon, fg);
            }
            Minimise | Maximise | Close => {
                return self
                    .scene
                    .quad(example.at(0., 10., 30., 30.), 15., ink(fill));
            }
            ScannerOutline => {
                let dot = example.at(0., 10., 40., 40.);
                self.scene.quad(dot, 20., ink(fg));
                self.scene.quad(dot.inset(2., 2.), 18., ink(fill));
                return;
            }
            Portal | PortalText => example.at(0., 0., 120., 120.),
            Button | ButtonText => example.at(0., 0., example.w.min(200.), 44.),
            _ => example,
        };
        self.scene.quad(
            tile,
            if matches!(role, Portal | PortalText) {
                60.
            } else {
                8.
            },
            ink(fill),
        );
        if role == Sidebar {
            icons::plain(self.scene, tile.at(10., 16., 22., 22.), icon, p.icons);
        }
        if matches!(role, Surface | Raised | Border | Background) {
            icons::ring(self.scene, tile, 8., p.border);
        }
        self.label(self.tr(words), 15., fg, false)
            .shrink_to_fit(10.)
            .align(Align::Center)
            .paint(self.scene, tile.inset(6., 0.));
    }
}

#[cfg(not(target_os = "android"))]
pub(crate) use bench::run_renderer_sample;

/// The comparison runs the same local, synthetic history in a disposable process for each
/// exact backend. No owner, connection, account or real file is opened by a worker.
#[cfg(not(target_os = "android"))]
mod bench {
    use super::{Act, Flow, Frame, Link, backend_name, id, ink};
    use crate::{i18n, replay_fixture, theme, view};
    use cpu_time::ThreadTime;
    use serde::{Deserialize, Serialize};
    use std::{
        cell::Cell,
        io::Write,
        process::{ExitCode, Stdio},
        rc::Rc,
        time::{Duration, Instant},
    };
    use tokio::{
        io::AsyncReadExt,
        process::Command,
        sync::{mpsc, oneshot},
    };
    use xen::{Backend, Element, Rect, Redraw, Render, Scene, WindowCommand};
    const BACKENDS: &[Backend] = &[Backend::Vulkan, Backend::OpenGl, Backend::Software];
    const ARG: &str = "--renderer-sample";
    const LIMIT: Duration = Duration::from_secs(8);
    const MAX_OUTPUT: u64 = 4096;
    const WARMUP: usize = 12;
    const FRAMES: usize = 72;

    #[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
    struct Metrics {
        pub p50_ms: f64,
        pub p95_ms: f64,
        pub p99_ms: f64,
        pub cpu_percent: f64,
        pub resident_bytes: usize,
    }

    impl Metrics {
        fn resident_mib(self) -> f64 {
            self.resident_bytes as f64 / 1_048_576.
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    enum Failure {
        Unavailable,
        TimedOut,
        Interrupted,
        NoCounters,
        SceneMismatch,
    }

    type Reading = Result<Metrics, Failure>;

    #[derive(Serialize, Deserialize)]
    struct WorkerReport {
        renderer: String,
        reading: Reading,
    }

    #[derive(Debug, PartialEq)]
    struct Report {
        pub baseline: Backend,
        pub rows: Vec<(Backend, Reading)>,
    }

    #[derive(Debug, PartialEq, Eq)]
    enum Recommendation {
        NoBaseline,
        OnlyBaseline,
        Keep,
        Smoother(Backend),
        LessCpu(Backend),
        LessMemory(Backend),
    }

    impl Report {
        pub fn recommend(&self) -> Recommendation {
            let Some(base) = self
                .rows
                .iter()
                .find(|(backend, _)| *backend == self.baseline)
                .and_then(|(_, reading)| reading.as_ref().ok())
            else {
                return Recommendation::NoBaseline;
            };
            let mut others = self
                .rows
                .iter()
                .filter(|(backend, _)| *backend != self.baseline)
                .filter_map(|(backend, reading)| {
                    reading.as_ref().ok().map(|metrics| (*backend, metrics))
                })
                .peekable();
            if others.peek().is_none() {
                return Recommendation::OnlyBaseline;
            }

            // Don't recommend marginal differences or a faster tail that comes with conspicuously
            // worse typical frames or resource use. Order: smoother frames, less CPU, less RAM.
            let mut smoother = None;
            let mut less_cpu = None;
            let mut less_memory = None;
            let headroom = |value: f64, baseline: f64, fraction: f64, minimum: f64| {
                value - baseline <= (baseline * fraction).max(minimum)
            };
            for (backend, candidate) in others {
                if !headroom(candidate.p50_ms, base.p50_ms, 0.10, 0.5)
                    || !headroom(candidate.p95_ms, base.p95_ms, 0.10, 0.5)
                    || !headroom(candidate.cpu_percent, base.cpu_percent, 0.20, 5.)
                    || !headroom(candidate.resident_mib(), base.resident_mib(), 0.25, 8.)
                {
                    continue;
                }
                let consider =
                    |best: &mut Option<(Backend, f64)>, value: f64, base: f64, enough: f64| {
                        if base - value >= enough && best.is_none_or(|(_, lowest)| value < lowest) {
                            *best = Some((backend, value));
                        }
                    };
                consider(
                    &mut smoother,
                    candidate.p95_ms,
                    base.p95_ms,
                    (base.p95_ms * 0.10).max(0.75),
                );
                consider(
                    &mut less_cpu,
                    candidate.cpu_percent,
                    base.cpu_percent,
                    (base.cpu_percent * 0.15).max(3.),
                );
                consider(
                    &mut less_memory,
                    candidate.resident_mib(),
                    base.resident_mib(),
                    (base.resident_mib() * 0.20).max(16.),
                );
            }
            if let Some((backend, _)) = smoother {
                Recommendation::Smoother(backend)
            } else if let Some((backend, _)) = less_cpu {
                Recommendation::LessCpu(backend)
            } else if let Some((backend, _)) = less_memory {
                Recommendation::LessMemory(backend)
            } else {
                Recommendation::Keep
            }
        }
    }

    enum Update {
        Started(Backend),
        Finished(Report),
        Cancelled,
    }

    async fn compare(
        baseline: Backend,
        updates: mpsc::Sender<Update>,
        mut cancel: oneshot::Receiver<()>,
    ) {
        let candidates = std::iter::once(baseline).chain(
            BACKENDS
                .iter()
                .copied()
                .filter(|backend| *backend != baseline),
        );
        let mut rows = Vec::with_capacity(BACKENDS.len());
        for backend in candidates {
            if updates.send(Update::Started(backend)).await.is_err() {
                return;
            }
            let Some(reading) = measure(backend, &mut cancel).await else {
                let _ = updates.send(Update::Cancelled).await;
                return;
            };
            rows.push((backend, reading));
        }
        let _ = updates
            .send(Update::Finished(Report { baseline, rows }))
            .await;
    }

    async fn measure(backend: Backend, cancel: &mut oneshot::Receiver<()>) -> Option<Reading> {
        // Check before spawning: cancellation may already have arrived between two samples.
        if !matches!(cancel.try_recv(), Err(oneshot::error::TryRecvError::Empty)) {
            return None;
        }
        let child = std::env::current_exe().and_then(|program| {
            Command::new(program)
                .args([ARG, backend_name(backend)])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .kill_on_drop(true)
                .spawn()
        });
        let Ok(mut child) = child else {
            return Some(Err(Failure::Interrupted));
        };
        let Some(stdout) = child.stdout.take() else {
            return Some(Err(Failure::Interrupted));
        };
        let read = async {
            let mut output = Vec::new();
            stdout
                .take(MAX_OUTPUT)
                .read_to_end(&mut output)
                .await
                .ok()?;
            let ended = child.wait().await.ok()?;
            if !ended.success() || output.len() as u64 == MAX_OUTPUT {
                return None;
            }
            let report = serde_json::from_slice::<WorkerReport>(&output).ok()?;
            (report.renderer == backend_name(backend)).then_some(report.reading)
        };
        let outcome = tokio::select! {
            biased;
            _ = cancel => None,
            result = tokio::time::timeout(LIMIT, read) => Some(match result {
                Ok(report) => report.unwrap_or(Err(Failure::Interrupted)),
                Err(_) => Err(Failure::TimedOut),
            }),
        };
        if !matches!(child.try_wait(), Ok(Some(_))) {
            let _ = child.start_kill();
            let _ = tokio::time::timeout(Duration::from_millis(500), child.wait()).await;
        }
        outcome
    }

    fn measure_metrics(
        intervals: &mut [Duration],
        cpu: Duration,
        elapsed: Duration,
        memory: usize,
    ) -> Option<Metrics> {
        if intervals.is_empty() || elapsed.is_zero() || memory == 0 {
            return None;
        }
        intervals.sort_unstable();
        let rank = |percent: usize| intervals[(intervals.len() * percent).div_ceil(100) - 1];
        Some(Metrics {
            p50_ms: rank(50).as_secs_f64() * 1_000.,
            p95_ms: rank(95).as_secs_f64() * 1_000.,
            p99_ms: rank(99).as_secs_f64() * 1_000.,
            cpu_percent: 100. * cpu.as_secs_f64() / elapsed.as_secs_f64(),
            resident_bytes: memory,
        })
    }

    fn failure_words(failure: Failure) -> &'static str {
        match failure {
            Failure::Unavailable => "Could not start on this display",
            Failure::TimedOut => "Timed out",
            Failure::Interrupted => "Test did not finish",
            Failure::NoCounters => "CPU or memory counters unavailable",
            Failure::SceneMismatch => "Test frame did not match the scene",
        }
    }

    struct Sample {
        done: Rc<Cell<Option<Reading>>>,
        face: xen::Typeface,
        frames: usize,
        start: Option<(Instant, ThreadTime)>,
        last: Option<Instant>,
        intervals: Vec<Duration>,
        verified: bool,
    }

    impl Sample {
        fn record(&mut self) -> Option<Reading> {
            self.frames += 1;
            if self.frames == WARMUP {
                if !self.verified {
                    return Some(Err(Failure::SceneMismatch));
                }
                let Ok(cpu) = ThreadTime::try_now() else {
                    return Some(Err(Failure::NoCounters));
                };
                let now = Instant::now();
                self.start = Some((now, cpu));
                self.last = Some(now);
            } else if let Some(last) = &mut self.last {
                let now = Instant::now();
                self.intervals.push(now.duration_since(*last));
                *last = now;
                if self.intervals.len() == FRAMES {
                    return Some(
                        (|| {
                            let (start, cpu) = self.start.take()?;
                            measure_metrics(
                                &mut self.intervals,
                                cpu.try_elapsed().ok()?,
                                now.duration_since(start),
                                memory_stats::memory_stats()?.physical_mem,
                            )
                        })()
                        .ok_or(Failure::NoCounters),
                    );
                }
            }
            None
        }
    }

    impl Render for Sample {
        type Action = ();
        fn frame_finished(&mut self) {
            if let Some(result) = self.record() {
                self.done.set(Some(result));
            }
        }
        fn take_window_command(&mut self) -> Option<WindowCommand> {
            self.done.get().is_some().then_some(WindowCommand::Close)
        }
        fn render(&mut self, s: &mut Scene<()>, bounds: Rect) -> Option<Duration> {
            let p = theme::DARK;
            s.quad(bounds, 0., ink(p.background));
            s.quad(bounds.at(18., 18., 12., 12.), 0., ink(p.send));
            self.face
                .label(
                    i18n::translate(i18n::Language::ENGLISH, "Renderer comparison"),
                    14.,
                    ink(p.text),
                )
                .paint(s, bounds.at(38., 12., bounds.w - 60., 26.));
            let phase = self.frames % replay_fixture::REPLAY_FRAMES;
            let peer = peersus_core::model::PeerId("synthetic-renderer-peer".to_owned());
            let w = (bounds.w - 46.) / 2.;
            let h = (bounds.h - 62.) / 7.;
            for i in 0..14 {
                let item = view::progress(&replay_fixture::transfer(i, &peer, None, phase));
                let row = bounds.at(
                    18. + (i / 7) as f32 * (w + 10.),
                    44. + (i % 7) as f32 * h,
                    w,
                    h - 7.,
                );
                s.quad(row, 10., ink(p.surface));
                let tone = if item.incoming { p.receive } else { p.send };
                self.face
                    .label(&item.name, 15., ink(p.text))
                    .paint(s, row.at(12., 4., row.w - 24., 22.));
                self.face
                    .label(
                        &view::history_line_in(i18n::Language::ENGLISH, &item),
                        13.,
                        ink(p.muted),
                    )
                    .paint(s, row.at(12., 26., row.w - 24., 20.));
                s.quad(
                    row.at(
                        12.,
                        row.h - 10.,
                        (w - 24.) * f32::from(item.percent) / 100.,
                        4.,
                    ),
                    2.,
                    ink(tone),
                );
            }
            self.verified=s.primitives.iter().any(|primitive|matches!(primitive,xen::Primitive::Quad{rect,color,..} if rect.w==12. && rect.h==12. && *color==ink(p.send))) && bounds.h>62. && bounds.w>46.;
            Some(Duration::ZERO)
        }
    }

    pub(crate) fn run_renderer_sample(args: &[String]) -> Option<ExitCode> {
        if args.first().is_none_or(|value| value != ARG) {
            return None;
        }
        let [_, name] = args else {
            return Some(ExitCode::FAILURE);
        };
        let Some(backend) = BACKENDS
            .iter()
            .copied()
            .find(|b| backend_name(*b).eq_ignore_ascii_case(name))
        else {
            return Some(ExitCode::FAILURE);
        };
        let Ok(face) = xen::Typeface::new(crate::font::BYTES) else {
            return Some(ExitCode::FAILURE);
        };
        let done = Rc::new(Cell::new(None));
        let app = Sample {
            done: done.clone(),
            face,
            frames: 0,
            start: None,
            last: None,
            intervals: Vec::with_capacity(FRAMES),
            verified: false,
        };
        let reading = match xen::run_with_renderer("Peersus", xen::Renderer::Exact(backend), app) {
            Ok(()) => done.take().unwrap_or(Err(Failure::Interrupted)),
            Err(_) => Err(Failure::Unavailable),
        };
        let report = WorkerReport {
            renderer: backend_name(backend).to_owned(),
            reading,
        };
        let mut output = std::io::stdout().lock();
        Some(
            if serde_json::to_writer(&mut output, &report).is_ok()
                && writeln!(output).is_ok()
                && output.flush().is_ok()
            {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            },
        )
    }

    #[derive(Default)]
    enum Run {
        #[default]
        Idle,
        Running(Backend),
        Stopping,
        Cancelled,
        Interrupted,
        Finished(Report),
    }
    #[derive(Default)]
    pub(super) struct Comparison {
        run: Run,
        cancel: Option<oneshot::Sender<()>>,
        events: Option<mpsc::Receiver<Update>>,
    }

    impl Comparison {
        pub(super) fn start(&mut self, active: Backend, link: &Link, redraw: Option<&Redraw>) {
            if self.events.is_some() || link.external_input_error().is_some() {
                return;
            }
            let (stop, cancel) = oneshot::channel();
            let (updates, mut events) = mpsc::channel(2);
            let (send, read) = mpsc::channel(2);
            self.cancel = Some(stop);
            self.events = Some(read);
            self.run = Run::Running(active);
            let wake = redraw.cloned();
            link.executor().spawn(compare(active, updates, cancel));
            link.executor().spawn(async move {
                while let Some(event) = events.recv().await {
                    if send.send(event).await.is_err() {
                        return;
                    }
                    if let Some(wake) = &wake {
                        wake.request();
                    }
                }
                drop(send);
                if let Some(wake) = wake {
                    wake.request();
                }
            });
        }
        pub(super) fn cancel(&mut self) {
            if let Some(stop) = self.cancel.take() {
                self.run = Run::Stopping;
                let _ = stop.send(());
            }
        }
        pub(super) fn follow(&mut self) {
            let Some(events) = &mut self.events else {
                return;
            };
            loop {
                match events.try_recv() {
                    Ok(Update::Started(backend)) => {
                        if !matches!(self.run, Run::Stopping) {
                            self.run = Run::Running(backend);
                        }
                    }
                    Ok(Update::Finished(report)) => {
                        self.run = Run::Finished(report);
                        break;
                    }
                    Ok(Update::Cancelled) => {
                        self.run = Run::Cancelled;
                        break;
                    }
                    Err(mpsc::error::TryRecvError::Disconnected) => {
                        self.run = Run::Interrupted;
                        break;
                    }
                    Err(mpsc::error::TryRecvError::Empty) => return,
                }
            }
            self.cancel = None;
            self.events = None;
        }
        pub(super) fn draw(
            &self,
            frame: &mut Frame<'_>,
            flow: &mut Flow,
            active: Backend,
            writable: bool,
        ) {
            flow.gap(8.);
            frame.setting_note(flow,"Run a short test in temporary windows. Results stay on this device. Leaving this page stops the test.");
            flow.gap(8.);
            if self.events.is_some() {
                frame.button_row(flow, "Cancel", id(Act::Cancel), self.cancel.is_some());
            } else {
                frame.button_row(flow, "Compare renderers", id(Act::Compare), writable);
            }
            flow.gap(8.);
            let language = frame.language;
            let words = |key: &str, backend| {
                i18n::format(
                    language,
                    key,
                    &[("renderer", i18n::translate(language, backend_name(backend)))],
                )
            };
            match &self.run {
                Run::Idle => {}
                Run::Running(backend) => frame.words(
                    flow,
                    &words("Testing {renderer}…", *backend),
                    13.,
                    frame.palette.muted,
                    false,
                ),
                Run::Stopping => frame.setting_note(flow, "Stopping renderer comparison…"),
                Run::Cancelled => frame.setting_note(flow, "Renderer comparison cancelled."),
                Run::Interrupted => {
                    frame.setting_note(flow, "Renderer comparison could not finish. Try again.")
                }
                Run::Finished(report) => {
                    for (backend, reading) in &report.rows {
                        let title = if *backend == report.baseline {
                            words("{renderer} (baseline)", *backend)
                        } else {
                            frame.tr(backend_name(*backend)).to_owned()
                        };
                        frame.words(flow, &title, 14., frame.palette.text, true);
                        match reading {
                            Ok(m) => {
                                for (name, value) in [
                                    ("p50 (ms)", m.p50_ms),
                                    ("p95 (ms)", m.p95_ms),
                                    ("Main CPU (%)", m.cpu_percent),
                                    ("RAM (MiB)", m.resident_mib()),
                                ] {
                                    frame.fact(flow, name, &format!("{value:.1}"));
                                }
                            }
                            Err(reason) => frame.setting_note(flow, failure_words(*reason)),
                        }
                    }
                    frame.setting_note(flow,"p50 is the typical frame time; p95 shows the slower frames. CPU is a percentage of one core.");
                    let recommendation = if active != report.baseline {
                        frame.tr("The active renderer changed. Rerun the test for a current baseline.").to_owned()
                    } else {
                        match report.recommend(){
                        Recommendation::NoBaseline=>frame.tr("No recommendation: the current renderer could not be measured. Try again.").to_owned(),
                        Recommendation::OnlyBaseline=>frame.tr("No recommendation: only the current renderer could be measured.").to_owned(),
                        Recommendation::Keep=>frame.tr("Keep the current renderer. No alternative showed a clear gain without a trade-off.").to_owned(),
                        Recommendation::Smoother(b)=>words("Try {renderer}: its slow frames were shorter in this test.",b),
                        Recommendation::LessCpu(b)=>words("Try {renderer}: it used less main-thread CPU in this test.",b),
                        Recommendation::LessMemory(b)=>words("Try {renderer}: it used less memory in this test.",b),
                    }
                    };
                    frame.words(flow, &recommendation, 14., frame.palette.text, false);
                }
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn nearest_rank_frame_times_and_one_core_cpu_use_the_measured_interval() {
            let mut samples: Vec<_> = (1..=20).rev().map(Duration::from_millis).collect();
            let observed = measure_metrics(
                &mut samples,
                Duration::from_millis(40),
                Duration::from_millis(200),
                2_097_152,
            )
            .unwrap();
            assert!((observed.p50_ms - 10.).abs() < 0.001);
            assert!((observed.p95_ms - 19.).abs() < 0.001);
            assert!((observed.p99_ms - 20.).abs() < 0.001);
            assert!((observed.cpu_percent - 20.).abs() < 0.001);
            assert!((observed.resident_mib() - 2.).abs() < 0.001);
            assert!(measure_metrics(&mut [], Duration::ZERO, Duration::from_secs(1), 10).is_none());
        }

        #[test]
        fn compare_against_the_actual_baseline_and_ignore_small_or_costly_gains() {
            let base = Metrics {
                p50_ms: 8.,
                p95_ms: 20.,
                p99_ms: 22.,
                cpu_percent: 50.,
                resident_bytes: 80 << 20,
            };
            let faster = Metrics {
                p95_ms: 15.,
                ..base
            };
            let costlier = Metrics {
                p95_ms: 10.,
                resident_bytes: 135 << 20,
                ..base
            };
            let nearly_equal = Metrics {
                p95_ms: 19.8,
                cpu_percent: 49.,
                ..base
            };
            let mut report = Report {
                baseline: Backend::OpenGl,
                rows: vec![
                    (Backend::Vulkan, Ok(faster)),
                    (Backend::OpenGl, Ok(base)),
                    (Backend::Software, Ok(costlier)),
                ],
            };
            assert_eq!(
                report.recommend(),
                Recommendation::Smoother(Backend::Vulkan)
            );
            report.rows[0].1 = Ok(nearly_equal);
            assert_eq!(report.recommend(), Recommendation::Keep);
            report.rows[0].1 = Err(Failure::Unavailable);
            report.rows[2].1 = Err(Failure::TimedOut);
            assert_eq!(report.recommend(), Recommendation::OnlyBaseline);
            report.rows[1].1 = Err(Failure::Interrupted);
            assert_eq!(report.recommend(), Recommendation::NoBaseline);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn portable_theme_round_trip_keeps_name_base_and_exact_role_without_app_data() {
        let mut palette = CustomTheme {
            base: ThemeBase::Light,
            ..Default::default()
        };
        palette.colors.insert(ThemeColor::Header, [12, 34, 56]);
        let encoded = encode("My theme", &palette).unwrap();
        let imported = decode(encoded.as_bytes()).unwrap();
        assert_eq!(
            imported,
            NamedTheme {
                name: "My theme".into(),
                palette
            }
        );
    }
    #[test]
    fn import_rejects_unknown_roles_versions_channels_and_extra_settings() {
        for (text, why) in [
            (r#"{"version":2,"name":"X","palette":{}}"#, Note::Version),
            (
                r#"{"version":1,"name":"X","palette":{"colors":{"unknown":[0,0,0]}}}"#,
                Note::NotATheme,
            ),
            (
                r#"{"version":1,"name":"X","palette":{"colors":{"header":[999,0,0]}}}"#,
                Note::NotATheme,
            ),
            (
                r#"{"version":1,"name":"X","palette":{},"settings":{}}"#,
                Note::NotATheme,
            ),
            (r#"{"version":1,"name":" X","palette":{}}"#, Note::BadName),
        ] {
            assert_eq!(decode(text.as_bytes()), Err(why), "{text}");
        }
        assert_eq!(
            decode(&vec![b' '; MAX_THEME_BYTES + 1]),
            Err(Note::TooLarge)
        );
        assert_eq!(encode("   ", &CustomTheme::default()), Err(Note::Name));
    }
    #[test]
    fn a_colour_is_six_hexadecimal_digits_with_or_without_the_hash_and_nothing_else() {
        assert_eq!(rgb("#708090"), Some([0x70, 0x80, 0x90]));
        assert_eq!(rgb(" a1B2c3 "), Some([0xa1, 0xb2, 0xc3]));
        // What the field is filled with is always taken back as the same colour.
        assert_eq!(rgb(&hex([1, 2, 255])), Some([1, 2, 255]));
        for text in [
            "", "#", "#70809", "#7080900", "#70809g", "+10203", "#+1+2+3", "é0000",
        ] {
            assert_eq!(rgb(text), None, "{text}");
        }
    }
    #[test]
    fn every_role_has_one_name_and_the_name_is_a_message_of_the_catalog() {
        for &(role, name) in ROLES {
            assert_eq!(title(role), name);
            assert!(i18n::has(name), "{name}");
        }
        let mut names: Vec<_> = ROLES.iter().map(|(_, name)| *name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), ROLES.len());
    }
    #[test]
    fn the_built_in_palettes_are_readable_and_a_text_in_the_colour_of_its_surface_is_named() {
        for base in [ThemeBase::Dark, ThemeBase::Light] {
            let mut theme = CustomTheme {
                base,
                ..Default::default()
            };
            assert_eq!(unreadable(Palette::custom(&theme)), None);
            let button = Palette::custom(&theme).color(ThemeColor::Button);
            theme.colors.insert(ThemeColor::ButtonText, button);
            assert_eq!(
                unreadable(Palette::custom(&theme)),
                Some((ThemeColor::ButtonText, ThemeColor::Button))
            );
            // A colour that is read on nothing (an indicator) is never reported, whatever it is.
            theme.colors.remove(&ThemeColor::ButtonText);
            let page = Palette::custom(&theme).color(ThemeColor::Background);
            theme.colors.insert(ThemeColor::Send, page);
            assert_eq!(unreadable(Palette::custom(&theme)), None);
        }
    }
}
