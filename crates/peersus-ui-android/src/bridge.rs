//! The bridge to the activity's document picker.
//!
//! This is the one place that crosses into Java, and it decides nothing. What happens to a file that the picker hands
//! over is `peersus_net::picked::Picked`, tried without a phone; the owner takes the file from `peersus_net::held::Held`
//! by number. This module only passes events in and starts the picker.
//!
//! WHAT CROSSES, AND WHO OWNS IT. Java opens the chosen file and gives up its own hold on the descriptor
//! (`detachFd`), so the number it passes is Rust's alone from then on: it is made into a `File` here, which closes it
//! when dropped. Were Java to keep it as well, it would be open twice and closed by neither.
//!
//! JNI callbacks use `java::native` or `catch_unwind` so a panic never unwinds into the Java virtual machine.
#![allow(unsafe_code)]

use crate::java::{
    self, Arg, Frame, JByteArray, JClass, JObject, JString, NativeEnv, Remote, Secret, jboolean,
    jint, jlong,
};
use peersus_net::{folder_picked::FolderPicked, held::Held, picked::Picked};
use std::{
    fs::File,
    os::fd::{FromRawFd, RawFd},
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, LazyLock, Mutex, OnceLock},
};

pub(super) static WINDOW_ARRIVALS: LazyLock<Arc<peersus_ui::native::WindowArrivals>> =
    LazyLock::new(Default::default);

/// What the picker has handed over, which knows the registry the files are kept in. One for the process, because there is
/// one activity, and because a native method of Java has no other way to find it.
static PICKED: OnceLock<Picked> = OnceLock::new();
/// How the folder picker's answers and deliveries stand. Separate from [`PICKED`] on purpose: see [`shared`].
static FOLDERS: OnceLock<FolderPicked> = OnceLock::new();
static ACTIVITY: Mutex<Option<Arc<Remote>>> = Mutex::new(None);
static SERVICE: Mutex<Option<Arc<Remote>>> = Mutex::new(None);
static PLATFORM_READY: OnceLock<tokio::sync::Notify> = OnceLock::new();

pub fn platform_ready() -> &'static tokio::sync::Notify {
    PLATFORM_READY.get_or_init(tokio::sync::Notify::new)
}

/// Make the picker's state, once, over `held`, and give it to the caller. A second call gives the same one.
///
/// This is the ONLY place that makes it, so it is always made over the owner's registry. It used to share one cell with
/// the folder picker's state, and whichever asked first made both: when the folder picker's was asked for first (another
/// thread, early), the picker's files were kept in a registry of its own, empty, and this call's `held` was thrown away
/// without a word. The interface then kept the chosen files in one registry and the owner looked for them in another.
pub fn shared(held: Held) -> Picked {
    PICKED.get_or_init(|| Picked::new(held)).clone()
}

/// The folder picker's state: the answers the person gave, and how the deliveries into the chosen folders went. The same one
/// for the process, for the same reason as [`shared`]. It owns nothing of the picker's files, so asking for it can never
/// decide which registry those are kept in: that is [`shared`]'s alone, made over the owner's.
pub fn folders() -> FolderPicked {
    FOLDERS.get_or_init(FolderPicked::default).clone()
}

/// Both a Java completion and a failure to start delivery answer the same queue.
pub(super) fn delivered(transfer: String, done: bool) {
    folders().delivered(transfer, done);
    WINDOW_ARRIVALS.notify();
}

/// Start the system's folder picker. Returns at once; the answer comes through `folderChosen`.
pub fn open_folder_picker() -> Result<(), String> {
    call_activity("chooseFolder", "()V", &[])
}

pub fn open_plugin_picker() -> Result<(), String> {
    call_activity("choosePlugin", "()V", &[])
}

pub fn open_language_picker() -> Result<(), String> {
    call_activity("chooseLanguage", "()V", &[])
}

/// Update process protection, independently of the activity's rendering lifecycle.
pub fn background_state(background: bool, active: bool) -> Result<(), String> {
    call_background(
        "setBackgroundState",
        "(ZZ)V",
        &[Arg::Bool(background), Arg::Bool(active)],
    )
}

pub fn transfer_notifications(
    notice: crate::notifications::Notice<'_>,
    language: peersus_ui::i18n::Language,
) -> Result<(), String> {
    let known = background_object()?;
    let local = |english: &'static str| peersus_ui::i18n::translate(language, english);
    let waiting = if notice.text_waiting {
        local("Incoming transfers")
    } else {
        ""
    };
    let received = if notice.text_received {
        local("Transfers received")
    } else {
        ""
    };
    known.call(
        "setTransferNotifications",
        "(IILjava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
        &[
            Arg::Int(notice.waiting),
            Arg::Int(notice.received),
            Arg::Text(notice.newest),
            Arg::Text(notice.items),
            Arg::Text(waiting),
            Arg::Text(received),
        ],
    )
}

/// The service when there is one, the activity otherwise: the same choice as `call_background`, for a caller that needs the
/// object itself (a reading it must interpret), not only a call.
fn background_object() -> Result<Arc<Remote>, String> {
    let service = SERVICE
        .lock()
        .map_err(|_| "the service lock is poisoned")?
        .clone();
    match service {
        Some(service) => Ok(service),
        None => ACTIVITY
            .lock()
            .map_err(|_| "the activity lock is poisoned")?
            .clone()
            .ok_or_else(|| "the platform is not known yet".to_owned()),
    }
}

/// The notifications of the owner's list that reach outside the window, as the JSON cards Java shows while the window is not in
/// front (`PostedNotifications.java`). Called when they change.
pub fn posted_notifications(cards: &str) -> Result<(), String> {
    background_object()?.call(
        "setPostedNotifications",
        "(Ljava/lang/String;)V",
        &[Arg::Text(cards)],
    )
}

/// What the person did on a system notification of the owner's list, waiting for the loop that sends it.
#[derive(Debug, PartialEq, Eq)]
pub enum NotificationTap {
    /// A button's id, or none when it was swiped away.
    Answered(u64, Option<String>),
    /// The notification itself was tapped, and it opens its sender's page.
    Opened(u64),
}
static NOTIFICATION_TAPS: Mutex<Vec<NotificationTap>> = Mutex::new(Vec::new());
static NOTIFICATION_ANSWERED: OnceLock<tokio::sync::Notify> = OnceLock::new();

/// Woken when a system notification of the owner's list was answered or tapped.
pub fn notification_answered() -> &'static tokio::sync::Notify {
    NOTIFICATION_ANSWERED.get_or_init(tokio::sync::Notify::new)
}

/// What was done since the last time, in the order it was done, taken once.
pub fn take_notification_taps() -> Vec<NotificationTap> {
    NOTIFICATION_TAPS
        .lock()
        .map(|mut taps| std::mem::take(&mut *taps))
        .unwrap_or_default()
}

fn tapped(tap: NotificationTap) {
    if let Ok(mut taps) = NOTIFICATION_TAPS.lock() {
        taps.push(tap);
    }
    notification_answered().notify_one();
}

/// A system notification of the owner's list was answered. The number is the owner's and is only handed back; a button id is checked by
/// the owner against what the notification offered, so nothing Java sends is trusted here.
// SAFETY: no other symbol of this name exists in this library; Java's NotificationActions declares it with this signature.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_NotificationActions_notificationAnswered<'local>(
    mut env: NativeEnv<'local>,
    _class: JClass<'local>,
    notification: jlong,
    button: JString<'local>,
) {
    let _ = java::native(&mut env, |java| {
        let Ok(id) = u64::try_from(notification) else {
            return;
        };
        let button: Option<String> = java.text(&button);
        tapped(NotificationTap::Answered(id, button));
    });
}

/// A system notification of the owner's list was tapped itself and brought the activity forward. The number is only handed back: the
/// owner refuses one it does not hold or that opens nothing.
// SAFETY: no other symbol of this name exists in this library; Java's MainActivity declares it with this signature.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_MainActivity_notificationOpened<'local>(
    _env: NativeEnv<'local>,
    _class: JClass<'local>,
    notification: jlong,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Ok(id) = u64::try_from(notification) {
            tapped(NotificationTap::Opened(id));
        }
    }));
}

