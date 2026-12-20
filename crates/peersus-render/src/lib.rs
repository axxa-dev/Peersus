//! CPU rendering inside an extension's helper process. The guest supplies drawing commands;
//! the application receives only the completed pixel frame, never this display list.
#![forbid(unsafe_code)]

mod display;
pub mod picture;
#[cfg(test)]
mod raster_tests;
pub use display::DisplayList;

use display::Reader;
use peersus_api::canvas::{FrameError, display as dl};
use std::{
    collections::{BTreeMap, HashMap},
    hash::{BuildHasher, RandomState},
    time::{Duration, Instant},
};
use xen_draw::{Affine, Align, Canvas, Frame, Image, Stencil, Typeface};
use xen_fonts::Fonts;
use xen_scene::{Cap, Fill, FontProvider, Join, Outline, Rect, Segment, Stroke};

const FONT: &[u8] = include_bytes!("../../peersus-ui/assets/fonts/Quicksand[wght].ttf");

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum RenderError {
    #[error("invalid canvas display list")]
    Invalid,
    #[error("canvas display list exceeds its work or size budget")]
    Limit,
    #[error("could not create a canvas raster resource")]
    Resource,
    #[error(transparent)]
    Frame(#[from] FrameError),
}

/// The most bytes of lines a renderer keeps from one frame for the next.
const KEPT_LINE_BYTES: usize = 1 << 20;

/// A line as the last frame drew it: what was asked for, and where its ink falls at that scale.
struct Line {
    text: Box<str>,
    // The size, the placement and the scale of the map, as bits.
    cut: (u32, u8, u32),
    stencil: Stencil,
    drawn: bool,
}

impl Line {
    fn bytes(&self) -> usize {
        self.text.len() + self.stencil.bytes()
    }
}

/// The face of canvas text, the fonts of the system for a character it lacks, and the lines of the last frame.
struct Text {
    face: Typeface,
    system: FontProvider,
    // By the hash of what was asked for. A line that stands from one frame to the next is shaped and covered
    // once; one a frame leaves out is dropped when that frame ends.
    lines: HashMap<u64, Line>,
    hasher: RandomState,
    bytes: usize,
}

impl Text {
    fn new() -> Result<Self, RenderError> {
        let mut system = Fonts::system();
        // A frame is drawn once, so a character is looked for to the end the first time it is met: an answer
        // put off to a later frame would leave it out of this one.
        system.set_inspection_limit(std::num::NonZeroUsize::MAX);
        Ok(Self {
            face: Typeface::embedded(FONT)
                .map_err(|_| RenderError::Resource)?
                .weight(400),
            system: FontProvider::new(system.into_fallback()),
            lines: HashMap::new(),
            hasher: RandomState::new(),
            bytes: 0,
        })
    }

    /// Draw one line standing on its baseline at the point (`x`, `y`) of the frame's map. Under an upright,
    /// even map the line is drawn from its kept coverage, at whole pixels; under any other it is filled.
    fn draw(
        &mut self,
        frame: &mut Frame<'_>,
        (text, size, align): (&str, f32, Align),
        (x, y): (f32, f32),
        (color, opacity): (u32, f32),
    ) {
        let map = frame.transform();
        let upright = map.b == 0. && map.c == 0. && map.a == map.d && map.a > 0.;
        let cut = (size.to_bits(), align as u8, map.a.to_bits());
        let key = self.hasher.hash_one((text, cut));
        if upright
            && let Some(line) = self.lines.get_mut(&key)
            && *line.text == *text
            && line.cut == cut
        {
            line.drawn = true;
            frame.stencil(&line.stencil, x, y, color, opacity);
            return;
        }
        let outline = self
            .face
            .outline(text, size, align, &[], Some(&self.system));
        if upright && let Some(stencil) = Stencil::new(&outline, map.a) {
            frame.stencil(&stencil, x, y, color, opacity);
            let line = Line {
                text: text.into(),
                cut,
                stencil,
                drawn: true,
            };
            // Past the budget a line is drawn and not kept, so what a guest draws bounds nothing here.
            if self.bytes + line.bytes() <= KEPT_LINE_BYTES {
                self.bytes += line.bytes();
                if let Some(other) = self.lines.insert(key, line) {
                    self.bytes -= other.bytes();
                }
            }
            return;
        }
        frame.push_transform(Affine {
            e: x,
            f: y,
            ..Affine::default()
        });
        frame.fill(&outline, Fill::NonZero, color, opacity);
        frame.pop();
    }

    /// End a frame: keep the lines it drew, drop the others.
    fn settle(&mut self) {
        self.lines.retain(|_, line| std::mem::take(&mut line.drawn));
        self.bytes = self.lines.values().map(Line::bytes).sum();
    }
}

/// One reusable raster buffer per helper, no retained display lists or guest-supplied fonts.
#[derive(Default)]
pub struct Renderer {
    pixels: Vec<u8>,
    canvas: Canvas,
    text: Option<Text>,
}

impl Renderer {
    /// Render into tightly packed premultiplied sRGB. On failure no pixels are published.
    pub fn render(&mut self, list: DisplayList<'_>) -> Result<&[u8], RenderError> {
        self.render_with_clock(list, Instant::now)
    }

    /// Render a fixture without charging scheduler stalls to the frame's work budget.
    #[cfg(any(test, feature = "test-clock"))]
    pub fn render_at(&mut self, list: DisplayList<'_>, at: Instant) -> Result<&[u8], RenderError> {
        self.render_with_clock(list, || at)
    }

    /// Return the raster buffer, the clip mask and the fonts to the allocator. A canvas-sized buffer is
    /// several MiB; the next frame allocates what it needs again.
    pub fn release(&mut self) {
        *self = Self::default();
    }

    /// Bytes reserved for the reusable pixel raster, excluding fonts and the clip mask.
    pub fn raster_capacity(&self) -> usize {
        self.pixels.capacity()
    }

    // Raster assertions don't depend on test-runner scheduling. The only production
    // caller always supplies the monotonic wall clock.
    fn render_with_clock(
        &mut self,
        list: DisplayList<'_>,
        now: impl Fn() -> Instant,
    ) -> Result<&[u8], RenderError> {
        let deadline = now() + Duration::from_millis(dl::MAX_RENDER_MILLIS);
        let layout = list.header.layout;
        let len = layout.byte_len();
        self.pixels.clear();
        self.pixels
            .try_reserve_exact(len)
            .map_err(|_| RenderError::Resource)?;
        self.pixels.resize(len, 0);
        let mut frame = self
            .canvas
            .begin(&mut self.pixels, layout.width(), layout.height())
            .ok_or(RenderError::Resource)?;
        frame.push_transform(Affine::scale(list.scale as f32 / 1000.));
        let drawn = draw_commands(&mut frame, &mut self.text, list, deadline, now);
        if let Some(text) = &mut self.text {
            text.settle();
        }
        drawn?;
        Ok(&self.pixels)
    }
}

fn color(
    bytes: &mut Reader<'_>,
    palette: &[u8; dl::PALETTE_BYTES],
) -> Result<[u8; 4], RenderError> {
    match bytes.u8()? {
        0 => bytes.array(),
        1 => Ok([0; 4]),
        at @ 2..=10 => {
            let at = usize::from(at - 2) * 4;
            palette[at..at + 4]
                .try_into()
                .map_err(|_| RenderError::Invalid)
        }
        _ => Err(RenderError::Invalid),
    }
}

/// A colour as the canvas takes it: opaque `0xRRGGBB` and an opacity.
fn ink([r, g, b, a]: [u8; 4]) -> (u32, f32) {
    (u32::from_be_bytes([0, r, g, b]), f32::from(a) / 255.)
}

fn point(bytes: &mut Reader<'_>) -> Result<(f32, f32), RenderError> {
    Ok((bytes.number()?, bytes.number()?))
}

fn rect(bytes: &mut Reader<'_>) -> Result<Rect, RenderError> {
    let (x, y) = point(bytes)?;
    let (w, h) = point(bytes)?;
    if w < 0. || h < 0. {
        return Err(RenderError::Invalid);
    }
    Ok(Rect::new(x, y, w, h))
}

fn before(now: Instant, deadline: Instant) -> Result<(), RenderError> {
    if now >= deadline {
        Err(RenderError::Limit)
    } else {
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    Clip,
    Transform,
}

fn draw_commands(
    frame: &mut Frame<'_>,
    text: &mut Option<Text>,
    list: DisplayList<'_>,
    mut deadline: Instant,
    now: impl Fn() -> Instant,
) -> Result<(), RenderError> {
    let mut bytes = list.commands;
    let mut scopes = [Scope::Clip; dl::MAX_STACK_DEPTH];
    let mut depth = 0usize;
    let mut verbs_left = dl::MAX_FRAME_PATH_VERBS;
    let mut images = BTreeMap::<u32, Image>::new();
    for command in 0..=dl::MAX_COMMANDS {
        before(now(), deadline)?;
        let op = bytes.u8()?;
        if op == dl::END {
            return if depth == 0 && bytes.is_empty() {
                Ok(())
            } else {
                Err(RenderError::Invalid)
            };
        }
        if command == dl::MAX_COMMANDS {
            return Err(RenderError::Limit);
        }
        match op {
            dl::CLEAR => {
                let (color, opacity) = ink(color(&mut bytes, &list.palette)?);
                frame.clear(color, opacity);
            }
            dl::PATH => draw_path(frame, &mut bytes, &list.palette, &mut verbs_left)?,
            dl::TEXT => draw_text(frame, text, &mut bytes, &list.palette, &mut deadline, &now)?,
            dl::IMAGE_DATA => {
                let id = bytes.u32()?;
                if images.len() >= dl::MAX_IMAGES {
                    return Err(RenderError::Limit);
                }
                if images.contains_key(&id) {
                    return Err(RenderError::Invalid);
                }
                let (width, height) = (u32::from(bytes.u16()?), u32::from(bytes.u16()?));
                let layout = peersus_api::canvas::FrameLayout::tight(width, height)?;
                let image = Image::rgba(width, height, bytes.bytes(layout.byte_len())?)
                    .ok_or(RenderError::Resource)?;
                images.insert(id, image);
            }
            dl::IMAGE => {
                let image = images.get(&bytes.u32()?).ok_or(RenderError::Invalid)?;
                frame.image(image, rect(&mut bytes)?);
            }
            dl::CLIP_PUSH | dl::TRANSFORM_PUSH => {
                let scope = scopes.get_mut(depth).ok_or(RenderError::Limit)?;
                if op == dl::CLIP_PUSH {
                    frame.push_clip(rect(&mut bytes)?);
                    *scope = Scope::Clip;
                } else {
                    transform(frame, &mut bytes)?;
                    *scope = Scope::Transform;
                }
                depth += 1;
            }
            dl::CLIP_POP | dl::TRANSFORM_POP => {
                depth = depth.checked_sub(1).ok_or(RenderError::Invalid)?;
                let expected = if op == dl::CLIP_POP {
                    Scope::Clip
                } else {
                    Scope::Transform
                };
                if scopes[depth] != expected {
                    return Err(RenderError::Invalid);
                }
                frame.pop();
            }
            _ => return Err(RenderError::Invalid),
        }
    }
    Err(RenderError::Limit)
}

fn transform(frame: &mut Frame<'_>, bytes: &mut Reader<'_>) -> Result<(), RenderError> {
    let (a, b) = point(bytes)?;
    let (c, d) = point(bytes)?;
    let (e, f) = point(bytes)?;
    frame.push_transform(Affine { a, b, c, d, e, f });
    // A failed frame is never published, so what was pushed need not be taken back.
    let Affine { a, b, c, d, e, f } = frame.transform();
    if [a, b, c, d, e, f]
        .into_iter()
        .all(|n| n.abs() <= dl::MAX_COORDINATE)
    {
        Ok(())
    } else {
        Err(RenderError::Limit)
    }
}

fn draw_path(
    frame: &mut Frame<'_>,
    bytes: &mut Reader<'_>,
    palette: &[u8; dl::PALETTE_BYTES],
    verbs_left: &mut usize,
) -> Result<(), RenderError> {
    let stroked = match bytes.u8()? {
        0 => false,
        1 => true,
        _ => return Err(RenderError::Invalid),
    };
    let mut colour = color(bytes, palette)?;
    let width = bytes.number()?;
    if !(0. ..=dl::MAX_STROKE_WIDTH).contains(&width) {
        return Err(RenderError::Invalid);
    }
    let cap = match bytes.u8()? {
        0 => Cap::Butt,
        1 => Cap::Round,
        2 => Cap::Square,
        _ => return Err(RenderError::Invalid),
    };
    let join = match bytes.u8()? {
        0 => Join::Miter,
        1 => Join::Round,
        2 => Join::Bevel,
        _ => return Err(RenderError::Invalid),
    };
    let opacity = u16::from(bytes.u8()?);
    colour[3] = ((u16::from(colour[3]) * opacity + 127) / 255) as u8;
    let count = usize::from(bytes.u16()?);
    if count == 0 || count > dl::MAX_PATH_VERBS || count > *verbs_left {
        return Err(RenderError::Limit);
    }
    *verbs_left -= count;
    let mut outline = Outline::new();
    let mut contour = false;
    for _ in 0..count {
        let step = match bytes.u8()? {
            0 => {
                contour = true;
                let (x, y) = point(bytes)?;
                Segment::Move(x, y)
            }
            1 if contour => {
                let (x, y) = point(bytes)?;
                Segment::Line(x, y)
            }
            2 if contour => {
                let ((cx, cy), (x, y)) = (point(bytes)?, point(bytes)?);
                Segment::Quad(cx, cy, x, y)
            }
            3 if contour => {
                let ((ax, ay), (bx, by), (x, y)) = (point(bytes)?, point(bytes)?, point(bytes)?);
                Segment::Cubic(ax, ay, bx, by, x, y)
            }
            4 if contour => {
                contour = false;
                Segment::Close
            }
            _ => return Err(RenderError::Invalid),
        };
        outline.extend([step]);
    }
    if colour[3] != 0 {
        let (color, opacity) = ink(colour);
        if stroked {
            frame.stroke(&outline, Stroke { width, cap, join }, color, opacity);
        } else {
            frame.fill(&outline, Fill::NonZero, color, opacity);
        }
    }
    Ok(())
}

fn draw_text(
    frame: &mut Frame<'_>,
    fonts: &mut Option<Text>,
    bytes: &mut Reader<'_>,
    palette: &[u8; dl::PALETTE_BYTES],
    deadline: &mut Instant,
    now: impl Fn() -> Instant,
) -> Result<(), RenderError> {
    let size = bytes.number()?;
    if size <= 0. || size > dl::MAX_TEXT_SIZE {
        return Err(RenderError::Invalid);
    }
    let colour = color(bytes, palette)?;
    let (x, y) = point(bytes)?;
    let align = match bytes.u8()? {
        0 => Some(Align::Start),
        1 => Some(Align::Center),
        2 => Some(Align::End),
        _ => None,
    };
    let len = usize::from(bytes.u16()?);
    if len > dl::MAX_TEXT_BYTES {
        return Err(RenderError::Limit);
    }
    let text = bytes.utf8(len)?;
    let Some(align) = align.filter(|_| !text.chars().any(char::is_control)) else {
        return Err(RenderError::Invalid);
    };
    if text.is_empty() || colour[3] == 0 {
        return Ok(());
    }
    let fonts = match fonts {
        Some(fonts) => fonts,
        None => {
            // The face and the system's font list are prepared once per renderer (font discovery can be slow
            // on a cold cache); that one-time setup is not frame work, so it does not spend this frame's budget.
            let started = now();
            let prepared = fonts.insert(Text::new()?);
            *deadline += now().duration_since(started);
            prepared
        }
    };
    fonts.draw(frame, (text, size, align), (x, y), ink(colour));
    Ok(())
}
