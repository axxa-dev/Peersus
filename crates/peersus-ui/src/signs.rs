//! The application's own pictures: every sign it shows, drawn for it.
//!
//! They are cut the way its mark is (`assets/icon/peersus-mark.svg`): ends cut straight, a frame with two corners off, the lids of
//! an eye. In most of them lies a seal, the part that lives: it is what is sent, what comes to rest, what two devices have between
//! them. A sign is at rest until somebody comes to it. Then it opens, once, and where one is it stands open.
//!
//! Here is only what is drawn; `native::icons` draws it. A sign has no colour of its own: the theme gives them.

use std::fmt::Write as _;

/// What a layer is drawn with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ink {
    /// What holds the sign together, in the colour of the words beside it.
    Line,
    /// A body, faintly, in the accent.
    Tone,
    /// The part that lives, in the accent.
    Seal,
    /// A second one, lighter.
    Soft,
    /// A detail on the seal.
    Mark,
}

/// A form on a field of 24 by 24.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Form {
    /// As SVG writes a path.
    Path(&'static str),
    /// Its middle and its radius.
    Circle(f32, f32, f32),
}

/// One layer of a sign, and what becomes of it when the sign opens.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Layer {
    pub ink: Ink,
    form: Form,
    /// How wide the line along the form is; nothing for one that is filled.
    wide: Option<f32>,
    /// How far it goes.
    goes: (f32, f32),
    /// By how many degrees it turns, and around what.
    turns: (f32, f32, f32),
    /// How large it is at rest, across and down, and where it stays in place while it grows.
    from: ((f32, f32), (f32, f32)),
    /// How much of it is seen at rest, and in the end.
    seen: (f32, f32),
}

/// The width of a line.
const WIDE: f32 = 1.8;

const fn layer(ink: Ink, form: Form, wide: Option<f32>) -> Layer {
    Layer {
        ink,
        form,
        wide,
        goes: (0., 0.),
        turns: (0., 0., 0.),
        from: ((1., 1.), (0., 0.)),
        seen: (1., 1.),
    }
}
const fn line(ink: Ink, path: &'static str) -> Layer {
    layer(ink, Form::Path(path), Some(WIDE))
}
const fn cut(ink: Ink, path: &'static str) -> Layer {
    layer(ink, Form::Path(path), None)
}
const fn ring(ink: Ink, x: f32, y: f32, radius: f32) -> Layer {
    layer(ink, Form::Circle(x, y, radius), Some(WIDE))
}
const fn dot(ink: Ink, x: f32, y: f32, radius: f32) -> Layer {
    layer(ink, Form::Circle(x, y, radius), None)
}

impl Layer {
    const fn wide(mut self, wide: f32) -> Self {
        self.wide = Some(wide);
        self
    }
    const fn goes(mut self, x: f32, y: f32) -> Self {
        self.goes = (x, y);
        self
    }
    const fn turns(mut self, degrees: f32, x: f32, y: f32) -> Self {
        self.turns = (degrees, x, y);
        self
    }
    const fn from(mut self, size: (f32, f32), stays: (f32, f32)) -> Self {
        self.from = (size, stays);
        self
    }
    const fn seen(mut self, at_rest: f32, open: f32) -> Self {
        self.seen = (at_rest, open);
        self
    }

    /// Whether opening makes another drawing of it, and does not only show more or less of it.
    pub fn moves(&self) -> bool {
        self.goes != (0., 0.) || self.turns.0 != 0. || self.from.0 != (1., 1.)
    }

    /// How much of it is seen, the sign being `open` so far.
    pub fn shown(&self, open: f32) -> f32 {
        self.seen.0 + (self.seen.1 - self.seen.0) * open.clamp(0., 1.)
    }