/// Give Java the colours the interface is drawn with now (surface, raised, border, text, muted, accent, bad, button, button text, each as
/// 0xRRGGBB), which it keeps for the notification of an offer. Called when the colours change.
pub fn offer_appearance(colours: &[u32; 9]) -> Result<(), String> {
    let known = background_object()?;
    let values: Vec<i32> = colours.iter().map(|colour| *colour as i32).collect();
    known.call("setOfferAppearance", "([I)V", &[Arg::Ints(&values)])
}

/// What a button of the offer's notification asked, for the offer it was made for. A button can be pressed with the window closed, so
/// the answer is kept here until what owns the offer takes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OfferAction {
    /// Refuse the offer.
    Cancel(String),
    /// Accept the offer: the person is shown the folder picker for it.
    Accept(String),
    /// Show the files of the offer: the notification, touched with the window closed, opens the list when the window comes.
    View(String),
}

static OFFER_ACTIONS: Mutex<Vec<OfferAction>> = Mutex::new(Vec::new());
static OFFER_ACTION_ARRIVED: OnceLock<tokio::sync::Notify> = OnceLock::new();

/// Woken when a button of a notification was pressed.
pub fn offer_action_arrived() -> &'static tokio::sync::Notify {
    OFFER_ACTION_ARRIVED.get_or_init(tokio::sync::Notify::new)
}

/// What the buttons asked since the last time, in the order they were pressed, taking only the ones `wanted` says are for the caller.
/// A press is never lost: what is not wanted stays for whoever wants it.
pub fn take_offer_actions(wanted: impl Fn(&OfferAction) -> bool) -> Vec<OfferAction> {
    let Ok(mut kept) = OFFER_ACTIONS.lock() else {
        return Vec::new();
    };
    let (taken, left): (Vec<_>, Vec<_>) = kept.drain(..).partition(|action| wanted(action));
    *kept = left;
    taken
}

/// Whether the notification was touched to see the files since the last time this was asked, taken once: the window opens its list of the
/// files on it. Only that kind is taken, so a Cancel or an Accept waiting in the queue stays for whoever answers it.
pub fn take_view_files() -> bool {
    !take_offer_actions(|action| matches!(action, OfferAction::View(_))).is_empty()
}

/// The offers whose Accept was pressed on the notification or the panel and was left for the window (see `protect_transfers`, which serves
/// the ones that need no window), by their transfer ids, taken once.
pub fn take_accepted_ids() -> Vec<String> {
    take_offer_actions(|action| matches!(action, OfferAction::Accept(_)))
        .into_iter()
        .filter_map(|action| {
            if let OfferAction::Accept(transfer) = action {
                Some(transfer)
            } else {
                None
            }
        })
        .collect()
}

/// Whether a press the caller wants is waiting, without taking it: what decides to ask for the window, which then takes it.
pub fn offer_actions_waiting(wanted: impl Fn(&OfferAction) -> bool) -> bool {
    OFFER_ACTIONS
        .lock()
        .is_ok_and(|kept| kept.iter().any(wanted))
}

fn push_offer_action(action: OfferAction) {
    let Ok(mut kept) = OFFER_ACTIONS.lock() else {
        return;
    };
    kept.push(action);
    drop(kept);
    offer_action_arrived().notify_one();
    WINDOW_ARRIVALS.notify();
}

/// A button of the notification was pressed: `kind` is "cancel" or "accept", and `transfer` the offer the button was made for.
// SAFETY: unique export for NotificationActions.offerAnswered; both strings are borrowed for this call.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_NotificationActions_offerAnswered<'local>(
    mut env: NativeEnv<'local>,
    _class: JClass<'local>,
    kind: JString<'local>,
    transfer: JString<'local>,
) {
    let _ = java::native(&mut env, |java| {
        let kind: String = java.text(&kind).unwrap_or_default();
        let transfer: String = java.text(&transfer).unwrap_or_default();
        if transfer.is_empty() {
            return;
        }
        // Only recognized action names, never the transfer id or arbitrary JNI text.
        let action = match kind.as_str() {
            "cancel" => "cancel",
            "accept" => "accept",
            "view" => "view",
            _ => "unknown",
        };
        tracing::debug!(action, "Notification action received");
        match kind.as_str() {
            "cancel" => push_offer_action(OfferAction::Cancel(transfer)),
            "accept" => push_offer_action(OfferAction::Accept(transfer)),
            "view" => push_offer_action(OfferAction::View(transfer)),
            _ => {}
        }
    });
}
pub fn language(code: &str) -> Result<(), String> {
    background_object()?.call("setLanguage", "(Ljava/lang/String;)V", &[Arg::Text(code)])
}

/// Why a store download brought nothing.
pub enum StoreFailure {
    /// The worker or the network failed; nothing more is known.
    Failed,
    /// The store limits this network's requests until this second since the Unix epoch.
    Limited(u64),
}

/// Download untrusted store bytes in the platform's private worker process.
/// Called on a blocking pool; neither the native owner nor the UI thread waits.
pub fn store_download(
    name: &str,
    limit: usize,
    output: &std::path::Path,
) -> Result<(), StoreFailure> {
    let known = background_object().map_err(|_| StoreFailure::Failed)?;
    let output = output.to_str().ok_or(StoreFailure::Failed)?;
    let limit = i64::try_from(limit).map_err(|_| StoreFailure::Failed)?;
    let answer = known
        .call::<i64>(
            "downloadStore",
            "(Ljava/lang/String;JLjava/lang/String;)J",
            &[Arg::Text(name), Arg::Long(limit), Arg::Text(output)],
        )
        .map_err(|_| StoreFailure::Failed)?;
    // `StoreFetchBridge.download`: 0 done, a positive number the limit's end, anything else failed.
    match answer {
        0 => Ok(()),
        until if until > 0 => Err(StoreFailure::Limited(until.unsigned_abs())),
        _ => Err(StoreFailure::Failed),
    }
}

/// Whether something else than the application keeps this installation up to date (the distribution's own answer); `None` when
/// neither the service nor the activity can be asked.
pub fn update_managed() -> Option<bool> {
    service_or_activity()?
        .call("updateManaged", "()Z", &[])
        .ok()
}

static MANAGED_UPDATE_STATE: LazyLock<
    tokio::sync::watch::Sender<peersus_ui::link::ManagedUpdateState>,
> = LazyLock::new(|| {
    tokio::sync::watch::channel(peersus_ui::link::ManagedUpdateState::default()).0
});

pub fn managed_update_state() -> tokio::sync::watch::Receiver<peersus_ui::link::ManagedUpdateState>
{
    MANAGED_UPDATE_STATE.subscribe()
}

// SAFETY: matches MainActivity.managedUpdateChanged; only primitive values cross JNI.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_MainActivity_managedUpdateChanged(
    _env: NativeEnv<'_>,
    _activity: JObject<'_>,
    state: jint,
    build: jint,
    downloaded: jlong,
    total: jlong,
) {
    use peersus_ui::link::ManagedUpdateState as State;
    let update = match state {
        0 => State::Checking,
        1 => State::Current,
        2 if build > 0 => State::Available {
            build: build as u32,
        },
        3 => State::AwaitingConsent,
        4 => State::Downloading {
            downloaded: u64::try_from(downloaded).unwrap_or_default(),
            total: u64::try_from(total).unwrap_or_default(),
        },
        5 => State::Ready,
        6 => State::Installing,
        _ => State::Unavailable,
    };
    let _ = catch_unwind(|| {
        MANAGED_UPDATE_STATE.send_if_modified(|state| {
            let changed = *state != update;
            *state = update;
            changed
        });
    });
}

pub fn request_managed_update(finish: bool) -> bool {
    activity()
        .and_then(|owner| owner.call("requestManagedUpdate", "(Z)Z", &[Arg::Bool(finish)]))
        .unwrap_or(false)
}

