//! The X11 selection as far as the clipboard needs it: a window to listen with, text or a picture read, text or a picture offered.
//!
//! A selection has no contents of its own: whoever copied hands them over each time they are asked for. So reading is a question
//! to another program, which may never answer, and offering is a thread that answers until something else is copied.
use std::{
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use x11rb::{
    COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT, CURRENT_TIME, NONE,
    connection::Connection,
    protocol::{
        Event,
        xproto::{
            Atom, AtomEnum, ChangeWindowAttributesAux, ClientMessageEvent, ConnectionExt as _,
            CreateWindowAux, EventMask, PropMode, Property, SELECTION_NOTIFY_EVENT,
            SelectionNotifyEvent, SelectionRequestEvent, Window, WindowClass,
        },
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        CLIPBOARD,
        TARGETS,
        INCR,
        PNG: b"image/png",
        UTF8: b"text/plain;charset=utf-8",
        PLAIN: b"text/plain",
        UTF8_STRING,
        TEXT,
        PEERSUS_PICTURE,
    }
}

/// How long another program has to hand a picture over: less than what the application gives one clipboard operation.
const READ_LIMIT: Duration = Duration::from_secs(6);
/// The same for text.
const TEXT_LIMIT: Duration = Duration::from_secs(4);
/// The same for the list of what it has, which takes no time to make.
const LIST_LIMIT: Duration = Duration::from_secs(1);
/// Above this a picture goes in pieces of this size: under what every server takes in one request.
const PIECE: usize = 128 * 1024;
/// Programs taking our picture in pieces at once, and how long one that stopped asking keeps its place.
const MOST_TAKERS: usize = 8;
const TAKER_LIMIT: Duration = Duration::from_secs(30);

/// A connection with a window that is never shown, to be told things at. `None` without a server or when it refuses.
pub(crate) fn window() -> Option<(RustConnection, Window)> {
    let (conn, screen) = crate::display::connect_as_told().ok()?;
    let window = conn.generate_id().ok()?;
    let root = conn.setup().roots.get(screen)?.root;
    // Confirmed by the server before going on: a window that was not made would listen to nothing and say nothing.
    conn.create_window(
        COPY_DEPTH_FROM_PARENT,
        window,
        root,
        0,
        0,
        1,
        1,
        0,
        WindowClass::INPUT_ONLY,
        COPY_FROM_PARENT,
        &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
    )
    .ok()?
    .check()
    .ok()?;
    Some((conn, window))
}

/// What one kind of contents was answered with: as it came, or put together from its pieces.
struct Answer {
    bytes: Vec<u8>,
    /// Numbers, for the one question whose answer is a list of them.
    numbers: Vec<Atom>,
}

/// Ask who copied last for one kind of contents. `None` when it has none of that kind, when they are too large, or when they
/// are not handed over within `limit`. A connection for each question: one given up half way leaves nothing behind that a
/// later one could take for its answer.
fn ask(kind: impl FnOnce(&Atoms) -> Atom, limit: Duration, most: usize) -> Option<(Atoms, Answer)> {
    let (conn, window) = window()?;
    let atoms = Atoms::new(&conn).ok()?.reply().ok()?;
    let deadline = Instant::now() + limit;
    conn.convert_selection(
        window,
        atoms.CLIPBOARD,
        kind(&atoms),
        atoms.PEERSUS_PICTURE,
        CURRENT_TIME,
    )
    .ok()?;
    conn.flush().ok()?;
    // Reading a property removes it, which is also how the next piece is asked for.
    let take = || {
        let words = u32::try_from(most / 4 + 1).ok()?;
        conn.get_property(true, window, atoms.PEERSUS_PICTURE, AtomEnum::ANY, 0, words)
            .ok()?
            .reply()
            .ok()
            .filter(|held| held.bytes_after == 0)
    };
    let mut bytes = Vec::new();
    let mut in_pieces = false;
    loop {
        // Looked at each time round: news that never ends must not hold this either.
        if Instant::now() >= deadline {
            return None;
        }
        let event = match conn.poll_for_event().ok()? {
            Some(event) => event,
            None => {
                thread::sleep(Duration::from_millis(1));
                continue;
            }
        };
        match event {
            Event::SelectionNotify(answer) if answer.requestor == window => {
                if answer.property == NONE {
                    return None;
                }
                let held = take()?;
                if held.type_ == atoms.INCR {
                    in_pieces = true;
                } else if held.value.len() <= most {
                    let numbers = held.value32().into_iter().flatten().collect();
                    let bytes = held.value;
                    return Some((atoms, Answer { bytes, numbers }));
                } else {
                    return None;
                }
            }
            Event::PropertyNotify(news)
                if in_pieces
                    && news.atom == atoms.PEERSUS_PICTURE
                    && news.state == Property::NEW_VALUE =>
            {
                let piece = take()?.value;
                if piece.is_empty() {
                    let numbers = Vec::new();
                    return Some((atoms, Answer { bytes, numbers }));
                }
                if bytes.len() + piece.len() > most {
                    return None;
                }
                bytes.extend(piece);
            }
            _ => {}
        }
    }
}

/// The picture on the clipboard as PNG, unless it is above `most` bytes.
pub(crate) fn read_png(most: usize) -> Option<Vec<u8>> {
    ask(|atoms| atoms.PNG, READ_LIMIT, most).map(|(_, answer)| answer.bytes)
}

/// Whether what was copied last has a PNG. `None` when whoever copied it did not answer.
pub(crate) fn offers_png() -> Option<bool> {
    let (conn, _) = window()?;
    let clipboard = Atoms::new(&conn).ok()?.reply().ok()?.CLIPBOARD;
    if conn
        .get_selection_owner(clipboard)
        .ok()?
        .reply()
        .ok()?
        .owner
        == NONE
    {
        return Some(false);
    }
    let (atoms, offered) = ask(|atoms| atoms.TARGETS, LIST_LIMIT, 64 * 1024)?;
    Some(offered.numbers.contains(&atoms.PNG))
}

/// The text on the clipboard, unless it is above `most` bytes. What is offered is asked first: some programs hand over what they
/// have whatever they are asked for, and a picture taken for text costs its whole way over and comes to nothing.
pub(crate) fn read_text(most: usize) -> Option<String> {
    let (atoms, offered) = ask(|atoms| atoms.TARGETS, LIST_LIMIT, 64 * 1024)?;
    let latin = Atom::from(AtomEnum::STRING);
    let kind = [
        atoms.UTF8,
        atoms.UTF8_STRING,
        atoms.PLAIN,
        atoms.TEXT,
        latin,
    ]
    .into_iter()
    .find(|kind| offered.numbers.contains(kind))?;
    let (_, answer) = ask(|_| kind, TEXT_LIMIT, most)?;
    if kind == latin {
        return Some(answer.bytes.into_iter().map(char::from).collect());
    }
    String::from_utf8(answer.bytes).ok()
}

/// What this application copied.
#[derive(Clone)]
struct Held {
    text: bool,
    bytes: Arc<Vec<u8>>,
}

struct Offer {
    conn: RustConnection,
    window: Window,
    atoms: Atoms,
    /// What is offered now; nothing once another program copied something.
    held: Mutex<Option<Held>>,
    ended: AtomicBool,
}

impl Offer {
    fn held(&self) -> std::sync::MutexGuard<'_, Option<Held>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn owns(&self) -> bool {
        self.conn
            .get_selection_owner(self.atoms.CLIPBOARD)
            .ok()
            .and_then(|asked| asked.reply().ok())
            .is_some_and(|answer| answer.owner == self.window)
    }

    /// Answer programs until the server goes away or the clipboard is let go.
    fn serve(&self) {
        let mut takers: Vec<Taker> = Vec::new();
        while let Ok(event) = self.conn.wait_for_event() {
            if self.ended.load(Ordering::Acquire) {
                return;
            }
            match event {
                // Asked, because the news can be older than an offer made since; and asked while nothing can be offered, so
                // that it is not taken for news of an offer that is just being made.
                Event::SelectionClear(_) => {
                    let mut held = self.held();
                    if !self.owns() {
                        *held = None;
                    }
                }
                Event::SelectionRequest(request) => self.hand_over(&request, &mut takers),
                Event::PropertyNotify(news) if news.state == Property::DELETE => {
                    if let Some(at) = takers.iter().position(|taker| {
                        taker.window == news.window && taker.property == news.atom
                    }) && !self.next_piece(&mut takers[at])
                    {
                        takers.swap_remove(at);
                    }
                }
                Event::DestroyNotify(news) => takers.retain(|taker| taker.window != news.window),
                // An error is a program that left while it was answered.
                _ => {}
            }
        }
    }

    /// The kinds of contents `held` is given as.
    fn kinds(&self, held: &Held) -> Vec<Atom> {
        if held.text {
            let atoms = &self.atoms;
            vec![atoms.UTF8, atoms.UTF8_STRING, atoms.PLAIN, atoms.TEXT]
        } else {
            vec![self.atoms.PNG]
        }
    }

    fn hand_over(&self, request: &SelectionRequestEvent, takers: &mut Vec<Taker>) {
        let property = if request.property == NONE {
            request.target
        } else {
            request.property
        };
        let window = request.requestor;
        let held = self.held().clone();
        let kinds = held.as_ref().map(|held| self.kinds(held));
        let kinds = kinds.unwrap_or_default();
        let given = if request.target == self.atoms.TARGETS {
            let mut offered = vec![self.atoms.TARGETS];
            offered.extend(&kinds);
            self.conn
                .change_property32(
                    PropMode::REPLACE,
                    window,
                    property,
                    AtomEnum::ATOM,
                    &offered,
                )
                .is_ok()
        } else if kinds.contains(&request.target)
            && let Some(Held { bytes, .. }) = held
        {
            if bytes.len() <= PIECE {
                self.conn
                    .change_property8(PropMode::REPLACE, window, property, request.target, &bytes)
                    .is_ok()
            } else {
                takers.retain(|taker| {
                    taker.asked.elapsed() < TAKER_LIMIT
                        && !(taker.window == window && taker.property == property)
                });
                takers.len() < MOST_TAKERS && {
                    let events = EventMask::PROPERTY_CHANGE | EventMask::STRUCTURE_NOTIFY;
                    let size = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
                    takers.push(Taker {
                        window,
                        property,
                        kind: request.target,
                        bytes,
                        sent: 0,
                        asked: Instant::now(),
                    });
                    self.conn
                        .change_window_attributes(
                            window,
                            &ChangeWindowAttributesAux::new().event_mask(events),
                        )
                        .is_ok()
                        && self
                            .conn
                            .change_property32(
                                PropMode::REPLACE,
                                window,
                                property,
                                self.atoms.INCR,
                                &[size],
                            )
                            .is_ok()
                }
            }
        } else {
            false
        };
        let _ = self.conn.send_event(
            false,
            window,
            EventMask::NO_EVENT,
            SelectionNotifyEvent {
                response_type: SELECTION_NOTIFY_EVENT,
                sequence: 0,
                time: request.time,
                requestor: window,
                selection: request.selection,
                target: request.target,
                property: if given { property } else { NONE },
            },
        );
        let _ = self.conn.flush();
    }

    /// One more piece, now that the last was taken. The empty one says that was all; `false` after it.
    fn next_piece(&self, taker: &mut Taker) -> bool {
        let end = (taker.sent + PIECE).min(taker.bytes.len());
        let piece = &taker.bytes[taker.sent..end];
        let written = self
            .conn
            .change_property8(
                PropMode::REPLACE,
                taker.window,
                taker.property,
                taker.kind,
                piece,
            )
            .is_ok()
            && self.conn.flush().is_ok();
        let more = written && !piece.is_empty();
        taker.sent = end;
        taker.asked = Instant::now();
        more
    }
}