    /// The layer as a drawing, the sign being `open` so far: nothing at rest, one in the end, and a little more on the way there.
    pub fn svg(&self, open: f32) -> String {
        let mut svg = String::from(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g transform=""#,
        );
        let (x, y) = (self.goes.0 * open, self.goes.1 * open);
        let (degrees, about_x, about_y) = self.turns;
        let ((across, down), (stays_x, stays_y)) = self.from;
        let (across, down) = (across + (1. - across) * open, down + (1. - down) * open);
        // Writing to a string cannot fail.
        let _ = write!(
            svg,
            "translate({x} {y}) rotate({} {about_x} {about_y}) translate({stays_x} {stays_y}) scale({across} {down}) translate({} {})",
            degrees * open,
            -stays_x,
            -stays_y
        );
        svg.push_str("\"><");
        let _ = match self.form {
            Form::Path(path) => write!(svg, r#"path d="{path}""#),
            Form::Circle(x, y, radius) => write!(svg, r#"circle cx="{x}" cy="{y}" r="{radius}""#),
        };
        let _ = match self.wide {
            Some(wide) => write!(
                svg,
                r#" fill="none" stroke="black" stroke-width="{wide}" stroke-miterlimit="8""#
            ),
            None => write!(svg, r#" fill="black" fill-rule="evenodd""#),
        };
        svg.push_str("/></g></svg>");
        svg
    }
}

/// A sign, its layers from the lowest up.
#[derive(Debug)]
pub struct Sign {
    pub name: &'static str,
    pub layers: &'static [Layer],
}

const fn sign(name: &'static str, layers: &'static [Layer]) -> Sign {
    Sign { name, layers }
}

/// The place of the sign `name` in [`ALL`].
pub fn named(name: &str) -> Option<usize> {
    ALL.iter().position(|sign| sign.name == name)
}

/// The lower lid.
const BOWL: &str = "M2 13Q12 29.4 22 13Q12 23.6 2 13Z";
/// Two of its corners are cut, as the ends of the mark are.
const FRAME: &str = "M3 5H17.6L21 8.4V19H6.4L3 15.6Z";

use Ink::{Line, Mark, Seal, Soft, Tone};

/// Every sign, by the name it is asked for. The names are kept: an extension says them.
pub static ALL: &[Sign] = &[
    // The places of the window.
    // It leaves the lower lid.
    sign("send", &[cut(Line, BOWL), cut(Seal, "M12 5.4L17.4 11.8H13.7V15.8L10.3 17.4V11.8H6.6Z").goes(0., -3.6)]),
    // It comes to rest in it.
    sign("receive", &[cut(Line, BOWL), cut(Seal, "M12 13.6L6.6 7.2H10.3V3.2L13.7 1.6V7.2H17.4Z").goes(0., 3.4)]),
    // Two devices, and what they have between them opens as an eye.
    sign("peers", &[cut(Seal, "M12 6.95A6.2 6.2 0 0 1 12 17.05A6.2 6.2 0 0 1 12 6.95Z").from((0.36, 0.9), (12., 12.)), ring(Line, 8.4, 12., 6.2), ring(Line, 15.6, 12., 6.2), dot(Mark, 12., 12., 1.4).seen(0., 1.)]),
    // What goes and what comes pass each other.
    sign("transfers", &[cut(Seal, "M2.4 7H12V3.2L18.4 8L12 12.8V9H4Z").goes(3., 0.), cut(Line, "M21.6 17H12V20.8L5.6 16L12 11.2V15H20Z").goes(-3., 0.)]),
    // The hands go back a quarter.
    sign("history", &[line(Line, "M5.2 6.8A8.6 8.6 0 1 1 3.4 12"), cut(Line, "M3 3.4V9.4H9Z"), line(Seal, "M12 7V12.4L15.8 14.6").turns(-90., 12., 12.4)]),
    // A part that fits goes in.
    sign("plugins", &[cut(Tone, "M4 5H10.6V13.4H19V20H7.4L4 16.6Z"), line(Line, "M10.6 5H4V16.6L7.4 20H19V13.4"), cut(Seal, "M14 2H18.6L21.8 5.2V9.8H14Z").goes(-2.5, 2.7)]),
    // Two sliders change places.
    sign("settings", &[line(Line, "M2.6 7.4H21.4M2.6 16.6H21.4"), dot(Seal, 7.4, 7.4, 3.1).goes(8., 0.), dot(Seal, 16.6, 16.6, 3.1).goes(-8., 0.)]),
    // The sections of Settings.
    // An eye. It opens.
    sign("overview", &[cut(Line, "M1.6 12Q12 -1.6 22.4 12Q12 3.6 1.6 12Z").from((1., 0.58), (12., 12.)), cut(Line, "M1.6 12Q12 25.6 22.4 12Q12 20.4 1.6 12Z").from((1., 0.58), (12., 12.)), dot(Seal, 12., 12., 3.4).from((0.68, 0.68), (12., 12.)), dot(Mark, 13.1, 10.9, 1.1).seen(0., 1.)]),
    // A telephone comes up in front of a screen.
    sign("device", &[line(Line, "M11.4 15H3V4H14.6L18 7.4V7.6"), line(Line, "M5.6 19.2H11.4"), cut(Seal, "M14 10.6H19.2L21.6 13V21.8H16.4L14 19.4ZM16.6 18.2V19.6H19V18.2Z").goes(0., -3.)]),
    // Dark and light change sides.
    sign("appearance", &[cut(Seal, "M12 3.6A8.4 8.4 0 0 1 12 20.4Z").turns(180., 12., 12.), ring(Line, 12., 12., 8.4)]),
    // Three colours draw apart.
    sign("themes", &[ring(Line, 12., 8.2, 4.).goes(0., -1.8), dot(Seal, 7.8, 15.2, 4.5).goes(-1.5, 0.9), dot(Soft, 16.2, 15.2, 4.5).goes(1.5, 0.9)]),
    // Two letters, each with room of its own.
    sign("languages", &[line(Line, "M2.8 6.6H12.6M7.7 3.6V6.6M10.6 6.6C9.8 10.4 7.4 13 3.6 14.6M4.8 6.6C5.8 9.8 8 12 11.2 13.4").goes(-1.2, -1.4), line(Seal, "M11 20.2L15.8 8.8L20.6 20.2M12.6 16.6H19").goes(1.3, 1.4)]),
    // It is heard as far as the outer arc.
    sign("network", &[cut(Line, "M1.6 10.6Q12 -.8 22.4 10.6Q12 4.4 1.6 10.6Z").seen(0.3, 1.), cut(Line, "M6 15Q12 7.8 18 15Q12 11.4 6 15Z").seen(0.65, 1.), dot(Seal, 12., 19.2, 2.5).goes(0., -1.6)]),
    // A lock. The shackle lifts.
    sign("permissions", &[line(Line, "M7.6 13.4V8.8A4.4 4.4 0 0 1 16.4 8.8V13.4").goes(0., -2.5), cut(Seal, "M4.4 10.8H16.4L19.6 14V21.4H7.6L4.4 18.2ZM12 13.4A1.7 1.7 0 0 0 11.1 16.5V19H12.9V16.5A1.7 1.7 0 0 0 12 13.4Z")]),
    // The long key goes down.
    sign("keyboard", &[line(Line, "M2.6 6H18.4L21.4 9V18H5.6L2.6 15Z"), cut(Line, "M6 8.6H8V10.6H6ZM9.4 8.6H11.4V10.6H9.4ZM12.8 8.6H14.8V10.6H12.8ZM16.2 8.6H18.2V10.6H16.2Z"), cut(Seal, "M7.8 12.2H16.2V14.2H7.8Z").goes(0., 1.9)]),
    // The beat gets stronger.
    sign("diagnostics", &[line(Line, FRAME), line(Seal, "M5.6 12.6H8.6L10.4 8.4L13.4 16L15 12.6H18.4").from((1., 0.3), (12., 12.4))]),
    // The dot of the i jumps.
    sign("about", &[ring(Line, 12., 12., 9.), cut(Line, "M10.7 11H13.3V16.4L10.7 17.8Z"), dot(Seal, 12., 8., 1.7).goes(0., -1.8)]),
    // What an extension can name for its page or a part of it.
    // It presses.
    sign("pointer", &[cut(Tone, "M7 6L20.6 12.2L14.8 14.4L12.2 20.2Z").goes(-1.4, -1.4), line(Line, "M7 6L20.6 12.2L14.8 14.4L12.2 20.2Z").goes(-1.4, -1.4), cut(Seal, "M1.2 7L3.8 7.6L3.4 9.4L.8 8.6ZM7 1.2L7.6 3.8L9.4 3.4L8.6 .8ZM1.8 3L3 1.8L4.8 3.6L3.6 4.8Z").seen(0., 1.)]),
    // The side gets wider.
    sign("layout", &[cut(Seal, "M3 5H10.4V19H6.4L3 15.6Z").from((0.5, 1.), (3., 12.)), line(Line, FRAME), line(Line, "M13.2 10H18M13.2 14H18")]),
    // The pin is lifted, and its place shows.
    sign("location", &[line(Line, "M12 21.8C7.8 17.2 5.2 14 5.2 10.4A6.8 6.8 0 0 1 18.8 10.4C18.8 14 16.2 17.2 12 21.8Z").goes(0., -2.4), dot(Seal, 12., 10.4, 2.7).goes(0., -2.4), cut(Line, "M6.6 21Q12 24.8 17.4 21Q12 22.6 6.6 21Z").seen(0., 1.)]),
    // Three beads: somebody writes.
    sign("chat", &[cut(Tone, "M3 4.6H17.8L21 7.8V16.4H11.4L6.6 20.6V16.4H3Z"), line(Line, "M3 4.6H17.8L21 7.8V16.4H11.4L6.6 20.6V16.4H3Z"), dot(Seal, 7.8, 11.4, 1.5).goes(0., -2.8), dot(Seal, 12., 11.4, 1.5).goes(0., -0.9), dot(Seal, 16.2, 11.4, 1.5).goes(0., -2.8)]),
    // The sound carries further.
    sign("volume", &[cut(Tone, "M3 9H7L12 4.6V19.4L7 15H3Z"), line(Line, "M3 9H7L12 4.6V19.4L7 15H3Z"), cut(Seal, "M14 8.2Q18.2 12 14 15.8Q16 12 14 8.2Z").goes(0.8, 0.).seen(0.8, 1.), cut(Seal, "M16.2 4.8Q23.4 12 16.2 19.2Q20.4 12 16.2 4.8Z").goes(1.6, 0.).seen(0.15, 1.)]),
    // The cursor wakes and goes on.
    sign("terminal", &[line(Line, FRAME), line(Line, "M6 9L9.4 12L6 15").goes(1., 0.), cut(Seal, "M11 13.8H15.8V16H11Z").goes(2.4, 0.).seen(0.6, 1.)]),
    // The halves part.
    sign("split", &[line(Line, "M10.6 5H3.4V15.6L6.8 19H10.6Z").goes(-1.4, 0.), cut(Seal, "M12.6 4H17.4L21.4 8V20H12.6Z").goes(1.6, 0.)]),
    sign("play", &[cut(Seal, "M6.6 3.4L20.6 12L6.6 20.6Z")]),
    sign("pause", &[cut(Seal, "M6 4H10.2V18.2L6 20ZM13.8 5.8L18 4V20H13.8Z")]),
    sign("stop", &[cut(Seal, "M5 5H15.6L19 8.4V19H8.4L5 15.6Z")]),
    // It is lifted out.
    sign("microphone", &[cut(Seal, "M8.6 6.6A3.4 3.4 0 0 1 15.4 6.6V12A3.4 3.4 0 0 1 8.6 12Z").goes(0., -2.4), cut(Line, "M3.8 10Q12 25.4 20.2 10Q12 20.4 3.8 10Z"), cut(Line, "M11 17H13V22H11Z")]),
    // The lid opens.
    sign("delete", &[line(Line, "M5.6 8.8L6.8 20.6H17.2L18.4 8.8"), line(Seal, "M10 11.8V17.2M14 11.8V17.2"), line(Line, "M3.4 6.8H20.6M9 6.8V3.8H15V6.8").turns(12., 20.6, 6.8)]),
    // It flies.
    sign("message-send", &[cut(Tone, "M3 11.8L20.2 4.6L14.8 20.8L10.8 14Z").goes(1.5, -1.5), line(Line, "M3 11.8L20.2 4.6L14.8 20.8L10.8 14Z").goes(1.5, -1.5), cut(Seal, "M10.8 14L20.2 4.6L14.8 20.8Z").goes(1.5, -1.5)]),
    // It is drawn out.
    sign("attachment", &[line(Line, "M19 11.8L10.8 20A4.95 4.95 0 0 1 3.8 13L12 4.8A3.3 3.3 0 0 1 16.7 9.5L8.8 17.4A1.65 1.65 0 0 1 6.4 15L13.6 7.8").goes(1.7, -1.7)]),
    // It goes in.
    sign("pin", &[cut(Seal, "M7.4 1.8H16.6V3.8L15.2 4.8V8.8L18.4 12.2V14H5.6V12.2L8.8 8.8V4.8L7.4 3.8Z").goes(0., 2.8), cut(Line, "M11 12H13V20.6L12 22.4L11 20.6Z")]),
    // Controls.
    // The page closes up to the side.
    sign("collapse", &[line(Line, FRAME), line(Line, "M8.4 5V19"), cut(Seal, "M18.4 7.8L17.8 12L18.4 16.2L12.8 12Z").goes(-2.6, 0.)]),
    // The page opens from the side.
    sign("expand", &[line(Line, FRAME), line(Line, "M8.4 5V19"), cut(Seal, "M11 7.8L11.6 12L11 16.2L16.6 12Z").goes(2.4, 0.)]),
    sign("back", &[line(Line, "M12.4 4.6L5 12L12.4 19.4M5.2 12H21.4").goes(-2.4, 0.)]),
    // It turns once.
    sign("add", &[line(Line, "M12 3.6V20.4M3.6 12H20.4").turns(90., 12., 12.)]),
    sign("chevron-up", &[line(Line, "M4.2 16.6L12 9L19.8 16.6").wide(2.3).goes(0., -2.4)]),
    sign("chevron-down", &[line(Line, "M4.2 7.4L12 15L19.8 7.4").wide(2.3).goes(0., 2.4)]),
    // Light falls into the lens.
    sign("search", &[cut(Seal, "M7 11.6Q11 5.4 15 11.6Q11 9 7 11.6Z").goes(-1., -1.).from((0.4, 0.4), (11., 10.4)), ring(Line, 11., 11., 6.8).goes(-1., -1.), line(Line, "M15.8 15.8L21.4 21.4").goes(-1., -1.)]),
    // It takes one away.
    sign("backspace", &[line(Line, "M8.4 5.4H18L21 8.4V18.6H8.4L2.8 12Z"), line(Seal, "M12.2 9.4L17.4 14.6M17.4 9.4L12.2 14.6").goes(-2.4, 0.)]),
    // It swings, and the clapper stays behind.
    sign("bell", &[line(Line, "M4.6 17C6.4 15 6.4 13 6.4 10.4A5.6 5.6 0 0 1 17.6 10.4C17.6 13 17.6 15 19.4 17Z").turns(11., 12., 3.), cut(Line, "M11 2H13V5H11Z").turns(11., 12., 3.), cut(Seal, "M9 18.8H15Q14.4 22 12 22Q9.6 22 9 18.8Z").goes(-2.6, 0.)]),
    // The buttons of the window. They lie on a small disc, so their lines are wide.
    // Its three buttons light up.
    sign("window", &[line(Line, FRAME), line(Line, "M3 9.6H21"), cut(Seal, "M6 13H8.4V15.4H6ZM10.8 13H13.2V15.4H10.8ZM15.6 13H18V15.4H15.6Z").seen(0.45, 1.)]),
    sign("minimise", &[line(Line, "M2.7 12H21.3").wide(3.2).goes(0., 3.4)]),
    sign("maximise", &[line(Line, "M4.3 4.3H19.7V19.7H4.3Z").wide(3.2).from((0.82, 0.82), (12., 12.))]),
    sign("restore", &[line(Line, "M7.7 3.4H20.6V16.3").wide(3.2).goes(1.2, -1.2), line(Line, "M3.4 7.7H16.3V20.6H3.4Z").wide(3.2).goes(-1., 1.)]),
    sign("close", &[line(Line, "M4.2 4.2L19.8 19.8M19.8 4.2L4.2 19.8").wide(3.2).turns(90., 12., 12.)]),
    // How far a message got. They are read at the size of a letter.
    // The hands go on a quarter.
    sign("waiting", &[ring(Line, 12., 12., 8.6).wide(2.1), line(Seal, "M12 6.8V12.4L15.8 14.6").wide(2.1).turns(90., 12., 12.4)]),
    sign("sent", &[line(Line, "M3.4 12.4L9.4 18.2L20.6 6.2").wide(2.3)]),
    sign("seen", &[line(Line, "M1.2 12.6L6.6 17.8L15.8 7.2").wide(2.3), line(Seal, "M10.6 15.4L13 17.8L22.6 7").wide(2.3)]),
    sign("failed", &[ring(Line, 12., 12., 8.8).wide(2.1), cut(Seal, "M10.6 6.4H13.4L12.9 13.6H11.1Z"), dot(Seal, 12., 16.6, 1.5)]),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_name_is_one_sign_and_no_two_signs_are_the_same_drawing() {
        let names: HashSet<_> = ALL.iter().map(|sign| sign.name).collect();
        assert_eq!(names.len(), ALL.len());
        for (at, a) in ALL.iter().enumerate() {
            assert_eq!(named(a.name), Some(at));
            for b in &ALL[at + 1..] {
                assert_ne!(a.layers, b.layers, "{} and {}", a.name, b.name);
            }
        }
        assert_eq!(named("no such sign"), None);
    }

    /// The window shows a place by a line in the colour of the words and a part in the accent: a sign without either would be lost
    /// among the others, or would not say where one is.
    #[test]
    fn every_place_has_a_line_and_a_part_in_the_accent_and_something_happens_when_it_opens() {
        use crate::view::SettingsTab;
        let places = [
            "send",
            "receive",
            "peers",
            "transfers",
            "history",
            "plugins",
            "settings",
        ];
        let tabs = SettingsTab::ALL.into_iter().map(crate::glyph::name_of_tab);
        for name in places.into_iter().chain(tabs) {
            let layers = ALL[named(name).expect(name)].layers;
            for ink in [Ink::Line, Ink::Seal] {
                assert!(
                    layers.iter().any(|layer| layer.ink == ink),
                    "{name}: {ink:?}"
                );
            }
            assert!(
                layers
                    .iter()
                    .any(|layer| layer.moves() || layer.shown(0.) != layer.shown(1.)),
                "{name}: open is the same as at rest"
            );
        }
    }

    #[test]
    fn a_layer_starts_as_it_is_at_rest_and_ends_where_it_is_said_to() {
        let layer = dot(Ink::Seal, 5., 6., 2.)
            .goes(3., -1.)
            .turns(90., 12., 12.)
            .from((0.5, 1.), (5., 6.))
            .seen(0.2, 1.);
        assert!(layer.moves());
        assert!(layer.svg(0.).contains(
            "translate(0 -0) rotate(0 12 12) translate(5 6) scale(0.5 1) translate(-5 -6)"
        ));
        assert!(layer.svg(1.).contains(
            "translate(3 -1) rotate(90 12 12) translate(5 6) scale(1 1) translate(-5 -6)"
        ));
        assert_eq!(
            (layer.shown(0.), layer.shown(1.), layer.shown(1.2)),
            (0.2, 1., 1.)
        );
        assert!(!line(Ink::Line, FRAME).seen(0., 1.).moves());
    }
}
