//! The one bridge between every text field and the Android input method.
//!
//! A `NativeActivity` has no editor view, so a soft keyboard can only send key events: no composition, no commit of a whole
//! word, no paste from its clipboard panel, no input type. The activity's `TextInputTarget` is that editor view, and this module
//! is its other half. Nothing here knows a field: what the keyboard is told comes from the focused node's accessibility role
//! (which every field gets from its profile), and what the keyboard does arrives as the same key and preedit events a physical
//! keyboard produces, so every field handles it with its existing editing code.
//!
//! An Android editor tells the input method what it holds, and the keyboard edits by it: its corrections, the capital at the start
//! of a sentence, its cursor keys and selection. The focused field's text, selection and composition are told to the activity as
//! they change ([`editor_observer`]), as an Android text field tells them; a secret field's are never told, and its text never
//! crosses to Java. Where the keyboard sets the selection or takes a finished word back into composition, the field is asked to
//! (`InputEditorRequest`). NOTHING IS LOGGED HERE.
//!
//! NO PANIC CROSSES. Every native entry point runs inside `catch_unwind`.
#![allow(unsafe_code)]

use crate::java::{self, Arg, JClass, JString, NativeEnv, jboolean, jint};
use freya::prelude::*;
use freya_core::integration::{
    AccessibilityFocusStrategy, ImeEventName, KeyboardEventName, PlatformEvent, WindowCommand,
};
use freya_winit::{
    integration::is_ime_role,
    plugins::{FreyaPlugin, PluginEvent, PluginHandle},
    renderer::{RendererMessage, RendererWindowMessage, RendererWindowPayload},
};
use std::{collections::VecDeque, panic::catch_unwind, sync::Mutex};
use winit::window::WindowId;

/// The window that receives what the keyboard does. Java calls in on its own thread, so it reaches the window through the
/// renderer's event loop, which is what the handle sends to.
static TARGET: Mutex<Option<(PluginHandle, WindowId)>> = Mutex::new(None);
/// The focused field while it is an editor, so that a keyboard appearing can scroll it back into view.
static FOCUSED_EDITOR: Mutex<Option<AccessibilityId>> = Mutex::new(None);
/// What the field that last changed holds, and which field it is: told to the keyboard when that field is the focused one, also
/// when it changed before focus reached it.
static LATEST: Mutex<Option<(AccessibilityId, InputEditorState)>> = Mutex::new(None);
/// The edits the keyboard asked of the focused field, with the field that had focus when it asked, taken by it at the next
/// unidentified key. One asked of a field that has since lost focus is dropped, never applied to the next.
static REQUESTS: Mutex<VecDeque<(AccessibilityId, InputEditorRequest)>> =
    Mutex::new(VecDeque::new());

/// What the keyboard is told about the focused field. The numbers are the contract with `TextInputTarget.java`, which alone
/// knows Android's constants for them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
enum Editor {
    None = 0,
    Text = 1,
    Multiline = 2,
    Secret = 3,
    Search = 4,
    Address = 5,
    Email = 6,
    Number = 7,
    Phone = 8,
}

fn editor_for(role: AccessibilityRole) -> Editor {
    match role {
        AccessibilityRole::PasswordInput => Editor::Secret,
        AccessibilityRole::MultilineTextInput | AccessibilityRole::Terminal => Editor::Multiline,
        AccessibilityRole::SearchInput => Editor::Search,
        AccessibilityRole::UrlInput => Editor::Address,
        AccessibilityRole::EmailInput => Editor::Email,
        AccessibilityRole::NumberInput => Editor::Number,
        AccessibilityRole::PhoneNumberInput => Editor::Phone,
        role if is_ime_role(role) => Editor::Text,
        _ => Editor::None,
    }
}

pub struct TextInputPlugin;

