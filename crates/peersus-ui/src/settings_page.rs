//! The Settings page: its groups, the rows the window itself draws, and the search over them.
use super::*;
use crate::toggle_row::{Preference, ToggleRow};
use crate::view::SearchPill;

#[derive(PartialEq)]
pub(crate) struct SettingsPage {
    pub(crate) link: Link,
    pub(crate) view: PublishedView,
    pub(crate) palette: Palette,
    pub(crate) form: view::Form,
    pub(crate) tab: State<SettingsTab>,
    pub(crate) on_tutorial: EventHandler<()>,
    /// Whether the platform has a system Back (Android). Settings has no Close of its own: the way out is Back and the bar of places, so
    /// where there is a Back gesture it is taught (see `back_hint`).
    pub(crate) system_back: bool,
    /// This device's own picture, if it has one: drawn large on the Device tab.
    pub(crate) picture: Option<avatar_view::Shared>,
    /// Peer pictures already fetched by the shared shelf; no additional requests or pixel copies.
    pub(crate) pictures: shelf::Held,
    /// The platform's own file picker, when the toolkit has no dialog (Android).
    pub(crate) file_picker: Option<link::FilePicker>,
    /// The platform's notifications, when the person can block them outside the program (Android): shown as a row of the Device tab.
    pub(crate) notifications: Option<link::NotificationsControl>,
    /// The platform's choice of which camera reads a code (Android): shown as a row of the Device tab.
    pub(crate) camera_choice: Option<link::CameraChoice>,
    /// The platform's camera and the window's width, for the test of the camera in its row (Android).
    pub(crate) camera: Option<link::CameraControl>,
    pub(crate) room: f32,
    /// Bounds for floating controls, excluding the system bars and main navigation.
    pub(crate) inset_top: f32,
    pub(crate) inset_bottom: f32,
}

/// The folder incoming files are saved in on their own, said in full so that nothing about where a file goes is hidden,
/// with the two ways to change it: choose one, or have none (then every file asks). There is no default folder.
pub(crate) fn save_folder_row(
    link: &Link,
    folder: Option<&std::path::Path>,
    palette: Palette,
) -> Element {
    let shown = folder.map_or_else(
        || i18n::tr("No folder chosen. Every file asks where it goes.").to_owned(),
        |path| path.display().to_string(),
    );
    let choose_link = link.clone();
    let choose = move |_| {
        if choose_link.read_only() {
            return;
        }
        #[cfg(not(target_os = "android"))]
        {
            let link = choose_link.clone();
            spawn(async move {
                if let Some(folder) = rfd::AsyncFileDialog::new()
                    .set_title(i18n::tr("Folder for incoming files"))
                    .pick_folder()
                    .await
                {
                    link.send(Command::PatchSettings {
                        patch: Box::new(SettingsPatch {
                            save_folder: Some(peersus_core::config::SaveFolderChange::Folder(
                                folder.path().to_path_buf(),
                            )),
                            ..SettingsPatch::default()
                        }),
                    });
                }
            });
        }
        #[cfg(target_os = "android")]
        let _ = &choose_link;
    };
    let clear_link = link.clone();
    let clear = move |_| {
        clear_link.send(Command::PatchSettings {
            patch: Box::new(SettingsPatch {
                save_folder: Some(peersus_core::config::SaveFolderChange::Default),
                ..SettingsPatch::default()
            }),
        });
    };
    let mut row = rect()
        .width(Size::fill())
        .spacing(8.)
        .child(mono(shown, palette.text, 12.));
    row = row.child(
        rect()
            .horizontal()
            .spacing(10.)
            .child(
                Button::new()
                    .on_press(choose)
                    .child(crate::i18n::tr("Choose folder")),
            )
            .maybe_child(folder.map(|_| {
                Button::new()
                    .on_press(clear)
                    .child(crate::i18n::tr("Use none"))
            })),
    );
    row.into()
}

/// Opens a web page from About: through the platform's opener where it has one (Android, where the toolkit's own launch does
/// nothing), else through the toolkit.
fn open_link(opener: Option<&crate::link::UrlOpener>, url: &str) {
    match opener {
        Some(opener) => {
            let _ = opener.open(url);
        }
        #[cfg(not(target_os = "android"))]
        None => Platform::get().open_url(url),
        #[cfg(target_os = "android")]
        None => {}
    }
}

/// What the Diagnostics summary says about the extensions: how many are installed, how many run, and the longest a running one's
/// process took to start. No name of an extension is here: a copied summary carries nothing of what one says or is called.
fn diagnostics_extensions(plugins: &[PluginInfo]) -> crate::diagnostics_page::Extensions {
    use peersus_core::model::PluginStatus;
    let running: Vec<&PluginInfo> = plugins
        .iter()
        .filter(|plugin| plugin.status == PluginStatus::Running)
        .collect();
    crate::diagnostics_page::Extensions {
        installed: plugins.len(),
        running: running.len(),
        slowest_start_ms: running
            .iter()
            .filter_map(|plugin| plugin.started_in_ms)
            .max(),
    }
}

/// The system's own way of starting Peersus with the person's session, where the platform has one.
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
fn startup_row(link: &Link, palette: Palette) -> Option<Element> {
    (!link.read_only()).then(|| {
        crate::startup_row::StartupRow {
            link: link.clone(),
            palette,
        }
        .into()
    })
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn startup_row(_link: &Link, _palette: Palette) -> Option<Element> {
    None
}

/// The state of the platform's notifications and the way to allow them. Asked of the platform each time it is drawn, so that coming back
/// from the system's settings shows what the person chose there.
#[derive(PartialEq)]
pub(crate) struct NotificationsRow {
    pub(crate) control: link::NotificationsControl,
    pub(crate) palette: Palette,
}

impl Component for NotificationsRow {
    fn render(&self) -> impl IntoElement {
        let palette = self.palette;
        let allowed = (self.control.allowed)();
        let open = self.control.open.clone();
        rect()
            .width(Size::fill())
            .padding(16.)
            .horizontal()
            .cross_align(Alignment::center())
            .content(Content::flex())
            .corner_radius(12.)
            .background(palette.surface)
            .border(state_border(palette, allowed))
            .child(
                rect()
                    .width(Size::flex(1.))
                    .child(label().text(i18n::tr("Notifications")).color(palette.text).font_size(16.).font_weight(FontWeight::BOLD))
                    .child(label().text(i18n::tr(if allowed {
                        "On: an offer of a file is shown even when the program is closed."
                    } else {
                        "Blocked: an offer of a file is not shown until you allow notifications."
                    })).color(palette.muted).font_size(13.)),
            )
            .child(Button::new().on_press(move |_| open()).child(i18n::tr(if allowed { "Settings" } else { "Allow" })))
    }
}

/// The permission to draw the panel of an offer over other applications, and the way to the screen of the system where the person gives it. Read
/// again while the row is on the screen, because the person gives it on a screen of the system and comes back to the answer already given.
#[derive(PartialEq)]
pub(crate) struct OverlayRow {
    pub(crate) control: link::OverlayControl,
    pub(crate) palette: Palette,
}

impl Component for OverlayRow {
    fn render(&self) -> impl IntoElement {
        let palette = self.palette;
        let control = self.control.clone();
        let mut allowed: State<bool> = use_state(|| (control.allowed)());
        use_hook({
            let control = control.clone();
            move || {
                let mut ticks = link::clock(unix_now, std::time::Duration::from_millis(500));
                spawn(async move {
                    loop {
                        allowed.set_if_modified((control.allowed)());
                        if ticks.changed().await.is_err() {
                            break;
                        }
                    }
                });
            }
        });
        let on = *allowed.read();
        let open = self.control.open.clone();
        rect()
            .width(Size::fill())
            .padding(16.)
            .horizontal()
            .cross_align(Alignment::center())
            .content(Content::flex())
            .corner_radius(12.)
            .background(palette.surface)
            .border(state_border(palette, on))
            .child(
                rect()
                    .width(Size::flex(1.))
                    .child(label().text(i18n::tr("Offers over other apps")).color(palette.text).font_size(16.).font_weight(FontWeight::BOLD))
                    .child(label().text(i18n::tr(if on {
                        "On: the list of the files of an offer opens over what you are doing, and Accept does not open Peersus."
                    } else {
                        "Off: the list of the files of an offer opens in Peersus. Allow it to see the list over other apps."
                    })).color(palette.muted).font_size(13.)),
            )
            .child(Button::new().on_press(move |_| open()).child(i18n::tr(if on { "Settings" } else { "Allow" })))
    }
}

pub(crate) const WINDOW: &str = "Window";
pub(crate) const WINDOW_NOTE: &str =
    "As the system: the buttons at the left on macOS, at the right elsewhere.";
pub(crate) const WINDOW_BAR_POSITION: &str = "Bar position";
// The notes of the three choices are not drawn: the card says what they are about once. Search still finds a choice by them.
pub(crate) const WINDOW_BAR_POSITION_NOTE: &str =
    "Where the window bar, with the window controls and the main navigation, appears.";
pub(crate) const WINDOW_BUTTONS: &str = "Buttons";
pub(crate) const WINDOW_BUTTONS_NOTE: &str = "Window buttons: settings, minimise, maximise and close, always in the bar, or out of it while the pointer is near the window controls button at its end.";
pub(crate) const WINDOW_BUTTONS_SIDE: &str = "Buttons side";
pub(crate) const WINDOW_BUTTONS_SIDE_NOTE: &str = "Which end of the window bar holds the window buttons, with the state and the menu beside them; the Peersus mark goes to the other end.";

pub(crate) const EXTENSION_PAGES_APART: &str = "Each extension on its own page";
pub(crate) const EXTENSION_PAGES_APART_NOTE: &str = "On, each page an extension adds has its own place in the navigation. Off, they share one place, Extensions, which switches between them; a single page keeps its own place.";
pub(crate) const DEBUGGABLE_BUILDS: &str = "Install debuggable builds";
pub(crate) const DEBUGGABLE_BUILDS_NOTE: &str =
    "On: the next update installs an APK that allows debugging. Off: it installs the normal APK.";
pub(crate) const TUTORIAL_AGAIN: &str = "Show the tutorial again";
pub(crate) const TUTORIAL_AGAIN_NOTE: &str = "A short practice with made-up devices: sending, receiving, pairing and the lists. Nothing real is sent.";

/// The desktop window in one card: the edge of its bar, how its own buttons are shown, and which end of the bar holds them, each a
/// title with its choice on the same line. The card says once what they are about.
fn window_card(
    link: &Link,
    palette: Palette,
    reduced_motion: bool,
    settings: &peersus_core::Settings,
) -> impl IntoElement {
    use peersus_core::config::{WindowButtons, WindowButtonsSide};
    let part = |title: &'static str, selector: crate::segments::Segments| {
        rect()
            .width(Size::fill())
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::Center)
            .spacing(12.)
            .child(
                label()
                    .width(Size::flex(1.))
                    .text(i18n::tr(title))
                    .color(palette.text)
                    .font_size(14.)
                    .font_weight(FontWeight::SEMI_BOLD),
            )
            .child(selector)
    };
    card(palette, WINDOW, WINDOW_NOTE)
        .child(part(
            WINDOW_BAR_POSITION,
            choice_selector(
                link,
                palette,
                reduced_motion,
                [
                    (DesktopBarPosition::Top, "Top"),
                    (DesktopBarPosition::Bottom, "Bottom"),
                ],
                settings.desktop_bar_position,
                |edge| SettingsPatch {
                    desktop_bar_position: Some(edge),
                    ..Default::default()
                },
            ),
        ))
        .child(part(
            WINDOW_BUTTONS,
            choice_selector(
                link,
                palette,
                reduced_motion,
                [
                    (WindowButtons::AlwaysShown, "Always shown"),
                    (WindowButtons::OnApproach, "Show on approach"),
                ],
                settings.window_buttons,
                |mode| SettingsPatch {
                    window_buttons: Some(mode),
                    ..Default::default()
                },
            ),
        ))
        .child(part(
            WINDOW_BUTTONS_SIDE,
            choice_selector(
                link,
                palette,
                reduced_motion,
                [
                    (WindowButtonsSide::System, "As the system"),
                    (WindowButtonsSide::Left, "Left"),
                    (WindowButtonsSide::Right, "Right"),
                ],
                settings.window_buttons_side,
                |side| SettingsPatch {
                    window_buttons_side: Some(side),
                    ..Default::default()
                },
            ),
        ))
}

