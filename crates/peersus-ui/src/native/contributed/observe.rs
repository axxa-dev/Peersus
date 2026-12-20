//! Visibility follows every clip, not just the page boundary. An interval needs an awake window,
//! not keyboard focus. A size observation follows the box, not the last input coordinate.
use super::super::canvas::Place;
use super::*;
use crate::link::Activity;
use tokio::sync::watch;
use xen::Redraw;

#[derive(Default)]
pub(super) struct Window {
    activity: Option<watch::Receiver<Activity>>,
    watch: Option<tokio::task::AbortHandle>,
    focus: Option<bool>,
    now: Option<Instant>,
    pub shown: bool,
    pub foreground: bool,
}

impl Drop for Window {
    fn drop(&mut self) {
        if let Some(task) = self.watch.take() {
            task.abort();
        }
    }
}

impl Pages {
    pub(in crate::native) fn focus_changed(&mut self, focused: bool) -> bool {
        self.window.focus.replace(focused) != Some(focused) && self.shown.is_some()
    }

    /// Supplied by the platform once; no lifecycle polling or independent animation clock.
    pub(in crate::native) fn activity(&mut self, activity: Option<watch::Receiver<Activity>>) {
        if let Some(task) = self.window.watch.take() {
            task.abort();
        }
        self.window.activity = activity;
    }
}

pub(super) fn milliseconds() -> u64 {
    static START: std::sync::LazyLock<Instant> = std::sync::LazyLock::new(Instant::now);
    START.elapsed().as_millis() as u64
}

impl Window {
    pub fn now(&self) -> Instant {
        self.now.unwrap_or_else(Instant::now)
    }
    pub fn update(&mut self, frame: &Frame<'_>, link: Option<&Link>, redraw: Option<Redraw>) {
        if self.watch.is_none()
            && let (Some(mut source), Some(link), Some(redraw)) =
                (self.activity.clone(), link, redraw)
        {
            self.watch = Some(
                link.executor()
                    .spawn(async move {
                        while source.changed().await.is_ok() {
                            redraw.request();
                        }
                        redraw.request();
                    })
                    .abort_handle(),
            );
        }
        let awake = self
            .activity
            .as_ref()
            .map_or(!cfg!(target_os = "android"), |source| {
                let state = source.borrow();
                state.screen_on && state.resumed && source.has_changed().is_ok()
            });
        self.now = Some(frame.scene.now());
        self.shown = frame.bounds.w > 0. && frame.bounds.h > 0. && awake;
        self.foreground = self.shown && self.focus != Some(false);
    }
}

#[derive(Default)]
struct Clock {
    cadence: u16,
    next: Option<Instant>,
    present: bool,
}

#[derive(Clone, Copy, Default)]
struct SizeSaid {
    last: Option<Place>,
    recent: [Option<(u32, u32)>; 4],
    returns: u8,
}

impl SizeSaid {
    /// A pure move is silent until input. Two returns to one of the last four sizes are enough
    /// to detect a guest changing its own layout in response to its measurements.
    fn wants(&mut self, bounds: Place, input: bool) -> bool {
        if let Some(last) = self.last {
            let size = (bounds.2, bounds.3);
            let before = (last.2, last.3);
            let repeated = self.recent.contains(&Some(size));
            if last == bounds || !input && (size == before || repeated && self.returns >= 2) {
                return false;
            }
            if size != before {
                self.returns = if repeated {
                    self.returns.saturating_add(1)
                } else {
                    0
                };
                self.recent.rotate_right(1);
                self.recent[0] = Some(before);
            }
        }
        self.last = Some(bounds);
        true
    }
}

