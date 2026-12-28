//! The real host, either over a reading or over a local owner command channel.
//! No test opens an OS dialog, browser, device camera or network connection.
use super::*;
use crate::{
    link::{self, Session},
    native::{
        App, WindowArrivals,
        shell::ink,
        tests::{named, shot, shot_at, window},
    },
    view::tests::snapshot_with,
};
use peersus_api::notification::{Notification, Reach};
use peersus_app::runtime::{Client, Reply};
use peersus_core::{
    bindings::BindTarget,
    config::DesktopBarPosition,
    model::{
        Command, NotificationSource, PeerId, PostedNotification, ReceivedText, Snapshot, Transfer,
        TransferItem, TransferState, TransferText,
    },
};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use xen::{Headless, KeyValue, Modifiers, Pointer, Primitive, Render, Role, Scroll, Value};

const DESK: (u32, u32) = (1200, 780);
const PHONE: (u32, u32) = (420, 900);
const SIZES: [(u32, u32); 2] = [DESK, PHONE];
const WAIT: Duration = Duration::from_secs(8);
type Host = Headless<App>;

#[test]
fn reduced_qr_images_preserve_source_modules_instead_of_averaging_neighbours() {
    struct Code(xen::Picture);
    impl Render for Code {
        type Action = ();
        fn render(&mut self, scene: &mut xen::Scene<()>, area: Rect) -> Option<Duration> {
            use xen::Element;
            scene.quad(area, 0., 0xffffff);
            (&self.0).paint(scene, area);
            None
        }
    }
    let text = "sample-qr";
    let plain = crate::qr::raster(text).unwrap();
    let plain = Drawn::picture(plain.side, plain.rgba).unwrap();
    let portal = Drawn::default().of(text, 310.).unwrap().clone();
    for (picture, binary) in [(plain, true), (portal, false)] {
        const SIZE: usize = 64;
        let side = picture.size().0 as usize;
        assert!(side > SIZE && !side.is_multiple_of(SIZE));
        let source = picture.resource().bytes();
        let mut host = Headless::new(Code(picture.clone()), SIZE as u32, SIZE as u32);
        host.frame();
        let mut seen = [false; 2];
        for (i, &pixel) in host.pixels().iter().enumerate() {
            let centre = |v| (2 * v + 1) * side / (2 * SIZE);
            let index = 4 * (centre(i / SIZE) * side + centre(i % SIZE));
            // The round portal already has anti-aliased dots, logo shades and
            // transparent corners. Preserve those exact samples, not new greys.
            let value = if source[index + 3] == 0 {
                255
            } else {
                source[index]
            };
            assert_eq!(pixel & 0xffffff, u32::from(value) * 0x010101, "pixel {i}");
            if binary {
                assert!(matches!(value, 0 | 255));
                seen[usize::from(value == 255)] = true;
            }
        }
        if binary {
            assert_eq!(seen, [true, true]);
        }
    }
}

fn file(id: &str, name: &str) -> Transfer {
    Transfer {
        id: id.into(),
        name: name.into(),
        folders: Vec::new(),
        peer: PeerId("printer".into()),
        peer_name: Some("Studio laptop".into()),
        bytes: 2048,
        completed_bytes: 0,
        incoming: true,
        state: TransferState::Offered,
        started_at: offer::now().as_secs().saturating_sub(15),
        code: None,
        expires_at: None,
        item: TransferItem::File,
        saved_as: None,
        placed_at: None,
    }
}

fn text(id: &str, contents: Option<&str>) -> Transfer {
    let mut item = file(id, "");
    item.item = TransferItem::Text {
        received: contents.map(|body| ReceivedText {
            text: TransferText::try_from(body.to_owned()).unwrap(),
            dismissed: false,
        }),
    };
    if let Some(contents) = contents {
        item.state = TransferState::Complete;
        item.bytes = contents.len() as u64;
        item.completed_bytes = item.bytes;
    }
    item
}

fn snapshot(items: Vec<Transfer>) -> Snapshot {
    let mut first = snapshot_with(Vec::new(), items);
    first.settings.device_name = "Workshop".into();
    first.settings.tutorial_seen = true;
    first.settings.reduced_motion = true;
    first.settings.nearby_send = false;
    first.settings.auto_save = false;
    first.settings.save_folder = None;
    first
}

fn posted(id: u64, message: &str, reach: Reach) -> PostedNotification {
    let mut notification = Notification::saying(message);
    notification.reach = reach;
    notification.opens = Some("details".into());
    notification.buttons = vec![peersus_api::notification::Button {
        id: "read".into(),
        label: format!("Read {id}"),
    }];
    PostedNotification {
        id,
        source: NotificationSource::App,
        notification,
    }
}

fn viewing(view: View, size: (u32, u32)) -> Host {
    let mut host = Headless::new(App::showing(view), size.0, size.1);
    host.frame();
    host
}

fn capture(host: &mut Host, name: &str, size: (u32, u32)) {
    if size == DESK {
        shot(host, name);
    } else {
        shot_at(host, &format!("{name}-phone"), size);
    }
}

fn shows<T: Render>(host: &Headless<T>, words: &str) -> bool {
    let scene = host.scene();
    scene.primitives.iter().any(|primitive| match primitive {
        Primitive::Text { range, .. } => scene
            .text
            .get(range.clone())
            .is_some_and(|text| text.replace('\n', " ").contains(words)),
        _ => false,
    })
}

fn click<T: Render>(host: &mut Headless<T>, role: Role, name: &str) {
    assert!(host.click_on(role, name), "missing or covered {name}");
    host.frame();
}

fn tab(host: &mut Host, name: &str) {
    click(host, Role::Tab, name);
    host.advance(Duration::from_millis(650));
    host.frame();
}

fn key(host: &mut Host, key: NamedKey) {
    host.key(Keystroke::new(KeyValue::Named(key)));
    host.frame();
}

fn until<T: Render>(host: &mut Headless<T>, why: &str, check: impl Fn(&Headless<T>) -> bool) {
    let deadline = Instant::now() + WAIT;
    while !check(host) {
        assert!(Instant::now() < deadline, "no redraw for {why}");
        if host.needs_frame() {
            host.frame();
        } else {
            std::thread::park_timeout(Duration::from_millis(2));
        }
    }
}

/// Record only commands under test. Other parts can follow the same snapshots
/// without a background request being mistaken for a press on this part.
struct Owner {
    session: Arc<Session>,
    changes: tokio::sync::watch::Sender<Arc<Snapshot>>,
    commands: mpsc::Receiver<Command>,
}

impl Owner {
    fn new(first: Snapshot, platform: Platform) -> Self {
        let (changes, source) = tokio::sync::watch::channel(Arc::new(first));
        let (client, mut commands) = Client::local(source);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let (send, received) = mpsc::channel();
        runtime.spawn(async move {
            while commands
                .answer_next(|command| {
                    let result = match &command {
                        Command::JoinInvitation { invitation } if invitation.ends_with("fade") => {
                            Err("The code has expired")
                        }
                        Command::AcceptTransfer { transfer, .. }
                        | Command::AcceptTextTransfer { transfer }
                            if transfer == "refused" =>
                        {
                            Err("Could not accept transfer")
                        }
                        Command::CreateInvitation {} => Ok(Reply::Invitation(format!(
                            "peersus:1:{}",
                            "ab13".repeat(32)
                        ))),
                        _ => Ok(Reply::Applied),
                    };
                    if matches!(
                        command,
                        Command::JoinInvitation { .. }
                            | Command::AcceptTransfer { .. }
                            | Command::CancelTransfer { .. }
                            | Command::AcceptTextTransfer { .. }
                            | Command::DismissReceivedText { .. }
                            | Command::OpenNotification { .. }
                            | Command::AnswerNotification { .. }
                            | Command::ShowTransferFolder { .. }
                            | Command::OpenReceivedFile { .. }
                    ) {
                        let _ = send.send(command);
                    }
                    Some(result)
                })
                .await
            {}
        });
        let mut session = Session::over(client, runtime);
        Arc::get_mut(&mut session).unwrap().platform = platform;
        Self {
            session,
            changes,
            commands: received,
        }
    }

