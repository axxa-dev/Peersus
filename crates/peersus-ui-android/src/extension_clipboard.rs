//! Owner-process bridge to the platform clipboard policy. It knows no extension: it only
//! submits one bounded request to the activity and awaits exactly one answer.
// JNI exports are the only unsafe operations in this module.
#![allow(unsafe_code)]
use crate::java::{self, Arg, JByteArray, JClass, JString, NativeEnv, jboolean, jint, jlong};
use peersus_app::clipboard_handles::{Content, MAX_PICTURE, Reading, is_png, png_length};
use std::{
    collections::HashMap,
    panic::catch_unwind,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicI64, Ordering},
    },
    time::Duration,
};
use tokio::sync::oneshot;

pub const READ: i32 = 1;
pub const OBSERVE: i32 = 2;
pub const RESET: i32 = 4;
/// The same two, for a caller that also takes a picture.
const READ_ALL: i32 = 5;
const OBSERVE_ALL: i32 = 6;

/// Text bound of the Android clipboard policy, which is smaller than the API ceiling.
pub const MAX_BYTES: usize = 64 * 1024;
const MAX_WAIT: Duration = Duration::from_millis(2500);
/// A picture is opened, read and converted within this, all before the call that asked for it runs out.
const PICTURE_WAIT: Duration = Duration::from_millis(8000);

/// What the platform answered. `content` exists only for reads; it is never logged.
pub struct Answer {
    pub ok: bool,
    pub content: Option<Content>,
    pub changed: bool,
}
type Waiters = HashMap<i64, oneshot::Sender<Answer>>;

/// Raised on every change the platform policy notices. It carries no contents: only a read can say what is there.
static CHANGES: OnceLock<tokio::sync::watch::Sender<u64>> = OnceLock::new();
fn changes_sender() -> &'static tokio::sync::watch::Sender<u64> {
    CHANGES.get_or_init(|| tokio::sync::watch::channel(0).0)
}

/// Whoever wants to be told subscribes here; a subscriber made later still sees every later change.
pub fn changes() -> tokio::sync::watch::Receiver<u64> {
    changes_sender().subscribe()
}

/// Tell whoever watches that something may have changed. It carries no contents: only a read can say what is there.
pub fn announce_change() {
    changes_sender().send_modify(|count| *count = count.wrapping_add(1));
}
static WAITERS: OnceLock<Mutex<Waiters>> = OnceLock::new();
static NEXT: AtomicI64 = AtomicI64::new(1);
fn waiters() -> &'static Mutex<Waiters> {
    WAITERS.get_or_init(Mutex::default)
}

/// Dropping the request removes its waiter and tells Java, so a late answer is discarded.
struct Pending(i64);
impl Drop for Pending {
    fn drop(&mut self) {
        if let Ok(mut waiters) = waiters().lock() {
            waiters.remove(&self.0);
        }
        let _ =
            crate::bridge::call_activity("cancelExtensionClipboard", "(J)V", &[Arg::Long(self.0)]);
    }
}

/// Submit one operation that carries no text and wait for its single answer.
/// Cancelling this future cancels the work.
pub async fn request(operation: i32) -> Result<Answer, &'static str> {
    let wait = match operation {
        READ | OBSERVE | RESET => MAX_WAIT,
        READ_ALL | OBSERVE_ALL => PICTURE_WAIT,
        _ => return Err("This clipboard operation carries text"),
    };
    submit(wait, |id, remaining| {
        crate::bridge::call_activity(
            "runExtensionClipboard",
            "(JJI)V",
            &[Arg::Long(id), Arg::Long(remaining), Arg::Int(operation)],
        )
        .map_err(|_| "Clipboard is unavailable")
    })
    .await
}

/// Ask the platform to replace the clipboard text. Only the platform policy decides whether it may,
/// and it checks again at the moment of the change; a cancelled caller never changes the clipboard.
pub async fn write(text: &str) -> Result<Answer, &'static str> {
    if text.len() > MAX_BYTES {
        return Err("Clipboard text exceeds the platform bound");
    }
    submit(MAX_WAIT, |id, remaining| {
        crate::bridge::write_extension_clipboard(id, remaining, text)
    })
    .await
}

/// The same for one PNG.
async fn write_picture(png: &[u8]) -> Result<Answer, &'static str> {
    if !is_png(png) {
        return Err("The picture is outside the platform bound");
    }
    submit(PICTURE_WAIT, |id, remaining| {
        crate::bridge::write_extension_picture(id, remaining, png)
    })
    .await
}