/// The last battery-changed broadcast describes status and external power independently.
/// Passing a null receiver queries the sticky intent without registering a receiver.
fn battery_extras(
    java: &mut Frame<'_, '_>,
    context: &JObject<'_>,
) -> Option<(Option<i32>, Option<i32>)> {
    let filter = java
        .construct(
            "android/content/IntentFilter",
            "(Ljava/lang/String;)V",
            &[Arg::Text("android.intent.action.BATTERY_CHANGED")],
        )
        .ok()?;
    let intent = java
        .call_object(
            context,
            "registerReceiver",
            "(Landroid/content/BroadcastReceiver;Landroid/content/IntentFilter;)Landroid/content/Intent;",
            &[Arg::Null, Arg::Object(&filter)],
        )
        .ok()??;
    let mut extra = |name: &str| {
        java.call::<i32>(
            &intent,
            "getIntExtra",
            "(Ljava/lang/String;I)I",
            &[Arg::Text(name), Arg::Int(-1)],
        )
        .ok()
        .filter(|value| *value != -1)
    };
    Some((extra("status"), extra("plugged")))
}

fn system_service<'local>(
    java: &mut Frame<'_, 'local>,
    context: &JObject<'_>,
    name: &str,
) -> Option<JObject<'local>> {
    java.call_object(
        context,
        "getSystemService",
        "(Ljava/lang/String;)Ljava/lang/Object;",
        &[Arg::Text(name)],
    )
    .ok()
    .flatten()
}

fn discharge_prediction(java: &mut Frame<'_, '_>, context: &JObject<'_>) -> Option<i64> {
    let power = system_service(java, context, "power")?;
    // API 31: this public getter needs no permission and is nullable. The system can also
    // return a nonpositive duration; the shared estimator validates it before use.
    let duration = java
        .call_object(
            &power,
            "getBatteryDischargePrediction",
            "()Ljava/time/Duration;",
            &[],
        )
        .ok()??;
    java.call::<i64>(&duration, "toMillis", "()J", &[]).ok()
}

/// Android closes the power-supply sysfs files. Use the operating system's battery broadcast
/// and the platform's battery services instead, leaving anything they do not report unknown.
pub fn battery() -> Option<peersus_app::system_readings::BatteryReading> {
    use peersus_app::system_readings::BatteryStatus;
    // `BatteryManager.BATTERY_PROPERTY_*`: the charge left (µAh) and the charge in percent.
    const CHARGE_COUNTER: i32 = 1;
    const CAPACITY: i32 = 4;
    let known = service_or_activity()?;
    known.ask(|java, context| {
        let extras = battery_extras(java, context);
        let (status, plugged) = extras.unwrap_or_default();
        let (status, plugged) = crate::battery::decode(status, plugged);
        let manager = system_service(java, context, "batterymanager");
        if extras.is_none() && manager.is_none() {
            return None;
        }
        // A property a phone does not give is `Integer.MIN_VALUE`.
        let mut property = |id: i32| {
            java.call::<i32>(manager.as_ref()?, "getIntProperty", "(I)I", &[Arg::Int(id)])
                .ok()
                .filter(|n| *n != i32::MIN)
        };
        let percent = property(CAPACITY);
        let (left, prediction) = if status == Some(BatteryStatus::Discharging) {
            (
                property(CHARGE_COUNTER),
                discharge_prediction(java, context),
            )
        } else {
            (None, None)
        };
        let to_full = manager
            .as_ref()
            .filter(|_| status == Some(BatteryStatus::Charging))
            .and_then(|manager| {
                java.call::<i64>(manager, "computeChargeTimeRemaining", "()J", &[])
                    .ok()
            });
        Some(peersus_app::system_readings::battery_said(
            percent, status, plugged, left, prediction, to_full,
        ))
    })
}

/// The bytes this phone received and sent since it started, as the platform's `TrafficStats` counts them: `/proc/net/dev` is
/// closed to an application. `None` when the platform cannot say.
pub fn network() -> Option<peersus_app::system_readings::Network> {
    let known = service_or_activity()?;
    known.ask(|java, _| {
        // `TrafficStats.UNSUPPORTED` is -1.
        let mut total = |method: &str| {
            java.call_static::<i64>("android/net/TrafficStats", method, "()J", &[])
                .ok()
                .and_then(|n| u64::try_from(n).ok())
        };
        let (received, sent) = (total("getTotalRxBytes"), total("getTotalTxBytes"));
        (received.is_some() || sent.is_some())
            .then_some(peersus_app::system_readings::Network { received, sent })
    })
}

/// The first line of `/proc/stat`, which Android closes to an application, read through the shell provider the person already
/// allowed (Athena, or Stellar/Shizuku). `None` without one, or while it is being bound: it never waits for it.
pub fn processor_stat() -> Option<String> {
    let known = service_or_activity()?;
    known.ask(|java, object| {
        let text = java
            .call::<Option<String>>(object, "processorTime", "()Ljava/lang/String;", &[])
            .ok()??;
        (text.len() <= 256).then_some(text)
    })
}

/// The phone's chip as the platform names it (`Build.SOC_MANUFACTURER` and `Build.SOC_MODEL`, `QTI SM8650`): its
/// `/proc/cpuinfo` names none. `None` when the platform says it does not know.
pub fn processor_name() -> Option<String> {
    let known = service_or_activity()?;
    known.ask(|java, _| {
        let mut field = |name: &str| -> Option<String> {
            let text = java.static_text("android/os/Build", name).ok()??;
            // `Build.UNKNOWN` is the platform's word for not known.
            (!text.is_empty() && text != "unknown").then_some(text)
        };
        let (maker, model) = (field("SOC_MANUFACTURER"), field("SOC_MODEL"));
        match (maker, model) {
            (Some(maker), Some(model)) => Some(format!("{maker} {model}")),
            (None, Some(model)) => Some(model),
            _ => None,
        }
    })
}

/// Hand the verified update at `path` to the system. Blocking, on a blocking pool. A replacement that succeeds ends this process
/// before the call returns; what does return is the platform's fixed reason code, or `None` when it could not be asked at all.
pub fn install_update(path: &std::path::Path, reopen: bool) -> Option<i32> {
    let known = service_or_activity()?;
    let path = path.to_str()?;
    known
        .call(
            "installUpdate",
            "(Ljava/lang/String;Z)I",
            &[Arg::Text(path), Arg::Bool(reopen)],
        )
        .ok()
}

/// Development configuration uses byte arrays, never method arguments containing
/// a URL/token string. Every exception is replaced with a fixed message.
#[cfg(feature = "private-store")]
pub fn private_store_access(input: Option<&[u8]>) -> Result<Option<Vec<u8>>, &'static str> {
    const FAILED: &str = "Secure private catalog storage is unavailable";
    let known = background_object().map_err(|_| FAILED)?;
    if let Some(input) = input {
        if input.len() > 16384 {
            return Err(FAILED);
        }
        let saved = known
            .call::<bool>("savePrivateStore", "([B)Z", &[Arg::Bytes(input)])
            .map_err(|_| FAILED)?;
        if !saved {
            return Err(FAILED);
        }
        Ok(None)
    } else {
        let Secret(mut data) = known
            .call::<Secret<16384>>("loadPrivateStore", "()[B", &[])
            .map_err(|_| FAILED)?;
        Ok(Some(std::mem::take(&mut *data)))
    }
}

