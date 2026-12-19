//! Reuse the contributed-page and private-action fixtures as declarations, not UI
//! snapshots. The guest publishes its own trees over the owner's actual control link.
use super::{Device, Registry, devices};
use crate::native::{contributed::tests as fixture, manage::tests::action_plugin, tests::named};
use peersus_api::{
    contributions::{ActionInput, Kind, Scope, Setting},
    elements::{self, Event},
    manifest::Import,
    message::{self, Delivery, Operation, Outcome},
};
use peersus_app::{plugin_agreements, plugin_host::PluginSpec};
use peersus_core::model::{ActionFailure, PluginStatus};
use peersus_plugin::{
    frame,
    hub::HOST,
    link::Hello,
    supervisor::{Bootstrap, Launcher, Lifecycle},
    transport,
};
use serde_json::{Value as Json, json};
use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, mpsc},
    time::Duration,
};
use xen::{KeyValue, Keystroke, NamedKey, Role, Scroll, Value};

const PAGES: &str = "peersus.pages";
const MAIN: &str = "panel-main";
const OPTION: &str = "Show page in navigation";
const PLACE: &str = "Place page";

enum Observed {
    Connected,
    Answered(String),
    Cancelled,
    Closed,
}

struct Guest(mpsc::Sender<Observed>);
struct Worker(tokio::task::JoinHandle<()>, mpsc::Sender<Observed>);

impl Launcher for Guest {
    fn launch(&self, boot: Bootstrap) -> std::io::Result<Box<dyn Lifecycle>> {
        Ok(Box::new(Worker(
            tokio::spawn(serve(boot, self.0.clone())),
            self.0.clone(),
        )))
    }
}

impl Lifecycle for Worker {
    fn wait(&mut self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(async move {
            let _ = (&mut self.0).await;
        })
    }

    fn stop(&mut self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        self.0.abort();
        self.wait()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.0.abort();
        // A supervisor stop aborts the task before it can witness EOF itself.
        let _ = self.1.send(Observed::Closed);
    }
}

fn page(revision: u32) -> Json {
    json!({"k":"column","children":[
        {"k":"text", "text":format!("Page revision {revision}")},
        {"k":"button", "id":"next", "label":"Advance"},
        {"k":"button", "id":"unknown", "label":"Unknown node"},
        {"k":"button", "id":"oversize", "label":"Oversized reply"}
    ]})
}

async fn serve(boot: Bootstrap, seen: mpsc::Sender<Observed>) {
    let mut stream = transport::connect(&boot.socket).await.unwrap();
    let hello = Hello { token: boot.token };
    frame::write(&mut stream, &hello, frame::CONTROL_LIMIT)
        .await
        .unwrap();
    seen.send(Observed::Connected).unwrap();
    let mut revision = 0;
    let mut oversized = None;
    while let Ok(delivery) = frame::read::<Delivery>(&mut stream, frame::CONTROL_LIMIT).await {
        if let Delivery::Cancelled { ticket } = delivery
            && oversized == Some(ticket)
        {
            oversized = None;
            seen.send(Observed::Cancelled).unwrap();
            continue;
        }
        let Delivery::Call {
            ticket, mut args, ..
        } = delivery
        else {
            continue;
        };
        let event: Event = serde_json::from_value(args["event"].take()).expect("page event");
        let value = match (args["page"].as_str(), &event) {
            (Some(fixture::PAGE), Event::Open) => json!({"k":"button","id":"place","label":PLACE}),
            (Some(fixture::PAGE), Event::Press { id }) if id == "place" => {
                // Only an explicit user toggle lets the extension place this copy.
                let request = Operation::Call {
                    id: 1,
                    provider: HOST.into(),
                    service: PAGES.into(),
                    version: 1,
                    method: "set".into(),
                    args: json!({"pages":[{"id":MAIN,"page":fixture::PAGE,"placement":"primary"}]}),
                    timeout_ms: 5000,
                };
                frame::write(&mut stream, &request, frame::CONTROL_LIMIT)
                    .await
                    .unwrap();
                assert!(matches!(
                    frame::read::<Delivery>(&mut stream, frame::CONTROL_LIMIT).await,
                    Ok(Delivery::Result {
                        id: 1,
                        result: Outcome::Ok { .. }
                    })
                ));
                json!({"k":"text","text":"Page added"})
            }
            (Some(MAIN), Event::Open) => page(revision),
            (Some(MAIN), Event::Press { id }) if id == "next" => {
                revision += 1;
                page(revision)
            }
            (Some(MAIN), Event::Press { id }) if id == "unknown" => {
                json!({"k":"unknown_fixture_kind", "text":"Untrusted replacement"})
            }
            (Some(MAIN), Event::Press { id }) if id == "oversize" => {
                // A legal tree larger than the broker's payload budget but still a
                // writable frame: the real broker, not the fixture, must refuse it.
                let line = json!({"k":"text","text":"x".repeat(elements::MAX_TEXT)});
                let children = vec![line; message::MAX_PAYLOAD / elements::MAX_TEXT + 1];
                let tree = json!({"k":"column", "children":children});
                assert!(elements::Node::parse(&tree).is_ok() && !message::bounded(&tree));
                oversized = Some(ticket);
                tree
            }
            _ => panic!("unexpected guest operation"),
        };
        let reply = Operation::Reply {
            ticket,
            result: Outcome::ok(value),
        };
        frame::write(&mut stream, &reply, frame::CONTROL_LIMIT)
            .await
            .unwrap();
        if let Event::Press { id } = event {
            seen.send(Observed::Answered(id)).unwrap();
        }
    }
}

