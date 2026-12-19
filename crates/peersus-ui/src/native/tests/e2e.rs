//! One mounted application and a private in-process owner per device. Owner snapshots
//! are evidence only: actions go through Xen's hit testing, focus and event routing.
mod extensions;
mod files;
mod pairing;
mod window;

use crate::native::{
    send::tests::{DESK, Window, connected, runtime, shows},
    tests::rest,
};
use crate::{demo_owner, link::Session};
use peersus_app::{plugin_host::Registry, runtime::Runtime};
use peersus_core::model::{PeerId, Snapshot};
use peersus_net::invitation::Invitation;
use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use xen::{KeyValue, Keystroke, Modifiers, Pointer, Role, Scroll};

struct Device {
    // Drop the window and runtime before cleaning up their private directory.
    window: Window,
    session: Arc<Session>,
    key: iroh::SecretKey,
    selection: files::Selection,
    root: tempfile::TempDir,
    name: &'static str,
}

fn devices<const N: usize>(names: [&'static str; N]) -> [Device; N] {
    let devices = names.map(|name| {
        Device::start(
            name,
            tempfile::tempdir().unwrap(),
            iroh::SecretKey::generate(),
            Registry::default(),
            std::convert::identity,
        )
    });
    for (index, device) in devices.iter().enumerate() {
        let initial = device.snapshot();
        assert!(initial.peers.is_empty() && initial.pairing.is_empty());
        for other in &devices[..index] {
            assert!(device.key.public() != other.key.public());
        }
    }
    devices
}

impl Device {
    fn start(
        name: &'static str,
        root: tempfile::TempDir,
        key: iroh::SecretKey,
        plugins: Registry,
        prepare: impl FnOnce(Runtime) -> Runtime,
    ) -> Self {
        // demo_owner uses the display name as a directory component.
        assert_eq!(Path::new(name).file_name(), Some(OsStr::new(name)));
        let inbox = root.path().join(name).join("inbox");
        std::fs::create_dir_all(&inbox).unwrap();
        let executor = runtime();
        let held = peersus_net::held::Held::default();
        let selection = files::Selection::default();
        let (client, _) = executor
            .block_on(demo_owner::start_device(
                root.path(),
                name,
                held.clone(),
                plugins,
                prepare,
                key.clone(),
                Some(inbox),
            ))
            .expect("start a temporary loopback device");
        let initial = client.snapshot();
        assert!(initial.settings.auto_save);
        let network = &initial.settings.network;
        assert!(network.bind.is_some_and(|ip| ip.is_loopback()));
        assert!(!network.allow_relay && !initial.settings.nearby_send);
        let mut session = Session::over(client, executor);
        // A developer's PEERSUS_PAGE override must not open another page on startup.
        let mounted = Arc::get_mut(&mut session).unwrap();
        mounted.start = Some((crate::Page::Send, crate::view::SettingsTab::Overview));
        mounted.platform.file_picker = Some(files::picker(held, selection.clone()));
        let mut window = connected(session.clone(), DESK);
        rest(&mut window);
        Self {
            window,
            session,
            selection,
            root,
            name,
            key,
        }
    }

    fn snapshot(&self) -> Arc<Snapshot> {
        self.session.link.as_ref().unwrap().client().snapshot()
    }

    fn inbox(&self) -> PathBuf {
        self.root.path().join(self.name).join("inbox")
    }

    fn rebuild(mut self) -> Self {
        drop(self.window);
        self.window = connected(self.session.clone(), DESK);
        rest(&mut self.window);
        self
    }

    /// End the owner's runtime now, retaining only this test's files and volatile key.
    fn disconnect(self) -> impl FnOnce() -> Self {
        drop(self.window);
        drop(self.session);
        move || {
            Self::start(
                self.name,
                self.root,
                self.key,
                Registry::default(),
                std::convert::identity,
            )
        }
    }

    fn id(&self) -> PeerId {
        PeerId(self.key.public().to_string())
    }

    fn check_invitation(&self, code: &str) {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let address = Invitation::decode(code, now.as_secs()).unwrap().address;
        assert!(
            address.id == self.key.public(),
            "unexpected invitation identity"
        );
        assert!(
            address.ip_addrs().next().is_some()
                && address.addrs.iter().all(|route| matches!(route,
                    iroh::TransportAddr::Ip(addr) if addr.ip().is_loopback() && addr.port() != 0)),
            "refusing an invitation outside the test loopback"
        );
    }

    fn shortcut(&mut self, letter: &str) {
        self.key(Keystroke::new(KeyValue::Character(letter)).modifiers(Modifiers::CONTROL));
    }

    fn tab(&mut self, name: &str) {
        self.press(Role::Tab, name);
        rest(&mut self.window);
    }

    fn has(&self, role: Role, name: &str) -> bool {
        self.window.find(role, name).is_some()
    }

    fn shows(&self, text: &str) -> bool {
        shows(&self.window, text)
    }

    /// Let scheduled transitions (including a toast's first visible frame) run as well
    /// as redraws requested by the owner. Headless time does not advance on its own.
    #[track_caller]
    fn wait(&mut self, what: &str, visible: impl Fn(&Self) -> bool) {
        self.wait_for(Duration::from_secs(20), what, visible);
    }

    #[track_caller]
    fn wait_for(&mut self, timeout: Duration, what: &str, visible: impl Fn(&Self) -> bool) {
        let mut last = Instant::now();
        let deadline = last + timeout;
        while !visible(self) {
            let now = Instant::now();
            assert!(
                now < deadline,
                "{}: timed out waiting for {what}",
                self.name
            );
            self.window.advance(now - last);
            last = now;
            if self.window.needs_frame() {
                self.window.frame();
            } else {
                std::thread::park_timeout(Duration::from_millis(2));
            }
        }
    }

    #[track_caller]
    fn press(&mut self, role: Role, name: &str) {
        assert!(
            self.window.click_on(role, name),
            "{}: missing or covered {role:?} {name:?}",
            self.name
        );
        self.window.frame();
    }

    #[track_caller]
    fn centre(&self, (role, name): (Role, &str)) -> (f32, f32) {
        let region = self
            .window
            .find(role, name)
            .unwrap_or_else(|| panic!("{}: missing {role:?} {name:?}", self.name));
        let r = region.bounds;
        (r.x + r.w * 0.5, r.y + r.h * 0.5)
    }

    fn drag(&mut self, from: (Role, &str), to: (Role, &str)) {
        let (x, y) = self.centre(from);
        let (end_x, end_y) = self.centre(to);
        self.window.press(Pointer::Mouse, x, y);
        self.window.move_to(Pointer::Mouse, end_x, end_y);
        self.window.release(Pointer::Mouse, end_x, end_y);
        self.window.frame();
    }

    fn wheel(&mut self, over: (Role, &str), by: Scroll) {
        let (x, y) = self.centre(over);
        self.window.wheel(x, y, by);
        self.window.frame();
    }

    fn key(&mut self, stroke: Keystroke<'_>) {
        self.window.key(stroke);
        self.window.key_up(stroke);
        self.window.frame();
    }

    fn type_text(&mut self, text: &str) {
        self.window.type_text(text);
        self.window.frame();
    }
}