fn call_background(method: &str, signature: &str, arguments: &[Arg<'_>]) -> Result<(), String> {
    let service = SERVICE
        .lock()
        .map_err(|_| "the service lock is poisoned")?
        .clone();
    if let Some(service) = service {
        service.call(method, signature, arguments)
    } else {
        call_activity(method, signature, arguments)
    }
}

/// Bring the window of the program forward, for an Accept that only a window can serve (there is no folder to put the file in, so the system's
/// picker has to be shown). With the window open this does nothing.
pub fn bring_window_forward() -> Result<(), String> {
    call_background("bringWindowForward", "()V", &[])
}

/// Tell Android whether an approved extension may replay input on this phone (generic `host/input.inject`, no extension named).
pub fn remote_input_wanted(wanted: bool) -> Result<(), String> {
    call_background("setRemoteInputWanted", "(Z)V", &[Arg::Bool(wanted)])
}

/// Tell Java whether an Accept of the notification is served by the owner with no window (saving on their own is on and a folder is chosen),
/// which decides what the Accept button of the notification is made of. Called whenever it changes.
pub fn accept_without_window(value: bool) -> Result<(), String> {
    call_background("setAcceptWithoutWindow", "(Z)V", &[Arg::Bool(value)])
}

/// Tell Java at which edge of the screen the panel of an offer is drawn. A phone has a top and a bottom only: every other
/// place is the bottom, as the setting says. Called whenever it changes.
pub fn notice_place(place: peersus_core::config::NoticePlace) -> Result<(), String> {
    // The two numbers `OfferPanel` names TOP and BOTTOM.
    let edge = match place {
        peersus_core::config::NoticePlace::Top => 0,
        peersus_core::config::NoticePlace::Bottom
        | peersus_core::config::NoticePlace::Left
        | peersus_core::config::NoticePlace::Right => 1,
    };
    call_background("setNoticePlace", "(I)V", &[Arg::Int(edge)])
}

static IN_FRONT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the window is in front now, as the activity last said. Not in front until told: with only the service alive
/// there is no window.
pub fn window_in_front() -> bool {
    IN_FRONT.load(std::sync::atomic::Ordering::SeqCst)
}

fn activity_state() -> peersus_ui::link::Activity {
    peersus_ui::link::Activity {
        resumed: window_in_front(),
        screen_on: !asleep_now(),
    }
}

static ACTIVITY_STATE: std::sync::LazyLock<tokio::sync::watch::Sender<peersus_ui::link::Activity>> =
    std::sync::LazyLock::new(|| tokio::sync::watch::channel(activity_state()).0);

/// Subscribe before constructing the window; the first value is already the latest native state.
pub fn foreground_activity() -> tokio::sync::watch::Receiver<peersus_ui::link::Activity> {
    let sender = &*ACTIVITY_STATE;
    publish_activity();
    sender.subscribe()
}

fn publish_activity() {
    ACTIVITY_STATE.send_if_modified(|before| {
        let now = activity_state();
        if *before == now {
            false
        } else {
            *before = now;
            true
        }
    });
}

/// Returns once the screen is on: at once when it is.
pub async fn awake() {
    let _ = ACTIVITY_STATE
        .subscribe()
        .wait_for(|state| state.screen_on)
        .await;
}

/// Returns once the window is in front: at once when it is.
pub async fn in_front() {
    let _ = ACTIVITY_STATE
        .subscribe()
        .wait_for(|state| state.resumed)
        .await;
}

pub fn activity_is_foreground() -> bool {
    let state = activity_state();
    state.resumed && state.screen_on
}

// SAFETY: unique export for MainActivity.windowInFront(boolean); no Java object is kept.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_MainActivity_windowInFront(
    _env: NativeEnv<'_>,
    _class: JClass<'_>,
    front: jboolean,
) {
    let _ = catch_unwind(|| {
        IN_FRONT.store(front, std::sync::atomic::Ordering::SeqCst);
        publish_activity();
    });
}

/// The most announcements kept between two looks of the owner; the oldest gives way.
const MOST_HEARD: usize = 256;
/// The longest data of a tag's announcement that is kept, and of an offer's. Java carries no more either; said again
/// here because what arrives from the air is nobody's word.
const MOST_TAG_DATA: usize = 32;
const MOST_OFFER_DATA: usize = peersus_core::nearby::OFFER_BYTES;
static HEARD: Mutex<std::collections::VecDeque<peersus_app::nearby::Reading>> =
    Mutex::new(std::collections::VecDeque::new());

/// One announcement of one of the application's two nearness services that the phone heard: its data, of anyone's
/// making, the strength it was heard at, and which service's it is (0 the tag's, 1 an offer to pair). Called by
/// `NearbyRadio` on the system's thread.
// SAFETY: unique export for NearbyRadio.heard(byte[], int, int); the array is copied within the JNI frame.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_NearbyRadio_heard(
    mut env: NativeEnv<'_>,
    _class: JClass<'_>,
    data: JByteArray<'_>,
    strength: jint,
    kind: jint,
) {
    let _ = java::native(&mut env, |java| {
        let (kind, most) = match kind {
            0 => (peersus_app::nearby::Kind::Tag, MOST_TAG_DATA),
            1 => (peersus_app::nearby::Kind::Offer, MOST_OFFER_DATA),
            _ => return,
        };
        let (Some(data), Ok(strength)) = (java.bytes(&data, Some(most)), i16::try_from(strength))
        else {
            return;
        };
        if let Ok(mut heard) = HEARD.lock() {
            if heard.len() >= MOST_HEARD {
                heard.pop_front();
            }
            heard.push_back(peersus_app::nearby::Reading {
                kind,
                data,
                strength,
            });
        }
    });
}

/// What was heard since this was last asked, oldest first.
pub fn take_heard() -> Vec<peersus_app::nearby::Reading> {
    HEARD
        .lock()
        .map(|mut heard| heard.drain(..).collect())
        .unwrap_or_default()
}

/// Ask `NearbyRadio` through the service when there is one, else the activity. `None` when neither can be asked or Java
/// threw; otherwise the number it answered, which `NearbyRadio` names.
fn nearby_call(method: &str, signature: &str, argument: NearbyArgument<'_>) -> Option<i32> {
    let known = service_or_activity()?;
    let argument = match argument {
        NearbyArgument::Bytes(Some(bytes)) => Arg::Bytes(bytes),
        NearbyArgument::Bytes(None) => Arg::Null,
        NearbyArgument::On(on) => Arg::Bool(on),
    };
    known.call(method, signature, &[argument]).ok()
}

enum NearbyArgument<'a> {
    Bytes(Option<&'a [u8]>),
    On(bool),
}

/// Announce `tag` over Bluetooth Low Energy, or nothing. Blocking, for a blocking pool.
pub fn nearby_announce(tag: Option<&[u8]>) -> Option<i32> {
    nearby_call("announceNearby", "([B)I", NearbyArgument::Bytes(tag))
}

/// Announce `offer`, an offer to pair, beside the tag, or stop. Blocking, for a blocking pool.
pub fn nearby_offer(offer: Option<&[u8]>) -> Option<i32> {
    nearby_call("offerNearby", "([B)I", NearbyArgument::Bytes(offer))
}

/// Listen for announcements, or stop. Blocking, for a blocking pool.
pub fn nearby_listen(on: bool) -> Option<i32> {
    nearby_call("listenNearby", "(Z)I", NearbyArgument::On(on))
}

/// Have the activity ask the person to allow Bluetooth for devices nearby. Nothing happens with no window in front.
pub fn ask_nearby_permission() -> Result<(), String> {
    call_activity("askNearbyPermission", "()V", &[])
}

// SAFETY: unique export for TransferService.startOwner(String); only a global service reference escapes.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_TransferService_startOwner(
    mut env: NativeEnv<'_>,
    service: JObject<'_>,
    directory: JString<'_>,
) {
    let result = java::native(&mut env, |java| -> Result<(), String> {
        let directory = java
            .text(&directory)
            .ok_or("the service directory could not be read")?;
        let remote = java.remote(&service)?;
        *SERVICE.lock().map_err(|_| "the service lock is poisoned")? = Some(Arc::new(remote));
        platform_ready().notify_one();
        let _ = crate::owner_at(std::path::Path::new(&directory))?;
        Ok(())
    });
    if !matches!(result, Some(Ok(()))) {
        tracing::error!(
            code = "background-owner-start-failed",
            "Android background initialization failed"
        );
    }
}

// SAFETY: unique export for TransferService.releaseService(); the receiver is borrowed only for comparison.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_TransferService_releaseService(
    mut env: NativeEnv<'_>,
    service: JObject<'_>,
) {
    let _ = java::native(&mut env, |java| {
        if let Ok(mut current) = SERVICE.lock()
            && current
                .as_ref()
                .is_some_and(|known| java.is_same(known, &service))
        {
            *current = None;
        }
        platform_ready().notify_one();
    });
}

static BACKGROUND_TIMEOUT: OnceLock<tokio::sync::Notify> = OnceLock::new();

pub fn background_timeout() -> &'static tokio::sync::Notify {
    BACKGROUND_TIMEOUT.get_or_init(tokio::sync::Notify::new)
}

// SAFETY: unique export for the static MainActivity.backgroundTimedOut() callback.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_MainActivity_backgroundTimedOut(
    _env: NativeEnv<'_>,
    _class: JClass<'_>,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| background_timeout().notify_one()));
}

static ASLEEP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static ASLEEP_CHANGED: OnceLock<tokio::sync::Notify> = OnceLock::new();

/// Woken when the system says the screen went off or on, or that it went idle or woke from it.
pub fn asleep_changed() -> &'static tokio::sync::Notify {
    ASLEEP_CHANGED.get_or_init(tokio::sync::Notify::new)
}

