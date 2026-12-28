//! The interface drawn by Xen: one application for every platform, composed as a scene per frame.
//!
//! It owns no rule. What is shown comes from the owner's snapshot through [`View`], the words from `i18n`, the colours from
//! [`Palette`], the sizes and the shape of the window from `view::Form`; this module only places them and names what a press means.
mod canvas;
mod chrome;
pub(crate) use chrome::chord;
mod contributed;
mod flow;
mod fonts;
mod icons;
mod lent;
mod manage;
mod peers;
mod pictures;
mod receive;
mod room;
mod scrollbar;
use scrollbar::Viewport;
mod send;
mod settings;
mod shell;
mod transfers;

use crate::{
    Page, appearance_of, i18n,
    link::{Link, Offline, Session},
    theme::Palette,
    view::{self, View},
};
use peersus_api::contributions::Placement;
use peersus_core::{config::SettingsPatch, model::Command, peer::PeerId, plugins::PluginId};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use xen::{Event, Picture, Rect, Redraw, Render, Scene, Typeface, WindowCommand};

pub use chrome::window_options;

/// The window's opening size in logical pixels.
pub const INITIAL_WINDOW_SIZE: (f32, f32) = (1200., 780.);

/// What a press, a key or a wheel is addressed to. Equal values are the same thing from one frame to the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Chrome(chrome::Act),
    /// One of the places of the navigation.
    Open(Page),
    /// One of the window's own buttons.
    Window(WindowCommand),
    /// The page, to the wheel.
    PageScroll,
    Scrollbar(scrollbar::Bar),
    /// What is asked about a paired device, by identity across owner updates.
    Forget(u64),
    TestLink(u64),
    CloseTest(u64),
    NearbyOn,
    /// Something of an extension's page that takes input, by its place among the ones the frame painted.
    Element(u16),
    /// The place that names the extension page shown: it opens and closes the list of the others.
    Chooser,
    /// The extension page at this place among the ones the shared place can show.
    Choose(u16),
    /// Something of one part of the window, as that part names it.
    Send(send::Act),
    Receive(receive::Act),
    Peers(peers::Act),
    Transfers(transfers::Act),
    Settings(settings::Act),
    Manage(manage::Act),
    /// The window of a view another application lends, and what can be pressed in its place, by the number the view has here.
    Lent(u32, lent::Act),
}

/// A point belongs to one recipient; hovering and releasing use the same test.
enum FileTarget {
    Manage,
    Guest,
    Send,
}

/// A press stays with its record across frames. Resolve only unique matches at release.
fn identity(value: impl Hash) -> u64 {
    let mut hash = DefaultHasher::new();
    value.hash(&mut hash);
    hash.finish()
}

/// Borrow just these fields so an individual part can be mutably borrowed alongside its link.
fn link_of<'a>(session: &'a Option<Arc<Session>>, local: &'a Option<Link>) -> Option<&'a Link> {
    session
        .as_ref()
        .and_then(|s| s.link.as_ref().ok())
        .or(local.as_ref())
}

/// One part of the window with what it can reach outside itself, borrowed apart from each other.
macro_rules! part {
    ($app:ident,$part:ident) => {
        (&mut $app.$part, part!($app))
    };
    ($app:ident) => {
        room::Cx {
            view: $app.view.as_ref(),
            link: link_of(&$app.session, &$app.local),
            page: &mut $app.page,
            window: &mut $app.command,
            redraw: $app.redraw.as_ref(),
        }
    };
}

/// Compose the same window and fixture as a desktop demo without opening a display.
#[cfg(feature = "demo")]
pub fn demo_window(args: &[String]) -> Result<impl xen::Render, String> {
    let spec = crate::demo::parse(args)?;
    App::new(Session::demo(&spec)?)
}

/// The real window attached to the benchmark's disposable owner, never the desktop owner.
#[cfg(all(feature = "demo", target_os = "linux"))]
pub fn guest_window(socket: std::path::PathBuf) -> Result<impl xen::Render, String> {
    let session = Session::open_at(socket, Default::default(), None)?;
    App::new(session)
}

/// Opens the window on the running owner and returns when the window is closed.
#[cfg(not(target_os = "android"))]
pub fn run() -> Result<(), String> {
    let args = std::env::args_os()
        .skip(1)
        .map(|arg| {
            arg.into_string()
                .map_err(|_| "Unknown non-UTF-8 argument".to_owned())
        })
        .collect::<Result<Vec<_>, _>>()?;
    chrome::launch(args)
}

/// A producer publishes to its own queue first, then wakes the current window.
/// A Redraw is weak: the process can keep this slot between activity instances
/// without keeping a window alive. The first frame drains pre-mount arrivals.
#[derive(Default)]
pub struct WindowArrivals(std::sync::Mutex<Option<Redraw>>);

impl WindowArrivals {
    fn register(&self, redraw: Redraw) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(redraw);
    }

    pub fn notify(&self) {
        let redraw = self.0.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(redraw) = redraw {
            redraw.request();
        }
    }
}

