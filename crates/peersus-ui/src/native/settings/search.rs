//! Settings search replaces the contents, never the navigation. Its button stays under the thumb.
use super::{Act, Field, Fields, Flow, Frame, State, action, icons, ink};
use crate::{
    glyph, i18n,
    link::{Link, Platform},
    native::shell::FLOAT_SHADOW,
    settings_search::{self, Features, Target},
    view::{self, BackHint, HintTimes, SearchOpen, SearchPill, SettingsTab, View},
};
use peersus_core::{config::SettingsPatch, model::Command};
use std::time::{Duration, Instant};
use xen::{Description, Element, KeyValue, Keystroke, Rect, Role, Value};

pub(super) const CLEAR: f32 = 38.;

/// Wrapping and measurement belong to the result, not to animation frames of the pill above it.
pub(super) struct Hit {
    pub(super) target: Target,
    title: String,
    heading: String,
    detail: String,
    heading_height: f32,
    more: f32,
}

#[derive(Default)]
pub(super) struct Search {
    pub(super) open: SearchOpen,
    pub(super) hits: Vec<Hit>,
    pub(super) showing: bool,
    pub(super) bounds: Rect,
    indexed: Option<(i18n::Language, bool, f32, f32)>,
    morph: xen::Progress,
}

impl Search {
    pub(super) fn invalidate(&mut self) {
        self.indexed = None;
    }

    pub(super) fn searching(&self, fields: &Fields) -> bool {
        !fields.text(Field::Search).trim().is_empty()
    }

    pub(super) fn close(&mut self, fields: &mut Fields) {
        fields.clear(Field::Search);
        self.open = SearchOpen::closed();
        self.hits.clear();
        self.invalidate();
    }

    pub(super) fn toggle(&mut self, fields: &mut Fields) {
        self.open = self.open.pressed();
        if self.open.is_open() {
            fields.active = Some(Field::Search);
        } else {
            self.close(fields);
        }
    }

    pub(super) fn typed(&mut self, fields: &mut Fields) {
        self.invalidate();
        self.open = self.open.after_text(fields.text(Field::Search).is_empty());
        if !self.open.is_open() {
            self.close(fields);
        }
    }

    pub(super) fn carry(&mut self, key: &Keystroke<'_>, fields: &mut Fields) -> bool {
        let KeyValue::Character(text) = key.key else {
            return false;
        };
        let mods = key.modifiers;
        if mods.control()
            || mods.alt()
            || mods.meta()
            || text.chars().all(char::is_whitespace)
            || text.chars().any(char::is_control)
        {
            return false;
        }
        fields.active = Some(Field::Search);
        let editor = fields.get(Field::Search);
        let end = editor.text().len();
        editor.select(end, end);
        editor.insert(text);
        self.typed(fields);
        true
    }

    /// Invalidate on a new snapshot, query or form. Animating the pill must not rescan every extension.
    pub(super) fn update(
        &mut self,
        view: &View,
        frame: &Frame<'_>,
        fields: &Fields,
        platform: &Platform,
        width: f32,
    ) {
        let window_bar = frame.form.header_has_window_buttons();
        let key = (frame.language, window_bar, width, frame.scene.text_scale);
        if self.indexed == Some(key) {
            return;
        }
        let services: Vec<_> = platform
            .service_settings
            .iter()
            .filter(|s| view::wants_service(&view.plugins, s.service))
            .map(|s| (s.title, s.search))
            .collect();
        let features = Features {
            window_bar,
            notifications: platform.notifications.is_some(),
            camera: platform.camera_choice.is_some(),
            overlay: platform.overlay.is_some(),
            offer_place: platform.overlay.is_some() || crate::desktop_panel(),
            battery: platform.battery.is_some(),
            debuggable_builds: cfg!(target_os = "android")
                && platform.managed_updates.is_none()
                && view::update_panel(&view.update).is_some_and(|p| p.switches),
            licences: &crate::about::licences(&platform.licences),
            service_settings: &services,
        };
        let width = (width - 28.).max(0.);
        self.hits =
            settings_search::search(fields.text(Field::Search), view, frame.language, features)
                .into_iter()
                .filter(|entry| SettingsTab::shown().contains(&entry.target.tab()))
                .map(|hit| {
                    let title = format!("{} · {}", hit.title, frame.tr(hit.target.tab().title()));
                    let scale = frame.scene.text_scale;
                    let heading = frame
                        .faces
                        .bold
                        .wrap(&title, 16. * scale, width)
                        .into_owned();
                    let mut detail = hit.detail;
                    if let Some((end, _)) = detail.char_indices().nth(140) {
                        let prefix = &detail[..end];
                        let stop = prefix
                            .rfind(char::is_whitespace)
                            .filter(|n| *n >= end / 2)
                            .unwrap_or(end);
                        detail.truncate(stop);
                        detail.push('…');
                    }
                    if let std::borrow::Cow::Owned(wrapped) =
                        frame.faces.regular.wrap(&detail, 13. * scale, width)
                    {
                        detail = wrapped;
                    }
                    let heading_height = frame
                        .label(&heading, 16., frame.palette.text, true)
                        .measure_in(frame.scene)
                        .height
                        * scale;
                    let more = if detail.is_empty() {
                        0.
                    } else {
                        frame
                            .label(&detail, 13., frame.palette.muted, false)
                            .measure_in(frame.scene)
                            .height
                            * scale
                            + 4.
                    };
                    Hit {
                        target: hit.target,
                        title,
                        heading,
                        detail,
                        heading_height,
                        more,
                    }
                })
                .collect();
        self.indexed = Some(key);
    }
}

