//! Only validated document data crosses into the clipped, scrolling body. The window owns the frame, order,
//! warning, input targets and decision. The owner checks the digest of the same words on confirmation.
use super::*;
use crate::agreement_flow::{self as rules, Forward, Step};
use peersus_api::agreement::{Block, Kind, Page, Tone};
use std::time::Instant;
use xen::{DragPhase, Key};

pub(super) const WARNING: [&str; 3] = [
    "Nobody at Peersus has reviewed it, signed it or promised that it is safe. It runs with your access on this device and can read and send whatever you let it reach.",
    "The Peersus project cannot take on the risk of an extension from outside its store, and is not responsible for what it does to you, your files or your devices. The risk is yours.",
    "Prefer the store: what is listed there was reviewed before it was offered. If you do not know who made this package, do not install it.",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Turn {
    Cancel,
    Scroll,
    Hold,
    Back(usize),
    Next(usize),
    Accept,
    Link(usize, usize),
}

/// The pointer must stay on the original control for the entire hold.
#[derive(Default)]
struct Hold {
    tap: view::Tap,
    pressed: Duration,
    since: Option<Instant>,
}

pub(super) struct Agreement {
    shown: Box<PluginInfo>,
    review: bool,
    flow: rules::Flow,
    read: bool,
    scroll: Viewport,
    hold: Hold,
    entered: Option<Instant>,
    closing: bool,
    leaving: Option<Instant>,
    link_failed: bool,
    opening: Option<oneshot::Receiver<bool>>,
}

const MISSING: &str = peersus_app::plugin_manager::NO_AGREEMENT;

impl Agreement {
    pub(super) fn open(info: &PluginInfo, review: bool) -> Result<Self, &'static str> {
        let document = info.manifest.agreements.as_ref().ok_or(MISSING)?;
        if !cards::valid(info) {
            return Err(MISSING);
        }
        let count = document.pages.len();
        let flow = if review {
            rules::Flow::review(count)
        } else {
            rules::Flow::new(count, !info.from_store)
        }
        .ok_or(MISSING)?;
        Ok(Self {
            shown: Box::new(info.clone()),
            review,
            flow,
            read: false,
            scroll: Viewport::default(),
            hold: Hold::default(),
            entered: None,
            closing: false,
            leaving: None,
            link_failed: false,
            opening: None,
        })
    }

    /// Never change a review into an install, nor carry a previous click over to a replacement of the same name.
    pub(super) fn current(&self, view: &View) -> bool {
        if self.review {
            view.plugins.iter().any(|info| {
                info.id == self.shown.id
                    && info.manifest.agreements == self.shown.manifest.agreements
            })
        } else {
            // Staging is immutable. Even a change of package metadata with the same licence needs a new review.
            view.staged.contains(&self.shown)
        }
    }

    fn page(&self, index: usize) -> Option<&Page> {
        self.shown.manifest.agreements.as_ref()?.pages.get(index)
    }

    pub(super) fn cancel(&mut self, owner: &mut Owner) {
        if !std::mem::replace(&mut self.closing, true) && !self.review {
            owner.ask(Command::CancelInstall {
                plugin: self.shown.id.clone(),
            });
        }
        self.stop_hold();
    }

    pub(super) fn stop_hold(&mut self) -> bool {
        let active = self.hold.tap != view::Tap::default();
        self.hold = Hold::default();
        active
    }

    fn reset_page(&mut self) {
        self.stop_hold();
        self.read = false;
        self.scroll = Viewport::default();
        self.link_failed = false;
        self.opening = None;
    }

    pub(super) fn event(
        &mut self,
        turn: Turn,
        event: Event,
        view: &View,
        owner: &mut Owner,
        opener: Option<&link::UrlOpener>,
    ) -> bool {
        if self.closing || !self.current(view) {
            return false;
        }
        let step = self.flow.step();
        let forward = self.flow.buttons(self.read).forward;
        match (turn, event) {
            (Turn::Cancel, Event::Press) => self.cancel(owner),
            (Turn::Scroll, event) => {
                let before = self.scroll.offset();
                let handled = self.scroll.input(event);
                if self.scroll.offset() == before {
                    return handled;
                }
                self.read = false;
                self.stop_hold();
            }
            (Turn::Hold, Event::Drag(drag)) if forward == (Forward::Hold { enabled: true }) => {
                match drag.phase {
                    DragPhase::Start => {
                        self.hold.tap.down(drag.point);
                        self.hold.pressed = drag.time;
                        self.hold.since = None;
                    }
                    DragPhase::Move | DragPhase::End => {
                        self.hold.tap.moved(drag.point);
                        if self.hold.tap == view::Tap::default()
                            || !drag.bounds.contains(drag.point.0, drag.point.1)
                        {
                            self.stop_hold();
                        } else {
                            // Input and animation clocks have different origins. A release can beat the next frame.
                            let elapsed = drag.time.saturating_sub(self.hold.pressed);
                            self.advance_hold(elapsed.as_millis() as u64);
                            if drag.phase == DragPhase::End {
                                self.stop_hold();
                            }
                        }
                    }
                    DragPhase::Cancel => {
                        self.stop_hold();
                    }
                }
            }
            (Turn::Next(index), Event::Press)
                if step == Step::Page(index) && forward == Forward::Next && self.flow.advance() =>
            {
                self.reset_page()
            }
            (Turn::Back(index), Event::Press) if step == Step::Page(index) && self.flow.back() => {
                self.reset_page()
            }
            (Turn::Accept, Event::Press) if !self.review => {
                let Some(accepted) = self.flow.accept() else {
                    return false;
                };
                let Some(document) = &self.shown.manifest.agreements else {
                    return false;
                };
                if !cards::valid(&self.shown)
                    || (!self.shown.from_store && !accepted.risk_acknowledged)
                {
                    return false;
                }
                self.closing = true;
                owner.ask(Command::ConfirmInstall {
                    plugin: self.shown.id.clone(),
                    agreement: Some(peersus_core::agreements::digest(document)),
                    risk_acknowledged: accepted.risk_acknowledged,
                });
                // Remember only a hold followed by acceptance. Cancelling even the final page records nothing.
                if accepted.risk_acknowledged {
                    owner.ask(Command::PatchSettings {
                        patch: Box::new(SettingsPatch {
                            outside_store_risk_accepted: Some(true),
                            ..Default::default()
                        }),
                    });
                }
            }
            (Turn::Link(page, index), Event::Press) if step == Step::Page(page) => {
                let Some(page) = self.page(page) else {
                    return false;
                };
                let Some(url) =
                    page.links.get(index).map(|link| &link.url).or_else(|| {
                        match page.body.get(index.checked_sub(page.links.len())?)? {
                            Block::Link { url, .. } => Some(url),
                            _ => None,
                        }
                    })
                else {
                    return false;
                };
                self.open_url(owner, opener, url.clone());
            }
            _ => return false,
        }
        true
    }

    fn open_url(&mut self, owner: &Owner, opener: Option<&link::UrlOpener>, url: String) {
        if self.opening.is_some() {
            return;
        }
        self.link_failed = true;
        if !peersus_api::agreement::address(&url)
            || owner
                .link
                .as_ref()
                .and_then(Link::external_input_error)
                .is_some()
        {
            return;
        }
        if let Some(opener) = opener {
            self.link_failed = !opener.open(&url);
        } else {
            #[cfg(not(target_os = "android"))]
            if let Some(link) = &owner.link {
                self.link_failed = false;
                self.opening = Some(reply(link, owner.redraw.clone(), async move {
                    Cx::open_desktop(&url).await
                }));
            }
        }
    }

    fn advance_hold(&mut self, elapsed: u64) -> bool {
        if rules::hold_confirms(elapsed) && self.flow.confirm_warning(self.read) {
            self.reset_page();
            return true;
        }
        false
    }

    fn tick(&mut self, scene: &mut xen::Scene<Action>) -> f32 {
        if self.hold.tap == view::Tap::default() || !self.read {
            return 0.;
        }
        let now = scene.now();
        let elapsed = now
            .saturating_duration_since(*self.hold.since.get_or_insert(now))
            .as_millis() as u64;
        if self.advance_hold(elapsed) {
            return 0.;
        }
        scene.request_frame_in(Duration::from_millis(16));
        rules::hold_fill(elapsed)
    }

    pub(super) fn paint(&mut self, frame: &mut Frame<'_>, reduced: bool) -> bool {
        if let Some(receiver) = &mut self.opening {
            match receiver.try_recv() {
                Err(oneshot::error::TryRecvError::Empty) => (),
                result => {
                    self.link_failed = !result.unwrap_or(false);
                    self.opening = None;
                }
            }
        }
        let now = frame.scene.now();
        let start = if self.closing {
            self.leaving.get_or_insert(now)
        } else {
            self.entered.get_or_insert(now)
        };
        let progress = if reduced {
            1.
        } else {
            now.saturating_duration_since(*start).as_secs_f32() * 1000.
                / view::Popup::DURATION_MS as f32
        };
        if self.closing && progress >= 1. {
            return true;
        }
        if progress < 1. {
            frame.scene.request_frame_in(Duration::from_millis(16));
        }
        let motion = view::Popup::at(if self.closing {
            1. - progress
        } else {
            progress
        });
        let bounds = frame.bounds;
        let (width, height) = rules::panel_size((bounds.w, bounds.h));
        let panel = bounds.at(
            (bounds.w - width) / 2.,
            (bounds.h - height) / 2. + motion.lift,
            width,
            height,
        );
        let surface = frame.manager_surface();
        let fill = self.tick(frame.scene);
        let title = frame.tr(if self.review {
            "Read the licence and notice"
        } else {
            "Install"
        });
        frame.scene.modal(|scene| {
            scene.veil(bounds, 0., 0, 190. / 255. * motion.opacity);
            scene.on_key(Key::Back, target(Act::Agreement(Turn::Cancel)));
            // Xen opacity only affects paint. At the start of the fade there
            // must be no invisible approval control, and no press through it.
            if motion.opacity == 0. {
                return;
            }
            let center = (panel.x + width / 2., panel.y + height / 2.);
            scene.scale_about(center, motion.scale, |scene| {
                scene.describe(Description::new(Role::Dialog, panel).name(title), |scene| {
                    scene.opacity(motion.opacity, |scene| {
                        scene.clip_rounded(panel, 16., |scene| {
                            self.panel(&mut surface.frame(scene), panel, fill)
                        });
                    });
                });
            });
            if self.closing {
                scene.modal(|_| {});
            }
        });
        false
    }

    fn panel(&mut self, frame: &mut Frame<'_>, panel: Rect, fill: f32) {
        let palette = frame.palette;
        let step = self.flow.step();
        let (kicker, colour, border, title) = match step {
            Step::Warning => (
                "OUTSIDE THE STORE",
                palette.warning,
                palette.warning,
                frame.tr("This extension did not come through the store"),
            ),
            Step::Page(index) => {
                let Some(page) = self.page(index) else {
                    return;
                };
                let name = match page.kind {
                    Kind::Licence => "LICENCE",
                    Kind::Notice => "NOTICE",
                    Kind::Terms => "TERMS",
                };
                (name, palette.send, palette.border, page.title.as_str())
            }
        };
        let phone = frame.form.header_hides_on_scroll();
        let edge = if phone && step != Step::Warning {
            1.
        } else {
            2.
        };
        frame.scene.quad(panel, 0., ink(border));
        frame
            .scene
            .quad(panel.inset(edge, edge), 16. - edge, ink(palette.raised));
        let side = if phone {
            20.
        } else if panel.w < 360. {
            10.
        } else {
            18.
        };
        let inner = panel.inset(side, 10.);
        let (at, total) = self.flow.position();
        let counter = i18n::format(
            frame.language,
            "Step {number} of {total}",
            &[("number", &at.to_string()), ("total", &total.to_string())],
        );
        let label = frame.tr(kicker);
        let mono = |frame: &mut Frame<'_>, row, text: &str, ink, align| {
            frame
                .faces
                .mono
                .label(text, 11., crate::native::shell::ink(ink))
                .align(align)
                .shrink_to_fit(8.)
                .paint(frame.scene, row);
        };
        let footer_height = if inner.w < 248. { 94. } else { 52. };
        let footer = inner.band(
            (inner.h - footer_height).max(0.),
            footer_height.min(inner.h),
        );
        // Keep the title with the owner and step while the document scrolls.
        // An unusually long title must remain readable even on a short screen.
        let mut heading = draw::measured(inner.w);
        if phone {
            frame.words(&mut heading, title, 20., palette.text, true);
        }
        // Two 14-unit labels, two gaps and the header's top/bottom padding.
        let header_height = 18. + 14. + 4. + heading.y + 4. + 14. + 12.;
        let pinned = phone && footer.y - panel.y - header_height >= 64.;
        let header = if pinned {
            let top = panel.at(side, 18., inner.w, 14.);
            let count = (frame.faces.mono.width(&counter, 11.) + 2.).min(inner.w * 0.48);
            mono(
                frame,
                top.at(0., 0., top.w - count - 6., top.h),
                label,
                colour,
                Align::Start,
            );
            mono(
                frame,
                top.at(top.w - count, 0., count, top.h),
                &counter,
                palette.muted,
                Align::End,
            );
            heading.x = top.x;
            heading.y = top.y + top.h + 4.;
            heading.draw = true;
            frame.words(&mut heading, title, 20., palette.text, true);
            heading.gap(4.);
            mono(
                frame,
                heading.take(14.),
                self.shown.id.as_str(),
                palette.muted,
                Align::Start,
            );
            heading.y - panel.y + 12.
        } else {
            let count = (frame.width(&counter, 12., false) + 3.).min(inner.w * 0.48);
            frame.cut_line(
                inner.at(0., 0., inner.w - count - 6., 24.),
                label,
                12.,
                colour,
            );
            frame.cut_line(
                inner.at(inner.w - count, 0., count, 24.),
                &counter,
                12.,
                palette.muted,
            );
            frame.cut_line(
                inner.band(24., 20.),
                self.shown.id.as_str(),
                12.,
                palette.muted,
            );
            60.
        };
        let area = panel.at(
            edge,
            header,
            panel.w - 2. * edge,
            footer.y - panel.y - header - 4.,
        );
        let mut body = draw::measured((area.w - 2. * side).max(0.));
        if pinned {
            body.gap(4.);
        }
        self.body(frame, &mut body, area.h, pinned);
        let height = body.y + if phone { 20. } else { 16. };
        let mut scroll = std::mem::take(&mut self.scroll);
        let offset = frame.manager_scroll(
            area,
            height,
            &mut scroll,
            Act::Agreement(Turn::Scroll),
            |frame, flow| {
                flow.x += side;
                flow.w = (flow.w - 2. * side).max(0.);
                if pinned {
                    flow.gap(4.);
                }
                self.body(frame, flow, area.h, pinned);
            },
        );
        self.scroll = scroll;
        self.read = rules::scrolled_to_end(offset, area.h, height);
        if !self.read {
            self.stop_hold();
        }
        frame
            .scene
            .quad(panel.band(footer.y - panel.y, 1.), 0., ink(palette.border));
        self.footer(frame, footer, fill);
    }

    fn footer(&self, frame: &mut Frame<'_>, area: Rect, fill: f32) {
        let buttons = self.flow.buttons(self.read);
        let cancel = frame.tr(if self.review { "Close" } else { "Cancel" });
        let stacked = area.w < 248.;
        let left = frame
            .button_width(cancel)
            .min(if stacked { area.w } else { area.w * 0.30 });
        let row = area.band(area.h - 40., 40.);
        frame.manager_button(
            if stacked {
                area.at(0., 6., left, 40.)
            } else {
                row.at(0., 0., left, 40.)
            },
            cancel,
            Act::Agreement(Turn::Cancel),
            true,
            false,
        );
        let right = if stacked {
            row
        } else {
            row.at(left + 6., 0., row.w - left - 6., 40.)
        };
        let index = match self.flow.step() {
            Step::Page(index) => index,
            Step::Warning => 0,
        };
        let forward = match buttons.forward {
            Forward::Hold { enabled } => {
                let label = frame.tr(if !enabled {
                    "Read to the end to go on"
                } else if fill > 0. {
                    "Keep holding"
                } else {
                    "Hold to confirm"
                });
                let w = 194_f32.min(right.w);
                let hold = right.at(right.w - w, 0., w, 40.);
                let action = target(Act::Agreement(Turn::Hold));
                let p = frame.palette;
                let face = &frame.faces.bold;
                let words = face.wrap(label, 13., (hold.w - 8.).max(0.));
                let paint = |scene: &mut xen::Scene<Action>| {
                    scene.describe(
                        Description::new(Role::Button, hold)
                            .name(label)
                            .target(action),
                        |scene| {
                            scene.quad(hold, 9., ink(if enabled { p.warning } else { p.border }));
                            scene.quad(hold.inset(1., 1.), 8., ink(p.surface));
                            scene.quad(
                                hold.at(0., 0., w * fill, hold.h),
                                8.,
                                ink(mixed(p.warning, p.background, 150.)),
                            );
                            let label = face
                                .label(&words, 13., ink(if enabled { p.text } else { p.muted }))
                                .align(Align::Center);
                            let height =
                                (label.measure_in(scene).height * scene.text_scale).min(hold.h);
                            scene.clip(hold, |scene| {
                                label.paint(scene, hold.band((hold.h - height) / 2., height))
                            });
                            if enabled {
                                scene.control(hold, action);
                            }
                        },
                    );
                };
                if enabled {
                    paint(frame.scene);
                } else {
                    frame.scene.inert(hold, paint);
                }
                return;
            }
            Forward::Accept => Some((frame.tr("Accept TOS"), Turn::Accept)),
            Forward::Next => Some((frame.tr("Next"), Turn::Next(index))),
            Forward::None => None,
        };
        let mut left_over = right.w;
        if let Some((name, turn)) = forward {
            let width = frame.button_width(name).min(if buttons.back {
                right.w * 0.63
            } else {
                right.w
            });
            frame.manager_button(
                right.at(right.w - width, 0., width, 40.),
                name,
                Act::Agreement(turn),
                true,
                true,
            );
            left_over -= width + 6.;
        }
        if buttons.back {
            let name = frame.tr("Back");
            let width = frame.button_width(name).min(left_over.max(0.));
            frame.manager_button(
                right.at(left_over - width, 0., width, 40.),
                name,
                Act::Agreement(Turn::Back(index)),
                true,
                false,
            );
        }
    }

    fn body(&self, frame: &mut Frame<'_>, flow: &mut Flow, viewport: f32, pinned: bool) {
        let p = frame.palette;
        let top = flow.y;
        if self.link_failed {
            frame.words(flow, frame.tr("Could not open the link."), 14., p.bad, true);
            flow.gap(12.);
        }
        match self.flow.step() {
            Step::Warning => {
                if !pinned {
                    frame.words(
                        flow,
                        frame.tr("This extension did not come through the store"),
                        22.,
                        p.text,
                        true,
                    );
                }
                // Distribute spare room between the paragraphs rather than leaving a large empty area before the warning.
                // The beginning of the final instruction invites scrolling, even if the translation is short.
                let face = &frame.faces.regular;
                let scale = frame.scene.text_scale;
                let wrapped = WARNING.map(|words| face.wrap(frame.tr(words), 20. * scale, flow.w));
                let lines = wrapped.each_ref().map(|words| {
                    let label = face.label(words, 20., ink(p.text));
                    (label, label.measure_in(frame.scene).height * scale)
                });
                let text_height = lines.iter().map(|(_, height)| *height).sum::<f32>();
                let gap = ((top + viewport - flow.y - text_height - 36.)
                    / (lines.len() + 1) as f32)
                    .max(20.);
                for (label, height) in lines {
                    flow.gap(gap);
                    let rect = flow.take(height);
                    if flow.draw {
                        label.paint(frame.scene, rect);
                    }
                }
                flow.gap(gap);
                let instruction=frame.tr("Read to the end, then hold the button to confirm that you understand this and accept the risk.");
                frame.callout(flow, Tone::Warning, instruction);
            }
            Step::Page(index) => {
                if let Some(page) = self.page(index) {
                    if !pinned {
                        frame.words(flow, &page.title, 21., p.text, true);
                    }
                    frame.agreement_page(flow, index, page);
                }
            }
        }
    }
}