/// The activity already owns the service. Only the local canvas transport reuses its client.
#[cfg(target_os = "android")]
pub fn run_activity(
    activity: xen::AndroidApp,
    socket: std::path::PathBuf,
    platform: crate::link::Platform,
    owner: &peersus_app::runtime::Client,
    arrivals: Arc<WindowArrivals>,
) -> Result<(), String> {
    fonts::prepare();
    let session = Session::open_at(socket, platform, Some(owner))?;
    let mut app = App::new(session)?;
    app.arrivals = Some(arrivals);
    let preference = app
        .view
        .as_ref()
        .map(|view| view.settings.renderer)
        .unwrap_or_default();
    xen::run_with_options(window_options(preference), app, activity)
}

/// The application's typeface (`crate::font`) at the weights the screens are written in: one file, moved along its weight axis.
pub(crate) struct Faces {
    pub(crate) regular: Typeface,
    pub(crate) bold: Typeface,
    emphasis: Typeface,
    pub(crate) mono: Typeface,
    /// Whether the system's fonts were asked for: once, by the first frame.
    system: bool,
    selection: std::cell::Cell<(Option<Action>, f32)>,
    /// The control somebody is at, whose sign opens.
    near: icons::Near,
    tips: std::cell::RefCell<xen_kit::TooltipState<Action>>,
    /// The field that is written in, where it was painted, for the place that scrolls around it.
    written: std::cell::Cell<Option<(Action, Rect)>>,
}

impl Faces {
    const DESKTOP_WEIGHT: u16 = 500;

    fn for_form(&mut self, form: view::Form) {
        let weight = if form == view::Form::Wide {
            Self::DESKTOP_WEIGHT
        } else {
            400
        };
        self.regular = self.regular.clone().weight(weight);
    }

    /// Every frame, before anything is measured: the system's face for a character this typeface lacks,
    /// and, the first time, its monospace for the small labels.
    pub(crate) fn begin<A>(&mut self, scene: &mut Scene<A>) {
        let Some(system) = fonts::system() else {
            return;
        };
        if !std::mem::replace(&mut self.system, true)
            && let Some(mono) = &system.mono
        {
            self.mono = mono.clone();
        }
        system.fallback.install(scene);
    }

    fn load() -> Result<Self, String> {
        // One face for the whole process: every window (the main one, an offer panel, a window opened again) shares its
        // bytes and its identity, so a line shaped for one window is not shaped and kept again for the next.
        static FACE: std::sync::OnceLock<Result<Typeface, &'static str>> =
            std::sync::OnceLock::new();
        let face = FACE
            .get_or_init(|| Typeface::embedded(crate::font::BYTES))
            .clone()
            .map_err(str::to_owned)?;
        let bold = face.clone().weight(700);
        Ok(Self {
            tips: Default::default(),
            written: Default::default(),
            selection: std::cell::Cell::new((None, 1.)),
            near: Default::default(),
            mono: face.clone().weight(600),
            system: false,
            regular: face.weight(Self::DESKTOP_WEIGHT),
            emphasis: bold.clone().italic(true),
            bold,
        })
    }
}

/// The window: where it reads from and what the person has open in it.
pub(crate) struct App {
    chrome: chrome::State,
    local: Option<Link>,
    /// The running owner; none for a window over a reading that is given to it (the screen tests).
    session: Option<Arc<Session>>,
    /// What the owner showed last, as the pages read it; nothing while there is no owner to ask.
    view: Option<View>,
    /// Set by the task that follows the owner: the next frame reads the snapshot again.
    stale: Arc<AtomicBool>,
    page: Page,
    command: Option<WindowCommand>,
    scroll: Viewport,
    faces: Faces,
    pictures: pictures::Pictures,
    redraw: Option<Redraw>,
    arrivals: Option<Arc<WindowArrivals>>,
    send: send::State,
    receive: receive::State,
    peers: peers::State,
    transfers: transfers::State,
    settings: settings::State,
    manage: manage::State,
    pages: contributed::Pages,
    /// The views of other applications on those pages, and the window of one of them if the host has that at hand.
    lent: lent::Lent,
    at: Option<Action>,
    /// The extension page the shared place shows once the person chose one; its first page until then.
    chosen: Option<(PluginId, String)>,
    /// Whether the list of the shared place's pages is open.
    choosing: bool,
}

impl App {
    pub(crate) fn new(session: Arc<Session>) -> Result<Self, String> {
        let view = session.link.as_ref().ok().map(first_view);
        Self::over(Some(session), view)
    }