fn update_channel_row(
    link: &Link,
    palette: Palette,
    reduced_motion: bool,
    saved: peersus_core::config::UpdateChannel,
) -> impl IntoElement {
    use peersus_core::config::UpdateChannel;
    choice_row(
        link,
        palette,
        reduced_motion,
        (
            "Update channel",
            "Stable receives only stable releases. Pre-release also receives test builds. If you switch to Stable, this build stays installed until a newer Stable release is available.",
        ),
        [
            (UpdateChannel::Stable, "Stable"),
            (UpdateChannel::PreRelease, "Pre-release"),
        ],
        saved,
        |channel| SettingsPatch {
            update_channel: Some(channel),
            ..Default::default()
        },
    )
}

#[derive(PartialEq)]
struct ManagedUpdateSettings {
    updates: link::ManagedUpdates,
    palette: Palette,
}

impl Component for ManagedUpdateSettings {
    fn render(&self) -> impl IntoElement {
        use link::{ManagedUpdateAction as Action, ManagedUpdateState as Status};

        let palette = self.palette;
        let mut status = use_state(|| *self.updates.state.borrow());
        let mut action_failed = use_state(|| false);
        let mut link_failed = use_state(|| false);
        let mut events = self.updates.state.clone();
        use_hook(move || {
            spawn(async move {
                loop {
                    let next = *events.borrow_and_update();
                    if *status.peek() != next {
                        status.set(next);
                        action_failed.set(false);
                    }
                    if events.changed().await.is_err() {
                        break;
                    }
                }
            })
        });

        let (words, action, progress) = match status() {
            Status::Checking => (
                i18n::tr("Checking the store for updates…").to_owned(),
                None,
                None,
            ),
            Status::Current => (
                i18n::tr("This version is up to date.").to_owned(),
                None,
                None,
            ),
            Status::Available { build } => (
                i18n::format(
                    i18n::language(),
                    "Build {build} is available from the store.",
                    &[("build", &build.to_string())],
                ),
                Some((Action::Update, "Update")),
                None,
            ),
            Status::AwaitingConsent => (
                i18n::tr("Waiting for the store’s confirmation…").to_owned(),
                None,
                None,
            ),
            Status::Downloading { downloaded, total } => {
                if total == 0 {
                    (i18n::tr("Downloading the update…").to_owned(), None, None)
                } else {
                    let percent =
                        (u128::from(downloaded.min(total)) * 100 / u128::from(total)) as u8;
                    (
                        i18n::format(
                            i18n::language(),
                            "Downloading the update… {percent}%",
                            &[("percent", &percent.to_string())],
                        ),
                        None,
                        Some(percent),
                    )
                }
            }
            Status::Ready => (
                i18n::tr("The store has downloaded the update. Restart to install it.").to_owned(),
                Some((Action::Finish, "Restart to finish")),
                None,
            ),
            Status::Installing => (
                i18n::tr("Putting the update in place…").to_owned(),
                None,
                None,
            ),
            Status::Unavailable => (
                i18n::tr(
                    "The store could not check for or apply the update. Try opening the app again.",
                )
                .to_owned(),
                None,
                None,
            ),
        };
        let control = action.map(|(action, title)| {
            let act = self.updates.act.clone();
            let on_press = move |_| action_failed.set(!act(action));
            Button::new()
                .filled()
                .on_press(on_press)
                .child(i18n::tr(title))
        });
        let channel = self.updates.channel.as_ref().map(|channel| {
            let opener = try_consume_context::<link::UrlOpener>();
            let url = channel.url.clone();
            let on_press = move |_| {
                link_failed.set(!opener.as_ref().is_some_and(|opener| opener.open(&url)));
            };
            update_card_frame(palette)
                .child(
                    label()
                        .text(i18n::tr(channel.detail))
                        .color(palette.muted)
                        .font_size(13.),
                )
                .child(
                    Button::new()
                        .on_press(on_press)
                        .child(i18n::tr(channel.title)),
                )
                .maybe_child(link_failed().then(|| {
                    label()
                        .text(i18n::tr(
                            "The store’s update channel page could not be opened.",
                        ))
                        .color(palette.muted)
                        .font_size(13.)
                }))
        });

        rect()
            .width(Size::fill())
            .spacing(14.)
            .child(
                update_card_frame(palette)
                    .child(label().text(words).color(palette.text).font_size(15.))
                    .maybe_child(progress.map(|percent| ProgressBar::new(f32::from(percent))))
                    .maybe_child(control)
                    .maybe_child(action_failed().then(|| {
                        label()
                            .text(i18n::tr("The store could not be opened for this update."))
                            .color(palette.muted)
                            .font_size(13.)
                    })),
            )
            .maybe_child(channel)
    }
}