/// A program taking what we copied in pieces: which window, through which property, how much of it.
struct Taker {
    window: Window,
    property: Atom,
    kind: Atom,
    bytes: Arc<Vec<u8>>,
    sent: usize,
    asked: Instant,
}

/// What we copied, and the thread that hands it over. Dropping it takes it off the clipboard.
pub(crate) struct Holder(Arc<Offer>);

impl Holder {
    pub(crate) fn start() -> Option<Self> {
        let (conn, window) = window()?;
        let atoms = Atoms::new(&conn).ok()?.reply().ok()?;
        let offer = Arc::new(Offer {
            conn,
            window,
            atoms,
            held: Mutex::new(None),
            ended: AtomicBool::new(false),
        });
        let serving = offer.clone();
        thread::Builder::new()
            .name("clipboard-hold".into())
            .spawn(move || serving.serve())
            .ok()?;
        Some(Self(offer))
    }

    /// Put text, or a picture as PNG, on the clipboard. `false` also when the server this was made for is gone.
    pub(crate) fn offer(&self, contents: &[u8], text: bool) -> bool {
        // Held until the clipboard is ours: news of an older one does not take away what is being offered.
        let mut held = self.0.held();
        *held = Some(Held {
            text,
            bytes: Arc::new(contents.to_vec()),
        });
        let offered = self
            .0
            .conn
            .set_selection_owner(self.0.window, self.0.atoms.CLIPBOARD, CURRENT_TIME)
            .is_ok_and(|asked| asked.check().is_ok())
            && self.0.owns();
        if !offered {
            *held = None;
        }
        offered
    }
}

