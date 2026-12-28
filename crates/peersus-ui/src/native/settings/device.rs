//! Device identity, platform consents, sizing, transfers and updates. Only portable preferences
//! cross the clipboard, and only the bounded pixels of a selected picture reach the owner.
use super::{
    Act as PageAct, Field, Fields, Flow, Frame, Job, Preference, State, action, icons, ink, patch,
};
use crate::native::scrollbar::Viewport;
use crate::{
    avatar_file, i18n,
    link::{self, Link, ManagedUpdateAction, ManagedUpdateState, Platform},
    native::{receive::CodeScan, room::Cx},
    qr,
    view::{self, View},
};
use peersus_core::{
    Settings,
    config::{
        MAX_SETTINGS_BYTES, NoticePlace, PortableSettings, SaveFolderChange, SettingsFileError,
        SettingsPatch, UpdateChannel,
    },
    model::Command,
    nearby,
};
use std::time::{Duration, Instant};
use xen::{
    Align, Description, DragPhase, Element, Event, Gradient, GradientStop, KeyValue, Keystroke,
    NamedKey, Rect, Redraw, Role, Value,
};
use xen_kit::{PopupPlacement, PopupSide, motion::Marker};

/// The sizes the owner accepts (see `Settings::validate`), as the end points of the slider, and the maths between a place on it and a size.
pub struct Percent;

impl Percent {
    /// The smallest size, as a scale (0.75 is 75 %).
    pub const MIN: f32 = 0.75;
    /// The largest size, as a scale (2.0 is 200 %).
    pub const MAX: f32 = 2.0;
    /// The size that is no change, and what Reset goes back to.
    pub const NORMAL: f32 = 1.0;
    /// The smallest move of the slider, in percent of a size (a step of 5 %): fine enough to be any size, coarse enough to be easy to land on.
    pub const STEP: f32 = 0.05;
    /// The narrowest window, in logical pixels, that every screen is made and laid out for. A larger
    /// interface is a window with fewer logical pixels across, so on a phone a large size can make it narrower than this: the
    /// header's pieces then lie on each other and words are cut. Such a size is not offered there (see [`Self::largest`]).
    pub const NARROWEST: f32 = 300.;

    /// The place on the slider (0 to 100) of `scale`, on a slider whose left end is the smallest size and whose right end is `top`
    /// (the largest this window holds, [`Self::largest`]); a size outside the two is held at the nearer end, so the slider can always
    /// show what it is given.
    pub fn place(scale: f32, top: f32) -> f64 {
        let scale = if scale.is_finite() {
            scale
        } else {
            Self::NORMAL
        };
        f64::from(((scale - Self::MIN) / (top - Self::MIN)).clamp(0., 1.) * 100.)
    }

    /// The size at `place` (0 to 100) on a slider that ends at `top`, snapped to a step so that "100 %" is exactly 1.0 and not
    /// 0.9999, and kept inside the slider.
    pub fn scale(place: f64, top: f32) -> f32 {
        let raw = Self::MIN + (top - Self::MIN) * (place.clamp(0., 100.) as f32 / 100.);
        let snapped = (raw / Self::STEP).round() * Self::STEP;
        // Rounded to hundredths: a multiple of a step in floating point is not exactly the number it names.
        ((snapped * 100.).round() / 100.).clamp(Self::MIN, top)
    }

    /// The size as a whole percentage, for the words next to the slider.
    pub fn percent(scale: f32) -> u32 {
        (scale * 100.).round().max(0.) as u32
    }

    /// The largest size a window `width_at_normal` logical pixels across at 100 % can be drawn at and stay at least
    /// [`Self::NARROWEST`] wide, down to a step, and never less than the normal size nor more than [`Self::MAX`]. A width not known
    /// yet (no layout so far, or not a number) holds back nothing, so a window does not open smaller than the size that was saved.
    pub fn largest(width_at_normal: f32) -> f32 {
        if !(width_at_normal.is_finite() && width_at_normal > 0.) {
            return Self::MAX;
        }
        // A hair over the quotient, so that a width of exactly 1.1 × NARROWEST is 1.1 and not 1.05 by a rounding.
        let steps = (width_at_normal / Self::NARROWEST / Self::STEP + 1e-4).floor();
        ((steps * Self::STEP * 100.).round() / 100.).clamp(Self::NORMAL, Self::MAX)
    }
}

/// What the section has to say after an action. A value and not a text, so that it is said in the language in use when it is
/// shown, and so that what reads a file on another thread needs no language.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Note {
    Copied,
    NotCopied,
    Saved,
    NotSaved,
    NothingPasted,
    NotOpened,
    NotRead,
    File(SettingsFileError),
    Applied,
    Kept,
}

impl Note {
    fn text(self) -> &'static str {
        match self {
            Note::Copied => "Settings copied. Paste them on the other device.",
            Note::NotCopied => "The settings could not be copied.",
            Note::Saved => "Settings saved to a file.",
            Note::NotSaved => "The settings file could not be saved.",
            Note::NothingPasted => "There is no text on the clipboard.",
            Note::NotOpened => "The settings file could not be opened.",
            Note::NotRead => "The settings file could not be read.",
            Note::File(error) => error.words(),
            Note::Applied => "Settings applied.",
            Note::Kept => "Nothing was changed.",
        }
    }

    fn bad(self) -> bool {
        matches!(
            self,
            Note::NotCopied
                | Note::NotSaved
                | Note::NothingPasted
                | Note::NotOpened
                | Note::NotRead
                | Note::File(_)
        )
    }
}

/// A settings file, read from where it is, no further than a settings file can be.
fn read_file(file: std::fs::File) -> Result<PortableSettings, Note> {
    use std::io::Read;
    let mut bytes = Vec::new();
    file.take(MAX_SETTINGS_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Note::NotRead)?;
    PortableSettings::from_document(&bytes).map_err(Note::File)
}