/// A choice of one of a few on the slime selector: what was saved is wrapped, a press asks the owner to save another.
fn choice_selector<T: Copy + PartialEq + 'static, const N: usize>(
    link: &Link,
    palette: Palette,
    reduced_motion: bool,
    choices: [(T, &'static str); N],
    saved: T,
    patch: fn(T) -> SettingsPatch,
) -> crate::segments::Segments {
    let chosen = choices
        .iter()
        .position(|(choice, _)| *choice == saved)
        .unwrap_or(0);
    let send = link.clone();
    crate::segments::Segments {
        options: choices
            .iter()
            .enumerate()
            .map(|(index, (_, words))| (index.to_string(), i18n::tr(words).to_owned()))
            .collect(),
        chosen: chosen.to_string(),
        enabled: !link.read_only(),
        fill: false,
        ink: None,
        palette,
        reduced_motion,
        on_select: EventHandler::new(move |id: String| {
            if let Some((choice, _)) = id
                .parse::<usize>()
                .ok()
                .and_then(|index| choices.get(index))
            {
                send.send(Command::PatchSettings {
                    patch: Box::new(patch(*choice)),
                });
            }
        }),
    }
}

/// A settings card: its title and the words under it, with room for what it holds.
fn card(palette: Palette, title: &'static str, note: &'static str) -> Rect {
    rect()
        .width(Size::fill())
        .padding(16.)
        .spacing(10.)
        .corner_radius(12.)
        .background(palette.surface)
        .border(state_border(palette, false))
        .child(
            label()
                .text(i18n::tr(title))
                .color(palette.text)
                .font_size(16.)
                .font_weight(FontWeight::BOLD),
        )
        .child(
            label()
                .text(i18n::tr(note))
                .color(palette.muted)
                .font_size(13.),
        )
}

/// A choice of one of a few, in a card of its own.
fn choice_row<T: Copy + PartialEq + 'static, const N: usize>(
    link: &Link,
    palette: Palette,
    reduced_motion: bool,
    (title, note): (&'static str, &'static str),
    choices: [(T, &'static str); N],
    saved: T,
    patch: fn(T) -> SettingsPatch,
) -> impl IntoElement {
    card(palette, title, note).child(choice_selector(
        link,
        palette,
        reduced_motion,
        choices,
        saved,
        patch,
    ))
}

/// Where the panel of an offer is drawn over other applications: one button for each edge this screen has, the chosen one filled.
/// Controlled, as the switches are: a press asks the owner, and what the owner saved is what is marked.
#[derive(PartialEq)]
pub(crate) struct NoticePlaceRow {
    pub(crate) link: Link,
    pub(crate) palette: Palette,
    pub(crate) saved: peersus_core::config::NoticePlace,
    /// Whether this screen has a left and a right to choose as well.
    pub(crate) sides: bool,
}

impl Component for NoticePlaceRow {
    fn render(&self) -> impl IntoElement {
        let palette = self.palette;
        let shown = view::notice_place_shown(self.saved, self.sides);
        let buttons = view::notice_places(self.sides)
            .iter()
            .map(|&(place, word)| -> Element {
                let link = self.link.clone();
                let button = Button::new()
                    .on_press(move |_| {
                        link.send(Command::PatchSettings {
                            patch: Box::new(SettingsPatch {
                                notice_place: Some(place),
                                ..Default::default()
                            }),
                        });
                    })
                    .child(text::caption(i18n::tr(word)));
                if place == shown {
                    button.filled().into()
                } else {
                    button.into()
                }
            });
        rect()
            .width(Size::fill())
            .padding(16.)
            .spacing(10.)
            .corner_radius(12.)
            .background(palette.surface)
            .border(state_border(palette, false))
            .child(label().text(i18n::tr("Where an offer appears")).color(palette.text).font_size(16.).font_weight(FontWeight::BOLD))
            .child(
                label()
                    .text(i18n::tr("The edge of the screen where an offer of a file is shown over what you are doing."))
                    .color(palette.muted)
                    .font_size(13.),
            )
            .child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::wrap_spacing(10.))
                    .spacing(10.)
                    .children(buttons),
            )
    }
}

/// Whether the system leaves this program out of its battery optimisation, and the way to the screen of the system where the person chooses.
/// Read again while the row is on the screen, because the person decides it there and comes back to the answer already given. It states
/// what the system says and does not ask for the exemption itself.
#[derive(PartialEq)]
pub(crate) struct BatteryRow {
    pub(crate) control: link::BatteryControl,
    pub(crate) palette: Palette,
}

impl Component for BatteryRow {
    fn render(&self) -> impl IntoElement {
        let palette = self.palette;
        let control = self.control.clone();
        let mut unrestricted: State<bool> = use_state(|| (control.unrestricted)());
        use_hook({
            let control = control.clone();
            move || {
                let mut ticks = link::clock(unix_now, std::time::Duration::from_millis(500));
                spawn(async move {
                    loop {
                        unrestricted.set_if_modified((control.unrestricted)());
                        if ticks.changed().await.is_err() {
                            break;
                        }
                    }
                });
            }
        });
        let on = *unrestricted.read();
        let open = self.control.open.clone();
        rect()
            .width(Size::fill())
            .padding(16.)
            .horizontal()
            .cross_align(Alignment::center())
            .content(Content::flex())
            .corner_radius(12.)
            .background(palette.surface)
            .border(state_border(palette, on))
            .child(
                rect()
                    .width(Size::flex(1.))
                    .child(label().text(i18n::tr("Battery")).color(palette.text).font_size(16.).font_weight(FontWeight::BOLD))
                    .child(label().text(i18n::tr(if on {
                        "On: the network of the background service keeps working while the phone is idle."
                    } else {
                        "Limited: while the phone is idle the system may cut the network of the background service. Allow it in the battery settings."
                    })).color(palette.muted).font_size(13.)),
            )
            .child(Button::new().on_press(move |_| open()).child(i18n::tr("Settings")))
    }
}

/// The privileged providers (a `link::PrivilegedProviders`): each in the order it is tried, with its state, the one in use marked, and
/// one button that asks the one in use for the application's permission, shared by every setting that uses it.
pub(crate) struct PrivilegedRow {
    pub(crate) control: link::PrivilegedProviders,
    pub(crate) palette: Palette,
}

impl PartialEq for PrivilegedRow {
    fn eq(&self, other: &Self) -> bool {
        self.control == other.control && self.palette == other.palette
    }
}

impl Component for PrivilegedRow {
    fn render(&self) -> impl IntoElement {
        let read = self.control.list.clone();
        // A timed grant can expire without a new Binder reply. No clock-driven redraws for permanent grants.
        let snapshot = move || {
            let list = read();
            let timed = list
                .iter()
                .any(|p| matches!(p.status, link::ProviderStatus::AllowedUntil(_)));
            (
                list,
                if timed {
                    unix_now().saturating_mul(1000)
                } else {
                    0
                },
            )
        };
        let mut providers = use_state(&snapshot);
        use_hook(move || {
            let mut ticks = link::clock(unix_now, std::time::Duration::from_millis(500));
            spawn(async move {
                loop {
                    providers.set_if_modified(snapshot());
                    if ticks.changed().await.is_err() {
                        break;
                    }
                }
            });
        });
        let palette = self.palette;
        let request = self.control.request.clone();
        let snapshot = providers.read();
        let list = &snapshot.0;
        let now_ms = snapshot.1;
        let selected = list
            .iter()
            .find(|provider| provider.in_use)
            .map(|p| p.status.at(now_ms));
        let in_use = selected.is_some_and(link::ProviderStatus::allows);
        list.iter().fold(
            rect()
                .width(Size::fill())
                .padding(16.)
                .spacing(8.)
                .corner_radius(12.)
                .background(palette.surface)
                .border(state_border(palette, in_use))
                .child(
                    label()
                        .text(i18n::tr("Binder"))
                        .color(palette.text)
                        .font_size(16.)
                        .font_weight(FontWeight::BOLD),
                )
                .child(
                    label()
                        .text(i18n::tr("One permission covers all privileged features. Services are tried in this order."))
                        .color(palette.muted)
                        .font_size(13.),
                ),
            |card, provider| {
                let status = provider.status.at(now_ms);
                let mut words = i18n::tr(status.words()).to_string();
                if let link::ProviderStatus::AllowedUntil(until) = status {
                    let minutes = until.saturating_sub(now_ms).div_ceil(60_000);
                    words = format!("{words} · {} {}", minutes, i18n::tr("min left"));
                }
                // The first that is there is the one used; it says so only when it works, otherwise it is the one tried first.
                if provider.in_use {
                    let role = if status.allows() { "in use" } else { "tried first" };
                    words = format!("{words} · {}", i18n::tr(role));
                }
                card.child(
                    rect()
                        .width(Size::fill())
                        .horizontal()
                        .cross_align(Alignment::center())
                        .content(Content::flex())
                        .padding((8., 12.))
                        .corner_radius(8.)
                        .background(if provider.in_use { palette.raised } else { palette.surface })
                        .border(
                            Border::new()
                                .fill(if provider.in_use { palette.send } else { palette.border })
                                .width(1.)
                                .alignment(BorderAlignment::Inner),
                        )
                        .child(
                            label()
                                .width(Size::flex(1.))
                                .text(provider.name.clone())
                                .color(if provider.in_use { palette.text } else { palette.muted })
                                .font_size(15.),
                        )
                        .child(
                            label()
                                .text(words)
                                .color(match status {
                                    link::ProviderStatus::Allowed | link::ProviderStatus::AllowedUntil(_) => palette.good,
                                    link::ProviderStatus::NotRunning | link::ProviderStatus::Waiting => palette.muted,
                                    _ => palette.bad,
                                })
                                .font_size(13.),
                        ),
                )
            },
        )
        .child(
            Button::new()
                .on_press(move |_| request())
                .enabled(selected != Some(link::ProviderStatus::Waiting))
                .child(i18n::tr("Request permission")),
        )
    }
}

/// A platform consent with a live status and its own dialog (a `link::ServiceSetting`). A row that can be turned on and off
/// shows a switch whose position is the platform's real state, read again while it is on screen.
pub(crate) struct ProviderRow {
    pub(crate) title: &'static str,
    pub(crate) status: std::sync::Arc<dyn Fn() -> String + Send + Sync>,
    pub(crate) open: std::sync::Arc<dyn Fn() + Send + Sync>,
    pub(crate) switch: Option<link::PlatformSwitch>,
    pub(crate) palette: Palette,
}

impl PartialEq for ProviderRow {
    fn eq(&self, other: &Self) -> bool {
        self.title == other.title
            && std::sync::Arc::ptr_eq(&self.open, &other.open)
            && self.switch == other.switch
            && self.palette == other.palette
    }
}

