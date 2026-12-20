//! The application's pictures (`crate::glyph`) as shapes of the engine: each SVG file is read once, and drawn in the colours the
//! same rules give it everywhere. A file has no colour of its own; a picture of several inks is several files, one above the other.
use super::shell::ink;
use crate::glyph;
use std::{cell::RefCell, collections::HashMap};
use xen::{Rect, Scene, Shape};

type Rgb = (u8, u8, u8);

/// The shape of one embedded file, read the first time it is asked for. A file that cannot be read draws nothing.
fn shape(svg: &'static [u8]) -> Option<Shape> {
    thread_local! {
        static READ: RefCell<HashMap<usize, Option<Shape>>> = RefCell::default();
    }
    READ.with_borrow_mut(|read| {
        read.entry(svg.as_ptr() as usize)
            .or_insert_with(|| xen_vector::shape(svg).ok())
            .clone()
    })
}

/// One picture in one colour: its line alone.
pub(super) fn plain<A: Copy>(scene: &mut Scene<A>, rect: Rect, name: &str, colour: Rgb) {
    if let Some(shape) = shape(glyph::by_name(name)) {
        scene.shape(rect, &shape, ink(colour));
    }
}

/// A picture on a ground of `page`: its main shape in `fill`, the second shape in the softer tone of it, the strokes inside the
/// shapes in what can be read on `fill`, and its line in `line` or, where that would be lost on the page, in what can be read there.
pub(super) fn on<A: Copy>(
    scene: &mut Scene<A>,
    rect: Rect,
    name: &str,
    fill: Rgb,
    line: Rgb,
    page: Rgb,
) {
    let line = glyph::line_on_page(line, page);
    layers(
        scene,
        rect,
        name,
        [
            fill,
            glyph::soft_of(fill),
            glyph::detail_on(line, fill),
            line,
        ],
    );
}

/// The button's fill is also the ground of the two lighter gear shapes.
pub(super) fn gear<A: Copy>(scene: &mut Scene<A>, disc: Rect, fill: Rgb) {
    const HEADER_MARK: f32 = 22.;
    let inset = (disc.w - HEADER_MARK).max(0.) / 2.;
    let soft = glyph::soft_of(fill);
    let ink = glyph::ink_on(fill);
    layers(
        scene,
        disc.inset(inset, inset),
        "settings",
        [glyph::dim(soft, fill, 0.9), soft, ink, ink],
    );
}

fn layers<A: Copy>(scene: &mut Scene<A>, rect: Rect, name: &str, colours: [Rgb; 4]) {
    let layers = glyph::layers_of(name);
    for (layer, colour) in [
        layers.tint,
        layers.soft,
        layers.cut,
        Some(glyph::by_name(name)),
    ]
    .into_iter()
    .zip(colours)
    {
        if let Some(shape) = layer.and_then(shape) {
            scene.shape(rect, &shape, ink(colour));
        }
    }
}

/// The most rings kept: one for each size of box drawn with only its line.
const RINGS: usize = 64;

/// A line one unit wide along the inside of `rect`'s edge, over whatever is under it.
pub(super) fn ring<A: Copy>(scene: &mut Scene<A>, rect: Rect, radius: f32, colour: Rgb) {
    thread_local! {
        static DRAWN: RefCell<HashMap<(u32, u32, u32), Shape>> = RefCell::default();
    }
    let key = (
        rect.w.round() as u32,
        rect.h.round() as u32,
        radius.round() as u32,
    );
    if key.0 < 2 || key.1 < 2 {
        return;
    }
    let shape = DRAWN.with_borrow_mut(|drawn| {
        if drawn.len() >= RINGS && !drawn.contains_key(&key) {
            drawn.clear();
        }
        let ring = drawn.entry(key).or_insert_with(|| {
            let whole = Rect::new(0., 0., key.0 as f32, key.1 as f32);
            let edge = xen::Outline::new().rect(whole.inset(0.5, 0.5), (radius - 0.5).max(0.));
            Shape::builder(whole)
                .stroke(&edge, xen::Stroke::new(1.))
                .build()
        });
        ring.clone()
    });
    scene.shape(rect, &shape, ink(colour));
}