    fn over(session: Option<Arc<Session>>, view: Option<View>) -> Result<Self, String> {
        let (page, tab) = session
            .as_ref()
            .and_then(|owner| owner.start)
            .or_else(|| crate::page_named(std::env::var("PEERSUS_PAGE").as_deref().unwrap_or("")))
            .unwrap_or((Page::Send, view::SettingsTab::default()));
        let mut settings = settings::State::default();
        settings.open(tab);
        let chrome = chrome::State::new(session.as_deref(), view.as_ref());
        Ok(Self {
            faces: Faces::load()?,
            pictures: pictures::Pictures::default(),
            redraw: None,
            arrivals: None,
            send: Default::default(),
            receive: Default::default(),
            peers: Default::default(),
            transfers: Default::default(),
            settings,
            chrome,
            local: None,
            manage: Default::default(),
            session,
            view,
            stale: Arc::new(AtomicBool::new(false)),
            page,
            command: None,
            scroll: Viewport::default(),
            pages: contributed::Pages::default(),
            lent: Default::default(),
            at: None,
            chosen: None,
            choosing: false,
        })
    }

    /// A window over one reading, with no owner behind it.
    #[cfg(test)]
    pub(crate) fn showing(view: View) -> Self {
        Self::over(None, Some(view)).expect("the embedded typeface is a font")
    }

    fn link(&self) -> Option<&Link> {
        link_of(&self.session, &self.local)
    }

    /// Why there is nothing to show, in words, when the owner cannot be asked.
    fn offline(&self) -> Option<&Offline> {
        if self.chrome.stopped {
            return Some(&Offline::NotRunning);
        }
        self.session.as_ref()?.link.as_ref().err()
    }

    /// Reads the owner's snapshot again when it changed since the last frame.
    fn follow(&mut self) {
        if !self.stale.swap(false, Ordering::AcqRel) {
            return;
        }
        let Some(snapshot) = self.link().map(|link| link.client().snapshot()) else {
            return;
        };
        let changed = match self.view.as_mut() {
            Some(view) => view::refresh(view, &snapshot),
            None => {
                let mut first = View::of(&snapshot);
                first.transfers_at_start = view::ids_at_start(&first.transfers);
                self.view = Some(first);
                true
            }
        };
        if changed {
            self.chrome.updated(self.view.as_ref());
        }
        self.follow_views();
        self.follow_pictures();
    }

    /// Takes in which views of other applications extensions name.
    fn follow_views(&mut self) {
        if let Some(view) = &self.view {
            self.lent.follow(&view.shown_views);
        }
    }

    /// Asks the owner for the pictures the view names that are not here yet.
    fn follow_pictures(&mut self) {
        let link = link_of(&self.session, &self.local);
        if let Some(view) = &self.view {
            self.pictures.follow(view, link);
            self.send.refreshed(view, link);
            self.receive.refreshed(view, link);
            self.peers.refreshed(view, link);
            self.transfers.refreshed(view, link);
            self.settings.refreshed(view, link);
            self.manage.refreshed(view, link);
        }
    }

    /// What the owner is asked to do when this is pressed. The devices are the ones the window showed when it was pressed.
    fn commands_of(&self, action: Action) -> Vec<Command> {
        let peer = |key| peers::known(self.view.as_ref()?, key).map(|d| PeerId(d.id.clone()));
        match action {
            Action::Forget(key) => peer(key)
                .map(|peer| Command::ForgetPeer { peer })
                .into_iter()
                .collect(),
            Action::TestLink(key) => peer(key).map_or_else(Vec::new, |peer| {
                vec![
                    Command::ClearLinkTest { peer: peer.clone() },
                    Command::TestLink { peer },
                ]
            }),
            Action::CloseTest(key) => peer(key)
                .map(|peer| Command::ClearLinkTest { peer })
                .into_iter()
                .collect(),
            Action::NearbyOn => vec![Command::PatchSettings {
                patch: Box::new(SettingsPatch {
                    nearby_send: Some(true),
                    ..Default::default()
                }),
            }],
            Action::Open(_)
            | Action::Chrome(_)
            | Action::Window(_)
            | Action::PageScroll
            | Action::Scrollbar(_)
            | Action::Element(_)
            | Action::Chooser
            | Action::Choose(_)
            | Action::Send(_)
            | Action::Receive(_)
            | Action::Peers(_)
            | Action::Transfers(_)
            | Action::Settings(_)
            | Action::Manage(_)
            | Action::Lent(..) => Vec::new(),
        }
    }

    fn palette(&self) -> Palette {
        let platform_dark = self
            .session
            .as_ref()
            .and_then(|session| *session.system_theme.borrow())
            .unwrap_or(true);
        match self.view.as_ref() {
            Some(view) => {
                if let Some(preview) = &self.chrome.preview {
                    return Palette::custom(preview);
                }
                let settings = &view.settings;
                let custom = (settings.theme == peersus_core::config::Theme::Custom)
                    .then_some(&settings.custom_theme);
                appearance_of(settings.theme, custom, platform_dark, settings.accent).0
            }
            None => Palette::of(peersus_core::config::Theme::System, platform_dark),
        }
    }

    fn language(&self) -> i18n::Language {
        self.view.as_ref().map_or(i18n::Language::ENGLISH, |view| {
            i18n::shown(&view.languages).language
        })
    }
}