/// One admission, one waiter and one cancellation guard for every operation.
async fn submit(
    wait: Duration,
    send_to_activity: impl FnOnce(i64, i64) -> Result<(), &'static str>,
) -> Result<Answer, &'static str> {
    let id = NEXT
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
        .map_err(|_| "Clipboard identifiers exhausted")?;
    let (send, receive) = oneshot::channel();
    {
        let mut waiters = waiters().lock().map_err(|_| "Clipboard is unavailable")?;
        if waiters.len() >= 8 {
            return Err("Too many pending clipboard requests");
        }
        waiters.insert(id, send);
    }
    let _pending = Pending(id);
    let remaining = i64::try_from(wait.as_millis()).map_err(|_| "Clipboard is unavailable")?;
    send_to_activity(id, remaining)?;
    tokio::time::timeout(wait, receive)
        .await
        .map_err(|_| "Clipboard did not answer in time")?
        .map_err(|_| "Clipboard request was cancelled")
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_ExtensionClipboard_answered<'local>(
    mut env: NativeEnv<'local>,
    _class: JClass<'local>,
    id: jlong,
    _operation: jint,
    ok: jboolean,
    text: JString<'local>,
    changed: jboolean,
) {
    let _ = java::native(&mut env, |java| {
        let content = java
            .text(&text)
            .filter(|text| text.len() <= MAX_BYTES)
            .map(Content::Text);
        answer(id, ok, content, changed);
    });
}

fn answer(id: i64, ok: bool, content: Option<Content>, changed: bool) {
    let sender = waiters()
        .lock()
        .ok()
        .and_then(|mut waiters| waiters.remove(&id));
    if let Some(sender) = sender {
        let _ = sender.send(Answer {
            ok,
            content,
            changed,
        });
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_ExtensionClipboard_pictureAnswered<'local>(
    mut env: NativeEnv<'local>,
    _class: JClass<'local>,
    id: jlong,
    ok: jboolean,
    png: JByteArray<'local>,
    changed: jboolean,
) {
    let _ = java::native(&mut env, |java| {
        let content = java.bytes(&png, Some(MAX_PICTURE)).and_then(|mut png| {
            png.truncate(png_length(&png)?);
            Some(Content::Picture(png.into()))
        });
        answer(id, ok && content.is_some(), content, changed);
    });
}

/// The Android side of the shared clipboard rules: only what the activity can do. Every rule about handles, bounds,
/// expiry and ownership is in `peersus_app::clipboard_handles`, so a phone and a desktop cannot drift apart.
pub struct AndroidBoard;

impl peersus_app::clipboard_handles::Board for AndroidBoard {
    async fn read(&self, observe: bool, pictures: bool) -> Reading {
        let operation = match (observe, pictures) {
            (false, false) => READ,
            (true, false) => OBSERVE,
            (false, true) => READ_ALL,
            (true, true) => OBSERVE_ALL,
        };
        // A bridge that failed or timed out is "nothing readable", exactly as a refusal by the platform is: the caller
        // learns only that there is no text now, and an observer treats it as a break in what it has seen. It is SAID here,
        // with its reason, because from the extension's side nothing distinguishes it from an empty clipboard.
        match request(operation).await {
            Ok(answer) => {
                tracing::debug!(
                    target: "peersus_android::clipboard",
                    observe,
                    allowed = answer.ok,
                    has_content = answer.content.is_some(),
                    changed = answer.changed,
                    "The clipboard answered a read"
                );
                Reading {
                    content: answer.content.filter(|_| answer.ok),
                    changed: answer.changed,
                }
            }
            Err(reason) => {
                tracing::warn!(
                    observe,
                    reason,
                    "A clipboard read did not reach the platform"
                );
                Reading::NOTHING
            }
        }
    }

    async fn write(&self, content: Content) -> bool {
        let (bytes, answered) = match &content {
            Content::Text(text) => (text.len(), write(text).await),
            Content::Picture(png) => (png.len(), write_picture(png).await),
        };
        match answered {
            Ok(answer) => {
                tracing::debug!(target: "peersus_android::clipboard", bytes, allowed = answer.ok, "The clipboard answered a write");
                answer.ok
            }
            Err(reason) => {
                tracing::warn!(
                    bytes,
                    reason,
                    "A clipboard write did not reach the platform"
                );
                false
            }
        }
    }

    async fn reset(&self) -> bool {
        request(RESET).await.is_ok_and(|answer| answer.ok)
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_ExtensionClipboard_notifyChanged<'local>(
    _env: NativeEnv<'local>,
    _class: JClass<'local>,
) {
    let _ = catch_unwind(|| {
        announce_change();
        let sender = changes_sender();
        // Numbers only. Zero watchers means the owner never subscribed, so nothing downstream can possibly hear this.
        tracing::debug!(
            target: "peersus_android::clipboard",
            count = *sender.borrow(),
            watchers = sender.receiver_count(),
            "The platform noticed a clipboard change"
        );
    });
}