    fn host(&self, size: (u32, u32)) -> Host {
        let mut host = Headless::new(App::new(self.session.clone()).unwrap(), size.0, size.1);
        host.frame();
        host
    }

    fn next(&self) -> Command {
        self.commands
            .recv_timeout(WAIT)
            .expect("the press should reach the owner")
    }

    fn quiet(&self) {
        assert!(
            matches!(self.commands.try_recv(), Err(mpsc::TryRecvError::Empty)),
            "unexpected owner command"
        );
    }

    fn change(&self, change: impl FnOnce(&mut Snapshot)) {
        self.changes
            .send_modify(|current| change(Arc::make_mut(current)));
    }
}

#[test]
fn minimum_desktop_can_scroll_the_code_field_clear_of_the_floating_bar() {
    let mut host = window(&[]);
    host.resize(760, 560);
    host.frame();
    tab(&mut host, "RECEIVE");
    host.wheel(300., 200., xen::Scroll::End);
    host.frame();
    for (role, title) in [(Role::TextField, "Paste the code"), (Role::Button, "Join")] {
        let region = host.find(role, title).unwrap();
        let area = region.bounds;
        assert!(area.h >= 30. && area.y + area.h <= 560.);
        assert_eq!(
            host.scene()
                .target(area.x + area.w / 2., area.y + area.h / 2.),
            region.target
        );
    }
    click(&mut host, Role::TextField, "Paste the code");
    assert!(host.app_mut().editor().is_some());
}

#[test]
fn the_field_that_is_written_in_stays_above_the_keyboard_and_the_page_can_still_be_scrolled() {
    let mut host = window(&[]);
    host.resize(PHONE.0, PHONE.1);
    host.frame();
    tab(&mut host, "RECEIVE");
    let seen = |host: &Host| {
        let field = host.find(Role::TextField, "Paste the code")?;
        let r = field.bounds;
        let at = |y| host.scene().target(r.x + r.w / 2., y) == field.target;
        (field.target.is_some() && at(r.y + 1.) && at(r.y + r.h - 1.)).then_some(r)
    };
    click(&mut host, Role::TextField, "Paste the code");
    host.frame();
    assert!(seen(&host).is_some());

    // The keyboard of a phone leaves the window its upper half, and says so with a smaller window.
    host.resize(PHONE.0, 480);
    host.frame();
    host.frame();
    let field = seen(&host).expect("the field is under the keyboard");
    host.type_text("a");
    host.frame();
    assert_eq!(seen(&host), Some(field));

    // Whoever looks at something else on the page meanwhile is not pulled back, whatever is written.
    host.wheel(200., 200., xen::Scroll::Home);
    host.frame();
    host.type_text("b");
    host.frame();
    host.frame();
    assert_eq!(seen(&host), None);
    assert_eq!(host.app().receive.page.code.text(), "ab");
}

#[test]
fn receive_is_ready_on_both_layouts_and_only_opens_a_real_camera() {
    for size in SIZES {
        let mut host = window(&[]);
        if size == PHONE {
            host.resize(size.0, size.1);
            host.frame();
        }
        tab(&mut host, "RECEIVE");
        assert_eq!(host.app().page, Page::Receive);
        for words in [
            "READY TO RECEIVE",
            "PASTE",
            "THE CODE",
            "from the other device",
            "Ready when",
            "you are.",
        ] {
            assert!(shows(&host, words), "{words}");
        }
        assert_eq!(shows(&host, "NO CAMERA"), size == PHONE);
        assert!(host.find(Role::Button, "SCAN").is_none());
        let field = host.find(Role::TextField, "Paste the code").unwrap().bounds;
        let join = host.find(Role::Button, "Join").unwrap().bounds;
        if size == DESK {
            assert!(field.x + field.w < join.x && field.y == join.y);
        } else {
            assert!(field.y + field.h < join.y && field.w == join.w);
        }
        let ring = host
            .scene()
            .primitives
            .iter()
            .find_map(|primitive| match primitive {
                Primitive::Quad { rect, color, .. }
                    if *color == ink(host.app().palette().receive)
                        && rect.w > 250.
                        && rect.w == rect.h =>
                {
                    Some(*rect)
                }
                _ => None,
            })
            .expect("receive disc");
        assert!(ring.x >= 0. && ring.x + ring.w <= size.0 as f32 && ring.y + ring.h < field.y);
        if size == PHONE {
            let expected = crate::qr::disc_physical(size.0 as f32, 1.);
            assert!((ring.w - expected).abs() < 0.1);
            assert!((ring.x * 2. + ring.w - size.0 as f32).abs() < 0.1);
        }
        capture(&mut host, "receive-ready", size);
        click(&mut host, Role::TextField, "Paste the code");
        host.type_text("not a device");
        host.frame();
        click(&mut host, Role::Button, "Join");
        assert_eq!(host.app().receive.page.code.text(), "not a device");
        assert_eq!(named(&host, Role::TextField), ["Paste the code"]);
        capture(&mut host, "receive-code", size);
        tab(&mut host, "PEERS");
        assert!(host.app_mut().receive.editor().is_none());
        tab(&mut host, "RECEIVE");
        assert_eq!(host.app().receive.page.code.text(), "");
    }
}

#[test]
fn invalid_input_stays_put_and_owner_refusal_clears_only_on_a_real_retry() {
    for size in SIZES {
        let owner = Owner::new(snapshot(vec![]), Platform::default());
        let mut host = owner.host(size);
        tab(&mut host, "RECEIVE");
        click(&mut host, Role::TextField, "Paste the code");
        host.type_text("peersus:1:no!");
        key(&mut host, NamedKey::Enter);
        assert_eq!(host.app().receive.page.code.text(), "peersus:1:no!");
        owner.quiet();
        host.key(Keystroke::new(KeyValue::Character("a")).modifiers(Modifiers::CONTROL));
        host.type_text("  PEERSUS:1:FADE  ");
        host.frame();
        assert_eq!(host.app().receive.page.code.text(), "  PEERSUS:1:FADE  ");
        click(&mut host, Role::Button, "Join");
        assert!(
            matches!(owner.next(), Command::JoinInvitation {invitation} if invitation == "peersus:1:fade")
        );
        assert_eq!(host.app().receive.page.code.text(), "");
        until(&mut host, "invitation refusal", |host| {
            shows(host, "The code has expired")
        });
        capture(&mut host, "receive-code-refused", size);
        click(&mut host, Role::TextField, "Paste the code");
        host.type_text("peersus:1:deed");
        key(&mut host, NamedKey::Enter);
        assert!(
            matches!(owner.next(), Command::JoinInvitation {invitation} if invitation == "peersus:1:deed")
        );
        assert!(!shows(&host, "The code has expired"));
        key(&mut host, NamedKey::Escape);
        assert!(host.app_mut().receive.editor().is_none());
        owner.quiet();
    }
}

#[test]
fn only_the_owners_permission_warning_is_translated_inside_and_outside() {
    use peersus_core::{model::MissingGrant, plugins::PluginId};
    let mut first = snapshot(vec![]);
    first.languages = crate::native::tests::translated();
    let template = "This extension is missing permission {permission}.";
    let plugin = PluginId::new("fixture").unwrap();
    let mut warning = posted(1, template, Reach::Outside);
    warning.source = NotificationSource::MissingPermission(MissingGrant {
        plugin: plugin.clone(),
        permission: peersus_api::permission::Permission::new("fixture", "read").unwrap(),
        peer: None,
    });
    let mut message = posted(2, template, Reach::Outside);
    message.source = NotificationSource::Plugin(plugin);
    first.notifications = vec![warning, message];
    let outside = view::outside_cards(&first);
    assert_eq!(outside[0].text, "Lipsește permisiunea read.");
    assert_eq!(outside[1].text, template);
    let mut host = viewing(View::of(&first), DESK);
    tab(&mut host, "RECEIVE");
    assert!(shows(&host, "Lipsește permisiunea read."));
    assert!(shows(&host, "{permission}"));
}