/// The application's mark, decoded once.
pub(crate) fn mark() -> Option<Picture> {
    thread_local! {
        static MARK: std::cell::OnceCell<Option<Picture>> = const { std::cell::OnceCell::new() };
    }
    MARK.with(|mark| {
        mark.get_or_init(|| {
            crate::icon::mark_pixels().and_then(|(side, pixels)| Picture::rgba(side, side, pixels))
        })
        .clone()
    })
}

/// The first reading of the owner: what the record held when the window opened is the history (`view::ids_at_start`).
fn first_view(link: &Link) -> View {
    let mut first = View::of(&link.client().snapshot());
    first.transfers_at_start = view::ids_at_start(&first.transfers);
    first
}

impl Render for App {
    type Action = Action;

    fn mounted(&mut self, redraw: Redraw) {
        self.pages.canvases.mounted(redraw.clone());
        self.lent.mounted(redraw.clone());
        self.pictures.mounted(redraw.clone());
        self.redraw = Some(redraw.clone());
        if let Some(arrivals) = &self.arrivals {
            arrivals.register(redraw.clone());
        }
        if let Some(session) = &self.session {
            self.send.platform(&session.platform);
            self.receive.platform(&session.platform);
            self.manage.platform(&session.platform);
            self.transfers.platform(&session.platform);
            self.settings.platform(&session.platform);
            self.peers.platform(&session.platform);
            self.pages.activity(session.platform.activity.clone());
        }
        {
            let link = link_of(&self.session, &self.local);
            self.send.mounted(redraw.clone(), link);
            self.receive.mounted(redraw.clone(), link);
            self.peers.mounted(redraw.clone(), link);
            self.settings.mounted(redraw.clone(), link);
            self.manage.mounted(redraw.clone(), link);
        }
        self.follow_views();
        self.follow_pictures();
        self.mount_chrome(redraw);
    }

    /// Something is new: a snapshot, a picture, or what another application says of a view it lends.
    fn woken(&mut self) -> xen::Changed<Action> {
        self.lent.woken();
        xen::Changed::All
    }

    fn windows(&self, windows: &mut xen::Windows<Action>) {
        self.lent.windows(windows);
    }

    fn in_window(&mut self, window: Option<Action>) {
        self.at = window;
    }

    fn content(&mut self, window: Option<Action>) -> Option<&mut dyn Render<Action = Action>> {
        self.lent.content(window)
    }

    fn editor(&mut self) -> Option<(Action, &mut xen::Editor)> {
        if self.at.is_some() {
            return None;
        }
        if self.manage.modal() {
            return self
                .manage
                .editor()
                .map(|(act, editor)| (Action::Manage(act), editor));
        }
        if self.choosing || self.chrome.shielded() {
            return None;
        }
        let sheet = self.chrome.sheet();
        if let Some(tour) = &mut self.chrome.tour {
            return tour.editor();
        }
        if self.receive.modal() {
            return None;
        }
        if sheet {
            if self.manage.editor().is_some() {
                return self
                    .manage
                    .editor()
                    .map(|(act, editor)| (Action::Manage(act), editor));
            }
            return self
                .settings
                .editor()
                .map(|(act, editor)| (Action::Settings(act), editor));
        }
        // One field holds the keyboard at a time; the first part that has one answers.
        if self.send.editor().is_some() {
            return self
                .send
                .editor()
                .map(|(act, editor)| (Action::Send(act), editor));
        }
        if self.receive.editor().is_some() {
            return self
                .receive
                .editor()
                .map(|(act, editor)| (Action::Receive(act), editor));
        }
        if self.peers.editor().is_some() {
            return self
                .peers
                .editor()
                .map(|(act, editor)| (Action::Peers(act), editor));
        }
        if self.transfers.editor().is_some() {
            return self
                .transfers
                .editor()
                .map(|(act, editor)| (Action::Transfers(act), editor));
        }
        if self.settings.editor().is_some() {
            return self
                .settings
                .editor()
                .map(|(act, editor)| (Action::Settings(act), editor));
        }
        if self.manage.editor().is_some() {
            return self
                .manage
                .editor()
                .map(|(act, editor)| (Action::Manage(act), editor));
        }
        self.pages.editor()
    }

