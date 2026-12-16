use std::{
    borrow::Cow,
    cell::{Ref, RefCell},
    hash::{Hash, Hasher},
    rc::Rc,
};

use freya_core::{
    elements::paragraph::{ParagraphCursorExt, ParagraphHolderInner},
    prelude::*,
};
use freya_edit::*;
use torin::{
    gaps::Gaps,
    prelude::{Alignment, Area, Content, CursorPoint, Direction, Point2D, Position, Vector2D},
    size::Size,
};
use tracing::warn;

use crate::{
    button::{Button, ButtonLayoutVariant},
    context_menu::ContextMenu,
    cursor_blink::use_cursor_blink,
    define_theme, get_theme,
    scrollviews::{ScrollConfig, ScrollView, use_scroll_controller},
};

define_theme! {
    for = Input;
    theme_field = theme_layout;

    %[component]
    pub InputLayout {
        %[fields]
        font_size: f32,
        corner_radius: CornerRadius,
        padding: Gaps,
    }
}

define_theme! {
    for = Input;
    theme_field = theme_colors;

    %[component]
    pub InputColors {
        %[fields]
        background: Color,
        focus_background: Color,
        border_fill: Color,
        focus_border_fill: Color,
        /// The touch markers at the cursor and the ends of a selection.
        handle_fill: Color,
        color: Color,
        placeholder_color: Color,
    }
}

#[derive(Clone, PartialEq)]
pub enum InputStyleVariant {
    Normal,
    Filled,
    Flat,
}

#[derive(Clone, PartialEq)]
pub enum InputLayoutVariant {
    Normal,
    Compact,
    Expanded,
}

#[derive(Default, Clone, Copy, PartialEq)]
pub enum InputMode {
    #[default]
    Shown,
    Hidden(char),
}

impl InputMode {
    pub fn new_password() -> Self {
        Self::Hidden('*')
    }
}

/// The accessibility role an input presents, which is also what decides the keyboard a phone shows. A caller that knows what the field is for
/// says so; otherwise the role follows from how the text is shown: a password field when masked, else a text field (multiline if it is).
fn input_role(
    explicit: Option<AccessibilityRole>,
    mode: InputMode,
    multiline: bool,
) -> AccessibilityRole {
    match (explicit, mode) {
        (Some(role), _) => role,
        (None, InputMode::Hidden(_)) => AccessibilityRole::PasswordInput,
        (None, _) if multiline => AccessibilityRole::MultilineTextInput,
        (None, _) => AccessibilityRole::TextInput,
    }
}

#[cfg(test)]
mod role_tests {
    use super::*;

    #[test]
    fn without_an_explicit_role_it_follows_how_the_text_is_shown() {
        assert_eq!(
            input_role(None, InputMode::Shown, false),
            AccessibilityRole::TextInput
        );
        assert_eq!(
            input_role(None, InputMode::Shown, true),
            AccessibilityRole::MultilineTextInput
        );
        assert_eq!(
            input_role(None, InputMode::Hidden('•'), false),
            AccessibilityRole::PasswordInput
        );
    }

    #[test]
    fn an_explicit_role_wins_over_how_the_text_is_shown() {
        assert_eq!(
            input_role(
                Some(AccessibilityRole::SearchInput),
                InputMode::Shown,
                false
            ),
            AccessibilityRole::SearchInput
        );
        assert_eq!(
            input_role(Some(AccessibilityRole::UrlInput), InputMode::Shown, true),
            AccessibilityRole::UrlInput
        );
        // A masked field that is told it is a password stays one, and one that is told something else is not forced back.
        assert_eq!(
            input_role(
                Some(AccessibilityRole::PasswordInput),
                InputMode::Hidden('*'),
                false
            ),
            AccessibilityRole::PasswordInput
        );
    }
}

#[derive(Debug, Default, PartialEq, Clone, Copy)]
pub enum InputStatus {
    /// Default state.
    #[default]
    Idle,
    /// Pointer is hovering the input.
    Hovering,
}

#[derive(Clone)]
pub struct InputValidator {
    valid: Rc<RefCell<bool>>,
    text: Rc<RefCell<String>>,
}

impl InputValidator {
    pub fn new(text: String) -> Self {
        Self {
            valid: Rc::new(RefCell::new(true)),
            text: Rc::new(RefCell::new(text)),
        }
    }
    pub fn text(&'_ self) -> Ref<'_, String> {
        self.text.borrow()
    }
    pub fn set_valid(&self, is_valid: bool) {
        *self.valid.borrow_mut() = is_valid;
    }
    pub fn is_valid(&self) -> bool {
        *self.valid.borrow()
    }
}

#[derive(Clone, PartialEq)]
enum InputValue {
    Value(WritableSetter<String>),
    Editor(UseEditable),
}

/// Small box to write some text.
///
/// ## **Normal**
///
/// ```rust
/// # use freya::prelude::*;
/// fn app() -> impl IntoElement {
///     let value = use_state(String::new);
///     Input::new(value).placeholder("Type here")
/// }
/// ```
/// ## **Filled**
///
/// ```rust
/// # use freya::prelude::*;
/// fn app() -> impl IntoElement {
///     let value = use_state(String::new);
///     Input::new(value).placeholder("Type here").filled()
/// }
/// ```
/// ## **Flat**
///
/// ```rust
/// # use freya::prelude::*;
/// fn app() -> impl IntoElement {
///     let value = use_state(String::new);
///     Input::new(value).placeholder("Type here").flat()
/// }
/// ```
///
/// See the [interactive components demo](https://freyaui.dev/demo).
#[derive(Clone, PartialEq)]
pub struct Input {
    pub(crate) theme_colors: Option<InputColorsThemePartial>,
    pub(crate) theme_layout: Option<InputLayoutThemePartial>,
    value: InputValue,
    placeholder: Option<Cow<'static, str>>,
    on_validate: Option<EventHandler<InputValidator>>,
    on_submit: Option<EventHandler<String>>,
    mode: InputMode,
    auto_focus: bool,
    width: Size,
    height: Size,
    multiline: bool,
    enabled: bool,
    key: DiffKey,
    style_variant: InputStyleVariant,
    layout_variant: InputLayoutVariant,
    text_align: TextAlign,
    a11y_id: Option<AccessibilityId>,
    leading: Option<Element>,
    trailing: Option<Element>,
    on_pre_key_down: Option<Callback<Event<KeyboardEventData>, bool>>,
    role: Option<AccessibilityRole>,
}

impl KeyExt for Input {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

impl Input {
    pub fn new(value: impl Into<WritableSetter<String>>) -> Self {
        Self::with_inner(InputValue::Value(value.into()))
    }