fn installed() -> (Device, mpsc::Receiver<Observed>) {
    let root = tempfile::tempdir().unwrap();
    let name = "Atlas";
    let data = root.path().join(name);
    std::fs::create_dir(&data).unwrap();
    let mut manifest = action_plugin(ActionInput::SecretText, false, false).manifest;
    let mut declared = fixture::snapshot(fixture::node(page(0))).plugins.remove(0);
    let mut page = declared.manifest.contributions.pages.remove(0);
    page.source = Some(manifest.contributions.actions[0].target.clone());
    manifest.contributions.pages.push(page);
    manifest.exports[0].consumers.insert(HOST.into());
    manifest.contributions.settings.push(Setting {
        id: MAIN.into(),
        label: OPTION.into(),
        scope: Scope::Global,
        kind: Kind::Toggle { default: false },
        help: None,
        public_read: None,
        platforms: vec![],
    });
    manifest.imports.push(Import {
        provider: HOST.into(),
        service: PAGES.into(),
        version: 1,
        methods: ["set".into()].into(),
        events: Default::default(),
    });
    // The preinstalled fixture includes its synthetic licence and notice in this
    // device's private ledger. No package is downloaded or approved on the desktop.
    let plugin = declared.id;
    let digest = peersus_core::agreements::digest(manifest.agreements.as_ref().unwrap());
    plugin_agreements::accept(&data, plugin.as_str(), &digest, 1).unwrap();
    let mut registry = Registry::default();
    registry
        .register(PluginSpec {
            id: plugin.clone(),
            manifest,
            program: None,
            arguments: vec![],
            restart_policy: None,
            languages: Default::default(),
        })
        .unwrap();
    let (send, seen) = mpsc::channel();
    let mut device = Device::start(
        name,
        root,
        iroh::SecretKey::generate(),
        registry,
        move |owner| owner.with_launcher(plugin, Arc::new(Guest(send))),
    );
    device.wait("fixture running", |d| {
        d.snapshot()
            .plugins
            .iter()
            .any(|p| p.id == fixture::plugin() && p.agreed && p.status == PluginStatus::Running)
    });
    assert!(matches!(
        seen.recv_timeout(Duration::from_secs(10)),
        Ok(Observed::Connected)
    ));
    (device, seen)
}

#[test]
fn no_extension_means_only_application_tabs_and_empty_installed_and_permission_lists() {
    let [mut device] = devices(["Atlas"]);
    assert_eq!(
        named(&device.window, Role::Tab),
        ["SEND", "RECEIVE", "PEERS", "TRANSFERS"]
    );
    device.settings();
    device.tab("Extensions");
    assert!(device.shows("No plugins installed."));
    device.tab("Permissions");
    assert!(device.shows("No plugins installed, so nothing to allow."));
}