    fn key(&mut self, key: &xen::Keystroke) -> bool {
        if self.at.is_some() {
            // Whatever is typed into another application is typed there, this window's own strokes as well.
            return false;
        }
        self.chrome.activity(None);
        if matches!(
            key.key,
            xen::KeyValue::Named(xen::NamedKey::BrowserBack | xen::NamedKey::GoBack)
        ) {
            // Xen delivers system Back to the scene. A desktop keyboard navigation key
            // normally follows that same path, except while an editor owns navigation.
            #[cfg(not(target_os = "android"))]
            if self.editor().is_some() {
                return self.event(Action::Chrome(chrome::Act::Back), Event::Press);
            }
            return false;
        }
        if self.manage.modal() {
            let (manager, mut cx) = part!(self, manage);
            return manager.key(key, &mut cx);
        }
        if self.receive.modal() && self.chrome.tour.is_none() {
            let (receive, mut cx) = part!(self, receive);
            return receive.key(key, &mut cx);
        }
        if let Some(taken) = self.first_key(key) {
            return taken;
        }
        if let Some(taken) = self.editor_key(key) {
            return taken;
        }
        if self.settings.recording() {
            let (state, mut cx) = part!(self, settings);
            return state.key(key, &mut cx);
        }
        {
            let (state, mut cx) = part!(self, send);
            if state.key(key, &mut cx) {
                return true;
            }
        }
        {
            let (state, mut cx) = part!(self, receive);
            if state.key(key, &mut cx) {
                return true;
            }
        }
        {
            let (state, mut cx) = part!(self, transfers);
            if state.key(key, &mut cx) {
                return true;
            }
        }
        {
            let (state, mut cx) = part!(self, settings);
            if state.key(key, &mut cx) {
                return true;
            }
        }
        {
            let (state, mut cx) = part!(self, manage);
            if state.key(key, &mut cx) {
                return true;
            }
        }
        let link = link_of(&self.session, &self.local);
        self.pages.key(key, link) || self.root_key(key)
    }

    fn key_up(&mut self, key: &xen::Keystroke<'_>) -> bool {
        self.at.is_none() && self.settings.key_up(key)
    }

    fn gestures(&self) -> xen::Gestures {
        xen::Gestures::default()
            .hold(Duration::from_millis(view::HOLD_MS))
            .slop(view::TAP_SLOP)
    }

    fn ui_scale(&self, width: f32, _height: f32) -> f32 {
        if self.at.is_some() {
            return self.lent.scale();
        }
        self.chrome.scale(width, self.view.as_ref())
    }

    fn focus_changed(&mut self, focused: bool) -> bool {
        if let Some(Action::Lent(number, _)) = self.at {
            return self.lent.focus(number, focused);
        }
        self.lent.window_focused(focused);
        let (part, mut cx) = part!(self, send);
        let mut changed = part.focus(focused, &mut cx);
        let (part, mut cx) = part!(self, settings);
        changed |= part.focus(focused, &mut cx);
        let (part, mut cx) = part!(self, manage);
        changed |= part.focus(focused, &mut cx);
        changed |= self.pages.focus_changed(focused);
        self.focus_window(focused) || changed
    }

    fn renderer_changed(&mut self, status: xen::RendererStatus) {
        if self.at.is_some() {
            return;
        }
        self.settings.renderer_changed(&status);
        self.chrome.renderer = Some(status);
    }

    fn take_renderer_change(&mut self) -> Option<xen::Renderer> {
        self.chrome.change.take_if(|_| self.at.is_none())
    }

    fn native_ime(&self) -> bool {
        cfg!(target_os = "android")
    }

    fn frame_started(&mut self) {
        if self.at.is_none() {
            self.chrome.frame_started();
        }
    }
    fn frame_finished(&mut self) {
        if self.at.is_none() {
            self.chrome.frame_finished();
        }
    }

    fn window_changed(&mut self, state: &xen::WindowState) -> bool {
        if self.at.is_some() {
            return false;
        }
        self.lent.window_changed(state);
        self.report_window(state)
    }

    fn observe_press(&mut self, _: xen::Pointer, point: (f32, f32), _: Duration) -> bool {
        if self.at.is_some() {
            return false;
        }
        // The down has already been routed. Never activate a control here:
        // its own Press, if any, is delivered on release.
        self.chrome.observe_press(point);
        self.settings.observe_press();
        self.lent.observe_press();
        true
    }

    fn touch(&mut self, touch: &xen::Touch) -> bool {
        use peersus_api::elements::PointerPhase;
        use xen::TouchPhase;
        if self.at.is_some() {
            return false;
        }
        let phase = match touch.phase {
            TouchPhase::Start => PointerPhase::Down,
            TouchPhase::Move => PointerPhase::Move,
            TouchPhase::End => PointerPhase::Up,
            TouchPhase::Cancel => PointerPhase::Cancel,
        };
        self.raw_touch(
            touch.id as u64,
            phase,
            touch.point,
            touch.time.as_millis() as u64,
        )
    }

    fn files_hovered(&mut self, hover: Option<xen::FileHover>) -> bool {
        if self.at.is_some() {
            return false;
        }
        let target = hover.and_then(|h| self.file_target(h.point));
        self.manage.drop_point(
            hover
                .filter(|_| matches!(target, Some(FileTarget::Manage)))
                .map(|h| h.point),
        );
        target.is_some()
    }

    fn files_dropped(&mut self, paths: &[std::path::PathBuf], point: (f32, f32)) -> bool {
        if self.at.is_some() {
            return false;
        }
        let taken = self.drop_files(paths, point);
        self.manage.drop_point(None);
        taken
    }

    fn take_window_command(&mut self) -> Option<WindowCommand> {
        if let Some(Action::Lent(number, _)) = self.at {
            return self.lent.window_command(number);
        }
        self.command.take()
    }