    /// Use an external editor to control text, cursor, selection and history.
    ///
    /// ```rust
    /// # use freya::{prelude::*, text_edit::*};
    /// fn app() -> impl IntoElement {
    ///     let editor = use_editable(String::new, EditableConfig::new);
    ///     Input::new_with_editor(editor)
    /// }
    /// ```
    pub fn new_with_editor(editor: UseEditable) -> Self {
        Self::with_inner(InputValue::Editor(editor))
    }

    fn with_inner(value: InputValue) -> Self {
        Input {
            theme_colors: None,
            theme_layout: None,
            value,
            placeholder: None,
            on_validate: None,
            on_submit: None,
            mode: InputMode::default(),
            auto_focus: false,
            width: Size::px(150.),
            height: Size::default(),
            multiline: false,
            enabled: true,
            key: DiffKey::default(),
            style_variant: InputStyleVariant::Normal,
            layout_variant: InputLayoutVariant::Normal,
            text_align: TextAlign::default(),
            a11y_id: None,
            leading: None,
            trailing: None,
            on_pre_key_down: None,
            role: None,
        }
    }

    pub fn enabled(mut self, enabled: impl Into<bool>) -> Self {
        self.enabled = enabled.into();
        self
    }

    pub fn placeholder(mut self, placeholder: impl Into<Cow<'static, str>>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    pub fn on_validate(mut self, on_validate: impl Into<EventHandler<InputValidator>>) -> Self {
        self.on_validate = Some(on_validate.into());
        self
    }

    pub fn on_submit(mut self, on_submit: impl Into<EventHandler<String>>) -> Self {
        self.on_submit = Some(on_submit.into());
        self
    }

    pub fn mode(mut self, mode: InputMode) -> Self {
        self.mode = mode;
        self
    }

    /// What the field is for, as assistive technology and the keyboard (which is chosen by role) should see it. Without it the role follows
    /// from how the text is shown: a password field when masked, otherwise a text field.
    pub fn role(mut self, role: AccessibilityRole) -> Self {
        self.role = Some(role);
        self
    }

    pub fn auto_focus(mut self, auto_focus: impl Into<bool>) -> Self {
        self.auto_focus = auto_focus.into();
        self
    }

    pub fn width(mut self, width: impl Into<Size>) -> Self {
        self.width = width.into();
        self
    }

    pub fn height(mut self, height: impl Into<Size>) -> Self {
        self.height = height.into();
        self
    }

    /// Allow writing multiple lines, `Enter` inserts a line break instead of submitting.
    /// Combine it with [Self::height] to get a scrollable input of a bounded size.
    pub fn multiline(mut self, multiline: impl Into<bool>) -> Self {
        self.multiline = multiline.into();
        self
    }

    pub fn theme_colors(mut self, theme: InputColorsThemePartial) -> Self {
        self.theme_colors = Some(theme);
        self
    }

    pub fn theme_layout(mut self, theme: InputLayoutThemePartial) -> Self {
        self.theme_layout = Some(theme);
        self
    }

    pub fn text_align(mut self, text_align: impl Into<TextAlign>) -> Self {
        self.text_align = text_align.into();
        self
    }

    pub fn style_variant(mut self, style_variant: impl Into<InputStyleVariant>) -> Self {
        self.style_variant = style_variant.into();
        self
    }

    pub fn layout_variant(mut self, layout_variant: impl Into<InputLayoutVariant>) -> Self {
        self.layout_variant = layout_variant.into();
        self
    }

    /// Shortcut for [Self::style_variant] with [InputStyleVariant::Filled].
    pub fn filled(self) -> Self {
        self.style_variant(InputStyleVariant::Filled)
    }

    /// Shortcut for [Self::style_variant] with [InputStyleVariant::Flat].
    pub fn flat(self) -> Self {
        self.style_variant(InputStyleVariant::Flat)
    }

    /// Shortcut for [Self::layout_variant] with [InputLayoutVariant::Compact].
    pub fn compact(self) -> Self {
        self.layout_variant(InputLayoutVariant::Compact)
    }

    /// Shortcut for [Self::layout_variant] with [InputLayoutVariant::Expanded].
    pub fn expanded(self) -> Self {
        self.layout_variant(InputLayoutVariant::Expanded)
    }

    pub fn a11y_id(mut self, a11y_id: impl Into<AccessibilityId>) -> Self {
        self.a11y_id = Some(a11y_id.into());
        self
    }

    /// Optional element rendered before the text input.
    pub fn leading(mut self, leading: impl Into<Element>) -> Self {
        self.leading = Some(leading.into());
        self
    }

    /// Optional element rendered after the text input.
    pub fn trailing(mut self, trailing: impl Into<Element>) -> Self {
        self.trailing = Some(trailing.into());
        self
    }