impl Frame<'_> {
    fn agreement_page(&mut self, flow: &mut Flow, index: usize, page: &Page) {
        let p = self.palette;
        for (label, text) in [
            ("WHAT THIS IS", &page.explains),
            ("WHAT CHANGES FOR YOU", &page.changes),
        ] {
            flow.gap(16.);
            self.section(flow, label);
            flow.gap(4.);
            self.words(flow, text, 15., p.text, false);
        }
        if let Some(spdx) = &page.spdx {
            flow.gap(14.);
            self.words(flow, spdx, 13., p.send, true);
        }
        if !page.links.is_empty() {
            flow.gap(16.);
            self.section(flow, "READ THE FULL TEXT");
            for (at, link) in page.links.iter().enumerate() {
                flow.gap(8.);
                self.agreement_link(flow, &link.label, &link.url, Turn::Link(index, at));
            }
        }
        for (at, block) in page.body.iter().enumerate() {
            flow.gap(14.);
            match block {
                Block::Heading { text } => self.words(flow, text, 17., p.text, true),
                Block::Paragraph { text, muted } => self.words(
                    flow,
                    text,
                    15.,
                    if *muted { p.muted } else { p.text },
                    false,
                ),
                Block::Callout { tone, text } => self.callout(flow, *tone, text),
                Block::Divider => {
                    let rule = flow.take(1.);
                    if flow.draw {
                        self.scene.quad(rule, 0., ink(p.border));
                    }
                }
                Block::Link { label, url } => {
                    self.agreement_link(flow, label, url, Turn::Link(index, page.links.len() + at))
                }
                Block::List { items, ordered } => {
                    for (n, item) in items.iter().enumerate() {
                        if n > 0 {
                            flow.gap(6.);
                        }
                        if flow.draw {
                            let bullet = if *ordered {
                                format!("{}.", n + 1)
                            } else {
                                "•".to_owned()
                            };
                            self.line(
                                Rect::new(flow.x, flow.y, 26., 19.),
                                &bullet,
                                14.,
                                p.muted,
                                false,
                                Align::Start,
                            );
                        }
                        let mut text = Flow {
                            x: flow.x + 28.,
                            y: flow.y,
                            w: (flow.w - 28.).max(0.),
                            draw: flow.draw,
                        };
                        self.words(&mut text, item, 15., p.text, false);
                        flow.y = text.y;
                    }
                }
                Block::Table { header, rows } => {
                    let cell = (flow.w + 8.) / header.len().max(1) as f32;
                    for (n, row) in std::iter::once(header).chain(rows).enumerate() {
                        let mut bottom = flow.y;
                        for (column, text) in row.iter().enumerate() {
                            let mut part = Flow {
                                x: flow.x + column as f32 * cell,
                                y: flow.y,
                                w: (cell - 8.).max(0.),
                                draw: flow.draw,
                            };
                            self.words(
                                &mut part,
                                text,
                                if n == 0 { 12. } else { 14. },
                                if n == 0 { p.muted } else { p.text },
                                n == 0,
                            );
                            bottom = bottom.max(part.y);
                        }
                        flow.y = bottom + 6.;
                    }
                }
            }
        }
    }

    fn agreement_link(&mut self, flow: &mut Flow, name: &str, url: &str, turn: Turn) {
        let start = flow.y;
        self.words(flow, name, 15., self.palette.receive, false);
        flow.gap(3.);
        self.words(flow, url, 12., self.palette.muted, false);
        if flow.draw {
            let rect = Rect::new(flow.x, start, flow.w, flow.y - start);
            let action = target(Act::Agreement(turn));
            self.scene.describe(
                Description::new(Role::Link, rect).name(url).target(action),
                |scene| scene.control(rect, action),
            );
        }
    }

    fn callout(&mut self, flow: &mut Flow, tone: Tone, text: &str) {
        let p = self.palette;
        let (edge, ground) = match tone {
            Tone::Warning => (p.warning, p.warning_background),
            Tone::Info => (p.send, p.surface),
            Tone::Danger => (p.bad, p.surface),
        };
        let mut inside = draw::measured((flow.w - 26.).max(0.));
        self.words(&mut inside, text, 15., p.text, false);
        let area = flow.take(inside.y + 26.);
        if flow.draw {
            self.scene.quad(area, 10., ink(edge));
            self.scene.quad(area.inset(1.5, 1.5), 9., ink(ground));
            inside.x = area.x + 13.;
            inside.y = area.y + 13.;
            inside.draw = true;
            self.words(&mut inside, text, 15., p.text, false);
        }
    }
}