#[test]
fn the_offer_stays_clear_of_notices_and_each_edge_while_the_page_changes() {
    for (size, edge) in [
        (DESK, DesktopBarPosition::Top),
        (DESK, DesktopBarPosition::Bottom),
        (PHONE, DesktopBarPosition::Top),
    ] {
        let mut first = snapshot(vec![
            file("one", "Manuscript.pdf"),
            file("two", "Handwritten notes.txt"),
        ]);
        first.settings.desktop_bar_position = edge;
        first.settings.scale = if size == DESK { 1.25 } else { 1. };
        first
            .notifications
            .push(posted(5, "Document is ready", Reach::Inside));
        let mut host = viewing(View::of(&first), size);
        tab(&mut host, "PEERS");
        let bar = host.find(Role::Group, "RECEIVE").unwrap().bounds;
        let tab = host.find(Role::Tab, "RECEIVE").unwrap().bounds;
        let notice = host.find(Role::Button, "Read 5").unwrap().bounds;
        let control = host.find(Role::Button, "View files").unwrap().bounds;
        assert!(bar.y <= control.y && control.y + control.h <= bar.y + bar.h + 0.1);
        if size == PHONE {
            let cancel = host.find(Role::Button, "Cancel").unwrap().bounds;
            assert_eq!(cancel.x, bar.x + 16.);
            click(&mut host, Role::Button, "Settings");
            assert!(host.find(Role::Button, "View files").is_none());
            assert!(host.find(Role::Button, "Search settings").is_some());
            click(&mut host, Role::Tab, "PEERS");
            assert_eq!(
                host.find(Role::Button, "View files").unwrap().bounds,
                control
            );
        }
        for other in [tab, notice] {
            assert!(
                bar.intersect(other).h < 0.1,
                "{edge:?}: {bar:?} overlaps {other:?}"
            );
        }
        assert!(!shows(&host, "Handwritten notes.txt"));
        click(&mut host, Role::Button, "View files");
        assert_eq!(
            named(&host, Role::Switch)
                .iter()
                .filter(|name| name.ends_with(".txt"))
                .count(),
            1
        );
        assert!(shows(&host, "Handwritten notes.txt"));
        capture(
            &mut host,
            if edge == DesktopBarPosition::Top {
                "receive-notice"
            } else {
                "receive-notice-bottom"
            },
            size,
        );
        click(&mut host, Role::Tab, "SEND");
        assert_eq!(
            host.find(Role::Switch, "Manuscript.pdf").unwrap().value,
            Value::On(true)
        );
    }
}

#[test]
fn a_deadline_tracks_the_owner_and_stops_at_zero() {
    for size in SIZES {
        let mut item = file("a", "Summer album.zip");
        item.expires_at = Some(offer::now().as_secs() + 20);
        let mut first = snapshot(vec![item]);
        first.settings.theme = peersus_core::config::Theme::Light;
        let mut host = viewing(View::of(&first), size);
        assert!(shows(&host, "Studio laptop wants to send you a file"));
        let countdown = |host: &Host| {
            host.scene()
                .primitives
                .iter()
                .find_map(|primitive| match primitive {
                    Primitive::Text { range, color, .. }
                        if host.scene().text[range.clone()].starts_with("ENDS IN ") =>
                    {
                        Some(*color)
                    }
                    _ => None,
                })
        };
        assert_eq!(countdown(&host), Some(ink(host.app().palette().muted)));
        host.advance(Duration::from_secs(13));
        assert!(host.needs_frame());
        host.frame();
        assert_eq!(countdown(&host), Some(ink(host.app().palette().bad)));
        capture(&mut host, "receive-expiring", size);
        host.advance(Duration::from_secs(30));
        host.frame();
        assert!(shows(&host, "ENDS IN 0:00"));
        click(&mut host, Role::Button, "Accept");
        assert!(shows(&host, "Could not accept transfer"));
        assert!(host.find(Role::Button, "Cancel").is_some());
    }
}

#[test]
fn the_queue_is_scrolled_by_item_preserves_selection_and_does_not_answer_a_replacement() {
    for size in SIZES {
        let mut items: Vec<_> = (0..32)
            .map(|i| file(&format!("id-{i}"), &format!("Frame {i:02}.png")))
            .collect();
        items[0].folders = vec!["Pictures".into(), "January".into()];
        items[1].folders = vec!["Trip notes".repeat(10)];
        let mut host = viewing(View::of(&snapshot(items)), size);
        click(&mut host, Role::Button, "View files");
        let first = "Pictures/January/Frame 00.png";
        click(&mut host, Role::Switch, first);
        assert!(shows(&host, "2.0 KB"));
        assert_eq!(
            host.find(Role::Switch, first).unwrap().value,
            Value::On(false)
        );
        assert!(host.find(Role::Switch, "Frame 31.png").is_none());
        capture(&mut host, "receive-queue", size);
        let list = host.find(Role::List, "View files").unwrap().bounds;
        host.wheel(list.x + 4., list.y + 12., Scroll::End);
        host.frame();
        assert_eq!(
            host.find(Role::Switch, "Frame 31.png").unwrap().value,
            Value::On(true)
        );
        let former = host.find(Role::Button, "Accept").unwrap().target.unwrap();
        let app = host.app_mut();
        app.view
            .as_mut()
            .unwrap()
            .transfers
            .insert(0, view::sample_offer(1).offer);
        app.follow_pictures();
        assert!(!app.event(former, Event::Press));
        host.frame();
        // The replacement has a deadline, so the list now starts lower.
        let list = host.find(Role::List, "View files").unwrap().bounds;
        host.wheel(list.x + 4., list.y + 12., Scroll::Home);
        host.frame();
        assert_eq!(
            host.find(Role::Switch, first).unwrap().value,
            Value::On(false)
        );
        click(&mut host, Role::Button, "View files");
        assert!(host.find(Role::Switch, first).is_none());
    }
}

#[test]
fn a_mixed_offer_accepts_only_checked_items_and_text_never_needs_a_folder() {
    for size in SIZES {
        let mut file_item = file("a", "Map.pdf");
        file_item.folders = vec!["Hiking".into()];
        let mut outgoing = file("out", "Out.txt");
        outgoing.incoming = false;
        let owner = Owner::new(
            snapshot(vec![file_item, text("b", None), outgoing]),
            Platform::default(),
        );
        let mut host = owner.host(size);
        assert!(shows(&host, "2 items are waiting in all"));
        click(&mut host, Role::Button, "View items");
        assert_eq!(named(&host, Role::Switch), ["Hiking/Map.pdf", "Text"]);
        click(&mut host, Role::Switch, "Hiking/Map.pdf");
        click(&mut host, Role::Switch, "Text");
        assert!(
            host.scene()
                .described()
                .iter()
                .any(|r| r.blocked && host.scene().name(r) == "Accept")
        );
        owner.quiet();
        click(&mut host, Role::Switch, "Text");
        capture(&mut host, "receive-mixed-selection", size);
        click(&mut host, Role::Button, "View items");
        click(&mut host, Role::Button, "Accept");
        assert!(matches!(owner.next(),Command::AcceptTextTransfer{transfer} if transfer == "b"));
        owner.quiet();
        assert_eq!(host.app().page, Page::Send);
    }
}