    /// Sets a pre-handler called for each key event. Return `true` to let the input process it,
    /// `false` to skip. The callback may call `stop_propagation()` / `prevent_default()` directly.
    pub fn on_pre_key_down(
        mut self,
        on_pre_key_down: impl Into<Callback<Event<KeyboardEventData>, bool>>,
    ) -> Self {
        self.on_pre_key_down = Some(on_pre_key_down.into());
        self
    }
}

impl CornerRadiusExt for Input {
    fn with_corner_radius(self, corner_radius: f32) -> Self {
        self.corner_radius(corner_radius)
    }
}

/// How long a press must be held to open the edit menu, and how far it may drift and still count as held.
const LONG_PRESS: std::time::Duration = std::time::Duration::from_millis(500);
const LONG_PRESS_SLOP: f64 = 10.;

/// How long the marker under the cursor stays after a touch puts the cursor somewhere, as on a touch text field.
const CURSOR_HANDLE_SHOWN: std::time::Duration = std::time::Duration::from_secs(4);
/// The drawn marker and the room around it a finger can take it by.
const HANDLE_SIZE: f32 = 22.;
const HANDLE_TARGET: f32 = 44.;

/// Which marker a finger holds: an end of the selection, or the cursor.
#[derive(Clone, Copy, Debug, PartialEq)]
enum HandleEnd {
    Start,
    End,
    Cursor,
}

/// A marker being dragged: the end of the selection that stays, and where on the marker the finger took it, so the text point
/// follows the finger without jumping under it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct HandleDrag {
    end: HandleEnd,
    fixed: usize,
    grab: (f64, f64),
}

/// Where the cursor at `index` is drawn, in window coordinates: its left edge, and the top and bottom of its line.
fn caret_at(
    holder: &ParagraphHolder,
    area: &Area,
    text: &str,
    index: usize,
    align: TextAlign,
) -> Option<(f32, f32, f32)> {
    let holder = holder.0.borrow();
    let inner = holder.as_ref()?;
    let scale = inner.scale_factor as f32;
    let rect = inner.paragraph.cursor_rect(text, index, align);
    let left = area.min_x() + inner.padding.left() / scale + rect.left / scale;
    let top = area.min_y() + inner.padding.top() / scale;
    Some((left, top + rect.top / scale, top + rect.bottom / scale))
}

/// The text position under a window point.
fn index_at(holder: &ParagraphHolder, area: &Area, point: (f64, f64)) -> Option<usize> {
    let location = holder.visible_location(CursorPoint::new(
        point.0 - f64::from(area.min_x()),
        point.1 - f64::from(area.min_y()),
    ));
    let holder = holder.0.borrow();
    let inner = holder.as_ref()?;
    Some(inner.paragraph.cursor_index_at_point((
        location.x * inner.scale_factor,
        location.y * inner.scale_factor,
    )))
}

/// An edit offered by an input's edit menu. Each is the same edit as its keyboard shortcut, so it obeys the same rules (a masked
/// field never copies or cuts).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputEdit {
    SelectAll,
    Copy,
    Cut,
    Paste,
}

impl InputEdit {
    fn shortcut(self) -> &'static str {
        match self {
            Self::SelectAll => "a",
            Self::Copy => "c",
            Self::Cut => "x",
            Self::Paste => "v",
        }
    }

    fn english(self) -> &'static str {
        match self {
            Self::SelectAll => "Select all",
            Self::Copy => "Copy",
            Self::Cut => "Cut",
            Self::Paste => "Paste",
        }
    }
}

/// The words of the edit menu, provided through the global contexts by an application that translates them. English otherwise.
#[derive(Clone)]
pub struct InputEditLabels(pub std::rc::Rc<dyn Fn(InputEdit) -> String>);

fn edit_label(edit: InputEdit) -> String {
    GlobalContexts::try_get()
        .and_then(|globals| globals.try_get_context::<InputEditLabels>())
        .map_or_else(|| edit.english().to_owned(), |labels| (labels.0)(edit))
}

/// Called when an input that already has focus is pressed again. A platform whose soft keyboard can be dismissed while the field
/// keeps focus provides it through the global contexts, to bring that keyboard back; focus itself does not change, so nothing else
/// would tell it. Absent by default.
#[derive(Clone)]
pub struct InputPressedAgain(pub std::rc::Rc<dyn Fn()>);

fn pressed_again() {
    if let Some(handler) =
        GlobalContexts::try_get().and_then(|globals| globals.try_get_context::<InputPressedAgain>())
    {
        (handler.0)();
    }
}

/// What the focused input holds, for a platform input method that edits text it does not hold itself (Android's): the text with
/// any composition in it, the selection as `(anchor, cursor)`, and the composition's range, all in UTF-16 units. An input whose
/// text is masked is never described. Told through the global contexts whenever it changes, with the input's accessibility id so
/// that a platform can keep to the focused one; absent by default.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputEditorState {
    pub text: String,
    pub selection: (usize, usize),
    pub composing: Option<(usize, usize)>,
}

#[derive(Clone)]
pub struct InputEditorObserver(pub std::rc::Rc<dyn Fn(AccessibilityId, &InputEditorState)>);

/// An edit such an input method asks of the focused input beside its keys, in the units of [`InputEditorState`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputEditorRequest {
    /// Put the selection there; equal ends are a cursor.
    Select { anchor: usize, cursor: usize },
    /// Make that range of the text the composition again, as the method's corrections of a finished word do.
    ComposeRegion { from: usize, to: usize },
    /// Keep the composition as it is, as committed text.
    FinishComposing,
}

/// Where the focused input takes the [`InputEditorRequest`]s waiting for it: the platform queues them and sends the input an
/// unidentified key, at which it takes every one. Absent by default.
#[derive(Clone)]
pub struct InputEditorRequests(pub std::rc::Rc<dyn Fn() -> Option<InputEditorRequest>>);

fn global<T: Clone + 'static>() -> Option<T> {
    GlobalContexts::try_get().and_then(|globals| globals.try_get_context::<T>())
}

/// The state an [`InputEditorObserver`] is told of `editor`.
fn editor_state(editor: &RopeEditor) -> InputEditorState {
    let utf16 = |text: &str| text.encode_utf16().count();
    let (before, composing, after) = editor.preedit_text_segments();
    let cursor = editor.cursor_pos();
    InputEditorState {
        composing: (!composing.is_empty())
            .then(|| (utf16(&before), utf16(&before) + utf16(&composing))),
        text: format!("{before}{composing}{after}"),
        selection: editor.get_selection().unwrap_or((cursor, cursor)),
    }
}

/// Apply one [`InputEditorRequest`]. Returns whether the committed text changed.
fn apply_request(editor: &mut RopeEditor, request: InputEditorRequest) -> bool {
    match request {
        InputEditorRequest::Select { anchor, cursor } => {
            let len = editor.len_utf16_cu();
            let (anchor, cursor) = (anchor.min(len), cursor.min(len));
            if anchor == cursor {
                editor.selection_mut().set_as_cursor();
                editor.move_cursor_to(cursor);
            } else {
                editor.set_selection((anchor, cursor));
            }
            false
        }
        InputEditorRequest::ComposeRegion { from, to } => {
            editor.clear_preedit();
            let len = editor.len_utf16_cu();
            let (from, to) = (from.min(to).min(len), to.max(from).min(len));
            if from == to {
                return false;
            }
            let word = editor
                .rope()
                .slice(editor.utf16_cu_to_char(from)..editor.utf16_cu_to_char(to))
                .to_string();
            editor.remove(from..to);
            editor.selection_mut().set_as_cursor();
            editor.move_cursor_to(from);
            editor.set_preedit(&word);
            true
        }
        // The word stays where it is and the selection where it was: the text is the same, only no longer composed.
        InputEditorRequest::FinishComposing => {
            if !editor.has_preedit() {
                return false;
            }
            let (before, word, _) = editor.preedit_text_segments();
            let cursor = editor.cursor_pos();
            let selection = editor.get_selection();
            editor.clear_preedit();
            editor.insert(&word, before.encode_utf16().count());
            match selection {
                Some(range) => editor.set_selection(range),
                None => {
                    editor.selection_mut().set_as_cursor();
                    editor.move_cursor_to(cursor);
                }
            }
            true
        }
    }
}

