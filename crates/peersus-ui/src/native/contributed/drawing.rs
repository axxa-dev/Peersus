//! Kept layers cross the owner connection once per change. A new index and its entire replacement
//! set become visible together. The window only paints the declarative outlines in theme colours.
use super::*;
use crate::render_budget::{Paint, Phase, RenderBudgets};
use peersus_api::elements::{
    Keep, MAX_KEPT_LAYERS, MAX_KEPT_PATH, MAX_LAYER_ID, MAX_LAYER_SHAPES, Shape,
};
use peersus_app::runtime::{Client, Reply};
use std::{cell::RefCell, collections::BTreeMap, rc::Weak, sync::Arc};
use tokio::sync::oneshot;
use xen::{Outline, Redraw, Segment};

const PARSED_PATH: usize = 8 * 1024 * 1024;
const MAX_MASK_PIXELS: u64 = 16 * 1024 * 1024;
const MAX_OPERATIONS: usize = 4096;
/// A kept outline may be placed many times. Limit the expanded work, not just its JSON size.
const MAX_PLACED_BYTES: usize = 2 * 1024 * 1024;
const PAUSED: &str = "This extension draws too much and was paused to keep Peersus responsive.";
const FULL: &str = "This window cannot manage any more extension drawings.";

type Set = BTreeMap<String, Arc<Layer>>;
struct Layer {
    stamp: u64,
    paths: usize,
    shapes: Vec<Shape>,
}
struct Pending {
    stamp: u64,
    receiver: oneshot::Receiver<Option<Arc<Set>>>,
    task: tokio::task::AbortHandle,
}
impl Drop for Pending {
    fn drop(&mut self) {
        self.task.abort();
    }
}
#[derive(Default)]
struct Layers {
    stamp: u64,
    held: Arc<Set>,
    pending: Option<Pending>,
    failed: Option<(u64, std::sync::Weak<peersus_core::model::Snapshot>)>,
}

/// Fetch only missing stamps, in the owner's bounded reply batches. Stale or partial responses can
/// never mix new geometry and old outlines. Every round has to remove at least one requested id.
async fn fetch(client: &Client, plugin: PluginId, stamp: u64, prior: Arc<Set>) -> Option<Arc<Set>> {
    let Reply::LayerIndex(index) = client
        .command(Command::LayerIndex {
            plugin: plugin.clone(),
        })
        .await
        .ok()?
    else {
        return None;
    };
    if index.stamp != stamp || index.layers.len() > MAX_KEPT_LAYERS {
        return None;
    }
    let mut set = Set::new();
    let mut missing = BTreeMap::new();
    let mut bytes = 0;
    for (id, revision) in index.layers {
        if id.len() > MAX_LAYER_ID || set.contains_key(&id) || missing.contains_key(&id) {
            return None;
        }
        if let Some(old) = prior.get(&id).filter(|old| old.stamp == revision) {
            bytes += old.paths;
            set.insert(id, old.clone());
        } else {
            missing.insert(id, revision);
        }
    }
    while !missing.is_empty() {
        let ids = missing.keys().cloned().collect();
        let Reply::Layers(layers) = client
            .command(Command::FetchLayers {
                plugin: plugin.clone(),
                ids,
            })
            .await
            .ok()?
        else {
            return None;
        };
        if layers.is_empty() || layers.len() > missing.len() {
            return None;
        }
        for content in layers {
            if missing.remove(&content.id) != Some(content.stamp)
                || content.shapes.len() > MAX_LAYER_SHAPES
            {
                return None;
            }
            let keep = Keep {
                id: content.id,
                shapes: content.shapes,
            };
            keep.validate().ok()?;
            let paths = keep.path_len();
            bytes += paths;
            if bytes > MAX_KEPT_PATH {
                return None;
            }
            set.insert(
                keep.id,
                Arc::new(Layer {
                    stamp: content.stamp,
                    paths,
                    shapes: keep.shapes,
                }),
            );
        }
    }
    Some(Arc::new(set))
}

