//! The rules for moving what is on the clipboard between a guest and the platform, written once for every platform.
//!
//! A guest never holds text: it holds a short-lived handle, owned by the extension that made it, that it reads in
//! bounded pieces, or builds in bounded pieces and commits whole. A picture is a handle too, but its bytes cross on a data
//! connection of their own, opened with a claim that works once, and never inside a control message. What differs between platforms is only the four
//! things in [`Board`]; every rule about handles, bounds, expiry and ownership is here, so a desktop and a phone
//! cannot drift apart on the part that guards the person's clipboard.
//!
//! Nothing here names an extension. Identity arrives already stamped by the application and is only compared.
use crate::platform_services::{CLIPBOARD_CHUNK_BYTES, MAX_CLIPBOARD_BYTES};
use peersus_api::message::MAX_PAYLOAD;
pub use peersus_clipboard_platform::picture::{MAX_PICTURE, is_png, png_length};
use peersus_core::plugins::PluginId;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    sync::oneshot,
};

/// A captured text or an unfinished replacement is dropped after this long, so an abandoned handle holds nothing.
pub const LIFETIME: Duration = Duration::from_secs(8);
/// The same for a picture, which is as long on its way as the connection to another device is slow.
const PICTURE_LIFETIME: Duration = Duration::from_secs(300);
/// The types a handle can have, by the names every system knows them under. Without a type it is text.
const TEXT: &str = "text/plain";
const PNG: &str = "image/png";
/// Set in every claim issued here, so that a data connection finds its way back without a table of whose number it is.
pub(crate) const CLAIM_BIT: u64 = 1 << 60;
/// A claim not used by then is gone, and so is a data connection over which nothing moves for as long.
const CLAIM_TTL: Duration = Duration::from_secs(5);
const STALLED: Duration = Duration::from_secs(30);
/// Connections promised or being carried at once, in all and for one caller.
const MOST_CLAIMS: usize = 8;
const MOST_OWN_CLAIMS: usize = 4;
/// Handles alive at once across all callers, and per caller. A bound on what is held, not on what is allowed.
const MOST_HANDLES: usize = 4;

/// Serialized budget for the text contents, excluding the `Reply` envelope and the string quotes.
/// Reserve the widest possible ticket and offset; each `.ilog10()` adds the digits beyond `0`.
const CHUNK_TEXT_BUDGET: usize = MAX_PAYLOAD
    - br#"{"op":"reply","ticket":0,"result":{"status":"ok","value":{"next":0,"text":""}}}"#.len()
    - u64::MAX.ilog10() as usize
    - MAX_CLIPBOARD_BYTES.ilog10() as usize;

/// What is on a clipboard, as far as it goes to an extension or comes from one.
#[derive(Clone)]
pub enum Content {
    Text(String),
    /// One PNG within the limits of `peersus_clipboard_platform::picture`.
    Picture(Arc<Vec<u8>>),
}
impl Content {
    fn len(&self) -> usize {
        match self {
            Self::Text(text) => text.len(),
            Self::Picture(png) => png.len(),
        }
    }
    fn lifetime(&self) -> Duration {
        match self {
            Self::Text(_) => LIFETIME,
            Self::Picture(_) => PICTURE_LIFETIME,
        }
    }
}

/// What a platform answers when asked to read: the content if it may be read now, and whether it is a new copy.
pub struct Reading {
    pub content: Option<Content>,
    pub changed: bool,
}
impl Reading {
    /// Nothing that may be read now.
    pub const NOTHING: Self = Self {
        content: None,
        changed: false,
    };
}

/// The four things only a platform can do. Everything else about clipboard access is in this module.
///
/// Each future must be cancellation safe: the application drops it when the guest is stopped, and a dropped write
/// must never reach the clipboard.
pub trait Board: Send + Sync {
    /// What is there now, or nothing when it cannot be read (sensitive, empty, refused, or not allowed now). A picture only for
    /// who asked for `pictures`; observing, only one just copied: a picture that is still there is not read again.
    fn read(&self, observe: bool, pictures: bool) -> impl Future<Output = Reading> + Send;
    /// Replace what is on the clipboard. `false` when the platform refused.
    fn write(&self, content: Content) -> impl Future<Output = bool> + Send;
    /// Forget earlier copies so that only later ones are reported.
    fn reset(&self) -> impl Future<Output = bool> + Send;
}

struct Capture {
    caller: PluginId,
    content: Content,
    taken: Instant,
}
impl Capture {
    fn live(&self) -> bool {
        self.taken.elapsed() <= self.content.lifetime()
    }
}

struct Replacement {
    caller: PluginId,
    size: usize,
    content: Content,
    started: Instant,
}
impl Replacement {
    fn live(&self) -> bool {
        self.started.elapsed() <= self.content.lifetime()
    }
}

/// A data connection an extension was promised: a picture out of a capture, or into a pending replacement.
struct Claim {
    caller: PluginId,
    flow: Flow,
    issued: Instant,
}

/// What one data connection carries.
pub enum Flow {
    Out(Arc<Vec<u8>>),
    Into { put: String, bytes: usize },
}

/// One redeemed connection. It ends when its handles let go of it.
pub struct Transfer {
    flow: Flow,
    held: oneshot::Receiver<()>,
}

/// A transfer still running, as its handles know it: dropping `held` ends it, and `held` is closed once it has ended.
struct Active {
    caller: PluginId,
    /// The replacement it writes, if it writes one.
    put: Option<String>,
    held: oneshot::Sender<()>,
}

/// Every handle of every caller, with the rules that hold them. The owner supplies identifiers, so one counter
/// serves every facility and a handle of one kind can never be mistaken for another.
pub struct Handles {
    captures: HashMap<String, Capture>,
    replacements: HashMap<String, Replacement>,
    claims: HashMap<u64, Claim>,
    active: Vec<Active>,
    /// The most text one handle may carry on this platform. Never above the application's own bound, and a platform
    /// that can carry less says so here, so a request over it is refused when it begins and not after it was all sent.
    largest: usize,
}