pub(crate) fn nearby_trouble_words(trouble: peersus_core::nearby::Trouble) -> &'static str {
    use peersus_core::nearby::Trouble;
    match trouble {
        Trouble::NoRadio => {
            "This device has no Bluetooth that can be used to find devices brought near."
        }
        Trouble::Off => "Bluetooth is off. Turn it on to find devices brought near.",
        Trouble::NotAllowed => {
            "The system does not let this program use Bluetooth to find devices brought near."
        }
        Trouble::Failed => "Bluetooth refused. It is asked again by itself.",
        Trouble::ListenOnly => {
            "This system lets this device find devices brought near but not be found by them."
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Act {
    SaveName,
    ChoosePicture,
    RemovePicture,
    Language,
    MenuScroll,
    PickLanguage(usize),
    Dismiss,
    Scale(bool),
    ResetScale(bool),
    Separate,
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    Startup,
    Notifications,
    Overlay,
    Battery,
    Provider,
    Service(usize),
    ServiceSwitch(usize),
    Place(NoticePlace),
    Camera(usize),
    Scan,
    StopScan,
    Measure,
    Distance(i16),
    Folder,
    ClearFolder,
    Update(view::UpdateAction),
    Channel(UpdateChannel),
    Store(ManagedUpdateAction),
    StoreLink,
    Direction(bool),
    Copy,
    Paste,
    SaveAs,
    Load,
    Apply,
    Cancel,
}

fn id(act: Act) -> super::Action {
    action(PageAct::Device(act))
}

#[derive(Default)]
struct CopySettings {
    importing: bool,
    changed: Option<Instant>,
    marker: Marker,
    pending: Option<PortableSettings>,
    answer: Job<Option<Transfer>>,
    note: Option<Note>,
    refused: Option<String>,
}

enum Transfer {
    Read(Result<Box<PortableSettings>, Note>),
    Applied(Result<(), String>),
    Saved(Note),
}

impl CopySettings {
    fn finish(&mut self, answer: Transfer) {
        self.refused = None;
        match answer {
            Transfer::Read(result) => match result {
                Ok(settings) => {
                    self.pending = Some(*settings);
                    self.note = None;
                }
                Err(note) => {
                    self.pending = None;
                    self.note = Some(note);
                }
            },
            Transfer::Applied(Ok(())) => {
                self.pending = None;
                self.note = Some(Note::Applied);
            }
            Transfer::Applied(Err(reason)) => self.refused = Some(reason),
            Transfer::Saved(note) => self.note = Some(note),
        }
    }
}

/// One file from the system picker. Release every other descriptor in this batch, including any
/// further batches supplied by a provider in response to a single-file request.
async fn picked(picker: link::FilePicker) -> Result<Option<std::fs::File>, ()> {
    picker.picked.opened();
    (picker.open)(false);
    let mut batches = link::await_picked(
        picker.picked.clone(),
        link::LOOK_EVERY,
        link::PICKER_PATIENCE,
    );
    let mut file = None;
    let mut refused = false;
    while let Some(taken) = batches.recv().await {
        if file.is_none()
            && let Some((used, rest)) = view::picture_choice(&taken.files)
        {
            picker.picked.release(&rest);
            file = picker.picked.take_file(used.0);
            refused |= file.is_none();
        } else {
            picker.picked.release(&taken.files);
        }
        refused |= taken.refused > 0;
        if !taken.still_open {
            break;
        }
    }
    if refused && file.is_none() {
        Err(())
    } else {
        Ok(file)
    }
}

async fn load_settings(
    link: Link,
    picker: Option<link::FilePicker>,
    language: i18n::Language,
) -> Option<Transfer> {
    let result = if let Some(picker) = picker {
        match picked(picker).await {
            Ok(Some(file)) => link
                .blocking(move || read_file(file))
                .await
                .unwrap_or(Err(Note::NotRead)),
            Err(()) => Err(Note::NotOpened),
            Ok(None) => return None,
        }
    } else {
        #[cfg(not(target_os = "android"))]
        {
            let file = rfd::AsyncFileDialog::new()
                .add_filter(i18n::translate(language, "Peersus settings"), &["json"])
                .pick_file()
                .await?;
            let path = file.path().to_owned();
            link.blocking(move || {
                std::fs::File::open(path)
                    .map_err(|_| Note::NotOpened)
                    .and_then(read_file)
            })
            .await
            .unwrap_or(Err(Note::NotRead))
        }
        #[cfg(target_os = "android")]
        {
            let _ = language;
            Err(Note::NotOpened)
        }
    };
    Some(Transfer::Read(result.map(Box::new)))
}

async fn save_settings(
    link: Link,
    saver: Option<link::DocumentSaver>,
    document: String,
    language: i18n::Language,
) -> Option<Transfer> {
    const NAME: &str = "peersus-settings.json";
    let saved = if let Some(saver) = saver {
        match (saver.0)(NAME.to_owned(), document.into_bytes()).await {
            Ok(false) => return None,
            Ok(true) => true,
            Err(_) => false,
        }
    } else {
        #[cfg(not(target_os = "android"))]
        {
            let file = rfd::AsyncFileDialog::new()
                .set_file_name(NAME)
                .add_filter(i18n::translate(language, "Peersus settings"), &["json"])
                .save_file()
                .await?;
            let path = file.path().to_owned();
            matches!(
                link.blocking(move || std::fs::write(path, document)).await,
                Ok(Ok(()))
            )
        }
        #[cfg(target_os = "android")]
        {
            let _ = (language, link);
            false
        }
    };
    Some(Transfer::Saved(if saved {
        Note::Saved
    } else {
        Note::NotSaved
    }))
}

async fn picture(
    link: Link,
    picker: Option<link::FilePicker>,
    language: i18n::Language,
) -> Option<Result<(), &'static str>> {
    let result = if let Some(picker) = picker {
        match picked(picker).await {
            Ok(Some(file)) => link.blocking(move || avatar_file::read_file(file)).await,
            Ok(None) => return None,
            Err(()) => return Some(Err("That picture could not be kept; try again.")),
        }
    } else {
        #[cfg(not(target_os = "android"))]
        {
            let file = rfd::AsyncFileDialog::new()
                .set_title(i18n::translate(
                    language,
                    "Choose a profile picture (PNG or JPEG)",
                ))
                .pick_file()
                .await?;
            let path = file.path().to_owned();
            link.blocking(move || avatar_file::read(&path)).await
        }
        #[cfg(target_os = "android")]
        {
            let _ = language;
            return Some(Err("This phone has no way to choose a picture here."));
        }
    };
    Some(match result {
        Ok(Ok(picture)) => link
            .client()
            .command(Command::SetProfilePicture { picture })
            .await
            .map(|_| ())
            .map_err(|_| "That picture could not be kept; try again."),
        Ok(Err(reason)) => Err(reason.words()),
        Err(_) => Err("That picture could not be read."),
    })
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
#[derive(Default)]
struct Startup {
    status: Option<Result<peersus_app::service::Status, String>>,
    note: Option<String>,
    answer: Job<(Result<peersus_app::service::Status, String>, Option<String>)>,
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
impl Startup {
    fn pending(status: &peersus_app::service::Status) -> bool {
        #[cfg(target_os = "macos")]
        {
            status.requires_approval
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = status;
            false
        }
    }

    fn update(&mut self, link: &Link, redraw: Option<&Redraw>, toggle: bool) {
        if self.answer.busy() || link.external_input_error().is_some() {
            return;
        }
        let current = self.status.as_ref().and_then(|r| r.as_ref().ok());
        let enable = toggle.then(|| !current.is_some_and(|s| s.enabled || Self::pending(s)));
        self.note = None;
        let task = link.blocking(move || {
            let manager = match peersus_app::service::Manager::detect() {
                Ok(manager) => manager,
                Err(reason) => return (Err(reason), None),
            };
            let result = match enable {
                Some(true) => link::owner_program()
                    .ok_or_else(|| {
                        "The program to start was not found next to this window.".to_owned()
                    })
                    .and_then(|owner| manager.enable(&owner)),
                Some(false) => manager.disable(),
                None => Ok(()),
            };
            (manager.status(), result.err())
        });
        self.answer.start(link, redraw, async move {
            task.await.unwrap_or_else(|_| {
                (
                    Err("The system's user service manager could not be asked.".to_owned()),
                    None,
                )
            })
        });
    }
}

#[derive(Default)]
pub(super) struct Device {
    initial: Option<String>,
    pub(super) focused: bool,
    pub(super) menu: bool,
    menu_rect: Rect,
    pub(super) menu_room: Rect,
    menu_scroll: Viewport,
    menu_transition: xen::Progress,
    languages: Vec<view::LanguageChoice>,
    ribbon: Option<Instant>,
    read: Job<Option<Result<(), &'static str>>>,
    refused: Option<&'static str>,
    largest: f32,
    slider: Option<bool>,
    dragging: bool,
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    startup: Startup,
    camera: CodeScan,
    cameras: Vec<(String, String, bool)>,
    picked_camera: Option<usize>,
    camera_side: u32,
    measure: Option<tokio::task::AbortHandle>,
    managed: Option<ManagedUpdateState>,
    watcher: Option<tokio::task::AbortHandle>,
    action_failed: bool,
    link_failed: bool,
    channel: Marker,
    copy: CopySettings,
    access: Access,
}

/// The Android consents the Device rows show, read once per frame. Each read is a call into the
/// activity, and the rows are laid out twice a frame (measured, then drawn), in the compact
/// sheet even when they are out of sight.
#[derive(Default)]
struct Access {
    frame: Option<Instant>,
    notifications: Option<bool>,
    overlay: Option<bool>,
    battery: Option<bool>,
    providers: Vec<link::ProviderState>,
    /// By the index of the platform's service setting; `None` for one no extension wants.
    services: Vec<Option<(bool, String)>>,
}

impl Access {
    fn read(&mut self, frame: Instant, platform: &Platform, view: &View) {
        if self.frame == Some(frame) {
            return;
        }
        self.frame = Some(frame);
        self.notifications = platform.notifications.as_ref().map(|n| (n.allowed)());
        self.overlay = platform.overlay.as_ref().map(|o| (o.allowed)());
        self.battery = platform.battery.as_ref().map(|b| (b.unrestricted)());
        self.providers = platform
            .privileged
            .as_ref()
            .map(|providers| (providers.list)())
            .unwrap_or_default();
        self.services = platform
            .service_settings
            .iter()
            .map(|s| {
                view::wants_service(&view.plugins, s.service)
                    .then(|| ((s.switch.on)(), (s.status)()))
            })
            .collect();
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        self.leave();
        if let Some(watch) = self.watcher.take() {
            watch.abort();
        }
    }
}

impl Device {
    /// A new platform has new answers, even within the same frame.
    pub(super) fn platform_changed(&mut self) {
        self.access = Access::default();
    }

    #[cfg(all(test, any(target_os = "linux", target_os = "macos", windows)))]
    pub(super) fn startup_reply(&mut self, status: Result<peersus_app::service::Status, String>) {
        self.startup.status = Some(status);
    }

    pub(super) fn watch(&mut self, platform: &Platform, link: Option<&Link>, redraw: &Redraw) {
        self.focused = true;
        if let (Some(managed), Some(link)) = (&platform.managed_updates, link) {
            let mut updates = managed.state.clone();
            let redraw = redraw.clone();
            self.watcher = Some(
                link.executor()
                    .spawn(async move {
                        while updates.changed().await.is_ok() {
                            redraw.request();
                        }
                    })
                    .abort_handle(),
            );
        }
    }

    pub(super) fn leave(&mut self) {
        self.menu_transition = Default::default();
        self.menu = false;
        self.slider = None;
        self.dragging = false;
        self.camera.stop();
        self.stop_measure();
        self.ribbon = None;
        #[cfg(any(target_os = "linux", target_os = "macos", windows))]
        {
            self.startup.status = None;
        }
    }

    pub(super) fn refresh(
        &mut self,
        view: &View,
        fields: &mut Fields,
        preview: &mut Option<(f32, Option<f32>)>,
    ) {
        let settings = &view.settings;
        if self.initial.as_ref() != Some(&settings.device_name) {
            if self
                .initial
                .as_deref()
                .is_none_or(|old| fields.text(Field::Name) == old)
            {
                fields.get(Field::Name).set(settings.device_name.clone());
            }
            self.initial = Some(settings.device_name.clone());
        }
        if !self.dragging
            && let Some((size, text)) = *preview
            && (size - settings.scale.min(self.largest)).abs() < 0.001
            && text
                == settings
                    .scale_text_separately
                    .then_some(settings.text_scale)
        {
            *preview = None;
        }
        self.languages = view::language_choices(&view.languages, i18n::messages());
        if !settings.nearby_send {
            self.stop_measure();
        }
    }

    fn stop_measure(&mut self) {
        if let Some(measure) = self.measure.take() {
            measure.abort();
        }
    }

    fn measure(&mut self, link: &Link) {
        if self.measure.is_some() {
            self.stop_measure();
            return;
        }
        let client = link.client().clone();
        self.measure = Some(
            link.executor()
                .spawn(async move {
                    // Lease renewed only for the lifetime of the live signal measurement.
                    loop {
                        if client.command(Command::MeasureNearby {}).await.is_err() {
                            break;
                        }
                        tokio::time::sleep(Duration::from_secs(4)).await;
                    }
                })
                .abort_handle(),
        );
    }
}

impl State {
    pub(super) fn prepare_device(&mut self, view: &View, frame: &Frame<'_>) {
        let d = &mut self.device;
        d.largest = Percent::largest(frame.bounds.w * frame.scene.ui_scale);
        if let Some(answer) = d.read.take().flatten() {
            d.refused = answer.err();
        }
        if let Some(answer) = d.copy.answer.take().flatten() {
            d.copy.finish(answer);
        }
        if let Some(managed) = &self.platform.managed_updates {
            let status = *managed.state.borrow();
            if d.managed.replace(status) != Some(status) {
                d.action_failed = false;
            }
        }
        #[cfg(any(target_os = "linux", target_os = "macos", windows))]
        if let Some(link) = self
            .link
            .as_ref()
            .filter(|link| link.external_input_error().is_none())
        {
            if let Some((status, note)) = d.startup.answer.take() {
                d.startup.status = Some(status);
                d.startup.note = note;
            }
            if d.startup.status.is_none() {
                d.startup.update(link, self.redraw.as_ref(), false);
            }
        }
        if let Some(choice) = &self.platform.camera_choice
            && d.cameras.is_empty()
        {
            d.cameras = (choice.list)()
                .lines()
                .filter_map(|line| camera_words(frame, line))
                .collect();
        }
        if let Some(invitation) = d.camera.update()
            && let Some(link) = &self.link
        {
            let request = link.join(invitation);
            link.executor().spawn(request);
        }
        d.slider = match frame.scene.feedback.focused {
            Some(super::Action::Settings(PageAct::Device(Act::Scale(text)))) => Some(text),
            _ => None,
        };
        if !view.settings.nearby_send {
            d.stop_measure();
        }
    }

    fn sizes(&self, settings: &Settings) -> (f32, Option<f32>) {
        self.preview_sizes.unwrap_or((
            settings.scale.min(self.device.largest),
            settings
                .scale_text_separately
                .then_some(settings.text_scale),
        ))
    }

    fn size(&mut self, text: bool, size: f32, save: bool, cx: &Cx<'_>) {
        let Some(view) = cx.view else {
            return;
        };
        let (interface, separate) = self.sizes(&view.settings);
        self.preview_sizes = Some(if text {
            (interface, Some(size))
        } else {
            (size, separate)
        });
        if save {
            patch(
                cx,
                SettingsPatch {
                    scale: (!text).then_some(size),
                    text_scale: text.then_some(size),
                    ..Default::default()
                },
            );
        }
    }

    pub(super) fn device_key(&mut self, key: &Keystroke<'_>, cx: &Cx<'_>) -> bool {
        let Some(text) = self.device.slider else {
            return false;
        };
        let Some(view) = cx.view else {
            return false;
        };
        let delta = match key.key {
            KeyValue::Named(NamedKey::ArrowLeft | NamedKey::ArrowDown) => -Percent::STEP,
            KeyValue::Named(NamedKey::ArrowRight | NamedKey::ArrowUp) => Percent::STEP,
            _ => return false,
        };
        let top = if text {
            Percent::MAX
        } else {
            self.device.largest
        };
        let (interface, separate) = self.sizes(&view.settings);
        let shown = if text {
            separate.unwrap_or(interface)
        } else {
            interface
        };
        self.size(
            text,
            Percent::scale(Percent::place(shown + delta, top), top),
            true,
            cx,
        );
        true
    }

    pub(super) fn device_event(&mut self, act: Act, event: Event, cx: &Cx<'_>) -> bool {
        let Some(view) = cx.view else {
            return false;
        };
        if let (Act::Scale(text), Event::Drag(drag)) = (act, event) {
            if drag.phase == DragPhase::Cancel {
                self.preview_sizes = None;
                self.device.dragging = false;
                return true;
            }
            let top = if text {
                Percent::MAX
            } else {
                self.device.largest
            };
            let Some(place) = xen_kit::Slider::changed(&event, 0.0..=100.) else {
                return false;
            };
            self.device.dragging = drag.phase != DragPhase::End;
            self.size(
                text,
                Percent::scale(f64::from(place), top),
                !self.device.dragging,
                cx,
            );
            return true;
        }
        if act == Act::MenuScroll {
            return self.device.menu_scroll.input(event);
        }
        if event != Event::Press {
            return false;
        }
        let language = i18n::shown(&view.languages).language;
        let settings = &view.settings;
        let platform = &self.platform;
        let d = &mut self.device;
        match act {
            Act::SaveName => {
                let name = self.fields.text(Field::Name).trim();
                if !name.is_empty() {
                    patch(
                        cx,
                        SettingsPatch {
                            device_name: Some(name.to_owned()),
                            ..Default::default()
                        },
                    );
                }
            }
            Act::ChoosePicture => {
                if let Some(link) = cx.link.filter(|link| link.external_input_error().is_none()) {
                    if !d.read.busy() {
                        d.read.start(
                            link,
                            cx.redraw,
                            picture(link.clone(), platform.file_picker.clone(), language),
                        );
                    }
                } else {
                    d.refused = Some(
                        cx.link
                            .and_then(Link::external_input_error)
                            .unwrap_or(link::READ_ONLY),
                    );
                }
            }
            Act::RemovePicture => {
                d.refused = None;
                cx.ask(Command::ClearProfilePicture {});
            }
            Act::Language => {
                d.menu = true;
                d.menu_scroll = Viewport::default();
            }
            Act::Dismiss => d.menu = false,
            Act::PickLanguage(index) => {
                let Some(choice) = d.languages.get(index) else {
                    return false;
                };
                d.menu = false;
                patch(
                    cx,
                    SettingsPatch {
                        language: Some(Some(choice.language)),
                        ..Default::default()
                    },
                );
            }
            Act::ResetScale(text) => self.size(text, Percent::NORMAL, true, cx),
            Act::Separate => {
                let on = !settings.scale_text_separately;
                self.preview_sizes = None;
                patch(
                    cx,
                    SettingsPatch {
                        scale_text_separately: Some(on),
                        text_scale: on.then_some(settings.scale.min(d.largest)),
                        ..Default::default()
                    },
                );
            }
            #[cfg(any(target_os = "linux", target_os = "macos", windows))]
            Act::Startup => {
                if let Some(link) = cx.link {
                    d.startup.update(link, cx.redraw, true);
                }
            }
            Act::Notifications => {
                if let Some(c) = &platform.notifications {
                    (c.open)();
                }
            }
            Act::Overlay => {
                if let Some(c) = &platform.overlay {
                    (c.open)();
                }
            }
            Act::Battery => {
                if let Some(c) = &platform.battery {
                    (c.open)();
                }
            }
            Act::Provider => {
                if let Some(c) = &platform.privileged {
                    (c.request)();
                }
            }
            Act::Service(i) | Act::ServiceSwitch(i) => {
                let Some(c) = platform
                    .service_settings
                    .get(i)
                    .filter(|s| view::wants_service(&view.plugins, s.service))
                else {
                    return false;
                };
                if act == Act::Service(i) {
                    (c.open)();
                } else {
                    (c.switch.set)(!(c.switch.on)());
                }
            }
            Act::Place(place) => patch(
                cx,
                SettingsPatch {
                    notice_place: Some(place),
                    ..Default::default()
                },
            ),
            Act::Camera(i) => {
                if let Some(c) = &platform.camera_choice {
                    let Some(camera) = i.checked_sub(1).map_or(Some(""), |n| {
                        d.cameras.get(n).map(|camera| camera.0.as_str())
                    }) else {
                        return false;
                    };
                    (c.choose)(camera);
                    d.picked_camera = Some(i);
                }
            }
            Act::Scan => d.camera.open(cx, platform.camera.as_ref(), d.camera_side),
            Act::StopScan => d.camera.stop(),
            Act::Measure => {
                if let Some(link) = cx.link {
                    d.measure(link);
                }
            }
            Act::Distance(dbm) => {
                patch(
                    cx,
                    SettingsPatch {
                        nearby_near_at: Some(dbm),
                        ..Default::default()
                    },
                );
                d.stop_measure();
            }
            Act::Folder => {
                if cx.link.and_then(Link::external_input_error).is_some() {
                    return false;
                }
                if let Some(sink) = &platform.folder_sink {
                    (sink.choose_saved)();
                }
                #[cfg(not(target_os = "android"))]
                if platform.folder_sink.is_none()
                    && let Some(link) = cx.link
                {
                    let owner = link.clone();
                    link.executor().spawn(async move {
                        if let Some(folder) = rfd::AsyncFileDialog::new()
                            .set_title(i18n::translate(language, "Folder for incoming files"))
                            .pick_folder()
                            .await
                        {
                            owner.send(Command::PatchSettings {
                                patch: Box::new(SettingsPatch {
                                    save_folder: Some(SaveFolderChange::Folder(
                                        folder.path().to_path_buf(),
                                    )),
                                    ..Default::default()
                                }),
                            });
                        }
                    });
                }
            }
            Act::ClearFolder => {
                if let Some(sink) = &platform.folder_sink {
                    (sink.forget_saved)();
                } else {
                    patch(
                        cx,
                        SettingsPatch {
                            save_folder: Some(SaveFolderChange::Default),
                            ..Default::default()
                        },
                    );
                }
            }
            Act::Update(asked) if platform.managed_updates.is_none() => {
                if view::update_panel(&view.update).and_then(|panel| panel.action) != Some(asked) {
                    return false;
                }
                cx.ask(match asked {
                    view::UpdateAction::Check => Command::UpdateCheck {},
                    view::UpdateAction::Install => Command::UpdateInstall {},
                    view::UpdateAction::Restart => Command::UpdateRestart {},
                });
            }
            Act::Channel(channel) if platform.managed_updates.is_none() => patch(
                cx,
                SettingsPatch {
                    update_channel: Some(channel),
                    ..Default::default()
                },
            ),
            Act::Store(asked) => {
                if let Some(managed) = &platform.managed_updates {
                    d.action_failed = !(managed.act)(asked);
                }
            }
            Act::StoreLink => {
                if let Some(channel) = platform
                    .managed_updates
                    .as_ref()
                    .and_then(|managed| managed.channel.as_ref())
                {
                    d.link_failed = !platform
                        .open_url
                        .as_ref()
                        .is_some_and(|opener| opener.open(&channel.url));
                }
            }
            Act::Direction(importing) => {
                if d.copy.importing != importing {
                    d.copy.importing = importing;
                    d.copy.changed = Some(Instant::now());
                }
            }
            Act::Cancel => {
                d.copy.pending = None;
                d.copy.refused = None;
                d.copy.note = Some(Note::Kept);
            }
            Act::Copy | Act::Paste | Act::SaveAs | Act::Load | Act::Apply => {
                let Some(link) = cx.link else {
                    return false;
                };
                if d.copy.answer.busy() || link.external_input_error().is_some() {
                    return false;
                }
                match act {
                    Act::Copy => {
                        let document = settings.portable().to_document();
                        d.copy
                            .finish(Transfer::Saved(if xen::clipboard::write(&document) {
                                Note::Copied
                            } else {
                                Note::NotCopied
                            }));
                    }
                    Act::Paste => {
                        let read = xen::clipboard::read()
                            .filter(|text| !text.trim().is_empty())
                            .ok_or(Note::NothingPasted)
                            .and_then(|text| {
                                PortableSettings::from_document(text.as_bytes()).map_err(Note::File)
                            });
                        d.copy.finish(Transfer::Read(read.map(Box::new)));
                    }
                    Act::SaveAs => d.copy.answer.start(
                        link,
                        cx.redraw,
                        save_settings(
                            link.clone(),
                            platform.document_saver.clone(),
                            settings.portable().to_document(),
                            language,
                        ),
                    ),
                    Act::Load => d.copy.answer.start(
                        link,
                        cx.redraw,
                        load_settings(link.clone(), platform.file_picker.clone(), language),
                    ),
                    Act::Apply => {
                        if let Some(pending) = d.copy.pending.clone() {
                            let import = link.import_settings(pending);
                            d.copy.answer.start(link, cx.redraw, async move {
                                Some(Transfer::Applied(import.await))
                            });
                        }
                    }
                    _ => return false,
                }
            }
            _ => return false,
        }
        true
    }
}

fn camera_words(frame: &Frame<'_>, line: &str) -> Option<(String, String, bool)> {
    let mut parts = line.split('\t');
    let id = parts.next()?;
    let tenths: u32 = parts.next()?.parse().ok()?;
    let cm: u32 = parts.next()?.parse().ok()?;
    let selected = parts.next()? == "1";
    let kind = frame.tr(match tenths {
        0 => "Camera",
        1..=39 => "Wide",
        40..=79 => "Main",
        _ => "Zoom",
    });
    let mut name = format!("{kind} {id}");
    if cm > 0 {
        name.push_str(&format!(" · {cm} cm"));
    }
    Some((id.to_owned(), name, selected))
}

impl Frame<'_> {
    pub(super) fn settings_device(&mut self, view: &View, flow: &mut Flow, state: &mut State) {
        let settings = &view.settings;
        let p = self.palette;
        let writable = state
            .link
            .as_ref()
            .and_then(Link::external_input_error)
            .is_none();
        self.section(flow, "THIS DEVICE");
        let wide = self.form == crate::view::Form::Wide;
        flow.gap(if wide { 14. } else { 12. });
        let row = flow.take(96.);
        if flow.draw && self.scene.visible(row).h > 0. {
            let picture = row.at(0., 0., 96., 96.);
            let control = id(Act::ChoosePicture);
            let label = self.tr("Choose a profile picture (PNG or JPEG)");
            self.scene.describe(
                Description::new(Role::Button, picture)
                    .target(control)
                    .name(label),
                |s| s.control(picture, control),
            );
            self.avatar(picture, view.profile_picture, &settings.device_name);
            self.tip(control, picture, label);
            let remove = self.tr("Remove");
            let w = self.button_width(remove).min((row.w - 106.).max(0.));
            self.button(
                row.at(row.w - w, 33., w, 30.),
                remove,
                id(Act::RemovePicture),
                view.profile_picture.is_some() && writable,
            );
        }
        if let Some(message) = state.device.refused {
            flow.gap(8.);
            self.words(flow, self.tr(message), 13., p.bad, false);
        }
        flow.gap(if wide { 14. } else { 12. });
        let save = self.tr("Save");
        let button = self.button_width(save);
        let stack = self.form.ask_stacks_field_and_button() || button + 148. > flow.w;
        let height = if wide { 34. } else { 42. };
        let row = flow.take(if stack { 94. } else { height });
        if flow.draw {
            let width = row.w.min(460.);
            let input = row.at(
                0.,
                0.,
                if stack { row.w } else { width - button - 10. },
                height,
            );
            self.settings_field(input, &mut state.fields, Field::Name, "Device name");
            let rect = if stack {
                row.band(52., 42.)
            } else {
                row.at(width - button, 0., button, if wide { 30. } else { height })
            };
            if wide && writable {
                let theme = self.button_theme();
                let label = self
                    .faces
                    .regular
                    .label(save, 14., theme.on_accent)
                    .align(Align::Center);
                xen_kit::Button::new(id(Act::SaveName), label, &theme)
                    .named(save)
                    .primary()
                    .paint(self.scene, rect);
            } else {
                self.button(rect, save, id(Act::SaveName), writable);
            }
        }
        flow.gap(14.);
        self.device_language(flow, view, &mut state.device);
        flow.gap(14.);
        self.device_size(flow, settings, state);
        flow.gap(14.);
        self.setting_toggle(
            flow,
            "Run in the background",
            "Start without opening a window.",
            settings.background,
            Preference::Background,
        );
        #[cfg(any(target_os = "linux", target_os = "macos", windows))]
        if writable && state.link.is_some() {
            self.settings_startup(flow, &state.device.startup);
        }
        if cfg!(target_os = "android") {
            self.setting_toggle(flow,"Two fingers open Settings","Touch the screen with two fingers to bring Settings down from the top. It does nothing while Settings is already open.",settings.two_finger_settings,Preference::TwoFingerSettings);
            self.setting_toggle(flow,"Back twice to leave","Leaving with Back takes a second press soon after the first, so that Back pressed by accident does not close Peersus.",settings.back_twice_to_leave,Preference::BackTwiceToLeave);
        }
        self.device_platform(flow, view, state);
        self.section(flow, "PRIVACY");
        flow.gap(10.);
        self.setting_toggle(flow,"Private mode","Off: your paired devices see this device online, with its name, picture and statuses. On: this device stays connected and sees them, but tells them nothing about itself, so they show it as offline, and extensions send nothing on their own. Sending a file to a device, or choosing a device in an extension, shows this device to that one device until a short while after you are done.",settings.private_mode,Preference::PrivateMode);
        self.section(flow, "OUTGOING FILES");
        flow.gap(10.);
        self.setting_toggle(flow,"Send instantly","Off: after choosing where to send, you hold the circle until it fills, so a wrong choice costs nothing. On: touching the circle sends at once.",settings.send_instantly,Preference::SendInstantly);
        self.setting_toggle(flow,"Continue interrupted transfers","Off: a file whose connection breaks starts over the next time it is sent. On: what arrived is kept, hidden, in the folder it was being saved to, and when the device is back the same file goes on from there; both devices check that the file is the same before anything is reused. Works for files of 8 MB and more, while the sending device keeps Peersus running, and needs this switched on at both devices. A part that is never continued is removed after seven days.",settings.resume_transfers,Preference::ResumeTransfers);
        if cfg!(any(target_os = "linux", target_os = "android")) {
            self.section(flow, "EXPERIMENTAL");
            flow.gap(10.);
            self.setting_toggle(flow,"Devices nearby","Off: nothing is announced and nothing is listened for. On: while this window is open, this device listens for devices nearby and can be found by them. With Receive open it says that it takes files: files listed on a paired device held right next to it are sent at once, and a device that is not paired can offer its files when it is brought near; each file is asked about here. With Peers open it says that it is there to be paired with, and Peers lists the devices nearby that say so. Uses Bluetooth.",settings.nearby_send,Preference::NearbySend);
            if settings.nearby_send {
                if let Some(trouble) = view.nearby_trouble {
                    self.setting_note(flow, nearby_trouble_words(trouble));
                    flow.gap(10.);
                }
                self.settings_measure(flow, view, state.device.measure.is_some());
            }
        }
        self.section(flow, "INCOMING FILES");
        flow.gap(10.);
        self.setting_toggle(flow,"Save incoming files on their own","Off: you are asked where each file goes. On: files go straight to the folder below, without asking.",settings.auto_save,Preference::AutoSave);
        self.device_folder(flow, settings, &state.platform, writable);
        self.settings_updates(flow, view, state, writable);
        self.section(flow, "COPY SETTINGS");
        flow.gap(10.);
        self.copy_settings(
            flow,
            &mut state.device.copy,
            settings.reduced_motion,
            writable,
        );
    }

    fn device_language(&mut self, flow: &mut Flow, view: &View, d: &mut Device) {
        let p = self.palette;
        self.setting_note(flow, "Language");
        flow.gap(6.);
        let row = flow.take(44.);
        if !flow.draw || self.scene.visible(row).h <= 0. {
            return;
        }
        let current = view::wanted_language(view.settings.language, &view.languages);
        let name = view::choice_of(&d.languages, current)
            .map_or(current.tag(), |choice| choice.name.as_str());
        let w = (self.width(name, 16., false) + 62.).clamp(row.w.min(96.), row.w);
        let anchor = row.at(0., 0., w, 44.);
        d.menu_rect = anchor;
        let near = self.near(id(Act::Language));
        self.scene.describe(
            Description::new(Role::Button, row)
                .target(id(Act::Language))
                .name(name),
            |s| {
                s.quad(anchor, 10., ink(p.border));
                s.quad(anchor.inset(1., 1.), 9., ink(p.raised));
                icons::plain(
                    s,
                    anchor.at(w - 28., 15., 14., 14.),
                    "chevron-down",
                    p.muted,
                    near,
                );
                s.control(row, id(Act::Language));
            },
        );
        self.cut_line(
            anchor.at(14., 0., (w - 48.).max(0.), 44.),
            name,
            16.,
            p.text,
        );
        let ribbon = row.at(w + 12., 0., (row.w - w - 12.).max(0.), 44.);
        let count = d
            .languages
            .iter()
            .filter(|choice| choice.language != current)
            .count();
        if count == 0 || ribbon.w <= 0. {
            return;
        }
        let now = self.scene.now();
        let moving = d.focused && !view.settings.reduced_motion;
        let lap = count as f32 * 136.;
        let elapsed = now.saturating_duration_since(*d.ribbon.get_or_insert(now));
        let offset = if moving {
            self.scene.request_frame_in(Duration::from_millis(16));
            (elapsed.as_secs_f32() * 85.) % lap
        } else {
            0.
        };
        self.clipped(ribbon, |frame| {
            let mut x = ribbon.x - offset;
            for choice in d
                .languages
                .iter()
                .filter(|choice| choice.language != current)
                .cycle()
                .take(count * 2)
            {
                if x >= ribbon.x + ribbon.w {
                    break;
                }
                if x + 136. >= ribbon.x {
                    frame.cut_line(
                        Rect::new(x, ribbon.y, 124., ribbon.h),
                        &choice.name,
                        16.,
                        p.muted,
                    );
                }
                x += 136.;
            }
            let ground = if frame.form.settings_places_come_from_the_top() {
                p.raised
            } else {
                p.background
            };
            const FADE: f32 = 36.;
            let stops = [
                GradientStop::new(0., ink(ground), 1.),
                GradientStop::new(1., ink(ground), 0.),
            ];
            for (x, start, end) in [(0., 0., FADE), (ribbon.w - FADE, FADE, 0.)] {
                frame.scene.quad(
                    ribbon.at(x, 0., FADE, ribbon.h),
                    0.,
                    Gradient::linear((start, 0.), (end, 0.), &stops),
                );
            }
        });
    }

    pub(super) fn settings_language_menu(&mut self, view: &View, state: &mut State) {
        let d = &mut state.device;
        let step = self.motion(&mut d.menu_transition, d.menu, view.settings.reduced_motion);
        if !view::Motion::mounted(d.menu, step) {
            return;
        }
        let appearance = view::Popup::at(step);
        let current = view::wanted_language(view.settings.language, &view.languages);
        let room = d.menu_room.intersect(self.bounds).inset(16., 16.);
        let desired = d.languages.len() as f32 * 46. + 12.;
        let area = PopupPlacement {
            side: PopupSide::Below,
            align: Align::Start,
            gap: 6.,
        }
        .place(d.menu_rect, (260., desired), room);
        if area.w <= 12. || area.h <= 12. {
            d.menu = false;
            return;
        }
        let panel = Rect::new(area.x, area.y + appearance.lift, area.w, area.h);
        let p = self.palette;
        let face = &self.faces.regular;
        let bounds = self.bounds;
        let language = self.tr("Language");
        let close = self.tr("Close");
        self.with_scene(
            |scene, draw| {
                scene.modal(|scene| {
                    scene.describe(
                        Description::new(Role::Button, bounds)
                            .name(close)
                            .target(id(Act::Dismiss)),
                        |s| s.hit(bounds, id(Act::Dismiss)),
                    );
                    scene.scale_about((panel.x, panel.y), appearance.scale, |scene| {
                        scene.opacity(appearance.opacity, |scene| {
                            scene.clip_rounded(panel, 12., |scene| {
                                scene.inert(panel, |s| {
                                    s.quad(panel, 0., ink(p.border));
                                    s.quad(panel.inset(1., 1.), 11., ink(p.header));
                                });
                                draw(scene);
                            });
                        });
                    });
                })
            },
            |frame| {
                frame.scene.describe(
                    Description::new(Role::Dialog, panel).name(language),
                    |scene| {
                        d.menu_scroll.paint(
                            scene,
                            panel.inset(6., 6.),
                            d.languages.len(),
                            46.,
                            id(Act::MenuScroll),
                            |s, index, row| {
                                let choice = &d.languages[index];
                                let selected = choice.language == current;
                                let target = id(Act::PickLanguage(index));
                                let size = (!choice.available_here())
                                    .then(|| choice.size_words())
                                    .flatten();
                                let extra = if size.is_some() { 82. } else { 0. };
                                s.describe(
                                    Description::new(Role::Button, row)
                                        .target(target)
                                        .name(&choice.name)
                                        .value(Value::Selected(selected)),
                                    |s| {
                                        if selected || s.feedback.hovered == Some(target) {
                                            s.quad(row.inset(0., 1.), 8., ink(p.raised));
                                        }
                                        let name = face.clamp(
                                            &choice.name,
                                            15.,
                                            (row.w - 24. - extra).max(0.),
                                            1,
                                        );
                                        face.label(
                                            &name,
                                            15.,
                                            ink(if selected { p.text } else { p.muted }),
                                        )
                                        .paint(s, row.at(12., 0., row.w - 24. - extra, row.h));
                                        if let Some(size) = size {
                                            face.label(&size, 12., ink(p.muted))
                                                .align(Align::End)
                                                .paint(
                                                    s,
                                                    row.at(row.w - extra - 12., 0., extra, row.h),
                                                );
                                        }
                                        s.control(row, target);
                                    },
                                );
                            },
                        );
                    },
                );
                frame.scrollbar(
                    crate::native::flow::PageArea::pinned(panel.inset(6., 6.)),
                    &mut d.menu_scroll,
                    id(Act::MenuScroll),
                );
            },
        );
    }

    fn device_size(&mut self, flow: &mut Flow, settings: &Settings, state: &State) {
        let (interface, text) = state.sizes(settings);
        let separate = text.is_some();
        self.scale_slider(
            flow,
            if separate {
                "Interface size"
            } else {
                "Interface and text size"
            },
            interface,
            state.device.largest,
            false,
        );
        self.setting_note(flow,if separate {"Icons and spacing grow together; text has its own size below. Ctrl and + or − changes it for this window only."} else {"Text, icons and spacing grow together. Ctrl and + or − changes it for this window only."});
        flow.gap(12.);
        self.setting_switch(
            flow,
            "Size text separately",
            separate,
            PageAct::Device(Act::Separate),
            true,
        );
        flow.gap(4.);
        self.setting_note(
            flow,
            "Text gets its own size; the rest of the interface keeps the size above.",
        );
        if let Some(value) = text {
            flow.gap(10.);
            self.scale_slider(flow, "Text size", value, Percent::MAX, true);
        }
    }

    fn scale_slider(&mut self, flow: &mut Flow, title: &str, shown: f32, top: f32, text: bool) {
        let caption = flow.take(24.);
        let row = flow.take(42.);
        if !flow.draw
            || self
                .scene
                .visible(Rect::new(caption.x, caption.y, caption.w, 66.))
                .h
                <= 0.
        {
            return;
        }
        let title = self.tr(title);
        let p = self.palette;
        let value = Percent::percent(shown);
        self.cut_line(
            caption.at(0., 0., caption.w - 56., 24.),
            title,
            13.,
            p.muted,
        );
        self.line(
            caption,
            &format!("{value} %"),
            15.,
            p.text,
            true,
            Align::End,
        );
        let reset = self.tr("Reset");
        let w = self.button_width(reset).min(row.w * 0.4);
        self.button(
            row.at(row.w - w, 6., w, 30.),
            reset,
            id(Act::ResetScale(text)),
            value != 100,
        );
        let track = row.at(10., 7., (row.w - w - 36.).max(1.), 28.);
        let target = id(Act::Scale(text));
        let description = Description::new(Role::Slider, track)
            .target(target)
            .name(title)
            .value(Value::Number {
                value: value as f32,
                min: 75.,
                max: Percent::percent(top) as f32,
            });
        self.scene.describe(description, |s| {
            let fill = track.w * Percent::place(shown, top) as f32 / 100.;
            s.quad(track.band(11., 6.), 3., ink(p.border));
            s.quad(track.at(0., 11., fill, 6.), 3., ink(p.send));
            let knob = track.at(fill - 10., 4., 20., 20.);
            s.quad(
                knob,
                10.,
                ink(if s.feedback.focused == Some(target) {
                    p.text
                } else {
                    p.background
                }),
            );
            s.quad(knob.inset(2., 2.), 8., ink(p.send));
            s.control(track, target);
        });
    }

    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    fn settings_startup(&mut self, flow: &mut Flow, start: &Startup) {
        self.card(flow, |frame, flow| {
            let status = match &start.status {
                Some(Ok(status)) => status,
                other => {
                    frame.setting_title(flow, "Start when you sign in");
                    let reason = other.as_ref().and_then(|s| s.as_ref().err()).map_or(
                        "Checking whether the system starts Peersus with your session.",
                        String::as_str,
                    );
                    frame.setting_note(flow, reason);
                    return;
                }
            };
            let pending = Startup::pending(status);
            frame.setting_switch(
                flow, "Start when you sign in", status.enabled || pending,
                PageAct::Device(Act::Startup), !start.answer.busy(),
            );
            flow.gap(6.);
            if !pending {
                let words = if status.enabled {
                    "On: Peersus starts with your session and keeps running without a window, so your devices can reach it. This is separate from Run in the background."
                } else {
                    "Off: Peersus starts when you open it. This is separate from Run in the background."
                };
                frame.setting_note(flow, words);
            }
            #[cfg(target_os = "linux")]
            {
                let state = match (status.enabled, status.running) {
                    (true, true) => "The system will start it with your session, and it is running now.",
                    (true, false) => "The system will start it with your session; it is not running now.",
                    (false, true) => "The system will not start it with your session; it is running now until you sign out.",
                    (false, false) => "The system will not start it with your session, and it is not running now.",
                };
                frame.setting_note(flow, state);
                if status.enabled {
                    let linger = match status.lingering {
                        Some(true) => "Your session runs before you sign in (lingering). The keyring is locked until you sign in, so Peersus waits and does not connect before then.",
                        Some(false) => "Your session starts when you sign in, so this starts then, not when the computer starts. Peersus does not turn lingering on.",
                        None => "Whether your session runs before you sign in could not be read.",
                    };
                    frame.setting_note(flow, linger);
                }
            }
            #[cfg(windows)]
            frame.setting_note(flow, "Windows applies this account's choice at the next sign-in. No service instance runs for a signed-out account.");
            #[cfg(target_os = "macos")]
            frame.setting_note(flow, if pending {
                "Approval is required in System Settings → General → Login Items. No connection has been confirmed."
            } else {
                "This user service runs only in your signed-in macOS session. It does not control the login screen."
            });
            if let Some(note) = &start.note {
                frame.words(flow, frame.tr(note), 13., frame.palette.warning, false);
            }
        });
        flow.gap(14.);
    }
}

impl Frame<'_> {
    fn settings_choice_button(&mut self, rect: Rect, words: &str, act: Act, selected: bool) {
        let target = id(act);
        let p = self.palette;
        let face = &self.faces.regular;
        self.scene.describe(
            Description::new(Role::Button, rect)
                .name(words)
                .target(target)
                .value(Value::Selected(selected)),
            |s| {
                let fill = if selected {
                    p.send
                } else if s.feedback.hovered == Some(target) {
                    p.surface
                } else {
                    p.raised
                };
                s.quad(rect, 9., ink(p.border));
                s.quad(rect.inset(1., 1.), 8., ink(fill));
                let colour = if selected {
                    crate::glyph::ink_on(fill)
                } else {
                    p.text
                };
                face.label(words, 14., ink(colour))
                    .shrink_to_fit(10.)
                    .align(Align::Center)
                    .paint(s, rect.inset(6., 0.));
                s.control(rect, target);
            },
        );
    }

    fn access_row(&mut self, flow: &mut Flow, title: &str, detail: &str, button: &str, act: Act) {
        self.card(flow, |frame, flow| {
            frame.setting_title(flow, title);
            frame.setting_note(flow, detail);
            flow.gap(8.);
            frame.button_row(flow, button, id(act), true);
        });
        flow.gap(14.);
    }

    fn device_platform(&mut self, flow: &mut Flow, view: &View, state: &mut State) {
        state
            .device
            .access
            .read(self.scene.now(), &state.platform, view);
        let access = &state.device.access;
        let platform = &state.platform;
        let p = self.palette;
        if let Some(on) = access.notifications {
            self.access_row(
                flow,
                "Notifications",
                if on {
                    "On: an offer of a file is shown even when the program is closed."
                } else {
                    "Blocked: an offer of a file is not shown until you allow notifications."
                },
                if on { "Settings" } else { "Allow" },
                Act::Notifications,
            );
        }
        if let Some(on) = access.overlay {
            self.access_row(flow,"Offers over other apps",if on {"On: the list of the files of an offer opens over what you are doing, and Accept does not open Peersus."} else {"Off: the list of the files of an offer opens in Peersus. Allow it to see the list over other apps."},if on {"Settings"} else {"Allow"},Act::Overlay);
        }
        let sides = platform.overlay.is_none() && crate::desktop_panel();
        if sides || platform.overlay.is_some() {
            self.card(flow,|frame,flow| {
                frame.setting_title(flow,"Where an offer appears");
                frame.setting_note(flow,"The edge of the screen where an offer of a file is shown over what you are doing.");
                flow.gap(8.);
                let selected=view::notice_place_shown(view.settings.notice_place,sides);
                let choices=view::notice_places(sides);
                let cols=if flow.w<380. {2} else {choices.len()};
                let width=(flow.w+8.)/cols as f32;
                for chunk in choices.chunks(cols) {
                    let row=flow.take(42.);
                    if flow.draw {for (i,&(place,name)) in chunk.iter().enumerate() {
                        frame.settings_choice_button(row.at(i as f32 *width,0.,width-8.,36.),frame.tr(name),Act::Place(place),place==selected);
                    }}
                }
            });
            flow.gap(14.);
        }
        if let Some(unrestricted) = access.battery {
            self.access_row(flow,"Battery",if unrestricted {"On: the network of the background service keeps working while the phone is idle."} else {"Limited: while the phone is idle the system may cut the network of the background service. Allow it in the battery settings."},"Settings",Act::Battery);
        }
        if platform.privileged.is_some() {
            let list = &access.providers;
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64;
            self.card(flow,|frame,flow| {
                use link::ProviderStatus;
                frame.setting_title(flow,"Binder");
                frame.setting_note(flow,"One permission covers all privileged features. Services are tried in this order.");
                let mut waiting=false;
                for provider in list {
                    let status=provider.status.at(now);
                    let mut words=frame.tr(status.words()).to_owned();
                    if let ProviderStatus::AllowedUntil(until)=status {
                        let left=until.saturating_sub(now);
                        words.push_str(&format!(" · {} {}",left.div_ceil(60_000),frame.tr("min left")));
                        if flow.draw {frame.scene.request_frame_in(Duration::from_millis((left-1)%60_000+1));}
                    }
                    if provider.in_use {
                        waiting=status==ProviderStatus::Waiting;
                        words.push_str(" · "); words.push_str(frame.tr(if status.allows(){"in use"}else{"tried first"}));
                    }
                    flow.gap(10.);
                    frame.words(flow,&provider.name,15.,if provider.in_use{p.text}else{p.muted},provider.in_use);
                    frame.words(flow,&words,13.,match status {ProviderStatus::Allowed|ProviderStatus::AllowedUntil(_)=>p.good,ProviderStatus::NotRunning|ProviderStatus::Waiting=>p.muted,_=>p.bad},false);
                }
                flow.gap(10.);
                frame.button_row(flow,"Request permission",id(Act::Provider),!waiting);
            });
            flow.gap(14.);
        }
        for (index, service) in platform
            .service_settings
            .iter()
            .enumerate()
            .filter(|(_, s)| view::wants_service(&view.plugins, s.service))
        {
            let Some(&(on, ref status)) = access.services.get(index).and_then(Option::as_ref)
            else {
                continue;
            };
            self.card(flow, |frame, flow| {
                frame.setting_switch(
                    flow,
                    service.title,
                    on,
                    PageAct::Device(Act::ServiceSwitch(index)),
                    true,
                );
                frame.words(
                    flow,
                    frame.tr(if on { "On" } else { "Off" }),
                    13.,
                    if on { p.send } else { p.muted },
                    false,
                );
                frame.setting_note(flow, status);
                flow.gap(10.);
                frame.button_row(flow, "Settings", id(Act::Service(index)), true);
            });
            flow.gap(14.);
        }
        if platform.camera_choice.is_some() {
            let d = &mut state.device;
            self.setting_title(flow, "Camera");
            self.setting_note(
                flow,
                "Choose the camera that reads a code, and press Test to see what it shows.",
            );
            flow.gap(10.);
            let chosen = d
                .picked_camera
                .or_else(|| d.cameras.iter().position(|camera| camera.2).map(|i| i + 1))
                .unwrap_or_default();
            let width = (flow.w + 8.) / 2.;
            for i in 0..=d.cameras.len() {
                let top = flow.y;
                if flow.draw {
                    let name = i
                        .checked_sub(1)
                        .map_or_else(|| self.tr("Automatic"), |n| d.cameras[n].1.as_str());
                    self.settings_choice_button(
                        Rect::new(flow.x + (i % 2) as f32 * width, top, width - 8., 38.),
                        name,
                        Act::Camera(i),
                        chosen == i,
                    );
                }
                if i % 2 == 1 || i == d.cameras.len() {
                    flow.gap(46.);
                }
            }
            let extent = view::Form::portal_extent(qr::PORTAL_OUTER, flow.w);
            let disc = qr::disc_physical(extent, 1.).min(flow.w);
            d.camera_side = (disc * self.scene.system_scale * self.scene.ui_scale).round() as u32;
            if d.camera.has_picture() {
                let row = flow.take(disc);
                if flow.draw {
                    d.camera.draw(
                        self,
                        row.at((row.w - disc) / 2., 0., disc, disc),
                        id(Act::StopScan),
                    );
                }
            } else if d.camera.looking() == view::Looking::Scanning {
                self.setting_note(flow, "Starting the camera…");
            } else {
                self.button_row(
                    flow,
                    "Test the camera",
                    id(Act::Scan),
                    platform.camera.is_some(),
                );
            }
            flow.gap(14.);
        }
    }

    fn settings_measure(&mut self, flow: &mut Flow, view: &View, on: bool) {
        let saved = view.settings.nearby_near_at;
        let strongest = view
            .nearby_strongest
            .filter(|_| view.nearby_measuring && on);
        self.card(flow,|frame,flow| {
            frame.setting_title(flow,"How near is near");
            frame.setting_note(flow,"Hold the two devices as near as you will when you send, with the application open on both, then measure and set. A device counts as brought near a little under the strength measured, so that a hand that is not quite still does not lose it.");
            let begins=nearby::Rule::brought_near(saved).near_at.to_string();
            let message=if saved.is_some(){"Near begins at {dbm} dBm, as you set it."}else{"Near begins at {dbm} dBm, as the application has it."};
            frame.words(flow,&i18n::format(frame.language,message,&[("dbm",&begins)]),13.,frame.palette.muted,false);
            if let Some(strongest)=strongest {
                let measured=i18n::format(frame.language,"Strongest device heard now: {dbm} dBm. Set from here, near would begin at {near} dBm.",&[("dbm",&strongest.to_string()),("near",&nearby::near_at_from(strongest).to_string())]);
                frame.words(flow,&measured,13.,frame.palette.muted,false);
            } else if on {frame.setting_note(flow,"No device with this application open is heard yet.");}
            flow.gap(10.);
            frame.button_row(flow,if on {"Stop measuring"}else{"Measure"},id(Act::Measure),true);
            if let Some(strongest)=strongest {flow.gap(8.);frame.button_row(flow,"Set near from here",id(Act::Distance(nearby::near_at_from(strongest))),true);}
            if saved.is_some(){flow.gap(8.);frame.button_row(flow,"Reset",id(Act::Distance(0)),true);}
        });
        flow.gap(14.);
    }

    fn device_folder(
        &mut self,
        flow: &mut Flow,
        settings: &Settings,
        platform: &Platform,
        writable: bool,
    ) {
        let chosen = if let Some(sink) = &platform.folder_sink {
            (sink.saved)().is_some()
        } else {
            settings.save_folder.is_some()
        };
        if chosen
            && let Some(path) = settings
                .save_folder
                .as_ref()
                .filter(|_| platform.folder_sink.is_none())
        {
            self.words(flow, &path.to_string_lossy(), 13., self.palette.text, false);
        } else {
            self.setting_note(
                flow,
                if chosen {
                    "A folder is chosen. Files go straight into it."
                } else {
                    "No folder chosen. Every file asks where it goes."
                },
            );
        }
        flow.gap(8.);
        self.button_row(
            flow,
            "Choose folder",
            id(Act::Folder),
            writable && (platform.folder_sink.is_some() || !cfg!(target_os = "android")),
        );
        if chosen {
            flow.gap(8.);
            self.button_row(flow, "Use none", id(Act::ClearFolder), writable);
        }
        flow.gap(18.);
    }
}

impl Frame<'_> {
    fn settings_updates(
        &mut self,
        flow: &mut Flow,
        view: &View,
        state: &mut State,
        writable: bool,
    ) {
        if let (Some(managed), Some(status)) =
            (&state.platform.managed_updates, state.device.managed)
        {
            self.section(flow, "UPDATES");
            flow.gap(12.);
            self.managed_update(flow, managed, status, &state.device);
            return;
        }
        let Some(panel) = view::update_panel(&view.update) else {
            return;
        };
        self.section(flow, "UPDATES");
        flow.gap(12.);
        self.card(flow, |frame, flow| {
            let sentence = i18n::format(frame.language, panel.line, &[("version", &panel.version)]);
            frame.words(flow, &sentence, 15., frame.palette.text, false);
            if panel.bytes > 0 {
                flow.gap(8.);
                frame.words(
                    flow,
                    &view::size_in_words(panel.bytes),
                    12.,
                    frame.palette.muted,
                    false,
                );
            }
            if let Some(reason) = &panel.said {
                flow.gap(8.);
                frame.setting_note(flow, reason);
            }
            if let Some(asked) = panel.action {
                flow.gap(8.);
                frame.button_row(flow, asked.label(), id(Act::Update(asked)), writable);
            }
        });
        flow.gap(14.);
        if !panel.switches {
            return;
        }
        let settings = &view.settings;
        if let Some(channel) = view.update.channel {
            self.setting_title(flow, "Update channel");
            self.setting_note(flow,"Stable receives only stable releases. Pre-release also receives test builds. If you switch to Stable, this build stays installed until a newer Stable release is available.");
            flow.gap(8.);
            let row = flow.take(44.);
            if flow.draw {
                self.setting_choices(
                    row,
                    [
                        (
                            "Stable",
                            PageAct::Device(Act::Channel(UpdateChannel::Stable)),
                        ),
                        (
                            "Pre-release",
                            PageAct::Device(Act::Channel(UpdateChannel::PreRelease)),
                        ),
                    ],
                    usize::from(channel == UpdateChannel::PreRelease),
                    &mut state.device.channel,
                    settings.reduced_motion,
                    writable,
                );
            }
            flow.gap(14.);
        }
        if cfg!(target_os = "android") {
            self.setting_toggle(flow,"Install debuggable builds","On: the next update installs an APK that allows debugging. Off: it installs the normal APK.",settings.install_debuggable_builds,Preference::InstallDebuggableBuilds);
        }
        self.setting_toggle(
            flow,
            "Update automatically",
            "On: a verified update of Peersus is downloaded and put in place without asking.",
            settings.update_automatically,
            Preference::UpdateAutomatically,
        );
        self.setting_toggle(flow,"Restart after an update","On: Peersus starts again by itself once an update is in place, when nothing is being sent or received.",settings.restart_after_update,Preference::RestartAfterUpdate);
    }

    fn managed_update(
        &mut self,
        flow: &mut Flow,
        managed: &link::ManagedUpdates,
        status: ManagedUpdateState,
        device: &Device,
    ) {
        use ManagedUpdateState as Status;
        let (words, control, progress) = match status {
            Status::Checking => (
                self.tr("Checking the store for updates…").to_owned(),
                None,
                None,
            ),
            Status::Current => (
                self.tr("This version is up to date.").to_owned(),
                None,
                None,
            ),
            Status::Available { build } => (
                i18n::format(
                    self.language,
                    "Build {build} is available from the store.",
                    &[("build", &build.to_string())],
                ),
                Some((ManagedUpdateAction::Update, "Update")),
                None,
            ),
            Status::AwaitingConsent => (
                self.tr("Waiting for the store’s confirmation…").to_owned(),
                None,
                None,
            ),
            Status::Downloading { downloaded, total } => {
                if total == 0 {
                    (self.tr("Downloading the update…").to_owned(), None, None)
                } else {
                    let percent =
                        (u128::from(downloaded.min(total)) * 100 / u128::from(total)) as u8;
                    (
                        i18n::format(
                            self.language,
                            "Downloading the update… {percent}%",
                            &[("percent", &percent.to_string())],
                        ),
                        None,
                        Some(percent),
                    )
                }
            }
            Status::Ready => (
                self.tr("The store has downloaded the update. Restart to install it.")
                    .to_owned(),
                Some((ManagedUpdateAction::Finish, "Restart to finish")),
                None,
            ),
            Status::Installing => (
                self.tr("Putting the update in place…").to_owned(),
                None,
                None,
            ),
            Status::Unavailable => (
                self.tr(
                    "The store could not check for or apply the update. Try opening the app again.",
                )
                .to_owned(),
                None,
                None,
            ),
        };

        self.card(flow, |frame, flow| {
            frame.words(flow, &words, 15., frame.palette.text, false);
            if let Some(percent) = progress {
                flow.gap(8.);
                let bar = flow.take(6.);
                if flow.draw {
                    frame.scene.quad(bar, 3., ink(frame.palette.border));
                    frame.scene.quad(
                        bar.at(0., 0., bar.w * f32::from(percent) / 100., 6.),
                        3.,
                        ink(frame.palette.send),
                    );
                }
            }
            if let Some((action, title)) = control {
                flow.gap(8.);
                frame.button_row(flow, title, id(Act::Store(action)), true);
            }
            if device.action_failed {
                flow.gap(8.);
                frame.setting_note(flow, "The store could not be opened for this update.");
            }
        });
        flow.gap(14.);
        if let Some(channel) = &managed.channel {
            self.card(flow, |frame, flow| {
                frame.setting_note(flow, channel.detail);
                flow.gap(8.);
                frame.button_row(flow, channel.title, id(Act::StoreLink), true);
                if device.link_failed {
                    flow.gap(6.);
                    frame
                        .setting_note(flow, "The store's update channel page could not be opened.");
                }
            });
            flow.gap(14.);
        }
    }

    fn copy_settings(
        &mut self,
        flow: &mut Flow,
        copy: &mut CopySettings,
        reduced: bool,
        writable: bool,
    ) {
        self.setting_note(flow,"Copy how Peersus looks and behaves, and your extensions' settings, to another device. Each device keeps its own name, network, folders, pairings and identity.");
        flow.gap(12.);
        let compact = self.form == view::Form::Compact || flow.w < 520.;
        let bounds = flow.take(if compact { 90. } else { 44. });
        if flow.draw && self.scene.visible(bounds).h > 0. {
            let w = if compact { bounds.w } else { 236. };
            self.setting_choices(
                bounds.at(0., 0., w, 44.),
                [
                    ("Export", PageAct::Device(Act::Direction(false))),
                    ("Import", PageAct::Device(Act::Direction(true))),
                ],
                usize::from(copy.importing),
                &mut copy.marker,
                reduced,
                true,
            );
            let area = if compact {
                bounds.band(54., 36.)
            } else {
                bounds.at(w + 16., 4., (bounds.w - w - 16.).min(280.), 36.)
            };
            let progress = copy.changed.filter(|_| !reduced).map_or(1., |start| {
                self.scene.entrance(start, Duration::from_millis(320))
            });
            if progress >= 1. {
                copy.changed = None;
            }
            let actions = if copy.importing {
                [("Paste", Act::Paste), ("Load file…", Act::Load)]
            } else {
                [("Copy", Act::Copy), ("Save as…", Act::SaveAs)]
            };
            self.clipped(area, |frame| {
                for (i, (title, act)) in actions.into_iter().enumerate() {
                    let step = (area.w + 8.) / 2.;
                    let (dx, dy) = if compact { (0., 48.) } else { (140., 0.) };
                    let rect = area.at(
                        i as f32 * step - dx * (1. - progress),
                        -dy * (1. - progress),
                        step - 8.,
                        36.,
                    );
                    frame.button(
                        rect,
                        frame.tr(title),
                        id(act),
                        writable && !copy.answer.busy(),
                    );
                }
            });
        }
        if copy.pending.is_some() {
            flow.gap(14.);
            self.card(flow,|frame,flow| {
                frame.words(flow,frame.tr("Use these settings on this device? They replace how it looks and behaves; its name, network, folders, pairings and identity stay as they are."),14.,frame.palette.text,false);
                flow.gap(10.);
                let row=flow.take(36.);
                if flow.draw {let w=(row.w-8.)/2.;frame.button(row.at(0.,0.,w,row.h),frame.tr("Cancel"),id(Act::Cancel),!copy.answer.busy());frame.button(row.at(w+8.,0.,w,row.h),frame.tr("Apply"),id(Act::Apply),writable && !copy.answer.busy());}
            });
        }
        if let Some(reason) = &copy.refused {
            flow.gap(8.);
            self.words(flow, self.tr(reason), 13., self.palette.bad, false);
        } else if let Some(note) = copy.note {
            flow.gap(8.);
            self.words(
                flow,
                self.tr(note.text()),
                13.,
                if note.bad() {
                    self.palette.bad
                } else {
                    self.palette.good
                },
                false,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ends_of_the_slider_are_the_smallest_and_the_largest_size_the_owner_accepts() {
        assert_eq!(Percent::scale(0., Percent::MAX), Percent::MIN);
        assert_eq!(Percent::scale(100., Percent::MAX), Percent::MAX);
        for end in [Percent::MIN, Percent::MAX] {
            assert_eq!(
                Settings {
                    scale: end,
                    ..Settings::default()
                }
                .validate(),
                Ok(()),
                "{end} is refused"
            );
        }
    }

    #[test]
    fn every_place_on_the_slider_is_a_size_the_owner_accepts() {
        for place in 0..=1000 {
            let scale = Percent::scale(f64::from(place) / 10., Percent::MAX);
            assert_eq!(
                Settings {
                    scale,
                    ..Settings::default()
                }
                .validate(),
                Ok(()),
                "{scale} at {place} is refused"
            );
        }
    }

    #[test]
    fn the_size_that_is_no_change_is_exactly_one_and_is_a_place_on_the_slider() {
        // 100 % must be 1.0 itself, or Reset and the normal size would differ by a rounding.
        assert_eq!(
            Percent::scale(Percent::place(Percent::NORMAL, Percent::MAX), Percent::MAX),
            1.0
        );
        assert_eq!(Percent::percent(1.0), 100);
    }

    #[test]
    fn a_size_goes_to_its_place_and_back_to_the_same_size() {
        // Every size the slider can make survives the trip to a place and back: what is shown is what is saved.
        let mut scale = Percent::MIN;
        while scale <= Percent::MAX + 0.001 {
            let back = Percent::scale(Percent::place(scale, Percent::MAX), Percent::MAX);
            assert!((back - scale).abs() < 0.001, "{scale} came back as {back}");
            scale += Percent::STEP;
        }
    }

    #[test]
    fn the_slider_only_goes_up_as_the_size_does() {
        let mut last = 0.;
        for place in 0..=100 {
            let scale = Percent::scale(f64::from(place), Percent::MAX);
            assert!(scale >= last, "the size went down at {place}");
            last = scale;
        }
    }

    #[test]
    fn a_size_outside_what_is_accepted_or_not_a_number_is_still_shown_somewhere() {
        assert_eq!(Percent::place(0.1, Percent::MAX), 0.);
        assert_eq!(Percent::place(9., Percent::MAX), 100.);
        assert_eq!(
            Percent::place(f32::NAN, Percent::MAX),
            Percent::place(Percent::NORMAL, Percent::MAX)
        );
        assert_eq!(
            Percent::place(f32::INFINITY, Percent::MAX),
            Percent::place(Percent::NORMAL, Percent::MAX)
        );
        // And a place outside the slider is held at its ends.
        assert_eq!(Percent::scale(-30., Percent::MAX), Percent::MIN);
        assert_eq!(Percent::scale(400., Percent::MAX), Percent::MAX);
    }

    #[test]
    fn a_window_is_never_made_narrower_than_the_narrowest_one_the_screens_are_laid_out_for() {
        // A phone of 335 logical pixels at 100 % (the NX with its display made larger) holds 110 %, a desktop window all of them.
        assert_eq!(Percent::largest(335.), 1.1);
        assert_eq!(Percent::largest(330.), 1.1);
        assert_eq!(Percent::largest(1280.), Percent::MAX);
        for width in 300..=1200 {
            let width = width as f32;
            let largest = Percent::largest(width);
            assert!(
                width / largest >= Percent::NARROWEST - 0.01,
                "{width} at {largest}"
            );
            assert!(
                (Percent::NORMAL..=Percent::MAX).contains(&largest),
                "{width} at {largest}"
            );
            assert_eq!(Percent::percent(largest) % 5, 0, "{largest} is not a step");
        }
    }

    #[test]
    fn on_a_narrow_window_the_whole_slider_is_the_sizes_it_holds_and_its_right_end_is_the_largest()
    {
        let top = Percent::largest(335.);
        assert_eq!(Percent::place(top, top), 100.);
        assert_eq!(Percent::scale(100., top), top);
        assert_eq!(Percent::scale(0., top), Percent::MIN);
        // 100 % is still exactly a place on it, and a saved size above what the window holds is shown at the right end.
        assert_eq!(
            Percent::scale(Percent::place(Percent::NORMAL, top), top),
            1.0
        );
        assert_eq!(Percent::place(1.85, top), 100.);
    }

    #[test]
    fn a_window_narrower_than_that_at_100_percent_keeps_100_percent_and_an_unknown_width_holds_back_nothing()
     {
        assert_eq!(Percent::largest(250.), Percent::NORMAL);
        for unknown in [0., -1., f32::NAN, f32::INFINITY] {
            assert_eq!(Percent::largest(unknown), Percent::MAX, "{unknown}");
        }
    }

    #[test]
    fn the_percent_is_the_whole_number_of_the_size() {
        assert_eq!(Percent::percent(0.75), 75);
        assert_eq!(Percent::percent(1.25), 125);
        assert_eq!(Percent::percent(2.0), 200);
    }
}
