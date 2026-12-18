//! The Transfers page: the owner's whole record, searched and filtered without changing it.
mod rows;
pub(crate) use rows::{Here, HereAct};

use super::{
    Action,
    flow::{BUTTON, Flow, PageArea, WHEEL_STEP},
    room::Cx,
    shell::{Frame, ink},
};
use crate::native::scrollbar::{StripViewport, Viewport};
use crate::{
    Page,
    link::{Link, Platform},
    view::{self, Confirm, Progress, TextAction, TransferFilter, View},
};
use peersus_core::model::Command;
use rows::{RowAct, Rows};
use std::collections::HashSet;
use xen::{
    Align, Description, Editor, Element, Event, Input, InputKind, KeyValue, Keystroke, NamedKey,
    Rect, Redraw, Role, Scroll, Value,
};
use xen_kit::Strip;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Scroll,
    Search,
    Filters,
    Filter(TransferFilter),
    Clear,
    Keep,
    Row(u64, RowAct),
}

#[derive(Default)]
pub(crate) struct State {
    scroll: Viewport,
    search: Option<Editor>,
    editing: bool,
    filter: TransferFilter,
    strip: StripViewport,
    clear: Confirm,
    rows: Rows,
}

fn target(act: Act) -> Action {
    Action::Transfers(act)
}

fn row(at: u64, act: RowAct) -> Action {
    target(Act::Row(at, act))
}

impl State {
    pub(super) fn platform(&mut self, platform: &Platform) {
        self.rows.platform(platform);
    }

    pub(super) fn mounted(&mut self, _redraw: Redraw, _link: Option<&Link>) {}

    pub(super) fn refreshed(&mut self, view: &View, _link: Option<&Link>) {
        self.rows.retain(&view.transfers);
    }

    pub(super) fn page(&mut self, open: Page) {
        if open != Page::Transfers && self.search.take().is_some() {
            self.editing = false;
            self.scroll = Viewport::default();
            self.strip = StripViewport::default();
            self.filter = TransferFilter::default();
            self.clear = self.clear.cancelled();
        }
    }

    fn found<'v>(&self, view: &'v View) -> view::Sections<'v> {
        let query = self.search.as_ref().map_or("", Editor::text);
        let mut parts = view::sections(&view.transfers);
        if !query.is_empty() || self.filter != TransferFilter::All {
            let matches: HashSet<_> = view::find_transfers(&view.transfers, query, self.filter)
                .into_iter()
                .map(|item| item.id.as_str())
                .collect();
            parts
                .going
                .retain(|item| matches.contains(item.id.as_str()));
            parts
                .history
                .retain(|item| matches.contains(item.id.as_str()));
        }
        parts.history.truncate(view::HISTORY_ROWS_MADE);
        parts
    }

    pub(super) fn event(&mut self, act: Act, event: Event, cx: &mut Cx<'_>) -> bool {
        match (act, event) {
            (Act::Scroll, event) => return self.scroll.input(event),
            (Act::Filters, event) => return self.strip.input(event),
            (Act::Search, Event::Press) => self.editing = true,
            (Act::Search, Event::Input(Input::Type)) => {
                self.clear = self.clear.cancelled();
                self.scroll.scroll(Scroll::Home);
            }
            (Act::Search, Event::Input(_)) => self.editing = false,
            (Act::Filter(filter), Event::Press) => {
                self.filter = filter;
                self.clear = self.clear.cancelled();
                self.scroll.scroll(Scroll::Home);
            }
            (Act::Keep, Event::Press) => self.clear = self.clear.cancelled(),
            (Act::Clear, Event::Press) => {
                if cx
                    .view
                    .is_none_or(|view| self.found(view).history.is_empty())
                {
                    return false;
                }
                let (next, clear) = self.clear.pressed();
                self.clear = next;
                if clear {
                    cx.ask(Command::ClearHistory {});
                }
            }
            (Act::Row(index, act), Event::Press) => return self.rows.press(index, act, cx),
            (Act::Row(index, RowAct::File(_)), Event::Secondary { .. } | Event::Hold { .. }) => {
                return self.rows.show_folder(index, cx);
            }
            _ => return false,
        }
        true
    }

    pub(super) fn editor(&mut self) -> Option<(Act, &mut Editor)> {
        self.search
            .as_mut()
            .filter(|_| self.editing)
            .map(|editor| (Act::Search, editor))
    }

    pub(super) fn key(&mut self, key: &Keystroke<'_>, cx: &mut Cx<'_>) -> bool {
        if *cx.page == Page::Transfers
            && self.clear == Confirm::Asking
            && matches!(
                key.key,
                KeyValue::Named(NamedKey::Escape | NamedKey::BrowserBack)
            )
        {
            self.clear = self.clear.cancelled();
            return true;
        }
        false
    }
}