impl Default for Handles {
    fn default() -> Self {
        Self::bounded(MAX_CLIPBOARD_BYTES)
    }
}

impl Handles {
    /// A platform that can carry less than the application allows says so here. It can lower the bound and can never
    /// raise it above the application's own, so no platform can open a wider door than the one the application guards.
    pub fn bounded(largest: usize) -> Self {
        Self {
            captures: HashMap::new(),
            replacements: HashMap::new(),
            claims: HashMap::new(),
            active: Vec::new(),
            largest: largest.min(MAX_CLIPBOARD_BYTES),
        }
    }
}

/// The refusals, in fixed words: nothing of what was read or written is repeated, because they reach screens and logs.
pub type Refusal = &'static str;

fn name(arguments: &Value, key: &str) -> Result<String, Refusal> {
    arguments
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or("Missing clipboard handle")
}

fn offset(arguments: &Value) -> Result<usize, Refusal> {
    arguments
        .get("offset")
        .and_then(Value::as_u64)
        .and_then(|offset| usize::try_from(offset).ok())
        .ok_or("Invalid clipboard offset")
}

impl Handles {
    /// A capture past its lifetime can no longer be read, so it holds nobody's place: a caller that never released one
    /// (it was stopped half way, or its release was lost) is not refused every capture from then on.
    fn busy(&self, caller: &PluginId) -> bool {
        let live = || self.captures.values().filter(|capture| capture.live());
        live().count() >= MOST_HANDLES || live().any(|capture| capture.caller == *caller)
    }

    /// Hold `content` for `caller` and tell it how to ask for it. `fresh` says whether it is a new copy.
    fn capture(
        &mut self,
        caller: &PluginId,
        handle: String,
        content: Content,
        fresh: bool,
    ) -> Result<Value, Refusal> {
        // The owner's counter never repeats a name. If one ever did, replacing the earlier capture would silently
        // take another extension's text away, so it is refused instead.
        if self.captures.contains_key(&handle) {
            return Err("That clipboard handle is already in use");
        }
        self.captures.retain(|_, capture| capture.live());
        let bytes = content.len();
        let kind = match content {
            Content::Text(_) => TEXT,
            Content::Picture(_) => PNG,
        };
        self.captures.insert(
            handle.clone(),
            Capture {
                caller: caller.clone(),
                content,
                taken: Instant::now(),
            },
        );
        Ok(json!({"available":true,"clip":handle,"bytes":bytes,"changed":fresh,"type":kind}))
    }

    /// Redeem a text the application itself was given for this caller, as one capture. The caller has already proven
    /// the text is its own and still valid; this only holds it under the same bounds as a read.
    pub fn hold_selected(
        &mut self,
        caller: &PluginId,
        handle: String,
        text: String,
    ) -> Result<Value, Refusal> {
        if self.busy(caller) {
            return Err("Release the captured text before capturing another");
        }
        if text.is_empty() || text.len() > self.largest {
            return Err("Selected text is outside its bound");
        }
        self.capture(caller, handle, Content::Text(text), false)
    }

    /// Whether `caller` may capture now. Checked before the platform is asked, so a refused caller costs nothing.
    pub fn may_capture(&self, caller: &PluginId) -> Result<(), Refusal> {
        if self.busy(caller) {
            Err("Release the captured text before capturing another")
        } else {
            Ok(())
        }
    }

    /// Hold what the platform read, or say nothing was readable.
    pub fn held(
        &mut self,
        caller: &PluginId,
        handle: String,
        reading: Reading,
    ) -> Result<Value, Refusal> {
        let within = |content: &Content| match content {
            Content::Text(text) => !text.is_empty() && text.len() <= self.largest,
            Content::Picture(png) => is_png(png),
        };
        match reading.content.filter(within) {
            // Asked again: several reads can be under way before the first one is held.
            Some(content) => {
                self.may_capture(caller)?;
                self.capture(caller, handle, content, reading.changed)
            }
            None => Ok(json!({"available":false})),
        }
    }

    /// One bounded piece of a captured text, never splitting a character.
    pub fn chunk(&mut self, caller: &PluginId, arguments: &Value) -> Result<Value, Refusal> {
        let handle = name(arguments, "clip")?;
        let offset = offset(arguments)?;
        let capture = self
            .captures
            .get(&handle)
            .filter(|capture| capture.caller == *caller)
            .ok_or("Unknown captured text")?;
        if !capture.live() {
            self.captures.remove(&handle);
            return Err("The captured text expired");
        }
        let Content::Text(text) = &capture.content else {
            return Err("A picture is read over a data connection");
        };
        if offset > text.len() || !text.is_char_boundary(offset) {
            return Err("Invalid clipboard offset");
        }
        let mut end = offset;
        let mut remaining = CHUNK_TEXT_BUDGET;
        for character in text[offset..].chars() {
            let utf8 = character.len_utf8();
            // Compact JSON writes UTF-8 as-is except for escapes, with short spellings for these seven characters.
            let encoded = match character {
                '"' | '\\' | '\x08' | '\t' | '\n' | '\x0c' | '\r' => 2,
                '\0'..='\x1f' => 6,
                _ => utf8,
            };
            if end + utf8 - offset > CLIPBOARD_CHUNK_BYTES || encoded > remaining {
                break;
            }
            remaining -= encoded;
            end += utf8;
        }
        Ok(json!({"text":&text[offset..end],"next":end}))
    }