impl Frame<'_> {
    pub(super) fn settings_hits(&mut self, flow: &mut Flow, search: &Search) {
        if search.hits.is_empty() {
            self.setting_note(flow, "Nothing in Settings looks like that.");
            return;
        }
        for (index, hit) in search.hits.iter().enumerate() {
            let id = action(Act::Hit(index));
            let width = (flow.w - 28.).max(0.);
            let (h, more) = (hit.heading_height, hit.more);
            let row = flow.take(24. + h + more);
            flow.gap(10.);
            if !flow.draw || self.scene.visible(row).h <= 0. {
                continue;
            }
            let p = self.palette;
            let heading = self.label(&hit.heading, 16., p.text, true);
            let extra = self.label(&hit.detail, 13., p.muted, false);
            self.scene.describe(
                Description::new(Role::Button, row)
                    .name(&hit.title)
                    .target(id),
                |s| {
                    let hover = s.feedback.hovered == Some(id) || s.feedback.focused == Some(id);
                    s.quad(row, 12., ink(if hover { p.send } else { p.border }));
                    s.quad(row.inset(1., 1.), 11., ink(p.surface));
                    heading.paint(s, row.at(14., 12., width, h));
                    if more > 0. {
                        extra.paint(s, row.at(14., h + 16., width, more - 4.));
                    }
                    s.control(row, id);
                },
            );
        }
    }

    pub(super) fn search_pill(&mut self, area: Rect, body: Rect, state: &mut State, reduced: bool) {
        let p = self.palette;
        let side = SearchPill::SIZE;
        let right = body.x + body.w - if state.compact { SearchPill::GAP } else { 0. };
        let bottom = area.y + area.h - SearchPill::GAP;
        let button = Rect::new(right - side, bottom - side, side, side);
        let open = state.search.open.is_open();
        let step = self.motion(&mut state.search.morph, open, reduced);
        let width = SearchPill::field_width(right - body.x);
        let morph = SearchPill::at(step, width);
        let shape = Rect::new(right - morph.width, bottom - side, morph.width, side);
        state.search.bounds = self.scene.visible(shape);
        // During the morph there can be space between field and magnifier.
        // No setting passing behind that space should take the press.
        self.scene.inert(shape, |_| {});
        self.scene.shadow(shape, morph.radius, FLOAT_SHADOW);
        self.scene.quad(shape, morph.radius, ink(p.border));
        self.scene
            .quad(shape.inset(1., 1.), morph.radius - 1., ink(p.raised));
        let name = self.tr("Search settings");
        if open && width > side {
            let mut theme = self.kit();
            theme.focus = theme.control;
            theme.border = theme.control;
            theme.stroke = 0.;
            let focused = state.fields.active == Some(Field::Search);
            let field = Rect::new(
                right - width + 6.,
                bottom - side + 4.,
                width - side - 6.,
                side - 8.,
            );
            let editor = state.fields.get(Field::Search);
            let id = action(Act::Field(Field::Search));
            self.scene
                .clip_rounded(shape.inset(1., 1.), morph.radius - 1., |s| {
                    xen_kit::TextField::new(id, editor, &theme)
                        .placeholder(name)
                        .focused(focused)
                        .paint(s, field);
                    if focused && editor.text().is_empty() {
                        theme
                            .label(name, theme.muted)
                            .paint(s, field.inset(12., 0.));
                    }
                    if morph.content < 1. {
                        s.veil(field, 8., ink(p.raised), 1. - morph.content);
                    }
                });
        }
        let id = action(Act::Find);
        self.scene.describe(
            Description::new(Role::Button, button)
                .target(id)
                .name(name)
                .value(Value::Selected(open)),
            |s| {
                icons::plain(
                    s,
                    button.inset((side - glyph::SEARCH) / 2., (side - glyph::SEARCH) / 2.),
                    "search",
                    glyph::resting_ink(&p),
                );
                s.control(button, id);
            },
        );
        if !open {
            self.tip(id, button, name);
        }
    }

    /// The right rail maps measured group tops onto the track. Clamp in both directions so adjacent
    /// short groups never overlap, including at the end of the document.
    pub(super) fn group_marks(
        &mut self,
        area: Rect,
        state: &mut State,
        bar: xen_kit::ScrollbarTrack,
    ) {
        let shown = SettingsTab::shown();
        let offsets = state.groups.map(|(_, top)| top);
        let end = state.scroll.offset() + 1. >= state.scroll.limit();
        let current = view::current_group(&offsets[..shown.len()], state.scroll.offset(), 80., end)
            .unwrap_or(0);
        if !state.jump {
            state.tab = shown[current];
            state.last = Some(state.tab);
        }
        let p = self.palette;
        let track = bar.track.h;
        let span = (track - 32.).max(0.);
        let gap = (span / (shown.len() - 1) as f32).min(24.);
        let x = area.x + area.w - 18.;
        let y = bar.track.y + 16.;
        let mut previous = -gap;
        for (i, &which) in shown.iter().enumerate() {
            let bottom = span - gap * (shown.len() - i - 1) as f32;
            let Some(top) = bar.position(offsets[i]) else {
                continue;
            };
            let at = (top - bar.track.y).max(previous + gap).min(bottom);
            previous = at;
            let selected = i == current;
            let side =
                if selected { 32_f32 } else { 24_f32 }.min(gap + if selected { 8. } else { 0. });
            let disc = Rect::new(x - side / 2., y + at - side / 2., side, side);
            let id = action(Act::Tab(which));
            let lit = i <= current || self.scene.feedback.hovered == Some(id);
            let (fill, line) = if lit {
                (p.send, glyph::ink_on(p.send))
            } else {
                (p.raised, glyph::resting_ink(&p))
            };
            self.scene.describe(
                Description::new(Role::Tab, disc)
                    .target(id)
                    .name(self.tr(which.title()))
                    .value(Value::Selected(selected)),
                |s| {
                    s.quad(disc, side / 2., ink(if lit { fill } else { p.border }));
                    if !lit {
                        s.quad(disc.inset(2., 2.), side / 2. - 2., ink(fill));
                    }
                    let inset = (side - if selected { 19. } else { 14. }).max(0.) / 2.;
                    icons::on(
                        s,
                        disc.inset(inset, inset),
                        glyph::name_of_tab(which),
                        fill,
                        line,
                        fill,
                    );
                    s.control(disc, id);
                },
            );
        }
    }
}