impl Component for Input {
    fn render(&self) -> impl IntoElement {
        let a11y_id = use_hook(|| self.a11y_id.unwrap_or_else(AccessibilityId::new_unique));
        let focus = use_focus(a11y_id);
        let holder = use_state(ParagraphHolder::default);
        let mut area = use_state(Area::default);
        let mut viewport_area = use_state(Area::default);
        let mut scroll_controller = use_scroll_controller(ScrollConfig::default);
        let mut status = use_state(InputStatus::default);
        let is_masked = matches!(self.mode, InputMode::Hidden(_));
        let (mut editable, value) = match &self.value {
            InputValue::Value(value) => (
                use_editable(
                    || value.read().to_string(),
                    || {
                        EditableConfig::new()
                            .with_allow_write_clipboard(!is_masked)
                            .with_select_all_on_double_click(is_masked)
                    },
                ),
                Some(value.clone()),
            ),
            InputValue::Editor(editor) => (*editor, None),
        };
        let mut is_dragging = use_state(|| false);
        // A touch shows the markers a touch text field has: at the ends of a selection, and for a while under the cursor it put.
        let mut field_area = use_state(Area::default);
        let mut touched = use_state(|| cfg!(target_os = "android"));
        let mut handle_drag = use_state(|| None::<HandleDrag>);
        let mut cursor_handle: State<Option<TaskHandle>> = use_state(|| None);
        let mut hide_cursor_handle = move || {
            if let Some(task) = cursor_handle.write().take() {
                task.cancel();
            }
        };
        let mut show_cursor_handle = move || {
            hide_cursor_handle();
            let task = spawn(async move {
                timer(CURSOR_HANDLE_SHOWN).await;
                cursor_handle.set(None);
            });
            cursor_handle.set(Some(task));
        };

        let theme_colors = match self.style_variant {
            InputStyleVariant::Normal => {
                get_theme!(&self.theme_colors, InputColorsThemePreference, "input")
            }
            InputStyleVariant::Filled => get_theme!(
                &self.theme_colors,
                InputColorsThemePreference,
                "filled_input"
            ),
            InputStyleVariant::Flat => {
                get_theme!(&self.theme_colors, InputColorsThemePreference, "flat_input")
            }
        };
        let theme_layout = match self.layout_variant {
            InputLayoutVariant::Normal => get_theme!(
                &self.theme_layout,
                InputLayoutThemePreference,
                "input_layout"
            ),
            InputLayoutVariant::Compact => get_theme!(
                &self.theme_layout,
                InputLayoutThemePreference,
                "compact_input_layout"
            ),
            InputLayoutVariant::Expanded => get_theme!(
                &self.theme_layout,
                InputLayoutThemePreference,
                "expanded_input_layout"
            ),
        };

        let enabled = use_reactive(&self.enabled);
        let focused = enabled() && focus().is_focused();
        let (mut movement_timeout, cursor_color) = use_cursor_blink(focused, theme_colors.color);

        let on_validate = self.on_validate.clone();
        let on_submit = self.on_submit.clone();

        if let Some(value) = &value
            && *value.read() != editable.editor().read().committed_text()
        {
            let mut editor = editable.editor_mut().write();
            editor.clear_preedit();
            editor.set(&value.read());
            editor.editor_history_mut().clear();
            editor.clear_selection();
        } else if !a11y_id.is_focused() && editable.editor().peek().has_preedit() {
            editable.editor_mut().write().clear_preedit();
        }

        let display_placeholder = editable.editor().read().committed_text().is_empty()
            && self.placeholder.is_some()
            && !editable.editor().read().has_preedit();
        let mode = self.mode;
        let text_align = self.text_align;
        let padding = theme_layout.padding;
        let multiline = self.multiline;
        let mut follow_cursor = move || {
            if !a11y_id.is_focused() || display_placeholder {
                return;
            }

            let holder = holder.peek();
            let holder = holder.0.borrow();
            let Some(ParagraphHolderInner {
                paragraph,
                scale_factor,
                ..
            }) = holder.as_ref()
            else {
                warn!("Paragraph should be build by now.");
                return;
            };

            let viewport = viewport_area();
            if viewport.width() == 0. {
                return;
            }

            // Text as currently displayed
            let editor = editable.editor().peek();
            let text = match mode {
                InputMode::Hidden(character) => {
                    character.to_string().repeat(editor.rope().len_chars())
                }
                InputMode::Shown => editor.rope().to_string(),
            };

            let cursor_rect = paragraph.cursor_rect(&text, editor.cursor_pos(), text_align);
            let cursor_location =
                Point2D::new(cursor_rect.left, cursor_rect.top) / (*scale_factor as f32);
            let visible_cursor_location =
                cursor_location + Vector2D::new(padding.left(), padding.top());
            // Visible window start
            let visible_start_x = viewport.min_x() - area.peek().min_x();

            // Minimally reveal the cursor
            if visible_cursor_location.x < visible_start_x {
                scroll_controller.scroll_to_x(cursor_location.x.into());
            } else if visible_cursor_location.x > visible_start_x + viewport.width() {
                scroll_controller.scroll_to_x(
                    (visible_cursor_location.x + padding.right() - viewport.width()).into(),
                );
            }

            if multiline {
                let cursor_bottom = cursor_rect.bottom / (*scale_factor as f32) + padding.bottom();
                let visible_start_y = viewport.min_y() - area.peek().min_y();

                if visible_cursor_location.y < visible_start_y {
                    scroll_controller.scroll_to_y(cursor_location.y.into());
                } else if cursor_bottom > visible_start_y + viewport.height() {
                    scroll_controller.scroll_to_y((cursor_bottom - viewport.height()).into());
                }
            }
        };

        let on_ime_preedit = move |e: Event<ImePreeditEventData>| {
            let data = e.data();
            let mut editor = editable.editor_mut().write();
            if data.text.is_empty() {
                editor.clear_preedit();
            } else {
                let previous_cursor = editor.cursor_pos();
                let text_unchanged = editor
                    .preedit_text()
                    .is_some_and(|text| text == data.text.as_str());
                editor.set_preedit(&data.text);

                if let Some((_, end)) = data.cursor
                    && let Some(suffix) = data.text.get(end..)
                {
                    let cursor = editor.cursor_pos() - suffix.encode_utf16().count();
                    editor.move_cursor_to(cursor);
                }

                if text_unchanged && editor.cursor_pos() != previous_cursor {
                    drop(editor);
                    follow_cursor();
                }
            }
            movement_timeout.reset();
        };

        let on_pre_key_down = self.on_pre_key_down.clone().unwrap_or_else(|| {
            Callback::new(move |e: Event<KeyboardEventData>| match &e.key {
                Key::Named(NamedKey::Enter) if !multiline => true,
                Key::Named(NamedKey::Escape) | Key::Named(NamedKey::Shift) => true,
                Key::Named(NamedKey::Tab) => false,
                _ => {
                    e.stop_propagation();
                    e.prevent_default();
                    true
                }
            })
        });
        let mut request_value = value.clone();
        let process_edit = EventHandler::new_current(move |(key, modifiers): (Key, Modifiers)| {
            movement_timeout.reset();
            let previous_history_version = editable.editor().peek().editor_history().version;
            let mut value = value.clone();
            let on_validate = on_validate.clone();
            editable.process_event_and_then(
                EditableEvent::KeyDown {
                    key: &key,
                    modifiers,
                    editor_line: Some(EditorLine::SingleParagraph),
                    holder: Some(&holder.read()),
                },
                move || {
                    let text = editable.editor().read().committed_text();

                    let apply_change = match &on_validate {
                        Some(on_validate) => {
                            let mut editor = editable.editor_mut().write();
                            let validator = InputValidator::new(text.clone());
                            on_validate.call(validator.clone());
                            if !validator.is_valid() {
                                if let Some(selection) = editor.undo() {
                                    *editor.selection_mut() = selection;
                                }
                                editor.editor_history_mut().clear_redos();
                            }
                            validator.is_valid()
                        }
                        None => true,
                    };

                    if apply_change && let Some(value) = &mut value {
                        value.set(text);
                    }
                    if editable.editor().peek().editor_history().version == previous_history_version
                    {
                        follow_cursor();
                    }
                },
            );
        });

        let keyboard_edit = process_edit.clone();
        let on_key_down = move |e: Event<KeyboardEventData>| {
            hide_cursor_handle();
            let key = e.key.clone();
            let modifiers = e.modifiers;

            // The platform's input method asks for edits beside its keys: it queues them and sends an unidentified key.
            if matches!(key, Key::Named(NamedKey::Unidentified))
                && let Some(requests) = global::<InputEditorRequests>()
            {
                e.stop_propagation();
                let mut committed_changed = false;
                while let Some(request) = (requests.0)() {
                    committed_changed |= apply_request(&mut editable.editor_mut().write(), request);
                }
                if committed_changed && let Some(value) = &mut request_value {
                    value.set(editable.editor().peek().committed_text());
                }
                return;
            }

            if !on_pre_key_down.call(e) {
                return;
            }

            match &key {
                // On submit
                Key::Named(NamedKey::Enter) if !multiline => {
                    if let Some(on_submit) = &on_submit {
                        let text = editable.editor().peek().committed_text();
                        on_submit.call(text);
                    }
                }
                // On unfocus
                Key::Named(NamedKey::Escape) => {
                    a11y_id.request_unfocus();
                }
                // On change
                _ => {
                    keyboard_edit.call((key, modifiers));
                }
            }
        };

        let on_key_up = move |e: Event<KeyboardEventData>| {
            e.stop_propagation();
            editable.process_event(EditableEvent::KeyUp { key: &e.key });
        };

        // Only a stationary press that is still held opens the edit toolbar.
        let mut menu_open = use_state(|| false);
        let mut menu_ready = use_state(|| false);
        let mut long_press: State<Option<((f64, f64), TaskHandle)>> = use_state(|| None);
        let mut cancel_long_press = move || {
            if let Some((_, task)) = long_press.write().take() {
                task.cancel();
            }
        };
        let mut start_long_press = move |location| {
            cancel_long_press();
            // A scroll container can take the pointer moves, so also check whether the field itself moved.
            let began_at = area.peek().min_y();
            let task = spawn(async move {
                timer(LONG_PRESS).await;
                let moved = f64::from((area.peek().min_y() - began_at).abs()) > LONG_PRESS_SLOP;
                if long_press.write().take().is_some() && !moved {
                    ContextMenu::close();
                    menu_ready.set(false);
                    menu_open.set(true);
                    a11y_id.request_focus();
                    // A touch held on text selects the word under it (all of a masked text, whose words are not shown).
                    if *touched.peek()
                        && !display_placeholder
                        && let Some(index) = index_at(&holder.peek(), &area.peek(), location)
                    {
                        hide_cursor_handle();
                        let mut editor = editable.editor_mut().write();
                        let position = editor.measure_selection(index, EditorLine::SingleParagraph).pos();
                        let (start, end) = if is_masked {
                            (0, editor.len_utf16_cu())
                        } else {
                            editor.find_word_boundaries(position)
                        };
                        if start != end {
                            editor.set_selection((start, end));
                        }
                    }
                }
            });
            long_press.set(Some((location, task)));
        };

        let mut focus_input = move |location| {
            ContextMenu::close();
            let already_focused = a11y_id.is_focused();
            if cfg!(target_os = "android") && already_focused {
                pressed_again();
            }
            if !cfg!(target_os = "android") || already_focused {
                is_dragging.set_if_modified(true);
            }
            movement_timeout.reset();

            if !display_placeholder {
                editable.process_event(EditableEvent::Down {
                    location,
                    editor_line: EditorLine::SingleParagraph,
                    holder: &holder.read(),
                });
            }
            a11y_id.request_focus();
            if *touched.peek() {
                let selected = editable.editor().peek().get_selection().is_some_and(|(a, b)| a != b);
                if selected {
                    // A double tap selected a word: its toolbar shows, as after a hold.
                    hide_cursor_handle();
                    menu_ready.set(false);
                    menu_open.set(true);
                } else {
                    show_cursor_handle();
                }
            }
        };

        let mut on_input_focus_press = move |e: Event<PointerEventData>| {
            e.stop_propagation();
            e.prevent_default();
            let text_area = area.read().to_f64();
            let global_location = e.global_location().clamp(text_area.min(), text_area.max());
            focus_input((global_location - text_area.min()).to_point());
        };

        let on_focus_press = move |e: Event<FocusPressEventData>| {
            // The text takes the press before the field does, so whether it is a finger is known here.
            let touch = matches!(e.data(), FocusPressEventData::Touch(_));
            touched.set_if_modified(cfg!(target_os = "android") || touch);
            if touch && !cfg!(target_os = "android") {
                let location = e.global_location();
                start_long_press((location.x, location.y));
            }
            if cfg!(target_os = "android") {
                cancel_long_press();
                if menu_open() && !menu_ready() {
                    menu_ready.set(true);
                    return;
                }
            }
            e.stop_propagation();
            e.prevent_default();
            focus_input(e.element_location());
        };

        let on_global_pointer_move = move |e: Event<PointerEventData>| {
            if let Some(drag) = *handle_drag.peek() {
                let at = e.global_location();
                let point = (at.x - drag.grab.0, at.y - drag.grab.1);
                if let Some(index) = index_at(&holder.peek(), &area.peek(), point) {
                    let mut editor = editable.editor_mut().write();
                    let position = editor.measure_selection(index, EditorLine::SingleParagraph).pos();
                    match drag.end {
                        HandleEnd::Cursor => {
                            if editor.get_selection().is_some() || editor.cursor_pos() != position {
                                editor.selection_mut().set_as_cursor();
                                editor.move_cursor_to(position);
                            }
                        }
                        // The ends never meet: a selection dragged onto its other end stays one character wide.
                        HandleEnd::Start | HandleEnd::End => {
                            if position != drag.fixed && editor.get_selection() != Some((drag.fixed, position)) {
                                editor.set_selection((drag.fixed, position));
                            }
                        }
                    }
                }
                follow_cursor();
                return;
            }
            if long_press.peek().as_ref().is_some_and(|((x, y), _)| {
                let at = e.global_location();
                (at.x - x).hypot(at.y - y) > LONG_PRESS_SLOP
            }) {
                cancel_long_press();
            }
            if a11y_id.is_focused() && *is_dragging.read() {
                let text_area = area.read().to_f64();
                let location = (e.global_location() - text_area.min()).to_point();
                editable.process_event(EditableEvent::Move {
                    location,
                    editor_line: EditorLine::SingleParagraph,
                    holder: &holder.read(),
                });
                follow_cursor();
            }
        };

        let on_pointer_enter = move |_| {
            *status.write() = InputStatus::Hovering;
        };

        let on_pointer_leave = move |_| {
            if status() == InputStatus::Hovering {
                *status.write() = InputStatus::default();
            }
        };

        let on_global_pointer_up = move |_: Event<PointerEventData>| {
            cancel_long_press();
            if let Some(drag) = handle_drag.write().take() {
                // A marker let go: the selection keeps its toolbar, the cursor its marker for a while.
                if drag.end == HandleEnd::Cursor {
                    show_cursor_handle();
                } else {
                    menu_ready.set(true);
                    menu_open.set(true);
                }
                return;
            }
            if menu_open() {
                if menu_ready() {
                    // A later lift (on an entry, whose press already ran, or anywhere else) closes the toolbar.
                    menu_open.set(false);
                } else {
                    // The lift that ends the hold which opened it keeps it open.
                    menu_ready.set(true);
                }
                is_dragging.set_if_modified(false);
                return;
            }
            match *status.read() {
                InputStatus::Idle if a11y_id.is_focused() => {
                    editable.process_event(EditableEvent::Release);
                }
                InputStatus::Hovering => {
                    editable.process_event(EditableEvent::Release);
                }
                _ => {}
            };

            if a11y_id.is_focused() {
                if *is_dragging.read() {
                    // The input is focused and dragging, but it just clicked so we assume the dragging can stop
                    is_dragging.set(false);
                } else {
                    // The input is focused but not dragging, so the click means it was clicked outside, therefore we can unfocus this input
                    a11y_id.request_unfocus();
                }
            }
        };

        let on_pointer_press = move |e: Event<PointerEventData>| {
            // Released on the field itself: not a hold. Global and element releases may be delivered in either order.
            cancel_long_press();
            e.stop_propagation();
            e.prevent_default();
            match *status.read() {
                InputStatus::Idle if a11y_id.is_focused() => {
                    editable.process_event(EditableEvent::Release);
                }
                InputStatus::Hovering => {
                    editable.process_event(EditableEvent::Release);
                }
                _ => {}
            };

            if a11y_id.is_focused() {
                is_dragging.set_if_modified(false);
            }
        };

        let on_paragraph_sized = move |e: Event<SizedEventData>| {
            let viewport = viewport_area();
            if viewport.width() > 0. {
                scroll_controller.apply_layout(e.area.size.to_f64(), viewport.size.to_f64());
            }

            let text_size_changed = area.peek().size != e.area.size;
            area.set_if_modified(e.area);
            if text_size_changed {
                follow_cursor();
            }
        };

        let (background, cursor_index, text_selection) = if focused {
            (
                theme_colors.focus_background,
                Some(editable.editor().read().cursor_pos()),
                editable
                    .editor()
                    .read()
                    .get_visible_selection(EditorLine::SingleParagraph),
            )
        } else {
            (theme_colors.background, None, None)
        };

        // A platform input method that does not hold the text is told what the focused input holds, once for each change. Never of a
        // masked input.
        let told = use_hook(|| Rc::new(RefCell::new(None::<InputEditorState>)));
        if focused
            && !is_masked
            && let Some(observer) = global::<InputEditorObserver>()
        {
            let state = editor_state(&editable.editor().read());
            if told.borrow().as_ref() != Some(&state) {
                (observer.0)(a11y_id, &state);
                *told.borrow_mut() = Some(state);
            }
        } else {
            told.borrow_mut().take();
        }

        let border = if focused {
            Border::new()
                .fill(theme_colors.focus_border_fill)
                .width(2.)
                .alignment(BorderAlignment::Inner)
        } else {
            Border::new()
                .fill(theme_colors.border_fill.mul_if(!self.enabled, 0.85))
                .width(1.)
                .alignment(BorderAlignment::Inner)
        };

        let color = if display_placeholder {
            theme_colors.placeholder_color
        } else {
            theme_colors.color
        };

        let value = editable.editor().read().committed_text();
        let a11y_text: Cow<str> = match (self.mode, &self.placeholder) {
            (_, Some(ph)) if display_placeholder => Cow::Borrowed(ph.as_ref()),
            (InputMode::Hidden(ch), _) => Cow::Owned(ch.to_string().repeat(value.len())),
            (InputMode::Shown, _) => Cow::Borrowed(value.as_ref()),
        };

        let a11_role = input_role(self.role, self.mode, self.multiline);

        // The touch markers, placed against the field: none while there is no text to point at or a word is being composed.
        let mut handles = Vec::new();
        if focused && touched() && !display_placeholder && !editable.editor().read().has_preedit() {
            let editor = editable.editor().read();
            let shown = match self.mode {
                InputMode::Hidden(character) => character.to_string().repeat(editor.rope().len_chars()),
                InputMode::Shown => editor.rope().to_string(),
            };
            let selection = text_selection.filter(|(a, b)| a != b).map(|(a, b)| (a.min(b), a.max(b)));
            let dragged = handle_drag().map(|drag| drag.end);
            let wanted: Vec<(HandleEnd, usize, usize)> = match selection {
                Some((start, end)) => vec![(HandleEnd::Start, start, end), (HandleEnd::End, end, start)],
                None if cursor_handle.read().is_some() || dragged == Some(HandleEnd::Cursor) => {
                    let cursor = editor.cursor_pos();
                    vec![(HandleEnd::Cursor, cursor, cursor)]
                }
                None => Vec::new(),
            };
            let field = *field_area.read();
            let viewport = viewport_area();
            for (end, index, fixed) in wanted {
                let Some((x, top, bottom)) = caret_at(&holder.read(), &area.read(), &shown, index, self.text_align) else {
                    continue;
                };
                // Scrolled out of the visible text: no marker for it.
                if x < viewport.min_x() - 1. || x > viewport.max_x() + 1. {
                    continue;
                }
                let middle = (top + bottom) / 2.;
                let (left, inner_left, radius) = match end {
                    HandleEnd::Start => (x - HANDLE_TARGET, HANDLE_TARGET - HANDLE_SIZE, CornerRadius::new(11., 0., 11., 11.)),
                    HandleEnd::End => (x, 0., CornerRadius::new(0., 11., 11., 11.)),
                    HandleEnd::Cursor => (x - HANDLE_TARGET / 2., (HANDLE_TARGET - 16.) / 2., CornerRadius::new(0., 8., 8., 8.)),
                };
                let mark = match end {
                    HandleEnd::Cursor => rect()
                        .width(Size::px(16.))
                        .height(Size::px(16.))
                        .margin(Gaps::new(3.5, 0., 0., inner_left))
                        .corner_radius(radius)
                        .rotate(45.)
                        .background(theme_colors.handle_fill),
                    _ => rect()
                        .width(Size::px(HANDLE_SIZE))
                        .height(Size::px(HANDLE_SIZE))
                        .margin(Gaps::new(0., 0., 0., inner_left))
                        .corner_radius(radius)
                        .background(theme_colors.handle_fill),
                };
                handles.push(
                    rect()
                        .layer(Layer::Overlay)
                        .position(Position::new_absolute().left(left - field.min_x()).top(bottom - field.min_y()))
                        .width(Size::px(HANDLE_TARGET))
                        .height(Size::px(HANDLE_TARGET))
                        .on_pointer_down(move |e: Event<PointerEventData>| {
                            e.stop_propagation();
                            e.prevent_default();
                            cancel_long_press();
                            let at = e.global_location();
                            handle_drag.set(Some(HandleDrag {
                                end,
                                fixed,
                                grab: (at.x - f64::from(x), at.y - f64::from(middle)),
                            }));
                            menu_open.set(false);
                        })
                        .child(mark)
                        .into_element(),
                );
            }
        }

        rect()
            .font_size(theme_layout.font_size)
            .a11y_id(a11y_id)
            .a11y_enabled(self.enabled)
            .a11y_focusable(self.enabled)
            .a11y_auto_focus(self.auto_focus)
            .a11y_alt(a11y_text)
            .a11y_role(a11_role)
            .maybe(self.enabled, |el| {
                el.on_key_up(on_key_up)
                    .on_key_down(on_key_down)
                    .on_pointer_down(move |e: Event<PointerEventData>| match e.data() {
                        PointerEventData::Mouse(mouse)
                            if mouse.button == Some(MouseButton::Right) =>
                        {
                            e.stop_propagation();
                            cancel_long_press();
                            ContextMenu::close();
                            menu_ready.set(false);
                            menu_open.set(true);
                            a11y_id.request_focus();
                        }
                        PointerEventData::Mouse(mouse)
                            if mouse.button != Some(MouseButton::Left) => {}
                        _ => {
                            touched.set_if_modified(
                                cfg!(target_os = "android")
                                    || matches!(e.data(), PointerEventData::Touch(_)),
                            );
                            let location = e.global_location();
                            start_long_press((location.x, location.y));
                            if !cfg!(target_os = "android") {
                                on_input_focus_press(e);
                            }
                        }
                    })
                    .on_ime_preedit(on_ime_preedit)
                    .on_pointer_press(on_pointer_press)
                    .on_global_pointer_up(on_global_pointer_up)
                    .on_global_pointer_move(on_global_pointer_move)
            })
            .on_pointer_enter(on_pointer_enter)
            .on_pointer_leave(on_pointer_leave)
            .cursor(if self.enabled {
                CursorIcon::Text
            } else {
                CursorIcon::NotAllowed
            })
            .width(self.width.clone())
            .height(self.height.clone())
            .on_sized(move |e: Event<SizedEventData>| field_area.set_if_modified(e.area))
            .background(background.mul_if(!self.enabled, 0.85))
            .border(border)
            .corner_radius(theme_layout.corner_radius)
            .content(Content::Flex)
            .direction(Direction::Horizontal)
            .cross_align(Alignment::center())
            .maybe_child(
                self.leading
                    .clone()
                    .map(|leading| rect().padding(Gaps::new(0., 0., 0., 8.)).child(leading)),
            )
            .child(
                ScrollView::new_controlled(scroll_controller)
                    .width(Size::flex(1.))
                    .height(if self.multiline && !matches!(self.height, Size::Inner) {
                        Size::fill()
                    } else {
                        Size::Inner
                    })
                    .direction(if self.multiline {
                        Direction::Vertical
                    } else {
                        Direction::Horizontal
                    })
                    .show_scrollbar(self.multiline)
                    .on_sized(move |e: Event<SizedEventData>| viewport_area.set_if_modified(e.area))
                    .child(
                        paragraph()
                            .holder(holder.read().clone())
                            .on_sized(on_paragraph_sized)
                            .min_width(Size::percent(100.))
                            .maybe(self.multiline, |el| el.max_width(Size::percent(100.)))
                            .maybe(self.enabled, |el| el.on_focus_press(on_focus_press))
                            .padding(theme_layout.padding)
                            .cursor_index(cursor_index)
                            .cursor_color(cursor_color)
                            .color(color)
                            .text_align(self.text_align)
                            .maybe(!self.multiline, |el| el.max_lines(1))
                            .highlights(text_selection.map(|h| vec![h]))
                            .maybe(display_placeholder, |el| {
                                el.span(self.placeholder.as_ref().unwrap().to_string())
                            })
                            .maybe(!display_placeholder, |el| {
                                let editor = editable.editor().read();
                                if editor.has_preedit() {
                                    let (b, p, a) = editor.preedit_text_segments();
                                    let (b, p, a) = match self.mode {
                                        InputMode::Hidden(ch) => {
                                            let ch = ch.to_string();
                                            (
                                                ch.repeat(b.chars().count()),
                                                ch.repeat(p.chars().count()),
                                                ch.repeat(a.chars().count()),
                                            )
                                        }
                                        InputMode::Shown => (b, p, a),
                                    };
                                    el.span(b)
                                        .span(
                                            Span::new(p).text_decoration(TextDecoration::Underline),
                                        )
                                        .span(a)
                                } else {
                                    let text = match self.mode {
                                        InputMode::Hidden(ch) => {
                                            ch.to_string().repeat(editor.rope().len_chars())
                                        }
                                        InputMode::Shown => editor.rope().to_string(),
                                    };
                                    el.span(text)
                                }
                            }),
                    ),
            )
            .maybe_child(
                self.trailing
                    .clone()
                    .map(|trailing| rect().padding(Gaps::new(0., 8., 0., 0.)).child(trailing)),
            )
            .children(handles)
            .maybe_child((menu_open() && handle_drag().is_none()).then(|| {
                // A compact row anchored to the field, as a touch text field's selection toolbar: above it when there is room
                // in the window, otherwise below it. Positioned relative to the field, so scrolling and sheets keep it attached.
                const TOOLBAR_HEIGHT: f32 = 48.;
                const GAP: f32 = 6.;
                let field = area.read();
                let top = if field.min_y() > TOOLBAR_HEIGHT + GAP {
                    -(TOOLBAR_HEIGHT + GAP)
                } else {
                    field.height() + GAP
                };
                let edits: &[InputEdit] = if is_masked {
                    &[InputEdit::Paste, InputEdit::SelectAll]
                } else {
                    // A touch text field's order.
                    &[
                        InputEdit::Cut,
                        InputEdit::Copy,
                        InputEdit::Paste,
                        InputEdit::SelectAll,
                    ]
                };
                let mut toolbar = rect()
                    .horizontal()
                    .cross_align(Alignment::center())
                    .width(Size::Inner)
                    .height(Size::px(TOOLBAR_HEIGHT))
                    .padding(Gaps::new(4., 4., 4., 4.))
                    .spacing(2.)
                    .corner_radius(12.)
                    .background(theme_colors.focus_background)
                    // Lifted off whatever it covers, as a menu is, whatever the field's border.
                    .shadow(Shadow::new().y(6.).blur(18.).color((0, 0, 0, 0.35)))
                    .border(
                        Border::new()
                            .fill(theme_colors.border_fill)
                            .width(1.)
                            .alignment(BorderAlignment::Inner),
                    );
                for &edit in edits {
                    let apply = process_edit.clone();
                    toolbar = toolbar.child(
                        Button::new()
                            .flat()
                            .layout_variant(ButtonLayoutVariant::Compact)
                            .child(
                                label()
                                    .text(edit_label(edit))
                                    .color(theme_colors.color)
                                    .max_lines(1),
                            )
                            .on_press(move |_| {
                                menu_open.set(false);
                                apply.call((
                                    Key::Character(edit.shortcut().into()),
                                    Modifiers::ctrl_or_meta(),
                                ));
                                a11y_id.request_focus();
                            }),
                    );
                }
                // As wide as the window allows, so no label is cut, and centred over the field within it.
                let window_width = Platform::get().current_window().root_size.peek().width;
                let layer_width = (window_width - 16.).max(field.width().min(window_width));
                let shift = (field.min_x() + field.width() / 2. - layer_width / 2.)
                    .clamp(8_f32.min(field.min_x()), (window_width - 8. - layer_width).max(0.))
                    - field.min_x();
                rect()
                    .layer(Layer::Overlay)
                    .position(Position::new_absolute().left(shift).top(top))
                    // A definite width for the positioned layer: labels are bounded by their box, and a content-sized box with no sized
                    // ancestor would leave them none. The toolbar itself still takes only the room its buttons need.
                    .width(Size::px(layer_width))
                    .cross_align(Alignment::center())
                    .child(toolbar)
            }))
    }

    fn render_key(&self) -> DiffKey {
        let key = self.key.clone().or(self.default_key());
        let mut hasher = std::hash::DefaultHasher::new();
        key.hash(&mut hasher);
        std::mem::discriminant(&self.value).hash(&mut hasher);
        match key {
            DiffKey::DefaultU64(_) => DiffKey::DefaultU64(hasher.finish()),
            _ => DiffKey::U64(hasher.finish()),
        }
    }
}