/// Two placements can address the same measured template. When the copy painted last disappears,
/// the remaining copy must report its actual size again even if its own bounds never changed.
struct CopyOf {
    plugin: PluginId,
    page: Rc<str>,
    template: Rc<str>,
    redraw: Option<Redraw>,
}
struct Restore {
    needed: std::cell::Cell<bool>,
    redraw: Option<Redraw>,
}
type Key = (PluginId, Rc<str>, Rc<str>);
type Copies = HashMap<Key, Vec<std::rc::Weak<Restore>>>;
thread_local! { static COPIES: std::cell::RefCell<Copies> = Default::default(); }
struct Registration {
    key: Key,
    restore: Rc<Restore>,
}
impl Registration {
    fn new(address: &CopyOf, id: &Rc<str>, canvas: bool) -> Self {
        let page = if canvas {
            &address.page
        } else {
            &address.template
        };
        let key = (address.plugin.clone(), page.clone(), id.clone());
        let restore = Rc::new(Restore {
            needed: std::cell::Cell::new(false),
            redraw: address.redraw.clone(),
        });
        COPIES.with_borrow_mut(|copies| {
            copies
                .entry(key.clone())
                .or_default()
                .push(Rc::downgrade(&restore))
        });
        Self { key, restore }
    }
}
impl Drop for Registration {
    fn drop(&mut self) {
        let remaining = COPIES.try_with(|copies| {
            let mut copies = copies.borrow_mut();
            let other = copies.get_mut(&self.key)?;
            other.retain(|entry| {
                entry.strong_count() > 0 && !entry.ptr_eq(&Rc::downgrade(&self.restore))
            });
            let last = other.last().and_then(std::rc::Weak::upgrade);
            if last.is_none() {
                copies.remove(&self.key);
            }
            last
        });
        if let Ok(Some(restore)) = remaining {
            restore.needed.set(true);
            if let Some(redraw) = &restore.redraw {
                redraw.request();
            }
        }
    }
}

#[derive(Default)]
struct Measure {
    registration: Option<Registration>,
    said: SizeSaid,
    bounds: Place,
    metrics: Option<(Metrics, u16)>,
    retry: Option<Instant>,
    present: bool,
}

impl Measure {
    fn report(&mut self, id: &str, delivery: &mut Delivery, input: bool) {
        if !input && self.retry.is_some_and(|until| delivery.now() < until) {
            return;
        }
        let mut next = self.said;
        if !next.wants(self.bounds, input) {
            return;
        }
        let (x, y, width, height) = self.bounds;
        let event = match self.metrics {
            Some((metrics, padding)) => metrics.event(id.to_owned(), self.bounds, padding),
            None => Event::Size {
                id: id.to_owned(),
                x,
                y,
                width,
                height,
            },
        };
        if delivery.emit(event) {
            self.said = next;
            self.retry = None;
        } else {
            // A stalled owner must not cause another attempt on every animation frame.
            self.retry = delivery.now().checked_add(Duration::from_secs(1));
        }
    }
}

struct Visible {
    visible: bool,
    foreground: bool,
    present: bool,
    retry: Option<Instant>,
}

#[derive(Default)]
pub(super) struct Observers {
    address: Option<CopyOf>,
    clocks: HashMap<u16, Clock>,
    visibility: HashMap<Rc<str>, Visible>,
    measured: HashMap<Rc<str>, Measure>,
    pub back: Option<u16>,
    pub files: Option<u16>,
}

impl Observers {
    pub fn mount(&mut self, view: &View, plugin: &PluginId, page: &str, redraw: Option<Redraw>) {
        let template = view
            .plugins
            .iter()
            .find(|p| &p.id == plugin)
            .and_then(|plugin| {
                let pages = &plugin.manifest.contributions.pages;
                let request = pages.iter().find(|p| p.id == page && p.source.is_some())?;
                let mut matches = pages.iter().filter(|p| {
                    p.placement == Placement::Settings
                        && p.source == request.source
                        && p.surface == request.surface
                        && p.platforms == request.platforms
                        && p.capability == request.capability
                });
                let first = matches.next()?;
                matches.next().is_none().then_some(first.id.as_str())
            })
            .unwrap_or(page);
        self.address = Some(CopyOf {
            plugin: plugin.clone(),
            page: Rc::from(page),
            template: Rc::from(template),
            redraw,
        });
    }