impl FreyaPlugin for TextInputPlugin {
    fn plugin_id(&self) -> &'static str {
        "text-input"
    }

    fn on_event(&mut self, event: &mut PluginEvent, handle: PluginHandle) {
        match event {
            PluginEvent::WindowCreated { window, .. }
            | PluginEvent::WindowResumed { window, .. } => {
                if let Ok(mut target) = TARGET.lock() {
                    *target = Some((handle, window.id()));
                }
            }
            PluginEvent::WindowClosed { window, .. } => {
                if let Ok(mut target) = TARGET.lock()
                    && target.as_ref().is_some_and(|(_, id)| *id == window.id())
                {
                    *target = None;
                }
            }
            _ => {}
        }
    }

    fn root_component(&self, root: Element) -> Element {
        TextInputRoot { inner: root }.into_element()
    }
}

#[derive(Clone)]
struct TextInputRoot {
    inner: Element,
}

impl PartialEq for TextInputRoot {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

/// Tell the activity which editor the keyboard needs; `Editor::None` gives the keyboard up. What the focused field holds is told
/// right after, so that the keyboard never keeps another field's text: nothing for a secret field, or one not described yet.
fn tell_keyboard(editor: Editor, show: bool) {
    let told = crate::bridge::call_activity(
        "setTextEditor",
        "(IZ)V",
        &[Arg::Int(editor as i32), Arg::Bool(show)],
    );
    if told.is_err() {
        tracing::warn!(
            operation = "set-text-editor",
            "Android platform operation failed"
        );
    }
    let focused = FOCUSED_EDITOR.lock().ok().and_then(|focused| *focused);
    let latest = LATEST.lock().ok().and_then(|latest| {
        latest
            .as_ref()
            .filter(|(id, _)| Some(*id) == focused && editor != Editor::Secret)
            .map(|(_, state)| state.clone())
    });
    tell_state(latest.as_ref());
}

/// Tell the activity what the focused field holds, in UTF-16 units as Android counts; `None` is an empty field.
fn tell_state(state: Option<&InputEditorState>) {
    let unit = |n: usize| i32::try_from(n).unwrap_or(i32::MAX);
    let (text, (anchor, cursor), composing) = state.map_or(("", (0, 0), None), |state| {
        (state.text.as_str(), state.selection, state.composing)
    });
    let (from, to) = composing.map_or((-1, -1), |(from, to)| (unit(from), unit(to)));
    let told = crate::bridge::call_activity(
        "setTextState",
        "(Ljava/lang/String;IIII)V",
        &[
            Arg::Text(text),
            Arg::Int(unit(anchor)),
            Arg::Int(unit(cursor)),
            Arg::Int(from),
            Arg::Int(to),
        ],
    );
    if told.is_err() {
        tracing::warn!(
            operation = "set-text-state",
            "Android platform operation failed"
        );
    }
}

/// How a field tells what it holds: only the focused field reaches the keyboard. A masked field never calls it, and a field the
/// keyboard is told is secret is not told either way.
pub fn editor_observer() -> InputEditorObserver {
    InputEditorObserver(std::rc::Rc::new(|id, state| {
        let role = Platform::get()
            .current_window()
            .focused_accessibility_node
            .peek()
            .role();
        if editor_for(role) == Editor::Secret {
            return;
        }
        if let Ok(mut latest) = LATEST.lock() {
            *latest = Some((id, state.clone()));
        }
        if FOCUSED_EDITOR.lock().ok().and_then(|focused| *focused) == Some(id) {
            tell_state(Some(state));
        }
    }))
}

/// Where the focused field takes what the keyboard asked of it: only what was asked while it had focus.
pub fn editor_requests() -> InputEditorRequests {
    InputEditorRequests(std::rc::Rc::new(|| {
        let focused = *Platform::get()
            .current_window()
            .focused_accessibility_id
            .peek();
        let mut queue = REQUESTS.lock().ok()?;
        while let Some((asked_of, request)) = queue.pop_front() {
            if asked_of == focused {
                return Some(request);
            }
        }
        None
    }))
}

impl Component for TextInputRoot {
    fn render(&self) -> impl IntoElement {
        // Tell the keyboard what the focused field is, whenever that changes.
        use_side_effect(move || {
            let window = Platform::get().current_window();
            let editor = editor_for(window.focused_accessibility_node.read().role());
            if let Ok(mut focused) = FOCUSED_EDITOR.lock() {
                *focused =
                    (editor != Editor::None).then(|| *window.focused_accessibility_id.peek());
            }
            if let Ok(mut queue) = REQUESTS.lock() {
                // What was asked of the field that had focus is not for this one.
                queue.clear();
            }
            // A field taking the keyboard shows it (Java does, on a change of focus); the same field told again does not.
            tell_keyboard(editor, false);
        });
        self.inner.clone()
    }
}

/// The keyboard changed how much of the window is visible: scroll the focused field back into view. Focusing it again is the
/// toolkit's own way to do that, and changes nothing else when it already has focus.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_TextInputTarget_reveal(
    _env: NativeEnv<'_>,
    _class: JClass<'_>,
) {
    let _ = catch_unwind(|| {
        let Some(focused) = FOCUSED_EDITOR.lock().ok().and_then(|focused| *focused) else {
            return;
        };
        let Ok(target) = TARGET.lock() else { return };
        let Some((handle, window_id)) = target.as_ref() else {
            return;
        };
        handle.send_renderer_message(RendererMessage::Window(RendererWindowMessage {
            window_id: *window_id,
            payload: RendererWindowPayload::Command(WindowCommand::FocusAccessibilityNode(
                AccessibilityFocusStrategy::Node(focused),
            )),
        }));
    });
}

