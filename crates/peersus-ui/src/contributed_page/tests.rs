use crate::{
    contributed_page::{Avatars, Elements},
    link::{Platform as LinkPlatform, Session},
};
use freya::prelude::*;
use freya_testing::TestingRunner;
use peersus_api::{
    canvas::{self, FrameHeader, FrameLayout},
    contributions::MediaClass,
    elements::{Event, Node, PointerPhase},
    manifest::{Import, Manifest},
    message::{Delivery, Operation, Outcome},
    permission::Permission,
};
use peersus_app::{
    desktop_services::DesktopServices,
    platform_services::{FILES_CAPABILITY, FILES_SERVICE},
    plugin_host::{PluginSpec, Registry},
    runtime::Runtime,
};
use peersus_core::{config::NetworkSettings, model::Command, plugins::PluginId};
use peersus_net::{
    grants::StandaloneGrants, history::History, network_host::NetworkHost, peers::Peers,
    settings::SettingsStore, transport,
};
use peersus_plugin::{
    data::DataHello,
    frame::{self, CONTROL_LIMIT},
    link::Hello,
    supervisor::{Bootstrap, Launcher, Lifecycle},
    transport::Stream,
};
use serde_json::{Value, json};
use std::{
    future::Future,
    io,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
use tokio::io::AsyncWriteExt;

const LIMIT: Duration = Duration::from_millis(750);

fn tree() -> Value {
    json!({"k":"canvas","id":"scene","observe":["size"],
        "style":{"width":{"unit":"px","value":48},"height":{"unit":"px","value":32}}})
}

#[derive(Default)]
struct Audit {
    opened: AtomicUsize,
    input: AtomicUsize,
    stream_failed: AtomicUsize,
}

struct Guest(Arc<Audit>);
struct Running(tokio::task::JoinHandle<io::Result<()>>);
impl Launcher for Guest {
    fn launch(&self, bootstrap: Bootstrap) -> io::Result<Box<dyn Lifecycle>> {
        Ok(Box::new(Running(tokio::spawn(guest(
            bootstrap,
            self.0.clone(),
        )))))
    }
}
impl Lifecycle for Running {
    fn wait(&mut self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(async {
            let _ = (&mut self.0).await;
        })
    }
    fn stop(&mut self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        self.0.abort();
        self.wait()
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn guest(bootstrap: Bootstrap, audit: Arc<Audit>) -> io::Result<()> {
    let mut control = peersus_plugin::transport::connect(&bootstrap.socket).await?;
    frame::write(
        &mut control,
        &Hello {
            token: bootstrap.token.clone(),
        },
        1024,
    )
    .await?;
    // Existing guest contract: Open retires the old writer; the first size opens a new
    // writer and paints promptly. There is no extension timer to hide a missed Open.
    let mut writer = None::<Stream>;
    let mut opening = None;
    let mut serial = 0;
    loop {
        match frame::read::<Delivery>(&mut control, CONTROL_LIMIT).await? {
            Delivery::Call { ticket, args, .. } => {
                let event: Event = serde_json::from_value(args["event"].clone())?;
                let value = match event {
                    Event::Open => {
                        writer = None;
                        opening = None;
                        audit.opened.fetch_add(1, Relaxed);
                        tree()
                    }
                    Event::CanvasSize { .. } if writer.is_none() && opening.is_none() => {
                        serial += 1;
                        opening = Some(serial);
                        frame::write(
                            &mut control,
                            &Operation::Call {
                                id: serial,
                                provider: "host".into(),
                                service: canvas::SERVICE.into(),
                                version: 1,
                                method: canvas::OPEN.into(),
                                args: json!({"page":"demo","canvas":"scene"}),
                                timeout_ms: 500,
                            },
                            CONTROL_LIMIT,
                        )
                        .await?;
                        Value::Null
                    }
                    Event::Pointer { .. } => {
                        audit.input.fetch_add(1, Relaxed);
                        Value::Null
                    }
                    _ => Value::Null,
                };
                frame::write(
                    &mut control,
                    &Operation::Reply {
                        ticket,
                        result: Outcome::ok(value),
                    },
                    CONTROL_LIMIT,
                )
                .await?;
            }
            Delivery::Result {
                id,
                result: Outcome::Ok { value },
            } if opening == Some(id) => {
                let mut stream = peersus_plugin::transport::connect(&bootstrap.data_socket).await?;
                frame::write(
                    &mut stream,
                    &DataHello {
                        token: bootstrap.token.clone(),
                        ticket: 0,
                        claim: value["claim"].as_u64(),
                    },
                    1024,
                )
                .await?;
                let mut wire = [0; canvas::MAX_FRAME_HEADER_BYTES];
                let head = FrameHeader {
                    id: "scene",
                    layout: FrameLayout::tight(1, 1).unwrap(),
                    seq: 1,
                    settled: 0,
                };
                let encoded = head.encode(&mut wire).unwrap();
                let pixels = [60 + 30 * id as u8, 25, 12, 255];
                if stream.write_all(encoded).await.is_err()
                    || stream.write_all(&pixels).await.is_err()
                {
                    audit.stream_failed.fetch_add(1, Relaxed);
                }
                // Leave a further frame in progress: a new Open must be able to retire
                // the old stream even though its reader is waiting for the raster body.
                let head = FrameHeader { seq: 2, ..head };
                let _ = stream.write_all(head.encode(&mut wire).unwrap()).await;
                writer = Some(stream);
                opening = None;
            }
            Delivery::Result { id, .. } if opening == Some(id) => {
                opening = None;
            }
            _ => {}
        }
    }
}

/// An owner of its own in `root`, with `spec` as its one extension, run by the guest `launcher` starts; windows reach it at
/// `socket`. `prepare` attaches what the test's owner has beyond that.
async fn start_owner(
    root: &Path,
    socket: &Path,
    spec: PluginSpec,
    launcher: Arc<dyn Launcher>,
    prepare: impl FnOnce(Runtime) -> Runtime,
) -> peersus_app::runtime::Client {
    let settings = NetworkSettings {
        bind: Some(std::net::Ipv4Addr::LOCALHOST.into()),
        allow_relay: false,
        ..Default::default()
    };
    let endpoint = transport::bind(iroh::SecretKey::generate(), &settings)
        .await
        .unwrap();
    let plugin = spec.id.clone();
    let mut registry = Registry::default();
    registry.register(spec).unwrap();
    let network = NetworkHost::new(
        endpoint,
        "Page fixture".into(),
        Peers::open(root.join("peers.json")).unwrap(),
        History::open(root.join("history.json")).unwrap(),
    );
    let (owner, client) = Runtime::new(
        network,
        StandaloneGrants::open(root.join("grants.json")).unwrap(),
        SettingsStore::open(root.join("settings.json")).unwrap(),
        registry,
        root.join("sockets"),
    )
    .unwrap();
    let listener = tokio::net::UnixListener::bind(socket).unwrap();
    tokio::spawn(peersus_app::ipc::serve(
        listener,
        client.clone(),
        Default::default(),
    ));
    tokio::spawn(prepare(owner.with_launcher(plugin, launcher)).run());
    client
}

/// The canvas template's manifest: one page, `demo`, drawn from elements.
fn page_manifest() -> Manifest {
    let split = peersus_api::package::split(include_bytes!(
        "../../../../templates/canvas-guest/plugin.json"
    ))
    .unwrap();
    serde_json::from_slice(&split.manifest).unwrap()
}

fn spec(plugin: &PluginId, manifest: Manifest) -> PluginSpec {
    PluginSpec {
        id: plugin.clone(),
        manifest,
        program: None,
        arguments: vec![],
        restart_policy: None,
        languages: Default::default(),
    }
}

/// Send `Open` until the owner has started the guest and the guest has answered it.
fn prime(
    runtime: &tokio::runtime::Runtime,
    owner: &peersus_app::runtime::Client,
    open: Command,
    opened: &AtomicUsize,
) {
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                if owner.command(open.clone()).await.is_ok() {
                    while opened.load(Relaxed) == 0 {
                        tokio::time::sleep(Duration::from_millis(2)).await;
                    }
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap()
    });
}

#[test]
fn a_cached_canvas_reopens_after_input_and_quick_switches_without_waiting_for_a_tick() {
    let root = tempfile::tempdir().unwrap();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let audit = Arc::new(Audit::default());
    let plugin = PluginId::new("fixture-canvas").unwrap();
    let socket = root.path().join("owner.sock");
    let owner = runtime.block_on(start_owner(
        root.path(),
        &socket,
        spec(&plugin, page_manifest()),
        Arc::new(Guest(audit.clone())),
        |owner| owner,
    ));
    let send = |event| Command::PageEvent {
        plugin: plugin.clone(),
        page: "demo".into(),
        event,
    };
    prime(&runtime, &owner, send(Event::Open), &audit.opened);
    let session = Session::open_at(socket, LinkPlatform::default(), Some(&owner)).unwrap();
    let link = session.link.as_ref().unwrap().clone();
    let cached = Node::parse(&tree()).unwrap();
    let ui_plugin = plugin.clone();
    let (mut runner, mut shown) = freya_testing::TestingRunner::new(
        move || {
            rect().width(Size::fill()).height(Size::fill()).maybe_child(
                use_consume::<State<bool>>()().then(|| Elements {
                    link: link.clone(),
                    plugin: ui_plugin.clone(),
                    page: "demo".into(),
                    measurement_page: "demo".into(),
                    view: Some(cached.clone()),
                    avatars: Avatars::default(),
                    pictures: crate::shelf::Held(Default::default()),
                    palette: crate::theme::DARK,
                    embedded: false,
                }),
            )
        },
        (48., 32.).into(),
        |runner| runner.provide_root_context(|| State::create(false)),
        1.,
    );
    for cycle in 1..=4 {
        shown.set(true);
        let until = Instant::now() + LIMIT;
        loop {
            runner.poll_n(Duration::from_millis(2), 2);
            let picture = image::load_from_memory(runner.render().as_bytes())
                .unwrap()
                .to_rgba8();
            if picture.get_pixel(16, 16).0 == [60 + 30 * cycle as u8, 25, 12, 255] {
                break;
            }
            assert!(
                Instant::now() < until,
                "showing {cycle} did not draw; Open count={}, write failures={}",
                audit.opened.load(Relaxed),
                audit.stream_failed.load(Relaxed)
            );
        }
        shown.set(false);
        runner.sync_and_update();
        if cycle == 1 {
            runtime.block_on(async {
                owner
                    .command(send(Event::Pointer {
                        id: "scene".into(),
                        phase: PointerPhase::Up,
                        x: 0,
                        y: 0,
                        at: 1,
                    }))
                    .await
                    .unwrap();
                tokio::time::timeout(LIMIT, async {
                    while audit.input.load(Relaxed) == 0 {
                        tokio::time::sleep(Duration::from_millis(2)).await;
                    }
                })
                .await
                .unwrap();
            });
        }
    }
    assert_eq!(
        audit.opened.load(Relaxed),
        5,
        "prime plus exactly one Open per showing"
    );
    assert_eq!(audit.stream_failed.load(Relaxed), 0);
}

fn file_tree() -> Value {
    json!({"k":"box","style":{"height":{"unit":"flex","value":1}},"children":[
        {"k":"text","text":"Conversation"},
        {"k":"box","id":"room","observe":["file"],
            "style":{"width":{"unit":"px","value":0},"height":{"unit":"px","value":0}}}
    ]})
}

/// What the page that takes a file was told of each one: the box, the context that redeems it, and what it is.
#[derive(Default)]
struct Handed {
    opened: AtomicUsize,
    files: Mutex<Vec<(String, u64, MediaClass, String)>>,
}

struct FileGuest(Arc<Handed>);
impl Launcher for FileGuest {
    fn launch(&self, bootstrap: Bootstrap) -> io::Result<Box<dyn Lifecycle>> {
        Ok(Box::new(Running(tokio::spawn(file_guest(
            bootstrap,
            self.0.clone(),
        )))))
    }
}

async fn file_guest(bootstrap: Bootstrap, handed: Arc<Handed>) -> io::Result<()> {
    let mut control = peersus_plugin::transport::connect(&bootstrap.socket).await?;
    frame::write(
        &mut control,
        &Hello {
            token: bootstrap.token.clone(),
        },
        1024,
    )
    .await?;
    loop {
        let Delivery::Call { ticket, args, .. } =
            frame::read::<Delivery>(&mut control, CONTROL_LIMIT).await?
        else {
            continue;
        };
        let value = match serde_json::from_value(args["event"].clone())? {
            Event::Open => {
                handed.opened.fetch_add(1, Relaxed);
                file_tree()
            }
            Event::File {
                id,
                context,
                class,
                mime,
            } => {
                handed
                    .files
                    .lock()
                    .unwrap()
                    .push((id, context, class, mime));
                Value::Null
            }
            _ => Value::Null,
        };
        frame::write(
            &mut control,
            &Operation::Reply {
                ticket,
                result: Outcome::ok(value),
            },
            CONTROL_LIMIT,
        )
        .await?;
    }
}

#[test]
fn a_file_dropped_anywhere_on_a_page_reaches_its_box_that_takes_one_and_a_page_with_none_takes_no_drop()
 {
    let root = tempfile::tempdir().unwrap();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let handed = Arc::new(Handed::default());
    let plugin = PluginId::new("fixture-files").unwrap();
    let socket = root.path().join("owner.sock");
    let mut manifest = page_manifest();
    manifest.imports.push(Import {
        provider: peersus_api::HOST.into(),
        service: FILES_SERVICE.into(),
        version: 1,
        methods: ["selected".into()].into(),
        events: Default::default(),
    });
    let services = DesktopServices::new(root.path().into(), root.path().join("public-approvals"));
    let owner = runtime.block_on(start_owner(
        root.path(),
        &socket,
        spec(&plugin, manifest),
        Arc::new(FileGuest(handed.clone())),
        |owner| owner.with_platform_services(services),
    ));
    let open = Command::PageEvent {
        plugin: plugin.clone(),
        page: "demo".into(),
        event: Event::Open,
    };
    prime(&runtime, &owner, open, &handed.opened);
    runtime
        .block_on(owner.command(Command::Allow {
            plugin: plugin.clone(),
            peer: None,
            permission: Permission::new(peersus_api::HOST, FILES_CAPABILITY).unwrap(),
            on: true,
        }))
        .unwrap();
    let files: Vec<PathBuf> = ["first.png", "second.png"]
        .into_iter()
        .map(|name| {
            let file = root.path().join(name);
            std::fs::write(&file, b"\x89PNG\r\n\x1a\n").unwrap();
            file
        })
        .collect();

    let session = Session::open_at(socket, LinkPlatform::default(), Some(&owner)).unwrap();
    let link = session.link.as_ref().unwrap().clone();
    let plain = Node::parse(
        &json!({"k":"box","style":{"height":{"unit":"flex","value":1}},
        "children":[{"k":"text","text":"Conversation"}]}),
    )
    .unwrap();
    let ui_plugin = plugin.clone();
    let (mut runner, mut view) = TestingRunner::new(
        move || {
            rect()
                .width(Size::fill())
                .height(Size::fill())
                .child(Elements {
                    link: link.clone(),
                    plugin: ui_plugin.clone(),
                    page: "demo".into(),
                    measurement_page: "demo".into(),
                    view: use_consume::<State<Option<Node>>>().read().clone(),
                    avatars: Avatars::default(),
                    pictures: crate::shelf::Held(Default::default()),
                    palette: crate::theme::DARK,
                    embedded: false,
                })
        },
        (300., 200.).into(),
        |runner| runner.provide_root_context(|| State::create(Some(plain))),
        1.,
    );
    runner.poll_n(Duration::from_millis(2), 12);
    // Far from the box that takes the file, which has no size: anywhere on the page.
    const ANYWHERE: (f64, f64) = (150., 150.);
    let received = |runner: &mut TestingRunner, count: usize| {
        let until = Instant::now() + Duration::from_secs(3);
        while handed.files.lock().unwrap().len() < count {
            assert!(Instant::now() < until, "the page was not handed the file");
            runner.poll_n(Duration::from_millis(2), 2);
        }
    };

    // A page with no box that takes a file refuses the drop, as a place where nothing can be dropped does.
    assert!(!crate::headless::drop_files(
        &mut runner,
        ANYWHERE,
        vec![files[0].clone()]
    ));
    view.set(Some(Node::parse(&file_tree()).unwrap()));
    runner.poll_n(Duration::from_millis(2), 12);

    assert!(crate::headless::drop_files(
        &mut runner,
        ANYWHERE,
        vec![files[0].clone()]
    ));
    received(&mut runner, 1);
    // Several at once are not one file: the owner hands the page none of them. The next single one is handed over.
    assert!(crate::headless::drop_files(
        &mut runner,
        ANYWHERE,
        files.clone()
    ));
    assert!(crate::headless::drop_files(
        &mut runner,
        ANYWHERE,
        vec![files[1].clone()]
    ));
    received(&mut runner, 2);
    runner.poll_n(Duration::from_millis(2), 12);
    let handed = handed.files.lock().unwrap();
    assert_eq!(handed.len(), 2, "{handed:?}");
    for (id, context, class, mime) in handed.iter() {
        assert_eq!(
            (id.as_str(), *class, mime.as_str()),
            ("room", MediaClass::Image, "image/png")
        );
        assert_ne!(*context, 0);
    }
    // Each file has a context of its own: one redeems one.
    assert_ne!(handed[0].1, handed[1].1);
}
