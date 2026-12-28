//! Settings opens from the gear as a page or a sheet; the desktop secondary menu names every tab.
use super::{Act, State, bar::Slot};
use crate::{
    glyph,
    native::{
        Action,
        flow::{Flow, PageArea},
        icons,
        room::Rooms,
        shell::{Frame, ink},
    },
    view::{self, SettingsTab, Sidebar, View},
};
use xen::{Align, Description, Element, Rect, Role};
use xen_kit::{PopupPlacement, PopupSide};

// At 1116×2480, 3.325× and σ14 the optimized software raster alone took 107 ms
// even on the coarsest grid (2×: 578 ms, full: 4204 ms). Keep the scrim on CPU.
const SHEET_BLUR_DOWNSAMPLE: u32 = 4;

impl Frame<'_> {
    pub(super) fn rail(&mut self, rect: Rect, view: &View, state: &mut State) {
        let p = self.palette;
        self.scene.quad(rect, 0., ink(p.sidebar));
        self.scene
            .quad(rect.at(rect.w - 1., 0., 1., rect.h), 0., ink(p.border));
        self.scrolled_by(
            rect,
            (5., 8.),
            &mut state.bar.rail_scroll,
            Action::Chrome(Act::RailScroll),
            |frame, flow| {
                let profile = flow.take(44.);
                if flow.draw {
                    let a = Action::Chrome(Act::Tab(Sidebar::PROFILE));
                    let name = &view.settings.device_name;
                    frame.scene.cursor(profile, xen::Cursor::Pointer);
                    frame.scene.describe(
                        Description::new(Role::Button, profile).target(a).name(name),
                        |s| s.control(profile, a),
                    );
                    let size = profile.w.min(36.);
                    frame.avatar(
                        profile.at((profile.w - size) / 2., 4., size, size),
                        view.profile_picture,
                        name,
                    );
                    frame.tip(a, profile, name);
                }
                flow.gap(12.);
                for &tab in SettingsTab::shown() {
                    let row = flow.take(44.);
                    if flow.draw {
                        frame.setting_place(row, tab, false);
                    }
                }
            },
        );
    }

    fn setting_place(&mut self, row: Rect, tab: SettingsTab, words: bool) {
        let p = self.palette;
        let title = self.tr(tab.title());
        let a = Action::Chrome(Act::Tab(tab));
        let hover =
            self.scene.feedback.hovered == Some(a) || self.scene.feedback.focused == Some(a);
        let ground = if hover { p.surface } else { p.raised };
        let open = self.near(a);
        self.scene.describe(
            Description::new(Role::Button, row).target(a).name(title),
            |scene| {
                if hover {
                    scene.quad(row, 8., ink(ground));
                }
                let side = row.w.min(glyph::LIST);
                let icon = row.at(
                    if words { 12. } else { (row.w - side) / 2. },
                    (row.h - side) / 2.,
                    side,
                    side,
                );
                icons::on(
                    scene,
                    icon,
                    glyph::name_of_tab(tab),
                    (p.send, p.muted, ground),
                    open,
                );
                scene.cursor(row, xen::Cursor::Pointer);
                scene.control(row, a);
            },
        );
        if words {
            self.cut_line(row.at(44., 0., row.w - 50., row.h), title, 14., p.text);
        }
        self.tip(a, row, title);
    }

    pub(in crate::native) fn quick_menu(&mut self, slot: &Slot, state: &mut State) {
        if self.form.settings_places_come_from_the_top() {
            return;
        }
        let amount = self.motion(&mut state.bar.menu, state.menu, state.reduced);
        if !view::Motion::mounted(state.menu, amount) {
            return;
        }
        let pop = view::Popup::at(amount);
        let up = state.dock.opens_up();
        let bounds = self.bounds;
        let row = (20. * self.scene.text_scale + 18.).max(40.);
        let h = row * SettingsTab::shown().len() as f32 + 12.;
        let w = (160. * self.scene.text_scale + 52.)
            .max(200.)
            .min(bounds.w - 20.);
        let right = state
            .bar
            .gear
            .map_or(bounds.x + bounds.w - 28., |r| r.x + r.w);
        // The menu meets the header six units inside its edge, aligned to the gear.
        let anchor = Rect::new(right, slot.header.y + 6., 0., slot.header.h - 12.);
        let mut panel = PopupPlacement {
            side: if up {
                PopupSide::Above
            } else {
                PopupSide::Below
            },
            align: Align::End,
            gap: 0.,
        }
        .place(anchor, (w, h), bounds.inset(8., 12.));
        if panel.w <= 12. || panel.h <= 12. {
            state.menu = false;
            return;
        }
        panel.y += pop.lift;
        let origin = (
            panel.x + panel.w,
            if up { panel.y + panel.h } else { panel.y },
        );
        if state.menu {
            let close = self.tr("Close");
            self.scene.modal(|s| {
                let action = Action::Chrome(Act::Quick);
                s.describe(
                    Description::new(Role::Group, bounds)
                        .name(close)
                        .target(action),
                    |s| s.hit(bounds, action),
                );
            });
        }
        let p = self.palette;
        self.with_scene(
            |scene, draw| {
                scene.scale_about(origin, pop.scale, |scene| {
                    scene.clip_rounded(panel, 12., |scene| {
                        scene.inert(panel, |_| {});
                        scene.opacity(pop.opacity, draw);
                        if !state.menu {
                            scene.inert(panel, |_| {});
                        }
                    });
                });
            },
            |frame| {
                frame.scene.quad(panel, 0., ink(p.raised));
                icons::ring(frame.scene, panel, 12., p.border);
                frame.scrolled_by(
                    panel.inset(6., 6.),
                    (0., 0.),
                    &mut state.bar.menu_scroll,
                    Action::Chrome(Act::MenuScroll),
                    |frame, flow| {
                        for &tab in SettingsTab::shown() {
                            let r = flow.take(row);
                            if flow.draw {
                                frame.setting_place(r.inset(0., 1.), tab, true);
                            }
                        }
                    },
                );
            },
        );
    }

    pub(in crate::native) fn settings_layer(
        &mut self,
        view: &View,
        slot: &Slot,
        rooms: &mut Rooms<'_>,
    ) {
        let state = &mut *rooms.chrome;
        if !self.form.settings_places_come_from_the_top() {
            return;
        }
        let progress = self.motion(&mut state.bar.menu, state.menu, state.reduced);
        if !view::Motion::mounted(state.menu, progress) {
            return;
        }
        let body = slot.body;
        let height = view::TopSheet::height(body.h);
        let top = view::TopSheet::top(progress, height, body.y);
        let panel = Rect::new(body.x, top, body.w, height);
        let close = Action::Chrome(Act::Sheet);
        if state.menu {
            self.scene.inert(body, |_| {});
            self.scene.hit(body, close);
        }
        // Use the presenting backend, not the preference: a renderer may have fallen back.
        if state.renderer.as_ref().is_some_and(|status| {
            status.active != xen::Backend::Software && !status.software_adapter
        }) {
            self.scene.backdrop_blur(
                body,
                xen::Blur::new(view::TopSheet::BLUR * progress).downsample(SHEET_BLUR_DOWNSAMPLE),
            );
        }
        self.scene.veil(
            body,
            0.,
            0,
            f32::from(view::TopSheet::scrim(progress)) / 255.,
        );
        self.clipped(body, |frame| {
            frame
                .scene
                .quad(panel, [0., 0., 20., 20.], ink(frame.palette.border));
            frame.scene.quad(
                panel.inset(1., 1.),
                [0., 0., 19., 19.],
                ink(frame.palette.raised),
            );
            if state.menu {
                frame
                    .scene
                    .clip_rounded(panel, [0., 0., 20., 20.], |s| s.inert(panel, |_| {}));
            }
            frame.clip_rounded(panel.inset(1., 1.), [0., 0., 19., 19.], |frame| {
                frame.settings(view, panel.into(), rooms.settings, rooms.manage);
            });
        });
        if !state.menu {
            self.scene
                .clip_rounded(panel, [0., 0., 20., 20.], |s| s.inert(panel, |_| {}));
        }
    }

    pub(in crate::native) fn unreachable(
        &mut self,
        document: PageArea,
        title: &str,
        detail: &str,
        state: &mut State,
        scroll: &mut crate::native::scrollbar::Viewport,
    ) {
        let p = self.palette;
        let page = document.clear();
        let margin = ((page.w - 620.) / 2.).max(20.);
        let rows = |frame: &mut Frame<'_>, flow: &mut Flow| {
            frame.words(flow, title, 28., p.text, true);
            flow.gap(10.);
            frame.words(flow, detail, 15., p.muted, false);
            if cfg!(target_os = "android") {
                return;
            }
            flow.gap(18.);
            frame.recovery_button(
                flow,
                if state.identity {
                    "Request unlock"
                } else {
                    "Restart"
                },
                Act::Restart,
                !state.busy,
            );
            if let Some(Err(message)) = state.outcome {
                flow.gap(10.);
                frame.words(flow, frame.tr(message), 14., p.bad, false);
            }
            if !state.identity {
                return;
            }
            flow.gap(14.);
            if state.outcome == Some(Ok(())) {
                frame.words(
                    flow,
                    frame.tr("The identity was reset. Close this window and open Peersus again."),
                    15.,
                    p.text,
                    false,
                );
            } else if state.sure {
                frame.words(flow,frame.tr("This deletes the identity kept by the system and sets the pairings aside. Devices must be paired again. It cannot be undone."),14.,p.muted,false);
                flow.gap(12.);
                frame.recovery_button(
                    flow,
                    "Yes, delete the previous identity and generate a new one",
                    Act::Reset,
                    !state.busy,
                );
            } else {
                frame.recovery_button(flow, "Generate a new identity", Act::Confirm, !state.busy);
            }
        };
        let mut measured = Flow {
            x: 0.,
            w: (page.w - 2. * margin).max(0.),
            y: 0.,
            draw: false,
        };
        rows(self, &mut measured);
        self.scrolled_by(
            document,
            (margin, ((page.h - measured.y) / 2.).max(14.)),
            scroll,
            Action::PageScroll,
            rows,
        );
        state.scrolled(scroll.offset());
    }
    fn recovery_button(&mut self, flow: &mut Flow, key: &str, act: Act, enabled: bool) {
        let text = self.tr(key);
        let wrapped =
            self.faces
                .bold
                .wrap(text, 15. * self.scene.text_scale, (flow.w - 36.).max(1.));
        let p = self.palette;
        let label = self
            .label(&wrapped, 15., if enabled { p.text } else { p.muted }, true)
            .align(Align::Center);
        let height = label.measure_in(self.scene).height;
        let rect = flow.take((height + 22.).max(48.));
        if !flow.draw {
            return;
        }
        let a = Action::Chrome(act);
        let fill = if enabled && self.scene.feedback.hovered == Some(a) {
            p.raised
        } else {
            p.surface
        };
        self.scene.describe(
            Description::new(Role::Button, rect).target(a).name(text),
            |scene| {
                scene.quad(rect, 12., ink(fill));
                icons::ring(
                    scene,
                    rect,
                    12.,
                    if act == Act::Restart {
                        p.receive
                    } else {
                        p.send
                    },
                );
                label.paint(scene, rect.inset(12., (rect.h - height) / 2.));
                if enabled {
                    scene.control(rect, a);
                }
            },
        );
    }
}