    pub fn begin(&mut self) {
        self.back = None;
        self.files = None;
    }

    pub fn interval(
        &mut self,
        scene: &mut Scene<Action>,
        delivery: &mut Delivery,
        index: u16,
        id: &str,
        cadence: u16,
        enabled: bool,
    ) {
        let clock = self.clocks.entry(index).or_default();
        clock.present = true;
        if !enabled {
            clock.next = None;
            return;
        }
        let now = scene.now();
        let delay = Duration::from_millis(u64::from(cadence));
        if clock.next.is_none()
            || (cadence == clock.cadence && clock.next.is_some_and(|due| now >= due))
        {
            delivery.emit(Event::Tick {
                id: id.to_owned(),
                at: milliseconds(),
            });
            clock.next = now.checked_add(delay);
        } else if cadence != clock.cadence {
            // Replacing a running clock changes only its next deadline, not its first tick.
            clock.next = now.checked_add(delay);
        }
        clock.cadence = cadence;
        if let Some(next) = clock.next {
            scene.request_frame_in(next.saturating_duration_since(now));
        }
    }

    pub fn measure(
        &mut self,
        id: &Rc<str>,
        area: Rect,
        metrics: Option<(Metrics, u16)>,
        delivery: &mut Delivery,
    ) {
        let bounds = (
            (area.x * 1000.) as i32,
            (area.y * 1000.) as i32,
            (area.w * 1000.) as u32,
            (area.h * 1000.) as u32,
        );
        let measure = self.measured.entry(id.clone()).or_default();
        if measure.registration.is_none() || measure.metrics.is_some() != metrics.is_some() {
            measure.registration = self
                .address
                .as_ref()
                .map(|address| Registration::new(address, id, metrics.is_some()));
        }
        if measure.metrics != metrics
            || measure
                .registration
                .as_ref()
                .is_some_and(|r| r.restore.needed.replace(false))
        {
            measure.said = SizeSaid::default();
        }
        measure.present = true;
        measure.bounds = bounds;
        measure.metrics = metrics;
        measure.report(id, delivery, false);
    }

    pub fn before_input(&mut self, id: &str, delivery: &mut Delivery) {
        if let Some(measure) = self.measured.get_mut(id) {
            measure.report(id, delivery, true);
        }
    }

    pub fn visibility(
        &mut self,
        id: &Rc<str>,
        visible: bool,
        foreground: bool,
        delivery: &mut Delivery,
    ) {
        let last = self.visibility.entry(id.clone()).or_insert(Visible {
            visible: !visible,
            foreground,
            present: true,
            retry: None,
        });
        last.present = true;
        if last.retry.is_some_and(|until| delivery.now() < until)
            || last.visible == visible && last.foreground == foreground
        {
            return;
        }
        if delivery.emit(Event::Visibility {
            id: id.to_string(),
            visible,
            foreground,
        }) {
            last.visible = visible;
            last.foreground = foreground;
            last.retry = None;
        } else {
            last.retry = delivery.now().checked_add(Duration::from_secs(1));
        }
    }

    pub fn finish(&mut self, delivery: &mut Delivery) {
        self.measured
            .retain(|_, entry| std::mem::take(&mut entry.present));
        self.clocks
            .retain(|_, clock| std::mem::take(&mut clock.present));
        self.visibility.retain(|id, entry| {
            if std::mem::take(&mut entry.present) {
                return true;
            }
            delivery.emit(Event::Visibility {
                id: id.to_string(),
                visible: false,
                foreground: false,
            });
            false
        });
    }

    pub fn depart(&mut self, delivery: &mut Delivery) {
        for id in self.visibility.keys() {
            delivery.emit(Event::Visibility {
                id: id.to_string(),
                visible: false,
                foreground: false,
            });
        }
    }
}
