//! The portal owns one captured pointer. It never decides which selection may be sent.
use super::{Act, Action, Frame, State, millis, spark_frame};
use crate::{
    native::{
        receive::Drawn,
        shell::{Rgb, ink, mixed},
    },
    qr,
    view::{self, CircleAct, CircleDoes, CircleTouch, View},
};
use std::time::{Duration, Instant};
use xen::{Align, Description, Drag, DragPhase, Element, ListState, Rect, Role, Scene, Scroll};

struct Contact {
    touch: CircleTouch,
    does: CircleDoes,
    began: Duration,
    /// The frame clock advances the fill even when no new input arrives.
    first_frame: Option<Instant>,
    last: (f32, f32),
    scrolling: bool,
}

#[derive(Default)]
pub(super) struct Portal {
    disc: Rect,
    contact: Option<Contact>,
    halo: Option<Instant>,
    drawn: Drawn,
}

impl Portal {
    pub(super) fn cancel(&mut self) {
        if let Some(mut contact) = self.contact.take() {
            contact.touch.cancel();
        }
    }

    pub(super) fn drag(
        &mut self,
        drag: Drag,
        does: Option<CircleDoes>,
        scroll: &mut ListState,
    ) -> Option<CircleAct> {
        let now = drag.time;
        let point = drag.point;
        let inner = (point.0 - self.disc.x, point.1 - self.disc.y);
        match drag.phase {
            DragPhase::Start => {
                let does = does?;
                let mut touch = CircleTouch::new(self.disc.w);
                touch.down(inner, point, 0);
                // Only a finger can be lifted without a word of it. A pen says so, also the one another computer works here with.
                if !matches!(drag.pointer, xen::Pointer::Touch(_)) {
                    touch.steady();
                }
                self.contact = Some(Contact {
                    touch,
                    does,
                    began: now,
                    first_frame: None,
                    last: point,
                    scrolling: false,
                });
            }
            DragPhase::Cancel => self.cancel(),
            DragPhase::Move | DragPhase::End => {
                let contact = self.contact.as_mut()?;
                if does != Some(contact.does) {
                    self.cancel();
                    return Some(CircleAct::Nothing);
                }
                let age = millis(now.saturating_sub(contact.began));
                let held = contact.touch.is_holding(age);
                contact.touch.moved(point);
                contact.touch.seen(age);
                if !held && !contact.touch.is_down() {
                    contact.scrolling = true;
                }
                if contact.scrolling {
                    scroll.scroll(Scroll::Pixels(contact.last.1 - point.1));
                }
                contact.last = point;
                if drag.phase == DragPhase::End {
                    let result = contact.touch.up(inner, point, age, contact.does);
                    self.contact = None;
                    return Some(result);
                }
            }
        }
        Some(CircleAct::Nothing)
    }

    pub(super) fn tick(
        &mut self,
        scene: &mut Scene<Action>,
        does: Option<CircleDoes>,
    ) -> CircleAct {
        let Some(contact) = &mut self.contact else {
            return CircleAct::Nothing;
        };
        if does != Some(contact.does) {
            self.cancel();
            return CircleAct::Nothing;
        }
        let start = *contact.first_frame.get_or_insert(scene.now());
        let age = millis(scene.now().saturating_duration_since(start));
        if contact.does == CircleDoes::HoldToSend && contact.touch.is_down() {
            let act = contact.touch.tick(age, contact.does);
            if act == CircleAct::Nothing && contact.touch.is_down() {
                scene.request_frame_in(Duration::from_millis(
                    view::CONFIRM_MS.saturating_sub(age).min(33),
                ));
            }
            return act;
        }
        CircleAct::Nothing
    }

    /// How long the circle has been held to send, while it still is.
    pub(super) fn held(&self, now: Instant) -> Option<Duration> {
        let contact = self.contact.as_ref()?;
        (contact.does == CircleDoes::HoldToSend && contact.touch.is_down())
            .then(|| now.saturating_duration_since(contact.first_frame.unwrap_or(now)))
    }

    fn fill(&self, now: Instant) -> f32 {
        self.contact.as_ref().map_or(0., |contact| {
            contact.touch.fill(
                millis(now.saturating_duration_since(contact.first_frame.unwrap_or(now))),
                contact.does,
            )
        })
    }
}

