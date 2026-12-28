//! Things one under another in a page that scrolls: the words, the buttons and the cards every page is made of. A page says what
//! it holds once; it is read twice, first for how tall it is and then to be drawn.
use super::{
    Action,
    shell::{Frame, NOTICE_SHADOW, Rgb, ink, mixed},
};
use crate::native::scrollbar::Viewport;
use std::time::Duration;
use xen::{Align, Description, Element, Rect, Role};
use xen_kit::{GlideState, OverflowLine};

/// A Peersus caption with an ellipsized resting label or continuous motion.
pub(super) struct Overflow<'a> {
    pub text: &'a str,
    pub size: f32,
    pub colour: Rgb,
    pub bold: bool,
    pub automatic: bool,
    pub reduced: bool,
}

impl Overflow<'_> {
    pub(super) fn paint(
        self,
        frame: &mut Frame<'_>,
        rect: Rect,
        id: Action,
        state: &mut GlideState,
    ) {
        let mut theme = frame.kit();
        theme.text = ink(self.colour);
        theme.text_size = self.size;
        if self.bold {
            theme.regular = theme.strong.take();
        }
        let line = OverflowLine::new(id, state, self.text, glide(self.automatic), 24., &theme)
            .automatic(self.automatic)
            .reduced_motion(self.reduced);
        if self.automatic {
            line.paint(frame.scene, rect);
        } else {
            let face = if self.bold {
                &frame.faces.bold
            } else {
                &frame.faces.regular
            };
            let short = face.clamp(self.text, self.size * frame.scene.text_scale, rect.w, 1);
            line.resting(theme.label(&short, theme.text))
                .paint(frame.scene, rect);
        }
    }
}

/// Only the fitted document offset informs the phone header, never a nested wheel delta.
#[derive(Clone, Copy, Default)]
pub(super) struct PageRange {
    pub offset: f32,
}

impl From<&Viewport> for PageRange {
    fn from(list: &Viewport) -> Self {
        Self {
            offset: list.offset(),
        }
    }
}

/// A page's clip stays put. Clearance for the floating window bar belongs to
/// the document, so rows can scroll past the pieces and through their gaps.
#[derive(Clone, Copy)]
pub(super) struct PageArea {
    pub(super) viewport: Rect,
    pub(super) top: f32,
    pub(super) bottom: f32,
    pub(super) pinned: bool,
}

impl From<Rect> for PageArea {
    fn from(viewport: Rect) -> Self {
        Self {
            viewport,
            top: 0.,
            bottom: 0.,
            pinned: false,
        }
    }
}

impl PageArea {
    pub(super) fn pinned(viewport: Rect) -> Self {
        Self {
            pinned: true,
            ..viewport.into()
        }
    }

    /// Room for fixed controls, or for content that fills the page without scrolling.
    pub(super) fn clear(self) -> Rect {
        self.viewport
            .band(self.top, (self.viewport.h - self.top - self.bottom).max(0.))
    }
}

/// Where the next thing goes. With `draw` off nothing is painted and nothing can be pressed: only the height is found.
pub(super) struct Flow {
    pub(super) x: f32,
    pub(super) w: f32,
    pub(super) y: f32,
    pub(super) draw: bool,
}

impl Flow {
    pub(super) fn gap(&mut self, by: f32) {
        self.y += by;
    }

    /// The next `height` of the column.
    pub(super) fn take(&mut self, height: f32) -> Rect {
        let rect = Rect::new(self.x, self.y, self.w, height);
        self.y += height;
        rect
    }
}

/// The height of a small button and of the row it stands in.
pub(super) const BUTTON: f32 = 30.;
const CARD_PADDING: f32 = 16.;
pub(super) const WHEEL_STEP: f32 = 48.;