#[test]
fn decline_answers_the_whole_offer_and_chords_use_the_same_owner_ids() {
    for chord in [false, true] {
        let mut first = snapshot(vec![text("a", None), text("b", None)]);
        for (binding, action) in [
            ("ctrl+alt+r", AppAction::ShowReceive),
            ("ctrl+alt+d", AppAction::DeclineOffer),
            ("ctrl+alt+a", AppAction::AcceptOffer),
        ] {
            first
                .settings
                .bindings
                .insert(binding.parse().unwrap(), BindTarget::App { action });
        }
        let owner = Owner::new(first, Platform::default());
        let mut host = owner.host(DESK);
        let press = |host: &mut Host, key| {
            host.key(
                Keystroke::new(KeyValue::Character(key))
                    .modifiers(Modifiers::CONTROL | Modifiers::ALT),
            );
            host.frame();
        };
        click(&mut host, Role::Button, "View items");
        // Both have the same display label. Toggling the first one cannot
        // cause either keyboard action to answer just the second one.
        let row = host
            .scene()
            .described()
            .iter()
            .find(|r| r.role == Role::Switch)
            .unwrap()
            .bounds;
        host.click(row.x + 10., row.y + 10.);
        host.frame();
        if chord {
            press(&mut host, "r");
            assert_eq!(host.app().page, Page::Receive);
            press(&mut host, "a");
            press(&mut host, "a");
            for id in ["a", "b"] {
                assert!(
                    matches!(owner.next(),Command::AcceptTextTransfer{transfer} if transfer==id)
                );
            }
            press(&mut host, "d");
        } else {
            click(&mut host, Role::Button, "Cancel");
        }
        let mut declined = [owner.next(), owner.next()].map(|command| match command {
            Command::CancelTransfer { transfer } => transfer,
            _ => panic!("a decline must cancel the offer"),
        });
        declined.sort();
        assert_eq!(declined, ["a", "b"]);
        owner.quiet();
    }
}

#[test]
fn a_folder_is_checked_at_acceptance_and_a_real_owner_refusal_is_shown() {
    let folder = tempfile::tempdir().unwrap();
    let mut first = snapshot(vec![file("refused", "Photo.png")]);
    first.settings.auto_save = true;
    first.settings.save_folder = Some(folder.path().to_owned());
    let owner = Owner::new(first, Platform::default());
    let mut host = owner.host(DESK);
    click(&mut host, Role::Button, "Accept");
    assert!(
        matches!(owner.next(), Command::AcceptTransfer{transfer,directory} if transfer=="refused" && directory==folder.path())
    );
    until(&mut host, "accept error", |host| {
        shows(host, "Could not accept transfer")
    });
    assert!(host.find(Role::Button, "Cancel").is_some());
    assert_eq!(host.app().page, Page::Send);
    assert_eq!(
        folder.path().read_dir().unwrap().count(),
        0,
        "a probe was left behind"
    );
}

#[test]
fn acceptance_is_observed_not_predicted_and_scrolls_to_this_runs_files_once() {
    for size in SIZES {
        let mut old = file("old", "Yesterday.zip");
        old.state = TransferState::Complete;
        let mut batch = vec![old, file("first", "Festival.jpg")];
        for i in 1..13 {
            let mut item = file(&format!("later-{i}"), &format!("Trip-{i}.png"));
            item.state = TransferState::Running;
            item.completed_bytes = 512;
            batch.push(item);
        }
        let owner = Owner::new(snapshot(batch), Platform::default());
        let mut host = owner.host(size);
        tab(&mut host, "PEERS");
        assert_eq!(host.app().page, Page::Peers);
        // A notification or another window can accept it even when this
        // window has never pressed Accept.
        owner.change(|next| {
            next.transfers[1].state = if size == DESK {
                TransferState::Running
            } else {
                TransferState::Complete
            };
        });
        until(&mut host, "accepted file jump", |host| {
            host.app().page == Page::Receive
        });
        host.frame();
        assert_eq!(host.app().receive.jump, ReceiveJump::Nowhere);
        assert!(host.find(Role::Button, "Minimize").is_some());
        assert!(!shows(&host, "Yesterday.zip"));
        assert!(host.find(Role::Group, "RECEIVE").is_none());
        let target = Action::Receive(Act::Here(crate::native::transfers::HereAct::Scroll));
        host.advance(Duration::from_secs(2));
        host.frame();
        let (lane, _, _) = crate::native::tests::bar(&host, target);
        assert!(crate::native::tests::thumb(&host, lane).is_some());
        capture(&mut host, "receive-list", size);
        host.wheel(lane.x + lane.w / 2., lane.y + 20., Scroll::Pixels(32.));
        host.frame();
        assert_eq!(crate::native::tests::bar(&host, target).1, 32.);
        click(&mut host, Role::Button, "Minimize");
        assert!(host.find(Role::Button, "Expand").is_some());
        click(&mut host, Role::Button, "Expand");
        tab(&mut host, "PEERS");
        owner.change(|next| next.transfers[2].completed_bytes = 1024);
        until(&mut host, "transfer progress", |h| {
            h.app()
                .view
                .as_ref()
                .unwrap()
                .transfers
                .iter()
                .any(|item| item.id == "later-1" && item.percent == 50)
        });
        assert_eq!(host.app().page, Page::Peers, "progress repeated the jump");
    }
}

#[test]
fn a_file_that_arrived_opens_from_anywhere_on_its_card() {
    // A transfer that was already over when the window opened is history, not part of this list.
    let owner = Owner::new(snapshot(vec![]), Platform::default());
    let mut host = owner.host(DESK);
    tab(&mut host, "PEERS");
    owner.change(|next| next.transfers.push(file("one", "Report.pdf")));
    until(&mut host, "the offer", |host| {
        host.app()
            .view
            .as_ref()
            .is_some_and(|view| !view.transfers.is_empty())
    });
    owner.change(|next| next.transfers[0].state = TransferState::Running);
    until(&mut host, "accepted file jump", |host| {
        host.app().page == Page::Receive
    });
    host.frame();
    // While it moves the card is not a target: only its own buttons are.
    let cancel = host.find(Role::Button, "Cancel").unwrap().bounds;
    host.click(cancel.x + 4., cancel.y - 30.);
    host.frame();
    owner.quiet();
    owner.change(|next| {
        next.transfers[0].state = TransferState::Complete;
        next.transfers[0].completed_bytes = next.transfers[0].bytes;
        next.transfers[0].saved_as = Some("folder/Report.pdf".into());
    });
    until(&mut host, "the file arrived", |host| {
        host.find(Role::Button, "Cancel").is_none()
    });
    host.frame();
    // No button for it: the card is the control.
    assert!(host.find(Role::Button, "Open folder").is_none());
    assert!(host.find(Role::Button, "Open").is_none());
    let card = host.find(Role::Button, "Open: Report.pdf");
    assert_eq!(card.is_some(), view::OPENS_FILES != view::Opens::Nothing);
    let Some(card) = card else { return };
    let card = card.bounds;
    for (x, y) in [
        (card.x + 12., card.y + 12.),
        (card.x + card.w - 12., card.y + card.h - 12.),
    ] {
        host.click(x, y);
        host.frame();
        assert!(
            matches!(owner.next(), Command::OpenReceivedFile { transfer } if transfer == "one")
        );
    }
    if view::SHOWS_FOLDERS {
        assert!(host.secondary_click(card.x + 12., card.y + 12.));
        host.frame();
        assert!(
            matches!(owner.next(), Command::ShowTransferFolder { transfer } if transfer == "one")
        );
    }
    owner.quiet();
}

#[test]
fn cancellation_failure_and_outgoing_completion_do_not_jump_or_offer_again() {
    let first = snapshot(vec![file("a", "Left.pdf"), file("b", "Error.png")]);
    let mut host = viewing(View::of(&first), DESK);
    tab(&mut host, "PEERS");
    let app = host.app_mut();
    let items = &mut app.view.as_mut().unwrap().transfers;
    items[0].phase = view::Phase::Cancelled;
    items[1].phase = view::Phase::Failed("Interrupted".into());
    let mut sent = items[0].clone();
    sent.phase = view::Phase::Done;
    sent.incoming = false;
    items.push(sent);
    app.follow_pictures();
    host.frame();
    assert!(host.find(Role::Button, "Accept").is_none());
    assert_eq!(host.app().page, Page::Peers);
}

