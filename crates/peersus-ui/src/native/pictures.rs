//! The pictures the window shows that it does not draw itself: the ones devices chose to stand for them and the ones
//! extensions keep. Each is asked of the owner once, kept for as long as the view names it, and cut once for each size
//! it is drawn at.
use crate::{avatar::Look, link::Link, shelf, view::View};
use peersus_app::runtime::Reply;
use peersus_core::{
    model::Command,
    profile::{Digest, Image, KEPT_EDGE, MAX_EDGE},
};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex, PoisonError},
    time::Instant,
};
use xen::{Picture, Redraw};

/// Maximum number of cached cuts of each kind, even when each one is tiny.
const CUT_KEPT: usize = 256;
/// The most pixels a picture of an extension is cut to. A larger place is covered by the same pixels, stretched.
const COVER_PIXELS: u32 = 4 << 20;
/// Extension-controlled sizes must not turn a count limit into gigabytes of RGBA.
const COVER_BYTES: usize = 64 << 20;

type Cut = (Digest, [u32; 3]);
type Covers = BTreeMap<Cut, (Instant, Picture)>;

fn bytes((_, [width, height, _]): &Cut) -> usize {
    *width as usize * *height as usize * 4
}

fn make_room(covers: &mut Covers, remaining: usize) {
    let mut used: usize = covers.keys().map(bytes).sum();
    while covers.len() >= CUT_KEPT || used > remaining {
        let Some(&oldest) = covers
            .iter()
            .min_by_key(|(_, (time, _))| time)
            .map(|(key, _)| key)
        else {
            break;
        };
        used -= bytes(&oldest);
        covers.remove(&oldest);
    }
}

type Shelf<const EDGE: u32> = Arc<Mutex<shelf::Shelf<EDGE>>>;

fn held<const EDGE: u32>(shelf: &Shelf<EDGE>) -> std::sync::MutexGuard<'_, shelf::Shelf<EDGE>> {
    shelf.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Keeps on `shelf` what is `named` and asks the owner, once each, for what is not there yet.
fn ask<const EDGE: u32>(
    shelf: &Shelf<EDGE>,
    named: &BTreeSet<Digest>,
    (link, redraw): (Option<&Link>, &Option<Redraw>),
    command: fn(Digest) -> Command,
    answer: fn(Reply) -> Option<Image<EDGE>>,
) {
    let asked = held(shelf).follow(named);
    let Some(link) = link else {
        // With no owner there is nobody to ask: the next view may ask again.
        for digest in &asked {
            held(shelf).failed(digest);
        }
        return;
    };
    for digest in asked {
        let (client, shelf, redraw) = (link.client().clone(), shelf.clone(), redraw.clone());
        link.executor().spawn(async move {
            match client.command(command(digest)).await.ok().and_then(answer) {
                Some(picture) => {
                    if held(&shelf).arrived(digest, picture)
                        && let Some(redraw) = redraw
                    {
                        redraw.request();
                    }
                }
                None => held(&shelf).failed(&digest),
            }
        });
    }
}

/// `picture` covering `width` by `height` pixels: its proportions kept, what overflows cut off evenly on both sides, the
/// corners rounded by `radius`. Each pixel is the mean of the pixels of the picture that fall under it.
fn cover<const EDGE: u32>(
    picture: &Image<EDGE>,
    (width, height): (u32, u32),
    radius: f32,
) -> Vec<u8> {
    let (from_w, from_h) = (picture.width() as f32, picture.height() as f32);
    let scale = (from_w / width as f32).min(from_h / height as f32);
    let left = (from_w - width as f32 * scale) / 2.;
    let top = (from_h - height as f32 * scale) / 2.;
    let source = picture.rgba();
    let span = |start: f32, edge: u32| {
        let first = (start.floor().max(0.) as u32).min(edge - 1);
        let last = ((start + scale).ceil() as u32).clamp(first + 1, edge);
        first..last
    };
    let radius = radius.min(width.min(height) as f32 / 2.);
    let mut out = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        let rows = span(top + y as f32 * scale, picture.height());
        for x in 0..width {
            let columns = span(left + x as f32 * scale, picture.width());
            let (mut sum, mut count) = ([0_u32; 4], 0_u32);
            for row in rows.clone() {
                for column in columns.clone() {
                    let at = ((row * picture.width() + column) * 4) as usize;
                    for (total, value) in sum.iter_mut().zip(&source[at..at + 4]) {
                        *total += u32::from(*value);
                    }
                    count += 1;
                }
            }
            let mean = sum.map(|total| (total / count) as u8);
            if radius == 0. {
                out.extend_from_slice(&mean);
                continue;
            }
            // How far inside the rounded corner the middle of this pixel is.
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let dx = (radius - px).max(px - (width as f32 - radius)).max(0.);
            let dy = (radius - py).max(py - (height as f32 - radius)).max(0.);
            let inside = (radius - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0., 1.);
            let alpha = (f32::from(mean[3]) * inside).round() as u8;
            out.extend_from_slice(&[mean[0], mean[1], mean[2], alpha]);
        }
    }
    out
}