impl Component for ProviderRow {
    fn render(&self) -> impl IntoElement {
        let read = self.status.clone();
        let read_on = self.switch.as_ref().map(|switch| switch.on.clone());
        let mut status = use_state(|| read());
        let mut on = use_state(|| read_on.as_ref().is_some_and(|on| on()));
        use_hook(move || {
            let mut ticks = link::clock(unix_now, std::time::Duration::from_millis(500));
            spawn(async move {
                loop {
                    status.set_if_modified(read());
                    if let Some(read_on) = &read_on {
                        on.set_if_modified(read_on());
                    }
                    if ticks.changed().await.is_err() {
                        break;
                    }
                }
            });
        });
        let palette = self.palette;
        let open = self.open.clone();
        let enabled = *on.read();
        let header = rect()
            .width(Size::fill())
            .horizontal()
            .cross_align(Alignment::center())
            .content(Content::flex())
            .spacing(12.)
            .child(
                rect()
                    .width(Size::flex(1.))
                    .spacing(2.)
                    .child(
                        label()
                            .text(i18n::tr(self.title))
                            .color(palette.text)
                            .font_size(16.)
                            .font_weight(FontWeight::BOLD),
                    )
                    .maybe_child(self.switch.is_some().then(|| {
                        label()
                            .text(i18n::tr(if enabled { "On" } else { "Off" }))
                            .color(if enabled { palette.send } else { palette.muted })
                            .font_size(13.)
                            .font_weight(FontWeight::BOLD)
                    })),
            )
            .maybe_child(self.switch.clone().map(|switch| {
                Switch::new(WritableSetter::new(enabled, move |value: bool| {
                    (switch.set)(value)
                }))
            }));
        rect()
            .width(Size::fill())
            .padding(16.)
            .spacing(8.)
            .corner_radius(12.)
            .background(palette.surface)
            .border(state_border(palette, enabled))
            .child(header)
            .child(
                label()
                    .text(status.read().clone())
                    .color(palette.muted)
                    .font_size(13.),
            )
            .child(
                Button::new()
                    .on_press(move |_| open())
                    .child(i18n::tr("Settings")),
            )
    }
}

/// The folder that incoming files are saved in on their own, on a phone: where the folder is not a path, so it is not a setting of the program but
/// of the platform, which keeps it and is asked. Read again while the row is on the screen, because the system's picker answers to the platform
/// and not to the program, and the person comes back to the row with the answer already given.
#[derive(PartialEq)]
pub(crate) struct SavedFolderRow {
    pub(crate) sink: link::FolderSink,
    pub(crate) palette: Palette,
}

impl Component for SavedFolderRow {
    fn render(&self) -> impl IntoElement {
        let palette = self.palette;
        let sink = self.sink.clone();
        let mut tree: State<Option<String>> = use_state(|| (sink.saved)());
        use_hook({
            let sink = sink.clone();
            move || {
                let mut ticks = link::clock(unix_now, std::time::Duration::from_millis(500));
                spawn(async move {
                    loop {
                        tree.set_if_modified((sink.saved)());
                        if ticks.changed().await.is_err() {
                            break;
                        }
                    }
                });
            }
        });
        // The address is the system's own text and says nothing a person can read, so what is shown is whether a folder is chosen; the system's
        // picker shows its name when it is opened.
        let chosen = tree.read().is_some();
        let (choose, forget) = (sink.choose_saved.clone(), sink.forget_saved.clone());
        let mut row = rect().width(Size::fill()).spacing(8.).child(mono(
            i18n::tr(if chosen {
                "A folder is chosen. Files go straight into it."
            } else {
                "No folder chosen. Every file asks where it goes."
            }),
            palette.text,
            12.,
        ));
        row = row.child(
            rect()
                .horizontal()
                .spacing(10.)
                .child(
                    Button::new()
                        .on_press(move |_| choose())
                        .child(i18n::tr("Choose folder")),
                )
                .maybe_child(chosen.then(|| {
                    let mut tree = tree;
                    Button::new()
                        .on_press(move |_| {
                            forget();
                            tree.set(None);
                        })
                        .child(i18n::tr("Use none"))
                })),
        );
        row
    }
}

/// What a line of the list of back cameras says, said in words: a wide lens (short focal length), the main one, or a long one, with the
/// nearest it can focus on, because those two numbers are what tells which camera sees a screen held at a hand's length.
pub(crate) fn camera_words(line: &str) -> Option<(String, String, bool)> {
    let mut parts = line.split('\t');
    let id = parts.next()?.to_owned();
    let tenths: u32 = parts.next()?.parse().ok()?;
    let centimetres: u32 = parts.next()?.parse().ok()?;
    let chosen = parts.next()? == "1";
    let kind = match tenths {
        0 => "Camera",
        1..=39 => "Wide",
        40..=79 => "Main",
        _ => "Zoom",
    };
    let near = if centimetres == 0 {
        String::new()
    } else {
        format!(" · {centimetres} cm")
    };
    Some((id.clone(), format!("{} {id}{near}", i18n::tr(kind)), chosen))
}

/// The choice of the camera that reads a code: one button for each back camera of the phone, and one that leaves the choice to the program.
/// The camera that is open starts again on the one chosen, so the circle of scanning, in Peers, shows what that camera makes of a screen.
#[derive(PartialEq)]
pub(crate) struct CameraRow {
    pub(crate) link: Link,
    pub(crate) choice: link::CameraChoice,
    pub(crate) camera: Option<link::CameraControl>,
    pub(crate) room: f32,
    pub(crate) palette: Palette,
}

impl Component for CameraRow {
    fn render(&self) -> impl IntoElement {
        let palette = self.palette;
        // The list is asked once for each drawing, and a press is remembered here at once, so the buttons answer before the phone does.
        let mut picked: State<Option<String>> = use_state(|| None);
        let lines = (self.choice.list)();
        let cameras: Vec<(String, String, bool)> = lines.lines().filter_map(camera_words).collect();
        let current = picked.read().clone().unwrap_or_else(|| {
            cameras
                .iter()
                .find(|camera| camera.2)
                .map(|camera| camera.0.clone())
                .unwrap_or_default()
        });
        let button = |id: String, words: String| -> Element {
            let choose = self.choice.choose.clone();
            let selected = current == id;
            let target = id.clone();
            let button = Button::new()
                .width(Size::fill())
                .on_press(move |_| {
                    picked.set(Some(target.clone()));
                    choose(&target);
                })
                .child(words);
            if selected {
                button.filled().into()
            } else {
                button.into()
            }
        };
        // A grid of two columns: every button fills a cell of the same width, and a last row of one leaves its second cell empty, so that
        // the buttons line up in columns and none runs off the edge of the card or breaks its words.
        let cell = |content: Option<Element>| -> Element {
            let mut cell = rect().width(Size::flex(1.));
            if let Some(content) = content {
                cell = cell.child(content);
            }
            cell.into()
        };
        let mut buttons: Vec<Element> =
            vec![button(String::new(), i18n::tr("Automatic").to_owned())];
        for (id, words, _) in cameras {
            buttons.push(button(id, words));
        }
        let mut row = rect().width(Size::fill()).spacing(8.);
        for pair in buttons.chunks(2) {
            row = row.child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .spacing(8.)
                    .child(cell(Some(pair[0].clone())))
                    .child(cell(pair.get(1).cloned())),
            );
        }
        // The test: the camera is started here, in the row, and its picture is shown under the buttons, so that each camera is chosen by
        // looking at what it shows of a screen. It is the same scan as the circle of Peers (a code read here is joined all the same), and
        // it is closed when this page is left.
        let owner_said: State<Option<String>> = use_state(|| None);
        let CodeScan {
            looking,
            picture,
            open,
            stop,
        } = use_code_scan(&self.link, self.camera.clone(), self.room, owner_said);
        let shown = picture.read().clone();
        let scanning = looking() == view::Looking::Scanning;
        let test: Element = match shown {
            Some(picture) => CameraCircle {
                picture,
                room: self.room,
                palette,
                on_stop: stop.clone(),
            }
            .into(),
            None if scanning => label()
                .text(i18n::tr("starting the camera"))
                .color(palette.muted)
                .font_size(14.)
                .into(),
            None => {
                let open = open.clone();
                Button::new()
                    .width(Size::fill())
                    .on_press(move |_| open.call(()))
                    .child(i18n::tr("Test the camera"))
                    .into()
            }
        };
        rect()
            .width(Size::fill())
            .padding(16.)
            .spacing(10.)
            .corner_radius(12.)
            .background(palette.surface)
            .border(
                Border::new()
                    .fill(palette.border)
                    .width(1.)
                    .alignment(BorderAlignment::Inner),
            )
            .child(
                label()
                    .text(i18n::tr("Camera"))
                    .color(palette.text)
                    .font_size(16.)
                    .font_weight(FontWeight::BOLD),
            )
            .child(
                label()
                    .text(i18n::tr(
                        "Choose the camera that reads a code, and press Test to see what it shows.",
                    ))
                    .color(palette.muted)
                    .font_size(13.),
            )
            .child(row)
            .child(
                rect()
                    .width(Size::fill())
                    .cross_align(Alignment::center())
                    .child(test),
            )
    }
}