struct Folders {
    root: tempfile::TempDir,
    picked: peersus_net::folder_picked::FolderPicked,
    asked: Arc<AtomicUsize>,
    delivered: mpsc::Receiver<peersus_net::folder_picked::Handoff>,
    platform: Platform,
}

impl Folders {
    fn new(saved: Option<&'static str>) -> Self {
        let root = tempfile::tempdir().unwrap();
        let picked = peersus_net::folder_picked::FolderPicked::default();
        let asked = Arc::new(AtomicUsize::new(0));
        let calls = asked.clone();
        let (send, delivered) = mpsc::channel();
        let sink = link::FolderSink {
            staging: root.path().to_owned(),
            picked: picked.clone(),
            choose: Arc::new(move || {
                calls.fetch_add(1, Ordering::AcqRel);
            }),
            deliver: Arc::new(move |file| send.send(file.clone()).unwrap()),
            saved: Arc::new(move || saved.map(str::to_owned)),
            choose_saved: Arc::new(|| panic!("acceptance must not change Settings")),
            forget_saved: Arc::new(|| panic!("acceptance must not forget a saved folder")),
        };
        Self {
            root,
            picked,
            asked,
            delivered,
            platform: Platform {
                folder_sink: Some(sink),
                ..Default::default()
            },
        }
    }
}

#[test]
fn an_idle_window_draws_once_per_folder_result_and_only_the_current_window_wakes() {
    let folders = Folders::new(None);
    let arrivals = Arc::new(WindowArrivals::default());
    let mount = || {
        let mut app = App::showing(View::of(&snapshot(vec![])));
        app.page = Page::Transfers;
        app.receive.platform(&folders.platform);
        app.arrivals = Some(arrivals.clone());
        let mut host = Headless::new(app, PHONE.0, PHONE.1);
        host.frame();
        host.advance(Duration::from_secs(30));
        assert!(
            !host.needs_frame(),
            "an idle bridge must not schedule polling"
        );
        host
    };
    let previous = mount();
    let mut host = mount();
    for done in [true, false] {
        std::thread::scope(|scope| {
            scope.spawn(|| {
                folders.picked.delivered("one".into(), done);
                arrivals.notify();
            });
        });
        assert!(!previous.needs_frame());
        assert!(host.needs_frame());
        host.frame();
        assert!(
            !host.needs_frame(),
            "one result must not queue another frame"
        );
        assert!(folders.picked.take_delivered().is_empty());
        assert_eq!(
            shows(
                &host,
                "A received file could not be put in the folder you chose"
            ),
            !done
        );
    }
}

#[test]
fn one_picker_for_the_selection_stages_independently_and_hands_off_exactly_once() {
    use peersus_net::folder_picked::Destination;
    let folders = Folders::new(Some("previous tree"));
    let mut photo = file("one", "Portrait.jpg");
    photo.folders = vec!["Party".into()];
    let owner = Owner::new(
        snapshot(vec![photo, file("two", "Portrait.jpg")]),
        folders.platform.clone(),
    );
    let mut host = owner.host(DESK);
    click(&mut host, Role::Button, "Accept");
    until(&mut host, "picker opened", |_| {
        folders.asked.load(Ordering::Acquire) == 1
    });
    assert!(folders.picked.answering("one"));
    owner.quiet();
    folders.picked.answered(Some("chosen tree".into()));
    for id in ["one", "two"] {
        assert!(
            matches!(owner.next(),Command::AcceptTransfer {transfer,directory} if transfer==id && directory==folders.root.path().join(id) && directory.is_dir())
        );
    }
    assert_eq!(folders.asked.load(Ordering::Acquire), 1);
    let path = folders.root.path().join("one/Portrait.jpg");
    owner.change(|next| {
        next.transfers[0].state = TransferState::Complete;
        next.transfers[0].saved_as = Some(path.clone());
        next.transfers[1].state = TransferState::Cancelled;
    });
    until(&mut host, "delivery to a tree", |host| {
        host.app().page == Page::Receive
    });
    let handoff = folders.delivered.recv_timeout(WAIT).unwrap();
    assert_eq!(handoff.transfer, "one");
    assert_eq!(handoff.path, path);
    assert_eq!(handoff.name, "Portrait.jpg");
    assert_eq!(handoff.folders, ["Party"]);
    assert_eq!(handoff.destination, Destination::Tree("chosen tree".into()));
    assert!(!folders.picked.answering("one") && !folders.picked.answering("two"));
    host.app_mut().follow_pictures();
    assert!(folders.delivered.try_recv().is_err());
    folders.picked.delivered("one".into(), false);
    host.frame();
    host.advance(Duration::from_secs(1));
    host.frame();
    assert!(shows(
        &host,
        "A received file could not be put in the folder you chose"
    ));
}

#[test]
fn saved_tree_fallback_and_busy_picker_have_different_results() {
    use peersus_net::folder_picked::Destination;
    for auto in [true, false] {
        let folders = Folders::new(Some("remembered tree"));
        let mut first = snapshot(vec![file("one", "Manual.pdf")]);
        first.settings.auto_save = auto;
        let owner = Owner::new(first, folders.platform.clone());
        let mut host = owner.host(PHONE);
        click(&mut host, Role::Button, "Accept");
        if !auto {
            until(&mut host, "asking despite a saved tree", |_| {
                folders.asked.load(Ordering::Acquire) == 1
            });
            folders.picked.answered(None);
        }
        assert!(matches!(owner.next(),Command::AcceptTransfer{transfer,..} if transfer=="one"));
        let target = folders.picked.destination_for("one");
        if auto {
            assert_eq!(target, Some(Destination::Tree("remembered tree".into())));
            assert_eq!(folders.asked.load(Ordering::Acquire), 0);
        } else {
            assert_eq!(target, Some(Destination::Downloads));
            until(&mut host, "Downloads notice", |host| {
                shows(host, "Download/Peersus")
            });
        }
    }
    let folders = Folders::new(None);
    assert!(folders.picked.opened("another"));
    let owner = Owner::new(
        snapshot(vec![file("one", "Manual.pdf")]),
        folders.platform.clone(),
    );
    let mut host = owner.host(PHONE);
    click(&mut host, Role::Button, "Accept");
    until(&mut host, "busy picker refusal", |host| {
        shows(host, "A folder is being chosen for another file")
    });
    assert!(folders.picked.answering("another"));
    assert_eq!(folders.asked.load(Ordering::Acquire), 0);
    owner.quiet();
}

#[test]
fn platform_actions_are_consumed_once_and_stale_answers_are_not_sent_to_the_owner() {
    let view_once = Arc::new(AtomicBool::new(false));
    let view = view_once.clone();
    let chosen = Arc::new(Mutex::new(vec!["missing".to_owned()]));
    let pressed = chosen.clone();
    let platform = Platform {
        offer_buttons: Some(link::OfferButtons {
            take_view: Arc::new(move || view.swap(false, Ordering::AcqRel)),
            take_accepts: Arc::new(move || std::mem::take(&mut *pressed.lock().unwrap())),
        }),
        ..Default::default()
    };
    let owner = Owner::new(
        snapshot(vec![file("one", "Guide.txt"), text("two", None)]),
        platform,
    );
    let arrivals = Arc::new(WindowArrivals::default());
    let mut app = App::new(owner.session.clone()).unwrap();
    app.arrivals = Some(arrivals.clone());
    let mut host = Headless::new(app, PHONE.0, PHONE.1);
    host.frame();
    host.frame();
    assert!(shows(&host, "Could not accept transfer"));
    assert!(host.find(Role::Switch, "Guide.txt").is_none());
    assert!(!host.needs_frame());
    view_once.store(true, Ordering::Release);
    arrivals.notify();
    assert!(host.needs_frame());
    host.frame();
    assert!(!host.needs_frame());
    assert!(host.find(Role::Switch, "Guide.txt").is_some());
    owner.quiet();
    click(&mut host, Role::Button, "View items");
    chosen.lock().unwrap().push("two".to_owned());
    arrivals.notify();
    assert!(host.needs_frame());
    host.frame();
    host.frame();
    assert!(matches!(owner.next(),Command::AcceptTextTransfer{transfer} if transfer=="two"));
    assert!(host.find(Role::Switch, "Guide.txt").is_none());
    owner.quiet();
}