/// Whether this phone sleeps now, as the system last said: the screen is off, or it is in its idle mode (Doze). Awake until told.
pub fn asleep_now() -> bool {
    ASLEEP.load(std::sync::atomic::Ordering::SeqCst)
}

/// The system's word on whether the phone sleeps. Called from the broadcasts of the screen, and by the window when it has the person's
/// focus on a lit screen; on any thread, with the window open or closed. Only a CHANGE wakes the owner: the same word twice changes nothing.
// SAFETY: unique export for TransferService.asleepChanged(boolean); no Java object is kept.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_TransferService_asleepChanged(
    _env: NativeEnv<'_>,
    _class: JClass<'_>,
    asleep: jboolean,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if ASLEEP.swap(asleep, std::sync::atomic::Ordering::SeqCst) != asleep {
            asleep_changed().notify_one();
            publish_activity();
        }
    }));
}

/// Put a file that arrived whole where its Accept sent it: Java copies it and says how it went through `delivered`. The service does it when
/// there is one, so that it is done with the window closed, and the activity otherwise.
pub fn deliver(handoff: &peersus_net::folder_picked::Handoff) -> Result<(), String> {
    let service = SERVICE
        .lock()
        .map_err(|_| "the service lock is poisoned")?
        .clone();
    let known = match service {
        Some(service) => service,
        None => ACTIVITY
            .lock()
            .map_err(|_| "the activity lock is poisoned")?
            .clone()
            .ok_or("neither the service nor the activity is known yet")?,
    };
    let path = handoff.path.to_string_lossy();
    match &handoff.destination {
        peersus_net::folder_picked::Destination::Tree(tree) => known.call(
            "deliver",
            "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;)V",
            &[
                Arg::Text(&handoff.transfer),
                Arg::Text(&path),
                Arg::Text(&handoff.name),
                Arg::Text(tree),
                Arg::Texts(&handoff.folders),
            ],
        ),
        peersus_net::folder_picked::Destination::Downloads => known.call(
            "deliverToDownloads",
            "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;)V",
            &[
                Arg::Text(&handoff.transfer),
                Arg::Text(&path),
                Arg::Text(&handoff.name),
                Arg::Texts(&handoff.folders),
            ],
        ),
    }
}

/// Remember the activity, so that the picker can be started from any thread later.
///
/// # Safety
/// `vm` must be the JavaVM pointer of this process and `activity` a live `Activity` object, as `AndroidApp` gives them.
pub unsafe fn remember_activity(
    vm: *mut std::ffi::c_void,
    activity: *mut std::ffi::c_void,
) -> Result<(), String> {
    // SAFETY: the caller promises that `vm` is this process's JavaVM and `activity` a live object; a global reference keeps it
    // alive past this call.
    let remote = unsafe { Remote::from_raw(vm, activity) }?;
    *ACTIVITY
        .lock()
        .map_err(|_| "the activity lock is poisoned")? = Some(Arc::new(remote));
    platform_ready().notify_one();
    Ok(())
}

/// The activity, when it is known.
fn activity() -> Result<Arc<Remote>, String> {
    ACTIVITY
        .lock()
        .map_err(|_| "the activity lock is poisoned")?
        .clone()
        .ok_or_else(|| "the activity is not known yet".to_owned())
}

/// Call a method of the activity that takes `arguments` and returns nothing, from any thread. Returns at once; what Java
/// does comes back through the native methods. A Java exception left pending would be thrown the next time Rust
/// returns to Java, so it is cleared there and said as an error.
pub fn call_activity(method: &str, signature: &str, arguments: &[Arg<'_>]) -> Result<(), String> {
    activity()?.call(method, signature, arguments)
}

/// Call a method of the activity that takes no arguments and answers true or false, from any thread: what the notifications row of Settings asks
/// to show the real state. A Java exception left pending is cleared and said as an error, as in [`call_activity`].
pub fn call_activity_bool(method: &str) -> Result<bool, String> {
    activity()?.call(method, "()Z", &[])
}

/// Ask the activity something through [`Remote::ask`]. `None` when the activity is not known yet, is being torn down, or the call
/// failed (its exception cleared).
fn ask_activity<R>(ask: impl FnOnce(&mut Frame<'_, '_>, &JObject<'_>) -> Option<R>) -> Option<R> {
    ACTIVITY.lock().ok()?.clone()?.ask(ask)
}

/// Whether the system is in its dark mode now, from the activity's resources, on any thread: `Some(true)` dark, `Some(false)` light, `None` when the
/// activity cannot say (it is not known yet, or it is being torn down). Never read from the native application state (`AndroidApp::config`): that
/// takes a lock which is destroyed with the activity, and a thread that asks after it aborts the whole process, which is what a thread of its own
/// that asks every half second did on any change of activity.
pub fn dark_mode_now() -> Option<bool> {
    ask_activity(|java, activity| java.call(activity, "darkModeNow", "()Z", &[]).ok())
}

/// Open an explicitly pressed web link; never invoked by startup or a network message.
pub fn open_external_url(url: &str) -> bool {
    activity()
        .and_then(|activity| {
            activity.call(
                "openExternalUrl",
                "(Ljava/lang/String;)Z",
                &[Arg::Text(url)],
            )
        })
        .unwrap_or(false)
}

/// Show a file received here by the address the system gave it, with whatever application the person has for it. False when the
/// file is gone, may no longer be read, or nothing opens it. Only after an explicit press, like [`open_external_url`].
pub fn open_received(address: &str) -> bool {
    activity()
        .and_then(|activity| {
            activity.call(
                "openReceived",
                "(Ljava/lang/String;)Z",
                &[Arg::Text(address)],
            )
        })
        .unwrap_or(false)
}

/// Whether the notifications of this application can be shown now.
pub fn notifications_allowed() -> bool {
    call_activity_bool("notificationsAllowed").unwrap_or(false)
}

/// Whether the panel of an offer can be drawn over other applications now.
pub fn overlay_allowed() -> bool {
    call_activity_bool("overlayAllowed").unwrap_or(false)
}

/// Open the screen of the system where the person allows drawing over other applications.
pub fn open_overlay_permission() -> Result<(), String> {
    call_activity("openOverlayPermission", "()V", &[])
}

/// Whether the system leaves this program out of its battery optimisation now.
pub fn battery_unrestricted() -> bool {
    call_activity_bool("batteryUnrestricted").unwrap_or(false)
}

/// Open the system's list where the person chooses whether this program is left out of battery optimisation.
pub fn open_battery_settings() -> Result<(), String> {
    call_activity("openBatterySettings", "()V", &[])
}

/// What the notifications row does when pressed: ask for the permission, or open the settings where it can be given.
pub fn open_notifications() -> Result<(), String> {
    call_activity("openNotifications", "()V", &[])
}

pub fn background_clipboard_supported() -> bool {
    call_activity_bool("backgroundClipboardSupported").unwrap_or(false)
}

pub fn background_clipboard_status() -> String {
    activity_text("backgroundClipboardStatus")
}

pub fn open_background_clipboard() {
    let _ = call_activity("openBackgroundClipboard", "()V", &[]);
}

pub fn background_clipboard_on() -> bool {
    call_activity_bool("backgroundClipboardOn").unwrap_or(false)
}

pub fn set_background_clipboard(on: bool) {
    let _ = call_activity("setBackgroundClipboard", "(Z)V", &[Arg::Bool(on)]);
}

pub fn remote_input_status() -> String {
    activity_text("remoteInputStatus")
}

pub fn open_remote_input_settings() {
    let _ = call_activity("openRemoteInputSettings", "()V", &[]);
}

/// The privileged providers in the order they are tried, each with its state and whether it is the one in use (see `Privileged.states`):
/// one line each, `name`, `state`, `1` when in use, tab separated. Empty when the distribution has none.
pub fn privileged_providers() -> Vec<peersus_ui::link::ProviderState> {
    use peersus_ui::link::{ProviderState, ProviderStatus};
    activity_text("privilegedProviders")
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            let name = fields.next()?.trim();
            let status = match fields.next()? {
                "allowed" => ProviderStatus::Allowed,
                "waiting" => ProviderStatus::Waiting,
                until if until.starts_with("until:") => {
                    ProviderStatus::AllowedUntil(until["until:".len()..].parse().ok()?)
                }
                "not_allowed" => ProviderStatus::NotAllowed,
                "not_running" => ProviderStatus::NotRunning,
                "update" => ProviderStatus::UpdateNeeded,
                "refused" => ProviderStatus::Refused,
                "error" => ProviderStatus::ConnectionFailed,
                _ => return None,
            };
            (!name.is_empty() && name.len() <= 32).then(|| ProviderState {
                name: name.to_owned(),
                status,
                in_use: fields.next() == Some("1"),
            })
        })
        .collect()
}