#[test]
fn the_real_guest_answers_window_input_and_bad_replies_do_not_replace_its_page() {
    let (mut device, seen) = installed();
    assert!(!device.has(Role::Tab, "Studio"));
    device.settings();
    device.tab("Extensions");
    device.wait("embedded fixture", |d| d.has(Role::Button, PLACE));
    device.press(Role::Switch, OPTION);
    device.wait("enabled page option", |d| {
        d.window
            .find(Role::Switch, OPTION)
            .is_some_and(|r| r.value == Value::On(true))
    });
    // Saving a guest setting restarts that guest. The old process can still
    // answer during its shutdown grace period: its visible controls are not a
    // readiness signal for the replacement. Observe both lifetime boundaries.
    assert!(matches!(
        seen.recv_timeout(Duration::from_secs(10)),
        Ok(Observed::Closed)
    ));
    assert!(matches!(
        seen.recv_timeout(Duration::from_secs(10)),
        Ok(Observed::Connected)
    ));
    device.wheel((Role::Switch, OPTION), Scroll::End);
    device.wait("page control after option change", |d| {
        d.has(Role::Button, PLACE)
    });
    let press = |device: &mut Device, label: &str, id: &str| {
        device.press(Role::Button, label);
        device.wait("guest received press and replied", |_| {
            match seen.try_recv() {
                Ok(Observed::Answered(got)) => {
                    assert_eq!(got, id);
                    true
                }
                Ok(_) => panic!("guest lost its call before replying"),
                Err(mpsc::TryRecvError::Empty) => false,
                Err(mpsc::TryRecvError::Disconnected) => panic!("guest stopped before replying"),
            }
        });
    };
    press(&mut device, PLACE, "place");
    device.wait("contributed tab", |d| {
        d.has(Role::Tab, "Studio") && d.shows("Page added")
    });
    device.tab("Studio");
    device.wait("page open", |d| d.shows("Page revision 0"));
    press(&mut device, "Advance", "next");
    device.wait("guest response", |d| d.shows("Page revision 1"));
    let valid = device.snapshot().page_views.clone();
    press(&mut device, "Unknown node", "unknown");
    // The next event reaches the guest only once the owner has consumed the bad
    // reply. An unparseable tree is dropped silently at that boundary.
    press(&mut device, "Oversized reply", "oversize");
    assert!(device.shows("Page revision 1") && !device.shows("Untrusted replacement"));
    assert!(device.snapshot().page_views == valid);
    device.tab("PEERS");
    assert!(device.has(Role::Button, "Add device"));
    // Check the retained notification, not a few frames of a fading toast. A busy
    // renderer can skip the entire transition without losing the owner's answer.
    let bell = |d: &Device| {
        named(&d.window, Role::Button)
            .into_iter()
            .find(|name| name.starts_with("Notifications: "))
    };
    // Only the rejected reply's ticket may expire. Stopping the guest is not
    // success: it must answer another real press afterwards.
    assert!(matches!(
        seen.recv_timeout(Duration::from_secs(15)),
        Ok(Observed::Cancelled)
    ));
    let reason = ActionFailure::TimedOut;
    device.wait("retained guest failure and notification button", |d| {
        bell(d).is_some()
            && d.snapshot()
                .kept
                .iter()
                .any(|n| n.text.ends_with(reason.notice()))
    });
    device.press(Role::Button, &bell(&device).unwrap());
    super::rest(&mut device.window);
    assert!(device.has(Role::List, "Notifications"));
    assert!(
        device.has(Role::ListItem, reason.notice()),
        "retained {reason:?} missing from the opened notification list ({} rows)",
        named(&device.window, Role::ListItem).len()
    );
    device.key(Keystroke::new(KeyValue::Named(NamedKey::Escape)));
    super::rest(&mut device.window);
    device.activate(Role::Tab, "TRANSFERS");
    assert!(device.has(Role::TextField, "Search transfers"));
    assert!(device.snapshot().page_views == valid);
    device.activate(Role::Tab, "Studio");
    press(&mut device, "Advance", "next");
    device.wait("guest still usable", |d| d.shows("Page revision 2"));
}

#[test]
fn private_text_cannot_escape_through_descriptions_copy_or_cut() {
    let (mut device, _seen) = installed();
    device.settings();
    device.tab("Device");
    // Establish that the same shortcut really copies from an ordinary field.
    device.press(Role::TextField, "Device name");
    device.shortcut("a");
    device.shortcut("c");
    assert!(xen::clipboard::read().as_deref() == Some(device.name));
    device.tab("Extensions");
    device.wait("guest controls", |d| d.has(Role::Button, PLACE));
    let private = "Run operation";
    if !device.has(Role::TextField, private) {
        device.wheel((Role::Switch, OPTION), Scroll::End);
    }
    device.press(Role::TextField, private);
    let draft = "synthetic private draft";
    device.type_text(draft);
    assert!(
        device.shows(draft),
        "the focused private field received no text"
    );
    let protected = |d: &Device| {
        let scene = d.window.scene();
        assert!(
            scene
                .described()
                .iter()
                .all(|r| !scene.name(r).contains(draft))
        );
        assert!(xen::clipboard::read().as_deref() == Some(d.name));
    };
    protected(&device);
    for key in ["c", "x"] {
        device.shortcut("a");
        device.shortcut(key);
        protected(&device);
    }
    device.window.focus(false);
    device.window.frame();
    protected(&device);
    assert!(!device.shows(draft) && device.shows("••••••"));
}