impl Drop for Holder {
    fn drop(&mut self) {
        self.0.ended.store(true, Ordering::Release);
        // The thread sleeps until something is said to its window.
        let news = ClientMessageEvent::new(32, self.0.window, self.0.atoms.CLIPBOARD, [0; 5]);
        let _ = self
            .0
            .conn
            .send_event(false, self.0.window, EventMask::NO_EVENT, news);
        let _ = self.0.conn.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOST: usize = 16 * 1024 * 1024;

    /// Against a real server: `xvfb-run cargo test -p peersus-clipboard-platform -- --ignored on_a_real_display`. Never on the
    /// person's own display: it replaces what is on the clipboard.
    #[test]
    #[ignore = "replaces the clipboard of the display it runs on"]
    fn on_a_real_display_a_picture_of_any_size_is_handed_over_whole_until_something_else_is_copied()
    {
        assert!(read_png(MOST).is_none());
        assert!(read_text(MOST).is_none());
        let first = Holder::start().unwrap();
        for size in [10, PIECE, PIECE * 2, 9 * 1024 * 1024 + 7] {
            let picture = vec![size as u8; size];
            assert!(first.offer(&picture, false));
            assert!(read_text(MOST).is_none(), "a picture is no text");
            thread::scope(|scope| {
                for _ in 0..3 {
                    scope.spawn(|| assert!(read_png(MOST).as_ref() == Some(&picture)));
                }
            });
        }
        for text in ["ținută".to_owned(), "ș".repeat(PIECE)] {
            assert!(first.offer(text.as_bytes(), true));
            assert!(read_text(MOST).as_ref() == Some(&text));
            assert!(read_png(MOST).is_none(), "text is no picture");
        }
        let second = Holder::start().unwrap();
        assert!(second.offer(b"another program", false));
        assert!(read_png(MOST) == Some(b"another program".to_vec()));
        for _ in 0..100 {
            if first.0.held().is_none() {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert!(
            first.0.held().is_none(),
            "a replaced picture is not kept in memory"
        );
        drop(second);
        for _ in 0..100 {
            if read_png(MOST).is_none() {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!("a clipboard that was let go still hands its picture over");
    }
}
