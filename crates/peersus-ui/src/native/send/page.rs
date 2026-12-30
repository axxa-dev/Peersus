//! Make files fly: the invitation and portal, then this selection, then saved devices.
use super::{
    Act, Action, Frame, State,
    birds::{Ground, PERCH},
    identity,
};
use crate::native::scrollbar::Viewport;
use crate::{
    native::{
        flow::{BUTTON, Flow, glide},
        shell::ink,
    },
    view::{self, View},
};
use std::time::{Duration, Instant};
use xen::{Align, Description, Element, Rect, Role, Value};

/// A selection can have hundreds of rows. Changes to transfer progress, hover and the
/// portal's animations must not re-shape every off-screen filename in that list.
#[derive(Default)]
pub(super) struct FileLayout {
    key: Option<(view::Lap, f32, f32, crate::i18n::Language, bool)>,
    heights: Vec<f32>,
}

impl Frame<'_> {
    pub(super) fn send_in(
        &mut self,
        view: &View,
        state: &mut State,
        flow: &mut Flow,
        now: Duration,
    ) {
        let gap = self.form.page_section_gap();
        let wide = self.form == view::Form::Wide;
        let side_by_side = if wide {
            self.desktop_split(flow.w)
        } else {
            self.form.page_puts_portal_beside_text()
        };
        let room = if !wide && side_by_side && flow.w < Self::BESIDE_PORTAL {
            flow.w * 0.54
        } else {
            flow.w
        };
        let extent = self.portal_extent(room);
        let disc = if side_by_side {
            let mut title = Flow {
                x: flow.x,
                y: 0.,
                w: (flow.w - extent - if wide { 0. } else { gap }).max(0.),
                draw: false,
            };
            self.send_title(&mut title);
            let height = title.y.max(extent);
            let block = flow.take(height);
            if flow.draw {
                title.y = block.y + (height - title.y) / 2.;
                title.draw = true;
                self.send_title(&mut title);
            }
            block.at(block.w - extent, (block.h - extent) / 2., extent, extent)
        } else {
            self.send_title(flow);
            flow.gap(gap);
            let row = flow.take(extent);
            row.at((row.w - extent) / 2., 0., extent, extent)
        };
        if flow.draw {
            self.send_portal(view, state, disc, now);
        }
        let Some(display) = &state.display else {
            return;
        };
        if let Some(notice) = &display.notice {
            flow.gap(gap);
            self.words(flow, notice, 14., self.palette.muted, false);
        }
        if !display.batch.is_empty() {
            flow.gap(gap);
            self.transfers_here(view, flow, &state.here, &display.batch, |act| {
                Action::Send(Act::Here(act))
            });
        }
        let items = display.prepared.len() + usize::from(display.preview.is_some());
        let folded = state.here.folded() && view::folded_line(&display.batch).is_some();
        if items != 0 && !folded {
            flow.gap(if display.batch.is_empty() { gap } else { 10. });
            let editable = state.count(view) > 0;
            let layout = &mut state.file_layout;
            let key = (
                state.lap,
                flow.w,
                self.scene.text_scale,
                self.language,
                editable,
            );
            if layout.key != Some(key) {
                layout.key = Some(key);
                layout.heights.clear();
            }
            let mut rows = |frame: &mut Frame<'_>, body: &mut Flow| {
                if editable {
                    frame.selection_buttons(body, !display.unavailable);
                    body.gap(10.);
                }
                for (index, name) in display.prepared.iter().enumerate() {
                    if index > 0 {
                        body.gap(10.);
                    }
                    if let Some(&height) = layout.heights.get(index) {
                        let bounds = Rect::new(body.x, body.y, body.w, height);
                        if !body.draw || frame.scene.visible(bounds).h <= 0. {
                            body.gap(height);
                            continue;
                        }
                    }
                    let start = body.y;
                    frame.prepared(body, name, None, editable.then_some(Act::Remove(index)));
                    if layout.heights.len() == index {
                        layout.heights.push(body.y - start);
                    }
                }
                if let Some(preview) = &display.preview {
                    if !display.prepared.is_empty() {
                        body.gap(10.);
                    }
                    let text = frame.tr("Text");
                    frame.prepared(
                        body,
                        text,
                        Some(preview),
                        editable.then_some(Act::RemoveText),
                    );
                }
            };
            if let Some(height) = view::transfer_list_height(items) {
                let viewport = flow.take(height);
                if flow.draw {
                    self.scene.describe(
                        Description::new(Role::List, viewport)
                            .target(Action::Send(Act::FilesScroll))
                            .name(self.tr("OUTGOING · PREPARED")),
                        |_| {},
                    );
                    self.scrolled_by(
                        crate::native::flow::PageArea::pinned(viewport),
                        (0., 0.),
                        &mut state.files_scroll,
                        Action::Send(Act::FilesScroll),
                        rows,
                    );
                }
            } else {
                if flow.draw {
                    state.files_scroll = Viewport::default();
                }
                rows(self, flow);
            }
        }
        let compact = self.form.send_is_the_circle_alone();
        if (compact || wide) && items == 0 && display.batch.is_empty() {
            // The empty transfer list still stands between the portal and this heading.
            flow.gap(gap);
        }
        flow.gap(gap);
        self.section_aligned(
            flow,
            "OR PICK A SAVED DEVICE",
            if compact { Align::Center } else { Align::Start },
        );
        flow.gap(if compact || wide { gap } else { 14. });
        if view.devices.is_empty() {
            let empty =
                self.tr("No saved devices yet. Send by code, and keep the device when asked.");
            self.words(flow, empty, 15., self.palette.muted, false);
            return;
        }
        if let Some(waiting) = &display.waiting {
            self.words(flow, waiting, 14., self.palette.muted, false);
            flow.gap(10.);
        }
        let card = self.form.device_card_width().unwrap_or(flow.w).min(flow.w);
        let columns = ((flow.w + 14.) / (card + 14.)).floor().max(1.) as usize;
        let base = if wide {
            2. * 16. + (40_f32 * self.scene.text_scale).max(40.)
        } else {
            88. * self.scene.text_scale.max(1.)
        };
        let expanded = self.scene.feedback.pressed.and_then(|action| {
            let Action::Send(Act::Device(key)) = action else {
                return None;
            };
            let index = view
                .devices
                .iter()
                .position(|device| identity(&device.id) == key)?;
            let text = display.statuses.get(index)?.as_deref()?;
            let taken = beside_words(state.chosen.contains(&view.devices[index].id));
            if !view.settings.reduced_motion {
                return None;
            }
            let wrap =
                self.faces
                    .regular
                    .wrap(text, 12. * self.scene.text_scale, (card - taken).max(1.));
            let height = self
                .label(&wrap, 12., self.palette.muted, false)
                .measure_in(self.scene)
                .height;
            Some((
                index / columns,
                (height - 16. * self.scene.text_scale).max(0.),
            ))
        });
        let mut pointed = false;
        let mut cards = Vec::new();
        for (row, group) in view.devices.chunks(columns).enumerate() {
            if row > 0 {
                flow.gap(if compact || wide { 10. } else { 14. });
            }
            let height = base
                + expanded
                    .filter(|(at, _)| *at == row)
                    .map_or(0., |(_, extra)| extra);
            let band = flow.take(height);
            if !flow.draw {
                continue;
            }
            let seen = self.scene.visible(band).h > 0.;
            for (column, device) in group.iter().enumerate() {
                let index = row * columns + column;
                let place = band.at(column as f32 * (card + 14.), 0., card, height);
                let key = identity(&device.id);
                cards.push((key, place, device.presence.reachable()));
                if !seen {
                    continue;
                }
                let id = Action::Send(Act::Device(key));
                let status = display.statuses.get(index).and_then(Option::as_deref);
                let hover = self.scene.feedback.hovered == Some(id);
                let press = self.scene.feedback.pressed == Some(id);
                let mut started = None;
                if status.is_some()
                    && (hover
                        || press
                        || state
                            .pointing
                            .is_some_and(|(at, _, touch)| at == key && touch))
                {
                    let now = self.scene.now();
                    if state.pointing.is_none_or(|(at, _, _)| at != key) {
                        state.pointing = Some((key, now, press && !hover));
                    }
                    if let Some((_, start, touch)) = state.pointing {
                        started = Some((start, touch));
                    }
                    pointed = true;
                }
                let picked = state.chosen.contains(&device.id);
                let status = CardStatus {
                    words: status,
                    started,
                    reduced: view.settings.reduced_motion,
                };
                if self.send_device(place, id, device, picked, status) && started.is_some() {
                    state.pointing = None;
                }
            }
        }
        if flow.draw && !pointed {
            state.pointing = None;
        }
        if flow.draw {
            let picked: Vec<u64> = state
                .chosen
                .iter()
                .map(String::as_str)
                .map(identity)
                .collect();
            let ground = Ground {
                cards: &cards,
                picked: &picked,
                hurry: state.portal.held(self.scene.now()).is_some()
                    || matches!(display.circle.batch, view::BatchState::Going { .. }),
                arrived: display.result_shown
                    && matches!(display.circle.batch, view::BatchState::Sent { .. }),
            };
            self.send_birds(&mut state.birds, &ground, view.settings.reduced_motion);
        }
    }

    fn send_title(&mut self, flow: &mut Flow) {
        self.headline(
            flow,
            self.tr("Make files"),
            self.tr("fly."),
            self.palette.send,
        );
        let wide = self.form.page_puts_portal_beside_text();
        flow.gap(if wide { 16. } else { 8. });
        let detail = self.tr("One action. One destination. Move files between your devices without a labyrinth of menus.");
        self.words(
            flow,
            detail,
            if wide { 20. } else { 15. },
            self.palette.muted,
            false,
        );
    }

    fn selection_buttons(&mut self, flow: &mut Flow, can_add: bool) {
        let (add, clear) = (self.tr("+ Add more files"), self.tr("Clear the list"));
        let first = self.button_width(add).min(flow.w);
        let last = self.button_width(clear).min(flow.w);
        let beside = first + last + 10. <= flow.w;
        let height = BUTTON.max(36. * self.scene.text_scale);
        let top = flow.take(height);
        let end = if beside {
            top
        } else {
            flow.gap(8.);
            flow.take(height)
        };
        if flow.draw {
            self.button(
                top.at(0., 0., first, top.h),
                add,
                Action::Send(Act::Add),
                can_add,
            );
            self.button(
                end.at(end.w - last, 0., last, end.h),
                clear,
                Action::Send(Act::Clear),
                true,
            );
        }
    }

    fn prepared(
        &mut self,
        flow: &mut Flow,
        title: &str,
        preview: Option<&str>,
        remove: Option<Act>,
    ) {
        let palette = self.palette;
        self.card(flow, |frame, body| {
            let full = body.w;
            let top = body.y;
            if remove.is_some() {
                body.w = (body.w - 48.).max(0.);
            }
            frame.words(body, title, 16., palette.text, true);
            if let Some(text) = preview {
                body.gap(6.);
                let shown =
                    frame
                        .faces
                        .regular
                        .clamp(text, 14. * frame.scene.text_scale, body.w, 2);
                let label = frame.label(&shown, 14., palette.text, false);
                let place = body.take(label.measure_in(frame.scene).height);
                if body.draw {
                    label.paint(frame.scene, place);
                }
            }
            body.gap(6.);
            let status = frame.tr("OUTGOING · PREPARED");
            frame.words(body, status, 11., palette.muted, false);
            if let Some(remove) = remove
                && body.draw
            {
                let side = 36_f32.min(full);
                let button = Rect::new(
                    body.x + full - side,
                    top + (body.y - top - side) / 2.,
                    side,
                    side,
                );
                let action = Action::Send(remove);
                let theme = frame.kit();
                let open = frame.near(action);
                let icon = xen::element(|scene, rect: Rect| {
                    let place = rect.inset(10., 10.);
                    super::super::icons::plain(scene, place, "close", palette.text, open);
                });
                xen_kit::Button::new(action, icon, &theme)
                    .named(frame.tr("Remove"))
                    .paint(frame.scene, button);
                frame.tip(action, button, frame.tr("Remove"));
            }
        });
    }

    /// The presence is separate from the optional, lower-priority custom status.
    fn send_device(
        &mut self,
        rect: Rect,
        action: Action,
        device: &view::Device,
        picked: bool,
        status: CardStatus<'_>,
    ) -> bool {
        let p = self.palette;
        let enabled = device.presence.reachable();
        let highlight = self.scene.feedback.hovered == Some(action)
            || self.scene.feedback.focused == Some(action);
        let line = if picked || enabled && self.scene.feedback.focused == Some(action) {
            p.send
        } else {
            p.border
        };
        let edge = if picked { 2. } else { 1. };
        self.scene.quad(rect, 14., ink(line));
        self.scene.quad(
            rect.inset(edge, edge),
            14. - edge,
            ink(if enabled && highlight {
                p.raised
            } else {
                p.surface
            }),
        );
        let description = Description::new(Role::Button, rect)
            .name(&device.name)
            .value(Value::Selected(picked));
        if enabled {
            self.scene.describe(description.target(action), |scene| {
                scene.control(rect, action)
            });
        } else {
            self.scene
                .inert(rect, |scene| scene.describe(description, |_| {}));
            self.scene.on_scroll(rect, Action::Send(Act::Scroll));
        }
        let avatar = rect.at(16., (rect.h - 40.) / 2., 40., 40.);
        self.avatar(avatar, device.picture, &device.name);
        let taken = beside_words(picked);
        let text = rect.at(70., 0., (rect.w - taken).max(0.), rect.h);
        let unit = self.scene.text_scale;
        let expanded = status.reduced && self.scene.feedback.pressed == Some(action);
        let y = if expanded {
            16. * unit
        } else {
            (text.h - if status.words.is_some() { 56. } else { 40. } * unit) / 2.
        };
        let name = self.faces.bold.clamp(&device.name, 17. * unit, text.w, 1);
        self.line(
            text.band(y, 23. * unit),
            &name,
            17.,
            p.text,
            true,
            Align::Start,
        );
        let (presence, tone) = p.of_presence(&device.presence);
        let presence = self.tr(presence);
        self.mono(
            text.band(y + 23. * unit, 17. * unit),
            presence,
            11.,
            tone,
            Align::Start,
        );
        let mut done = false;
        if let Some(words) = status.words {
            let slot = text.band(y + 40. * unit, 16. * unit);
            let label = self.label(words, 12., p.muted, false);
            if expanded {
                let wrap = self.faces.regular.wrap(words, 12. * unit, slot.w);
                let label = self.label(&wrap, 12., p.muted, false);
                let height = label.measure_in(self.scene).height;
                label.paint(self.scene, slot.band(0., height));
                done = true;
            } else if let Some((start, touch)) = status.started
                && !status.reduced
                && self.scene.visible(slot).h > 0.
                && let size = label.measure_at_height(self.scene, slot.h)
                && let Some(x) = glide(false).sample(self.scene, start, size.width - slot.w, touch)
            {
                self.scene.clip(slot, |scene| {
                    label.paint(
                        scene,
                        slot.at(
                            -x,
                            (slot.h - size.height) / 2.,
                            size.width + 2.,
                            size.height,
                        ),
                    )
                });
            } else {
                let short = self.faces.regular.clamp(words, 12. * unit, slot.w, 1);
                self.line(slot, &short, 12., p.muted, false, Align::Start);
                done = true;
            }
        }
        if !enabled {
            self.scene.veil(rect, 14., ink(p.background), 0.45);
        }
        done
    }
}

/// What a card holds beside its words: the picture and, once it is picked, its bird.
fn beside_words(picked: bool) -> f32 {
    if picked { 84. + PERCH + 8. } else { 84. }
}

struct CardStatus<'a> {
    words: Option<&'a str>,
    started: Option<(Instant, bool)>,
    reduced: bool,
}