impl Layers {
    fn follow(
        &mut self,
        plugin: &PluginId,
        stamp: u64,
        link: &Link,
        redraw: Option<Redraw>,
        snapshot: &Arc<peersus_core::model::Snapshot>,
    ) -> bool {
        if self.pending.as_ref().is_some_and(|p| p.stamp != stamp) {
            self.pending = None;
        }
        if self.stamp == stamp {
            return true;
        }
        if let Some(job) = self.pending.as_mut() {
            match job.receiver.try_recv() {
                Ok(Some(set)) => {
                    self.stamp = stamp;
                    self.held = set;
                    self.pending = None;
                    self.failed = None;
                    return true;
                }
                Err(oneshot::error::TryRecvError::Empty) => return false,
                _ => {
                    self.pending = None;
                    self.failed = Some((stamp, Arc::downgrade(snapshot)));
                    return false;
                }
            }
        }
        // A failed fetch retries only on another owner notification, never in an animation loop.
        if self
            .failed
            .as_ref()
            .is_some_and(|(failed, at)| *failed == stamp && at.ptr_eq(&Arc::downgrade(snapshot)))
        {
            return false;
        }
        let (send, receiver) = oneshot::channel();
        let client = link.client().clone();
        let plugin = plugin.clone();
        let prior = self.held.clone();
        let task = link.executor().spawn(async move {
            let fetched =
                tokio::time::timeout(Duration::from_secs(3), fetch(&client, plugin, stamp, prior))
                    .await
                    .ok()
                    .flatten();
            if send.send(fetched).is_ok()
                && let Some(redraw) = redraw
            {
                redraw.request();
            }
        });
        self.pending = Some(Pending {
            stamp,
            receiver,
            task: task.abort_handle(),
        });
        false
    }
}

#[derive(Default)]
struct Account {
    budgets: RenderBudgets,
    layers: BTreeMap<PluginId, Layers>,
    parsed: HashMap<String, Parsed>,
    bytes: usize,
    frame: u64,
    now: Option<Instant>,
    work: BTreeMap<PluginId, Work>,
}

#[derive(Default)]
struct Work {
    ops: usize,
    paths: usize,
    pixels: u64,
}

fn account() -> Rc<RefCell<Account>> {
    // All copies of all pages in this window share one paint account per extension. Closing the
    // last window state releases the mirror, asynchronous jobs and parsed paths together.
    thread_local! { static WINDOW:RefCell<Weak<RefCell<Account>>>=const {RefCell::new(Weak::new())}; }
    WINDOW.with_borrow_mut(|current| {
        current.upgrade().unwrap_or_else(|| {
            let new = Rc::new(RefCell::new(Account::default()));
            *current = Rc::downgrade(&new);
            new
        })
    })
}

