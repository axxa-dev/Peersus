//! Draws an extension as it really runs into PNG files, with no display: the pictures its store listing shows.
//!
//! Each package runs on the demo's own owners in a thrown-away folder (`--demo-extension`: this device and one paired demo
//! device), in the same headless window the screen tests use. It is installed the way a person installs a package from a
//! file: its licence and notice read and accepted on the window, the warning about a package from outside the store read and
//! held. Then everything it can be granted is granted, for no device and for the paired demo device, and its pages are drawn
//! by the CPU. Nothing reaches the person's owner, settings or devices, and every device in the pictures is made up.
//!
//! The program's helpers that run an extension (`peersus-wasm-host`, `peersus-wasm-canvas-host`) must be beside this example,
//! as they are beside the application.
//!
//! Run it:
//!     cargo run -p peersus-ui --example extension_shots --features headless -- OUT_DIR PACKAGE_DIR...
//! Each PACKAGE_DIR is an unpacked extension package (its `plugin.json` beside its program), named by its installation ID;
//! the pictures of `<id>` are `OUT_DIR/<id>/screenshot-<n>.png`, one for each page it adds, then its card in Extensions.
//! Options:
//!     --texts    also print what each picture reads, one line per text

use peersus_core::model::{Command, Snapshot, Standing};
use peersus_ui::headless::Window;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// A phone held upright: the size of the store's pictures.
const PHONE: (f32, f32) = (412., 915.);
/// How long one step (an install, a start, a page drawing its first frame) is given.
const STEP: Duration = Duration::from_secs(20);

fn fail(reason: impl std::fmt::Display) -> ! {
    eprintln!("extension_shots: {reason}");
    std::process::exit(1);
}