/// Look for the providers again and ask the one in use for the application's permission when it has not given it.
pub fn request_privileged() {
    let _ = call_activity("requestPrivileged", "()V", &[]);
}

pub fn remote_input_recovery_on() -> bool {
    call_activity_bool("remoteInputRecoveryOn").unwrap_or(false)
}

pub fn set_remote_input_recovery(on: bool) {
    let _ = call_activity("setRemoteInputRecovery", "(Z)V", &[Arg::Bool(on)]);
}

/// What `object` says for `method`, a call with no argument that gives text: empty when it cannot say or has nothing to say. A Java
/// exception left pending is cleared.
fn text_from(known: &Remote, method: &str) -> String {
    known
        .ask(|java, object| {
            java.call::<Option<String>>(object, method, "()Ljava/lang/String;", &[])
                .ok()?
        })
        .unwrap_or_default()
}

/// The store link (`peersus://store/<id>`) the activity was started with, taken once: a window made again (turned, restored)
/// does not show it a second time. `None` when it was started some other way.
pub fn take_store_link() -> Option<String> {
    Some(activity_text("takeStoreLink")).filter(|link| !link.is_empty())
}

/// Store links that reached the running activity (`onNewIntent`), waiting for the loop that tells the owner.
static STORE_LINKS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static STORE_LINK_ARRIVED: OnceLock<tokio::sync::Notify> = OnceLock::new();

/// Woken when a store link reached the running activity.
pub fn store_link_arrived() -> &'static tokio::sync::Notify {
    STORE_LINK_ARRIVED.get_or_init(tokio::sync::Notify::new)
}

/// The store links that arrived since the last time, taken once.
pub fn take_store_links() -> Vec<String> {
    STORE_LINKS
        .lock()
        .map(|mut links| std::mem::take(&mut *links))
        .unwrap_or_default()
}

/// A store link reached the running activity. Only kept here: the owner reads which extension it names, and nothing else of it.
// SAFETY: no other symbol of this name exists in this library; Java's MainActivity declares it with this signature.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_MainActivity_storeLinkOpened<'local>(
    mut env: NativeEnv<'local>,
    _class: JClass<'local>,
    link: JString<'local>,
) {
    let _ = java::native(&mut env, |java| {
        let Some(link) = java.text(&link) else {
            return;
        };
        // A few at most: a page cannot fill this by opening links faster than the loop takes them.
        if let Ok(mut links) = STORE_LINKS.lock()
            && links.len() < 8
        {
            links.push(link);
        }
        store_link_arrived().notify_one();
    });
}

type SharedText = Result<peersus_core::model::TransferText, &'static str>;
// A share can start the process. Keep only the latest item until the window is ready to stage it.
static SHARED_TEXT: Mutex<Option<SharedText>> = Mutex::new(None);
static SHARED_TEXT_ARRIVALS: LazyLock<tokio::sync::watch::Sender<()>> =
    LazyLock::new(|| tokio::sync::watch::channel(()).0);

pub fn shared_text_arrivals() -> tokio::sync::watch::Receiver<()> {
    SHARED_TEXT_ARRIVALS.subscribe()
}

pub fn take_shared_text() -> Option<SharedText> {
    SHARED_TEXT.lock().ok()?.take()
}

// SAFETY: unique JNI entry matching MainActivity.sharedText; no Java object is retained.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_MainActivity_sharedText(
    mut env: NativeEnv<'_>,
    _class: JClass<'_>,
    text: JString<'_>,
) {
    let _ = java::native(&mut env, |java| {
        let received = java
            .text(&text)
            .ok_or("Could not read the shared text.")
            .and_then(peersus_core::model::TransferText::try_from);
        if let Ok(mut pending) = SHARED_TEXT.lock() {
            *pending = Some(received);
        }
        SHARED_TEXT_ARRIVALS.send_replace(());
    });
}

/// Back with nothing open in the window: the activity goes behind the others, as the system's own Back would take it away.
pub fn to_background() {
    let _ = call_activity("toBackground", "()V", &[]);
}

/// A short line the system shows over the window for a moment, its own way (a toast): what a first Back says when leaving takes a
/// second. Nothing happens when the activity cannot be reached.
pub fn show_hint(text: &str) {
    let _ = call_activity("showHint", "(Ljava/lang/String;)V", &[Arg::Text(text)]);
}

/// What the activity says for `method`: empty when there is no activity, it cannot say, or it has nothing to say.
fn activity_text(method: &str) -> String {
    let Ok(known) = ACTIVITY.lock().map(|known| known.clone()) else {
        return String::new();
    };
    known.map_or_else(String::new, |known| text_from(&known, method))
}

/// The service when there is one, else the activity: what a call that must work with the window closed is made on.
fn service_or_activity() -> Option<Arc<Remote>> {
    SERVICE
        .lock()
        .ok()
        .and_then(|known| known.clone())
        .or_else(|| ACTIVITY.lock().ok().and_then(|known| known.clone()))
}

/// Where this phone is now, as `DeviceLocation.find` says it: asked of the activity when the window is open (only it can show the
/// system's question for the permission), else of the service. Blocks up to the system's wait for a fresh fix: call it off the loop.
pub fn location() -> Result<peersus_app::platform_services::location::Position, &'static str> {
    use peersus_app::platform_services::location::{Position, REFUSED, UNAVAILABLE};
    let known = ACTIVITY
        .lock()
        .ok()
        .and_then(|known| known.clone())
        .or_else(service_or_activity)
        .ok_or(UNAVAILABLE)?;
    let said = text_from(&known, "location");
    // `DeviceLocation.REFUSED`: the person's setting refuses, told apart from no fix.
    if said == "refused" {
        return Err(REFUSED);
    }
    if said == "permission-pending" {
        return Err(
            "Android has not finished the location permission request. After answering it, select Locate this device again.",
        );
    }
    let mut words = said.split(' ');
    let mut number = || words.next().and_then(|word| word.parse::<f64>().ok());
    let (latitude, longitude) = (number().ok_or(UNAVAILABLE)?, number().ok_or(UNAVAILABLE)?);
    // `-` is the system not saying how sure it is.
    let accuracy = number();
    let found_ms: u64 = words
        .next()
        .and_then(|word| word.parse().ok())
        .ok_or(UNAVAILABLE)?;
    Position::new(latitude, longitude, accuracy, found_ms / 1000).ok_or(UNAVAILABLE)
}

/// Whether Android lets the application record from the microphone now (`MicrophonePermission.allow`): asked of the activity when
/// the window is open, the only place the system can show its question, else of the service, which can only say what was already
/// allowed. Blocks up to the person's answer: call it off the loop.
pub fn microphone_allowed() -> Result<(), &'static str> {
    let known = ACTIVITY
        .lock()
        .ok()
        .and_then(|known| known.clone())
        .or_else(service_or_activity)
        .ok_or("Open the application to record")?;
    match text_from(&known, "microphone").as_str() {
        "allowed" => Ok(()),
        "permission-pending" => Err(
            "Android has not finished the microphone permission request. After answering it, start the recording again.",
        ),
        _ => Err(
            "Android does not let the application use the microphone. Allow it in the system settings for Peersus.",
        ),
    }
}

/// Replay a batch of pointer and keyboard input on this phone (see `RemoteInput.java`). `Ok(())` when the system took it, `Err` with
/// the application's own words of why not (the accessibility service is off, there is no window and no service to ask).
pub fn inject_remote_input(batch: &str) -> Result<(), String> {
    let known = service_or_activity().ok_or("This phone cannot be controlled right now")?;
    // Many batches a second while a device is controlled: one attachment for the thread, not one per batch.
    let refused = known
        .call::<Option<String>>(
            "injectRemoteInput",
            "(Ljava/lang/String;)Ljava/lang/String;",
            &[Arg::Text(batch)],
        )
        .map_err(|_| "The input was not replayed".to_owned())?;
    refused.map_or(Ok(()), Err)
}