impl Component for SettingsPage {
    fn render(&self) -> impl IntoElement {
        let palette = self.palette;
        let settings = &self.view.settings;
        let desktop_bar = self.form.header_has_window_buttons();
        let (bar_top, bar_bottom) = if desktop_bar {
            self.form
                .window_bar(settings.desktop_bar_position)
                .clearance()
        } else {
            (0., 0.)
        };
        // The search is a round button at the foot of the page that grows into its field (see `search_pill`), the same on every form.
        // Whether it is open is kept here, because choosing a result closes it; what its field holds is read here, for what it finds.
        let mut search_state = use_state(view::SearchOpen::default);
        let licences = try_consume_context::<std::sync::Arc<[link::Licence]>>().unwrap_or_default();
        let mut opened_licence = use_state(|| None::<(&'static str, String)>);
        let mut search = field::editor(field::Profile::SEARCH);
        let search_id = use_hook(AccessibilityId::new_unique);
        let typed = search.editor().read().committed_text();
        let searching = !typed.trim().is_empty();
        // How wide this page is, for the field that grows to fill it.
        let mut page_width = use_state(|| 0.);
        let origin = use_state(|| None::<f32>);
        let requested = use_state(|| None::<settings_search::Target>);
        let selected = use_state(|| None::<settings_search::Target>);
        let landed: State<Option<f32>> = use_state(|| None);
        let go_to: State<Option<f32>> = use_state(|| None);
        let mut tap = use_state(view::Tap::default);
        let navigation = settings_navigation::Navigation {
            requested,
            selected,
            found: landed,
            tap,
        };
        provide_context(navigation);
        let name = use_state(|| settings.device_name.clone());
        let save_link = self.link.clone();
        let save_name = move |_| {
            let value = name.read().trim().to_owned();
            if !value.is_empty() {
                save_link.send(Command::PatchSettings {
                    patch: Box::new(SettingsPatch {
                        device_name: Some(value),
                        ..Default::default()
                    }),
                });
            }
        };
        // The picture is read and decoded off the window's thread, and a refusal is said in words under
        // the buttons. The owner is given the pixels, never the file or its path.
        let mut picture_refused: State<Option<&'static str>> = use_state(|| None);
        let choose_link = self.link.clone();
        let file_picker = self.file_picker.clone();
        let choose_picture = move |_| {
            let link = choose_link.clone();
            if link.read_only() {
                picture_refused.set(Some(link::READ_ONLY));
                return;
            }
            // A platform with no dialog of the toolkit's (Android) gives its own picker: one file comes back open, with
            // no path, and is decoded from where it is, under the same limits as a file on a disk. What a provider
            // hands over beyond the one asked for is let go of, or it would stay open in the registry for good.
            if let Some(picker) = file_picker.clone() {
                picker.picked.opened();
                (picker.open)(false);
                let mut said = link::await_picked(
                    picker.picked.clone(),
                    link::LOOK_EVERY,
                    link::PICKER_PATIENCE,
                );
                let picked = picker.picked.clone();
                spawn(async move {
                    while let Some(taken) = said.recv().await {
                        if let Some((used, rest)) = view::picture_choice(&taken.files) {
                            picked.release(&rest);
                            if let Some(file) = picked.take_file(used.0) {
                                match link.blocking(move || avatar_file::read_file(file)).await {
                                    Ok(Ok(picture)) => {
                                        picture_refused.set(None);
                                        let client = link.client().clone();
                                        let _ = client
                                            .command(Command::SetProfilePicture { picture })
                                            .await;
                                    }
                                    Ok(Err(refused)) => picture_refused.set(Some(refused.words())),
                                    Err(_) => {
                                        picture_refused.set(Some("That picture could not be read."))
                                    }
                                }
                            }
                        }
                        if taken.refused > 0 {
                            picture_refused.set(Some("That picture could not be kept; try again."));
                        }
                        if !taken.still_open {
                            break;
                        }
                    }
                });
                return;
            }
            spawn(async move {
                #[cfg(not(target_os = "android"))]
                if let Some(file) = rfd::AsyncFileDialog::new()
                    .set_title(i18n::tr("Choose a profile picture (PNG or JPEG)"))
                    .pick_file()
                    .await
                {
                    let path = file.path().to_path_buf();
                    match link.blocking(move || avatar_file::read(&path)).await {
                        Ok(Ok(picture)) => {
                            picture_refused.set(None);
                            let client = link.client().clone();
                            let _ = client.command(Command::SetProfilePicture { picture }).await;
                        }
                        Ok(Err(refused)) => picture_refused.set(Some(refused.words())),
                        Err(_) => picture_refused.set(Some("That picture could not be read.")),
                    }
                }
                // Android always has a picker of its own (the branch above), so with none there is nothing to open.
                #[cfg(target_os = "android")]
                {
                    let _ = &link;
                    picture_refused.set(Some("This phone has no way to choose a picture here."));
                }
            });
        };
        let remove_link = self.link.clone();
        let remove_picture = move |_| {
            picture_refused.set(None);
            remove_link.send(Command::ClearProfilePicture {});
        };

        let appearance::Preview(mut theme_preview) = consume_context::<appearance::Preview>();
        // The theme on the slime selector; on a phone each name gets an equal share and a long one ends in "…".
        let theme_selector = || {
            let link = self.link.clone();
            let themes = [
                (ThemeChoice::System, "System"),
                (ThemeChoice::Light, "Light"),
                (ThemeChoice::Dark, "Dark"),
                (ThemeChoice::Custom, "Custom"),
            ];
            crate::segments::Segments {
                options: themes
                    .iter()
                    .enumerate()
                    .map(|(index, (_, words))| (index.to_string(), i18n::tr(words).to_owned()))
                    .collect(),
                chosen: themes
                    .iter()
                    .position(|(theme, _)| *theme == settings.theme)
                    .unwrap_or(0)
                    .to_string(),
                enabled: !self.link.read_only(),
                fill: self.form == view::Form::Compact,
                ink: None,
                palette,
                reduced_motion: settings.reduced_motion,
                on_select: EventHandler::new(move |id: String| {
                    let Some((theme, _)) =
                        id.parse::<usize>().ok().and_then(|index| themes.get(index))
                    else {
                        return;
                    };
                    theme_preview.set(None);
                    link.send(Command::PatchSettings {
                        patch: Box::new(SettingsPatch {
                            theme: Some(*theme),
                            ..Default::default()
                        }),
                    });
                }),
            }
        };

        let toggle =
            |text: &'static str, note: &'static str, on: bool, which: Preference| -> Element {
                ToggleRow {
                    link: self.link.clone(),
                    palette,
                    text,
                    note,
                    on,
                    which,
                }
                .into()
            };

        let tab = self.tab;
        // A search jump lays out the target at its final position for the scroll anchor.
        let (tab_offset, tab_opacity) = use_tab_entrance(
            tab(),
            settings.reduced_motion || navigation.requested.read().is_some(),
        );
        let card = |children: Vec<Element>| -> Element {
            let mut card = rect()
                .width(Size::fill())
                .padding(18.)
                .spacing(8.)
                .corner_radius(12.)
                .background(palette.surface)
                .border(
                    Border::new()
                        .fill(palette.border)
                        .width(1.)
                        .alignment(BorderAlignment::Inner),
                );
            for child in children {
                card = card.child(child);
            }
            card.into()
        };
        let fact = |name: &'static str, value: String| -> Element {
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                // The name takes what the value leaves and wraps at its spaces. The value is one line and never more than a share of
                // the row, cut with an ellipsis beyond that: it may be a name a person typed, of any length, and the word that says
                // what it is must keep room to be read whole.
                .child(
                    label()
                        .text(i18n::tr(name))
                        .color(palette.muted)
                        .font_size(14.)
                        .width(Size::flex(1.)),
                )
                .child(sliding_line::scroll(
                    text::caption(value)
                        .max_width(Size::percent(50.))
                        .color(palette.text)
                        .font_size(14.)
                        .font_weight(FontWeight::BOLD),
                ))
                .into()
        };

        // The platform's settings for services that an installed extension uses; none with no such extension, and none on a desktop.
        let service_settings: Vec<link::ServiceSetting> =
            try_consume_context::<Vec<link::ServiceSetting>>()
                .unwrap_or_default()
                .into_iter()
                .filter(|setting| view::wants_service(&self.view.plugins, setting.service))
                .collect();
        let searched_settings: Vec<(&'static str, &'static str)> = service_settings
            .iter()
            .map(|setting| (setting.title, setting.search))
            .collect();
        // Nothing about updates is drawn in a build that has none.
        let update = view::update_panel(&self.view.update);
        let managed_updates = try_consume_context::<link::ManagedUpdates>();
        let self_updates =
            update.as_ref().is_some_and(|panel| panel.switches) && managed_updates.is_none();
        let debuggable_builds = cfg!(target_os = "android") && self_updates;
        let build = |which: SettingsTab| -> Element {
            match which {
            SettingsTab::Overview => {
                let moving = self.view.transfers.iter().filter(|t| t.stoppable()).count();
                let online = self.view.devices.iter().filter(|d| d.presence == Presence::Online).count();
                let running = self.view.plugins.iter().filter(|p| p.status == PluginStatus::Running).count();
                let totals = self.view.file_totals();
                rect()
                    .width(Size::fill())
                    .spacing(14.)
                    .child(section("HOW THINGS STAND", palette))
                    .child(card(vec![
                        fact("This device", settings.device_name.clone()),
                        fact("Appearance", i18n::tr(&format!("{:?}", settings.theme)).to_owned()),
                        fact("Internet relays", i18n::tr(if settings.network.allow_relay { "on" } else { "off" }).to_owned()),
                        fact("Runs in the background", i18n::tr(if settings.background { "yes" } else { "no" }).to_owned()),
                        fact("Version", view::running_version(&self.view.update).to_owned()),
                        fact("Updates", i18n::tr(view::update_word(self.view.update.status)).to_owned()),
                    ]))
                    .child(card(vec![
                        fact("Paired devices", i18n::format(i18n::language(), "{total} ({online} online)", &[("total", &self.view.devices.len().to_string()), ("online", &online.to_string())])),
                        fact("Transfers in progress", moving.to_string()),
                        fact("Extensions", i18n::format(i18n::language(), "{total} ({running} running)", &[("total", &self.view.plugins.len().to_string()), ("running", &running.to_string())])),
                    ]))
                    // What moved, said of the history the list still holds: Clear and forgetting a device take their lines out of it, and it keeps
                    // the thousand latest, so these are the files of that record and not of every day since the first.
                    .child(card(vec![
                        fact("Files sent", totals.sent.to_string()),
                        fact("Files received", totals.received.to_string()),
                        fact("Files in all", totals.total.to_string()),
                    ]))
                    // The first thing a phone shows is this group: the practice is offered where it is found without scrolling to About, which
                    // keeps its own button too.
                    .child(card({
                        let on_tutorial = self.on_tutorial.clone();
                        vec![
                            label().text(i18n::tr(TUTORIAL_AGAIN_NOTE)).color(palette.muted).font_size(13.).into(),
                            Button::new().on_press(move |_| on_tutorial.call(())).child(i18n::tr(TUTORIAL_AGAIN)).into(),
                        ]
                    }))
                    .into()
            }
            SettingsTab::Device => rect()
                .width(Size::fill())
                .spacing(14.)
                .child(section("THIS DEVICE", palette))
                .child(
                    rect()
                        .width(Size::fill())
                        .horizontal()
                        .cross_align(Alignment::Center)
                        .main_align(Alignment::SpaceBetween)
                        .spacing(16.)
                        // The picture is the button: pressing it opens the picker. A separate "Choose a picture"
                        // button did nothing a press on the picture does not, and took room that a phone lacks.
                        // The press is on this wrapper and not on `Avatar`, which every list of devices also draws.
                        .child(
                            rect()
                                .on_press(choose_picture.clone())
                                .child(avatar_view::Avatar {
                                    picture: self.picture.as_ref().map(|shared| shared.0.clone()),
                                    name: settings.device_name.clone(),
                                    size: 96.,
                                    palette,
                                }),
                        )
                        // The picture at the left edge and Remove at the right, with only the one gap between them when the row is
                        // narrow (a phone, a translated "Remove"): its caption is one line and never broken inside the word.
                        .child(
                            Button::new()
                                .on_press(remove_picture.clone())
                                .enabled(self.picture.is_some())
                                .child(text::caption(crate::i18n::tr("Remove"))),
                        ),
                )
                .children(picture_refused.read().iter().map(|words| {
                    label().text(i18n::tr(words)).color(palette.muted).font_size(13.)
                }))
                .child(if self.form.ask_stacks_field_and_button() {
                    rect()
                        .width(Size::fill())
                        .spacing(10.)
                        .child(field::device_name(name).width(Size::fill()))
                        .child(Button::new().filled().on_press(save_name.clone()).width(Size::fill()).child(crate::i18n::tr("Save")))
                } else {
                    rect()
                        .width(Size::fill())
                        .max_width(Size::px(460.))
                        .content(Content::flex())
                        .horizontal()
                        .spacing(10.)
                        .child(field::device_name(name).width(Size::flex(1.)))
                        .child(Button::new().filled().on_press(save_name.clone()).child(crate::i18n::tr("Save")))
                })
                .child(language_picker::Picker {
                    link: self.link.clone(),
                    settings: settings.clone(),
                    choices: view::language_choices(&self.view.languages, i18n::messages()),
                    current: view::wanted_language(settings.language, &self.view.languages),
                    palette,
                    inset_top: self.inset_top + bar_top,
                    inset_bottom: self.inset_bottom + bar_bottom,
                    // On a phone this page lies on the panel of the Settings overlay, whose colour is lifted; elsewhere on the page's own.
                    ground: if self.form.settings_places_come_from_the_top() { palette.raised } else { palette.background },
                })
                .child(interface_size::Picker { link: self.link.clone(), settings: settings.clone(), palette })
                .child(toggle(
                    "Run in the background",
                    "Start without opening a window.",
                    settings.background,
                    Preference::Background,
                ))
                .maybe_child(startup_row(&self.link, palette))
                .maybe_child(cfg!(target_os = "android").then(|| {
                    toggle(
                        "Two fingers open Settings",
                        "Touch the screen with two fingers to bring Settings down from the top. It does nothing while Settings is already open.",
                        settings.two_finger_settings,
                        Preference::TwoFingerSettings,
                    )
                }))
                .maybe_child(cfg!(target_os = "android").then(|| {
                    toggle(
                        "Back twice to leave",
                        "Leaving with Back takes a second press soon after the first, so that Back pressed by accident does not close Peersus.",
                        settings.back_twice_to_leave,
                        Preference::BackTwiceToLeave,
                    )
                }))
                .maybe_child(self.notifications.clone().map(|control| -> Element { NotificationsRow { control, palette }.into() }))
                .maybe_child(try_consume_context::<link::OverlayControl>().map(|control| -> Element { OverlayRow { control, palette }.into() }))
                // The panel exists where the platform can draw over other applications, and there it has a top and a bottom; on a
                // desktop that can show one it has the sides as well.
                .maybe_child(try_consume_context::<link::OverlayControl>().map(|_| -> Element {
                    NoticePlaceRow { link: self.link.clone(), palette, saved: settings.notice_place, sides: false }.into()
                }))
                .maybe_child(desktop_panel().then(|| -> Element {
                    NoticePlaceRow { link: self.link.clone(), palette, saved: settings.notice_place, sides: true }.into()
                }))
                .maybe_child(try_consume_context::<link::BatteryControl>().map(|control| -> Element { BatteryRow { control, palette }.into() }))
                .maybe_child(try_consume_context::<link::PrivilegedProviders>().map(|control| -> Element { PrivilegedRow { control, palette }.into() }))
                .children(service_settings.iter().cloned().map(|setting| {
                    ProviderRow { title: setting.title, status: setting.status, open: setting.open, switch: Some(setting.switch), palette }
                }))
                .maybe_child(self.camera_choice.clone().map(|choice| -> Element {
                    CameraRow { link: self.link.clone(), choice, camera: self.camera.clone(), room: self.room, palette }.into()
                }))
                .child(section("PRIVACY", palette))
                .child(toggle(
                    "Private mode",
                    "Off: your paired devices see this device online, with its name, picture and statuses. On: this device stays connected and sees them, but tells them nothing about itself, so they show it as offline, and extensions send nothing on their own. Sending a file to a device, or choosing a device in an extension, shows this device to that one device until a short while after you are done.",
                    settings.private_mode,
                    Preference::PrivateMode,
                ))
                .child(section("OUTGOING FILES", palette))
                .child(toggle(
                    "Send instantly",
                    "Off: after choosing where to send, you hold the circle until it fills, so a wrong choice costs nothing. On: touching the circle sends at once.",
                    settings.send_instantly,
                    Preference::SendInstantly,
                ))
                .child(toggle(
                    "Continue interrupted transfers",
                    "Off: a file whose connection breaks starts over the next time it is sent. On: what arrived is kept, hidden, in the folder it was being saved to, and when the device is back the same file goes on from there; both devices check that the file is the same before anything is reused. Works for files of 8 MB and more, while the sending device keeps Peersus running, and needs this switched on at both devices. A part that is never continued is removed after seven days.",
                    settings.resume_transfers,
                    Preference::ResumeTransfers,
                ))
                // Experimental, and only where there is an adapter for the platform's Bluetooth: elsewhere the switch would do nothing.
                .maybe_child(cfg!(any(target_os = "linux", target_os = "android")).then(|| -> Element { section("EXPERIMENTAL", palette).into() }))
                .maybe_child(cfg!(any(target_os = "linux", target_os = "android")).then(|| {
                    toggle(
                        "Devices nearby",
                        "Off: nothing is announced and nothing is listened for. On: while this window is open, this device listens for devices nearby and can be found by them. With Receive open it says that it takes files: files listed on a paired device held right next to it are sent at once, and a device that is not paired can offer its files when it is brought near; each file is asked about here. With Peers open it says that it is there to be paired with, and Peers lists the devices nearby that say so. Uses Bluetooth.",
                        settings.nearby_send,
                        Preference::NearbySend,
                    )
                }))
                .maybe_child(
                    self.view
                        .nearby_trouble
                        .filter(|_| settings.nearby_send && cfg!(any(target_os = "linux", target_os = "android")))
                        .map(|trouble| -> Element {
                            label()
                                .text(i18n::tr(nearby_trouble_words(trouble)))
                                .color(palette.muted)
                                .font_size(14.)
                                .into()
                        }),
                )
                .maybe_child((settings.nearby_send && cfg!(any(target_os = "linux", target_os = "android"))).then(|| -> Element {
                    NearRow {
                        link: self.link.clone(),
                        palette,
                        saved: settings.nearby_near_at,
                        strongest: self.view.nearby_strongest.filter(|_| self.view.nearby_measuring),
                    }
                    .into()
                }))
                .child(section("INCOMING FILES", palette))
                .child(toggle(
                    "Save incoming files on their own",
                    "Off: you are asked where each file goes. On: files go straight to the folder below, without asking.",
                    settings.auto_save,
                    Preference::AutoSave,
                ))
                .child(match try_consume_context::<link::FolderSink>() {
                    Some(sink) => SavedFolderRow { sink, palette }.into(),
                    None => save_folder_row(&self.link, settings.save_folder.as_deref(), palette),
                })
                .maybe_child((update.is_some() || managed_updates.is_some()).then(|| section("UPDATES", palette)))
                .maybe_child(if let Some(updates) = managed_updates.clone() {
                    Some(ManagedUpdateSettings { updates, palette }.into_element())
                } else {
                    update.as_ref().map(|panel| update_card(&self.link, panel, palette))
                })
                .maybe_child(self.view.update.channel.filter(|_| self_updates).map(|channel| update_channel_row(&self.link, palette, settings.reduced_motion, channel)))
                .maybe_child(debuggable_builds.then(|| toggle(
                    DEBUGGABLE_BUILDS,
                    DEBUGGABLE_BUILDS_NOTE,
                    settings.install_debuggable_builds,
                    Preference::InstallDebuggableBuilds,
                )))
                .maybe_child(self_updates.then(|| {
                    toggle(
                        "Update automatically",
                        "On: a verified update of Peersus is downloaded and put in place without asking.",
                        settings.update_automatically,
                        Preference::UpdateAutomatically,
                    )
                }))
                .maybe_child(self_updates.then(|| {
                    toggle(
                        "Restart after an update",
                        "On: Peersus starts again by itself once an update is in place, when nothing is being sent or received.",
                        settings.restart_after_update,
                        Preference::RestartAfterUpdate,
                    )
                }))
                .child(section("COPY SETTINGS", palette))
                .child(settings_transfer::CopySettings {
                    link: self.link.clone(),
                    settings: settings.clone(),
                    palette,
                    file_picker: self.file_picker.clone(),
                    compact: self.form == view::Form::Compact,
                })
                .into(),
            SettingsTab::Appearance => rect()
                .width(Size::fill())
                .spacing(14.)
                .child(section("THEME", palette))
                .child(theme_selector())
                .child(accent_picker::Picker { link: self.link.clone(), settings: settings.clone(), palette })
                .maybe(desktop_bar, |el| el.child(window_card(&self.link, palette, settings.reduced_motion, settings)))
                .child(renderer_settings::Controls {
                    link: self.link.clone(),
                    saved: settings.renderer,
                    palette,
                    reduced_motion: settings.reduced_motion,
                })
                .child(appearance::Editor { link: self.link.clone(), settings: settings.clone(), palette })
                // NOTE(@DarkPhilosophy): Keep-icons is disabled on Android; navigation uses the top Settings sheet.
                .maybe(!cfg!(target_os = "android"), |el| el.child(toggle(
                    "Keep icons when the bar is closed",
                    "A closed bar shows only its pictures. Off, a closed bar is not shown at all.",
                    settings.collapse_to_icons,
                    Preference::CollapseToIcons,
                )))
                .child(toggle(
                    EXTENSION_PAGES_APART,
                    EXTENSION_PAGES_APART_NOTE,
                    !settings.extension_pages_together,
                    Preference::ExtensionPagesApart,
                ))
                .child(toggle(
                    "Reduce motion",
                    "Turn off decorative animation.",
                    settings.reduced_motion,
                    Preference::ReducedMotion,
                ))
                .into(),
            SettingsTab::Network => rect()
                .width(Size::fill())
                .spacing(14.)
                .child(section("CONNECTIONS", palette))
                .child(relay_choice::Picker { link: self.link.clone(), settings: settings.clone(), diagnostics: self.view.relay, probes: self.view.relay_probes.clone(), palette, compact: self.form == view::Form::Compact })
                // The port this device listens on, which another device writes after this one's address to find it again. Read only: the system
                // chooses it when the program starts, so it is different each time, and it is shown here and not kept.
                .child(card(vec![
                    fact(
                        "Listening port",
                        self.view.listening_port.map_or_else(|| "—".to_owned(), |port| port.to_string()),
                    ),
                    label()
                        .text(i18n::tr("Another device writes this port after the address of this one to find it. It changes each time the program starts."))
                        .color(palette.muted)
                        .font_size(13.)
                        .into(),
                ]))
                .into(),
            SettingsTab::Extensions => rect()
                .width(Size::fill())
                .spacing(14.)
                // The headings are drawn inside the cards component, because the store and the installed list
                // share one removal confirmation and so one component.
                .child(plugin_cards(&self.link, &self.view, &self.pictures, palette, self.form == view::Form::Compact))
                .into(),
            SettingsTab::Permissions => plugin_manager::PermissionsPage {
                link: self.link.clone(),
                view: self.view.clone(),
                palette,
            }
            .into(),
            SettingsTab::Binds => binds_page::BindsPage {
                link: self.link.clone(),
                palette,
                rows: view::bind_rows(&self.view),
                bindings: settings.bindings.clone(),
                outside: settings.bindings_outside,
            }
            .into(),
            SettingsTab::Diagnostics => crate::diagnostics_page::DiagnosticsPage {
                link: self.link.clone(),
                palette,
                state: self.view.diagnostics.clone(),
                capture_on: settings.crash_capture,
                facts: crate::diagnostics_page::Facts {
                    version: view::running_version(&self.view.update).to_owned(),
                    renderer: settings.renderer,
                    extensions: diagnostics_extensions(&self.view.plugins),
                },
            }
            .into(),
            SettingsTab::Languages => languages_page::LanguagesPage {
                link: self.link.clone(),
                palette,
                state: self.view.languages.clone(),
                form: self.form,
                chosen: settings.language,
            }
            .into(),
            SettingsTab::About => {
                let on_tutorial = self.on_tutorial.clone();
                let opener = try_consume_context::<crate::link::UrlOpener>();
                let mut page = rect().width(Size::fill()).spacing(14.).child(card(vec![
                    label().text("peersus").color(palette.text).font_size(20.).font_weight(FontWeight::BOLD).into(),
                    label().text(i18n::tr("Move it. Don't store it.")).color(palette.text).font_size(15.).into(),
                    label()
                        .text(i18n::tr("Private connections between your own devices. Files go directly from one device to another, only after the receiving person approves, and no cloud folder is involved."))
                        .color(palette.muted)
                        .font_size(13.)
                        .into(),
                    Button::new().on_press(move |_| on_tutorial.call(())).child(i18n::tr("Show the tutorial again")).into(),
                    mono(
                        format!("VERSION {} \u{b7} {}", env!("CARGO_PKG_VERSION"), about::APPLICATION_LICENCE),
                        palette.muted,
                        12.,
                    )
                    .into(),
                    rect()
                        .on_press({
                            let open = !self.link.read_only();
                            let opener = opener.clone();
                            move |_| {
                                if open {
                                    open_link(opener.as_ref(), about::PRIVACY_POLICY_URL);
                                }
                            }
                        })
                        .child(label().text(i18n::tr(about::PRIVACY_POLICY)).color(palette.receive).font_size(13.))
                        // The address too, as the credits show theirs: readable where no browser opens.
                        .child(mono(about::PRIVACY_POLICY_URL, palette.muted, 11.))
                        .into(),
                    // The notice the licence asks every redistributor to keep belongs to the licence, word for word as the file has it. Its
                    // lines were broken at the file's fixed width; shown as paragraphs, the page wraps them to its own width.
                    label().text(about::paragraphs(about::PROJECT_NOTICE)).color(palette.muted).font_size(12.).into(),
                ]));
                page = page.child(section("LICENCES", palette));
                let mut documents = Vec::new();
                for licence in licences.iter() {
                    let title = licence.title;
                    let read = licence.read.clone();
                    let open = opened_licence.read().as_ref().is_some_and(|(name, _)| *name == title);
                    documents.push(Button::new()
                        .on_press(move |_| {
                            opened_licence.set((!open).then(|| {
                                let text = read().map(|text| about::paragraphs(&text))
                                    .unwrap_or_else(|| i18n::tr("Licence text unavailable").to_owned());
                                (title, text)
                            }));
                        })
                        .child(title)
                        .into());
                    if let Some((_, text)) = opened_licence.read().as_ref().filter(|(name, _)| *name == title) {
                        documents.push(label().text(text.clone()).color(palette.muted).font_size(13.).into());
                    }
                }
                page = page.child(card(documents));
                let mut disclaimer = rect()
                    .width(Size::fill())
                    .padding(18.)
                    .spacing(12.)
                    .corner_radius(14.)
                    .background(palette.warning_background)
                    .child(label().text(crate::i18n::tr("IMPORTANT — DATA AND SECURITY RISKS"))
                        .color(palette.warning).font_size(15.).font_weight(FontWeight::BOLD));
                for paragraph in about::DISCLAIMER {
                    disclaimer = disclaimer.child(label().text(i18n::tr(paragraph)).color(palette.warning).font_size(14.));
                }
                page = page.child(disclaimer);
                page = page.child(support::Support { palette, reduced: settings.reduced_motion });
                for section_of_credits in about::SECTIONS {
                    page = page.child(section(section_of_credits.title, palette));
                    let mut rows = Vec::new();
                    for credit in section_of_credits.credits {
                        rows.push(
                            rect()
                                .width(Size::fill())
                                .spacing(2.)
                                // Its name and the version that is built, on one line that scrolls inside the row when it is too
                                // long for it (never broken letter by letter), and its licence under it on a line of its own.
                                .child(sliding_line::line(
                                    label().text(credit.title()).color(palette.text).font_size(15.).font_weight(FontWeight::BOLD),
                                    peersus_api::elements::LineOverflow::Glide,
                                ))
                                .child(mono(credit.licence, palette.muted, 11.))
                                .child(label().text(i18n::tr(credit.purpose)).color(palette.muted).font_size(13.))
                                .child(
                                    rect()
                                        .on_press({
                                            let url = credit.url;
                                            let open = !self.link.read_only();
                                            let opener = opener.clone();
                                            move |_| {
                                                if open {
                                                    open_link(opener.as_ref(), url);
                                                }
                                            }
                                        })
                                        .child(mono(credit.url, palette.receive, 11.)),
                                )
                                .into(),
                        );
                    }
                    page = page.child(card(rows));
                }
                // Third-party licence notices, in their original wording because they are legal attributions.
                page = page.child(section("NOTICES", palette));
                let notices = about::NOTICES
                    .iter()
                    .map(|notice| label().text(*notice).color(palette.muted).font_size(13.).into())
                    .collect::<Vec<Element>>();
                page.child(card(notices)).into()
            }
        }
        };
        // Search replaces the page content; it never creates a second scroll area in the header.
        let found = settings_search::search(
            &typed,
            &self.view,
            i18n::language(),
            settings_search::Features {
                notifications: self.notifications.is_some(),
                camera: self.camera_choice.is_some(),
                overlay: try_consume_context::<link::OverlayControl>().is_some(),
                offer_place: try_consume_context::<link::OverlayControl>().is_some()
                    || desktop_panel(),
                battery: try_consume_context::<link::BatteryControl>().is_some(),
                window_bar: desktop_bar,
                debuggable_builds,
                service_settings: &searched_settings,
                licences: &licences,
            },
        );
        let mut results = rect().width(Size::fill()).spacing(10.);
        for entry in &found {
            let mut tab = self.tab;
            let mut navigation = navigation;
            results = results.child(settings_navigation::ResultButton {
                entry: entry.clone(),
                palette,
                on_select: EventHandler::new(move |target: settings_search::Target| {
                    field::empty(&mut search);
                    search_state.set(view::SearchOpen::closed());
                    tab.set(target.tab());
                    navigation.selected.set(Some(target.clone()));
                    navigation.requested.set(Some(target));
                }),
            });
        }
        if searching && found.is_empty() {
            results = results.child(
                label()
                    .text(i18n::tr("Nothing in Settings looks like that."))
                    .color(palette.muted)
                    .font_size(14.),
            );
        }
        // Where the container of the groups and each group's title are laid out, in the window's own coordinates: a group's top in what is scrolled is
        // the difference of the two, which does not change as the page moves under the window. `None` until it was laid out.
        let title_tops: State<[Option<f32>; SettingsTab::ALL.len()]> =
            use_state(|| [None; SettingsTab::ALL.len()]);
        let tops: State<Vec<f32>> = use_state(Vec::new);
        let content: Element = if searching {
            results.into()
        } else if self.form.settings_places_come_from_the_top() {
            let mut page = rect().width(Size::fill()).spacing(28.).on_sized({
                let mut origin = origin;
                move |e: Event<SizedEventData>| origin.set_if_modified(Some(e.area.min_y()))
            });
            for (index, &which) in SettingsTab::shown().iter().enumerate() {
                page = page
                    .child(settings_navigation::anchor(
                        settings_search::Target::Group(which),
                        rect()
                            .width(Size::fill())
                            .horizontal()
                            .main_align(Alignment::Center)
                            .on_sized({
                                let mut title_tops = title_tops;
                                move |e: Event<SizedEventData>| {
                                    let mut next = *title_tops.peek();
                                    next[index] = Some(e.area.min_y());
                                    title_tops.set_if_modified(next);
                                }
                            })
                            .child(
                                label()
                                    .text(i18n::tr(which.title()))
                                    .color(palette.text)
                                    .font_size(26.)
                                    .font_weight(FontWeight::BOLD),
                            ),
                        palette,
                    ))
                    .child(build(which));
            }
            page.into()
        } else {
            rect()
                .width(Size::fill())
                .offset_y(tab_offset)
                .opacity(tab_opacity)
                .on_sized({
                    let mut origin = origin;
                    move |e: Event<SizedEventData>| origin.set_if_modified(Some(e.area.min_y()))
                })
                .child(settings_navigation::anchor(
                    settings_search::Target::Group(tab()),
                    build(tab()),
                    palette,
                ))
                .into()
        };
        // The tops of the groups once the container and the title of every group shown have been laid out. Only the groups shown
        // are drawn (Binds is not on Android): waiting for all of them never ended there, and the track had no group icons.
        let shown = SettingsTab::shown().len();
        // Track layout independently of the settings tree. Scrolling moves every title in
        // window coordinates, but normally leaves all offsets within the document unchanged.
        use_side_effect_with_deps(&shown, move |shown| {
            let titles = *title_tops.read();
            let Some(first) = titles[0] else { return };
            if titles[..*shown].iter().any(Option::is_none) {
                return;
            }
            let mut tops = tops;
            let measured = titles[..*shown]
                .iter()
                .flatten()
                .map(|y| (y - first).max(0.));
            if !tops.peek().iter().copied().eq(measured.clone()) {
                tops.set(measured.collect());
            }
        });
        // A requested anchor was laid out: where to scroll is its top less the container's, both of the same layout (the events of
        // one layout are all delivered before this runs again).
        // Copied out first: a guard taken in the condition would still hold the state while it is written.
        let at = *landed.read();
        if let (Some(origin), Some(at)) = (*origin.peek(), at) {
            let (mut landed, mut go_to) = (landed, go_to);
            landed.set(None);
            go_to.set(Some((at - origin).max(0.)));
        }

        // The search floats at the foot of the page, over what scrolls, the same for every form (see `search_pill`): a round button that
        // grows into the field. A phone's page ends above the bar of places, so the button is above it and within reach of the thumb; a
        // desktop's is above the window bar when that is along the bottom. What scrolls keeps the button's room clear at its end, so that
        // nothing is ever read under it.
        let compact = self.form.settings_places_come_from_the_top();
        let side = self.form.page_side_margin();
        // The icons of the groups stand in a column over the right edge of a phone's page: the button is beside it, and stays where it is
        // as the field grows out of it to the left, so that the thumb that opened it is over the same place to close it.
        let right = if compact {
            GroupMarks::CLEAR + SearchPill::GAP
        } else {
            side
        };
        let scroll = Scrolling {
            palette,
            form: self.form,
            content: rect()
                .width(Size::fill())
                .padding((0., 0., SearchPill::CLEAR, 0.))
                .child(content)
                .into(),
            see_through: compact,
            tops: (compact && !searching).then_some(tops),
            go_to: Some(go_to),
        };
        // Only where the platform has a Back of its own is there a gesture to teach, and only the sheet opened from the places is left by it.
        let hint = (self.system_back && compact).then(|| back_hint::Host {
            link: self.link.clone(),
            palette,
            reduced_motion: settings.reduced_motion,
            counted: settings.settings_visits,
        });
        rect()
            .expanded()
            .content(Content::flex())
            .background(if compact {
                palette.raised
            } else {
                palette.background
            })
            .on_sized(move |e: Event<SizedEventData>| page_width.set_if_modified(e.area.width()))
            .on_capture_global_pointer_move(move |event: Event<PointerEventData>| {
                let point = event.global_location();
                let mut next = *tap.peek();
                next.moved((point.x as f32, point.y as f32));
                tap.set_if_modified(next);
            })
            .on_touch_cancel(move |_| tap.set(view::Tap::default()))
            .maybe(desktop_bar, |el| {
                el.on_global_key_down(move |e: Event<KeyboardEventData>| {
                    // A key a field takes for itself, or one held with Control, Alt or the system key (a binding), is not a search.
                    if field::editing_text()
                        || e.modifiers
                            .intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::META)
                    {
                        return;
                    }
                    let Key::Character(text) = &e.key else {
                        return;
                    };
                    if text.chars().all(char::is_whitespace) || text.chars().any(char::is_control) {
                        return;
                    }
                    field::carry(&mut search, text);
                    // Already shown but let go of: the keyboard comes back to it. Not shown yet: it takes the keyboard as it appears.
                    search_id.request_focus();
                })
            })
            .child(
                rect()
                    .key(if searching {
                        "settings-search-results"
                    } else {
                        "settings-content"
                    })
                    .width(Size::fill())
                    .height(Size::flex(1.))
                    .child(scroll),
            )
            // Drawn after the body, so that it floats over it.
            .child(search_pill::Pill {
                palette,
                reduced_motion: settings.reduced_motion,
                search,
                search_id,
                state: search_state,
                room: page_width(),
                bottom: bar_bottom + SearchPill::GAP,
                right,
                left: side,
            })
            .maybe_child(hint)
            .into_element()
    }
}