impl Frame<'_> {
    pub(super) fn transfers(
        &mut self,
        view: &View,
        page: PageArea,
        state: &mut State,
    ) -> super::flow::PageRange {
        let parts = state.found(view);
        let clearable = !parts.history.is_empty();
        if !clearable {
            state.clear = state.clear.cancelled();
        }
        let search = state
            .search
            .get_or_insert_with(|| Editor::new(InputKind::Search, ""));
        self.scrolled(
            page,
            &mut state.scroll,
            target(Act::Scroll),
            |frame, flow| {
                let desktop = frame.form == view::Form::Wide;
                let gap = frame.form.page_section_gap();
                frame.section(flow, "TRANSFERS");
                flow.gap(gap);
                let field = flow.take(if desktop { 34. } else { 42. });
                if flow.draw {
                    frame.field(
                        field,
                        target(Act::Search),
                        search,
                        frame.tr("Search transfers"),
                        state.editing,
                    );
                }
                flow.gap(gap);
                frame.transfer_chips(flow, state.filter, &mut state.strip);
                flow.gap(gap);
                if parts.going.is_empty() && parts.history.is_empty() {
                    let message = frame.tr(if view.transfers.is_empty() {
                        "Nothing has been sent or received yet."
                    } else {
                        "No transfer matches."
                    });
                    frame.words(flow, message, 15., frame.palette.muted, false);
                    return;
                }
                frame.transfer_header(flow, clearable, state.clear);
                flow.gap(10.);
                if desktop && parts.going.is_empty() {
                    // Freya's empty running group still separates header and history.
                    flow.gap(10.);
                }
                for item in &parts.going {
                    frame.transfer_card(view, flow, item, &state.rows, row);
                    flow.gap(10.);
                }
                for item in &parts.history {
                    frame.transfer_history(flow, item, &state.rows);
                    flow.gap(view::HISTORY_ROW_GAP);
                }
            },
        );
        (&state.scroll).into()
    }

    fn transfer_header(&mut self, flow: &mut Flow, clearable: bool, asking: Confirm) {
        let heading = self.tr("TRANSFERS");
        let title = flow.take(BUTTON);
        if flow.draw {
            self.mono(title, heading, 12., self.palette.muted, Align::Start);
        }
        if !clearable {
            return;
        }
        let confirm = asking == Confirm::Asking;
        let clear = self.tr(if confirm { "Clear them?" } else { "Clear" });
        let keep = self.tr("Keep");
        let width = self.button_width(clear);
        let beside = if confirm {
            self.button_width(keep) + 8.
        } else {
            0.
        };
        let heading_width = self
            .faces
            .mono
            .measure(heading, 12. * self.scene.text_scale)
            .width;
        let bar = if heading_width + 16. + width + beside <= title.w {
            title.band((title.h - BUTTON) / 2., BUTTON)
        } else {
            flow.take(BUTTON)
        };
        if !flow.draw {
            return;
        }
        let x = bar.x + bar.w - width;
        if confirm {
            self.button(
                Rect::new(x - beside, bar.y, beside - 8., BUTTON),
                keep,
                target(Act::Keep),
                true,
            );
        }
        self.button(
            Rect::new(x, bar.y, width, BUTTON),
            clear,
            target(Act::Clear),
            true,
        );
    }

    fn transfer_chips(
        &mut self,
        flow: &mut Flow,
        selected: TransferFilter,
        strip: &mut StripViewport,
    ) {
        let wide = self.form == view::Form::Wide;
        let bar = flow.take(if wide { BUTTON } else { 34. });
        let chips = TransferFilter::ALL.map(|filter| {
            let label = self.tr(filter.label());
            (filter, label, self.button_width(label))
        });
        let widths = chips.map(|(_, _, width)| width);
        if wide || widths.iter().sum::<f32>() + 8. * (widths.len() - 1) as f32 > bar.w {
            flow.gap(crate::native::scrollbar::LANE);
        }
        if !flow.draw {
            return;
        }
        let palette = self.palette;
        let faces = self.faces;
        self.watch_scroll(bar, target(Act::Filters));
        Strip::new(target(Act::Filters), strip, &widths, 8., WHEEL_STEP)
            .named(self.tr("TRANSFERS"))
            .selected(chips.iter().position(|(filter, ..)| *filter == selected))
            .item(|scene, item| {
                let (filter, label, _) = chips[item.index];
                let rect = item.bounds;
                let id = target(Act::Filter(filter));
                let on = item.selected;
                let (fill, text) = if wide && on {
                    (palette.button, palette.button_text)
                } else if wide {
                    (palette.raised, palette.text)
                } else if on {
                    (palette.send, crate::glyph::ink_on(palette.send))
                } else if scene.feedback.hovered == Some(id) || scene.feedback.focused == Some(id) {
                    (palette.raised, palette.text)
                } else {
                    (palette.surface, palette.text)
                };
                scene.describe(
                    Description::new(Role::Button, rect)
                        .name(label)
                        .target(id)
                        .value(Value::Selected(on)),
                    |scene| {
                        if wide && !on {
                            scene.quad(rect, 8., ink(palette.border));
                            scene.quad(rect.inset(1., 1.), 7., ink(fill));
                        } else {
                            scene.quad(rect, if wide { 8. } else { rect.h / 2. }, ink(fill));
                        }
                        let label = faces
                            .regular
                            .label(label, 14., ink(text))
                            .align(Align::Center);
                        let h = label.measure_in(scene).height;
                        label.paint(scene, rect.band((bar.h - h) / 2., h));
                        scene.control(rect, id);
                    },
                );
            })
            .paint(self.scene, bar);
        self.strip_bar(bar, strip, target(Act::Filters));
    }

    fn transfer_history(&mut self, flow: &mut Flow, item: &Progress, rows: &Rows) {
        if let Some(receipt) = item.received_text() {
            self.card(flow, |frame, body| {
                let from = view::text_sender_in(frame.language, item.from.as_deref());
                let from = frame.faces.bold.clamp(&from, 15., body.w, 1);
                frame.words(body, &from, 15., frame.palette.text, true);
                body.gap(6.);
                let preview = view::text_preview(&receipt.text);
                let preview = frame.faces.regular.clamp(&preview, 14., body.w, 2);
                frame.words(body, &preview, 14., frame.palette.muted, false);
                body.gap(8.);
                let bar = body.take(BUTTON);
                if body.draw {
                    let at = rows::slot(&item.id);
                    let (first, second) = view::text_actions(receipt.text.as_str());
                    let mut x = bar.x;
                    for action in std::iter::once(first).chain(second) {
                        let (key, action) = match action {
                            TextAction::Open(_) => ("Open", RowAct::OpenText),
                            TextAction::Copy => ("Copy", RowAct::Copy),
                        };
                        let label = frame.tr(key);
                        let width = frame.button_width(label);
                        frame.button(
                            Rect::new(x, bar.y, width, bar.h),
                            label,
                            row(at, action),
                            true,
                        );
                        x += width + 8.;
                    }
                }
                rows.note(frame, body, &item.id);
            });
            return;
        }
        let rect = flow.take(view::HISTORY_ROW_HEIGHT);
        if !flow.draw || self.scene.visible(rect).h <= 0. {
            return;
        }
        let palette = self.palette;
        self.scene.quad(rect, 10., ink(palette.border));
        // The row is the control: a press on a file that arrived opens it. There is no button beside the name.
        let named = rows::press_name(self, item);
        let press = named.as_ref().map(|(file, name)| {
            (
                row(rows::slot(&item.id), RowAct::File(*file)),
                name.as_str(),
            )
        });
        let fill = self.pressable_fill(rect, press);
        self.scene.quad(rect.inset(1., 1.), 9., ink(fill));
        let inner = rect.inset(12., 6.);
        let name = self
            .faces
            .bold
            .clamp(item.name_in(self.language), 15., inner.w, 1);
        self.line(
            inner.band(0., 23.),
            &name,
            15.,
            palette.text,
            true,
            Align::Start,
        );
        let (words, colour) = self.transfer_status(item);
        if self.form == view::Form::Wide {
            let status = self
                .faces
                .mono
                .clamp(&words, 11. * self.scene.text_scale, inner.w, 1);
            self.mono(inner.band(23., 19.), &status, 11., colour, Align::Start);
            return;
        }
        let words = self.faces.regular.clamp(&words, 12., inner.w, 1);
        self.line(
            inner.band(23., 19.),
            &words,
            12.,
            colour,
            false,
            Align::Start,
        );
    }

    /// Confirmation is part of the list header. The arrival overlay belongs to Receive.
    pub(super) fn transfers_over(&mut self, _view: &View, _state: &mut State) {}
}

#[cfg(test)]
mod tests;
