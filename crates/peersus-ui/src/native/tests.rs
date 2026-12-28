//! The window on the engine's own host with no display behind it: what is on the screen and what a press does.
#[cfg(not(target_os = "android"))]
mod e2e;

use super::{Action, App};
use crate::{
    Page,
    view::{
        View,
        tests::{peer, snapshot_with},
    },
};
use xen::{Headless, Role, Value, WindowCommand};

pub(super) fn window(peers: &[(&str, bool)]) -> Headless<App> {
    let peers = peers
        .iter()
        .map(|(name, online)| peer(name, *online))
        .collect();
    let mut host = Headless::new(
        App::showing(View::of(&snapshot_with(peers, Vec::new()))),
        1200,
        780,
    );
    host.frame();
    host
}

/// A separate language/revision so these templates cannot replace another test's catalogue.
pub(super) fn translated() -> peersus_core::model::LanguageState {
    use peersus_core::model::{HeldLanguage, LanguageFile, LanguageState};
    let text = r#"msgid ""
msgstr ""
"Content-Type: text/plain; charset=UTF-8\n"
"Language: ro-MD\n"
"X-Language-Name: Română\n"

msgid "This extension is missing permission {permission}."
msgstr "Lipsește permisiunea {permission}."

msgid "ENDS IN {time}"
msgstr "{time} rămase"

msgid "Received"
msgstr "Primit"
"#;
    let language = crate::i18n::Language::parse("ro-MD").unwrap();
    let languages = LanguageState {
        shown: language,
        shown_file: Some(HeldLanguage {
            file: LanguageFile {
                language,
                name: "Română".into(),
                translated: 3,
                bytes: text.len() as u64,
                machine: false,
            },
            release: None,
        }),
        ..Default::default()
    };
    assert_eq!(crate::i18n::take_text(&languages, text).language, language);
    languages
}

/// Lets what moves come to rest before pixels are read: a page that has just opened is dimmed while it enters, and a
/// test that reads a colour means the colour that stays.
pub(super) fn rest(host: &mut Headless<App>) {
    host.advance(std::time::Duration::from_millis(600));
    host.frame();
}

