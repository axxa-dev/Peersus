#![cfg(target_os = "linux")]
//! Two real paired owners, WASM workers, the packaged FUSE adapter and ordinary Linux processes.
use iroh::{
    SecretKey,
    endpoint::{Builder, PortmapperConfig, presets},
};
use peersus_api::{
    elements::{Event, Node},
    message::Outcome,
    permission::Permission,
};
use peersus_app::{
    ipc,
    platform_services::{Call, PlatformServices, Response, file_http::UiResponse},
    plugin_manager::Manager,
    runtime::{Reply, Runtime},
};
use peersus_core::{
    Settings,
    config::NetworkSettings,
    model::{Command, PeerId, PluginStatus, Snapshot},
    plugins::{Grants, PluginId},
};
use peersus_net::{
    grants::StandaloneGrants, history::History, network_host::NetworkHost, peers::Peers,
    settings::SettingsStore, transport,
};
use peersus_plugin::module::DesktopModules;
use rustix::{
    fd::OwnedFd,
    process::{Pid, PidfdFlags, Signal, pidfd_open, pidfd_send_signal},
};
use sha2::{Digest, Sha256};
use std::{
    fs,
    net::{SocketAddr, UdpSocket},
    os::unix::fs::{FileExt, MetadataExt, PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::Output,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    net::UnixListener,
    process::{Child, Command as Process},
    time::{sleep, timeout},
};

const PUBLISHER: &str = "Disposable publisher";
const MOUNTER: &str = "Disposable mounter";
const VOLUME_LABEL: &str = "fixture";
const SECOND_LABEL: &str = "fixture-b";
const CHOSEN_MOUNT: &str = "chosen-mount";
const SECOND_MOUNT: &str = "chosen-mount-b";
const OFFSET: u64 = (1 << 32) + 77;
const RANGE: &[u8] = b"peersus-range";
const NORMAL: Duration = Duration::from_secs(8);

/// The test supplies its exact selection and trusted consent, not an I/O or mount mock.
struct FixtureDialogs {
    source: Option<PathBuf>,
    profile: PathBuf,
    restart: bool,
    unremembered_mount: bool,
}
impl FixtureDialogs {
    fn may_choose_mount(&self) -> bool {
        self.source.is_none() && (!self.restart || self.unremembered_mount)
    }
}

fn offered_by_publisher(label: &str) -> String {
    format!("{label:?} from {PUBLISHER:?}")
}

impl PlatformServices for FixtureDialogs {
    fn dispatch(&self, _: Call) -> Response {
        Box::pin(async { Outcome::error("refused", "No other fixture platform facilities") })
    }
    fn revoke(&self, _: &PluginId) {}
    fn filesystem_dialogs(&self) -> bool {
        true
    }
    fn choose_extension_directory(&self, caller: PluginId) -> UiResponse<PathBuf> {
        let allowed = (caller.as_str() == "volume" && !self.restart)
            .then(|| {
                self.source.as_ref().map(|source| {
                    if self.profile.join("choose-second").exists() {
                        source.with_file_name(SECOND_LABEL)
                    } else {
                        source.clone()
                    }
                })
            })
            .flatten();
        Box::pin(async move {
            allowed.ok_or("This test approves only its disposable source on first start")
        })
    }
    fn choose_mount_location(&self, caller: PluginId, what: String) -> UiResponse<PathBuf> {
        let location = if caller.as_str() == "volume" && self.may_choose_mount() {
            [(VOLUME_LABEL, CHOSEN_MOUNT), (SECOND_LABEL, SECOND_MOUNT)]
                .into_iter()
                .find(|(label, _)| what == offered_by_publisher(label))
                .map(|(_, location)| self.profile.join(location))
        } else {
            None
        };
        Box::pin(
            async move { location.ok_or("This test chooses only its disposable mount folder") },
        )
    }
    fn confirm_extension_filesystem(&self, title: &'static str, scope: String) -> UiResponse<()> {
        let allowed = match (&self.source, title) {
            (
                Some(source),
                "Share one folder with read and write access" | "Share one folder read-only",
            ) => {
                !self.restart
                    && !self.profile.join("decline-share").exists()
                    && (scope.contains(&format!("the folder {VOLUME_LABEL:?}"))
                        || source.with_file_name(SECOND_LABEL).is_dir()
                            && scope.contains(&format!("the folder {SECOND_LABEL:?}")))
                    && scope.contains("extension volume")
                    && scope.contains("Remember this approval")
            }
            (None, "Mount a read-write filesystem" | "Mount a read-only filesystem")
                if self.may_choose_mount() =>
            {
                let access = if title == "Mount a read-write filesystem" {
                    "Read and write"
                } else {
                    "Read-only"
                };
                [(VOLUME_LABEL, CHOSEN_MOUNT), (SECOND_LABEL, SECOND_MOUNT)].into_iter()
                    .any(|(label, location)| scope == format!(
                        "Allow extension volume to mount {} here?\n\n{:?}\n\n{access}. Programs may run; device files and set-ID bits are refused. Do not save this approval for a restart.",
                        offered_by_publisher(label),
                        self.profile.join(location),
                    ))
            }
            (Some(_), "Remember a shared folder") if !self.restart => {
                [VOLUME_LABEL, SECOND_LABEL].iter().any(|label| {
                    scope.starts_with(&format!(
                        "Let extension volume share the folder {label:?} again automatically after a restart"
                    ))
                })
            }
            (None, "Remember a mount") if !self.restart && !self.unremembered_mount => {
                scope.starts_with("Let extension volume mount ")
                    && scope.contains(&format!("{:?}", self.profile.join(CHOSEN_MOUNT)))
            }
            _ => false,
        };
        Box::pin(async move {
            allowed
                .then_some(())
                .ok_or("The exact disposable test scope was not requested")
        })
    }
}

/// Subprocess entry point: only the consent interface and test transport configuration are fixtures.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "started by volume_end_to_end with an isolated profile"]
async fn volume_fixture_owner() {
    let _diagnostics = peersus_diagnostics::init("volume-owner").unwrap();
    let profile = env_path("PEERSUS_TEST_VOLUME_PROFILE");
    let package = env_path("PEERSUS_TEST_VOLUME_PACKAGE");
    let source = std::env::var_os("PEERSUS_TEST_VOLUME_SOURCE").map(PathBuf::from);
    let address: SocketAddr = std::env::var("PEERSUS_TEST_VOLUME_ADDR")
        .unwrap()
        .parse()
        .unwrap();
    let restart = std::env::var_os("PEERSUS_TEST_VOLUME_RESTART").is_some();
    let mut store = SettingsStore::open(profile.join("preferences.json")).unwrap();
    let settings = Settings {
        device_name: if source.is_some() {
            PUBLISHER.into()
        } else {
            MOUNTER.into()
        },
        network: NetworkSettings {
            bind: Some(address.ip()),
            allow_relay: false,
            ..Default::default()
        },
        ..Default::default()
    };
    store.replace(settings.clone()).unwrap();
    // Distinct disposable identities across test pairs, stable for each pair across a restart.
    let mut key = [0; 32];
    key[..2].copy_from_slice(&address.port().to_be_bytes());
    key[2] = if source.is_some() { 71 } else { 72 };
    let key = SecretKey::from_bytes(&key);
    let endpoint = Builder::new(presets::Minimal)
        .secret_key(key)
        .alpns(vec![
            transport::ALPN.to_vec(),
            transport::REMEMBERED_ALPN.to_vec(),
        ])
        .portmapper_config(PortmapperConfig::Disabled)
        .relay_mode(iroh::RelayMode::Disabled)
        .clear_ip_transports()
        .bind_addr(address)
        .unwrap()
        .bind()
        .await
        .unwrap();
    let manager = Manager::new(&profile);
    if !restart {
        let agreements = manager.agreement_of(&package).unwrap();
        manager
            .install_accepted(&package, &peersus_core::agreements::digest(&agreements))
            .unwrap();
    }
    let found = manager.load();
    assert_eq!(found.registry.len(), 1);
    let mut devices = Peers::open(profile.join("peers.json")).unwrap();
    let mut grants = StandaloneGrants::open(profile.join("grants.json")).unwrap();
    peersus_app::plugin_manager::forget_new_installs(&manager, &mut devices, &mut grants).unwrap();
    let network = NetworkHost::new(
        endpoint,
        settings.device_name,
        devices,
        History::open(profile.join("history.json")).unwrap(),
    );
    let (runtime, client) =
        Runtime::new(network, grants, store, found.registry, profile.clone()).unwrap();
    let modules = DesktopModules::beside(&std::env::current_exe().unwrap()).unwrap();
    let dialogs = FixtureDialogs {
        source,
        profile: profile.clone(),
        restart,
        unremembered_mount: std::env::var_os("PEERSUS_TEST_UNREMEMBERED_MOUNT").is_some(),
    };
    let runtime = runtime
        .with_packages(manager)
        .with_modules(Arc::new(modules))
        .with_platform_services(Arc::new(dialogs));
    let socket = profile.join("control.sock");
    if restart {
        fs::remove_file(&socket).unwrap();
    }
    let listener = UnixListener::bind(socket).unwrap();
    let server = tokio::spawn(ipc::serve(listener, client, Default::default()));
    runtime.run().await;
    server.await.unwrap().unwrap();
}

struct Owner {
    process: Child,
    profile: PathBuf,
}
impl Owner {
    async fn start(
        fixture: &VolumeFixture,
        name: &str,
        source: Option<&Path>,
        address: SocketAddr,
        restart: bool,
    ) -> Self {
        let root = fixture.root.path();
        let profile = root.join(name);
        if !restart {
            fs::create_dir(&profile).unwrap();
            fs::set_permissions(&profile, fs::Permissions::from_mode(0o700)).unwrap();
            if source.is_none() {
                fs::create_dir(profile.join(CHOSEN_MOUNT)).unwrap();
                fs::create_dir(profile.join(SECOND_MOUNT)).unwrap();
            }
        }
        let log = fs::File::create(profile.join("owner.log")).unwrap();
        let mut command = Process::new(fixture.bin.join("owner-test"));
        command
            .args([
                "--ignored",
                "--exact",
                "volume_fixture_owner",
                "--nocapture",
            ])
            .env("PEERSUS_TEST_VOLUME_PROFILE", &profile)
            .env("PEERSUS_TEST_VOLUME_PACKAGE", &fixture.package)
            .env("PEERSUS_TEST_VOLUME_ADDR", address.to_string())
            .env("HOME", &profile)
            .env("XDG_DATA_HOME", &profile)
            .env("XDG_RUNTIME_DIR", &profile)
            .env_remove("PEERSUS_TEST_VOLUME_SOURCE")
            .env_remove("PEERSUS_TEST_VOLUME_RESTART")
            .env_remove("PEERSUS_TEST_UNREMEMBERED_MOUNT")
            .env("PEERSUS_TEST_ATTACH_INFO", root.join("slot"))
            .env("PEERSUS_TEST_ATTACH_RELEASE", root.join("release"))
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .kill_on_drop(true);
        if let Some(source) = source {
            command.env("PEERSUS_TEST_VOLUME_SOURCE", source);
        }
        if restart {
            command.env("PEERSUS_TEST_VOLUME_RESTART", "yes");
        }
        if fixture.unremembered_mount {
            command.env("PEERSUS_TEST_UNREMEMBERED_MOUNT", "yes");
        }
        let side = Self {
            process: command.spawn().unwrap(),
            profile,
        };
        side.until(|s| s.plugins.iter().any(|p| p.status == PluginStatus::Running))
            .await;
        side
    }

    fn location(&self) -> PathBuf {
        self.profile.join(CHOSEN_MOUNT)
    }

    fn slots(&self) -> PathBuf {
        self.profile.join("provider-mounts/.slots")
    }

    fn socket(&self) -> PathBuf {
        self.profile.join("control.sock")
    }

    async fn command(&self, operation: Command) -> Reply {
        ipc::command(&self.socket(), operation).await.unwrap().0
    }

    async fn until(&self, predicate: impl Fn(&Snapshot) -> bool) -> Snapshot {
        let mut last = String::new();
        timeout(Duration::from_secs(30), async {
            loop {
                match ipc::snapshot(&self.socket()).await {
                    Ok(state) if predicate(&state) => return state,
                    Ok(state) => {
                        last = format!(
                            "plugins: {:?}; errors: {:?}; peers: {:?}",
                            state
                                .plugins
                                .iter()
                                .map(|p| (&p.id, p.status, p.agreed))
                                .collect::<Vec<_>>(),
                            state.errors,
                            state
                                .peers
                                .iter()
                                .map(|p| (&p.name, p.online))
                                .collect::<Vec<_>>()
                        )
                    }
                    Err(error) => last = format!("IPC: {error}"),
                }
                sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("expected owner state, {last}; {}", self.log()))
    }

    fn log(&self) -> String {
        fs::read_to_string(self.profile.join("owner.log")).unwrap_or_default()
    }

    async fn page_diagnostic(&self, plugin: &PluginId) -> String {
        let fresh = timeout(Duration::from_secs(2), async {
            self.page(plugin, Event::Open).await;
            sleep(Duration::from_millis(150)).await;
            ipc::snapshot(&self.socket())
                .await
                .map(|snapshot| snapshot.page_views)
        })
        .await;
        format!("page {fresh:?}\nMounter owner.log:\n{}", self.log())
    }

    async fn page(&self, plugin: &PluginId, event: Event) {
        assert!(matches!(
            self.command(Command::PageEvent {
                plugin: plugin.clone(),
                page: "status".into(),
                event
            })
            .await,
            Reply::Applied
        ));
    }

    async fn page_until<T>(&self, plugin: &PluginId, predicate: impl Fn(&Node) -> Option<T>) -> T {
        let mut latest = String::new();
        timeout(Duration::from_secs(20), async {
            loop {
                self.page(plugin, Event::Open).await;
                let snapshot = ipc::snapshot(&self.socket()).await.unwrap();
                if let Some(view) = snapshot
                    .page_views
                    .iter()
                    .find(|view| &view.plugin == plugin && view.page == "status")
                {
                    if let Some(found) = predicate(&view.view) {
                        return found;
                    }
                    latest = format!("{:?}; {:?}", view.view, snapshot.errors);
                }
                sleep(Duration::from_millis(300)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("expected page state: {latest}; {}", self.log()))
    }

    async fn press(&self, plugin: &PluginId, prefix: &str) -> String {
        let id = self
            .page_until(plugin, |view| {
                node_find(view, |node| match node {
                    Node::Button { id, .. } if id.starts_with(prefix) => Some(id.clone()),
                    _ => None,
                })
            })
            .await;
        self.page(plugin, Event::Press { id: id.clone() }).await;
        id
    }

    async fn selector(&self, plugin: &PluginId, label: &str) -> (String, String) {
        self.page_until(plugin, |view| folder_selector(view, label))
            .await
    }

    async fn select(&self, plugin: &PluginId, id: &str, choice: &str) {
        self.page(
            plugin,
            Event::Select {
                id: id.into(),
                option: choice.into(),
            },
        )
        .await;
        self.page_until(plugin, |view| {
            node_find(view, |node| match node {
                Node::Segments {
                    id: control,
                    chosen,
                    ..
                } if control == id && chosen == choice => Some(()),
                _ => None,
            })
        })
        .await;
    }

    async fn showing(&self, plugin: &PluginId, words: &str) {
        self.page_until(plugin, |view| {
            node_find(view, |node| match node {
                Node::Text { text, .. } if text.contains(words) => Some(()),
                _ => None,
            })
        })
        .await;
    }

    /// Switch on the first switch that is off and whose name starts with `prefix`: each share and mount has its own.
    async fn toggle(&self, plugin: &PluginId, prefix: &str) {
        let name = self
            .page_until(plugin, |view| {
                node_find(view, |node| match node {
                    Node::Toggle { id, on: false, .. } if id.starts_with(prefix) => {
                        Some(id.clone())
                    }
                    _ => None,
                })
            })
            .await;
        self.page(
            plugin,
            Event::Toggle {
                id: name.clone(),
                on: true,
            },
        )
        .await;
        self.page_until(plugin, |view| {
            node_find(view, |node| match node {
                Node::Toggle { id, on: true, .. } if *id == name => Some(()),
                _ => None,
            })
        })
        .await;
    }

    async fn grant(&self, plugin: &PluginId, peer: Option<&PeerId>, rights: &[(&str, &str)]) {
        assert!(matches!(
            self.command(Command::SetGrants {
                plugin: plugin.clone(),
                peer: peer.cloned(),
                grants: Grants::new(
                    rights
                        .iter()
                        .map(|(owner, name)| Permission::new(*owner, *name).unwrap())
                )
                .unwrap(),
            })
            .await,
            Reply::Applied
        ));
    }

    async fn stop(&mut self) {
        self.command(Command::Shutdown {}).await;
        assert!(
            timeout(NORMAL, self.process.wait())
                .await
                .unwrap()
                .unwrap()
                .success()
        );
    }

    async fn restart_guest(&self, plugin: &PluginId) {
        let marker = self.profile.join("worker-pid");
        let previous = fs::read_to_string(&marker).unwrap();
        assert!(matches!(
            self.command(Command::RestartPlugin {
                plugin: plugin.clone()
            })
            .await,
            Reply::Applied
        ));
        let state = self
            .until(|s| {
                s.plugins
                    .iter()
                    .any(|p| &p.id == plugin && p.status == PluginStatus::Running)
            })
            .await;
        assert!(state.errors.is_empty(), "{:?}", state.errors);
        wait_for("the replacement guest process", || {
            fs::read_to_string(&marker)
                .ok()
                .filter(|pid| !pid.trim().is_empty() && *pid != previous)
        })
        .await;
    }

    fn pause_worker(&self, executable: &Path) -> PausedWorker {
        let descriptor = self.child_process("worker-pid", executable);
        pidfd_send_signal(&descriptor, Signal::STOP).unwrap();
        PausedWorker(descriptor)
    }

    fn child_process(&self, marker: &str, executable: &Path) -> OwnedFd {
        let raw: i32 = fs::read_to_string(self.profile.join(marker))
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        let pid = Pid::from_raw(raw).unwrap();
        let descriptor = pidfd_open(pid, PidfdFlags::empty()).unwrap();
        assert_eq!(
            fs::read_link(format!("/proc/{raw}/exe")).unwrap(),
            executable
        );
        let status = fs::read_to_string(format!("/proc/{raw}/status")).unwrap();
        let parent = format!("PPid:\t{}", self.process.id().unwrap());
        assert!(status.lines().any(|line| line == parent));
        descriptor
    }
}

struct PausedWorker(OwnedFd);
impl Drop for PausedWorker {
    fn drop(&mut self) {
        let _ = pidfd_send_signal(&self.0, Signal::CONT);
    }
}

fn node_find<T>(node: &Node, pick: impl Fn(&Node) -> Option<T> + Copy) -> Option<T> {
    pick(node).or_else(|| match node {
        Node::Column { children } | Node::Row { children } | Node::Box { children, .. } => {
            children.iter().find_map(|child| node_find(child, pick))
        }
        Node::Interval { child, .. } | Node::Tip { child, .. } => node_find(child, pick),
        _ => None,
    })
}

/// What `pick` finds in the row of the folder `label`: beside the text that names it, or after that text and before the next
/// folder's.
fn beside<T>(node: &Node, label: &str, pick: impl Fn(&Node) -> Option<T> + Copy) -> Option<T> {
    let children = match node {
        Node::Column { children } | Node::Row { children } | Node::Box { children, .. } => children,
        Node::Interval { child, .. } | Node::Tip { child, .. } => {
            return beside(child, label, pick);
        }
        _ => return None,
    };
    let named = |node: &Node| match node {
        Node::Text { text, .. } => text.split_once(" ·").map(|(name, _)| name == label),
        _ => None,
    };
    children
        .iter()
        .skip_while(|child| named(child) != Some(true))
        .skip(1)
        .take_while(|child| named(child).is_none())
        .find_map(|child| node_find(child, pick))
        .or_else(|| children.iter().find_map(|child| beside(child, label, pick)))
}

fn folder_selector(view: &Node, label: &str) -> Option<(String, String)> {
    beside(view, label, |node| match node {
        Node::Segments { id, chosen, .. } => Some((id.clone(), chosen.clone())),
        _ => None,
    })
}

fn folder_button(view: &Node, label: &str, action: &str) -> Option<String> {
    beside(view, label, |node| match node {
        Node::Button { id, .. } if id.starts_with(action) => Some(id.clone()),
        _ => None,
    })
}

fn env_path(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(name).unwrap_or_else(|| panic!("required: {name}")))
}

const DELAY_HELPER: &str = r#"#!/bin/sh
set -eu
printf '%s\n' "$1" > "$PEERSUS_TEST_ATTACH_INFO"
printf '%s\n' "$$" > "$PEERSUS_TEST_VOLUME_PROFILE/mount-helper-pid"
printf '%s\n' "$2" > "$PEERSUS_TEST_VOLUME_PROFILE/mount-helper-epoch"
if test -s "$PEERSUS_TEST_VOLUME_PROFILE/fail-next-mount"; then
    : > "$PEERSUS_TEST_VOLUME_PROFILE/fail-next-mount"
    exit 42
fi
for i in $(seq 1 200); do
    if test -f "$PEERSUS_TEST_ATTACH_RELEASE"; then
        exec "${0%/*}/peersus-mount-real" "$@"
    fi
    sleep .02
done
exit 1
"#;

const RECORD_WORKER: &str = r#"#!/bin/sh
set -eu
printf '%s\n' "$$" > "$PEERSUS_TEST_VOLUME_PROFILE/worker-pid"
exec "${0%/*}/peersus-wasm-host-real" "$@"
"#;

async fn ordinary(program: &str, args: &[&str], success: bool) -> Output {
    let start = Instant::now();
    let output = timeout(
        NORMAL,
        Process::new("setpriv")
            .args([
                "--bounding-set=-all",
                "--inh-caps=-all",
                "--ambient-caps=-all",
                "--",
                program,
            ])
            .args(args)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .unwrap_or_else(|_| panic!("{program} exceeded {NORMAL:?}"))
    .unwrap();
    eprintln!(
        "{program}: exit {:?} ({:.0?})",
        output.status.code(),
        start.elapsed()
    );
    assert_eq!(output.status.success(), success, "{program}: {output:?}");
    output
}

async fn paired(publisher: &Owner, mounter: &Owner) -> (PeerId, PeerId) {
    let Reply::Invitation(invitation) = publisher.command(Command::CreateInvitation {}).await
    else {
        panic!("no invitation");
    };
    mounter
        .command(Command::JoinInvitation { invitation })
        .await;
    let (pa, pb) = tokio::join!(
        publisher.until(|s| !s.pairing.is_empty()),
        mounter.until(|s| !s.pairing.is_empty())
    );
    let number = pa.pairing[0].options[0];
    for (side, state) in [(publisher, pa), (mounter, pb)] {
        side.command(Command::ChoosePairing {
            request: state.pairing[0].id.clone(),
            number,
        })
        .await;
    }
    let (pa, pb) = tokio::join!(
        publisher.until(|s| s.peers.iter().any(|p| p.online)),
        mounter.until(|s| s.peers.iter().any(|p| p.online))
    );
    (pa.peers[0].id.clone(), pb.peers[0].id.clone())
}

async fn listings(mount: &Path) {
    for (label, folder, count) in [
        ("small (cold)", "nested", 3),
        ("500 (cold)", "listing", 502),
        ("500 (repeat)", "listing", 502),
    ] {
        let path = mount.join(folder);
        let start = Instant::now();
        let output = timeout(
            Duration::from_secs(5),
            Process::new("ls")
                .args(["-la", "--"])
                .arg(path)
                .kill_on_drop(true)
                .output(),
        )
        .await
        .unwrap()
        .unwrap();
        let elapsed = start.elapsed();
        assert!(
            output.status.success(),
            "ls {label}: {:?}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            output.stdout.iter().filter(|&&byte| byte == b'\n').count(),
            count + 1
        );
        println!("ls -la {label}: {:.3} ms", elapsed.as_secs_f64() * 1_000.0);
    }
}

async fn exercise_writes(mount: &Path, fixture: &Path) {
    let on = |name: &str| mount.join(name).into_os_string().into_string().unwrap();
    ordinary("mkdir", &[&on("new")], true).await;
    let remote_file = on("new/file");
    let peer = fixture.join("new/file");
    ordinary(
        "sh",
        &[
            "-c",
            "printf a > \"$1\"; printf b >> \"$1\"",
            "write",
            &remote_file,
        ],
        true,
    )
    .await;
    assert_eq!(fs::read(&peer).unwrap(), b"ab");
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&remote_file)
        .unwrap();
    file.write_all_at(b"c", 1).unwrap();
    file.sync_all().unwrap();
    assert_eq!(fs::read(&peer).unwrap(), b"ac");
    fs::write(&peer, b"publisher edit").unwrap();
    let mut read = [0; 14];
    file.read_exact_at(&mut read, 0).unwrap();
    assert_eq!(&read, b"publisher edit");
    drop(file);
    fs::write(fixture.join("new/replace"), b"old content").unwrap();
    let replaced = on("new/replace");
    ordinary("mv", &["-f", "--", &remote_file, &replaced], true).await;
    assert!(!peer.exists());
    assert_eq!(
        fs::read(fixture.join("new/replace")).unwrap(),
        b"publisher edit"
    );
    ordinary("truncate", &["-s", "4", &replaced], true).await;
    ordinary("touch", &["-m", "-d", "@1700000000", &replaced], true).await;
    assert_eq!(fs::read(fixture.join("new/replace")).unwrap(), b"publ");
    assert_eq!(
        std::os::unix::fs::MetadataExt::mtime(&fs::metadata(fixture.join("new/replace")).unwrap()),
        1_700_000_000
    );
    ordinary("rm", &["--", &replaced], true).await;
    ordinary("rmdir", &["--", &on("new")], true).await;
    assert!(!fixture.join("new").exists());
}

const READ_RIGHTS: &[(&str, &str)] = &[
    ("volume", "serve"),
    ("host", "directories.read"),
    ("host", "peers.watch"),
];
const WRITE_RIGHTS: &[(&str, &str)] = &[
    ("volume", "serve"),
    ("host", "directories.read"),
    ("host", "directories.write"),
    ("host", "peers.watch"),
];

async fn cut_outstanding_write(publisher: &mut Owner, worker: &Path, path: &Path) {
    let file = fs::OpenOptions::new().write(true).open(path).unwrap();
    file.write_all_at(b"first bytes", 0).unwrap();
    let paused = publisher.pause_worker(worker);
    let (started, ready) = tokio::sync::oneshot::channel();
    let mut write = tokio::task::spawn_blocking(move || {
        started.send(()).unwrap();
        file.write_at(b"must not land", 11)
    });
    ready.await.unwrap();
    assert!(
        timeout(Duration::from_millis(150), &mut write)
            .await
            .is_err(),
        "the second write was not outstanding when the device disconnected"
    );
    publisher.process.kill().await.unwrap();
    let error = timeout(NORMAL, write).await.unwrap().unwrap().unwrap_err();
    assert!(
        matches!(error.raw_os_error(), Some(5 | 107)),
        "a connection loss reported {error:?}, not EIO/ENOTCONN"
    );
    drop(paused);
}

struct CopyInProgress {
    proceed: tokio::sync::oneshot::Sender<()>,
    task: tokio::task::JoinHandle<std::io::Result<()>>,
    size: usize,
    checksum: [u8; 32],
}

impl CopyInProgress {
    async fn start(mount: PathBuf, publisher: &Path) -> Self {
        let data: Vec<_> = (0_u32..(2 * 1024 * 1024))
            .flat_map(u32::to_le_bytes)
            .collect();
        let size = data.len();
        let checksum = Sha256::digest(&data).into();
        let (ready, partial) = tokio::sync::oneshot::channel();
        let (proceed, remaining) = tokio::sync::oneshot::channel();
        let task = tokio::task::spawn_blocking(move || {
            let file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(mount)?;
            let chunk = peersus_api::filesystem::MAX_WRITE as usize;
            file.write_all_at(&data[..chunk], 0)?;
            ready.send(()).map_err(|_| std::io::ErrorKind::BrokenPipe)?;
            remaining
                .blocking_recv()
                .map_err(|_| std::io::ErrorKind::BrokenPipe)?;
            for (index, bytes) in data[chunk..].chunks(chunk).enumerate() {
                file.write_all_at(bytes, ((index + 1) * chunk) as u64)?;
            }
            file.sync_all()
        });
        timeout(NORMAL, partial).await.unwrap().unwrap();
        let bytes = fs::metadata(publisher).unwrap().len();
        assert!(
            bytes > 0 && bytes < size as u64,
            "copy must be in transit at narrowing"
        );
        Self {
            proceed,
            task,
            size,
            checksum,
        }
    }

    async fn finish(self, publisher: &Path) {
        self.proceed.send(()).unwrap();
        timeout(Duration::from_secs(30), self.task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let landed = fs::read(publisher).unwrap();
        assert_eq!(landed.len(), self.size);
        assert_eq!(<[u8; 32]>::from(Sha256::digest(&landed)), self.checksum);
    }
}

fn read_only_create(path: &Path) {
    let error = fs::File::create(path).unwrap_err();
    assert_eq!(error.raw_os_error(), Some(30), "{error:?}");
}

fn guarded(backing: fs::File) {
    let mode = rustix::fs::fstat(&backing).unwrap().st_mode & 0o777;
    let mut directory = rustix::fs::Dir::new(backing).unwrap();
    let names = std::iter::from_fn(|| directory.read())
        .filter(|entry| !matches!(entry.as_ref().unwrap().file_name().to_bytes(), b"." | b".."))
        .count();
    assert_eq!((mode, names), (0, 0));
}

fn mounted_at(slot: &Path) -> bool {
    mount_depth(slot) != 0
}

fn mount_depth(slot: &Path) -> usize {
    let table = fs::read_to_string("/proc/self/mountinfo").unwrap();
    table
        .lines()
        .filter(|line| {
            line.split_ascii_whitespace().nth(4) == slot.to_str()
                && (line.contains(" - fuse.peersus-provider peersus-provider ")
                    || line.contains(" - fuse peersus-provider "))
        })
        .count()
}

struct VolumeFixture {
    root: tempfile::TempDir,
    bin: PathBuf,
    package: PathBuf,
    source: PathBuf,
    addresses: [SocketAddr; 2],
    unremembered_mount: bool,
}

impl VolumeFixture {
    fn new(unremembered_mount: bool) -> Self {
        let build = fs::canonicalize(env_path("PEERSUS_VOLUME_DESKTOP_BIN")).unwrap();
        let wasm = fs::canonicalize(env_path("PEERSUS_VOLUME_WASM")).unwrap();
        let workspace =
            fs::canonicalize(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap();
        let temporary = tempfile::Builder::new()
            .prefix("volume-e2e-")
            .tempdir_in(workspace.join("target"))
            .unwrap();
        let root = temporary.path();
        let bin = root.join("bin");
        let package = root.join("volume");
        let fixture = root.join(VOLUME_LABEL);
        for directory in [&bin, &package, &fixture] {
            fs::create_dir(directory).unwrap();
        }
        fs::copy(std::env::current_exe().unwrap(), bin.join("owner-test")).unwrap();
        fs::copy(
            build.join("peersus-wasm-host"),
            bin.join("peersus-wasm-host-real"),
        )
        .unwrap();
        fs::copy(build.join("peersus-mount"), bin.join("peersus-mount-real")).unwrap();
        for (name, script) in [
            ("peersus-mount", DELAY_HELPER),
            ("peersus-wasm-host", RECORD_WORKER),
        ] {
            let path = bin.join(name);
            fs::write(&path, script).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        }
        fs::copy(
            workspace.join("plugins/peersus-volume/wasm/plugin.json"),
            package.join("plugin.json"),
        )
        .unwrap();
        fs::copy(wasm, package.join("peersus_volume_wasm.wasm")).unwrap();
        fs::create_dir_all(fixture.join("nested/deep")).unwrap();
        let message = fixture.join("nested/deep/message");
        fs::write(&message, b"published bytes\n").unwrap();
        let sockets = std::array::from_fn::<_, 2, _>(|_| UdpSocket::bind("127.0.0.1:0").unwrap());
        let addresses = sockets
            .each_ref()
            .map(|socket| socket.local_addr().unwrap());
        drop(sockets);
        Self {
            root: temporary,
            bin,
            package,
            source: fixture,
            addresses,
            unremembered_mount,
        }
    }

    async fn publisher(&self, restart: bool) -> Owner {
        Owner::start(self, "p", Some(&self.source), self.addresses[0], restart).await
    }

    async fn mounter(&self, restart: bool) -> Owner {
        Owner::start(self, "m", None, self.addresses[1], restart).await
    }

    async fn ready_owners(&self, plugin: &PluginId) -> (Owner, Owner, PeerId) {
        let publisher = self.publisher(false).await;
        let mounter = self.mounter(false).await;
        let (consumer, server) = paired(&publisher, &mounter).await;
        publisher.grant(plugin, Some(&consumer), WRITE_RIGHTS).await;
        mounter
            .grant(
                plugin,
                Some(&server),
                &[
                    ("volume", "serve"),
                    ("host", "peers.send"),
                    ("host", "peers.watch"),
                ],
            )
            .await;
        mounter
            .grant(plugin, None, &[("host", "mounts.provide")])
            .await;
        (publisher, mounter, consumer)
    }

    async fn share(&self, plugin: &PluginId) -> (Owner, Owner, PeerId) {
        let (publisher, mounter, consumer) = self.ready_owners(plugin).await;
        publisher.press(plugin, "add-share").await;
        let (access, state) = publisher.selector(plugin, VOLUME_LABEL).await;
        assert_eq!(state, "off");
        publisher.toggle(plugin, "remember-share-").await;
        publisher.select(plugin, &access, "read-write").await;
        (publisher, mounter, consumer)
    }

    async fn first_mount(&self, mounter: &Owner, plugin: &PluginId) -> (String, fs::File) {
        let selected = mounter.press(plugin, "mount-").await;
        let backing = timeout(NORMAL, async {
            loop {
                if let Ok(path) = fs::read_to_string(self.root.path().join("slot"))
                    && let Ok(fd) = fs::File::open(path.trim())
                {
                    break fd;
                }
                sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("helper must reach its real attach with a backing slot");
        fs::write(self.root.path().join("release"), b"run real helper").unwrap();
        mounter.showing(plugin, "mounted read-write").await;
        (selected, backing)
    }
}

/// Drive only page events, actual mount syscalls and two independent owner processes.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires built volume WASM, desktop helpers and a private unprivileged mount namespace"]
async fn volume_end_to_end() {
    let rig = VolumeFixture::new(false);
    let root = rig.root.path();
    let fixture = &rig.source;
    let message = fixture.join("nested/deep/message");
    let worker = rig.bin.join("peersus-wasm-host-real");
    fs::write(root.join("outside"), b"outside the grant\n").unwrap();
    symlink("../outside", fixture.join("escape")).unwrap();
    assert!(
        std::process::Command::new("mkfifo")
            .arg(fixture.join("fifo"))
            .status()
            .unwrap()
            .success()
    );
    fs::File::create(fixture.join("large"))
        .unwrap()
        .write_all_at(RANGE, OFFSET)
        .unwrap();
    let listing = fixture.join("listing");
    fs::create_dir(&listing).unwrap();
    for i in 0..500 {
        fs::write(listing.join(format!("item-{i:03}")), b"entry\n").unwrap();
    }
    let plugin = PluginId::new("volume").unwrap();
    let (mut publisher, mut mounter, consumer) = rig.share(&plugin).await;
    let (selected, backing) = rig.first_mount(&mounter, &plugin).await;
    mounter.toggle(&plugin, "remember-mount-").await;
    let original_volume = selected.splitn(3, '-').last().unwrap();
    let mount = mounter.location();
    let on = |name: &str| mount.join(name).into_os_string().into_string().unwrap();
    listings(&mount).await;
    assert_eq!(
        ordinary("cat", &[&on("nested/deep/message")], true)
            .await
            .stdout,
        b"published bytes\n"
    );
    assert_eq!(
        ordinary(
            "dd",
            &[
                &format!("if={}", on("large")),
                "iflag=skip_bytes,count_bytes",
                &format!("skip={OFFSET}"),
                "count=13",
                "status=none"
            ],
            true
        )
        .await
        .stdout,
        RANGE
    );
    for name in ["escape", "fifo"] {
        ordinary("cat", &[&on(name)], false).await;
    }
    exercise_writes(&mount, fixture).await;
    assert_eq!(
        fs::read(root.join("outside")).unwrap(),
        b"outside the grant\n"
    );

    let to = fixture.join("drain-permission");
    let copied = CopyInProgress::start(mount.join("drain-permission"), &to).await;
    publisher.grant(&plugin, Some(&consumer), READ_RIGHTS).await;
    publisher
        .showing(&plugin, "Finishing 1 file, then read-only")
        .await;
    mounter.showing(&plugin, "mounted read-only").await;
    read_only_create(&mount.join("forbidden-local"));
    copied.finish(&to).await;
    assert_eq!(fs::read(&message).unwrap(), b"published bytes\n");
    assert!(!fixture.join("forbidden-local").exists());
    publisher
        .grant(&plugin, Some(&consumer), WRITE_RIGHTS)
        .await;
    mounter.showing(&plugin, "mounted read-write").await;

    // Killing the owner cannot perform ordinary unmount. Recovery in the next owner must
    // detach its old private slot and resume this saved PeerId/VolumeId at the same chosen path.
    let old = fs::read_link(&mount).unwrap();
    assert!(mounted_at(&old));
    fs::write(fixture.join("disconnect"), b"").unwrap();
    cut_outstanding_write(&mut publisher, &worker, &mount.join("disconnect")).await;
    assert_eq!(
        fs::read(fixture.join("disconnect")).unwrap(),
        b"first bytes"
    );
    guarded(backing);
    mounter.process.kill().await.unwrap();
    let mut publisher = rig.publisher(true).await;
    let mut mounter = rig.mounter(true).await;
    // No page is opened before this observation; the guest must restore in the background.
    timeout(Duration::from_secs(25), async {
        loop {
            if let Ok(slot) = fs::read_link(&mount)
                && slot != old
                && mounted_at(&slot)
            {
                break;
            }
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!(
            "saved mount did not restore in the background; {} {}",
            publisher.log(),
            mounter.log()
        )
    });
    assert!(
        !mounted_at(&old),
        "startup left the old kernel mount attached"
    );
    mounter.showing(&plugin, "mounted read-write").await;
    let stopped = publisher
        .page_until(&plugin, |view| {
            node_find(view, |node| match node {
                Node::Button { id, .. } if id.starts_with("stop-") => Some(id.clone()),
                _ => None,
            })
        })
        .await;
    assert_eq!(stopped.strip_prefix("stop-"), Some(original_volume));
    ordinary(
        "sh",
        &["-c", "printf restarted > \"$1\"", "write", &on("after")],
        true,
    )
    .await;
    assert_eq!(fs::read(fixture.join("after")).unwrap(), b"restarted");
    let pressed = mounter.press(&plugin, "unmount-").await;
    let restored = timeout(
        NORMAL,
        poll_condition(|| {
            fs::symlink_metadata(&mount)
                .ok()
                .filter(|meta| meta.is_dir())
        }),
    )
    .await;
    if restored.is_err() {
        let current_epoch = fs::read_to_string(mounter.profile.join("mount-helper-epoch"));
        let attached = fs::read_link(&mount).is_ok_and(|slot| mounted_at(&slot));
        panic!(
            "remembered mount did not restore its empty folder; pressed {pressed}; helper epoch {current_epoch:?}; attached {attached}; {}",
            mounter.page_diagnostic(&plugin).await
        );
    }
    mounter.showing(&plugin, "unmounted for this run").await;
    assert_eq!(fs::read_dir(&mount).unwrap().count(), 0);
    mounter.stop().await;
    publisher.stop().await;
    println!(
        "Paired FUSE write, permission drain, connection loss, guarded detach and automatic restart verified"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires built volume WASM, desktop helpers and a private unprivileged mount namespace"]
async fn volume_end_to_end_folder_levels_and_drain_bound() {
    let rig = VolumeFixture::new(true);
    let source_b = rig.source.with_file_name(SECOND_LABEL);
    fs::create_dir(&source_b).unwrap();
    let plugin = PluginId::new("volume").unwrap();
    let (mut publisher, mut mounter, consumer) = rig.ready_owners(&plugin).await;
    publisher.press(&plugin, "add-share").await;
    let (access_a, chosen) = publisher.selector(&plugin, VOLUME_LABEL).await;
    assert_eq!(chosen, "off");
    publisher.toggle(&plugin, "remember-share-").await;
    mounter
        .showing(&plugin, "Shares nothing with this device.")
        .await;

    let deny = publisher.profile.join("decline-share");
    fs::write(&deny, b"native confirmation refused").unwrap();
    publisher
        .page(
            &plugin,
            Event::Select {
                id: access_a.clone(),
                option: "read-write".into(),
            },
        )
        .await;
    publisher
        .showing(&plugin, "Folder access was not changed")
        .await;
    assert_eq!(publisher.selector(&plugin, VOLUME_LABEL).await.1, "off");
    mounter.press(&plugin, "rescan").await;
    mounter
        .showing(&plugin, "Shares nothing with this device.")
        .await;
    fs::remove_file(&deny).unwrap();

    publisher.select(&plugin, &access_a, "read-write").await;
    let (_, backing) = rig.first_mount(&mounter, &plugin).await;
    let mount_a = mounter.location();
    let mount_b = mounter.profile.join(SECOND_MOUNT);
    fs::write(
        publisher.profile.join("choose-second"),
        b"second approved folder",
    )
    .unwrap();
    publisher.press(&plugin, "add-share").await;
    let (access_b, chosen) = publisher.selector(&plugin, SECOND_LABEL).await;
    assert_eq!(chosen, "off");
    publisher.toggle(&plugin, "remember-share-").await;
    publisher.select(&plugin, &access_b, "read-only").await;
    let second_mount = mounter
        .page_until(&plugin, |view| folder_button(view, SECOND_LABEL, "mount-"))
        .await;
    mounter
        .page(
            &plugin,
            Event::Press {
                id: second_mount.clone(),
            },
        )
        .await;
    mounter
        .showing(&plugin, "fixture-b · mounted read-only")
        .await;
    read_only_create(&mount_b.join("not-yet"));
    publisher.select(&plugin, &access_b, "read-write").await;
    mounter
        .showing(
            &plugin,
            "Read and write is available the next time you mount.",
        )
        .await;
    read_only_create(&mount_b.join("still-read-only"));
    let unmount_b = mounter
        .page_until(&plugin, |view| {
            folder_button(view, SECOND_LABEL, "unmount-")
        })
        .await;
    mounter.page(&plugin, Event::Press { id: unmount_b }).await;
    wait_for("the second empty mount selection", || {
        fs::symlink_metadata(&mount_b)
            .ok()
            .filter(|info| info.is_dir())
    })
    .await;
    mounter
        .page_until(&plugin, |view| folder_button(view, SECOND_LABEL, "mount-"))
        .await;
    mounter
        .page(&plugin, Event::Press { id: second_mount })
        .await;
    mounter
        .showing(&plugin, "fixture-b · mounted read-write")
        .await;

    let to = rig.source.join("drain-level");
    let copied = CopyInProgress::start(mount_a.join("drain-level"), &to).await;
    fs::write(&deny, b"lowering never asks this dialog").unwrap();
    publisher.select(&plugin, &access_a, "read-only").await;
    fs::remove_file(&deny).unwrap();
    publisher
        .showing(&plugin, "Finishing 1 file, then read-only")
        .await;
    mounter
        .showing(&plugin, "fixture · mounted read-only")
        .await;
    read_only_create(&mount_a.join("new-file"));
    fs::write(mount_b.join("other-file"), b"unaffected").unwrap();
    assert_eq!(
        fs::read(source_b.join("other-file")).unwrap(),
        b"unaffected"
    );
    copied.finish(&to).await;
    read_only_create(&mount_a.join("still-denied"));

    for (name, force) in [("idle", false), ("forced", true)] {
        publisher.select(&plugin, &access_a, "read-write").await;
        mounter
            .showing(&plugin, "fixture · mounted read-write")
            .await;
        let held = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(mount_a.join(name))
            .unwrap();
        held.write_all_at(b"before", 0).unwrap();
        publisher.select(&plugin, &access_a, "read-only").await;
        publisher
            .showing(&plugin, "Finishing 1 file, then read-only")
            .await;
        if force {
            publisher.press(&plugin, "stop-now-").await;
            publisher
                .showing(&plugin, "The publication was updated.")
                .await;
        } else {
            let idle = peersus_api::filesystem::DRAIN_IDLE_SECONDS;
            sleep(Duration::from_secs(idle / 2)).await;
            let mut observed = [0; 6];
            held.read_exact_at(&mut observed, 0).unwrap();
            assert_eq!(&observed, b"before");
            sleep(Duration::from_secs(idle - idle / 2 + 1)).await;
        }
        let error = held.write_at(b"after", 6).unwrap_err();
        assert_eq!(error.raw_os_error(), Some(5), "an ended handle: {error:?}");
        assert_eq!(fs::read(rig.source.join(name)).unwrap(), b"before");
    }

    publisher.select(&plugin, &access_a, "off").await;
    mounter
        .showing(&plugin, "fixture · mounted; access is off")
        .await;
    let denied = fs::read(mount_a.join("nested/deep/message")).unwrap_err();
    assert_eq!(denied.raw_os_error(), Some(13), "{denied:?}");
    let unmount_a = mounter
        .page_until(&plugin, |view| {
            folder_button(view, VOLUME_LABEL, "unmount-")
        })
        .await;
    mounter.page(&plugin, Event::Press { id: unmount_a }).await;
    wait_for("unmount of the first folder", || {
        fs::symlink_metadata(&mount_a)
            .ok()
            .filter(|info| info.is_dir())
    })
    .await;
    guarded(backing);
    assert_eq!(fs::read(mount_b.join("other-file")).unwrap(), b"unaffected");

    publisher.grant(&plugin, Some(&consumer), READ_RIGHTS).await;
    mounter
        .showing(&plugin, "fixture-b · mounted read-only")
        .await;
    read_only_create(&mount_b.join("no-write-grant"));
    assert_eq!(fs::read(mount_b.join("other-file")).unwrap(), b"unaffected");
    publisher
        .grant(
            &plugin,
            Some(&consumer),
            &[("volume", "serve"), ("host", "peers.watch")],
        )
        .await;
    mounter
        .showing(&plugin, "fixture-b · mounted; access is off")
        .await;
    assert_eq!(
        fs::read(mount_b.join("other-file"))
            .unwrap_err()
            .raw_os_error(),
        Some(13)
    );
    let unmount_b = mounter
        .page_until(&plugin, |view| {
            folder_button(view, SECOND_LABEL, "unmount-")
        })
        .await;
    mounter.page(&plugin, Event::Press { id: unmount_b }).await;
    mounter.press(&plugin, "rescan").await;
    mounter
        .showing(&plugin, "Shares nothing with this device.")
        .await;
    publisher
        .grant(&plugin, Some(&consumer), WRITE_RIGHTS)
        .await;

    publisher.stop().await;
    let mut publisher = rig.publisher(true).await;
    assert_eq!(
        publisher.selector(&plugin, VOLUME_LABEL).await,
        (access_a, "off".into())
    );
    assert_eq!(
        publisher.selector(&plugin, SECOND_LABEL).await,
        (access_b, "read-write".into())
    );
    mounter.press(&plugin, "rescan").await;
    mounter
        .page_until(&plugin, |view| {
            (folder_button(view, VOLUME_LABEL, "mount-").is_none())
                .then(|| folder_button(view, SECOND_LABEL, "mount-"))
                .flatten()
        })
        .await;
    mounter.stop().await;
    publisher.stop().await;
}

async fn wait_for<T>(what: &str, check: impl Fn() -> Option<T>) -> T {
    timeout(NORMAL, poll_condition(check))
        .await
        .unwrap_or_else(|_| panic!("did not observe {what}"))
}

async fn poll_condition<T>(check: impl Fn() -> Option<T>) -> T {
    loop {
        if let Some(value) = check() {
            return value;
        }
        sleep(Duration::from_millis(25)).await;
    }
}

struct Unremembered {
    rig: VolumeFixture,
    publisher: Owner,
    mounter: Owner,
    plugin: PluginId,
    location: PathBuf,
    slot: PathBuf,
    original_epoch: String,
    backing: fs::File,
}

impl Unremembered {
    async fn mount() -> Self {
        let rig = VolumeFixture::new(true);
        let plugin = PluginId::new("volume").unwrap();
        let (publisher, mounter, _) = rig.share(&plugin).await;
        let (_, backing) = rig.first_mount(&mounter, &plugin).await;
        let location = mounter.location();
        let slot = fs::read_link(&location).unwrap();
        assert_eq!(slot.parent(), Some(mounter.slots().as_path()));
        assert!(mounted_at(&slot), "the unremembered mount never attached");
        let name = slot.file_name().unwrap().to_str().unwrap();
        assert!(
            name.starts_with("slot-") && name.matches('-').count() == 1,
            "{name} uses a remembered slot name"
        );
        let original_epoch =
            fs::read_to_string(mounter.profile.join("mount-helper-epoch")).unwrap();
        Self {
            rig,
            publisher,
            mounter,
            plugin,
            location,
            slot,
            original_epoch,
            backing,
        }
    }

    fn kill_helper(&self) {
        assert_eq!(
            fs::read_to_string(self.rig.root.path().join("slot"))
                .unwrap()
                .trim(),
            self.slot.to_str().unwrap()
        );
        let helper = self
            .mounter
            .child_process("mount-helper-pid", &self.rig.bin.join("peersus-mount-real"));
        pidfd_send_signal(&helper, Signal::KILL).unwrap();
    }

    async fn remount(&self) {
        let pressed = self.mounter.press(&self.plugin, "mount-").await;
        let visible = timeout(
            NORMAL,
            poll_condition(|| {
                fs::read_link(&self.location).ok().filter(|slot| {
                    slot != &self.slot
                        && slot.parent() == Some(self.mounter.slots().as_path())
                        && mounted_at(slot)
                })
            }),
        )
        .await;
        let Ok(slot) = visible else {
            let latest = fs::read_to_string(self.mounter.profile.join("mount-helper-epoch"));
            panic!(
                "did not observe a fresh kernel mount at the same chosen folder; pressed {pressed}; latest helper epoch {latest:?}; {}",
                self.mounter.page_diagnostic(&self.plugin).await
            );
        };
        assert!(!mounted_at(&self.slot));
        assert_eq!(fs::read_link(&self.location).unwrap(), slot);
        // The link exchange makes the fresh kernel mount visible before the
        // protected handover removes the old slot and reports ATTACHED.
        let epoch = fs::read_to_string(self.mounter.profile.join("mount-helper-epoch")).unwrap();
        let unmount = format!("unmount-{}", epoch.trim());
        self.mounter
            .page_until(&self.plugin, |view| {
                let ready = node_find(view, |node| match node {
                    Node::Button { id, .. } if id == &unmount => Some(()),
                    _ => None,
                });
                let writable = node_find(view, |node| match node {
                    Node::Text { text, .. } if text.contains("mounted read-write") => Some(()),
                    _ => None,
                });
                ready.zip(writable)
            })
            .await;
        assert_eq!(
            fs::symlink_metadata(&self.slot).unwrap_err().kind(),
            std::io::ErrorKind::NotFound,
            "reattachment did not remove the previous slot"
        );
        let probe = self.location.join("reopened");
        let path = probe.to_str().unwrap();
        ordinary(
            "sh",
            &["-c", "printf mounter > \"$1\"", "write", path],
            true,
        )
        .await;
        let publisher_file = self.rig.source.join("reopened");
        assert_eq!(fs::read(&publisher_file).unwrap(), b"mounter");
        fs::write(&publisher_file, b"publisher").unwrap();
        assert_eq!(ordinary("cat", &[path], true).await.stdout, b"publisher");
    }

    async fn unmount(&self) -> String {
        let pressed = self.mounter.press(&self.plugin, "unmount-").await;
        let restored = timeout(
            NORMAL,
            poll_condition(|| {
                fs::symlink_metadata(&self.location)
                    .ok()
                    .filter(|metadata| metadata.is_dir())
            }),
        )
        .await;
        let Ok(folder) = restored else {
            let current_epoch =
                fs::read_to_string(self.mounter.profile.join("mount-helper-epoch")).unwrap();
            let link = fs::read_link(&self.location);
            let attached = link.as_ref().is_ok_and(|slot| mounted_at(slot));
            let diagnostic = self.mounter.page_diagnostic(&self.plugin).await;
            panic!(
                "did not observe the chosen empty directory; pressed {pressed}; original epoch {}; current epoch {}; attached {attached}; {diagnostic}",
                self.original_epoch.trim(),
                current_epoch.trim(),
            );
        };
        assert_eq!(folder.uid(), rustix::process::geteuid().as_raw());
        assert_eq!(fs::read_dir(&self.location).unwrap().count(), 0);
        pressed
    }

    async fn unmount_and_stop(mut self) {
        self.unmount().await;
        self.mounter.stop().await;
        self.publisher.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires built volume WASM, desktop helpers and a private unprivileged mount namespace"]
async fn volume_end_to_end_unremembered_helper_death() {
    let fixture = Unremembered::mount().await;
    fixture.kill_helper();
    wait_for("lazy detach of the killed helper's mount", || {
        (!mounted_at(&fixture.slot)).then_some(())
    })
    .await;
    assert_eq!(fs::read_link(&fixture.location).unwrap(), fixture.slot);
    let read = fixture.location.join("nested/deep/message");
    assert!(
        ordinary("cat", &[read.to_str().unwrap()], false)
            .await
            .stdout
            .is_empty()
    );
    let write = fixture.location.join("must-not-land");
    ordinary(
        "sh",
        &[
            "-c",
            "printf local > \"$1\"",
            "write",
            write.to_str().unwrap(),
        ],
        false,
    )
    .await;
    assert!(!fixture.rig.source.join("must-not-land").exists());
    let mode = rustix::fs::fstat(&fixture.backing).unwrap().st_mode & 0o777;
    let mut backing = rustix::fs::Dir::new(fixture.backing.try_clone().unwrap()).unwrap();
    let names = std::iter::from_fn(|| backing.read())
        .filter(|entry| !matches!(entry.as_ref().unwrap().file_name().to_bytes(), b"." | b".."))
        .count();
    assert_eq!(
        (mode, names),
        (0, 0),
        "the old slot stopped guarding the chosen path"
    );
    fixture
        .mounter
        .showing(&fixture.plugin, "writes are blocked")
        .await;
    println!(
        "Dead helper was detached; same-owner chosen link still points to an empty mode-000 slot"
    );
    fixture.mounter.press(&fixture.plugin, "rescan").await;
    fixture.remount().await;
    fixture.unmount_and_stop().await;
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires built volume WASM, desktop helpers and a private unprivileged mount namespace"]
async fn volume_end_to_end_unremembered_failed_replacement_keeps_old_unmount() {
    let fixture = Unremembered::mount().await;
    fixture.kill_helper();
    wait_for("the first mount to detach", || {
        (!mounted_at(&fixture.slot)).then_some(())
    })
    .await;
    fixture
        .mounter
        .showing(&fixture.plugin, "writes are blocked")
        .await;

    // Fail exactly the next helper before it opens FUSE. Admission must not
    // abandon the old mount's still-actionable, guarded location.
    let fail = fixture.mounter.profile.join("fail-next-mount");
    fs::write(&fail, b"fail once").unwrap();
    fixture.mounter.press(&fixture.plugin, "mount-").await;
    fixture
        .mounter
        .showing(
            &fixture.plugin,
            "The filesystem could not attach. No mount location was published.",
        )
        .await;
    assert_eq!(
        fs::metadata(fail).unwrap().len(),
        0,
        "the failed helper did not consume the fixture marker"
    );
    assert_eq!(fs::read_link(&fixture.location).unwrap(), fixture.slot);
    assert!(!mounted_at(&fixture.slot));
    assert_eq!(
        fixture.unmount().await,
        format!("unmount-{}", fixture.original_epoch.trim()),
        "the failed replacement lost the old Unmount action"
    );
    fixture.remount().await;
    fixture.unmount_and_stop().await;
    println!("An attachment failure preserved the old Unmount; the same folder mounted again");
}

/// Retain an additional real kernel attachment at the original slot, so the owner's normal
/// lazy detach can run without removing the last attachment before the second folder choice.
struct ExtraMount(PathBuf);

impl ExtraMount {
    fn stack(slot: &Path) -> Self {
        assert_eq!(mount_depth(slot), 1);
        let result = std::process::Command::new("mount")
            .args(["-n", "--bind", "--"])
            .arg(slot)
            .arg(slot)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "stacking this private FUSE mount: {result:?}"
        );
        let extra = Self(slot.to_owned());
        assert_eq!(mount_depth(slot), 2);
        extra
    }
}

impl Drop for ExtraMount {
    fn drop(&mut self) {
        for _ in 0..2 {
            if !mounted_at(&self.0) {
                break;
            }
            let _ = std::process::Command::new("umount")
                .args(["-n", "-c", "-l", "--"])
                .arg(&self.0)
                .output();
        }
    }
}

fn attached_but_dead(slot: &Path) -> bool {
    mounted_at(slot)
        && fs::symlink_metadata(slot).is_err_and(|error| {
            error.raw_os_error() == Some(rustix::io::Errno::NOTCONN.raw_os_error())
        })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires built volume WASM, desktop helpers and a private unprivileged mount namespace"]
async fn volume_end_to_end_unremembered_attached_dead_slot_is_refused() {
    let mut fixture = Unremembered::mount().await;
    let extra = ExtraMount::stack(&fixture.slot);
    fixture.kill_helper();
    wait_for("a dead but still attached FUSE slot", || {
        attached_but_dead(&fixture.slot).then_some(())
    })
    .await;
    fixture.mounter.restart_guest(&fixture.plugin).await;
    assert!(attached_but_dead(&fixture.slot));
    fixture.mounter.press(&fixture.plugin, "mount-").await;
    fixture
        .mounter
        .showing(
            &fixture.plugin,
            "The mount location is no longer an empty folder of yours or its own previous mount",
        )
        .await;
    assert!(
        attached_but_dead(&fixture.slot),
        "the attached dead slot was adopted"
    );
    assert_eq!(fs::read_link(&fixture.location).unwrap(), fixture.slot);
    assert_eq!(fs::read_dir(fixture.mounter.slots()).unwrap().count(), 1);
    println!(
        "The real chooser refused ENOTCONN while the old FUSE attachment was held in mountinfo"
    );
    drop(extra);
    assert!(
        !mounted_at(&fixture.slot),
        "the test's extra attachment was not cleaned up"
    );
    fixture.mounter.stop().await;
    fixture.publisher.stop().await;
}

/// Whether the chosen place is the person's empty folder again, with no link of a mount left at it.
fn given_back(location: &Path) -> bool {
    fs::symlink_metadata(location).is_ok_and(|metadata| metadata.is_dir())
        && fs::read_dir(location).is_ok_and(|mut entries| entries.next().is_none())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires built volume WASM, desktop helpers and a private unprivileged mount namespace"]
async fn volume_end_to_end_unremembered_owner_restart() {
    let mut fixture = Unremembered::mount().await;
    assert!(mounted_at(&fixture.slot));
    fixture.mounter.process.kill().await.unwrap();
    fixture.mounter = fixture.rig.mounter(true).await;
    wait_for(
        "the restart to detach, discard the unremembered slot and give the chosen folder back",
        || {
            (!mounted_at(&fixture.slot)
                && fs::symlink_metadata(&fixture.slot)
                    .is_err_and(|err| err.kind() == std::io::ErrorKind::NotFound)
                && given_back(&fixture.location))
            .then_some(())
        },
    )
    .await;
    fixture
        .mounter
        .page_until(&fixture.plugin, |view| {
            node_find(view, |node| match node {
                Node::Button { id, .. } if id.starts_with("mount-") => Some(()),
                _ => None,
            })
        })
        .await;
    // Observe at least one 2.5 s background restoration interval after the original offer
    // is visible. The chosen folder stays an empty folder of the person and no slot can reappear.
    let until = Instant::now() + Duration::from_secs(3);
    loop {
        assert!(given_back(&fixture.location));
        assert_eq!(fs::read_dir(fixture.mounter.slots()).unwrap().count(), 0);
        if Instant::now() >= until {
            break;
        }
        sleep(Duration::from_millis(100)).await;
    }
    println!(
        "Owner restart gave the chosen folder back and discarded the unremembered slot; no automatic mount occurred"
    );
    fixture.remount().await;
    fixture.unmount_and_stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires built volume WASM, desktop helpers and a private unprivileged mount namespace"]
async fn volume_end_to_end_unremembered_guest_restart() {
    let fixture = Unremembered::mount().await;
    fixture.mounter.restart_guest(&fixture.plugin).await;
    wait_for(
        "the guest restart to give the chosen folder back and remove the slot nobody can unmount",
        || {
            (!mounted_at(&fixture.slot)
                && given_back(&fixture.location)
                && fs::symlink_metadata(&fixture.slot)
                    .is_err_and(|err| err.kind() == std::io::ErrorKind::NotFound))
            .then_some(())
        },
    )
    .await;
    fixture.remount().await;
    fixture.unmount_and_stop().await;
}