impl Frame<'_> {
    pub(super) fn send_portal(
        &mut self,
        view: &View,
        state: &mut State,
        area: Rect,
        now: Duration,
    ) {
        let Some(display) = &state.display else {
            return;
        };
        let palette = self.palette;
        let reduced = view.settings.reduced_motion;
        let circle = &display.circle;
        let portal = &mut state.portal;
        let scale = self.scene.ui_scale;
        let instant = self.scene.now();
        let fill = view::circle_fill(&circle.batch, portal.fill(instant));
        let visible = self.scene.visible(area);
        let halo =
            if !reduced && !circle.shows_code && fill == 0. && visible.h > 0. && visible.w > 0. {
                Some(instant.saturating_duration_since(*portal.halo.get_or_insert(instant)))
            } else {
                portal.halo = None;
                None
            };
        let disc = self.paint_portal(area, palette.send, halo);
        portal.disc = Rect::new(
            disc.x * scale,
            disc.y * scale,
            disc.w * scale,
            disc.h * scale,
        );
        let made = state
            .code
            .as_ref()
            .and_then(|code| code.ready.as_ref().map(|ready| (code, ready)));
        if let Some((code, ready)) = made.filter(|_| circle.shows_code) {
            let remaining = Duration::from_secs(ready.expires_at).saturating_sub(now);
            self.scene.request_frame_in(remaining);
            if visible.h <= 0. || visible.w <= 0. {
                return;
            }
            let elapsed = now.saturating_sub(code.made_at);
            let life = if reduced {
                1.
            } else {
                self.scene.request_frame_in(Duration::from_millis(15));
                view::code_fuse(
                    millis(code.made_at),
                    ready.expires_at.saturating_mul(1000),
                    millis(now),
                )
            };
            self.portal_fuse(area, palette.send, life, spark_frame(elapsed, reduced));
            let dpi = f64::from(self.scene.system_scale * scale);
            let diameter = qr::disc_physical(area.w, dpi);
            if let Some(picture) = portal.drawn.of(&ready.code, diameter) {
                let side = qr::logical_side(picture.size().0 as f32, dpi);
                let offset = (disc.w - side) / 2.;
                let image = disc.at(offset, offset, side, side);
                let name = self.tr("A QR CODE");
                self.scene
                    .describe(Description::new(Role::Image, image).name(name), |s| {
                        picture.paint(s, image)
                    });
            } else {
                let message = self.tr("The file producer stopped before creating a code.");
                self.portal_words(disc, message, 15., palette.portal_text, false);
            }
            return;
        }
        if visible.h <= 0. || visible.w <= 0. {
            return;
        }
        let side = view::fill_disc(fill, disc.w);
        if side > 0. {
            self.scene.veil(
                disc.inset((disc.w - side) / 2., (disc.w - side) / 2.),
                side / 2.,
                ink(palette.send),
                140. / 255.,
            );
        }
        let mut colour = palette.portal_text;
        if let Some((lap, ended)) = state.result
            && view::shows_result(lap, state.lap, millis(ended), millis(now))
        {
            let since = now.saturating_sub(ended);
            let full = Duration::from_millis(view::RESULT_SHOWN_MS);
            let end = full + Duration::from_millis(view::FADE_MS);
            if !reduced {
                colour = mixed(
                    palette.portal_text,
                    palette.portal,
                    255. * view::result_opacity(millis(ended), millis(now)),
                );
            }
            let wait = if reduced {
                end.saturating_sub(since)
            } else if since < full {
                full - since
            } else {
                Duration::from_millis(16)
            };
            self.scene.request_frame_in(wait);
        }
        let words = &display.words;
        let target = Action::Send(Act::Portal);
        if circle.does.is_some() {
            let description = Description::new(Role::Button, disc)
                .target(target)
                .name(&words.headline);
            self.scene
                .describe(description, |s| s.control(disc, target));
            if self.scene.feedback.focused == Some(target) {
                super::super::icons::ring(
                    self.scene,
                    disc.inset(5., 5.),
                    disc.w / 2.,
                    palette.portal_text,
                );
            }
        } else {
            self.scene.describe(
                Description::new(Role::Group, disc).name(&words.kicker),
                |_| {},
            );
        }
        let left = display
            .code
            .as_ref()
            .zip(made)
            .and_then(|(code, (_, ready))| {
                view::circle_seconds_left(code, ready.generation, &view.transfers, now.as_secs())
            });
        let clock = left.map(|seconds| view::countdown_in(self.language, seconds));
        if left.is_some_and(|seconds| seconds > 0) {
            self.scene.request_frame_in(
                Duration::from_secs(1) - Duration::from_nanos(u64::from(now.subsec_nanos())),
            );
        }
        let hint = if display.unavailable {
            "A device you picked is not available. Pick again, or none to use a code"
        } else {
            self.form.circle_invitation()
        };
        let button = state.menu.shown();
        let phone = self.form.header_hides_on_scroll();
        if !phone && words.asks_for_files && !button && !words.headline.is_empty() {
            self.portal_invitation(
                disc,
                [&words.kicker, &words.headline, &words.line, self.tr(hint)],
                colour,
            );
            return;
        }
        let inset = disc.w * 0.095;
        let title_size = if phone && words.asks_for_files {
            // Both lines share one size even when a narrow landscape portal
            // cannot take the longer translation at its full weight and size.
            let width = self
                .width(&words.headline, Self::PORTAL_TITLE, true)
                .max(self.width(&words.line, Self::PORTAL_TITLE, true));
            Self::PORTAL_TITLE * ((disc.w - 2. * inset - 1.) / width.max(1.)).clamp(0., 1.)
        } else if phone {
            Self::PORTAL_TITLE
        } else {
            (disc.w * 0.094).min(Self::PORTAL_TITLE)
        };
        let size = if phone {
            1.
        } else {
            (disc.w / qr::PORTAL_DISC).clamp(0.75, 1.)
        };
        let (kicker, heading, line) = (
            words.kicker.as_str(),
            words.headline.as_str(),
            words.line.as_str(),
        );
        let extra = if words.asks_for_files && !heading.is_empty() {
            Some(self.tr(hint))
        } else {
            clock.as_deref()
        };
        let title_height = self.faces.bold.measure(heading, title_size).height + 8.;
        let tall = if words.asks_for_files {
            title_height
        } else {
            42. * size
        };
        let top = 24. * size;
        let middle = title_height;
        let low = if extra.is_some() { 40. * size } else { 0. };
        let bottom = if button { 50. * size } else { 0. };
        let y = (disc.h - top - middle - tall - low - bottom) / 2.;
        let band = |dy, h| disc.band(y + dy, h).inset(inset, 0.);
        self.portal_caption(band(0., top), kicker, colour);
        self.portal_words(band(top, middle), heading, title_size, colour, true);
        self.portal_words(
            band(top + middle, tall),
            line,
            if words.asks_for_files {
                title_size
            } else {
                14. * size
            },
            colour,
            words.asks_for_files,
        );
        if let Some(extra) = extra {
            let tone = if left == Some(0) { palette.bad } else { colour };
            let row = band(top + middle + tall, low);
            if clock.is_some() {
                self.portal_caption(row, extra, tone);
            } else {
                self.portal_words(row, extra, 14. * size, tone, false);
            }
        }
        if button {
            self.destination_button(
                &mut state.menu,
                band(top + middle + tall + low, bottom),
                reduced,
            );
        }
    }

    /// Long translations fit inside the round edge, without truncating the instruction.
    fn portal_words(&mut self, rect: Rect, words: &str, size: f32, colour: Rgb, bold: bool) {
        if words.is_empty() {
            return;
        }
        if bold && self.form.header_hides_on_scroll() {
            self.label(words, size, colour, true)
                .align(Align::Center)
                .shrink_to_fit(1.)
                .paint(self.scene, rect);
            return;
        }
        let width = self.width(words, size, bold);
        let face = if bold {
            &self.faces.bold
        } else {
            &self.faces.regular
        };
        let one = (rect.w / width.max(1.)).min(1.);
        let size = if bold || one > 0.85 { size * one } else { size };
        let wrapped = face.wrap(words, size * self.scene.text_scale, rect.w);
        let label = face.label(&wrapped, size, ink(colour)).align(Align::Center);
        let height = label.measure_in(self.scene).height;
        let size = size * (rect.h / height.max(1.)).min(1.);
        self.line(rect, &wrapped, size, colour, bold, Align::Center);
    }
}