/// What a press on the already focused field does: bring back the keyboard the person closed, as an Android text field does.
/// The activity shows it only if it is hidden, so an open keyboard is never opened a second time.
pub fn pressed_again() -> InputPressedAgain {
    InputPressedAgain(std::rc::Rc::new(|| {
        let window = Platform::get().current_window();
        let editor = editor_for(window.focused_accessibility_node.peek().role());
        if editor != Editor::None {
            tell_keyboard(editor, true);
        }
    }))
}

fn send(events: impl IntoIterator<Item = PlatformEvent>) {
    let Ok(target) = TARGET.lock() else { return };
    let Some((handle, window)) = target.as_ref() else {
        return;
    };
    for event in events {
        handle.send_platform_event(event, *window);
    }
}

fn press(key: Key, modifiers: Modifiers) -> [PlatformEvent; 2] {
    [KeyboardEventName::KeyDown, KeyboardEventName::KeyUp].map(|name| PlatformEvent::Keyboard {
        name,
        key: key.clone(),
        code: Code::Unidentified,
        modifiers,
    })
}

fn preedit(text: String) -> PlatformEvent {
    PlatformEvent::ImePreedit {
        name: ImeEventName::Preedit,
        cursor: None,
        text,
    }
}

/// The keyboard's text in composition (a word being typed); empty ends it.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_TextInputTarget_compose(
    mut env: NativeEnv<'_>,
    _class: JClass<'_>,
    text: JString<'_>,
) {
    let _ = java::native(&mut env, |java| {
        if let Some(text) = java.text(&text) {
            send([preedit(text)]);
        }
    });
}

/// Text the keyboard commits: a typed character, a finished word, a paste from its clipboard panel.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_TextInputTarget_commit(
    mut env: NativeEnv<'_>,
    _class: JClass<'_>,
    text: JString<'_>,
) {
    let _ = java::native(&mut env, |java| {
        if let Some(text) = java.text(&text).filter(|text| !text.is_empty()) {
            let mut events = vec![preedit(String::new())];
            events.extend(press(Key::Character(text), Modifiers::empty()));
            send(events);
        }
    });
}

/// Characters the keyboard removes before and after the cursor.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_TextInputTarget_delete(
    _env: NativeEnv<'_>,
    _class: JClass<'_>,
    before: jint,
    after: jint,
) {
    let _ = catch_unwind(|| {
        let backspaces = (0..before.max(0))
            .flat_map(|_| press(Key::Named(NamedKey::Backspace), Modifiers::empty()));
        let deletes =
            (0..after.max(0)).flat_map(|_| press(Key::Named(NamedKey::Delete), Modifiers::empty()));
        send(backspaces.chain(deletes).collect::<Vec<_>>());
    });
}