pub(super) struct Drawings {
    account: Rc<RefCell<Account>>,
    held: Arc<Set>,
    pub notice: Option<&'static str>,
    pub paused: bool,
}
impl Default for Drawings {
    fn default() -> Self {
        Self {
            account: account(),
            held: Arc::default(),
            notice: None,
            paused: false,
        }
    }
}
fn uses_layers(node: &Node) -> bool {
    matches!(node,Node::Drawing{layers,..} if !layers.is_empty())
        || node.children().iter().any(uses_layers)
}
impl Drawings {
    pub fn leave(&mut self) {
        self.held = Arc::default();
    }
    pub fn begin(
        &mut self,
        frame: &mut Frame<'_>,
        view: &View,
        plugin: &PluginId,
        node: Option<&Node>,
        link: Option<&Link>,
        redraw: Option<Redraw>,
    ) -> bool {
        let mut a = self.account.borrow_mut();
        let now = frame.scene.now();
        if a.now.replace(now) != Some(now) {
            a.frame = a.frame.wrapping_add(1);
            a.work.retain(|id, work| {
                *work = Work::default();
                view.plugins.iter().any(|info| &info.id == id)
            });
            a.budgets.retain(|id| {
                view.plugins.iter().any(|info| {
                    &info.id == id
                        && info.agreed
                        && info.status == peersus_core::model::PluginStatus::Running
                        && !info.manifest.contributions.pages.is_empty()
                })
            });
            if let Some(link) = link {
                let snapshot = link.client().snapshot();
                a.layers
                    .retain(|id, _| snapshot.kept_layers.iter().any(|set| &set.plugin == id));
            }
        }
        self.notice = None;
        self.paused = false;
        if !a.budgets.track(plugin) {
            self.notice = Some(FULL);
            return true;
        }
        if !a.work.contains_key(plugin) {
            a.work.insert(plugin.clone(), Work::default());
        }
        if let Some(Phase::CoolingUntil(until)) = a.budgets.phase(plugin) {
            a.budgets.expire(plugin, until, now);
        }
        let pass = a.frame;
        if a.budgets.begin(plugin, pass, now) != Paint::Draw {
            self.paused = true;
            self.notice = Some(PAUSED);
            if let Some(Phase::CoolingUntil(until)) = a.budgets.phase(plugin) {
                frame
                    .scene
                    .request_frame_in(until.saturating_duration_since(now));
            }
            return true;
        }
        if !node.is_some_and(uses_layers) {
            return true;
        }
        let Some(link) = link else {
            return true;
        };
        let snapshot = link.client().snapshot();
        let Some(named) = snapshot
            .kept_layers
            .iter()
            .find(|set| &set.plugin == plugin)
        else {
            if !self.held.is_empty() {
                self.held = Arc::default();
            }
            return true;
        };
        let set = a.layers.entry(plugin.clone()).or_default();
        let ready = set.follow(plugin, named.stamp, link, redraw, &snapshot);
        if set
            .failed
            .as_ref()
            .is_some_and(|(stamp, _)| *stamp == named.stamp)
        {
            self.notice = Some(INVALID);
        }
        if ready {
            self.held = set.held.clone();
        }
        ready
    }
    /// Count large cached pictures as well as native drawing masks. Composing
    /// a hundred overlapping pictures is still expensive even if every digest is identical.
    pub fn reserve(&mut self, plugin: &PluginId, area: Rect, scale: f32) -> bool {
        let pixels =
            ((area.w * scale).ceil() as u64).saturating_mul((area.h * scale).ceil() as u64);
        let mut account = self.account.borrow_mut();
        let Some(work) = account.work.get_mut(plugin) else {
            return false;
        };
        if work.pixels.saturating_add(pixels) > MAX_MASK_PIXELS {
            self.notice = Some(FULL);
            return false;
        }
        work.pixels += pixels;
        true
    }
    pub fn resume(&mut self, plugin: &PluginId) -> bool {
        self.account.borrow_mut().budgets.resume(plugin)
    }

    pub fn paint(&mut self, frame: &mut Frame<'_>, plugin: &PluginId, rect: Rect, node: &Node) {
        if self.paused || self.notice == Some(FULL) {
            return;
        }
        let Node::Drawing { layers, shapes, .. } = node else {
            return;
        };
        let start = Instant::now();
        let mut account = self.account.borrow_mut();
        let mut paint = |shapes: &[Shape], scale: f32, offset: (f32, f32)| {
            for shape in shapes {
                if !account.paint(frame, plugin, rect, shape, scale, offset) {
                    return false;
                }
            }
            true
        };
        for place in layers {
            let Some(layer) = self.held.get(&place.id) else {
                continue;
            };
            let scale = place.scale as f32 / 1_000_000.;
            let offset = (place.at[0] as f32 / 1000., place.at[1] as f32 / 1000.);
            if !paint(&layer.shapes, scale, offset) {
                self.notice = Some(FULL);
                break;
            }
        }
        if self.notice != Some(FULL) && !paint(shapes, 1., (0., 0.)) {
            self.notice = Some(FULL);
        }
        account.budgets.charge(plugin, start.elapsed());
    }
}

struct Parsed {
    outline: Outline,
    bounds: Rect,
    built: Option<Built>,
}
struct Built {
    bounds: Rect,
    stroke: xen::Stroke,
    fill: xen::Shape,
    edge: xen::Shape,
}

