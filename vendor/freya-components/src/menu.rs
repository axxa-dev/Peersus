use freya_core::prelude::*;
use torin::{
    content::Content,
    gaps::Gaps,
    prelude::{
        Alignment,
        Area,
        Position,
        Size2D,
    },
    size::Size,
};

use crate::{
    define_theme,
    get_theme,
    icons::{
        IconThemePartialExt,
        arrow::ArrowIcon,
    },
};

define_theme! {
    for = MenuContainer; theme_field = theme;
    for = Menu; theme_field = theme;
    for = SubMenu; theme_field = theme;

    %[component]
    pub MenuContainer {
        %[fields]
        background: Color,
        padding: Gaps,
        shadow: Color,
        border_fill: Color,
        corner_radius: CornerRadius,
    }
}

define_theme! {
    for = MenuItem; theme_field = theme;
    for = MenuButton; theme_field = theme;

    %[component]
    pub MenuItem {
        %[fields]
        font_size: f32,
        background: Color,
        hover_background: Color,
        select_background: Color,
        border_fill: Color,
        focus_border_fill: Color,
        corner_radius: CornerRadius,
        color: Color,
        select_color: Color,
        padding: Gaps,
    }
}

/// Floating menu container.
///
/// # Example
///
/// ```rust
/// # use freya::prelude::*;
/// fn app() -> impl IntoElement {
///     let mut show_menu = use_state(|| false);
///
///     rect()
///         .child(
///             Button::new()
///                 .on_press(move |_| show_menu.toggle())
///                 .child("Open Menu"),
///         )
///         .maybe_child(show_menu().then(|| {
///             Menu::new()
///                 .on_close(move |_| show_menu.set(false))
///                 .child(MenuButton::new().child("Open"))
///                 .child(MenuButton::new().child("Save"))
///                 .child(
///                     SubMenu::new()
///                         .label("Export")
///                         .child(MenuButton::new().child("PDF")),
///                 )
///         }))
/// }
/// ```
///
/// See the [interactive components demo](https://freyaui.dev/demo).
#[derive(Default, Clone, PartialEq)]
pub struct Menu {
    pub(crate) theme: Option<MenuContainerThemePartial>,
    children: Vec<Element>,
    on_close: Option<EventHandler<()>>,
    on_escape: Option<EventHandler<()>>,
    key: DiffKey,
}

impl ChildrenExt for Menu {
    fn children_mut(&mut self) -> &mut Vec<Element> {
        &mut self.children
    }
}

impl KeyExt for Menu {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

impl Menu {
    pub fn new() -> Self {
        Self::default()
    }

    /// Called when Escape closes the menu, falls back to [`Menu::on_close`].
    pub fn on_escape(mut self, f: impl Into<EventHandler<()>>) -> Self {
        self.on_escape = Some(f.into());
        self
    }

    pub fn on_close<F>(mut self, f: F) -> Self
    where
        F: Into<EventHandler<()>>,
    {
        self.on_close = Some(f.into());
        self
    }

    pub fn theme(mut self, theme: MenuContainerThemePartial) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl ComponentOwned for Menu {
    fn render(self) -> impl IntoElement {
        let navigation = use_provide_context(|| MenuNavigation {
            open_submenus: State::create(Vec::new()),
            opener: None,
        });

        let on_close = self.on_close.clone();
        let on_escape = self.on_escape.or_else(|| on_close.clone());

        let on_global_key_down = move |event: Event<KeyboardEventData>| {
            if event.key == Key::Named(NamedKey::Escape)
                && !navigation.close_deepest()
                && let Some(on_escape) = &on_escape
            {
                on_escape.call(());
            }
        };

        rect()
            .on_press(move |ev: Event<PressEventData>| {
                ev.stop_propagation();
            })
            .map(self.on_close, |el, on_close| {
                el.on_pointer_press_outside(move |_: Event<PointerEventData>| on_close.call(()))
            })
            .on_global_key_down(on_global_key_down)
            .child(
                MenuContainer::new()
                    .auto_focus(true)
                    .on_close(on_close)
                    .map(self.theme, |el, theme| el.theme(theme))
                    .children(self.children),
            )
    }

    fn render_key(&self) -> DiffKey {
        self.key.clone().or(self.default_key())
    }
}

/// Container for menu items with proper spacing and layout.
///
/// # Example
///
/// ```rust
/// # use freya::prelude::*;
/// fn app() -> impl IntoElement {
///     MenuContainer::new()
///         .child(MenuItem::new().child("Item 1"))
///         .child(MenuItem::new().child("Item 2"))
/// }
/// ```
#[derive(Clone, PartialEq)]
pub struct MenuContainer {
    pub(crate) theme: Option<MenuContainerThemePartial>,
    on_close: Option<EventHandler<()>>,
    children: Vec<Element>,
    a11y_id: Option<AccessibilityId>,
    auto_focus: bool,
    layer: Layer,
    key: DiffKey,
}

impl Default for MenuContainer {
    fn default() -> Self {
        Self {
            theme: None,
            on_close: None,
            children: Vec::new(),
            a11y_id: None,
            auto_focus: false,
            layer: Layer::Overlay,
            key: DiffKey::None,
        }
    }
}

impl LayerExt for MenuContainer {
    fn layer_mut(&mut self) -> &mut Layer {
        &mut self.layer
    }
}

impl KeyExt for MenuContainer {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

impl ChildrenExt for MenuContainer {
    fn children_mut(&mut self) -> &mut Vec<Element> {
        &mut self.children
    }
}

impl MenuContainer {
    pub fn new() -> Self {
        Self::default()
    }

