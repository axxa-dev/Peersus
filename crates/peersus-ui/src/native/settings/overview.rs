//! A summary of the owner's current reading. File totals belong to the history still on this device.
use super::{Act, Flow, Frame, action, ink};
use crate::native::flow::Overflow;
use crate::{
    i18n,
    view::{self, Presence, View},
};
use peersus_core::{config::Theme, model::PluginStatus};
use xen::{Align, Element};
use xen_kit::GlideState;

impl Frame<'_> {
    pub(super) fn overview(&mut self, view: &View, flow: &mut Flow, lines: &mut [GlideState; 12]) {
        let settings = &view.settings;
        let padding = 18.;
        let mut show =
            |frame: &mut Frame<'_>, flow: &mut Flow, index: usize, name: &str, value: &str| {
                frame.fact_line(
                    flow,
                    name,
                    value,
                    Some((&mut lines[index], index, settings.reduced_motion)),
                );
            };
        let theme = match settings.theme {
            Theme::System => "System",
            Theme::Light => "Light",
            Theme::Dark => "Dark",
            Theme::Custom => "Custom",
        };
        self.section(flow, "HOW THINGS STAND");
        flow.gap(14.);
        self.padded_card(flow, padding, |frame, flow| {
            let rows = [
                ("This device", settings.device_name.as_str()),
                ("Appearance", frame.tr(theme)),
                (
                    "Internet relays",
                    frame.tr(if settings.network.allow_relay {
                        "on"
                    } else {
                        "off"
                    }),
                ),
                (
                    "Runs in the background",
                    frame.tr(if settings.background { "yes" } else { "no" }),
                ),
                ("Version", view::running_version(&view.update)),
                ("Updates", frame.tr(view::update_word(view.update.status))),
            ];
            for (index, (name, value)) in rows.into_iter().enumerate() {
                if index > 0 {
                    flow.gap(8.);
                }
                show(frame, flow, index, name, value);
            }
        });
        flow.gap(14.);
        // The value determines how much room the name can use, so both
        // measuring and painting need the same values.
        let values = {
            let moving = view.transfers.iter().filter(|t| t.stoppable()).count();
            let online = view
                .devices
                .iter()
                .filter(|d| d.presence == Presence::Online)
                .count();
            let running = view
                .plugins
                .iter()
                .filter(|p| p.status == PluginStatus::Running)
                .count();
            let paired = i18n::format(
                self.language,
                "{total} ({online} online)",
                &[
                    ("total", &view.devices.len().to_string()),
                    ("online", &online.to_string()),
                ],
            );
            let extensions = i18n::format(
                self.language,
                "{total} ({running} running)",
                &[
                    ("total", &view.plugins.len().to_string()),
                    ("running", &running.to_string()),
                ],
            );
            [paired, moving.to_string(), extensions]
        };
        self.padded_card(flow, padding, |frame, flow| {
            for (index, name) in ["Paired devices", "Transfers in progress", "Extensions"]
                .into_iter()
                .enumerate()
            {
                if index > 0 {
                    flow.gap(8.);
                }
                show(frame, flow, 6 + index, name, &values[index]);
            }
        });
        flow.gap(14.);
        let totals = view.file_totals();
        self.padded_card(flow, padding, |frame, flow| {
            for (index, (name, number)) in [
                ("Files sent", totals.sent),
                ("Files received", totals.received),
                ("Files in all", totals.total),
            ]
            .into_iter()
            .enumerate()
            {
                if index > 0 {
                    flow.gap(8.);
                }
                show(frame, flow, 9 + index, name, &number.to_string());
            }
        });
        flow.gap(14.);
        self.padded_card(flow, padding, |frame, flow| {
            frame.setting_note(flow, "A short practice with made-up devices: sending, receiving, pairing and the lists. Nothing real is sent.");
            flow.gap(8.);
            frame.button_row(flow, "Show the tutorial again", action(Act::Tutorial), true);
        });
    }

    /// A value takes its natural width up to half the row. The name
    /// takes all remaining space, wrapping only when it actually needs to.
    pub(super) fn fact(&mut self, flow: &mut Flow, english: &str, value: &str) {
        self.fact_line(flow, english, value, None);
    }

    fn fact_line(
        &mut self,
        flow: &mut Flow,
        english: &str,
        value: &str,
        slide: Option<(&mut GlideState, usize, bool)>,
    ) {
        let scale = self.scene.text_scale;
        let size = 14.;
        let width = self
            .width(value, size * scale, true)
            .ceil()
            .min(flow.w / 2.);
        let name_width = flow.w - width;
        let name = self
            .faces
            .regular
            .wrap(self.tr(english), size * scale, name_width);
        let label = self
            .faces
            .regular
            .label(&name, size, ink(self.palette.muted));
        let h = label.measure_in(self.scene).height * scale;
        // A scaled single-line label needs room for the line box, even when
        // its natural glyph height is smaller. Wrapped names keep all lines.
        let row = flow.take(if scale > 1. {
            h.max(size * scale * 1.4)
        } else {
            h
        });
        if flow.draw {
            // A wrapped name needs its entire scaled height, not the one-line caption box.
            label.paint(self.scene, row.at(0., 0., name_width, row.h));
            let rect = row.at(row.w - width, 0., width, row.h);
            if let Some((line, index, reduced)) = slide
                && self.width(value, size * scale, true) > width
            {
                Overflow {
                    text: value,
                    size,
                    colour: self.palette.text,
                    bold: true,
                    automatic: false,
                    reduced,
                }
                .paint(self, rect, action(Act::Fact(index)), line);
                return;
            }
            let shown = self
                .faces
                .bold
                .clamp(value, size * self.scene.text_scale, width, 1);
            self.faces
                .bold
                .label(&shown, size, ink(self.palette.text))
                .align(Align::End)
                .paint(self.scene, rect);
        }
    }
}