    /// Begin a replacement of a declared size. Nothing reaches the clipboard until it is committed whole.
    pub fn begin(
        &mut self,
        caller: &PluginId,
        handle: String,
        arguments: &Value,
    ) -> Result<Value, Refusal> {
        let (content, largest) = match arguments.get("type").map(Value::as_str) {
            None | Some(Some(TEXT)) => (Content::Text(String::new()), self.largest),
            Some(Some(PNG)) => (Content::Picture(Arc::default()), MAX_PICTURE),
            Some(_) => return Err("Unsupported clipboard type"),
        };
        let size = arguments
            .get("bytes")
            .and_then(Value::as_u64)
            .and_then(|size| usize::try_from(size).ok())
            .filter(|size| *size > 0 && *size <= largest)
            .ok_or("Invalid clipboard size")?;
        // A replacement past its lifetime can be neither continued nor committed. One its caller could not abort
        // (it was stopped half way, or the abort was lost) must not refuse that caller every write from then on.
        self.replacements
            .retain(|_, replacement| replacement.live());
        if self.replacements.len() >= MOST_HANDLES
            || self
                .replacements
                .values()
                .any(|replacement| replacement.caller == *caller)
        {
            return Err("Finish the pending replacement before starting another");
        }
        if self.replacements.contains_key(&handle) {
            return Err("That clipboard handle is already in use");
        }
        self.replacements.insert(
            handle.clone(),
            Replacement {
                caller: caller.clone(),
                size,
                content,
                started: Instant::now(),
            },
        );
        Ok(json!({"put":handle}))
    }

    /// One more piece, at exactly the offset reached: no gaps, no overlap, no more than was declared.
    pub fn append(&mut self, caller: &PluginId, arguments: &Value) -> Result<Value, Refusal> {
        let handle = name(arguments, "put")?;
        let piece = arguments
            .get("text")
            .and_then(Value::as_str)
            .filter(|piece| piece.len() <= CLIPBOARD_CHUNK_BYTES)
            .ok_or("Invalid clipboard piece")?;
        let offset = arguments
            .get("offset")
            .and_then(Value::as_u64)
            .ok_or("Missing clipboard offset")?;
        let replacement = self
            .replacements
            .get_mut(&handle)
            .filter(|replacement| replacement.caller == *caller)
            .ok_or("Unknown pending replacement")?;
        let live = replacement.live();
        let Content::Text(text) = &mut replacement.content else {
            return Err("A picture is written over a data connection");
        };
        if !live || offset != text.len() as u64 || text.len() + piece.len() > replacement.size {
            return Err("Invalid clipboard piece");
        }
        text.push_str(piece);
        Ok(json!({"next":text.len()}))
    }

    /// Take a finished replacement out, for the platform to write. Only a complete one, within its lifetime.
    pub fn finish(&mut self, caller: &PluginId, arguments: &Value) -> Result<Content, Refusal> {
        let handle = name(arguments, "put")?;
        let replacement = self
            .replacements
            .get(&handle)
            .filter(|replacement| replacement.caller == *caller)
            .ok_or("Unknown pending replacement")?;
        if !replacement.live() || replacement.content.len() != replacement.size {
            return Err("The replacement is incomplete");
        }
        self.replacements
            .remove(&handle)
            .map(|replacement| replacement.content)
            .ok_or("Unknown pending replacement")
    }

    /// Promise `caller` one data connection for the picture it captured (`clip`), or for the one it began to write (`put`).
    pub fn open(
        &mut self,
        caller: &PluginId,
        arguments: &Value,
        writing: bool,
    ) -> Result<Value, Refusal> {
        self.claims
            .retain(|_, claim| claim.issued.elapsed() <= CLAIM_TTL);
        self.active.retain(|active| !active.held.is_closed());
        let (flow, bytes) = if writing {
            let put = name(arguments, "put")?;
            let promised = self
                .claims
                .values()
                .any(|claim| matches!(&claim.flow, Flow::Into { put: other, .. } if *other == put));
            if promised
                || self
                    .active
                    .iter()
                    .any(|active| active.put.as_ref() == Some(&put))
            {
                return Err("This replacement already has its data connection");
            }
            let replacement = self
                .replacements
                .get(&put)
                .filter(|replacement| replacement.caller == *caller && replacement.live())
                .ok_or("Unknown pending replacement")?;
            match &replacement.content {
                Content::Picture(png) if png.is_empty() => {}
                _ => return Err("This replacement takes no data connection"),
            }
            let bytes = replacement.size;
            (Flow::Into { put, bytes }, bytes)
        } else {
            let clip = name(arguments, "clip")?;
            let capture = self
                .captures
                .get(&clip)
                .filter(|capture| capture.caller == *caller && capture.live())
                .ok_or("Unknown captured picture")?;
            let Content::Picture(png) = &capture.content else {
                return Err("Text is read in pieces");
            };
            (Flow::Out(png.clone()), png.len())
        };
        let callers = || {
            let active = self.active.iter().map(|active| &active.caller);
            self.claims
                .values()
                .map(|claim| &claim.caller)
                .chain(active)
        };
        if callers().count() >= MOST_CLAIMS
            || callers().filter(|other| *other == caller).count() >= MOST_OWN_CLAIMS
        {
            return Err("Use the data connections already promised first");
        }
        let id = rand::random::<u64>() & (CLAIM_BIT - 1) | CLAIM_BIT;
        if self.claims.contains_key(&id) {
            return Err("That clipboard handle is already in use");
        }
        self.claims.insert(
            id,
            Claim {
                caller: caller.clone(),
                flow,
                issued: Instant::now(),
            },
        );
        Ok(json!({"claim":id,"bytes":bytes}))
    }

    /// What the connection `caller` opened with `id` is for. A claim works once, in time, and only for who it was given to.
    /// It keeps its place among the connections until it has been carried.
    pub fn redeem(&mut self, caller: &PluginId, id: u64) -> Option<Transfer> {
        if self.claims.get(&id)?.caller != *caller {
            return None;
        }
        let claim = self.claims.remove(&id)?;
        if claim.issued.elapsed() > CLAIM_TTL {
            return None;
        }
        let (held, watched) = oneshot::channel();
        self.active.push(Active {
            caller: claim.caller,
            put: match &claim.flow {
                Flow::Into { put, .. } => Some(put.clone()),
                Flow::Out(_) => None,
            },
            held,
        });
        Some(Transfer {
            flow: claim.flow,
            held: watched,
        })
    }