fn invitation() -> String {
    use iroh::{EndpointAddr, SecretKey};
    peersus_net::invitation::Invitation {
        address: EndpointAddr::new(SecretKey::from([5; 32]).public()),
        capability: [3; 32],
        expires_at: 400,
    }
    .encode()
    .unwrap()
}

#[test]
fn a_raster_is_reused_per_physical_disc_and_preserves_a_compact_invitation() {
    let mut drawn = Drawn::default();
    let code = invitation();
    let original = drawn.of(&code, 384.).unwrap().clone();
    let same = drawn.of(&code, 384.3).unwrap();
    assert_eq!(original.resource().id(), same.resource().id());
    let resized = drawn.of(&code, 600.).unwrap().clone();
    assert_ne!(original.resource().id(), resized.resource().id());
    let matrix = qrcodegen::QrCode::encode_text(
        &crate::qr::for_disc(&code, 600.),
        qrcodegen::QrCodeEcc::Medium,
    )
    .unwrap();
    let pitch = u32::from(crate::qr::fit(matrix.size(), 600., 0.).unwrap().scale);
    let (width, height) = resized.size();
    assert_eq!(width, height);
    assert_eq!(width % (2 * pitch), 0, "a radius contains whole modules");
    assert!(
        width <= 600 && width + 2 * pitch > 600,
        "largest fitting disc"
    );
    for picture in [original, resized] {
        let side = picture.size().0 as usize;
        let pixels = picture.resource().bytes();
        assert_eq!(pixels[3], 0, "the corners of the disc must be transparent");
        let luma: Vec<_> = pixels
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| if p[3] == 0 { 255 } else { p[1] })
            .collect();
        assert_eq!(
            crate::qr::invitation_in_frame(&luma, side, side).as_ref(),
            Some(&code)
        );
    }
    let compact = crate::qr::for_disc(&code, 384.);
    assert_ne!(compact, code);
    let owner = Owner::new(snapshot(vec![]), Platform::default());
    let mut host = owner.host(DESK);
    tab(&mut host, "RECEIVE");
    click(&mut host, Role::TextField, "Paste the code");
    host.type_text(&compact);
    key(&mut host, NamedKey::Enter);
    assert!(matches!(owner.next(),Command::JoinInvitation{invitation} if invitation==code));
    assert!(drawn.of(&"x".repeat(8000), 384.).is_none());
}

struct Camera {
    platform: Platform,
    opened: mpsc::Receiver<crate::scanner::Scanner>,
    closes: Arc<AtomicUsize>,
    refused: Arc<AtomicBool>,
}

impl Camera {
    fn new() -> Self {
        let (send, opened) = mpsc::channel();
        let closes = Arc::new(AtomicUsize::new(0));
        let on_close = closes.clone();
        let refused = Arc::new(AtomicBool::new(false));
        let take = refused.clone();
        let platform = Platform {
            camera: Some(link::CameraControl {
                open: Arc::new(move |scanner| send.send(scanner).unwrap()),
                close: Arc::new(move || {
                    on_close.fetch_add(1, Ordering::AcqRel);
                }),
                refused: Arc::new(move || take.swap(false, Ordering::AcqRel)),
                turns: Arc::new(|| 1),
            }),
            ..Default::default()
        };
        Self {
            platform,
            opened,
            closes,
            refused,
        }
    }

    fn start(&self, host: &mut Host) -> crate::scanner::Scanner {
        let scan = host
            .find(Role::Button, "SCAN")
            .expect("available scanner")
            .target;
        let stops = host.scene().controls().count();
        for _ in 0..=stops {
            if host.scene().feedback.focused == scan {
                break;
            }
            key(host, NamedKey::Tab);
        }
        assert_eq!(host.scene().feedback.focused, scan);
        key(host, NamedKey::Enter);
        self.opened.recv_timeout(WAIT).unwrap()
    }
}

fn surface(host: &Host) -> Option<&xen::Surface> {
    host.scene().primitives.iter().find_map(|p| match p {
        Primitive::Surface { surface, .. } => Some(surface),
        _ => None,
    })
}

fn submit_code(scanner: &crate::scanner::Scanner, code: &str, at: Instant) {
    let raster = crate::qr::raster(code).unwrap();
    let side = raster.side as usize;
    let luma = raster
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| p[1])
        .collect();
    scanner.submit(
        crate::scanner::Frame {
            width: side,
            height: side,
            luma,
            colour: None,
        },
        at,
    );
}

#[test]
fn camera_permission_is_retryable_and_leaving_or_stopping_withdraws_pending_results() {
    for size in SIZES {
        let camera = Camera::new();
        let owner = Owner::new(snapshot(vec![]), camera.platform.clone());
        let mut host = owner.host(size);
        tab(&mut host, "RECEIVE");
        assert!(shows(&host, "tap to open the camera"));
        capture(&mut host, "receive-scan", size);
        let pending = camera.start(&mut host);
        assert!(shows(&host, "starting the camera"));
        capture(&mut host, "receive-starting", size);
        camera.refused.store(true, Ordering::Release);
        until(&mut host, "camera refusal", |host| shows(host, "NO CAMERA"));
        assert!(pending.is_over());
        assert_eq!(camera.closes.load(Ordering::Acquire), 1);
        capture(&mut host, "receive-refused", size);
        let scanner = camera.start(&mut host);
        let now = Instant::now();
        // Turning a picture whose left half is dark once clockwise makes the top half dark.
        let frame: Vec<_> = (0..128 * 128)
            .map(|index| if index % 128 < 64 { 48 } else { 194 })
            .collect();
        scanner.frame(&frame, 128, 128, now);
        until(&mut host, "camera picture", |host| surface(host).is_some());
        let preview = surface(&host).unwrap();
        let id = preview.id();
        let side = preview.size().0 as usize;
        let sample = |row: usize| preview.bytes()[(row * side + side / 2) * 4];
        assert_eq!((sample(side / 4), sample(side * 3 / 4)), (48, 194));
        assert_eq!(preview.bytes()[3], 0);
        assert!(host.find(Role::Button, "SCAN").is_none());
        submit_code(&scanner, "not an invitation", now + Duration::from_secs(1));
        until(&mut host, "unreadable code corner markers", |host| {
            host.scene().primitives.iter().filter(|p|matches!(p,Primitive::Quad{rect,color,..} if rect.w==8. && *color==ink(host.app().palette().good))).count()>=3
        });
        assert_eq!(
            surface(&host).unwrap().id(),
            id,
            "a new frame must not create another texture"
        );
        owner.quiet();
        capture(&mut host, "receive-preview", size);
        click(&mut host, Role::Button, "Stop");
        assert!(scanner.is_over() && surface(&host).is_none());
        submit_code(&scanner, "PEERSUS:1:AAAA", now + Duration::from_secs(2));
        let third = camera.start(&mut host);
        tab(&mut host, "PEERS");
        assert!(third.is_over());
        assert_eq!(camera.closes.load(Ordering::Acquire), 3);
        owner.quiet();
    }
}