    fn event(&mut self, target: Action, event: Event) -> bool {
        // These two ordinary hits also name scroll regions. Only a drag that
        // actually started on their scrollbar can grab the thumb.
        if matches!(event, Event::Drag(_))
            && matches!(
                target,
                Action::Chooser | Action::Chrome(chrome::Act::NoticesScroll)
            )
        {
            return false;
        }
        let target = target.content();
        if let Action::Lent(number, act) = target {
            if event == Event::Press {
                self.chrome.activity(Some(target));
            }
            return self.lent.event(number, act, event);
        }
        if matches!(
            event,
            Event::Press | Event::Secondary { .. } | Event::Hold { .. }
        ) {
            self.faces.tips.get_mut().dismiss();
        }
        if matches!(
            (target, event),
            (Action::Chrome(chrome::Act::Back), Event::Press)
        ) {
            return self.back(true);
        }
        if self.manage.modal() {
            if let Action::Manage(act) = target {
                let (manager, mut cx) = part!(self, manage);
                return manager.event(act, event, &mut cx);
            }
            return false;
        }
        if let Event::Wheel {
            point,
            delta,
            precise,
            ..
        } = event
        {
            return self.wheel_at(target, point, delta, precise);
        }
        if matches!(
            event,
            Event::Press
                | Event::Secondary { .. }
                | Event::Hold { .. }
                | Event::Drag(xen::Drag {
                    phase: xen::DragPhase::Start,
                    ..
                })
        ) {
            self.chrome.activity(Some(target));
        }
        if self.chrome.tour.is_some() && !matches!(target, Action::Window(_)) {
            return self.tour_event(target, event);
        }
        if self.receive.modal() && !matches!(target, Action::Receive(_)) {
            return false;
        }
        if let Action::Chrome(act) = target {
            return self.chrome_event(act, event);
        }
        let page_before = self.page;
        let handled = self.page_event(target, event);
        self.wishes();
        if page_before != self.page {
            self.changed_page();
        }
        handled
    }

    fn render(&mut self, scene: &mut Scene<Action>, bounds: Rect) -> Option<Duration> {
        if self.at.is_some() {
            // The one it was lent by paints there, and nobody once that is over.
            return None;
        }
        self.faces.begin(scene);
        let covered = self.input_blocked() || self.chrome.sheet();
        self.lent.begin(scene.ui_scale, covered);
        self.compose(scene, bounds);
        if scene.key_target(xen::Key::Back).is_none() {
            scene.on_key(xen::Key::Back, Action::Chrome(chrome::Act::Back));
        }
        // The probe turns a wheel over the actual page. Most pages own a scroll
        // position of their own; editing the root list would leave them still.
        if let Some(by) = self.chrome.probe_frame(scene, &mut self.command)
            && let Some(target) =
                scene.scroll_target(bounds.x + bounds.w / 2., bounds.y + bounds.h / 2.)
            && self.event(target, Event::Scroll(by))
        {
            scene.request_frame_in(Duration::ZERO);
        }
        None
    }
}

impl App {
    fn file_target(&self, point: (f32, f32)) -> Option<FileTarget> {
        if self.view.is_none()
            || self.chrome.practice
            || self.input_blocked()
            || !self.chrome.inside.contains(point.0, point.1)
        {
            return None;
        }
        if self.chrome.sheet() || self.page == Page::Settings {
            if self.manage.drop_wanted(point) {
                return Some(FileTarget::Manage);
            }
        } else if matches!(self.page, Page::Contributed(_) | Page::Extensions)
            && self.pages.drop_wanted(self.link())
        {
            return Some(FileTarget::Guest);
        }
        Some(FileTarget::Send)
    }

    fn drop_files(&mut self, paths: &[std::path::PathBuf], point: (f32, f32)) -> bool {
        if paths.is_empty() {
            return false;
        }
        match self.file_target(point) {
            None => return false,
            Some(FileTarget::Manage) => {
                self.manage.drop_point(Some(point));
                let (manage, mut cx) = part!(self, manage);
                if manage.dropped(paths, &mut cx) {
                    return true;
                }
            }
            Some(FileTarget::Guest) => {
                let (pages, mut cx) = part!(self, pages);
                if pages.dropped(paths, &mut cx) {
                    return true;
                }
            }
            Some(FileTarget::Send) => {}
        }
        let (send, mut cx) = part!(self, send);
        let accepted = send.dropped(paths, &mut cx);
        if accepted {
            self.navigate(Page::Send);
        }
        accepted
    }

    fn input_blocked(&self) -> bool {
        self.chrome.tour.is_some()
            || self.chrome.stopped
            || self.manage.modal()
            || self.receive.modal()
            || self.choosing
            || self.chrome.shielded()
    }