    fn a11y_id(mut self, a11y_id: AccessibilityId) -> Self {
        self.a11y_id = Some(a11y_id);
        self
    }

    fn auto_focus(mut self, auto_focus: bool) -> Self {
        self.auto_focus = auto_focus;
        self
    }

    fn on_close(mut self, on_close: Option<EventHandler<()>>) -> Self {
        self.on_close = on_close;
        self
    }

    pub fn theme(mut self, theme: MenuContainerThemePartial) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl ComponentOwned for MenuContainer {
    fn render(self) -> impl IntoElement {
        let default_a11y_id = use_a11y();
        let a11y_id = self.a11y_id.unwrap_or(default_a11y_id);
        let theme = get_theme!(self.theme, MenuContainerThemePreference, "menu_container");
        let mut measured = use_state(|| None::<(Area, Size2D)>);
        let navigation = use_try_consume::<MenuNavigation>();
        let standalone = navigation.is_none();

        use_provide_context(|| MenuGroup {
            group_id: a11y_id,
            on_close: self.on_close,
        });

        let on_key_down = move |event: Event<KeyboardEventData>| {
            if event.key == Key::Named(NamedKey::ArrowLeft)
                && event.modifiers.is_empty()
                && navigation.is_some_and(MenuNavigation::close_current)
            {
                event.stop_propagation();
            }
        };

        let floating = matches!(self.layer, Layer::Overlay | Layer::OverlayLevel(_));
        let auto_focus = self.auto_focus;
        let (offset_x, offset_y, opacity) = match measured() {
            _ if !floating => (0.0, 0.0, 1.0),
            None => (0.0, 0.0, 0.0),
            Some((area, root_size)) => (
                overflow_offset(area.origin.x, area.size.width, root_size.width),
                overflow_offset(area.origin.y, area.size.height, root_size.height),
                1.0,
            ),
        };

        rect()
            .layer(self.layer)
            .content(Content::fit())
            .opacity(opacity)
            .offset_x(offset_x)
            .offset_y(offset_y)
            .maybe(floating, |el| {
                el.on_sized(move |e: Event<SizedEventData>| {
                    if measured.peek().is_none() {
                        let root_size = *Platform::get().current_window().root_size.peek();
                        measured.set(Some((e.area, root_size)));
                        if auto_focus {
                            MenuGroup::focus_first(a11y_id);
                        }
                    }
                })
            })
            .child(
                rect()
                    .a11y_id(a11y_id)
                    .a11y_focusable(standalone)
                    .maybe(standalone, |el| el.a11y_member_of(a11y_id))
                    .a11y_role(AccessibilityRole::Menu)
                    .on_key_down(on_key_down)
                    .shadow(Shadow::new().y(6.).blur(18.).color(theme.shadow))
                    .background(theme.background)
                    .corner_radius(theme.corner_radius)
                    .padding(theme.padding)
                    .border(Border::new().width(1.).fill(theme.border_fill))
                    .content(Content::fit())
                    .children(self.children),
            )
    }

    fn render_key(&self) -> DiffKey {
        self.key.clone().or(self.default_key())
    }
}

#[derive(Clone)]
pub struct MenuGroup {
    pub group_id: AccessibilityId,
    pub on_close: Option<EventHandler<()>>,
}

impl MenuGroup {
    fn focus_first(group_id: AccessibilityId) {
        Platform::get()
            .current_window()
            .send(WindowCommand::FocusAccessibilityNode(
                AccessibilityFocusStrategy::FirstInGroup(group_id),
            ));
    }
}

/// A clickable menu item with hover and focus states.
///
/// This is the base component used by MenuButton and SubMenu.
///
/// # Example
///
/// ```rust
/// # use freya::prelude::*;
/// fn app() -> impl IntoElement {
///     MenuItem::new()
///         .on_press(|_| println!("Clicked!"))
///         .child("Open File")
/// }
/// ```
#[derive(Clone, PartialEq)]
pub struct MenuItem {
    pub(crate) theme: Option<MenuItemThemePartial>,
    children: Vec<Element>,
    on_press: Option<EventHandler<Event<PressEventData>>>,
    on_pointer_enter: Option<EventHandler<Event<PointerEventData>>>,
    selected: bool,
    submenu: bool,
    a11y_id: Option<AccessibilityId>,
    key: DiffKey,
}

impl Default for MenuItem {
    fn default() -> Self {
        Self {
            theme: None,
            children: Vec::new(),
            on_press: None,
            on_pointer_enter: None,
            selected: false,
            submenu: false,
            a11y_id: None,
            key: DiffKey::None,
        }
    }
}

impl KeyExt for MenuItem {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

impl MenuItem {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn on_press<F>(mut self, f: F) -> Self
    where
        F: Into<EventHandler<Event<PressEventData>>>,
    {
        self.on_press = Some(f.into());
        self
    }

