//! The tab and its cards scroll independently of the page behind them. Measurements never register input.
use super::*;
use crate::native::{Faces, icons, pictures::Pictures};
use xen::{RowFlow, Scene};

#[derive(Clone, Copy)]
pub(super) struct Surface<'a> {
    palette: crate::theme::Palette,
    language: i18n::Language,
    form: view::Form,
    reduced: bool,
    bounds: Rect,
    faces: &'a Faces,
    pictures: &'a Pictures,
}

impl Surface<'_> {
    pub(super) fn frame<'a>(&'a self, scene: &'a mut Scene<Action>) -> Frame<'a> {
        Frame {
            scene,
            palette: self.palette,
            language: self.language,
            form: self.form,
            reduced: self.reduced,
            bounds: self.bounds,
            faces: self.faces,
            pictures: self.pictures,
        }
    }
}

pub(super) fn measured(w: f32) -> Flow {
    Flow {
        x: 0.,
        y: 0.,
        w,
        draw: false,
    }
}

impl<'a> Frame<'a> {
    pub(super) fn manager_surface(&self) -> Surface<'a> {
        Surface {
            palette: self.palette,
            language: self.language,
            form: self.form,
            reduced: self.reduced,
            bounds: self.bounds,
            faces: self.faces,
            pictures: self.pictures,
        }
    }

    pub(super) fn manager_scroll(
        &mut self,
        area: Rect,
        height: f32,
        scroll: &mut Viewport,
        act: Act,
        mut paint: impl FnMut(&mut Frame<'_>, &mut Flow),
    ) -> f32 {
        let surface = self.manager_surface();
        let mut offset = 0.;
        let content = |scene: &mut Scene<Action>, body: Rect| {
            offset = area.y - body.y;
            paint(
                &mut surface.frame(scene),
                &mut Flow {
                    x: body.x,
                    y: body.y,
                    w: body.w,
                    draw: true,
                },
            );
        };
        if height > area.h {
            self.watch_scroll(area, target(act));
            scroll.content(self.scene, area, height, WHEEL_STEP, target(act), content);
            self.scrollbar(area, scroll, target(act));
        } else {
            scroll.scroll(Scroll::Home);
            let mut content = content;
            self.scene.clip(area, |scene| content(scene, area));
        }
        offset
    }

    pub(super) fn manager_card(
        &mut self,
        flow: &mut Flow,
        accent: bool,
        mut paint: impl FnMut(&mut Frame<'_>, &mut Flow),
    ) {
        let phone = self.form.settings_places_come_from_the_top();
        let pad = 18_f32.min(flow.w / 4.);
        let radius = 12.;
        let edge = if phone && accent { 1.5 } else { 1. };
        let mut inside = Flow {
            x: flow.x + pad,
            y: flow.y + pad,
            w: flow.w - pad * 2.,
            draw: false,
        };
        paint(self, &mut inside);
        let card = flow.take(inside.y + pad - flow.y);
        if !flow.draw || self.scene.visible(card).h <= 0. {
            return;
        }
        self.scene.quad(
            card,
            radius,
            ink(if accent {
                self.palette.send
            } else {
                self.palette.border
            }),
        );
        self.scene.quad(
            card.inset(edge, edge),
            radius - edge,
            ink(self.palette.surface),
        );
        let surface = self.manager_surface();
        inside.draw = true;
        inside.y = card.y + pad;
        self.scene
            .clip_rounded(card.inset(2., 2.), radius - 2., |scene| {
                paint(&mut surface.frame(scene), &mut inside)
            });
    }

    pub(super) fn manager_field(
        &mut self,
        flow: &mut Flow,
        field: Field,
        editor: &mut Editor,
        placeholder: &str,
        active: Option<Field>,
        enabled: bool,
    ) {
        let area = flow.take(if self.form == view::Form::Wide {
            34.
        } else {
            42.
        });
        if !flow.draw {
            return;
        }
        let surface = self.manager_surface();
        let mut paint = |scene: &mut Scene<Action>| {
            surface.frame(scene).field(
                area,
                target(Act::Field(field)),
                editor,
                placeholder,
                enabled && active == Some(field),
            )
        };
        self.scene.clip(area, |scene| {
            if enabled {
                paint(scene);
            } else {
                scene.inert(area, paint);
            }
        });
    }

    pub(super) fn manager_switch(
        &mut self,
        flow: &mut Flow,
        label: &str,
        on: bool,
        act: Act,
        colour: Rgb,
    ) {
        let width = (flow.w - 56.).max(0.);
        // The bundled face has no right-arrow glyph. Keep the owner's exact permission name for accessibility.
        let permission;
        let visible = if matches!(act, Act::Allow(_)) {
            permission = label.replace(" → ", " / ");
            &permission
        } else {
            label
        };
        let scale = self.scene.text_scale;
        let text = self.faces.regular.wrap(visible, 14. * scale, width);
        let label_run = self.label(&text, 14., colour, false);
        let height = label_run.measure_in(self.scene).height * scale;
        let area = flow.take(height.max(32.));
        if flow.draw {
            label_run.paint(
                self.scene,
                area.at(0., (area.h - height) / 2., width, height),
            );
            let mut theme = self.kit();
            if self.form == view::Form::Wide {
                theme.text = ink(self.palette.muted);
                theme.control = ink(self.palette.border);
            }
            let track = area.at(area.w - 42., (area.h - 24.) / 2., 42., 24.);
            let action = target(act);
            self.scene.hit(area, action);
            xen_kit::Switch::new(action, on, &theme)
                .named(label)
                .paint(self.scene, track);
        }
    }

    pub(super) fn manager_button(
        &mut self,
        area: Rect,
        name: &str,
        act: Act,
        enabled: bool,
        primary: bool,
    ) {
        let action = target(act);
        let theme = self.button_theme();
        let colour = if !enabled {
            self.palette.muted
        } else if primary && self.form == view::Form::Wide {
            self.palette.button_text
        } else if primary {
            crate::glyph::ink_on(self.palette.send)
        } else {
            self.palette.text
        };
        let selected = primary && matches!(act, Act::Choice(..));
        let mark = if selected { 14. } else { 0. };
        let text = self
            .faces
            .regular
            .wrap(name, 14., (area.w - 12. - mark).max(0.));
        let label = self.label(&text, 14., colour, false).align(Align::Center);
        let height = label.measure_in(self.scene).height;
        let paint = xen::element(move |scene: &mut Scene<Action>, rect: Rect| {
            if selected {
                scene.quad(rect.at(10., (rect.h - 6.) / 2., 6., 6.), 3., ink(colour));
            }
            label.paint(
                scene,
                rect.at(mark, (rect.h - height) / 2., rect.w - mark, height),
            );
        });
        let button = xen_kit::Button::new(action, paint, &theme)
            .enabled(enabled)
            .named(name);
        if primary && enabled {
            button.primary().paint(self.scene, area);
        } else {
            button.paint(self.scene, area);
        }
    }

    pub(super) fn manager_row(&mut self, flow: &mut Flow, buttons: &[(&str, Act, bool, bool)]) {
        let mut row = RowFlow::new((flow.x, flow.y), flow.w, 8., 8.);
        for &(name, act, enabled, primary) in buttons {
            let mark = if primary && matches!(act, Act::Choice(..)) {
                14.
            } else {
                0.
            };
            let width = (self.button_width(name) + mark).min(flow.w);
            let text = self
                .faces
                .regular
                .wrap(name, 14., (width - 12. - mark).max(0.));
            let height = (self
                .label(&text, 14., self.palette.text, false)
                .measure_in(self.scene)
                .height
                + if self.form == view::Form::Wide {
                    12.
                } else {
                    14.
                })
            .max(if self.form == view::Form::Wide {
                30.
            } else {
                36.
            });
            let rect = row.place(width, height);
            if flow.draw {
                self.manager_button(rect, name, act, enabled, primary);
            }
        }
        flow.y = row.bottom();
    }

    pub(super) fn manager_note(&mut self, flow: &mut Flow, words: &str) {
        self.words(flow, self.tr(words), 13., self.palette.muted, false);
    }

    pub(super) fn manager_disclosure(&mut self, rect: Rect, name: &str, open: bool, act: Act) {
        let action = target(act);
        let palette = self.palette;
        let near = self.near(action);
        self.scene.describe(
            Description::new(Role::Button, rect)
                .name(name)
                .target(action)
                .value(xen::Value::Selected(open)),
            |scene| {
                let mark = rect.at(0., (rect.h - 18.) / 2., 18., 18.);
                icons::plain(
                    scene,
                    mark,
                    if open { "chevron-up" } else { "chevron-down" },
                    palette.muted,
                    near,
                );
                scene.control(rect, action);
            },
        );
    }
}