    fn raw_touch(
        &mut self,
        id: u64,
        phase: peersus_api::elements::PointerPhase,
        point: (f32, f32),
        now_ms: u64,
    ) -> bool {
        use peersus_api::elements::PointerPhase;
        if self.input_blocked() {
            self.chrome.fingers.clear();
            return false;
        }
        // Only the origin is tested. A corner or floating control moving over
        // an existing capture must not steal its move or release.
        if phase == PointerPhase::Down
            && (self.chrome.in_piece(point)
                || self.settings.search_covers(point)
                || (!self.chrome.sheet()
                    && self
                        .peers
                        .prompt
                        .is_some_and(|r| r.contains(point.0, point.1))))
        {
            return false;
        }
        let claimed = if self.chrome.sheet() || self.page == Page::Settings {
            self.manage.raw_touch(id, phase, point)
        } else if matches!(self.page, Page::Contributed(_) | Page::Extensions) {
            let (pages, cx) = part!(self, pages);
            pages.raw_touch(id, phase, point, cx.link)
        } else {
            false
        };
        if claimed || self.chrome.sheet() {
            self.chrome.fingers.clear();
            return claimed;
        }
        let fingers = &mut self.chrome.fingers;
        match phase {
            PointerPhase::Down => {
                fingers.went_down(id, point, now_ms);
            }
            PointerPhase::Move => fingers.moved(id, point, now_ms),
            PointerPhase::Cancel => fingers.cancelled(id),
            PointerPhase::Up => {
                fingers.moved(id, point, now_ms);
                if fingers.went_up(id, now_ms)
                    && self.chrome.form.settings_places_come_from_the_top()
                    && self
                        .view
                        .as_ref()
                        .is_some_and(|v| v.settings.two_finger_settings)
                {
                    fingers.clear();
                    return self.chrome_event(chrome::Act::Gear, Event::Press);
                }
            }
        }
        false
    }

    fn wheel_at(
        &mut self,
        target: Action,
        point: (f32, f32),
        delta: (f32, f32),
        precise: bool,
    ) -> bool {
        if self.input_blocked() {
            return false;
        }
        match target {
            Action::Manage(act) if self.chrome.sheet() || self.page == Page::Settings => {
                self.manage.wheel_at(act, point, delta, precise)
            }
            Action::Element(index) if !self.chrome.sheet() => {
                let (pages, cx) = part!(self, pages);
                pages.wheel(index, point, delta, precise, cx.link)
            }
            _ => false,
        }
    }
    /// Once a part has the editor, nobody else sees the text, including type-to-search.
    /// Returning false lets Xen deliver it directly to the same editor.
    fn editor_key(&mut self, key: &xen::Keystroke<'_>) -> Option<bool> {
        let (owner, _) = self.editor()?;
        macro_rules! route {
            ($part:ident) => {{
                let (state, mut cx) = part!(self, $part);
                state.key(key, &mut cx)
            }};
        }
        let taken = match owner {
            Action::Send(_) => route!(send),
            Action::Receive(_) => route!(receive),
            Action::Transfers(_) => route!(transfers),
            Action::Settings(_) => route!(settings),
            Action::Manage(_) => route!(manage),
            Action::Element(_) => self.pages.key(key, link_of(&self.session, &self.local)),
            _ => false,
        };
        let mods = key.modifiers;
        Some(
            taken
                || (mods.control() || mods.meta() || mods.alt())
                    && key.text.is_none()
                    && self.root_key(key),
        )
    }
    fn sheet_key(&mut self, key: &xen::Keystroke<'_>) -> bool {
        if let Some(taken) = self.editor_key(key) {
            return taken;
        }
        let mut page = Page::Settings;
        let (settings, mut cx) = part!(self, settings);
        cx.page = &mut page;
        if settings.key(key, &mut cx) {
            return true;
        }
        let (manage, mut cx) = part!(self, manage);
        cx.page = &mut page;
        manage.key(key, &mut cx)
    }
    fn part_back(&mut self) -> bool {
        let (manager, mut cx) = part!(self, manage);
        if manager.back(&mut cx) {
            return true;
        }
        if self.receive.modal() {
            let (receive, mut cx) = part!(self, receive);
            return receive.back(&mut cx);
        }
        if self.chrome.sheet() || self.page == Page::Settings {
            let (settings, mut cx) = part!(self, settings);
            if settings.back(&mut cx) {
                return true;
            }
        }
        let (receive, mut cx) = part!(self, receive);
        if receive.back(&mut cx) {
            return true;
        }
        if self.chrome.sheet() {
            return false;
        }
        if matches!(self.page, Page::Contributed(_) | Page::Extensions) {
            let (pages, mut cx) = part!(self, pages);
            return pages.back(&mut cx);
        }
        let (send, mut cx) = part!(self, send);
        send.back(&mut cx)
    }
    fn bound_offer(&mut self, action: peersus_core::bindings::AppAction) -> bool {
        let (receive, mut cx) = part!(self, receive);
        receive.bound(action, &mut cx)
    }
    fn settle_parts(&mut self) {
        if self.chrome.tour.is_some() || self.chrome.stopped {
            return;
        }
        let before = self.page;
        let (send, mut cx) = part!(self, send);
        send.settled(&mut cx);
        let (receive, mut cx) = part!(self, receive);
        receive.settled(&mut cx);
        let (peers, mut cx) = part!(self, peers);
        peers.settled(&mut cx);
        if before != self.page {
            self.changed_page();
        }
        self.send.page(self.page);
        self.receive.page(self.page);
        self.transfers.page(self.page);
        let shown = if self.chrome.sheet() {
            Page::Settings
        } else {
            self.page
        };
        self.settings.page(shown);
        self.peers.page(shown);
        self.wishes();
    }

