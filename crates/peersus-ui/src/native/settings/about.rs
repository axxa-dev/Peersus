//! Product information, the documents in this distribution and voluntary support.
#[cfg(test)]
pub(super) mod testing;
#[cfg(test)]
mod tests;

#[path = "tab.rs"]
pub(super) mod tab;

use super::super::{
    Action,
    flow::{Flow, Overflow},
    icons,
    room::Cx,
    shell::{Frame, Rgb, ink, outer_shadow},
};
use crate::{
    about, i18n,
    link::{Licence, Link, Platform, UrlOpener},
    view::View,
};
use peersus_core::{config::SettingsPatch, model::Command};
use std::{
    cell::Cell,
    sync::Arc,
    time::{Duration, Instant},
};
use tab::Notice;
use xen::{
    Align, Description, Editor, Element, Event, Gradient, GradientStop, Keystroke, Progress, Rect,
    Redraw, Role, RowFlow, Value,
};
use xen_kit::{GlideState, OverflowLine, motion::Timing};

const KO_FI_URL: &str = "https://ko-fi.com/DarkPhilosophy";
const TITLE: &str = "Support Peersus — entirely optional";
const DESCRIPTION: &str = "If Peersus is useful to you, you can leave a voluntary tip. All app functions remain free, with no ads, paid features or priority access.";
const PAYMENT_NOTE: &str = "Card payments use the creator's linked Stripe account where offered by Ko-fi; payment methods vary. Peersus does not handle your card details.";
const TERMS: &str = "A tip buys no product, service, access or reward. Processor fees may apply. No charitable tax-deductibility is promised. Public thanks is a separate, optional choice on the website, never an in-app benefit.";

const SUPPORT: &str = "Support on Ko-fi (opens browser)";
const NO_SUPPORT: &str =
    "Could not open a browser. You can open https://ko-fi.com/DarkPhilosophy manually.";
const NO_BROWSER: &str = "Could not open a browser.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Tutorial,
    Privacy,
    Licence(usize),
    Support,
    Risks,
    Title(usize),
    Visit(usize),
}

fn action(act: Act) -> Action {
    Action::Settings(super::Act::About(act))
}

struct Opened {
    index: usize,
    text: Option<String>,
    layout: Option<Paragraph>,
}

/// The licence and credits can be many screens long. Wrap them when the width changes, not on each scroll or animation frame.
struct Paragraph {
    text: String,
    height: f32,
}

impl Paragraph {
    fn new(frame: &Frame<'_>, text: &str, width: f32, size: f32) -> Self {
        let text = frame.faces.regular.wrap(text, size, width).into_owned();
        let height = frame
            .label(&text, size, frame.palette.text, false)
            .measure_in(frame.scene)
            .height;
        Self { text, height }
    }

    fn paint(&self, frame: &mut Frame<'_>, flow: &mut Flow, size: f32, colour: Rgb) {
        let place = flow.take(self.height);
        if flow.draw && frame.scene.visible(place).h > 0. {
            frame
                .label(&self.text, size, colour, false)
                .paint(frame.scene, place);
        }
    }
}

struct Credit {
    title: String,
    slide: GlideState,
    licence: Paragraph,
    purpose: Paragraph,
    address: Paragraph,
}

struct Layout {
    width: f32,
    shown: i18n::Shown,
    version: String,
    notice: Paragraph,
    risks: Vec<Paragraph>,
    credits: Vec<Credit>,
}

impl Layout {
    fn new(frame: &Frame<'_>, width: f32, shown: i18n::Shown) -> Self {
        let paragraph = |text, size| Paragraph::new(frame, text, width, size);
        let credits = about::SECTIONS
            .iter()
            .flat_map(|group| group.credits)
            .map(|credit| Credit {
                title: credit.title(),
                slide: GlideState::default(),
                licence: paragraph(credit.licence, 11.),
                purpose: paragraph(frame.tr(credit.purpose), 13.),
                address: paragraph(credit.url, 12.),
            })
            .collect();
        Self {
            width,
            shown,
            version: format!(
                "VERSION {} · {}",
                env!("CARGO_PKG_VERSION"),
                about::APPLICATION_LICENCE
            ),
            notice: paragraph(&about::paragraphs(about::PROJECT_NOTICE), 12.),
            risks: about::DISCLAIMER
                .iter()
                .map(|message| paragraph(frame.tr(message), 14.))
                .collect(),
            credits,
        }
    }
}