    pub fn on_pointer_enter<F>(mut self, f: F) -> Self
    where
        F: Into<EventHandler<Event<PointerEventData>>>,
    {
        self.on_pointer_enter = Some(f.into());
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    fn a11y_id(mut self, a11y_id: AccessibilityId) -> Self {
        self.a11y_id = Some(a11y_id);
        self
    }

    pub fn submenu(mut self, submenu: bool) -> Self {
        self.submenu = submenu;
        self
    }

    /// Get the theme override for this component.
    pub fn get_theme(&self) -> Option<&MenuItemThemePartial> {
        self.theme.as_ref()
    }

    /// Set a theme override for this component.
    pub fn theme(mut self, theme: MenuItemThemePartial) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl ChildrenExt for MenuItem {
    fn children_mut(&mut self) -> &mut Vec<Element> {
        &mut self.children
    }
}

impl ComponentContent for MenuItem {
    type Content = Rect;

    fn render_content(&self) -> Self::Content {
        let theme = get_theme!(&self.theme, MenuItemThemePreference, "menu_item");
        let mut hovering = use_state(|| false);
        let default_a11y_id = use_a11y();
        let a11y_id = self.a11y_id.unwrap_or(default_a11y_id);
        let focus = use_focus(a11y_id);
        let MenuGroup { group_id, on_close } = use_consume::<MenuGroup>();

        let background = if self.selected {
            theme.select_background
        } else if hovering() {
            theme.hover_background
        } else {
            theme.background
        };

        let color = if self.selected {
            theme.select_color
        } else {
            theme.color
        };

        let border = if focus() == Focus::Keyboard {
            Border::new()
                .fill(theme.focus_border_fill)
                .width(2.)
                .alignment(BorderAlignment::Inner)
        } else {
            Border::new()
                .fill(theme.border_fill)
                .width(1.)
                .alignment(BorderAlignment::Inner)
        };

        let pointer_enter_handler = self.on_pointer_enter.clone();
        let on_pointer_enter = move |e: Event<PointerEventData>| {
            hovering.set(true);
            if let Some(on_pointer_enter) = &pointer_enter_handler {
                on_pointer_enter.call(e);
            }
        };

        let on_pointer_leave = move |_| {
            hovering.set(false);
        };

        let press_handler = self.on_press.clone();
        let submenu = self.submenu;
        let on_press = move |event: Event<PressEventData>| {
            let pointer_press = matches!(
                event.data(),
                PressEventData::Mouse(_) | PressEventData::Touch(_)
            );
            if !pointer_press {
                event.stop_propagation();
            }
            let default_allowed = event.get_prevent_default();
            if let Some(on_press) = &press_handler {
                on_press.call(event);
            }
            if *default_allowed.borrow() {
                a11y_id.request_focus();
                if pointer_press
                    && !submenu
                    && let Some(on_close) = &on_close
                {
                    on_close.call(());
                }
            }
        };

        let on_key_down = {
            let press_handler = self.on_press.clone();
            move |event: Event<KeyboardEventData>| {
                if event.key == Key::Named(NamedKey::ArrowRight)
                    && event.modifiers.is_empty()
                    && a11y_id.is_focused()
                    && let Some(on_press) = &press_handler
                {
                    event.stop_propagation();
                    on_press.call(event.map(PressEventData::Keyboard));
                }
            }
        };

        rect()
            .font_size(theme.font_size)
            .a11y_role(AccessibilityRole::MenuItem)
            .a11y_id(a11y_id)
            .a11y_focusable(true)
            .a11y_member_of(group_id)
            .min_width(Size::px(120.))
            .width(Size::fill_minimum())
            .content(Content::fit())
            .padding(theme.padding)
            .corner_radius(theme.corner_radius)
            .background(background)
            .border(border)
            .color(color)
            .text_align(TextAlign::Start)
            .main_align(Alignment::Center)
            .overflow(Overflow::Clip)
            .on_pointer_enter(on_pointer_enter)
            .on_pointer_leave(on_pointer_leave)
            .on_press(on_press)
            .maybe(self.submenu, |el| {
                el.on_key_down(EventHandler::new(on_key_down).stacked())
                    .child(
                        rect()
                            .position(Position::new_absolute().right(0.).top(0.))
                            .height(Size::fill())
                            .main_align(Alignment::Center)
                            .child(ArrowIcon::new().rotate(270.).fill(color.with_a(180))),
                    )
            })
            .children(self.children.clone())
    }
}

impl ComponentOwned for MenuItem {
    fn render(self) -> impl IntoElement {
        self.render_content()
    }

    fn render_key(&self) -> DiffKey {
        self.key.clone().or(self.default_key())
    }
}

/// Like a button, but for Menus.
///
/// # Example
///
/// ```rust
/// # use freya::prelude::*;
/// fn app() -> impl IntoElement {
///     MenuButton::new()
///         .on_press(|_| println!("Clicked!"))
///         .child("Item")
/// }
/// ```
#[derive(Default, Clone, PartialEq)]
pub struct MenuButton {
    pub(crate) theme: Option<MenuItemThemePartial>,
    children: Vec<Element>,
    on_press: Option<EventHandler<Event<PressEventData>>>,
    key: DiffKey,
}

impl ChildrenExt for MenuButton {
    fn children_mut(&mut self) -> &mut Vec<Element> {
        &mut self.children
    }
}

impl KeyExt for MenuButton {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

impl MenuButton {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn on_press(mut self, on_press: impl Into<EventHandler<Event<PressEventData>>>) -> Self {
        self.on_press = Some(on_press.into());
        self
    }

    /// Set a theme override for the inner [`MenuItem`].
    pub fn theme(mut self, theme: MenuItemThemePartial) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl ComponentOwned for MenuButton {
    fn render(self) -> impl IntoElement {
        let navigation = use_consume::<MenuNavigation>();

        let on_pointer_enter = move |_| navigation.close_children();

        MenuItem::new()
            .map(self.theme, |el, theme| el.theme(theme))
            .on_pointer_enter(on_pointer_enter)
            .map(self.on_press, |el, on_press| el.on_press(on_press))
            .children(self.children)
    }

    fn render_key(&self) -> DiffKey {
        self.key.clone().or(self.default_key())
    }
}

/// Create sub menus inside a Menu.
///
/// # Example
///
/// ```rust
/// # use freya::prelude::*;
/// fn app() -> impl IntoElement {
///     SubMenu::new()
///         .label("Export")
///         .child(MenuButton::new().child("PDF"))
/// }
/// ```
#[derive(Default, Clone, PartialEq)]
pub struct SubMenu {
    pub(crate) theme: Option<MenuContainerThemePartial>,
    label: Option<Element>,
    items: Vec<Element>,
    key: DiffKey,
}

impl KeyExt for SubMenu {
    fn key_mut(&mut self) -> &mut DiffKey {
        &mut self.key
    }
}

impl SubMenu {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn label(mut self, label: impl IntoElement) -> Self {
        self.label = Some(label.into_element());
        self
    }

    /// Set a theme override for the inner [`MenuContainer`].
    pub fn theme(mut self, theme: MenuContainerThemePartial) -> Self {
        self.theme = Some(theme);
        self
    }
}

impl ChildrenExt for SubMenu {
    fn children_mut(&mut self) -> &mut Vec<Element> {
        &mut self.items
    }
}

impl ComponentOwned for SubMenu {
    fn render(self) -> impl IntoElement {
        let navigation = use_consume::<MenuNavigation>();
        let opener_id = use_a11y();
        let group_id = use_a11y();
        let mut focus_on_open = use_state(|| false);
        let MenuGroup { on_close, .. } = use_consume::<MenuGroup>();
        use_provide_context(|| navigation.for_submenu(opener_id));

        let on_pointer_enter = move |_| {
            focus_on_open.set_if_modified(false);
            navigation.open_submenu(opener_id);
        };

        let on_press = move |event: Event<PressEventData>| {
            let focus_submenu = matches!(
                event.data(),
                PressEventData::Keyboard(_) | PressEventData::Accessibility(_)
            );
            let was_open = navigation.open_submenu(opener_id);
            focus_on_open.set_if_modified(focus_submenu && !was_open);
            if focus_submenu {
                event.prevent_default();
                if was_open {
                    MenuGroup::focus_first(group_id);
                }
            }
        };

        let show_submenu = navigation.is_open(opener_id);

        MenuItem::new()
            .a11y_id(opener_id)
            .submenu(true)
            .on_pointer_enter(on_pointer_enter)
            .on_press(on_press)
            .child(
                rect()
                    .margin(Gaps::new(0., 22., 0., 0.))
                    .maybe_child(self.label),
            )
            .maybe_child(show_submenu.then(|| {
                rect()
                    .position(Position::new_absolute().top(-8.).right(-10.))
                    .width(Size::px(0.))
                    .height(Size::px(0.))
                    .child(
                        rect().width(Size::window_percent(100.)).child(
                            MenuContainer::new()
                                .a11y_id(group_id)
                                .auto_focus(focus_on_open())
                                .on_close(on_close)
                                .map(self.theme, |el, theme| el.theme(theme))
                                .children(self.items),
                        ),
                    )
            }))
    }

    fn render_key(&self) -> DiffKey {
        self.key.clone().or(self.default_key())
    }
}

/// Returns a negative offset to shift an element back within the window boundary,
/// or `0.0` if it already fits.
fn overflow_offset(origin: f32, size: f32, window: f32) -> f32 {
    let overflow = origin + size - window;
    if overflow > 0.0 {
        -overflow.min(origin)
    } else {
        0.0
    }
}

#[derive(Clone, Copy)]
struct MenuNavigation {
    open_submenus: State<Vec<AccessibilityId>>,
    opener: Option<AccessibilityId>,
}

impl MenuNavigation {
    fn for_submenu(self, opener: AccessibilityId) -> Self {
        Self {
            opener: Some(opener),
            ..self
        }
    }

    fn is_open(self, opener: AccessibilityId) -> bool {
        self.open_submenus.read().contains(&opener)
    }

    fn open_submenu(self, opener: AccessibilityId) -> bool {
        self.set_child(Some(opener))
    }

    fn close_children(self) {
        self.set_child(None);
    }

    fn set_child(mut self, child: Option<AccessibilityId>) -> bool {
        let path = self.open_submenus.peek();
        let child_index = match self.opener {
            None => 0,
            Some(opener) => {
                let Some(index) = path.iter().position(|id| *id == opener) else {
                    return false;
                };
                index + 1
            }
        };
        let was_open = child.is_some() && path.get(child_index).copied() == child;
        if &path[child_index..] != child.as_slice() {
            drop(path);
            let mut path = self.open_submenus.write();
            path.truncate(child_index);
            path.extend(child);
        }
        was_open
    }

    fn close_current(mut self) -> bool {
        let Some(opener) = self.opener else {
            return false;
        };
        let index = self
            .open_submenus
            .peek()
            .iter()
            .position(|id| *id == opener);
        let Some(index) = index else {
            return false;
        };

        self.open_submenus.write().truncate(index);
        opener.request_focus();
        true
    }

    fn close_deepest(mut self) -> bool {
        let Some(opener) = self.open_submenus.peek().last().copied() else {
            return false;
        };

        self.open_submenus.write().pop();
        opener.request_focus();
        true
    }
}