    /// A picture that arrived whole becomes the content of the replacement it was sent for, if that still waits for it.
    fn fill(&mut self, caller: &PluginId, put: &str, png: Vec<u8>) -> bool {
        match self.replacements.get_mut(put) {
            Some(replacement)
                if replacement.caller == *caller
                    && replacement.live()
                    && replacement.size == png.len()
                    && is_png(&png) =>
            {
                replacement.content = Content::Picture(Arc::new(png));
                true
            }
            _ => false,
        }
    }

    /// Discard one pending write without touching captures or the platform clipboard.
    pub fn abort(&mut self, caller: &PluginId, arguments: &Value) -> Result<Value, Refusal> {
        let put = name(arguments, "put")?;
        let aborted = match self.replacements.entry(put.clone()) {
            std::collections::hash_map::Entry::Occupied(entry) if entry.get().caller == *caller => {
                entry.remove();
                self.active
                    .retain(|active| active.put.as_ref() != Some(&put));
                self.claims.retain(
                    |_, claim| !matches!(&claim.flow, Flow::Into { put: other, .. } if *other == put),
                );
                true
            }
            _ => false,
        };
        Ok(json!({"aborted":aborted}))
    }

    /// Give back everything `caller` holds. Also what ends a generation.
    pub fn release(&mut self, caller: &PluginId) {
        self.captures.retain(|_, capture| capture.caller != *caller);
        self.replacements
            .retain(|_, replacement| replacement.caller != *caller);
        self.claims.retain(|_, claim| claim.caller != *caller);
        self.active.retain(|active| active.caller != *caller);
    }
}

/// What a call is, once its arguments are read. The owner dispatches on this and not on strings.
pub enum Method {
    Read,
    Observe,
    Chunk,
    OpenRead,
    OpenWrite,
    Write,
    Append,
    Commit,
    Abort,
    Reset,
    Release,
}

impl Method {
    /// `selected` is not here: redeeming staged input depends on state the owner holds for every facility.
    pub fn parse(method: &str) -> Option<Self> {
        Some(match method {
            "read" => Self::Read,
            "observe" => Self::Observe,
            "chunk" => Self::Chunk,
            "open-read" => Self::OpenRead,
            "open-write" => Self::OpenWrite,
            "write" => Self::Write,
            "append" => Self::Append,
            "commit" => Self::Commit,
            "abort" => Self::Abort,
            "reset" => Self::Reset,
            "release" => Self::Release,
            _ => return None,
        })
    }
}

/// Write a finished replacement through the platform, with a fixed refusal when it declines.
pub async fn commit<B: Board>(board: &B, content: Content) -> Result<Value, Refusal> {
    if board.write(content).await {
        Ok(json!({"written":true}))
    } else {
        Err("The platform refused the clipboard write")
    }
}

/// Whether the caller says it can take a picture. One that does not is never given one.
pub fn pictures(arguments: &Value) -> bool {
    arguments.get("pictures") == Some(&Value::Bool(true))
}

/// Carry one picture over the data connection it was promised. Writing, the extension hears one byte once the picture is whole
/// and accepted, and nothing otherwise; `handles` lends the platform's table for that moment. It ends early when the
/// caller gives its handles back or loses a permission, and never lasts longer than a picture is held.
pub async fn carry<S: AsyncRead + AsyncWrite + Unpin>(
    transfer: Transfer,
    caller: PluginId,
    stream: S,
    handles: impl FnOnce(&mut dyn FnMut(&mut Handles)),
) {
    let Transfer { flow, held } = transfer;
    tokio::select! {
        _ = held => {}
        _ = tokio::time::timeout(PICTURE_LIFETIME, pour(flow, caller, stream, handles)) => {}
    }
}

async fn pour<S: AsyncRead + AsyncWrite + Unpin>(
    flow: Flow,
    caller: PluginId,
    mut stream: S,
    handles: impl FnOnce(&mut dyn FnMut(&mut Handles)),
) {
    match flow {
        Flow::Out(png) => {
            for piece in png.chunks(64 * 1024) {
                if !matches!(
                    tokio::time::timeout(STALLED, stream.write_all(piece)).await,
                    Ok(Ok(()))
                ) {
                    return;
                }
            }
        }
        Flow::Into { put, bytes } => {
            let mut png = Vec::new();
            let mut whole = (&mut stream).take(bytes as u64 + 1);
            loop {
                match tokio::time::timeout(STALLED, whole.read_buf(&mut png)).await {
                    Ok(Ok(0)) => break,
                    Ok(Ok(_)) => {}
                    _ => return,
                }
            }
            let mut kept = false;
            handles(&mut |handles| kept = handles.fill(&caller, &put, std::mem::take(&mut png)));
            if !kept {
                return;
            }
            let _ = tokio::time::timeout(CLAIM_TTL, stream.write_all(&[1])).await;
        }
    }
    let _ = tokio::time::timeout(CLAIM_TTL, stream.shutdown()).await;
}