impl Parsed {
    fn read(path: &str) -> Option<Self> {
        // Input was checked by Node or Keep. Do not interpolate a byte of markup even from a
        // caller that bypassed that boundary. The SVG adapter resolves no images or references.
        if !path
            .bytes()
            .all(|b| b.is_ascii_digit() || b" .,-MmLlHhVvCcSsQqTtAaZz".contains(&b))
        {
            return None;
        }
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"><path fill="none" stroke="black" d="{path}"/></svg>"#
        );
        let shape = xen_vector::shape(svg.as_bytes()).ok()?;
        let mut outline = Outline::new();
        let (mut left, mut right, mut top, mut bottom) = (
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
        );
        let mut point = |x: f32, y: f32| -> Option<()> {
            if !(x.abs() <= 16_777_216. && y.abs() <= 16_777_216.) {
                return None;
            }
            left = left.min(x);
            right = right.max(x);
            top = top.min(y);
            bottom = bottom.max(y);
            Some(())
        };
        for step in &shape.parts().first()?.segments {
            outline = match *step {
                Segment::Move(x, y) => {
                    point(x, y)?;
                    outline.move_to(x, y)
                }
                Segment::Line(x, y) => {
                    point(x, y)?;
                    outline.line_to(x, y)
                }
                Segment::Quad(a, b, x, y) => {
                    point(a, b)?;
                    point(x, y)?;
                    outline.quad_to(a, b, x, y)
                }
                Segment::Cubic(a, b, c, d, x, y) => {
                    point(a, b)?;
                    point(c, d)?;
                    point(x, y)?;
                    outline.cubic_to(a, b, c, d, x, y)
                }
                Segment::Close => outline.close(),
            };
        }
        Some(Self {
            outline,
            bounds: Rect::new(left, top, right - left, bottom - top),
            built: None,
        })
    }
}
impl Account {
    fn paint(
        &mut self,
        frame: &mut Frame<'_>,
        plugin: &PluginId,
        rect: Rect,
        shape: &Shape,
        scale: f32,
        (dx, dy): (f32, f32),
    ) -> bool {
        let Some(work) = self.work.get_mut(plugin) else {
            return false;
        };
        work.ops += 1;
        work.paths = work.paths.saturating_add(shape.path.len());
        if work.ops > MAX_OPERATIONS || work.paths > MAX_PLACED_BYTES {
            return false;
        }
        let alpha = shape.opacity.map_or(1., |n| f32::from(n) / 10000.);
        let fill = colour(frame.palette, shape.fill, frame.palette.background);
        let stroke = colour(frame.palette, shape.stroke, frame.palette.background)
            .filter(|_| shape.line > 0);
        if alpha == 0. || fill.is_none() && stroke.is_none() {
            return true;
        }
        if !self.parsed.contains_key(&shape.path) {
            if self.bytes + shape.path.len() > PARSED_PATH || self.parsed.len() >= 8192 {
                self.parsed.clear();
                self.bytes = 0;
            }
            let Some(parsed) = Parsed::read(&shape.path) else {
                return false;
            };
            self.bytes += shape.path.len();
            self.parsed.insert(shape.path.clone(), parsed);
        }
        let Some(parsed) = self.parsed.get_mut(&shape.path) else {
            return false;
        };
        // The miter may protrude four half-strokes. Bound the engine's mask to the visible
        // part of this outline, not the full canvas for every minor feature of a map.
        let width = f32::from(shape.line) / 10.;
        let reach = if shape.round { width * 0.5 } else { width * 2. } + 1.;
        let b = parsed.bounds;
        let origin = (rect.x + dx, rect.y + dy);
        let bounds = Rect::new(
            origin.0 + b.x * scale - reach,
            origin.1 + b.y * scale - reach,
            b.w * scale + 2. * reach,
            b.h * scale + 2. * reach,
        );
        let shown = frame.scene.visible(bounds.intersect(rect));
        if shown.w <= 0. || shown.h <= 0. {
            return true;
        }
        let dpi = frame.scene.system_scale * frame.scene.ui_scale;
        let pixels = ((shown.w * dpi).ceil() as u64).saturating_mul((shown.h * dpi).ceil() as u64);
        work.pixels = work.pixels.saturating_add(
            pixels.saturating_mul(u64::from(fill.is_some()) + u64::from(stroke.is_some())),
        );
        if work.pixels > MAX_MASK_PIXELS || shown.w * dpi > 4096. || shown.h * dpi > 4096. {
            return false;
        }
        let local = Rect::new(
            (shown.x - origin.0) / scale,
            (shown.y - origin.1) / scale,
            shown.w / scale,
            shown.h / scale,
        );
        let pen = if shape.round {
            xen::Stroke::round(width / scale)
        } else {
            xen::Stroke::new(width / scale)
        };
        if parsed
            .built
            .as_ref()
            .is_none_or(|b| b.bounds != local || b.stroke != pen)
        {
            parsed.built = Some(Built {
                bounds: local,
                stroke: pen,
                fill: xen::Shape::builder(local)
                    .fill(&parsed.outline, xen::Fill::NonZero)
                    .build(),
                edge: xen::Shape::builder(local)
                    .stroke(&parsed.outline, pen)
                    .build(),
            });
        }
        let Some(built) = &parsed.built else {
            return false;
        };
        frame.opacity(alpha, |frame| {
            for (colour, semantic, shape) in [
                (fill, shape.fill, &built.fill),
                (stroke, shape.stroke, &built.edge),
            ] {
                if let Some(colour) = colour {
                    if semantic == Colour::Scrim {
                        frame.opacity(SCRIM_ALPHA / 255., |f| f.scene.shape(shown, shape, 0));
                    } else {
                        frame.scene.shape(shown, shape, ink(colour));
                    }
                }
            }
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{
        DESKTOP, PHONE, capture, host, node, pixel, plugin, region, replace,
    };
    use super::*;
    use serde_json::json;

    fn tile() -> Shape {
        serde_json::from_value(json!({"path":"M0 0 H42 V35 H0 Z", "fill":"accent", "stroke":"text", "line":40,"round":true})).unwrap()
    }
    fn drawing() -> Node {
        node(
            json!({"k":"box","id":"art","style":{"width":{"unit":"px","value":300},"height":{"unit":"px","value":180},"background":"raised","radius":[15,15,15,15]},"children":[
                {"k":"drawing","width":300,"height":180,
                 "layers":[{"id":"forgotten","scale":1000000,"at":[0,0]},{"id":"panel","scale":2000000,"at":[20000,20000]},{"id":"panel","scale":1000000,"at":[210000,20000]}],
                 "shapes":[{"path":"M60 50 H165 V115 H60 Z","fill":"success"},{"path":"M240 110 H330 V140 H240 Z","fill":"danger"},{"path":"M30 140 Q105 95 180 140","stroke":"text","round":true,"line":60},{"path":"M0 0 H300 V180 H0 Z","opacity":0,"fill":"text"}]
                }
            ]}),
        )
    }

    #[test]
    fn inline_ink_covers_scaled_kept_layers_with_constant_stroke_and_only_inside_its_drawing() {
        for size in [DESKTOP, PHONE] {
            let mut h = host(drawing(), size);
            let r = region(&h, Role::Group, "art");
            let p = h.app().palette();
            assert_eq!(pixel(&mut h, size, r.x + 25., r.y + 40.), ink(p.raised));
            let set = &mut h.app_mut().pages.drawings.held;
            let tile = tile();
            Arc::make_mut(set).insert(
                "panel".into(),
                Arc::new(Layer {
                    stamp: 1,
                    paths: tile.path.len(),
                    shapes: vec![tile],
                }),
            );
            h.frame();
            for (x, y, colour) in [
                (25., 40., p.receive),
                (215., 40., p.receive),
                (30., 60., p.receive),
                (80., 60., p.good),
                (20., 45., p.text),
                (210., 45., p.text),
                (45., 145., p.raised),
                (270., 130., p.bad),
            ] {
                assert_eq!(
                    pixel(&mut h, size, r.x + x, r.y + y),
                    ink(colour),
                    "pixel at {x},{y}"
                );
            }
            assert_ne!(pixel(&mut h, size, r.x + 305., r.y + 130.), ink(p.bad));
            capture(&mut h, "drawing", size);
            let cache = h.app().pages.drawings.account.borrow().bytes;
            h.frame();
            assert_eq!(cache, h.app().pages.drawings.account.borrow().bytes);
            h.app_mut().pages.drawings.leave();
            h.frame();
            assert_eq!(pixel(&mut h, size, r.x + 25., r.y + 40.), ink(p.raised));
        }
    }
    #[cfg(not(target_os = "android"))]
    #[test]
    fn layer_index_reuses_unchanged_ink_forgets_removed_ids_and_rejects_partial_or_wrong_revisions()
    {
        use peersus_core::model::{LayerContent, LayerIndex};
        let (owner, mut commands) = super::super::tests::local_owner(drawing());
        let link = owner.link.as_ref().unwrap();
        let old = Arc::new(Layer {
            stamp: 3,
            paths: 0,
            shapes: vec![],
        });
        let prior = Arc::new(Set::from([
            ("keep".into(), old.clone()),
            ("forget".into(), old.clone()),
        ]));
        for result in [Some(4), Some(8), None] {
            let answer=link.executor().block_on(async {
                let requested=async {
                    assert!(commands.answer_next(|cmd|{
                        assert!(matches!(cmd,Command::LayerIndex{plugin:id} if id==plugin()));
                        Some(Ok(Reply::LayerIndex(LayerIndex{stamp:9,layers:vec![("keep".into(),3),("panel".into(),4)]})))
                    }).await);
                    assert!(commands.answer_next(|cmd|{
                        assert!(matches!(cmd,Command::FetchLayers{plugin:id,ids} if id==plugin()&&ids==["panel"]));
                        Some(Ok(Reply::Layers(result.map(|stamp|LayerContent{id:"panel".into(),stamp,shapes:vec![tile()]}).into_iter().collect())))
                    }).await);
                };
                tokio::time::timeout(Duration::from_secs(2),async{tokio::join!(fetch(link.client(),plugin(),9,prior.clone()),requested).0}).await.unwrap()
            });
            if result == Some(4) {
                let next = answer.unwrap();
                assert!(Arc::ptr_eq(&next["keep"], &old));
                assert!(!next.contains_key("forget"));
                assert_eq!(next["panel"].shapes, [tile()]);
            } else {
                assert!(answer.is_none());
            }
            assert!(prior.contains_key("forget"));
        }
    }
    #[test]
    fn drawing_quota_refuses_repeated_expansion_and_bad_paths_but_the_next_frame_is_usable() {
        let mut h = host(drawing(), DESKTOP);
        let tile = tile();
        let count = peersus_api::elements::MAX_LAYER_SHAPES;
        Arc::make_mut(&mut h.app_mut().pages.drawings.held).insert(
            "panel".into(),
            Arc::new(Layer {
                stamp: 4,
                paths: tile.path.len() * count,
                shapes: vec![tile; count],
            }),
        );
        let placements = vec![
            json!({"id":"panel","scale":1000000,"at":[4000000,4000000]});
            peersus_api::elements::MAX_PLACED
        ];
        h.advance(Duration::from_millis(16));
        replace(
            &mut h,
            node(json!({"k":"drawing","width":100,"height":100,"layers":placements})),
        );
        assert_eq!(h.app().pages.drawings.notice, Some(FULL));
        assert_eq!(
            h.app().pages.drawings.account.borrow().work[&plugin()].ops,
            MAX_OPERATIONS + 1
        );
        h.advance(Duration::from_millis(16));
        replace(&mut h, drawing());
        assert_eq!(h.app().pages.drawings.notice, None);
        let r = region(&h, Role::Group, "art");
        let green = ink(h.app().palette().good);
        assert_eq!(pixel(&mut h, DESKTOP, r.x + 80., r.y + 65.), green);
        for path in ["M0 0H1<path>", "M0 0H999999999V10Z", "Z"] {
            assert!(Parsed::read(path).is_none());
        }
    }
    #[test]
    fn the_host_can_resume_a_paused_drawing_without_resetting_the_guest() {
        use crate::render_budget::{LIMIT, SUSTAIN_WINDOWS, WINDOW};
        let mut h = host(drawing(), DESKTOP);
        for _ in 0..SUSTAIN_WINDOWS {
            {
                let mut a = h.app().pages.drawings.account.borrow_mut();
                a.budgets
                    .charge(&plugin(), LIMIT + Duration::from_millis(1));
            }
            h.advance(WINDOW);
            h.frame();
        }
        assert!(h.app().pages.drawings.paused);
        assert!(h.click_on(Role::Button, "Resume"));
        h.frame();
        assert!(!h.app().pages.drawings.paused);
        assert!(h.find(Role::Button, "Resume").is_none());
        let r = region(&h, Role::Group, "art");
        let green = ink(h.app().palette().good);
        assert_eq!(pixel(&mut h, DESKTOP, r.x + 80., r.y + 65.), green);
    }
}