pub(super) fn rgb(host: &mut Headless<App>, size: (u32, u32), x: f32, y: f32) -> [u8; 3] {
    let pixel = super::contributed::tests::pixel(host, size, x, y);
    [(pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8]
}

#[track_caller]
pub(super) fn bar(host: &Headless<App>, content: Action) -> (xen::Rect, f32, f32) {
    host.scene()
        .described()
        .iter()
        .find_map(|region| {
            let target @ Action::Scrollbar(_) = region.target? else {
                return None;
            };
            let Value::Number { value, max, .. } = region.value else {
                return None;
            };
            (!region.blocked && target.content() == content).then_some((region.bounds, value, max))
        })
        .unwrap_or_else(|| panic!("no active scrollbar for {content:?}"))
}

/// A hidden Xen bar still has a stable focus and hover lane. Check thumb ink, not just the hit.
pub(super) fn thumb(host: &Headless<App>, lane: xen::Rect) -> Option<xen::Rect> {
    host.scene().primitives.iter().find_map(|p| {
        let xen::Primitive::Quad { rect, opacity, .. } = p else {
            return None;
        };
        let (width, length, span) = if lane.w < lane.h {
            (rect.w, rect.h, lane.h)
        } else {
            (rect.h, rect.w, lane.w)
        };
        (*opacity > 0.
            && (width == 5. || width == 8.)
            && length < span - 6.
            && lane.contains(rect.x + rect.w / 2., rect.y + rect.h / 2.))
        .then_some(*rect)
    })
}

/// Find the actual casters so tests can sample outside them, including when a parent clips.
pub(super) fn casters(host: &Headless<App>, blur: f32) -> Vec<xen::Rect> {
    host.scene()
        .primitives
        .iter()
        .filter_map(|p| match p {
            // A line along an inside edge is a shadow too, to the engine: it stands on nothing.
            xen::Primitive::Shadow { rect, shadow, .. } if shadow.blur == blur && !shadow.inset => {
                Some(*rect)
            }
            _ => None,
        })
        .collect()
}

#[track_caller]
pub(super) fn darker(near: [u8; 3], far: [u8; 3]) {
    assert!(
        near.iter().zip(far).all(|(&a, b)| b.saturating_sub(a) > 5),
        "no cast shadow: near {near:?}, far {far:?}"
    );
}

/// Writes what the host shows to `$PEERSUS_XEN_SHOTS/<name>.png` when that folder is named: how a person looks at a screen
/// a test drew. Nothing is compared with it.
pub(super) fn shot(host: &mut Headless<App>, name: &str) {
    shot_at(host, name, (1200, 780));
}

/// [`shot`] for a host of another size: `size` is the width and height the host was made or resized with.
pub(super) fn shot_at(host: &mut Headless<App>, name: &str, (width, height): (u32, u32)) {
    let Some(folder) = std::env::var_os("PEERSUS_XEN_SHOTS") else {
        return;
    };
    let pixels: Vec<u8> = host
        .pixels()
        .iter()
        .flat_map(|pixel| [(pixel >> 16) as u8, (pixel >> 8) as u8, *pixel as u8, 255])
        .collect();
    image::save_buffer(
        std::path::Path::new(&folder).join(format!("{name}.png")),
        &pixels,
        width,
        height,
        image::ExtendedColorType::Rgba8,
    )
    .expect("the folder named for the pictures can be written to");
}

/// The name each described region of that role has, in the order they were drawn.
pub(super) fn named(host: &Headless<App>, role: Role) -> Vec<String> {
    let scene = host.scene();
    scene
        .described()
        .iter()
        .filter(|region| region.role == role)
        .map(|region| scene.name(region).into_owned())
        .collect()
}

#[test]
fn the_bar_offers_the_four_places_and_a_press_opens_the_one_pressed() {
    let mut host = window(&[]);
    assert_eq!(
        named(&host, Role::Tab),
        ["SEND", "RECEIVE", "PEERS", "TRANSFERS"]
    );
    let open = |host: &Headless<App>| {
        host.scene()
            .described()
            .iter()
            .filter(|region| region.value == Value::Selected(true))
            .map(|region| region.target)
            .collect::<Vec<_>>()
    };
    assert_eq!(open(&host), [Some(Action::Open(Page::Send))]);
    shot(&mut host, "send");
    assert!(host.click_on(Role::Tab, "PEERS"));
    host.frame();
    assert_eq!(open(&host), [Some(Action::Open(Page::Peers))]);
}

#[test]
fn the_devices_page_names_every_paired_device_and_says_how_each_stands() {
    let mut host = window(&[("Atlas", true), ("Birou", false)]);
    assert!(host.click_on(Role::Tab, "PEERS"));
    host.frame();
    shot(&mut host, "peers");
    let scene = host.scene();
    let words: Vec<&str> = scene
        .primitives
        .iter()
        .filter_map(|primitive| match primitive {
            xen::Primitive::Text { range, .. } => scene.text.get(range.clone()),
            _ => None,
        })
        .collect();
    for expected in ["Atlas", "ONLINE", "Birou", "OFFLINE"] {
        assert!(
            words.contains(&expected),
            "{expected} is not on the page: {words:?}"
        );
    }
}

#[test]
fn the_windows_own_buttons_ask_the_host_for_what_they_say() {
    let mut host = window(&[]);
    let scene = host.scene();
    let dots: Vec<String> = scene
        .described()
        .iter()
        .filter(|region| {
            region.role == Role::Button && matches!(region.target, Some(Action::Window(_)))
        })
        .map(|region| scene.name(region).into_owned())
        .collect();
    assert_eq!(dots, ["Minimise window", "Maximise window", "Close window"]);
    assert!(host.click_on(Role::Button, "Close window"));
    assert_eq!(
        xen::Render::take_window_command(host.app_mut()),
        Some(WindowCommand::Close)
    );
    // Asked once: the host is not told to close again on the next frame.
    assert_eq!(xen::Render::take_window_command(host.app_mut()), None);
}

#[test]
fn a_devices_buttons_ask_the_owner_about_that_device() {
    use peersus_core::model::Command;
    let mut host = window(&[("Atlas", true), ("Birou", false)]);
    assert!(host.click_on(Role::Tab, "PEERS"));
    host.frame();
    let targets = |name: &str| {
        let scene = host.scene();
        scene
            .described()
            .iter()
            .filter(|region| region.role == Role::Button && scene.name(region) == name)
            .filter_map(|region| region.target)
            .collect::<Vec<_>>()
    };
    let forget = targets("Forget");
    let test = targets("Test connection");
    let app = host.app_mut();
    let ids: Vec<String> = app
        .view
        .iter()
        .flat_map(|view| &view.devices)
        .map(|device| device.id.clone())
        .collect();
    // The device that a press names follows its identity, not the row it occupied.
    app.view.as_mut().unwrap().devices.swap(0, 1);
    assert!(
        matches!(&app.commands_of(forget[1])[..], [Command::ForgetPeer { peer }] if peer.0 == ids[1])
    );
    assert!(matches!(
        &app.commands_of(test[0])[..],
        [Command::ClearLinkTest { peer: cleared }, Command::TestLink { peer }] if cleared.0 == ids[0] && peer.0 == ids[0]
    ));
    let close = Action::CloseTest(super::identity(&ids[0]));
    assert!(
        matches!(&app.commands_of(close)[..], [Command::ClearLinkTest { peer }] if peer.0 == ids[0])
    );
    app.view.as_mut().unwrap().devices.remove(1);
    for action in [forget[0], test[0], close] {
        assert!(app.commands_of(action).is_empty());
    }
    let devices = &mut app.view.as_mut().unwrap().devices;
    devices.push(devices[0].clone());
    assert!(app.commands_of(forget[1]).is_empty());
}

#[test]
fn a_press_on_forget_cannot_move_to_the_device_replacing_that_row() {
    let mut snapshot = snapshot_with(vec![peer("First", true), peer("Other", true)], vec![]);
    snapshot.settings.nearby_send = false;
    let (mut host, owner) = super::peers::tests::local(snapshot, Page::Peers, Default::default());
    let pressed = Some(Action::Forget(super::identity("id-First")));
    let first = host
        .scene()
        .described()
        .iter()
        .find(|region| region.target == pressed)
        .unwrap()
        .bounds;
    let (x, y) = (first.x + first.w / 2., first.y + first.h / 2.);
    let finger = xen::Pointer::Touch(1);
    host.press(finger, x, y);
    // The owner forgets the first device while the finger is down: the other one takes its place.
    owner.change(|next| {
        next.peers.remove(0);
    });
    let forgets = |host: &Headless<App>| {
        let scene = host.scene();
        let mut found = scene
            .described()
            .iter()
            .filter(|r| scene.name(r) == "Forget");
        found
            .next()
            .map(|region| region.bounds)
            .filter(|_| found.next().is_none())
    };
    super::peers::tests::await_screen(&mut host, |host| forgets(host).is_some());
    assert_eq!(forgets(&host), Some(first));
    host.release(finger, x, y);
    host.frame();
    assert!(host.click_on(Role::Button, "Test connection"));
    assert!(
        matches!(owner.next(), peersus_core::model::Command::TestLink {peer} if peer.0 == "id-Other")
    );
}

#[test]
fn a_guest_escape_can_reach_the_practice_link_without_a_session() {
    use super::contributed::tests as guest;
    use peersus_api::elements::Event;
    use peersus_core::model::Command;
    let tree = guest::node(serde_json::json!({"k":"box","id":"root","observe":["back"]}));
    let mut snapshot = guest::snapshot(tree.clone());
    snapshot.settings.nearby_send = false;
    let (owner, inbox) = super::peers::tests::local(snapshot, Page::Send, Default::default());
    let mut host = guest::host(tree, guest::DESKTOP);
    // The local link becomes available after composition, before the next key.
    host.app_mut().local = owner.app().link().cloned();
    host.key(xen::Keystroke::new(xen::KeyValue::Named(
        xen::NamedKey::Escape,
    )));
    assert!(
        matches!(inbox.next(), Command::PageEvent { event: Event::Back { id }, .. } if id == "root")
    );
}

#[test]
fn a_long_list_of_devices_scrolls_to_its_last_one() {
    let names: Vec<String> = (0..24).map(|index| format!("Device {index:02}")).collect();
    let peers: Vec<(&str, bool)> = names.iter().map(|name| (name.as_str(), true)).collect();
    let mut host = window(&peers);
    assert!(host.click_on(Role::Tab, "PEERS"));
    host.frame();
    let shown = |host: &Headless<App>, name: &str| {
        let scene = host.scene();
        scene.primitives.iter().any(|primitive| match primitive {
            xen::Primitive::Text { range, y, .. } => {
                scene.text.get(range.clone()) == Some(name) && (72.0..780.).contains(y)
            }
            _ => false,
        })
    };
    assert!(shown(&host, "Device 00") && !shown(&host, "Device 23"));
    assert!(xen::Render::event(
        host.app_mut(),
        Action::PageScroll,
        xen::Event::Scroll(xen::Scroll::End)
    ));
    host.frame();
    shot(&mut host, "peers-end");
    assert!(shown(&host, "Device 23") && !shown(&host, "Device 00"));
}

/// A reading in which one running extension shows a page of its own: words, a button, and a canvas that takes the room left.
fn with_a_canvas_page() -> (View, peersus_core::plugins::PluginId) {
    use peersus_api::{
        contributions::{Page as Declared, Placement, Surface},
        elements::{Length, Node, Style, Tone},
        manifest::{Execution, Manifest},
    };
    use peersus_core::model::{PageView, PluginInfo, PluginStatus, Standing};
    let plugin = peersus_core::plugins::PluginId::new("canvas-fixture").unwrap();
    let mut manifest = Manifest::new(Execution::Process);
    manifest.contributions.pages = vec![Declared {
        id: "map".into(),
        label: "Map".into(),
        placement: Placement::Primary,
        icon: None,
        source: None,
        surface: Some(Surface::Elements),
        needs_device: false,
        capability: None,
        platforms: vec![],
    }];
    let mut snapshot = snapshot_with(Vec::new(), Vec::new());
    snapshot.plugins.push(PluginInfo {
        started_in_ms: None,
        id: plugin.clone(),
        manifest,
        standing: Standing::Ready,
        status: PluginStatus::Running,
        grantable: Default::default(),
        program: None,
        package: None,
        agreed: true,
        from_store: false,
    });
    let tree = Node::Box {
        id: None,
        style: Style {
            width: Length::Percent(10_000),
            height: Length::Flex(1),
            gap: 8,
            ..Default::default()
        },
        observe: vec![],
        children: vec![
            Node::Text {
                text: "Where the devices are".into(),
                tone: Tone::Title,
                lines: None,
                size: None,
                overflow: Default::default(),
            },
            Node::Button {
                id: "locate".into(),
                label: "Locate".into(),
                overflow: Default::default(),
            },
            Node::Canvas {
                id: "plane".into(),
                style: Style {
                    width: Length::Percent(10_000),
                    height: Length::Flex(1),
                    padding: 4,
                    ..Default::default()
                },
                observe: vec![peersus_api::elements::Observe::Size],
                a11y: vec![],
            },
        ],
    };
    tree.validate().unwrap();
    snapshot.page_views.push(PageView {
        plugin: plugin.clone(),
        page: "map".into(),
        view: tree,
    });
    (View::of(&snapshot), plugin)
}

fn surfaces(host: &Headless<App>) -> Vec<(xen::Rect, (u32, u32), usize)> {
    host.scene()
        .primitives
        .iter()
        .filter_map(|primitive| match primitive {
            xen::Primitive::Surface { rect, surface, .. } => {
                Some((*rect, surface.size(), surface.id()))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn an_extension_page_shows_its_canvas_frames_and_says_what_the_person_did() {
    use peersus_api::elements::{Event, PointerPhase};
    let (view, plugin) = with_a_canvas_page();
    let mut host = Headless::new(App::showing(view), 1200, 780);
    host.frame();
    assert_eq!(
        named(&host, Role::Tab),
        ["SEND", "RECEIVE", "PEERS", "TRANSFERS", "Map"]
    );
    assert!(host.click_on(Role::Tab, "Map"));
    host.frame();
    // Nothing is drawn of a canvas that has no frame, and the page is opened so that its extension draws one.
    assert!(surfaces(&host).is_empty());
    assert_eq!(host.app().pages.said(), [Event::Open]);

    let address = (&plugin, "map", "plane");
    let red = [255, 0, 0, 255].repeat(4);
    host.app_mut().pages.canvases.publish(address, 2, 2, red);
    host.frame();
    let shown = surfaces(&host);
    let [(rect, (2, 2), identity)] = shown[..] else {
        panic!("one canvas of two by two pixels is shown: {shown:?}");
    };
    // Once the canvas is watched its extension is told where it stands, inside its padding, and the pixels to draw for.
    let [
        Event::Open,
        Event::CanvasSize {
            id,
            x,
            y,
            width,
            height,
            scale,
            ..
        },
    ] = host.app().pages.said()
    else {
        panic!(
            "the canvas's place is said once, after the opening: {:?}",
            host.app().pages.said()
        );
    };
    assert_eq!((id.as_str(), *scale), ("plane", 1000));
    assert_eq!(
        (*x, *y),
        (
            ((rect.x - 4.) * 1000.) as i32 + 4000,
            ((rect.y - 4.) * 1000.) as i32 + 4000
        )
    );
    assert_eq!(
        (*width, *height),
        ((rect.w * 1000.) as u32, (rect.h * 1000.) as u32)
    );
    // The canvas has the room the words and the button left, down to the page's lower edge.
    assert!(rect.h > 400. && rect.w > 1000. / 2., "{rect:?}");
    let centre = (rect.x + rect.w / 2., rect.y + rect.h / 2.);
    rest(&mut host);
    let pixel = host.pixels()[centre.1 as usize * 1200 + centre.0 as usize];
    assert_eq!(pixel, 0xff0000);
    shot(&mut host, "canvas-page");

    // The next frame replaces the pixels of the same surface, and nothing more is said about a place that did not change.
    host.app_mut()
        .pages
        .canvases
        .publish(address, 1, 1, [0, 0, 255, 255]);
    host.frame();
    assert_eq!(surfaces(&host), [(rect, (1, 1), identity)]);
    assert_eq!(host.app().pages.said().len(), 2);

    assert!(host.click_on(Role::Button, "Locate"));
    host.press(xen::Pointer::Mouse, centre.0, centre.1);
    host.move_to(xen::Pointer::Mouse, centre.0 + 30., centre.1);
    host.release(xen::Pointer::Mouse, centre.0 + 30., centre.1);
    let said: Vec<_> = host.app().pages.said()[2..]
        .iter()
        .map(|event| match event {
            Event::Press { id } => (id.as_str(), None, 0),
            Event::Pointer { id, phase, x, .. } => (id.as_str(), Some(*phase), *x),
            other => panic!("not something the person did: {other:?}"),
        })
        .collect();
    assert_eq!(said.first(), Some(&("locate", None, 0)));
    assert_eq!(
        said.get(1),
        Some(&("plane", Some(PointerPhase::Down), (centre.0 * 1000.) as i32))
    );
    assert_eq!(
        said.last(),
        Some(&(
            "plane",
            Some(PointerPhase::Up),
            ((centre.0 + 30.) * 1000.) as i32
        ))
    );

    // Its extension takes the frame back: the window lets go of the pixels at once.
    host.app_mut().pages.canvases.withdraw(address);
    host.frame();
    assert!(surfaces(&host).is_empty());
    // On another place of the window the canvas is no longer watched at all.
    assert_eq!(host.app().pages.canvases.count(), 1);
    assert!(host.click_on(Role::Tab, "PEERS"));
    host.frame();
    assert_eq!(host.app().pages.canvases.count(), 0);
}

#[test]
fn a_canvas_is_drawn_for_the_pixels_of_the_screen_it_is_on() {
    use peersus_api::elements::Event;
    let (view, plugin) = with_a_canvas_page();
    let places = [1., 2.].map(|scale| {
        let mut host = Headless::new(
            App::showing(view.clone()),
            (1200. * scale) as u32,
            (780. * scale) as u32,
        )
        .with_scale(scale);
        host.frame();
        assert!(host.click_on(Role::Tab, "Map"));
        host.frame();
        host.app_mut()
            .pages
            .canvases
            .publish((&plugin, "map", "plane"), 1, 1, [0, 0, 0, 255]);
        host.frame();
        let Some(Event::CanvasSize {
            x,
            y,
            width,
            height,
            scale,
            ..
        }) = host.app().pages.said().last()
        else {
            panic!("the canvas's place is said: {:?}", host.app().pages.said());
        };
        ((*x, *y, *width, *height), *scale)
    });
    // The same place in the window's own units; only the pixels asked for differ.
    assert_eq!(places[0].0, places[1].0);
    assert_eq!((places[0].1, places[1].1), (1000, 2000));
}

#[test]
fn a_gesture_stays_with_the_canvas_it_began_on_when_the_page_changes_under_it() {
    use peersus_api::elements::{Event, Node, PointerPhase};
    let (view, plugin) = with_a_canvas_page();
    let mut host = Headless::new(App::showing(view), 1200, 780);
    host.frame();
    assert!(host.click_on(Role::Tab, "Map"));
    host.frame();
    host.app_mut()
        .pages
        .canvases
        .publish((&plugin, "map", "plane"), 1, 1, [0, 0, 0, 255]);
    host.frame();
    let [(rect, ..)] = surfaces(&host)[..] else {
        panic!("the canvas is shown");
    };
    let centre = (rect.x + rect.w / 2., rect.y + rect.h / 2.);
    host.press(xen::Pointer::Mouse, centre.0, centre.1);
    // While the finger is down the extension puts another button first on its page.
    let page = &mut host.app_mut().view.as_mut().unwrap().page_views[0].view;
    let Node::Box { children, .. } = page else {
        panic!("the page is a box");
    };
    children.insert(
        0,
        Node::Button {
            id: "sooner".into(),
            label: "Sooner".into(),
            overflow: Default::default(),
        },
    );
    host.frame();
    host.release(xen::Pointer::Mouse, centre.0, centre.1);
    let said: Vec<_> = host
        .app()
        .pages
        .said()
        .iter()
        .filter_map(|event| match event {
            Event::Pointer { id, phase, .. } => Some((id.as_str(), *phase)),
            Event::Press { id } => panic!("{id} was not pressed"),
            _ => None,
        })
        .collect();
    assert_eq!(said.first(), Some(&("plane", PointerPhase::Down)));
    assert!(
        matches!(
            said.last(),
            Some(&("plane", PointerPhase::Up | PointerPhase::Cancel))
        ),
        "{said:?}"
    );
    assert!(said.iter().all(|(id, _)| *id == "plane"), "{said:?}");
}

#[test]
fn a_scrim_over_a_canvas_dims_the_frame_and_does_not_hide_it() {
    use peersus_api::elements::{Colour, Length, Node, Style};
    let (view, plugin) = with_a_canvas_page();
    let mut host = Headless::new(App::showing(view), 1200, 780);
    host.frame();
    assert!(host.click_on(Role::Tab, "Map"));
    host.frame();
    host.app_mut()
        .pages
        .canvases
        .publish((&plugin, "map", "plane"), 1, 1, [255, 0, 0, 255]);
    host.frame();
    let [(rect, ..)] = surfaces(&host)[..] else {
        panic!("the canvas is shown");
    };
    let centre = (rect.y + rect.h / 2.) as usize * 1200 + (rect.x + rect.w / 2.) as usize;
    rest(&mut host);
    assert_eq!(host.pixels()[centre], 0xff0000);
    let page = &mut host.app_mut().view.as_mut().unwrap().page_views[0].view;
    let Node::Box { children, .. } = page else {
        panic!("the page is a box");
    };
    children.push(Node::Box {
        id: None,
        style: Style {
            width: Length::Percent(10_000),
            height: Length::Percent(10_000),
            overlay: true,
            background: Colour::Scrim,
            border: true,
            ..Default::default()
        },
        observe: vec![],
        children: vec![],
    });
    host.frame();
    rest(&mut host);
    let pixel = host.pixels()[centre];
    // Its line is drawn along its edge, over the dimmed frame.
    let edge = host.pixels()[(rect.y + rect.h / 2.) as usize * 1200 + (rect.x - 4.) as usize];
    let inside = host.pixels()[(rect.y + rect.h / 2.) as usize * 1200 + (rect.x + 8.) as usize];
    assert_ne!(edge, inside, "the scrim keeps its line: {edge:06x}");
    // Black at 180 of 255 leaves 75 of the red that is under it.
    assert!(
        (70..=80).contains(&(pixel >> 16)) && pixel & 0xffff == 0,
        "{pixel:06x}"
    );
    shot(&mut host, "canvas-under-scrim");
}

#[test]
fn the_page_switcher_scrollbar_moves_the_menu_without_dismissing_it() {
    let (mut view, plugin) = with_a_canvas_page();
    let extension = view.plugins.iter_mut().find(|p| p.id == plugin).unwrap();
    let pages = &mut extension.manifest.contributions.pages;
    for i in 1..peersus_api::contributions::MAX_PAGES {
        let mut next = pages[0].clone();
        next.id = format!("page-{i}");
        next.label = format!("Page {i}");
        pages.push(next);
    }
    view.settings.reduced_motion = true;
    let mut host = Headless::new(App::showing(view), 1000, 250);
    host.frame();
    assert!(host.click_on(Role::Tab, "EXTENSIONS"));
    host.frame();
    assert!(host.click_on(Role::Tab, "Map"));
    host.frame();
    let (lane, _, _) = bar(&host, Action::Chooser);
    host.wheel(lane.x + 10., lane.y + 12., xen::Scroll::End);
    host.frame();
    let (_, value, limit) = bar(&host, Action::Chooser);
    assert_eq!(value, limit);
    assert!(thumb(&host, lane).is_some());
    assert!(host.click_on(Role::Button, "Page 7"));
    host.frame();
    assert!(host.find(Role::Tab, "Page 7").is_some());
}

#[test]
fn the_shared_place_lists_its_other_pages_and_shows_the_one_chosen() {
    use peersus_api::elements::{Node, Tone};
    use peersus_core::model::PageView;
    let (mut view, plugin) = with_a_canvas_page();
    let extension = view
        .plugins
        .iter_mut()
        .find(|shown| shown.id == plugin)
        .unwrap();
    let mut second = extension.manifest.contributions.pages[0].clone();
    (second.id, second.label) = ("list".into(), "Places".into());
    extension.manifest.contributions.pages.push(second);
    view.page_views.push(PageView {
        plugin: plugin.clone(),
        page: "list".into(),
        view: Node::Text {
            text: "Every place by name".into(),
            tone: Tone::Body,
            lines: None,
            size: None,
            overflow: Default::default(),
        },
    });
    let mut host = Headless::new(App::showing(view), 1200, 780);
    host.frame();
    // Two pages share one place of the bar, named for all of them until it is opened.
    assert_eq!(
        named(&host, Role::Tab),
        ["SEND", "RECEIVE", "PEERS", "TRANSFERS", "EXTENSIONS"]
    );
    assert!(host.click_on(Role::Tab, "EXTENSIONS"));
    host.frame();
    // Open, it names the page it shows: the first one. The other is not offered until the place is pressed.
    let buttons = |host: &Headless<App>| -> Vec<String> {
        let all = named(host, Role::Button).into_iter();
        // The window's own buttons and the bar's Settings are the application's, not the page's.
        all.filter(|name| !name.ends_with(" window") && name != "Settings")
            .collect()
    };
    assert_eq!(named(&host, Role::Tab)[4], "Map");
    assert_eq!(buttons(&host), ["Locate"]);
    assert!(host.click_on(Role::Tab, "Map"));
    host.frame();
    shot(&mut host, "shared-place-list");
    // While the list is open nothing under it takes a press.
    assert!(!host.click_on(Role::Button, "Locate"));
    assert!(host.click_on(Role::Button, "Places"));
    host.frame();
    assert_eq!(named(&host, Role::Tab)[4], "Places");
    assert!(buttons(&host).is_empty(), "{:?}", buttons(&host));
    shot(&mut host, "shared-place-chosen");

    // A press outside the list closes it and chooses nothing.
    assert!(host.click_on(Role::Tab, "Places"));
    host.frame();
    assert_eq!(buttons(&host), ["Map"]);
    host.click(600., 700.);
    host.frame();
    assert_eq!(named(&host, Role::Tab)[4], "Places");
    assert!(buttons(&host).is_empty(), "{:?}", buttons(&host));
}

#[test]
fn a_toggle_says_the_opposite_of_what_it_shows_and_an_icon_is_drawn_at_its_size() {
    use peersus_api::elements::{Event, Node};
    let (mut view, _) = with_a_canvas_page();
    let page = |on| Node::Column {
        children: vec![
            Node::Toggle {
                id: "sound".into(),
                label: "Sound".into(),
                on,
                overflow: Default::default(),
            },
            Node::Icon {
                name: "nothing-the-window-knows".into(),
                size: 48,
            },
        ],
    };
    page(false).validate().unwrap();
    view.page_views[0].view = page(false);
    let mut host = Headless::new(App::showing(view.clone()), 1200, 780);
    host.frame();
    assert!(host.click_on(Role::Tab, "Map"));
    host.frame();
    let pictures = |host: &Headless<App>| {
        let mut drawn: Vec<_> = host
            .scene()
            .primitives
            .iter()
            .filter_map(|primitive| match primitive {
                xen::Primitive::Shape { rect, .. } if rect.w == 48. && rect.h == 48. => Some(*rect),
                _ => None,
            })
            .collect();
        // One for each layer of it, all in its place.
        drawn.dedup();
        drawn.len()
    };
    assert_eq!(
        pictures(&host),
        1,
        "the generic picture stands for a name that is not known"
    );
    shot(&mut host, "toggle-off");
    assert!(host.click_on(Role::Switch, "Sound"));
    assert_eq!(
        host.app().pages.said().last(),
        Some(&Event::Toggle {
            id: "sound".into(),
            on: true
        })
    );

    // The extension answers with the switch on: the same switch now says off, and is still one target.
    view.page_views[0].view = page(true);
    host.app_mut().view = Some(view);
    host.frame();
    shot(&mut host, "toggle-on");
    assert!(host.click_on(Role::Switch, "Sound"));
    assert_eq!(
        host.app().pages.said().last(),
        Some(&Event::Toggle {
            id: "sound".into(),
            on: false
        })
    );
    let switches = host.app().pages.targets_len();
    assert_eq!(switches, 1);
}

#[test]
fn what_was_still_to_be_said_to_one_page_is_not_said_to_the_next() {
    use peersus_api::elements::{Event, Node, Tone};
    use peersus_core::model::PageView;
    let (mut view, plugin) = with_a_canvas_page();
    let extension = view
        .plugins
        .iter_mut()
        .find(|shown| shown.id == plugin)
        .unwrap();
    let mut second = extension.manifest.contributions.pages[0].clone();
    (second.id, second.label) = ("list".into(), "Places".into());
    extension.manifest.contributions.pages.push(second);
    view.page_views.push(PageView {
        plugin: plugin.clone(),
        page: "list".into(),
        view: Node::Text {
            text: "Every place by name".into(),
            tone: Tone::Body,
            lines: None,
            size: None,
            overflow: Default::default(),
        },
    });
    // No owner is reached here, so what is said waits.
    let mut host = Headless::new(App::showing(view), 1200, 780);
    host.frame();
    assert!(host.click_on(Role::Tab, "EXTENSIONS"));
    host.frame();
    assert!(host.click_on(Role::Button, "Locate"));
    assert_eq!(
        host.app().pages.said().last(),
        Some(&Event::Press {
            id: "locate".into()
        })
    );
    assert!(host.click_on(Role::Tab, "Map"));
    host.frame();
    assert!(host.click_on(Role::Button, "Places"));
    host.frame();
    assert_eq!(
        host.app().pages.said(),
        [],
        "the press was for the page before"
    );
}

#[test]
fn an_avatar_is_the_picture_the_device_chose_cut_round_or_the_first_letter_of_its_name() {
    use peersus_api::elements::{Node, THIS_DEVICE};
    use peersus_core::profile::Picture;
    let (mut view, _) = with_a_canvas_page();
    let green = Picture::new(2, 2, [0, 255, 0, 255].repeat(4)).unwrap();
    view.profile_picture = Some(green.digest());
    let avatar = |device: &str, name: &str| Node::Avatar {
        device: device.into(),
        name: name.into(),
        size: 64,
    };
    view.page_views[0].view = Node::Column {
        children: vec![avatar(THIS_DEVICE, "Ana"), avatar("nobody", "Bo")],
    };
    let mut host = Headless::new(App::showing(view), 1200, 780);
    host.app_mut().pictures.hold(green);
    host.frame();
    assert!(host.click_on(Role::Tab, "Map"));
    host.frame();
    let images: Vec<_> = host
        .scene()
        .primitives
        .iter()
        .filter_map(|primitive| match primitive {
            xen::Primitive::Image { rect, image, .. } if rect.w == 64. => {
                Some((*rect, image.size()))
            }
            _ => None,
        })
        .collect();
    let [(rect, (64, 64))] = images[..] else {
        panic!(
            "only the device with a picture shows one, cut for the pixels it covers: {images:?}"
        );
    };
    rest(&mut host);
    let pixels = host.pixels().to_vec();
    let at = |x: f32, y: f32| pixels[y as usize * 1200 + x as usize];
    assert_eq!(at(rect.x + 32., rect.y + 32.), 0x00ff00);
    assert_ne!(
        at(rect.x + 1., rect.y + 1.),
        0x00ff00,
        "the corner is outside the circle"
    );
    // The other shows its letter on the colour of sending, where its picture would be.
    let below = at(rect.x + 4., rect.y + 64. + 10. + 32.);
    assert_ne!(
        below,
        at(rect.x + 200., rect.y + 32.),
        "a circle is drawn for the device without a picture"
    );
    shot(&mut host, "avatars");
}

#[test]
fn a_field_keeps_what_is_written_says_each_change_when_live_and_empties_when_it_is_sent() {
    use peersus_api::elements::{Event, Node};
    use xen::{KeyValue, Keystroke, NamedKey};
    let (mut view, _) = with_a_canvas_page();
    view.page_views[0].view = Node::Field {
        id: "say".into(),
        placeholder: "Write a message".into(),
        value: String::new(),
        height: None,
        live: true,
        focus: 0,
    };
    let mut host = Headless::new(App::showing(view), 1200, 780);
    host.frame();
    assert!(host.click_on(Role::Tab, "Map"));
    host.frame();
    shot(&mut host, "field-empty");

    // Nothing holds the keyboard until the field is pressed.
    host.type_text("x");
    assert_eq!(host.app().pages.said(), []);
    assert!(host.click_on(Role::TextField, "Write a message"));
    host.frame();
    host.type_text("hi");
    host.frame();
    shot(&mut host, "field-written");
    let edit = |text: &str| Event::Edit {
        id: "say".into(),
        text: text.into(),
    };
    assert_eq!(host.app().pages.said(), [edit("h"), edit("hi")]);

    assert!(host.click_on(Role::Button, "Send"));
    host.frame();
    let submit = Event::Submit {
        id: "say".into(),
        text: "hi".into(),
    };
    assert_eq!(host.app().pages.said()[2..], [submit]);

    // The field holds nothing now: erasing is said to the extension, which may erase elsewhere.
    host.key(Keystroke::new(KeyValue::Named(NamedKey::Backspace)));
    assert_eq!(
        host.app().pages.said()[3..],
        [Event::Erase { id: "say".into() }]
    );

    host.type_text("ok");
    host.key(Keystroke::new(KeyValue::Named(NamedKey::Enter)));
    let said = &host.app().pages.said()[4..];
    assert_eq!(
        said,
        [
            edit("o"),
            edit("ok"),
            Event::Submit {
                id: "say".into(),
                text: "ok".into()
            }
        ]
    );
}

#[test]
fn a_picture_an_extension_keeps_covers_its_place_cut_evenly_with_round_corners() {
    use peersus_api::elements::Node;
    use peersus_core::profile::Kept;
    let (mut view, _) = with_a_canvas_page();
    // Four columns: blue, red, green, blue. A square place shows the two in the middle.
    let colours = [
        [0, 0, 255, 255],
        [255, 0, 0, 255],
        [0, 255, 0, 255],
        [0, 0, 255, 255],
    ];
    let kept = Kept::new(4, 2, colours.concat().repeat(2)).unwrap();
    let picture = |digest: Option<String>| Node::Picture {
        id: "shot".into(),
        width: 64,
        height: 64,
        radius: 16,
        digest,
    };
    view.page_views[0].view = Node::Column {
        children: vec![picture(Some(kept.digest().to_string())), picture(None)],
    };
    let mut host = Headless::new(App::showing(view), 1200, 780);
    host.app_mut().pictures.keep(kept);
    host.frame();
    assert!(host.click_on(Role::Tab, "Map"));
    host.frame();
    let images: Vec<_> = host
        .scene()
        .primitives
        .iter()
        .filter_map(|primitive| match primitive {
            xen::Primitive::Image { rect, image, .. } if rect.w == 64. => {
                Some((*rect, image.size()))
            }
            _ => None,
        })
        .collect();
    let [(rect, (64, 64))] = images[..] else {
        panic!("only the picture that is kept is shown, cut for the pixels it covers: {images:?}");
    };
    rest(&mut host);
    let pixels = host.pixels().to_vec();
    let at = |x: f32, y: f32| pixels[(rect.y + y) as usize * 1200 + (rect.x + x) as usize];
    assert_eq!((at(16., 32.), at(48., 32.)), (0xff0000, 0x00ff00));
    assert_eq!(at(1., 1.), at(100., 1.), "the corner is rounded away");
    shot(&mut host, "kept-picture");
}