#[derive(Default)]
struct RiskNotice {
    open: bool,
    motion: Progress,
    visible: bool,
    reported: bool,
}

#[derive(Default)]
pub(crate) struct State {
    licences: Arc<[Licence]>,
    opened: Option<Opened>,
    layout: Option<Layout>,
    replay: bool,
    opener: Option<UrlOpener>,
    read_only: bool,
    note: Notice,
    support_note: Notice,
    risks: RiskNotice,
    background: bool,
    sheen: Cell<Option<Instant>>,
    visible: Cell<bool>,
}

impl State {
    // Neither switching tabs nor the owner's acknowledgement ends this visit.
    pub(super) fn begin_visit(&mut self, view: &View) {
        self.risks.open = !view.settings.risk_notice_seen && !self.risks.reported;
        self.risks.motion = Progress::new(self.risks.open);
    }

    pub(in super::super) fn platform(&mut self, platform: &Platform) {
        self.opener.clone_from(&platform.open_url);
        self.licences = about::licences(&platform.licences);
    }

    pub(in super::super) fn focus(&mut self, focused: bool) {
        self.background = !focused;
    }

    pub(in super::super) fn mounted(&mut self, _redraw: Redraw, link: Option<&Link>) {
        self.read_only = link.is_some_and(|link| link.external_input_error().is_some());
        if self.licences.is_empty() {
            self.licences = about::licences(&[]);
        }
    }

    pub(in super::super) fn refreshed(&mut self, _view: &View, _link: Option<&Link>) {}

    /// Replay is a request to the tutorial, not an edit to the owner's seen flag.
    pub(in super::super) fn take_replay(&mut self) -> bool {
        std::mem::take(&mut self.replay)
    }