/// Release held input, preserving the pointer only between gestures of the same controller.
pub fn release_remote_input(keep: bool) {
    if let Some(known) = service_or_activity() {
        let _ = known.call::<()>("releaseRemoteInput", "(Z)V", &[Arg::Bool(keep)]);
    }
}

/// The screen of this phone, in pixels, as `(width, height)`; `None` when neither the service nor the activity can say.
pub fn screen_size() -> Option<(u32, u32)> {
    let known = service_or_activity()?;
    let text = text_from(&known, "screenSize");
    let (width, height) = text.split_once(' ')?;
    Some((width.parse().ok()?, height.parse().ok()?))
}

/// The device's own first preferred language, as the system says it now; `None` when neither the service nor the activity
/// can say, or the system names none (or names it in a way that is no language tag).
pub fn device_language() -> Option<peersus_core::config::Language> {
    let known = service_or_activity()?;
    let text = text_from(&known, "deviceLanguage");
    peersus_core::config::Language::from_locale(&text)
}

/// What the activity answers for `method`, a call with no argument that gives text or nothing: `Ok(None)` is nothing (null), `Err` is that it
/// could not be asked (no activity, or Java threw). Unlike [`activity_text`], a failure is never turned into an empty answer, for a caller
/// that must tell "nothing there" from "could not ask".
pub fn call_activity_string(method: &str) -> Result<Option<String>, String> {
    activity()?.call(method, "()Ljava/lang/String;", &[])
}

/// What the service says for `method` when there is one, else the activity: for what either can answer, so that it is answered with the
/// window closed (only the service is alive then) as well as with it open.
fn service_or_activity_text(method: &str) -> String {
    let service = SERVICE.lock().map(|known| known.clone()).ok().flatten();
    match service {
        Some(service) => text_from(&service, method),
        None => activity_text(method),
    }
}

/// The back cameras of this phone as the activity describes them, one line each (id, focal length in tenths of a millimetre, nearest focus
/// in centimetres, 1 if it is the one chosen), tab separated. Empty when the activity cannot say.
pub fn back_cameras() -> String {
    activity_text("backCameras")
}

/// The folder the person chose for the files that come in on their own, as the tree address the system gave, or `None` when none is chosen
/// (or the system no longer lets the program write in it). Text the program never reads as a path.
pub fn saved_folder() -> Option<String> {
    Some(service_or_activity_text("savedFolder")).filter(|tree| !tree.is_empty())
}

/// Start the system's folder picker for the folder of the files that come in on their own. Returns at once; the answer comes through
/// `folderChosen`, and the activity keeps it as the saved folder.
pub fn open_saved_folder_picker() -> Result<(), String> {
    call_activity("chooseSavedFolder", "()V", &[])
}

/// Let go of the saved folder: files that come in ask again where they go.
pub fn forget_saved_folder() -> Result<(), String> {
    call_activity("forgetSavedFolder", "()V", &[])
}

/// Choose the camera by its id; an empty id gives the choice back to the program. The camera in use is started again on the new one.
pub fn choose_camera(id: &str) -> Result<(), String> {
    call_activity("chooseCamera", "(Ljava/lang/String;)V", &[Arg::Text(id)])
}

/// Start the system's document picker. Returns at once; the files come back through the native methods below.
pub fn open_picker(several: bool) -> Result<(), String> {
    call_activity("chooseDocuments", "(Z)V", &[Arg::Bool(several)])
}

/// Files shared from another application: a selection is opened for them, as the window opens one when the person asks for the picker.
/// Returns its generation; 0 when a picker is already open or an earlier share has not been taken (Java then refuses the share); and -1 when
/// the program has not made its state yet, which is what a share that STARTS the application finds: Java then looks again a moment later.
/// The window learns of the files from the same `Picked` it already holds (see `Picked::take_external`), so nothing else is kept here.
// SAFETY: unique export for MainActivity.openSharedSelection(); only a generation number is returned.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_MainActivity_openSharedSelection<'local>(
    _env: NativeEnv<'local>,
    _activity: JObject<'local>,
) -> jlong {
    catch_unwind(AssertUnwindSafe(|| match PICKED.get() {
        None => -1,
        Some(picked) => match picked.opened_externally() {
            Some(generation) => {
                // Send takes the new external selection. Its gather job wakes
                // the window separately when the final file batch is ready.
                WINDOW_ARRIVALS.notify();
                generation as jlong
            }
            None => 0,
        },
    }))
    .unwrap_or(0)
}

// SAFETY: unique export for MainActivity.pickerGeneration(); the receiver is not retained.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_MainActivity_pickerGeneration<'local>(
    _env: NativeEnv<'local>,
    _activity: JObject<'local>,
) -> jlong {
    catch_unwind(AssertUnwindSafe(|| {
        PICKED
            .get()
            .map_or(0, |picked| picked.generation() as jlong)
    }))
    .unwrap_or(0)
}

// SAFETY: unique export for MainActivity.pickerState(long); only primitive values cross JNI.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_MainActivity_pickerState<'local>(
    _env: NativeEnv<'local>,
    _activity: JObject<'local>,
    generation: jlong,
) -> jint {
    catch_unwind(AssertUnwindSafe(|| {
        PICKED
            .get()
            .map_or(-1, |picked| picked.producer_state(generation as u64))
    }))
    .unwrap_or(-1)
}

/// The complete selected count is sent before the worker opens any descriptor.
// SAFETY: unique export for MainActivity.pickStarted(long, int); no reference leaves this frame.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_MainActivity_pickStarted<'local>(
    _env: NativeEnv<'local>,
    _activity: JObject<'local>,
    generation: jlong,
    count: jint,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if count >= 0
            && let Some(picked) = PICKED.get()
        {
            picked.selected_for(generation as u64, count as u32);
        }
    }));
}

/// One chosen file: an open descriptor that now belongs to Rust, and the name the provider gave it.
// SAFETY: unique export for MainActivity.pickedFile(long, int, String); the descriptor is transferred, not borrowed.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_MainActivity_pickedFile<'local>(
    mut env: NativeEnv<'local>,
    _activity: JObject<'local>,
    generation: jlong,
    descriptor: jint,
    name: JString<'local>,
) {
    let _ = java::native(&mut env, |java| {
        let name: String = java.text(&name).unwrap_or_default();
        // SAFETY: Java called `detachFd`, which gave up its ownership, so this descriptor is open, is ours, and nothing
        // else will close it. `File` takes it over and closes it when it is dropped.
        let file = unsafe { File::from_raw_fd(descriptor as RawFd) };
        if let Some(picked) = PICKED.get() {
            picked.file_for(generation as u64, file, name);
        }
        // Before the owner has made the picker's state there is nobody to take the file: it is dropped here, which closes it.
    });
}

/// The picker is done, with files or without them.
// SAFETY: unique export for the instance method MainActivity.pickFinished(long).
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_MainActivity_pickFinished<'local>(
    _env: NativeEnv<'local>,
    _activity: JObject<'local>,
    generation: jlong,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Some(picked) = PICKED.get() {
            picked.finished_for(generation as u64);
        }
    }));
}

/// The folder the person chose, as the tree address Java gives, or null if they backed out.
// SAFETY: unique export for MainActivity.folderChosen(String); the nullable string is copied in the JNI frame.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_MainActivity_folderChosen<'local>(
    mut env: NativeEnv<'local>,
    _activity: JObject<'local>,
    tree: JString<'local>,
) {
    let _ = java::native(&mut env, |java| {
        let tree: Option<String> = java.text(&tree);
        folders().answered(tree);
    });
}

/// The files the system put in their person's folder since the last time, each with the address the system gave it, waiting for
/// the loop that tells the owner.
static PLACED: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
static PLACED_ARRIVED: OnceLock<tokio::sync::Notify> = OnceLock::new();

/// Woken when a file was put in its person's folder.
pub fn placed_arrived() -> &'static tokio::sync::Notify {
    PLACED_ARRIVED.get_or_init(tokio::sync::Notify::new)
}