#[test]
fn a_real_code_read_from_the_other_window_joins_once_and_closes_the_camera() {
    for size in SIZES {
        let other = Owner::new(snapshot(vec![]), Platform::default());
        let mut sender = other.host(size);
        tab(&mut sender, "PEERS");
        click(&mut sender, Role::Button, "Add device");
        until(&mut sender, "paired-device QR", |host| {
            host.find(Role::Image, "Invitation code").is_some()
        });
        capture(&mut sender, "receive-source-qr", size);
        let luma = sender
            .pixels()
            .iter()
            .map(|pixel| (pixel >> 8) as u8)
            .collect();
        let camera = Camera::new();
        let owner = Owner::new(snapshot(vec![]), camera.platform.clone());
        let mut host = owner.host(size);
        tab(&mut host, "RECEIVE");
        let scanner = camera.start(&mut host);
        scanner.submit(
            crate::scanner::Frame {
                width: size.0 as usize,
                height: size.1 as usize,
                luma,
                colour: None,
            },
            Instant::now(),
        );
        until(&mut host, "camera invitation", |host| {
            scanner.is_over() && host.find(Role::Button, "SCAN").is_some()
        });
        assert!(
            matches!(owner.next(),Command::JoinInvitation{invitation} if invitation == format!("peersus:1:{}","ab13".repeat(32)))
        );
        assert!(surface(&host).is_none());
        assert_eq!(camera.closes.load(Ordering::Acquire), 1);
        host.frame();
        host.frame();
        owner.quiet();
    }
}

#[test]
fn zoomed_scanners_use_a_round_hit_and_scroll_in_layout_pixels() {
    for tab_name in ["PEERS", "RECEIVE"] {
        let camera = Camera::new();
        let mut first = snapshot(vec![]);
        first.settings.scale = 2.;
        let owner = Owner::new(first, camera.platform.clone());
        let mut host = owner.host((840, 1360));
        tab(&mut host, tab_name);
        if tab_name == "PEERS" {
            click(&mut host, Role::Button, "Connect");
        }
        assert_eq!(host.scene().ui_scale, 2.);
        let disc = host.find(Role::Button, "SCAN").unwrap().bounds;
        let finger = Pointer::Touch(4);
        let (x, y) = (disc.x + disc.w / 2., disc.y + disc.h / 2.);
        host.press(finger, disc.x + 1., disc.y + 1.);
        host.advance(Duration::from_millis(100));
        host.release(finger, disc.x + 1., disc.y + 1.);
        host.frame();
        host.press(finger, x, y);
        host.move_to(finger, x, y - 25.);
        host.advance(Duration::from_millis(100));
        host.release(finger, x, y - 25.);
        host.frame();
        assert!(camera.opened.try_recv().is_err());
        let scrolled = host.find(Role::Button, "SCAN").unwrap().bounds;
        assert!(
            (disc.y - scrolled.y - 25.).abs() < 0.1,
            "{tab_name}: {disc:?} -> {scrolled:?}"
        );
        host.press(finger, x, y - 25.);
        host.advance(Duration::from_millis(view::MIN_TOUCH_MS));
        host.release(finger, x, y - 25.);
        host.frame();
        assert!(camera.opened.try_recv().is_ok(), "{tab_name}");
    }
}

#[test]
fn a_corner_or_drag_on_the_scanner_is_not_a_press() {
    let camera = Camera::new();
    let owner = Owner::new(snapshot(vec![]), camera.platform.clone());
    let mut host = owner.host(PHONE);
    tab(&mut host, "RECEIVE");
    let bounds = host.find(Role::Button, "SCAN").unwrap().bounds;
    let finger = Pointer::Touch(4);
    let (x, y) = (bounds.x + bounds.w / 2., bounds.y + bounds.h / 2.);
    host.press(finger, bounds.x + 1., bounds.y + 1.);
    host.advance(Duration::from_millis(100));
    host.release(finger, bounds.x + 1., bounds.y + 1.);
    host.frame();
    host.press(finger, x, y);
    host.move_to(finger, x, y - 80.);
    host.advance(Duration::from_millis(100));
    host.release(finger, x, y);
    host.frame();
    assert!(camera.opened.try_recv().is_err());
    assert!(host.find(Role::Button, "SCAN").is_some());
    for (held, accepted) in [(view::MIN_TOUCH_MS - 1, false), (view::MIN_TOUCH_MS, true)] {
        host.press(finger, x, y);
        host.advance(Duration::from_millis(held));
        host.release(finger, x, y);
        host.frame();
        assert_eq!(camera.opened.try_recv().is_ok(), accepted);
    }
}

#[test]
fn a_clipboard_refusal_is_not_reported_as_a_copy() {
    assert_eq!(
        actions::copy_result(false),
        Err("Could not write to the clipboard")
    );
}

#[test]
fn text_offer_is_not_the_receipt_and_dismissal_preserves_its_history() {
    for size in SIZES {
        let (open, opened) = mpsc::channel();
        let platform = Platform {
            open_url: Some(link::UrlOpener(Arc::new(move |url| {
                open.send(url.to_owned()).unwrap();
                false
            }))),
            ..Default::default()
        };
        let owner = Owner::new(snapshot(vec![text("link", None)]), platform);
        let mut host = owner.host(size);
        assert!(xen::clipboard::write("before the offer"));
        assert!(shows(&host, "Studio laptop wants to send you text"));
        assert!(!host.app().receive.modal());
        assert!(host.find(Role::Button, "Open").is_none());
        capture(&mut host, "receive-text-offer", size);
        click(&mut host, Role::Button, "Accept");
        assert!(matches!(owner.next(),Command::AcceptTextTransfer{transfer} if transfer=="link"));
        let raw = " \thttps://example.test/notes\n";
        owner.change(|next| next.transfers[0] = text("link", Some(raw)));
        until(&mut host, "receipt opens", |host| {
            host.app().receive.modal()
        });
        assert_eq!(
            host.app().page,
            Page::Send,
            "a text must not trigger the file jump"
        );
        assert!(host.find(Role::Dialog, "Text from Studio laptop").is_some());
        assert!(host.find(Role::Button, "Copy").is_some());
        assert!(!host.click_on(Role::Tab, "RECEIVE"));
        assert!(
            !host
                .scene()
                .described()
                .iter()
                .any(|r| host.scene().name(r).contains("example.test"))
        );
        assert!(opened.try_recv().is_err());
        assert!(shows(&host, "     https://example.test/notes"));
        capture(&mut host, "receive-link", size);
        click(&mut host, Role::Button, "Open");
        assert_eq!(
            opened.recv_timeout(WAIT).unwrap(),
            "https://example.test/notes"
        );
        until(&mut host, "opener refusal", |host| {
            shows(host, "Could not open the link.")
        });
        capture(&mut host, "receive-link-refused", size);
        assert_eq!(xen::clipboard::read().as_deref(), Some("before the offer"));
        click(&mut host, Role::Button, "Copy");
        assert_eq!(xen::clipboard::read().as_deref(), Some(raw));
        assert!(shows(&host, "Text copied."));
        capture(&mut host, "receive-copied", size);
        click(&mut host, Role::Button, "Close");
        assert!(matches!(owner.next(),Command::DismissReceivedText{transfer} if transfer=="link"));
        owner.change(|next| {
            let TransferItem::Text {
                received: Some(receipt),
            } = &mut next.transfers[0].item
            else {
                panic!("missing verified text")
            };
            receipt.dismissed = true;
        });
        until(&mut host, "receipt closed", |host| {
            !host.app().receive.modal()
        });
        assert_eq!(
            host.app().view.as_ref().unwrap().transfers[0]
                .received_text()
                .unwrap()
                .text
                .as_str(),
            raw
        );
        assert!(opened.try_recv().is_err());
        owner.quiet();
    }
}

#[test]
fn a_receipt_returns_from_the_owner_without_inheriting_a_pre_restart_press() {
    let owner = Owner::new(
        snapshot(vec![text("receipt", Some("Keep me"))]),
        Platform::default(),
    );
    let mut host = owner.host(DESK);
    let old = host.find(Role::Button, "Close").unwrap().target.unwrap();
    host.app_mut().receive.owner_stopped();
    assert!(!host.app().receive.modal());
    host.app_mut().follow_pictures();
    host.frame();
    assert!(shows(&host, "Keep me"));
    assert!(!host.app_mut().event(old, Event::Press));
    owner.quiet();
    click(&mut host, Role::Button, "Close");
    assert!(
        matches!(owner.next(), Command::DismissReceivedText { transfer } if transfer == "receipt")
    );
}