/// The phone teaches its system gesture on early visits. Once idle, schedule only the one hint.
#[derive(Default)]
pub(super) struct Hint {
    entered: bool,
    showing: Option<Instant>,
    idle: Option<Instant>,
    activity: bool,
}

impl Hint {
    pub(super) fn activity(&mut self) {
        self.activity = true;
    }

    pub(super) fn paint(&mut self, frame: &mut Frame<'_>, view: &View, link: Option<&Link>) {
        let times = HintTimes::NORMAL;
        let now = frame.scene.now();
        if !self.entered {
            self.entered = true;
            let visit = BackHint::visit(view.settings.settings_visits);
            self.showing = BackHint::at_entry(visit).then_some(now);
            self.idle = BackHint::when_idle(visit).then_some(now);
            if let (Some(link), Some(count)) = (link, BackHint::counted_after(visit)) {
                link.send(Command::PatchSettings {
                    patch: Box::new(SettingsPatch {
                        settings_visits: Some(count),
                        ..Default::default()
                    }),
                });
            }
        }
        if let Some(idle) = &mut self.idle {
            if std::mem::take(&mut self.activity) {
                *idle = now;
            }
            let until = Duration::from_millis(times.idle_ms)
                .saturating_sub(now.saturating_duration_since(*idle));
            if until.is_zero() {
                self.idle = None;
                self.showing = Some(now);
            } else {
                frame.scene.request_frame_in(until);
            }
        }
        let Some(start) = self.showing else {
            return;
        };
        let elapsed = now.saturating_duration_since(start).as_millis() as u64;
        let hold = times.come_ms + times.hold_ms;
        let (drawn, wait) = if view.settings.reduced_motion && elapsed < times.still_ms {
            (BackHint::still(), times.still_ms - elapsed)
        } else if view.settings.reduced_motion || elapsed >= hold + times.go_ms {
            self.showing = None;
            return;
        } else if elapsed < times.come_ms {
            (BackHint::at(elapsed as f32 / times.come_ms as f32), 16)
        } else if elapsed < hold {
            (BackHint::still(), hold - elapsed)
        } else {
            (
                BackHint::at(1. - (elapsed - hold) as f32 / times.go_ms as f32),
                16,
            )
        };
        frame.scene.request_frame_in(Duration::from_millis(wait));
        let side = BackHint::SIZE;
        let disc = Rect::new(
            frame.bounds.x + drawn.left,
            frame.bounds.y + (frame.bounds.h - side) / 2.,
            side,
            side,
        );
        frame.back_hint(disc, drawn.opacity);
    }
}