/// Ask the platform to forget earlier copies.
pub async fn reset<B: Board>(board: &B) -> Value {
    json!({"reset":board.reset().await})
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn who(name: &str) -> PluginId {
        PluginId::new(name).unwrap()
    }
    fn reading(text: &str) -> Reading {
        Reading {
            content: Some(Content::Text(text.into())),
            changed: false,
        }
    }
    fn held(handles: &mut Handles, caller: &PluginId, handle: &str, text: &str) -> Value {
        handles.held(caller, handle.into(), reading(text)).unwrap()
    }

    fn text(content: Content) -> String {
        match content {
            Content::Text(text) => text,
            Content::Picture(_) => panic!("a picture where text was expected"),
        }
    }

    fn reply(value: Value) -> peersus_api::message::Operation {
        use peersus_api::message::{Operation, Outcome};
        Operation::Reply {
            ticket: u64::MAX,
            result: Outcome::ok(value),
        }
    }

    /// A platform that records what it was asked to do, and answers as scripted.
    struct Script {
        text: Mutex<Option<String>>,
        written: Mutex<Vec<String>>,
        accept: bool,
    }
    impl Board for Script {
        async fn read(&self, _: bool, _: bool) -> Reading {
            Reading {
                content: self.text.lock().unwrap().clone().map(Content::Text),
                changed: true,
            }
        }
        async fn write(&self, content: Content) -> bool {
            self.written.lock().unwrap().push(text(content));
            self.accept
        }
        async fn reset(&self) -> bool {
            true
        }
    }

    #[test]
    fn full_size_unicode_survives_bounded_pieces_both_ways() {
        // Nine bytes a repeat, so 900 000: larger than a control message, below the bound, and made of characters that
        // must never be split.
        let text = "\0\"\\🙂é".repeat(100_000);
        assert!(text.len() < MAX_CLIPBOARD_BYTES && text.len() > 1024 * 400);
        let mut handles = Handles::default();
        let caller = who("one");
        let shown = held(&mut handles, &caller, "clip-1", &text);
        let mut got = String::new();
        loop {
            let piece = handles
                .chunk(&caller, &json!({"clip":shown["clip"],"offset":got.len()}))
                .unwrap();
            assert!(peersus_api::message::bounded(&reply(piece.clone())));
            let part = piece["text"].as_str().unwrap();
            got.push_str(part);
            assert_eq!(piece["next"].as_u64().unwrap() as usize, got.len());
            if got.len() == text.len() {
                break;
            }
            assert!(
                !part.is_empty(),
                "a piece that makes no progress would loop forever"
            );
        }
        assert_eq!(got, text);
        let begun = handles
            .begin(&caller, "put-1".into(), &json!({"bytes":got.len()}))
            .unwrap();
        let mut offset = 0;
        while offset < got.len() {
            let mut end = (offset + CLIPBOARD_CHUNK_BYTES).min(got.len());
            while !got.is_char_boundary(end) {
                end -= 1;
            }
            handles
                .append(
                    &caller,
                    &json!({"put":begun["put"],"offset":offset,"text":&got[offset..end]}),
                )
                .unwrap();
            offset = end;
        }
        assert_eq!(
            self::text(
                handles
                    .finish(&caller, &json!({"put":begun["put"]}))
                    .unwrap()
            ),
            text
        );
    }

    #[test]
    fn escaped_clipboard_reads_fit_the_full_reply_at_the_broker_limit() {
        use peersus_api::message::{MAX_PAYLOAD, bounded};

        let overhead = serde_json::to_vec(&reply(json!({"text":"","next":MAX_CLIPBOARD_BYTES})))
            .unwrap()
            .len();
        let room = MAX_PAYLOAD - overhead;
        // Use the widest `next` that a clipboard reply can carry.
        let start = MAX_CLIPBOARD_BYTES - CLIPBOARD_CHUNK_BYTES;
        let padding = "x".repeat(start);
        let caller = who("one");
        for (escaped_len, tail) in [
            (room - 1, ""),
            (room, ""),
            (room - 1, "é"),
            (room, "\u{001f}"),
        ] {
            let short_escapes = "\"\\\x08\t\n\x0c\r";
            let remaining = escaped_len - 2 * short_escapes.len();
            let fitting = format!(
                "{short_escapes}{}{}",
                "\u{001f}".repeat(remaining / 6),
                "x".repeat(remaining % 6)
            );
            let text = format!("{padding}{fitting}{tail}");
            let mut handles = Handles::default();
            held(&mut handles, &caller, "clip-1", &text);
            let first = handles
                .chunk(&caller, &json!({"clip":"clip-1","offset":start}))
                .unwrap();
            let end = start + fitting.len();
            assert_eq!(first["text"], fitting);
            assert_eq!(first["next"], end);
            let first = reply(first);
            assert!(bounded(&first));
            assert_eq!(
                serde_json::to_vec(&first).unwrap().len(),
                overhead + escaped_len
            );
            if !tail.is_empty() {
                let next = handles
                    .chunk(&caller, &json!({"clip":"clip-1","offset":end}))
                    .unwrap();
                assert_eq!(next, json!({"text":tail,"next":text.len()}));
                assert!(bounded(&reply(next)));
            }
        }
    }

    #[test]
    fn a_repeated_handle_name_is_refused_and_never_replaces_another_callers_text() {
        let mut handles = Handles::default();
        let (one, two) = (who("one"), who("two"));
        let shown = held(&mut handles, &one, "clip-1", "mine");
        assert_eq!(
            handles.held(&two, "clip-1".into(), reading("theirs")),
            Err("That clipboard handle is already in use")
        );
        let piece = handles
            .chunk(&one, &json!({"clip":shown["clip"],"offset":0}))
            .unwrap();
        assert_eq!(
            piece["text"], "mine",
            "the earlier capture is exactly as it was"
        );
        handles
            .begin(&one, "put-1".into(), &json!({"bytes":1}))
            .unwrap();
        assert_eq!(
            handles.begin(&two, "put-1".into(), &json!({"bytes":1})),
            Err("That clipboard handle is already in use")
        );
    }

    #[test]
    fn one_extensions_handles_are_invisible_and_unusable_to_another() {
        let mut handles = Handles::default();
        let (one, two) = (who("one"), who("two"));
        let shown = held(&mut handles, &one, "clip-1", "private");
        assert_eq!(
            handles.chunk(&two, &json!({"clip":shown["clip"],"offset":0})),
            Err("Unknown captured text")
        );
        let begun = handles
            .begin(&one, "put-1".into(), &json!({"bytes":1}))
            .unwrap();
        handles
            .append(&one, &json!({"put":begun["put"],"offset":0,"text":"x"}))
            .unwrap();
        assert_eq!(
            handles.append(&two, &json!({"put":begun["put"],"offset":1,"text":"y"})),
            Err("Unknown pending replacement")
        );
        assert_eq!(
            handles.finish(&two, &json!({"put":begun["put"]})).err(),
            Some("Unknown pending replacement")
        );
        // Both still belong to their owner, untouched by the attempts.
        assert!(
            handles
                .chunk(&one, &json!({"clip":shown["clip"],"offset":0}))
                .is_ok()
        );
        assert_eq!(
            text(handles.finish(&one, &json!({"put":begun["put"]})).unwrap()),
            "x"
        );
    }

    #[test]
    fn a_caller_holds_one_capture_and_one_replacement_and_all_callers_together_four() {
        let mut handles = Handles::default();
        let one = who("one");
        held(&mut handles, &one, "clip-1", "a");
        assert!(
            handles.may_capture(&one).is_err(),
            "a second capture waits for the first to be released"
        );
        for n in 0..3 {
            held(
                &mut handles,
                &who(&format!("c{n}")),
                &format!("clip-c{n}"),
                "a",
            );
        }
        assert!(
            handles.may_capture(&who("late")).is_err(),
            "four in all is the bound"
        );
        handles.release(&one);
        assert!(
            handles.may_capture(&who("late")).is_ok(),
            "a release frees room for others"
        );
        handles
            .begin(&one, "put-1".into(), &json!({"bytes":1}))
            .unwrap();
        assert_eq!(
            handles.begin(&one, "put-2".into(), &json!({"bytes":1})),
            Err("Finish the pending replacement before starting another")
        );
    }

    #[test]
    fn a_handle_past_its_lifetime_holds_nobodys_place() {
        let mut handles = Handles::default();
        let caller = who("one");
        let long_ago = Instant::now()
            .checked_sub(LIFETIME + Duration::from_secs(1))
            .unwrap();
        // A write its caller began and could neither finish nor abort.
        handles
            .begin(&caller, "put-1".into(), &json!({"bytes":2}))
            .unwrap();
        handles.replacements.get_mut("put-1").unwrap().started = long_ago;
        assert_eq!(
            handles.append(&caller, &json!({"put":"put-1","offset":0,"text":"ab"})),
            Err("Invalid clipboard piece"),
            "it can no longer be continued"
        );
        let begun = handles
            .begin(&caller, "put-2".into(), &json!({"bytes":2}))
            .expect("an abandoned write does not refuse every later one");
        assert_eq!(begun["put"], "put-2");
        assert!(!handles.replacements.contains_key("put-1"));
        // The same for a captured text that was never released.
        held(&mut handles, &caller, "clip-1", "text");
        assert!(
            handles.may_capture(&caller).is_err(),
            "a live one still does"
        );
        handles.captures.get_mut("clip-1").unwrap().taken = long_ago;
        assert!(handles.may_capture(&caller).is_ok());
        held(&mut handles, &caller, "clip-2", "next");
        assert!(!handles.captures.contains_key("clip-1"));
    }

    #[test]
    fn a_replacement_commits_only_complete_and_in_order() {
        let mut handles = Handles::default();
        let caller = who("one");
        let begun = handles
            .begin(&caller, "put-1".into(), &json!({"bytes":3}))
            .unwrap();
        let put = &begun["put"];
        // Too early, a gap, an overlap, too much, and a piece over the bound.
        assert!(handles.finish(&caller, &json!({"put":put})).is_err());
        for (offset, text) in [(1, "a"), (0, "abcd")] {
            assert!(
                handles
                    .append(&caller, &json!({"put":put,"offset":offset,"text":text}))
                    .is_err()
            );
        }
        assert!(
            handles
                .append(
                    &caller,
                    &json!({"put":put,"offset":0,"text":"x".repeat(CLIPBOARD_CHUNK_BYTES + 1)})
                )
                .is_err()
        );
        handles
            .append(&caller, &json!({"put":put,"offset":0,"text":"ab"}))
            .unwrap();
        assert!(
            handles
                .append(&caller, &json!({"put":put,"offset":0,"text":"zz"}))
                .is_err(),
            "no overlap"
        );
        assert!(
            handles.finish(&caller, &json!({"put":put})).is_err(),
            "two of three is not complete"
        );
        handles
            .append(&caller, &json!({"put":put,"offset":2,"text":"c"}))
            .unwrap();
        assert_eq!(
            text(handles.finish(&caller, &json!({"put":put})).unwrap()),
            "abc"
        );
        assert!(
            handles.finish(&caller, &json!({"put":put})).is_err(),
            "a finished replacement is gone"
        );
    }

    #[test]
    fn sizes_and_offsets_outside_their_bounds_are_refused() {
        let mut handles = Handles::default();
        let caller = who("one");
        for bytes in [
            json!(0),
            json!(MAX_CLIPBOARD_BYTES + 1),
            json!(-1),
            json!("5"),
            json!(null),
        ] {
            assert_eq!(
                handles.begin(&caller, "put-1".into(), &json!({"bytes":bytes})),
                Err("Invalid clipboard size"),
                "{bytes}"
            );
        }
        let shown = held(&mut handles, &caller, "clip-1", "héllo");
        // An offset past the end, and one inside a multi-byte character.
        for offset in [json!(100), json!(2), json!(-1), json!("0")] {
            assert!(
                handles
                    .chunk(&caller, &json!({"clip":shown["clip"],"offset":offset}))
                    .is_err(),
                "{offset}"
            );
        }
    }

    #[test]
    fn nothing_readable_holds_nothing_and_an_oversize_text_is_never_held() {
        let mut handles = Handles::default();
        let caller = who("one");
        for text in [
            None,
            Some(String::new()),
            Some("x".repeat(MAX_CLIPBOARD_BYTES + 1)),
        ] {
            let shown = handles
                .held(
                    &caller,
                    "clip-1".into(),
                    Reading {
                        content: text.map(Content::Text),
                        changed: true,
                    },
                )
                .unwrap();
            assert_eq!(shown, json!({"available":false}));
        }
        assert!(
            handles.may_capture(&caller).is_ok(),
            "nothing was held, so nothing blocks the next capture"
        );
    }

    #[test]
    fn selected_text_is_held_under_the_same_bounds_and_never_marked_as_a_new_copy() {
        let mut handles = Handles::default();
        let caller = who("one");
        let shown = handles
            .hold_selected(&caller, "clip-1".into(), "shared".into())
            .unwrap();
        assert_eq!(shown["changed"], false);
        assert_eq!(
            handles.hold_selected(&caller, "clip-2".into(), "again".into()),
            Err("Release the captured text before capturing another")
        );
        handles.release(&caller);
        for text in [String::new(), "x".repeat(MAX_CLIPBOARD_BYTES + 1)] {
            assert_eq!(
                handles.hold_selected(&caller, "clip-3".into(), text),
                Err("Selected text is outside its bound")
            );
        }
    }

    #[test]
    fn a_platform_can_lower_the_bound_and_never_raise_it_and_the_refusal_comes_at_the_start() {
        let caller = who("one");
        let mut small = Handles::bounded(64 * 1024);
        // Over the platform's bound, refused when the replacement begins, before anything was sent.
        assert_eq!(
            small.begin(&caller, "put-1".into(), &json!({"bytes":64 * 1024 + 1})),
            Err("Invalid clipboard size")
        );
        assert!(
            small
                .begin(&caller, "put-1".into(), &json!({"bytes":64 * 1024}))
                .is_ok(),
            "exactly the bound is fine"
        );
        // A text over it is not held when read either, and selected text obeys the same bound.
        let mut small = Handles::bounded(64 * 1024);
        let big = "x".repeat(64 * 1024 + 1);
        assert_eq!(
            small.held(&caller, "clip-1".into(), reading(&big)).unwrap(),
            json!({"available":false})
        );
        assert_eq!(
            small.hold_selected(&caller, "clip-1".into(), big),
            Err("Selected text is outside its bound")
        );
        // Asking for more than the application allows is clamped to what the application allows.
        let mut wide = Handles::bounded(usize::MAX);
        assert_eq!(
            wide.begin(
                &caller,
                "put-1".into(),
                &json!({"bytes":MAX_CLIPBOARD_BYTES + 1})
            ),
            Err("Invalid clipboard size")
        );
        assert!(
            wide.begin(
                &caller,
                "put-2".into(),
                &json!({"bytes":MAX_CLIPBOARD_BYTES})
            )
            .is_ok()
        );
    }

    #[test]
    fn releasing_a_caller_removes_everything_it_holds_and_nothing_of_anyone_else() {
        let mut handles = Handles::default();
        let (one, two) = (who("one"), who("two"));
        held(&mut handles, &one, "clip-1", "mine");
        let begun = handles
            .begin(&one, "put-1".into(), &json!({"bytes":1}))
            .unwrap();
        let theirs = held(&mut handles, &two, "clip-2", "theirs");
        handles.release(&one);
        assert!(
            handles
                .chunk(&one, &json!({"clip":"clip-1","offset":0}))
                .is_err()
        );
        assert!(
            handles
                .append(&one, &json!({"put":begun["put"],"offset":0,"text":"x"}))
                .is_err()
        );
        assert!(
            handles
                .chunk(&two, &json!({"clip":theirs["clip"],"offset":0}))
                .is_ok()
        );
    }

    #[tokio::test]
    async fn the_platform_decides_what_is_written_and_a_refusal_is_reported_in_fixed_words() {
        let accepting = Script {
            text: Mutex::new(Some("now".into())),
            written: Mutex::default(),
            accept: true,
        };
        assert_eq!(
            commit(&accepting, Content::Text("text".into()))
                .await
                .unwrap(),
            json!({"written":true})
        );
        assert_eq!(accepting.written.lock().unwrap().as_slice(), ["text"]);
        let refusing = Script {
            text: Mutex::new(None),
            written: Mutex::default(),
            accept: false,
        };
        assert_eq!(
            commit(&refusing, Content::Text("text".into())).await,
            Err("The platform refused the clipboard write")
        );
        assert_eq!(reset(&refusing).await, json!({"reset":true}));
        assert!(refusing.read(false, false).await.content.is_none());
    }

    #[test]
    fn only_the_methods_this_module_owns_are_recognised() {
        for known in [
            "read",
            "observe",
            "chunk",
            "open-read",
            "open-write",
            "write",
            "append",
            "commit",
            "abort",
            "reset",
            "release",
        ] {
            assert!(Method::parse(known).is_some(), "{known}");
        }
        // Redeeming staged input is the owner's, because it shares state with every other facility.
        for other in ["selected", "", "READ", "request", "chunk "] {
            assert!(Method::parse(other).is_none(), "{other:?}");
        }
    }

    /// A PNG by its shape: nothing here looks at pixels.
    fn png(filler: &[u8]) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        let header = [0, 0, 0, 2, 0, 0, 0, 2, 8, 6, 0, 0, 0];
        for (kind, data) in [
            (b"IHDR", header.as_slice()),
            (b"IDAT", filler),
            (b"IEND", &[]),
        ] {
            bytes.extend((data.len() as u32).to_be_bytes());
            bytes.extend(kind);
            bytes.extend(data);
            bytes.extend([0; 4]);
        }
        bytes
    }

    fn captured(handles: &mut Handles, caller: &PluginId, png: &[u8]) -> Value {
        let reading = Reading {
            content: Some(Content::Picture(Arc::new(png.to_vec()))),
            changed: true,
        };
        handles.held(caller, "clip-1".into(), reading).unwrap()
    }

    /// Both ends of a data connection, as an extension's process has the other one.
    fn connection() -> (tokio::io::DuplexStream, tokio::io::DuplexStream) {
        tokio::io::duplex(1024)
    }

    #[tokio::test]
    async fn a_picture_crosses_whole_both_ways_on_connections_that_work_once() {
        let picture = png(&vec![7; 200_000]);
        let mut handles = Handles::default();
        let (one, two) = (who("one"), who("two"));
        let shown = captured(&mut handles, &one, &picture);
        assert_eq!(
            (&shown["type"], &shown["bytes"], &shown["changed"]),
            (&json!("image/png"), &json!(picture.len()), &json!(true))
        );
        assert!(
            handles
                .chunk(&one, &json!({"clip":"clip-1","offset":0}))
                .is_err()
        );
        assert!(handles.open(&two, &shown, false).is_err());
        let promised = handles.open(&one, &shown, false).unwrap();
        let id = promised["claim"].as_u64().unwrap();
        assert_ne!(id & CLAIM_BIT, 0);
        assert!(handles.redeem(&two, id).is_none());
        let flow = handles.redeem(&one, id).unwrap();
        assert!(handles.redeem(&one, id).is_none(), "a claim works once");
        let (ours, mut theirs) = connection();
        let sending = tokio::spawn(carry(flow, one.clone(), ours, |_| {}));
        let mut got = Vec::new();
        theirs.read_to_end(&mut got).await.unwrap();
        sending.await.unwrap();
        assert!(got == picture);

        let shared = Arc::new(Mutex::new(handles));
        // Whole and a picture; one that is not; one that ends early; one that goes on.
        let mut broken = picture.clone();
        broken[0] = 0;
        for (number, (sent, accepted)) in [
            (picture.clone(), true),
            (broken, false),
            (picture[..picture.len() - 1].to_vec(), false),
            ([picture.clone(), vec![0]].concat(), false),
        ]
        .into_iter()
        .enumerate()
        {
            let (put, flow) = {
                let mut handles = shared.lock().unwrap();
                let begun = handles
                    .begin(
                        &one,
                        format!("put-{number}"),
                        &json!({"bytes":picture.len(),"type":"image/png"}),
                    )
                    .unwrap();
                assert!(
                    handles
                        .append(&one, &json!({"put":begun["put"],"offset":0,"text":"x"}))
                        .is_err()
                );
                assert!(handles.finish(&one, &begun).is_err(), "nothing arrived yet");
                let id = handles.open(&one, &begun, true).unwrap()["claim"]
                    .as_u64()
                    .unwrap();
                (begun, handles.redeem(&one, id).unwrap())
            };
            let (ours, theirs) = connection();
            let table = shared.clone();
            let receiving = tokio::spawn(carry(flow, one.clone(), ours, move |run| {
                run(&mut table.lock().unwrap());
            }));
            let (mut read, mut write) = tokio::io::split(theirs);
            let sending = tokio::spawn(async move {
                let _ = write.write_all(&sent).await;
                let _ = write.shutdown().await;
            });
            let mut answer = Vec::new();
            let _ = read.read_to_end(&mut answer).await;
            sending.await.unwrap();
            receiving.await.unwrap();
            assert_eq!(answer, if accepted { vec![1] } else { vec![] });
            let mut handles = shared.lock().unwrap();
            match handles.finish(&one, &put) {
                Ok(Content::Picture(kept)) if accepted => assert!(*kept == picture),
                Err(_) if !accepted => {}
                _ => panic!("case {number}"),
            }
            handles.abort(&one, &put).unwrap();
        }
    }

    #[test]
    fn a_picture_that_is_none_is_never_held_and_an_unknown_type_is_refused() {
        let mut handles = Handles::default();
        let one = who("one");
        for content in [Vec::new(), b"\xff\xd8\xff a photograph".to_vec()] {
            assert_eq!(
                captured(&mut handles, &one, &content),
                json!({"available":false})
            );
        }
        for kind in [json!("image/jpeg"), json!(1), Value::Null] {
            assert_eq!(
                handles.begin(&one, "put".into(), &json!({"bytes":1,"type":kind})),
                Err("Unsupported clipboard type")
            );
        }
        assert_eq!(
            handles.begin(
                &one,
                "put".into(),
                &json!({"bytes":MAX_PICTURE + 1,"type":"image/png"})
            ),
            Err("Invalid clipboard size")
        );
        // A platform that carries less text carries no less of a picture.
        let mut phone = Handles::bounded(16);
        assert!(
            phone
                .begin(
                    &one,
                    "put".into(),
                    &json!({"bytes":MAX_PICTURE,"type":"image/png"})
                )
                .is_ok()
        );
    }

    #[test]
    fn aborting_a_replacement_frees_its_promised_connection_and_a_second_read_under_way_is_not_held()
     {
        let mut handles = Handles::default();
        let one = who("one");
        for n in 0..2 * MOST_OWN_CLAIMS {
            let bytes = png(b"small").len();
            let begun = handles
                .begin(&one, format!("put-{n}"), &json!({"bytes":bytes,"type":PNG}))
                .unwrap();
            handles.open(&one, &begun, true).unwrap();
            handles.abort(&one, &begun).unwrap();
        }
        held(&mut handles, &one, "clip-1", "a");
        assert!(handles.held(&one, "clip-2".into(), reading("b")).is_err());
    }

    #[test]
    fn a_stopped_caller_leaves_no_promised_connection_and_none_can_pile_up() {
        let mut handles = Handles::default();
        let one = who("one");
        let shown = captured(&mut handles, &one, &png(b""));
        let first = handles.open(&one, &shown, false).unwrap()["claim"]
            .as_u64()
            .unwrap();
        for _ in 1..MOST_OWN_CLAIMS {
            handles.open(&one, &shown, false).unwrap();
        }
        assert!(handles.open(&one, &shown, false).is_err());
        handles.release(&one);
        assert!(handles.redeem(&one, first).is_none());
    }

    #[tokio::test]
    async fn a_connection_being_carried_keeps_its_place_and_ends_with_the_handles_of_its_caller() {
        let handles = Arc::new(Mutex::new(Handles::default()));
        let one = who("one");
        let begun = handles
            .lock()
            .unwrap()
            .begin(
                &one,
                "put".into(),
                &json!({"bytes":1000,"type":"image/png"}),
            )
            .unwrap();
        let open = || handles.lock().unwrap().open(&one, &begun, true);
        let id = open().unwrap()["claim"].as_u64().unwrap();
        assert!(open().is_err(), "one connection writes one picture");
        let transfer = handles.lock().unwrap().redeem(&one, id).unwrap();
        assert!(open().is_err(), "also while it is being carried");
        let (ours, theirs) = tokio::io::duplex(64);
        let table = handles.clone();
        let carrying = tokio::spawn(carry(transfer, one.clone(), ours, move |run| {
            run(&mut table.lock().unwrap());
        }));
        handles.lock().unwrap().release(&one);
        tokio::time::timeout(Duration::from_secs(5), carrying)
            .await
            .expect("what was given back is carried no further")
            .unwrap();
        drop(theirs);
    }
}