/// The transfers whose files were placed since the last time, each with the address the system gave, taken once.
pub fn take_placed() -> Vec<(String, String)> {
    PLACED
        .lock()
        .map(|mut placed| std::mem::take(&mut *placed))
        .unwrap_or_default()
}

/// A file was put in the chosen folder, or could not be. `address` is what the system calls the file there; empty when it
/// was not put there.
// SAFETY: no other symbol of this name exists in this library; Java's FolderDelivery declares it with this signature.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_FolderDelivery_delivered<'local>(
    mut env: NativeEnv<'local>,
    _class: JClass<'local>,
    transfer: JString<'local>,
    done: jboolean,
    address: JString<'local>,
) {
    let _ = java::native(&mut env, |java| {
        let transfer: String = java.text(&transfer).unwrap_or_default();
        let address: String = java.text(&address).unwrap_or_default();
        // As many as transfers that can be going at once and a few more: the loop takes them at once, and one that does not
        // fit is only a file whose row cannot open it, never a file that is lost.
        if done
            && !address.is_empty()
            && let Ok(mut placed) = PLACED.lock()
            && placed.len() < 64
        {
            placed.push((transfer.clone(), address));
            placed_arrived().notify_one();
        }
        delivered(transfer, done);
    });
}

static PLUGIN_IMPORT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A short message of the application's own, shown by the platform over the window in the language the window shows. Called
/// outside any window component, so the language is read from the owner's state, never from the window's context.
fn toast(words: &'static str) {
    // `try_lock`: a caller may still hold the owner's lock (a `let … else` keeps its temporaries), and waiting for it here
    // would never end. Not knowing the language says the message in English.
    let language = super::OWNER
        .try_lock()
        .ok()
        .and_then(|owner| owner.clone())
        .map(|owner| owner.client.snapshot().languages.shown)
        .unwrap_or_default();
    let known = ACTIVITY.lock().ok().and_then(|activity| activity.clone());
    if let Some(known) = known {
        let words = peersus_ui::i18n::translate(language, words);
        let _ = known.call::<()>(
            "pluginInstallFailed",
            "(Ljava/lang/String;)V",
            &[Arg::Text(words)],
        );
    }
}

static LANGUAGE_IMPORT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// SAFETY: unique export for MainActivity.languageChosen(int). A detached descriptor belongs to Rust even on rejection.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_MainActivity_languageChosen(
    _env: NativeEnv<'_>,
    _: JClass<'_>,
    descriptor: jint,
) {
    // SAFETY: a descriptor at or above zero was transferred by ParcelFileDescriptor.detachFd, never borrowed; the codes
    // below zero are not descriptors.
    let file = (descriptor >= 0).then(|| unsafe { File::from_raw_fd(descriptor) });
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // The Activity's codes for what went wrong before a file could be handed over (MainActivity.LANGUAGE_*).
        let Some(file) = file else {
            match descriptor {
                -1 => toast("The language file could not be read."),
                -2 => toast("The file picker could not be opened"),
                -3 => toast("Another language file is being imported"),
                _ => {}
            }
            return;
        };
        let Some(owner) = super::OWNER.lock().ok().and_then(|owner| owner.clone()) else {
            toast("The application is not ready to import a language file");
            return;
        };
        if LANGUAGE_IMPORT.swap(true, std::sync::atomic::Ordering::AcqRel) {
            toast("Another language file is being imported");
            return;
        }
        struct ImportGuard;
        impl Drop for ImportGuard {
            fn drop(&mut self) {
                LANGUAGE_IMPORT.store(false, std::sync::atomic::Ordering::Release);
            }
        }
        let guard = ImportGuard;
        let client = owner.client.clone();
        drop(owner._executor.spawn(async move {
            let _guard = guard;
            let text = tokio::task::spawn_blocking(move || {
                use std::io::Read;
                let mut text = String::new();
                file.take(peersus_api::language::MAX_FILE_BYTES as u64 + 1)
                    .read_to_string(&mut text)
                    .ok()
                    .map(|_| text)
            })
            .await;
            let Ok(Some(text)) = text else {
                toast("The language file could not be read.");
                return;
            };
            match client
                .command(peersus_core::model::Command::LanguageImport { text })
                .await
            {
                Ok(_) => toast("The language file was imported."),
                Err(words) => toast(words),
            }
        }));
    }));
}

// SAFETY: unique export for MainActivity.pluginChosen(int, String). Rust owns the detached descriptor from entry.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_MainActivity_pluginChosen(
    mut env: NativeEnv<'_>,
    _: JClass<'_>,
    descriptor: jint,
    name: JString<'_>,
) {
    if descriptor < 0 {
        return;
    }
    // SAFETY: ownership was transferred by ParcelFileDescriptor.detachFd, never borrowed.
    let file = unsafe { File::from_raw_fd(descriptor) };
    let _ = java::native(&mut env, |java| {
        let name: String = java.text(&name).unwrap_or_default();
        let Some(owner) = super::OWNER.lock().ok().and_then(|owner| owner.clone()) else {
            toast("The application is not ready to open plugins");
            return;
        };
        if PLUGIN_IMPORT.swap(true, std::sync::atomic::Ordering::AcqRel) {
            toast("Another plugin archive is being opened");
            return;
        }
        struct ImportGuard;
        impl Drop for ImportGuard {
            fn drop(&mut self) {
                PLUGIN_IMPORT.store(false, std::sync::atomic::Ordering::Release);
            }
        }
        let guard = ImportGuard;
        let scratch = owner.socket.parent().map(std::path::Path::to_path_buf);
        let client = owner.client.clone();
        drop(owner._executor.spawn(async move {
            let _guard = guard;
            let source = tokio::task::spawn_blocking(move || {
                peersus_app::archive::keep_source(
                    file,
                    &name,
                    &scratch.ok_or(peersus_app::archive::Refused(
                        "The package store is unavailable",
                    ))?,
                )
            })
            .await;
            match source {
                Ok(Ok(source)) => {
                    let Some(path) = peersus_core::model::SourceDir::new(source.path()) else {
                        toast("The selected archive could not be staged");
                        return;
                    };
                    // StageInstall retains its own validated unpacked package. The raw
                    // source below drops after staging, not after a future confirmation.
                    if let Err(words) = client
                        .command(peersus_core::model::Command::StageInstall { source: path })
                        .await
                    {
                        toast(words);
                    }
                    drop(source);
                }
                Ok(Err(refusal)) => toast(refusal.0),
                Err(_) => toast("The selected archive could not be read"),
            }
        }));
    });
}

/// Access encrypted platform storage; all consent is rendered by the shared interface.
pub fn extension_credential_access(
    caller: &str,
    origin: &str,
    operation: i32,
    supplied: &[u8],
) -> Result<zeroize::Zeroizing<Vec<u8>>, &'static str> {
    let known = activity().map_err(|_| "The activity is unavailable")?;
    known
        .call::<Secret<8192>>(
            "extensionCredentialAccess",
            "(Ljava/lang/String;Ljava/lang/String;I[B)[B",
            &[
                Arg::Text(caller),
                Arg::Text(origin),
                Arg::Int(operation),
                Arg::Bytes(supplied),
            ],
        )
        .map(|Secret(bytes)| bytes)
        .map_err(|_| "The encrypted credential store is unavailable; configure the API key first")
}

/// Ask the activity to replace the clipboard text. The platform policy decides whether it may; the answer comes back
/// through the native callback of the clipboard facility, never as a return value.
pub fn write_extension_clipboard(
    request: i64,
    remaining: i64,
    text: &str,
) -> Result<(), &'static str> {
    let known = activity().map_err(|_| "The activity is unavailable")?;
    known
        .call::<()>(
            "writeExtensionClipboard",
            "(JJLjava/lang/String;)V",
            &[Arg::Long(request), Arg::Long(remaining), Arg::Text(text)],
        )
        .map_err(|_| "Clipboard is unavailable")
}

/// The same for a picture, as PNG.
pub fn write_extension_picture(
    request: i64,
    remaining: i64,
    png: &[u8],
) -> Result<(), &'static str> {
    let known = activity().map_err(|_| "The activity is unavailable")?;
    known
        .call::<()>(
            "writeExtensionPicture",
            "(JJ[B)V",
            &[Arg::Long(request), Arg::Long(remaining), Arg::Bytes(png)],
        )
        .map_err(|_| "Clipboard is unavailable")
}