/// The keyboard's action key (done, search, go) and its editing menu. The numbers are `TextInputTarget`'s.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_TextInputTarget_action(
    _env: NativeEnv<'_>,
    _class: JClass<'_>,
    action: jint,
) {
    let _ = catch_unwind(|| {
        let shortcut = |letter: &str| press(Key::Character(letter.into()), Modifiers::CONTROL);
        let events = match action {
            0 => press(Key::Named(NamedKey::Enter), Modifiers::empty()),
            1 => shortcut("a"),
            2 => shortcut("c"),
            3 => shortcut("x"),
            4 => shortcut("v"),
            _ => return,
        };
        send(events);
    });
}

/// Queue edits for the focused field and wake it: it takes them at an unidentified key.
fn ask(requests: impl IntoIterator<Item = InputEditorRequest>) {
    let Some(focused) = FOCUSED_EDITOR.lock().ok().and_then(|focused| *focused) else {
        return;
    };
    if let Ok(mut queue) = REQUESTS.lock() {
        queue.extend(requests.into_iter().map(|request| (focused, request)));
    }
    send(press(
        Key::Named(NamedKey::Unidentified),
        Modifiers::empty(),
    ));
}

/// The keyboard put the selection there (`setSelection`): equal ends are a cursor. UTF-16 units, as Android counts.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_TextInputTarget_select(
    _env: NativeEnv<'_>,
    _class: JClass<'_>,
    anchor: jint,
    cursor: jint,
) {
    let _ = catch_unwind(|| {
        let unit = |n: jint| usize::try_from(n).unwrap_or(0);
        ask([InputEditorRequest::Select {
            anchor: unit(anchor),
            cursor: unit(cursor),
        }]);
    });
}

/// The keyboard takes that range of the text back into composition (`setComposingRegion`), to correct a finished word.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_TextInputTarget_composeRegion(
    _env: NativeEnv<'_>,
    _class: JClass<'_>,
    from: jint,
    to: jint,
) {
    let _ = catch_unwind(|| {
        let unit = |n: jint| usize::try_from(n).unwrap_or(0);
        ask([InputEditorRequest::ComposeRegion {
            from: unit(from),
            to: unit(to),
        }]);
    });
}

/// The keyboard finished the word it was composing (`finishComposingText`): the field keeps it as it holds it.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_TextInputTarget_finish(
    _env: NativeEnv<'_>,
    _class: JClass<'_>,
) {
    let _ = catch_unwind(|| ask([InputEditorRequest::FinishComposing]));
}

/// A cursor key of the keyboard (its editing panel, its select mode): the numbers are `TextInputTarget`'s. Shift extends the
/// selection; control goes by word, or to the very start or end.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_TextInputTarget_cursor(
    _env: NativeEnv<'_>,
    _class: JClass<'_>,
    key: jint,
    shift: jboolean,
    control: jboolean,
) {
    let _ = catch_unwind(|| {
        let key = match key {
            0 => NamedKey::ArrowLeft,
            1 => NamedKey::ArrowRight,
            2 => NamedKey::ArrowUp,
            3 => NamedKey::ArrowDown,
            4 => NamedKey::Home,
            5 => NamedKey::End,
            _ => return,
        };
        let mut modifiers = Modifiers::empty();
        modifiers.set(Modifiers::SHIFT, shift);
        modifiers.set(Modifiers::CONTROL, control);
        send(press(Key::Named(key), modifiers));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_editing_role_gets_an_editor_and_nothing_else_does() {
        assert_eq!(editor_for(AccessibilityRole::PasswordInput), Editor::Secret);
        assert_eq!(editor_for(AccessibilityRole::TextInput), Editor::Text);
        assert_eq!(editor_for(AccessibilityRole::DateInput), Editor::Text);
        assert_eq!(editor_for(AccessibilityRole::Button), Editor::None);
        assert_eq!(editor_for(AccessibilityRole::Unknown), Editor::None);
    }
}