/// Timing shared by standalone lines and captions inside existing controls.
pub(super) fn glide(automatic: bool) -> xen_kit::Glide {
    xen_kit::Glide {
        delay: Duration::from_millis(if automatic { 1600 } else { 450 }),
        dwell: Duration::from_millis(1600),
        speed: 32.,
        interval: Duration::from_millis(16),
        ease: |t| t * t * (3. - 2. * t),
    }
}

impl Frame<'_> {
    /// Freya's desktop line-wheel modifier; precise deltas are already pixels.
    pub(super) fn wheel_step(&self) -> f32 {
        if self.form == crate::view::Form::Wide {
            53.
        } else {
            WHEEL_STEP
        }
    }

    /// Xen controls and editors read the same colours and typefaces as the pages around them.
    pub(crate) fn kit(&self) -> xen_kit::Theme {
        let p = self.palette;
        xen_kit::Theme {
            background: ink(p.background),
            surface: ink(p.surface),
            border: ink(p.border),
            control: ink(p.raised),
            hover: ink(mixed(p.text, p.raised, 18.)),
            pressed: ink(mixed(p.text, p.raised, 35.)),
            text: ink(p.text),
            muted: ink(p.muted),
            accent: ink(p.send),
            on_accent: ink(crate::glyph::ink_on(p.send)),
            accent_hover: ink(mixed(p.send, p.text, 225.)),
            accent_pressed: ink(mixed(p.send, p.background, 200.)),
            selected: ink(mixed(p.send, p.surface, 50.)),
            on_selected: ink(p.text),
            selection: ink(mixed(p.send, p.raised, 90.)),
            focus: ink(p.send),
            disabled: ink(p.border),
            radius: 10.,
            stroke: 1.,
            text_size: 15.,
            regular: Some(self.faces.regular.clone()),
            strong: Some(self.faces.bold.clone()),
        }
    }

    /// Filled desktop buttons use the theme's contrasting button pair. The
    /// chosen accent is reserved for switches and segmented selections.
    pub(super) fn button_theme(&self) -> xen_kit::Theme {
        let mut theme = self.kit();
        if self.form == crate::view::Form::Wide {
            theme.accent = ink(self.palette.button);
            theme.on_accent = ink(self.palette.button_text);
            theme.accent_hover = theme.accent;
            theme.accent_pressed = theme.accent;
            theme.radius = 8.;
        }
        theme
    }

    /// The editor owns its text, input kind and selection. Its name is always the prompt, never the value.
    pub(crate) fn field(
        &mut self,
        rect: Rect,
        action: Action,
        editor: &mut xen::Editor,
        placeholder: &str,
        active: bool,
    ) {
        if active {
            self.faces.written.set(Some((action, rect)));
        }
        let theme = self.kit();
        self.scene.cursor(rect, xen::Cursor::Text);
        xen_kit::TextField::new(action, editor, &theme)
            .placeholder(placeholder)
            .focused(active)
            .paint(self.scene, rect);
    }

    /// Only the outer document clears the bar. Nested lists keep their own padding.
    pub(super) fn scrolled(
        &mut self,
        page: PageArea,
        scroll: &mut Viewport,
        action: Action,
        content: impl FnMut(&mut Frame<'_>, &mut Flow),
    ) {
        let edges = (
            self.form.page_side_margin(),
            self.form.page_vertical_padding(),
        );
        self.scrolled_by(page, edges, scroll, action, content);
    }

    /// A scrolling column with its own wheel and touch target. Measurement touches no controls.
    pub(super) fn scrolled_by(
        &mut self,
        area: impl Into<PageArea>,
        (margin, padding): (f32, f32),
        scroll: &mut Viewport,
        action: Action,
        mut content: impl FnMut(&mut Frame<'_>, &mut Flow),
    ) {
        let area = area.into();
        let PageArea {
            viewport: view,
            top,
            pinned,
            bottom,
        } = area;
        let width = (view.w - 2. * margin).max(0.);
        let mut measured = Flow {
            x: view.x + margin,
            w: width,
            y: padding + top,
            draw: false,
        };
        content(self, &mut measured);
        let height = measured.y + padding + bottom;
        if !pinned {
            self.watch_scroll(view, action);
        }
        scroll.fit(view.h, height, self.wheel_step());
        scroll.follow(area.clear());
        let before = self.faces.written.take();
        self.scroll_content(view, scroll, height, action, |frame, body| {
            content(
                frame,
                &mut Flow {
                    x: body.x + margin,
                    w: width,
                    y: body.y + padding + top,
                    draw: true,
                },
            );
        });
        self.keep_written(scroll, area.clear(), before);
        self.scrollbar(
            PageArea {
                pinned,
                ..view.into()
            },
            scroll,
            action,
        );
    }

    /// A stack floats over the page. Its sides never cut off a shadow; its ends clip
    /// only when the stack actually scrolls. Its input still stops at the viewport.
    pub(super) fn floating_stack(
        &mut self,
        view: Rect,
        scroll: &mut Viewport,
        action: Action,
        mut content: impl FnMut(&mut Frame<'_>, &mut Flow),
    ) {
        let mut flow = Flow {
            x: view.x,
            w: view.w,
            y: 0.,
            draw: false,
        };
        content(self, &mut flow);
        let height = flow.y;
        if !scroll.fit(view.h, height, self.wheel_step()) {
            return;
        }
        self.watch_scroll(view, action);
        self.scene.on_scroll(view, action);
        flow.y = view.y - scroll.offset();
        flow.draw = true;
        if scroll.limit() > 0. {
            let clip = Rect::new(self.bounds.x, view.y, self.bounds.w, view.h);
            self.clipped(clip, |frame| content(frame, &mut flow));
            self.scrollbar(view, scroll, action);
        } else {
            content(self, &mut flow);
        }
    }

    pub(super) fn scroll_content(
        &mut self,
        view: Rect,
        scroll: &mut Viewport,
        height: f32,
        action: Action,
        mut content: impl FnMut(&mut Frame<'_>, Rect),
    ) {
        let step = self.wheel_step();
        let Self {
            scene,
            palette,
            language,
            form,
            reduced,
            bounds,
            faces,
            pictures,
        } = self;
        scroll.content(scene, view, height, step, action, |scene, body| {
            content(
                &mut Frame {
                    scene,
                    palette: *palette,
                    language: *language,
                    form: *form,
                    reduced: *reduced,
                    bounds: *bounds,
                    faces,
                    pictures,
                },
                body,
            );
        });
    }

    /// Words in the column, on as many lines as they need.
    pub(super) fn words(
        &mut self,
        flow: &mut Flow,
        text: &str,
        size: f32,
        colour: Rgb,
        bold: bool,
    ) {
        let faces = self.faces;
        let face = if bold { &faces.bold } else { &faces.regular };
        let wrapped = face.wrap(text, size * self.scene.text_scale, flow.w);
        let label = face.label(&wrapped, size, ink(colour));
        let height = label.measure_at_height(self.scene, f32::INFINITY).height;
        let rect = flow.take(self.label_height(size, height));
        if flow.draw {
            label.paint(self.scene, rect);
        }
    }

    /// The small word above a part of a page.
    pub(super) fn section(&mut self, flow: &mut Flow, english: &str) {
        self.section_aligned(flow, english, Align::Start);
    }

    pub(super) fn section_aligned(&mut self, flow: &mut Flow, english: &str, align: Align) {
        let (text, colour) = (self.tr(english), self.palette.muted);
        let face = &self.faces.mono;
        let wrapped = face.wrap(text, 12. * self.scene.text_scale, flow.w);
        let label = face.label(&wrapped, 12., ink(colour)).align(align);
        let height = label.measure_at_height(self.scene, f32::INFINITY).height;
        let rect = flow.take(self.label_height(12., height));
        if flow.draw {
            label.paint(self.scene, rect);
        }
    }

    /// A card around what `content` puts in it.
    pub(super) fn card(&mut self, flow: &mut Flow, content: impl FnMut(&mut Frame<'_>, &mut Flow)) {
        self.padded_card(flow, CARD_PADDING, content);
    }

    pub(super) fn padded_card(
        &mut self,
        flow: &mut Flow,
        padding: f32,
        content: impl FnMut(&mut Frame<'_>, &mut Flow),
    ) {
        self.draw_card(flow, padding, None, None, content);
    }

    /// A card that is itself the control for `press` (the action and the name a screen reader says for it). Targets its
    /// content registers lie over it and keep their own presses.
    pub(super) fn pressable_card(
        &mut self,
        flow: &mut Flow,
        press: Option<(Action, &str)>,
        content: impl FnMut(&mut Frame<'_>, &mut Flow),
    ) {
        self.draw_card(flow, CARD_PADDING, None, press, content);
    }

    pub(super) fn notice_card(
        &mut self,
        flow: &mut Flow,
        content: impl FnMut(&mut Frame<'_>, &mut Flow),
    ) {
        self.draw_card(flow, CARD_PADDING, Some(NOTICE_SHADOW), None, content);
    }

    fn draw_card(
        &mut self,
        flow: &mut Flow,
        padding: f32,
        shadow: Option<xen::Shadow>,
        press: Option<(Action, &str)>,
        mut content: impl FnMut(&mut Frame<'_>, &mut Flow),
    ) {
        let (x, w) = (flow.x + padding, (flow.w - 2. * padding).max(0.));
        let top = flow.y;
        let mut measured = Flow {
            x,
            w,
            y: top + padding,
            draw: false,
        };
        content(self, &mut measured);
        let rect = flow.take(measured.y + padding - top);
        // A card the window does not show now is not drawn at all.
        if !flow.draw || self.scene.visible(rect).h <= 0. {
            return;
        }
        if let Some(shadow) = shadow {
            self.scene.shadow(rect, 12., shadow);
        }
        self.scene.quad(rect, 12., ink(self.palette.border));
        let fill = self.pressable_fill(rect, press);
        self.scene.quad(rect.inset(1., 1.), 11., ink(fill));
        content(
            self,
            &mut Flow {
                x,
                w,
                y: top + padding,
                draw: true,
            },
        );
    }

    /// Makes `rect` the control for `press` (an action and its name for a screen reader) and says which surface it has:
    /// raised under the pointer or the keyboard focus. Without a press it is a plain surface and nothing is registered.
    pub(super) fn pressable_fill(&mut self, rect: Rect, press: Option<(Action, &str)>) -> Rgb {
        let Some((action, name)) = press else {
            return self.palette.surface;
        };
        let description = Description::new(Role::Button, rect)
            .target(action)
            .name(name);
        self.scene
            .describe(description, |scene| scene.control(rect, action));
        let feedback = &self.scene.feedback;
        if feedback.hovered == Some(action) || feedback.focused == Some(action) {
            self.palette.raised
        } else {
            self.palette.surface
        }
    }

    /// What stands for a device: the picture it chose when it is here, the first letter of its name until then.
    pub(super) fn avatar(
        &mut self,
        circle: Rect,
        picture: Option<peersus_core::profile::Digest>,
        name: &str,
    ) {
        let side = (circle.w * self.scene.system_scale * self.scene.ui_scale).round() as u32;
        if let Some(picture) = self.pictures.circle(picture, side) {
            return (&picture).paint(self.scene, circle);
        }
        let palette = self.palette;
        self.scene.quad(circle, circle.w / 2., ink(palette.send));
        let mut letters = [0; 4];
        let letter = crate::view::Sidebar::initial(name).encode_utf8(&mut letters);
        self.line(
            circle,
            letter,
            circle.w * 0.44,
            palette.background,
            true,
            Align::Center,
        );
    }

    /// How wide a small button with these words is.
    pub(super) fn button_width(&self, text: &str) -> f32 {
        self.width(text, 14., false) + 26.
    }

    /// A small button with its words, where `rect` says. One that is not `enabled` is shown and cannot be pressed.
    pub(super) fn button(&mut self, rect: Rect, text: &str, action: Action, enabled: bool) {
        let palette = self.palette;
        let hovered = enabled && self.scene.feedback.hovered == Some(action);
        let fill = if hovered {
            palette.surface
        } else {
            palette.raised
        };
        let colour = if enabled { palette.text } else { palette.muted };
        let faces = self.faces;
        let natural = self
            .label(text, 14., (0, 0, 0), false)
            .measure_at_height(self.scene, f32::INFINITY)
            .height;
        let height = self.label_height(14., natural);
        let description = Description::new(Role::Button, rect)
            .target(action)
            .name(text);
        let paint = |scene: &mut xen::Scene<Action>| {
            scene.quad(rect, 8., ink(palette.border));
            scene.quad(rect.inset(1., 1.), 7., ink(fill));
            let label = faces
                .regular
                .label(text, 14., ink(colour))
                .align(Align::Center)
                .shrink_to_fit(10.);
            // Words wider than the button, as in another language on a narrow phone, are made smaller, never cut.
            let room = rect.inset(8., 0.);
            let place = Rect::new(room.x, rect.y + (rect.h - height) / 2., room.w, height);
            label.paint(scene, place);
            if enabled {
                scene.cursor(rect, xen::Cursor::Pointer);
                scene.control(rect, action);
            }
        };
        if enabled {
            self.scene.describe(description, paint);
        } else {
            self.scene
                .inert(rect, |scene| scene.describe(description, paint));
        }
    }

    /// A small button alone on its row, as wide as its words.
    pub(super) fn button_row(
        &mut self,
        flow: &mut Flow,
        english: &str,
        action: Action,
        enabled: bool,
    ) {
        let text = self.tr(english);
        let width = self.button_width(text).min(flow.w);
        let row = flow.take(BUTTON);
        if flow.draw {
            self.button(Rect::new(row.x, row.y, width, row.h), text, action, enabled);
        }
    }

    /// The wide button of a page: a dot of `accent` and the words, in the middle of the whole column.
    pub(super) fn solid(&mut self, flow: &mut Flow, english: &str, accent: Rgb, action: Action) {
        const DOT: f32 = 20.;
        const BETWEEN: f32 = 12.;
        let rect = flow.take(48.);
        if !flow.draw {
            return;
        }
        let palette = self.palette;
        let text = self.tr(english);
        let fill = if self.scene.feedback.hovered == Some(action) {
            palette.raised
        } else {
            palette.surface
        };
        let words = self.width(text, 17., true);
        let natural = self
            .label(text, 17., (0, 0, 0), true)
            .measure_at_height(self.scene, f32::INFINITY)
            .height;
        let height = self.label_height(17., natural);
        let show_label = self.form != crate::view::Form::Wide || rect.w >= DOT + BETWEEN + words;
        let words = if show_label { words } else { 0. };
        let start = rect.x + (rect.w - DOT - if show_label { BETWEEN + words } else { 0. }) / 2.;
        let faces = self.faces;
        self.scene.describe(
            Description::new(Role::Button, rect)
                .target(action)
                .name(text),
            |scene| {
                scene.quad(rect, 12., ink(palette.border));
                scene.quad(rect.inset(1., 1.), 11., ink(fill));
                scene.quad(
                    Rect::new(start, rect.y + (rect.h - DOT) / 2., DOT, DOT),
                    DOT / 2.,
                    ink(accent),
                );
                if show_label {
                    let label = faces.bold.label(text, 17., ink(palette.text));
                    label.paint(
                        scene,
                        Rect::new(
                            start + DOT + BETWEEN,
                            rect.y + (rect.h - height) / 2.,
                            words + 2.,
                            height,
                        ),
                    );
                }
                scene.cursor(rect, xen::Cursor::Pointer);
                scene.control(rect, action);
            },
        );
        if !show_label {
            self.tip(action, rect, text);
        }
    }
}