#[derive(Default)]
pub(crate) struct Pictures {
    shelf: Shelf<MAX_EDGE>,
    /// The pictures extensions keep, which their pages show by name.
    kept: Shelf<KEPT_EDGE>,
    redraw: Option<Redraw>,
    /// Circles of the pictures of devices, by picture and side in pixels.
    cut: RefCell<BTreeMap<(Digest, u32), Picture>>,
    /// The pictures of extensions as they cover a place, by picture and the place's width, height and corner in pixels.
    covered: RefCell<Covers>,
}

impl Pictures {
    pub(super) fn mounted(&mut self, redraw: Redraw) {
        self.redraw = Some(redraw);
    }

    /// Keeps what `view` names and asks the owner for what is not here yet. Each picture is asked for once.
    pub(super) fn follow(&mut self, view: &View, link: Option<&Link>) {
        let owner = (link, &self.redraw);
        let named = shelf::named_by(view);
        self.cut
            .get_mut()
            .retain(|(digest, _), _| named.contains(digest));
        ask(
            &self.shelf,
            &named,
            owner,
            |digest| Command::FetchPicture { digest },
            |reply| match reply {
                Reply::Picture(picture) => Some(picture),
                _ => None,
            },
        );
        let named = shelf::kept_named_by(view);
        self.covered
            .get_mut()
            .retain(|(digest, _), _| named.contains(digest));
        ask(
            &self.kept,
            &named,
            owner,
            |digest| Command::FetchKeptPicture { digest },
            |reply| match reply {
                Reply::KeptPicture(picture) => Some(picture),
                _ => None,
            },
        );
    }

    /// The picture `digest` names, cut to a circle `side` pixels across, when it is here.
    pub(super) fn circle(&self, digest: Option<Digest>, side: u32) -> Option<Picture> {
        let digest = digest?;
        let mut cut = self.cut.borrow_mut();
        if let Some(circle) = cut.get(&(digest, side)) {
            return Some(circle.clone());
        }
        let picture = held(&self.shelf).get(&digest)?;
        let Look::Picture(pixels) = Look::of(Some(&picture), "", side) else {
            return None;
        };
        let circle = Picture::rgba(side, side, pixels)?;
        if cut.len() >= CUT_KEPT {
            cut.clear();
        }
        cut.insert((digest, side), circle.clone());
        Some(circle)
    }

    /// The picture an extension keeps under `digest`, covering `width` by `height` pixels with corners rounded by
    /// `radius`, when it is here.
    pub(super) fn covering(
        &self,
        digest: Digest,
        (width, height): (u32, u32),
        radius: u32,
    ) -> Option<Picture> {
        if width == 0 || height == 0 {
            return None;
        }
        // A place of more pixels than are kept cut is covered at a smaller size, in the same proportions.
        let fewer = (f64::from(COVER_PIXELS) / (f64::from(width) * f64::from(height)))
            .sqrt()
            .min(1.);
        let scaled = |side: u32| (f64::from(side) * fewer) as u32;
        // Even when the shorter side rounds up to one, retain the per-cut pixel limit.
        let width = scaled(width).clamp(1, COVER_PIXELS);
        let height = scaled(height).clamp(1, COVER_PIXELS / width);
        let radius = scaled(radius);
        let key = (digest, [width, height, radius]);
        let mut covered = self.covered.borrow_mut();
        if let Some((_, picture)) = covered.get(&key) {
            return Some(picture.clone());
        }
        let kept = held(&self.kept).get(&digest)?;
        make_room(&mut covered, COVER_BYTES - bytes(&key));
        let picture = Picture::rgba(width, height, cover(&kept, (width, height), radius as f32))?;
        covered.insert(key, (Instant::now(), picture.clone()));
        Some(picture)
    }

    #[cfg(test)]
    pub(super) fn hold(&mut self, picture: peersus_core::profile::Picture) {
        let digest = picture.digest();
        let mut shelf = held(&self.shelf);
        shelf.to_ask([digest]);
        shelf.arrived(digest, picture);
    }

    #[cfg(test)]
    pub(super) fn keep(&mut self, picture: peersus_core::profile::Kept) {
        let digest = picture.digest();
        let mut shelf = held(&self.kept);
        shelf.to_ask([digest]);
        shelf.arrived(digest, picture);
    }
}

#[test]
fn a_square_cut_preserves_opaque_and_translucent_pixels() {
    let rgba = vec![255, 0, 0, 255, 0, 255, 0, 72];
    let picture = peersus_core::profile::Kept::new(2, 1, rgba.clone()).unwrap();
    assert_eq!(cover(&picture, (2, 1), 0.), rgba);
}

#[test]
fn large_cuts_displace_the_oldest_before_the_count_limit() {
    let mut pictures = Pictures::default();
    let picture = peersus_core::profile::Kept::new(1, 1, vec![255; 4]).unwrap();
    let digest = picture.digest();
    pictures.keep(picture);
    for side in [3, 5, 6] {
        pictures.covering(digest, (side, side), 0).unwrap();
    }
    let cuts = pictures.covered.get_mut();
    make_room(cuts, (5 * 5 + 6 * 6) * 4);
    assert!(!cuts.contains_key(&(digest, [3, 3, 0])));
    make_room(cuts, 6 * 6 * 4 - 1);
    assert!(cuts.is_empty());
}