    fn wishes(&mut self) {
        let mut replay = false;
        for wish in self.settings.wishes() {
            match wish {
                settings::Wish::Tutorial => replay = true,
                settings::Wish::Manage(target) => self.manage.jump(target),
            }
        }
        if replay {
            self.restart_tutorial();
        }
        for receive::Wish::Notice(words) in self.receive.wishes() {
            self.chrome.notice(words);
        }
    }
    fn page_event(&mut self, target: Action, event: Event) -> bool {
        match (target, event) {
            (Action::Open(page), Event::Press) => {
                self.navigate(page);
                true
            }
            (
                Action::Chooser,
                event @ (Event::Scroll(_) | Event::Drag(_) | Event::Hover { .. }),
            ) => self.pages.chooser_scroll(event),
            (Action::Chooser, Event::Press) => {
                self.choosing = !self.choosing;
                true
            }
            (Action::Choose(index), Event::Press) => {
                self.choosing = false;
                let chosen = self.view.as_ref().and_then(|view| {
                    let pages = crate::navigation::pages_here(view, Placement::Primary);
                    let (plugin, page) = pages.get(usize::from(index))?;
                    Some((plugin.id.clone(), page.id.clone()))
                });
                if chosen.is_some() {
                    self.chosen = chosen;
                    self.scroll = Viewport::default();
                }
                true
            }
            (Action::Window(command), Event::Press) => {
                *part!(self).window = Some(command);
                true
            }
            (Action::PageScroll, event) => self.scroll.input(event),
            (Action::Scrollbar(scrollbar::Bar::Guest(instance, index, axis)), event) => {
                match instance {
                    Some(instance) => self.manage.guest_bar(instance, index, axis, event),
                    None => self.pages.bar(index, axis, event),
                }
            }
            (Action::Send(act), event) => {
                let (state, mut cx) = part!(self, send);
                state.event(act, event, &mut cx)
            }
            (Action::Receive(act), event) => {
                let (state, mut cx) = part!(self, receive);
                state.event(act, event, &mut cx)
            }
            (Action::Peers(act), event) => {
                let (state, mut cx) = part!(self, peers);
                state.event(act, event, &mut cx)
            }
            (Action::Transfers(act), event) => {
                let (state, mut cx) = part!(self, transfers);
                state.event(act, event, &mut cx)
            }
            (Action::Settings(act), event) => {
                let (state, mut cx) = part!(self, settings);
                state.event(act, event, &mut cx)
            }
            (Action::Manage(act), event) => {
                let (state, mut cx) = part!(self, manage);
                state.event(act, event, &mut cx)
            }
            (Action::Element(index), event) => {
                let link = link_of(&self.session, &self.local);
                self.pages.event(index, event, link)
            }
            (action, Event::Press) => {
                let commands = self.commands_of(action);
                let asked = !commands.is_empty();
                let cx = part!(self);
                for command in commands {
                    cx.ask(command);
                }
                asked
            }
            _ => false,
        }
    }

    fn compose(&mut self, scene: &mut Scene<Action>, bounds: Rect) {
        self.prepare(scene, bounds);
        self.settle_parts();
        let (palette, language) = (self.palette(), self.language());
        let form = self.chrome.form;
        let bounds = self.chrome.inside;
        let offline = self.offline().map(|offline| offline.words(language));
        if !self.manage.modal() && self.paint_tour(scene, palette, language) {
            return;
        }
        let view = self.view.as_ref().filter(|_| offline.is_none());
        let guests = contributed::Guests {
            pages: &mut self.pages,
            lent: &mut self.lent,
            link: link_of(&self.session, &self.local),
            // A canvas is drawn for the pixels it will cover, whatever the window's scale and zoom.
            metrics: canvas::metrics(f64::from(scene.system_scale * scene.ui_scale), palette),
        };
        shell::Frame {
            scene,
            palette,
            language,
            form,
            reduced: view.is_some_and(|view| view.settings.reduced_motion),
            bounds,
            faces: &self.faces,
            pictures: &self.pictures,
        }
        .paint(
            self.page,
            view,
            offline,
            &mut self.scroll,
            guests,
            shell::Shared {
                chosen: &self.chosen,
                choosing: self.choosing,
            },
            room::Rooms {
                chrome: &mut self.chrome,
                send: &mut self.send,
                receive: &mut self.receive,
                peers: &mut self.peers,
                transfers: &mut self.transfers,
                settings: &mut self.settings,
                manage: &mut self.manage,
            },
        );
    }
}

#[cfg(test)]
mod tests;