#[test]
fn only_the_oldest_undismissed_receipt_owns_the_keyboard_and_the_whole_text_scrolls() {
    for size in SIZES {
        let owner = Owner::new(snapshot(Vec::new()), Platform::default());
        let mut host = owner.host(size);
        tab(&mut host, "RECEIVE");
        click(&mut host, Role::TextField, "Paste the code");
        assert!(host.app_mut().editor().is_some());
        let body = format!(
            "First line\n{}\nLast line",
            "A line of text from the other device.\n".repeat(800)
        );
        let first = text("first", Some(&body));
        let mut second = text("second", Some("Not a link: https://example.test/"));
        second.peer_name = None;
        let mut sent = text("sent", Some("Never show outgoing text"));
        sent.incoming = false;
        owner.change(|next| next.transfers = vec![sent, first, second]);
        until(&mut host, "arrival over the field", |host| {
            host.app().receive.modal()
        });
        assert!(host.app_mut().editor().is_none());
        assert!(shows(&host, "First line") && !shows(&host, "Last line"));
        assert!(host.find(Role::Button, "Open").is_none());
        let old = host.find(Role::Button, "Close").unwrap().target.unwrap();
        let body = host.find(Role::Text, "Text").unwrap().bounds;
        let lane = host.find(Role::Slider, "Position").unwrap().bounds;
        assert_eq!(lane.intersect(body), lane);
        host.click(lane.x + lane.w / 2., lane.y + lane.h - 10.);
        host.frame();
        assert!(!shows(&host, "First line") && host.app().receive.modal());
        host.wheel(body.x + 5., body.y + 5., Scroll::End);
        host.frame();
        assert!(shows(&host, "Last line") && !shows(&host, "First line"));
        assert!(crate::native::tests::thumb(&host, lane).is_some());
        assert_eq!(host.app().receive.page.code.text(), "");
        capture(&mut host, "receive-text-scroll", size);
        key(&mut host, NamedKey::Escape);
        assert!(matches!(owner.next(),Command::DismissReceivedText{transfer} if transfer=="first"));
        owner.change(|next| {
            next.transfers.remove(1);
        });
        until(&mut host, "next receipt", |host| {
            host.find(Role::Dialog, "Text from another device")
                .is_some()
        });
        assert!(!host.app_mut().event(old, Event::Press));
        assert!(host.find(Role::Button, "Open").is_none());
        assert!(shows(&host, "Not a link:"));
        capture(&mut host, "receive-text", size);
        key(&mut host, NamedKey::GoBack);
        assert!(
            matches!(owner.next(),Command::DismissReceivedText{transfer} if transfer=="second")
        );
        owner.quiet();
    }
}

#[test]
fn without_an_owner_the_receipt_neither_opens_links_nor_writes_the_clipboard() {
    let mut host = viewing(
        View::of(&snapshot(vec![text("one", Some("https://example.test/"))])),
        DESK,
    );
    for label in ["Open", "Copy"] {
        click(&mut host, Role::Button, label);
        assert!(shows(&host, link::READ_ONLY));
    }
}

#[cfg(target_os = "linux")]
fn panel_shot(host: &mut Headless<panel::Panel>, size: (u32, u32)) {
    let Some(dir) = std::env::var_os("PEERSUS_XEN_SHOTS") else {
        return;
    };
    let name = if size == DESK {
        "receive-panel.png"
    } else {
        "receive-panel-phone.png"
    };
    let rgba: Vec<_> = host
        .pixels()
        .iter()
        .flat_map(|pixel| [(pixel >> 16) as u8, (pixel >> 8) as u8, *pixel as u8, 255])
        .collect();
    image::save_buffer(
        std::path::Path::new(&dir).join(name),
        &rgba,
        size.0,
        size.1,
        image::ExtendedColorType::Rgba8,
    )
    .unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn a_scrollbar_drag_in_the_detached_panel_neither_carries_it_nor_answers_a_card() {
    let mut first = snapshot(vec![]);
    first.notifications = (1..=3)
        .map(|i| {
            posted(
                i,
                &format!("Card {i}: {}", "A line of details. ".repeat(26)),
                Reach::Outside,
            )
        })
        .collect();
    let owner = Owner::new(first, Platform::default());
    let mut host = Headless::new(panel::Panel::new(owner.session.clone()).unwrap(), 400, 310);
    host.frame();
    let bar = |host: &Headless<panel::Panel>| host.find(Role::Slider, "Position").unwrap();
    let lane = bar(&host).bounds;
    let x = lane.x + 10.;
    host.wheel(x, lane.y + 10., Scroll::End);
    host.frame();
    assert!(matches!(bar(&host).value, Value::Number {value, max, ..} if value == max && max > 0.));
    host.press(Pointer::Mouse, x, lane.y + lane.h - 12.);
    host.move_to(Pointer::Mouse, x, lane.y);
    host.release(Pointer::Mouse, x, lane.y);
    host.frame();
    assert!(matches!(bar(&host).value, Value::Number { value: 0., .. }));
    owner.quiet();
}

#[cfg(target_os = "linux")]
#[test]
fn the_detached_panel_shares_offers_and_only_outside_notifications_and_a_carry_is_not_a_tap() {
    for size in SIZES {
        let mut first = snapshot(vec![file("one", "Notes.md"), file("two", "Notes.pdf")]);
        first
            .notifications
            .push(posted(5, "Internal only", Reach::Inside));
        first
            .notifications
            .push(posted(6, "Presentation ready", Reach::Outside));
        let owner = Owner::new(first, Platform::default());
        let mut host = Headless::new(
            panel::Panel::new(owner.session.clone()).unwrap(),
            size.0,
            size.1,
        );
        host.frame();
        assert!(!shows(&host, "Internal only"));
        assert!(shows(&host, "Presentation ready"));
        assert_eq!(host.app().caption_height(), Some(0.));
        assert_eq!(host.scene().window_outline_radii(), Some(16.0.into()));
        for (maximized, fullscreen) in [(true, false), (false, true), (false, false)] {
            let mut state = xen::WindowState::default();
            state.scale = 1.;
            state.maximized = maximized;
            state.fullscreen = fullscreen;
            host.window(state);
            host.frame();
            assert_eq!(
                host.scene().window_outline_radii(),
                (!(maximized || fullscreen)).then(|| 16.0.into())
            );
        }
        click(&mut host, Role::Button, "View files");
        click(&mut host, Role::Switch, "Notes.pdf");
        let control = host.find(Role::Button, "Accept").unwrap().bounds;
        let x = control.x + 10.;
        let y = control.y + 10.;
        host.press(Pointer::Mouse, x, y);
        host.move_to(Pointer::Mouse, x - 8., y);
        host.release(Pointer::Mouse, x, y);
        host.frame();
        owner.quiet();
        assert_eq!(
            host.find(Role::Switch, "Notes.pdf").unwrap().value,
            Value::On(false)
        );
        panel_shot(&mut host, size);
        click(&mut host, Role::Button, "Read 6");
        assert!(
            matches!(owner.next(),Command::AnswerNotification{id:6,button:Some(button)} if button=="read")
        );
        let open = host
            .find(Role::Button, "Presentation ready")
            .unwrap()
            .bounds;
        host.click(open.x + 20., open.y + 15.);
        host.frame();
        assert!(matches!(owner.next(), Command::OpenNotification { id: 6 }));
        click(&mut host, Role::Button, "Close");
        assert!(matches!(
            owner.next(),
            Command::AnswerNotification {
                id: 6,
                button: None
            }
        ));
        owner.change(|next| {
            next.notifications.clear();
            next.transfers[0].state = TransferState::Cancelled;
        });
        until(&mut host, "panel updates", |host| {
            host.find(Role::Button, "View files").is_none()
        });
        assert!(!shows(&host, "Presentation ready"));
        click(&mut host, Role::Button, "Cancel");
        assert!(matches!(owner.next(),Command::CancelTransfer {transfer} if transfer=="two"));
        owner.quiet();
    }
}
