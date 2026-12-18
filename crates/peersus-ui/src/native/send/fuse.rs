//! The remaining life of a scannable code, drawn outside its disc on every page.
use super::super::shell::{Frame, Rgb, ink, mixed};
use crate::{qr, view};
use std::time::Duration;
use xen::{Outline, Rect, Shape, Stroke};

/// The same 900 ms flight on all portals. Even a motionless picture has sparks in flight.
pub(in crate::native) fn spark_frame(elapsed: Duration, reduced: bool) -> u32 {
    view::FUSE_PARTICLE_FRAMES
        + if reduced {
            0
        } else {
            (elapsed.as_millis() % 900 * 60 / 900) as u32
        }
}

impl Frame<'_> {
    /// A luminous thread on the outer ring; neither the light nor a spark touches the code.
    pub(in crate::native) fn portal_fuse(
        &mut self,
        rect: Rect,
        accent: Rgb,
        left: f32,
        sparks: u32,
    ) {
        const RADIUS: f32 = 206.;
        let Some((start, sweep)) = view::fuse_arc(left) else {
            return;
        };
        let (start, sweep) = (start.to_radians(), sweep.to_radians());
        let share = rect.w / qr::PORTAL_OUTER;
        let (centre, radius, scale) = (rect.w / 2., RADIUS * share, share.max(0.5));
        let (x, y) = view::fuse_tip(left, radius, centre);
        thread_local! {
            static THREAD: [Shape; 3] = [8., 4.5, 2.2].map(|width| {
                let size = qr::PORTAL_OUTER;
                let ring = Outline::new().circle(size / 2., size / 2., RADIUS);
                Shape::builder(Rect::new(0., 0., size, size)).stroke(&ring, Stroke::round(width)).build()
            });
        }
        let ground = self.palette.background;
        let colours = [
            mixed(accent, ground, 60.),
            mixed(accent, ground, 120.),
            mixed((255, 255, 255), accent, 89.),
        ];
        THREAD.with(|layers| {
            for (shape, colour) in layers.iter().zip(colours) {
                self.scene
                    .shape_arc(rect, shape, ink(colour), RADIUS, start, sweep);
            }
        });
        let mut dot = |x: f32, y: f32, size: f32, colour, opacity| {
            let side = size * scale;
            self.scene.veil(
                rect.at(x - side / 2., y - side / 2., side, side),
                side / 2.,
                colour,
                opacity,
            );
        };
        dot(x, y, 16., 0xffc850, 60. / 255.);
        dot(x, y, 7., 0xfff5d2, 1.);
        for p in view::fuse_particles(sparks.min(u32::MAX - 1)) {
            let (x, y) = (x + p.x * scale, y + p.y * scale);
            if !view::point_on_disc(x, y, centre, qr::PORTAL_DISC * share / 2., 2. * scale) {
                dot(x, y, p.size, ink(p.colour), p.alpha.clamp(0., 1.));
            }
        }
    }
}
