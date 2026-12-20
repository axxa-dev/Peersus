//! A temporary guest exercises the real selected-file service; a command alone is not delivery.
#[test]
fn a_press_on_a_destination_hands_the_extension_the_staged_text_as_text_txt() {
    use crate::link::Session;
    use peersus_api::{
        contributions::{Action, ActionInput, MediaClass, Source, default_action_timeout},
        manifest::{Execution, Export, Import, Manifest, Member},
        message::{Delivery, Operation, Outcome},
        permission::Permission,
    };
    use peersus_app::{
        desktop_services::DesktopServices,
        platform_services::{FILES_CAPABILITY, FILES_SERVICE},
        plugin_host::{PluginSpec, Registry},
        runtime::Runtime,
    };
    use peersus_core::{
        model::{ActionState, Command, PluginStatus, TransferText},
        plugins::PluginId,
    };
    use peersus_plugin::{
        frame,
        hub::HOST,
        link::Hello,
        supervisor::{Bootstrap, Launcher, Lifecycle},
        transport,
    };
    use std::{
        future::Future,
        pin::Pin,
        sync::{Arc, mpsc},
        time::Duration,
    };

    // Whitespace at both ends and a character of three bytes: what is read must be exactly these bytes.
    const DRAFT: &str = " see https://example.test/a%20b ★\n";
    const DIGEST: &str = "1a2ffe41fc3eb62d65202310b40302857fe43b77c28ae876a033c8f01cb49d86";
    /// What the extension saw: the arguments its action was called with, and what the owner answered when it asked for the
    /// file those arguments name.
    type Seen = (serde_json::Value, Outcome);

    async fn guest(bootstrap: Bootstrap, report: mpsc::Sender<Seen>) {
        let mut stream = transport::connect(&bootstrap.socket)
            .await
            .expect("the extension connects");
        let hello = Hello {
            token: bootstrap.token,
        };
        frame::write(&mut stream, &hello, frame::CONTROL_LIMIT)
            .await
            .expect("the extension identifies itself");
        while let Ok(delivery) = frame::read::<Delivery>(&mut stream, frame::CONTROL_LIMIT).await {
            let Delivery::Call { ticket, args, .. } = delivery else {
                continue;
            };
            let request = Operation::Call {
                id: 1,
                provider: HOST.into(),
                service: FILES_SERVICE.into(),
                version: 1,
                method: "selected".into(),
                args: serde_json::json!({ "context": args["context"] }),
                timeout_ms: 5_000,
            };
            frame::write(&mut stream, &request, frame::CONTROL_LIMIT)
                .await
                .expect("the extension asks for its file");
            let answer = loop {
                match frame::read::<Delivery>(&mut stream, frame::CONTROL_LIMIT).await {
                    Ok(Delivery::Result { id: 1, result }) => break result,
                    Ok(_) => {}
                    Err(_) => return,
                }
            };
            let _ = report.send((args, answer));
            let done = Operation::Reply {
                ticket,
                result: Outcome::ok(serde_json::Value::Null),
            };
            frame::write(&mut stream, &done, frame::CONTROL_LIMIT)
                .await
                .expect("the extension answers its action");
        }
    }

    /// Starts the guest in this process where the application would start the extension's program.
    struct Extension(mpsc::Sender<Seen>);
    struct Running(tokio::task::JoinHandle<()>);
    impl Launcher for Extension {
        fn launch(&self, bootstrap: Bootstrap) -> std::io::Result<Box<dyn Lifecycle>> {
            Ok(Box::new(Running(tokio::spawn(guest(
                bootstrap,
                self.0.clone(),
            )))))
        }
    }
    impl Lifecycle for Running {
        fn wait(&mut self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
            Box::pin(async move {
                let _ = (&mut self.0).await;
            })
        }
        fn stop(&mut self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
            Box::pin(async move {
                self.0.abort();
                let _ = (&mut self.0).await;
            })
        }
    }
    impl Drop for Running {
        fn drop(&mut self) {
            self.0.abort();
        }
    }

    let root = tempfile::tempdir().unwrap();
    // Where a file would be copied to. A text is kept in memory, so it must never be made.
    let scratch = root.path().join("scratch");
    let plugin = PluginId::new("text-guest").unwrap();
    let mut manifest = Manifest::new(Execution::Process);
    manifest.exports = vec![Export {
        service: "svc".into(),
        version: 1,
        description: "What the extension does with a text.".into(),
        consumers: [HOST.to_owned()].into(),
        methods: [(
            "go".to_owned(),
            Member {
                capability: None,
                description: "Takes the staged text as a file.".into(),
            },
        )]
        .into(),
        events: Default::default(),
    }];
    manifest.imports = vec![Import {
        provider: HOST.into(),
        service: FILES_SERVICE.into(),
        version: 1,
        methods: ["selected".into()].into(),
        events: Default::default(),
    }];
    manifest.contributions.actions = vec![Action {
        id: "go".into(),
        label: "Upload text file".into(),
        short_label: None,
        input: ActionInput::SelectedFile,
        accepts: Some(vec![MediaClass::Text]),
        target: Source {
            service: "svc".into(),
            method: "go".into(),
        },
        capability: None,
        needs_device: false,
        destructive: false,
        timeout_ms: default_action_timeout(),
        chord: None,
        help: None,
    }];
    let mut registry = Registry::default();
    registry
        .register(PluginSpec {
            id: plugin.clone(),
            manifest,
            program: None,
            arguments: Vec::new(),
            restart_policy: None,
            languages: Default::default(),
        })
        .unwrap();

    let (report, reports) = mpsc::channel();
    let executor = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let client = executor.block_on(async {
        let prepare = {
            let (scratch, data, plugin) = (
                scratch.clone(),
                root.path().join("public-approvals"),
                plugin.clone(),
            );
            move |owner: Runtime| {
                owner
                    .with_platform_services(DesktopServices::new(scratch, data))
                    .with_launcher(plugin, Arc::new(Extension(report)))
            }
        };
        let (client, _owner) = crate::demo_owner::start_with(
            root.path(),
            "this-device",
            Default::default(),
            registry,
            prepare,
        )
        .await
        .unwrap();
        client
            .command(Command::Allow {
                plugin: plugin.clone(),
                peer: None,
                permission: Permission::new(HOST, FILES_CAPABILITY).unwrap(),
                on: true,
            })
            .await
            .unwrap();
        client
            .command(Command::StageText {
                text: TransferText::try_from(DRAFT.to_owned()).unwrap(),
                expected: None,
            })
            .await
            .unwrap();
        let mut changes = client.subscribe();
        tokio::time::timeout(Duration::from_secs(20), async {
            while !client
                .snapshot()
                .plugins
                .iter()
                .any(|info| info.id == plugin && info.status == PluginStatus::Running)
            {
                changes.changed().await.expect("the owner ended");
            }
        })
        .await
        .expect("the extension did not connect");
        client
    });

    let mut window = super::connected(Session::over(client.clone(), executor), super::DESK);
    super::until(&mut window, "text destination", |host| {
        super::shows(host, "text-guest")
    });
    super::press(&mut window, "text-guest");
    super::press(&mut window, "Upload text file");
    let (args, answer) = reports
        .recv_timeout(Duration::from_secs(20))
        .expect("the press did not reach the extension");
    let context = args["context"].as_u64().expect("a context");
    assert_eq!(
        args,
        serde_json::json!({"context":context,"kind":"file","class":"text","mime":"text/plain"})
    );
    let Outcome::Ok { value } = answer else {
        panic!("the owner did not give the extension its file: {answer:?}");
    };
    assert_eq!(value["name"], "text.txt");
    assert_eq!(value["bytes"], DRAFT.len());
    assert_eq!(value["sha256"], DIGEST);
    super::until(&mut window, "the action to end", |_| {
        client.snapshot().actions.iter().any(|status| {
            status.plugin == plugin && status.action == "go" && status.state == ActionState::Done
        })
    });
    assert!(!scratch.exists(), "the draft was copied to disk");
    let ask = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let _ = ask.block_on(client.command(Command::Shutdown {}));
}