    pub(in super::super) fn event(&mut self, act: Act, event: Event, cx: &mut Cx<'_>) -> bool {
        match (act, event) {
            (Act::Tutorial, Event::Press) => self.replay = true,
            (Act::Risks, Event::Press) => self.risks.open = !self.risks.open,
            (Act::Licence(index), Event::Press) => {
                let Some(document) = self.licences.get(index) else {
                    return false;
                };
                self.opened = if self.opened.as_ref().is_some_and(|open| open.index == index) {
                    None
                } else {
                    Some(Opened {
                        index,
                        text: (document.read)().map(|text| about::paragraphs(&text)),
                        layout: None,
                    })
                };
            }
            (Act::Privacy, Event::Press) if !self.read_only => self.note.open(
                cx,
                self.opener.as_ref(),
                about::PRIVACY_POLICY_URL,
                NO_BROWSER,
            ),
            (Act::Support, Event::Press) if !self.read_only => {
                self.support_note
                    .open(cx, self.opener.as_ref(), KO_FI_URL, NO_SUPPORT)
            }
            (Act::Title(index), event) => {
                return self
                    .layout
                    .as_mut()
                    .and_then(|layout| layout.credits.get_mut(index))
                    .is_some_and(|credit| OverflowLine::changed(&event, &mut credit.slide));
            }
            (Act::Visit(index), Event::Press) if !self.read_only => {
                let Some(credit) = about::SECTIONS
                    .iter()
                    .flat_map(|group| group.credits)
                    .nth(index)
                else {
                    return false;
                };
                self.note
                    .open(cx, self.opener.as_ref(), credit.url, NO_BROWSER);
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

/// Freya measured angles clockwise from the downward axis. Project the extreme corners
/// onto the centre line: at 100° the coral start is on the right, violet on the left.
fn support_fill(scene: &mut xen::Scene<Action>, rect: Rect, phase: Option<f32>, hovered: bool) {
    const COLOURS: [Rgb; 3] = [(255, 94, 91), (255, 170, 64), (186, 104, 255)];
    const WIDTH: f32 = 14.;
    let band = phase.map(|p| -25. + p * 150.);
    let mut stops = [GradientStop::new(0., 0, 1.); 6];
    let mut count = 0;
    let mut stop = |position: f32, lift: f32| {
        let at = position / 50.;
        let i = (at as usize).min(1);
        let (a, b) = (COLOURS[i], COLOURS[i + 1]);
        let lift = if hovered {
            lift + (1. - lift) * 0.1
        } else {
            lift
        };
        let channel = |x: u8, y: u8| {
            let c = x as f32 + (y as f32 - x as f32) * (at - i as f32);
            (c + (255. - c) * lift).round() as u8
        };
        let colour = (channel(a.0, b.0), channel(a.1, b.1), channel(a.2, b.2));
        stops[count] = GradientStop::new(position / 100., ink(colour), 1.);
        count += 1;
    };
    for position in [0_f32, 50., 100.] {
        if band.is_none_or(|at| (position - at).abs() >= WIDTH) {
            stop(position, 0.);
        }
    }
    if let Some(at) = band {
        for (position, lift) in [(at - WIDTH, 0.), (at, 0.6), (at + WIDTH, 0.)] {
            if (0. ..=100.).contains(&position) {
                stop(position, lift);
            }
        }
    }
    let (dy, dx) = (100_f32.to_radians() + std::f32::consts::FRAC_PI_2).sin_cos();
    let u = (rect.h * dx - rect.w * dy) / 2.;
    let end = (-u * dy, u * dx);
    let start = (rect.w - end.0, rect.h - end.1);
    scene.shadow(rect, 14., outer_shadow(0., 10., 1., 0xff788c, 80));
    scene.quad(rect, 14., Gradient::linear(start, end, &stops[..count]));
}

impl Frame<'_> {
    pub(in super::super) fn settings_about_in(
        &mut self,
        view: &View,
        flow: &mut Flow,
        state: &mut State,
    ) {
        let palette = self.palette;
        let reduced = view.settings.reduced_motion || state.background;
        let shown = self.tab_language(view);
        let width = (flow.w - 32.).max(1.);
        if state
            .layout
            .as_ref()
            .is_none_or(|layout| layout.width != width || layout.shown != shown)
        {
            state.layout = Some(Layout::new(self, width, shown));
            if let Some(opened) = &mut state.opened {
                opened.layout = None;
            }
        }
        let Some(layout) = &state.layout else { return };
        if let Some(opened) = &mut state.opened {
            opened.layout.get_or_insert_with(|| {
                Paragraph::new(
                    self,
                    opened
                        .text
                        .as_deref()
                        .unwrap_or_else(|| self.tr("Licence text unavailable")),
                    width,
                    13.,
                )
            });
        }
        let note = state.note.read();
        let support_note = state.support_note.read();
        let wide = self.form == crate::view::Form::Wide;
        self.padded_card(flow, if wide {18.} else {16.}, |frame, flow| {
            frame.words(flow, "peersus", if wide {20.} else {22.}, palette.text, true);
            flow.gap(if wide {8.} else {6.});
            frame.words(flow, frame.tr("Move it. Don't store it."), if wide {15.} else {16.}, palette.text, !wide);
            flow.gap(if wide {8.} else {6.});
            frame.words(flow, frame.tr("Private connections between your own devices. Files go directly from one device to another, only after the receiving person approves, and no cloud folder is involved."), 13., palette.muted, false);
            flow.gap(if wide {8.} else {12.});
            frame.tab_actions(flow, &[("Show the tutorial again", action(Act::Tutorial), true)]);
            flow.gap(if wide {8.} else {12.});
            frame.words(flow, &layout.version, 12., palette.muted, false);
            flow.gap(8.);
            let start = flow.y;
            let title = frame.tr(about::PRIVACY_POLICY);
            frame.words(flow, title, if wide {13.} else {14.}, palette.receive, false);
            flow.gap(3.);
            frame.words(flow, about::PRIVACY_POLICY_URL, if wide {11.} else {12.}, palette.muted, false);
            if flow.draw {
                frame.about_link(Rect::new(flow.x, start, flow.w, flow.y - start), title, Act::Privacy, state.read_only);
            }
            if let Some(words) = note {
                flow.gap(6.);
                frame.words(flow, frame.tr(words), 13., palette.bad, false);
            }
            flow.gap(12.);
            layout.notice.paint(frame, flow, 12., palette.muted);
        });
        flow.gap(16.);
        self.section(flow, "LICENCES");
        flow.gap(8.);
        self.card(flow, |frame, flow| {
            for (index, licence) in state.licences.iter().enumerate() {
                if index > 0 {
                    flow.gap(8.);
                }
                let mut row = RowFlow::new((flow.x, flow.y), flow.w, 8., 8.);
                let place = frame.tab_button_place(&mut row, licence.title);
                flow.y = row.bottom();
                if flow.draw {
                    frame.tab_button(place, licence.title, action(Act::Licence(index)), true);
                }
                if let Some(body) = state
                    .opened
                    .as_ref()
                    .filter(|open| open.index == index)
                    .and_then(|open| open.layout.as_ref())
                {
                    flow.gap(10.);
                    body.paint(frame, flow, 13., palette.muted);
                }
            }
        });
        flow.gap(14.);
        self.card(flow, |frame, flow| {
            frame.words(flow, frame.tr(TITLE), 16., palette.text, true);
            flow.gap(10.);
            frame.words(flow, frame.tr(DESCRIPTION), 14., palette.text, false);
            flow.gap(12.);
            frame.support_button(flow, state, reduced);
            if let Some(message) = support_note {
                flow.gap(8.);
                frame.words(flow, frame.tr(message), 13., palette.bad, false);
            }
            for key in [PAYMENT_NOTE, TERMS] {
                flow.gap(10.);
                frame.words(flow, frame.tr(key), 13., palette.muted, false);
            }
        });
        flow.gap(14.);
        self.about_risks(flow, layout, &mut state.risks, reduced);
        let Some(layout) = &mut state.layout else {
            return;
        };
        let mut offset = 0;
        for group in about::SECTIONS {
            flow.gap(18.);
            self.section(flow, group.title);
            flow.gap(8.);
            self.card(flow, |frame, flow| {
                for (i, source) in group.credits.iter().enumerate() {
                    let index = offset + i;
                    let Some(credit) = layout.credits.get_mut(index) else {
                        continue;
                    };
                    if i != 0 {
                        flow.gap(16.);
                    }
                    let title = flow.take(22.);
                    if flow.draw {
                        let id = action(Act::Title(index));
                        Overflow {
                            text: &credit.title,
                            size: 15.,
                            colour: palette.text,
                            bold: true,
                            automatic: true,
                            reduced,
                        }
                        .paint(frame, title, id, &mut credit.slide);
                        if reduced {
                            frame.tip(id, title, &credit.title);
                        }
                    }
                    credit.licence.paint(frame, flow, 11., palette.muted);
                    flow.gap(3.);
                    credit.purpose.paint(frame, flow, 13., palette.muted);
                    flow.gap(3.);
                    let top = flow.y;
                    credit.address.paint(frame, flow, 12., palette.receive);
                    if flow.draw {
                        frame.about_link(
                            Rect::new(flow.x, top, flow.w, flow.y - top),
                            source.url,
                            Act::Visit(index),
                            state.read_only,
                        );
                    }
                }
            });
            offset += group.credits.len();
        }
        flow.gap(18.);
        self.section(flow, "NOTICES");
        flow.gap(8.);
        self.card(flow, |frame, flow| {
            for (index, notice) in about::NOTICES.iter().enumerate() {
                if index > 0 {
                    flow.gap(10.);
                }
                frame.words(flow, notice, 13., palette.muted, false);
            }
        });
    }

    fn about_link(&mut self, area: Rect, name: &str, act: Act, read_only: bool) {
        if self.scene.visible(area).h <= 0. {
            return;
        }
        let id = action(act);
        let line = ink(self.palette.receive);
        let description = Description::new(Role::Link, area).name(name).target(id);
        if read_only {
            self.scene
                .inert(area, |scene| scene.describe(description, |_| {}));
        } else {
            self.scene.describe(description, |scene| {
                scene.control(area, id);
                if scene.feedback.hovered == Some(id) || scene.feedback.focused == Some(id) {
                    scene.quad(area.band(area.h - 1., 1.), 0., line);
                }
            });
        }
    }

    fn about_risks(
        &mut self,
        flow: &mut Flow,
        layout: &Layout,
        risks: &mut RiskNotice,
        reduced: bool,
    ) {
        let palette = self.palette;
        let title = self.tr("IMPORTANT — DATA AND SECURITY RISKS");
        let width = (layout.width - 26.).max(1.);
        let heading = self.faces.bold.wrap(title, 15., width);
        let label = self.label(&heading, 15., palette.warning, true);
        let heading_height = label.measure_in(self.scene).height;
        let progress = self.motion(&mut risks.motion, risks.open, reduced);
        let body = layout.risks.iter().map(|p| p.height + 12.).sum::<f32>() * progress;
        let card = flow.take(heading_height + 32. + body);
        if !flow.draw || self.scene.visible(card).h <= 0. {
            return;
        }
        self.scene.quad(card, 12., ink(palette.warning_background));
        let inside = card.inset(16., 16.);
        let row = card.band(0., heading_height + 32.);
        let id = action(Act::Risks);
        self.scene.describe(
            Description::new(Role::Button, row)
                .name(title)
                .target(id)
                .value(Value::Selected(risks.open)),
            |scene| {
                scene.control(row, id);
                label.paint(scene, inside.at(0., 0., width, heading_height));
                icons::plain(
                    scene,
                    inside.at(inside.w - 18., (heading_height - 18.) / 2., 18., 18.),
                    if risks.open {
                        "chevron-up"
                    } else {
                        "chevron-down"
                    },
                    palette.warning,
                );
            },
        );
        if body <= 0. {
            return;
        }
        let clip = inside.band(heading_height, body);
        self.scene.clip(clip, |scene| {
            let mut y = 0.;
            for paragraph in &layout.risks {
                y += 12.;
                let place = clip.band(y, paragraph.height);
                let shown = scene.visible(place);
                if shown.h > 0. && shown.w > 0. {
                    risks.visible |= risks.open && progress == 1.;
                    self.faces
                        .regular
                        .label(&paragraph.text, 14., ink(palette.warning))
                        .paint(scene, place);
                }
                y += paragraph.height;
            }
        });
    }

    fn support_button(&mut self, flow: &mut Flow, state: &State, reduced: bool) {
        let name = self.tr(SUPPORT);
        let text = self.faces.bold.wrap(name, 16., (flow.w - 56.).max(1.));
        let label = self
            .faces
            .bold
            .label(&text, 16., 0xffffff)
            .align(Align::Center);
        let size = label.measure_in(self.scene);
        let rect = flow.take(size.height + 28.);
        let visible = self.scene.visible(rect);
        if !flow.draw || visible.w <= 0. || visible.h <= 0. {
            return;
        }
        let id = action(Act::Support);
        state.visible.set(true);
        let phase = if reduced || state.read_only {
            state.sheen.set(None);
            None
        } else {
            const SWEEP: Timing = Timing::millis(1500);
            const PERIOD: f32 = 4.2;
            let now = self.scene.now();
            let start = state.sheen.get().unwrap_or_else(|| {
                state.sheen.set(Some(now));
                now
            });
            let t = now.saturating_duration_since(start).as_secs_f32() % PERIOD;
            let duration = SWEEP.duration.as_secs_f32();
            if t < duration {
                self.scene.request_frame_in(SWEEP.interval);
                Some(t / duration)
            } else {
                self.scene
                    .request_frame_in(Duration::from_secs_f32(PERIOD - t));
                None
            }
        };
        let description = Description::new(Role::Button, rect).target(id).name(name);
        let draw = |scene: &mut xen::Scene<Action>| {
            scene.describe(description, |s| {
                support_fill(s, rect, phase, s.feedback.hovered == Some(id));
                let left = (rect.w - size.width - 26.) / 2.;
                let cup = rect.at(left, rect.h / 2. - 8., 16., 16.);
                s.quad(cup.band(4., 10.), 3., 0xffffff);
                s.quad(cup.at(14., 5., 5., 6.), 2.5, 0xffffff);
                s.quad(cup.at(4., 0., 2., 3.), 1., 0xffffff);
                s.quad(cup.at(9., 0., 2., 3.), 1., 0xffffff);
                label.paint(s, rect.at(26., 0., (rect.w - 26.).max(0.), rect.h));
                s.control(rect, id);
            });
        };
        if state.read_only {
            self.scene.inert(rect, draw);
        } else {
            draw(self.scene);
        }
    }

    pub(in super::super) fn settings_about_over(
        &mut self,
        view: &View,
        settings: &mut super::State,
    ) {
        let state = &mut settings.about;
        if std::mem::take(&mut state.risks.visible)
            && settings.visible
            && !state.read_only
            && !state.risks.reported
            && !view.settings.risk_notice_seen
            && let Some(link) = &settings.link
        {
            state.risks.reported = true;
            link.send(Command::PatchSettings {
                patch: Box::new(SettingsPatch {
                    risk_notice_seen: Some(true),
                    ..SettingsPatch::default()
                }),
            });
        }
        if view.settings.reduced_motion
            && let Some(id @ Action::Settings(super::Act::About(Act::Title(_)))) =
                self.scene.feedback.pressed
        {
            self.held_tip(id);
        }
        if !state.visible.replace(false) {
            state.sheen.set(None);
        }
        if let Some(layout) = &mut state.layout {
            for credit in &mut layout.credits {
                credit.slide.finish_frame();
            }
        }
    }
}