/// Turn the window until `ready` holds or `STEP` has passed.
fn settle_until(window: &mut Window, mut ready: impl FnMut(&mut Window) -> bool) -> bool {
    let started = Instant::now();
    while started.elapsed() < STEP {
        window.settle();
        if ready(window) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

/// Turn the window for `time`, so that what the last change started (a page's first frame, a canvas) is drawn.
fn rest(window: &mut Window, time: Duration) {
    let started = Instant::now();
    while started.elapsed() < time {
        window.settle();
        std::thread::sleep(Duration::from_millis(30));
    }
}

fn save(window: &mut Window, path: &Path, texts: bool) {
    if let Err(error) = window.save(path) {
        fail(format!("cannot write {}: {error}", path.display()));
    }
    println!("{}", path.display());
    if texts {
        for text in window.texts() {
            println!("    {text}");
        }
    }
}

fn snapshot(window: &Window) -> std::sync::Arc<Snapshot> {
    window
        .owner_snapshot()
        .unwrap_or_else(|| fail("the window has no owner"))
}

/// Install the staged package through the window, as a person does, and grant it everything it can be granted.
fn install(window: &mut Window, id: &str) {
    let middle = (f64::from(PHONE.0) / 2., f64::from(PHONE.1) / 2.);
    let shown = settle_until(window, |window| {
        window.click_text("Install") || {
            window.scroll(middle, (0., -300.));
            false
        }
    });
    if !shown {
        fail(format!(
            "{id}: the package waiting to be installed was not shown"
        ));
    }
    let accepted = settle_until(window, |window| {
        if window.click_text("Next") {
            return false;
        }
        if window.shows("Hold to confirm") {
            // The warning is read to its end before it can be held.
            for _ in 0..30 {
                window.scroll(middle, (0., -2000.));
            }
            window.hold_text("Hold to confirm", Duration::from_secs(4));
            return false;
        }
        window.click_text("Accept TOS")
    });
    if !accepted {
        fail(format!(
            "{id}: its licence and notice could not be accepted: {:?}",
            window.texts()
        ));
    }
    let running = |snapshot: &Snapshot| {
        snapshot
            .plugins
            .iter()
            .find(|plugin| plugin.id.as_str() == id)
            .filter(|plugin| plugin.standing == Standing::Ready)
            .cloned()
    };
    if !settle_until(window, |window| running(&snapshot(window)).is_some()) {
        fail(format!("{id}: it was not installed"));
    }
    let info =
        running(&snapshot(window)).unwrap_or_else(|| fail(format!("{id}: it was not installed")));
    let grants = |list: &[peersus_api::permission::Permission]| {
        peersus_core::plugins::Grants::new(list.iter().cloned())
            .unwrap_or_else(|_| fail(format!("{id}: its grants")))
    };
    if !info.grantable.outright.is_empty() {
        window.command(Command::SetGrants {
            plugin: info.id.clone(),
            peer: None,
            grants: grants(&info.grantable.outright),
        });
    }
    if !info.grantable.per_device.is_empty() {
        for peer in snapshot(window).peers.iter() {
            window.command(Command::SetGrants {
                plugin: info.id.clone(),
                peer: Some(peer.id.clone()),
                grants: grants(&info.grantable.per_device),
            });
        }
    }
    rest(window, Duration::from_secs(3));
}

/// Remove every `null` field, at any depth, and what the owner adds to a page it checked (the devices a device picker
/// lists, which the window fills in again from its own devices): the page as an extension sends it.
fn drop_nulls(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(map) => {
            map.retain(|_, field| !field.is_null());
            if map.get("k").and_then(|kind| kind.as_str()) == Some("devices") {
                map.remove("entries");
            }
            map.values_mut().for_each(drop_nulls);
        }
        serde_json::Value::Array(items) => items.iter_mut().for_each(drop_nulls),
        _ => {}
    }
}

fn main() {
    let mut texts = false;
    let mut paths = Vec::new();
    for argument in std::env::args().skip(1) {
        if argument == "--texts" {
            texts = true;
        } else if argument.starts_with("--") {
            fail(format!(
                "takes an output directory, packages and --texts, not {argument:?}"
            ));
        } else {
            paths.push(PathBuf::from(argument));
        }
    }
    if paths.len() < 2 {
        fail("name the directory the pictures go to, then at least one unpacked package");
    }
    let out = paths.remove(0);
    for package in paths {
        let manifest: serde_json::Value = std::fs::read(package.join("plugin.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_else(|| fail(format!("{} has no readable plugin.json", package.display())));
        let id = package
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_else(|| fail(format!("{} has no name", package.display())))
            .to_owned();
        let pages: Vec<String> = manifest["contributions"]["pages"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|page| page["label"].as_str().map(str::to_owned))
            .collect();
        let folder = out.join(&id);
        if let Err(error) = std::fs::create_dir_all(&folder) {
            fail(format!("cannot create {}: {error}", folder.display()));
        }
        let args = [
            format!("--demo-extension={}", package.display()),
            "--demo-theme=dark".to_owned(),
            "--demo-page=plugins".to_owned(),
        ];
        let mut window = Window::open(&args, PHONE).unwrap_or_else(|reason| fail(reason));
        install(&mut window, &id);
        // Its pages are drawn in its card in Extensions: the window turns down to the card, and the page each draws there
        // is taken as the owner holds it, for the application's headless page drawing to show whole
        // (`draws_extension_pages_from_files`).
        let middle = (f64::from(PHONE.0) / 2., f64::from(PHONE.1) / 2.);
        let wanted = pages.len();
        let mut shot = 0;
        let mut held = std::collections::BTreeMap::new();
        let _ = settle_until(&mut window, |window| {
            for view in snapshot(window)
                .page_views
                .iter()
                .filter(|view| view.plugin.as_str() == id)
            {
                held.insert(view.page.clone(), view.view.clone());
            }
            if held.len() >= wanted {
                return true;
            }
            window.scroll(middle, (0., -200.));
            false
        });
        rest(&mut window, Duration::from_secs(4));
        for view in snapshot(&window)
            .page_views
            .iter()
            .filter(|view| view.plugin.as_str() == id)
        {
            held.insert(view.page.clone(), view.view.clone());
        }
        for (page, view) in held {
            // As an extension sends it: an empty optional field is left out, which is what the page parser takes.
            let mut value =
                serde_json::to_value(&view).unwrap_or_else(|_| fail(format!("{id}: {page}")));
            drop_nulls(&mut value);
            let json =
                serde_json::to_vec_pretty(&value).unwrap_or_else(|_| fail(format!("{id}: {page}")));
            let path = folder.join(format!("{id}-{page}-phone.json"));
            if let Err(error) = std::fs::write(&path, json) {
                fail(format!("cannot write {}: {error}", path.display()));
            }
            println!("{}", path.display());
            shot += 1;
        }
        // Its card, heading at the top of the screen: what it offers in Extensions, for one that adds no page of its own.
        for _ in 0..20 {
            let Some((_, top, _, _)) = window.text_area(&id) else {
                break;
            };
            let off = f64::from(top) - 96.;
            if off.abs() < 8. {
                break;
            }
            window.scroll(middle, (0., -off));
            rest(&mut window, Duration::from_millis(300));
        }
        save(&mut window, &folder.join("card.png"), texts);
        if shot == 0 {
            eprintln!("extension_shots: {id}: no page of its own; its card is the picture");
        }
    }
}
