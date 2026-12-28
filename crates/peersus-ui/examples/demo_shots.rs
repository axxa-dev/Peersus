//! Draws every screen of the read-only demo into PNG files, with no display.
//!
//! The pictures come from Xen's headless host: the real scene and layout on the demo's
//! synthetic fixture, drawn by the CPU after advancing its virtual clock. They are for looking at a
//! change before and after, and for a pull request; they are not a photograph of the desktop
//! window (no GPU surface, no window system), and every device and name in them is made up.
//!
//! Run it:
//!     cargo run -p peersus-ui --example demo_shots --features demo -- OUT_DIR
//! Options:
//!     --texts    also print what each screen reads, one line per text
//!     --site     draw the dark, dense pictures of the website and of the Android listing instead

use peersus_ui::native::INITIAL_WINDOW_SIZE;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use xen::{Headless, Primitive, Render, Role};

type Size = (u32, u32);
const DESKTOP: Size = (INITIAL_WINDOW_SIZE.0 as u32, INITIAL_WINDOW_SIZE.1 as u32);
const NARROW: Size = (412, 915);
/// A phone as a store shows it: at most twice as high as it is wide.
const LISTED: Size = (412, 824);

const PAGES: [&str; 5] = ["send", "receive", "peers", "transfers", "settings"];
/// The tabs of Settings, by the words their sidebar entries read.
const TABS: [&str; 7] = [
    "Device",
    "Appearance",
    "Themes",
    "Network",
    "Extensions",
    "Permissions",
    "About",
];
/// Upright and tall enough that the compact form's Settings, which is one page of every
/// section, is drawn without scrolling: for reading it end to end, not a size any window
/// opens at.
const WHOLE: Size = (480, 7200);

fn settle(window: &mut Headless<impl Render>) {
    window.frame();
    window.advance(Duration::from_millis(600));
    window.frame();
}

fn open(args: &[String], (width, height): Size, scale: u32) -> Headless<impl Render> {
    match peersus_ui::native::demo_window(args) {
        Ok(app) => {
            let mut window =
                Headless::new(app, width * scale, height * scale).with_scale(scale as f32);
            settle(&mut window);
            window
        }
        Err(reason) => {
            eprintln!("demo_shots: {reason}");
            std::process::exit(1);
        }
    }
}

fn save(window: &mut Headless<impl Render>, (width, height): Size, path: PathBuf, texts: bool) {
    let pixels: Vec<_> = window
        .pixels()
        .iter()
        .flat_map(|&p| [(p >> 16) as u8, (p >> 8) as u8, p as u8])
        .collect();
    if let Err(error) = image::save_buffer(&path, &pixels, width, height, image::ColorType::Rgb8) {
        eprintln!("demo_shots: cannot write {}: {error}", path.display());
        std::process::exit(1);
    }
    println!("{}", path.display());
    if texts {
        let scene = window.scene();
        for item in &scene.primitives {
            if let Primitive::Text { range, .. } = item {
                println!("    {}", &scene.text[range.clone()]);
            }
        }
    }
}

/// Turns Settings to one of its tabs. A phone has them all on one page, which slides to the place.
fn go_to(window: &mut Headless<impl Render>, tab: &str) {
    if !window.click_on(Role::Tab, tab) {
        eprintln!("error: demo_shots: Settings shows no {tab} tab");
        std::process::exit(1);
    }
    for _ in 0..60 {
        window.frame();
        window.advance(Duration::from_millis(16));
    }
    settle(window);
}

/// Same read-only fixture as the window, at a fixed density and device counts.
fn site_shots(out: &Path, texts: bool) {
    const SIX: &str = "--demo-transfers=6";
    const NONE: &str = "--demo-transfers=0";
    const STORE: &str = "--demo-link=peersus://store/synthetic-maps";
    // The picture, its page and tab of Settings, its size and density, and what else the demo is told.
    let shots = [
        ("phone-send", "send", None, NARROW, 2, SIX),
        ("phone-receive", "receive", None, NARROW, 2, SIX),
        ("phone-peers", "peers", None, NARROW, 2, SIX),
        ("phone-transfers", "transfers", None, NARROW, 2, SIX),
        ("phone-store", "send", None, NARROW, 2, STORE),
        ("desktop-send", "send", None, DESKTOP, 2, SIX),
        // In the order the listing shows them.
        ("listing-1", "send", None, LISTED, 3, NONE),
        ("listing-2", "peers", None, LISTED, 3, NONE),
        ("listing-3", "settings", Some("Themes"), LISTED, 3, NONE),
    ];
    for (name, page, tab, size, scale, option) in shots {
        let args = [
            "--demo-theme=dark".to_owned(),
            format!("--demo-page={page}"),
            "--demo-peers=3".to_owned(),
            option.to_owned(),
        ];
        let mut window = open(&args, size, scale);
        if let Some(tab) = tab {
            go_to(&mut window, tab);
        }
        // Let the fixture's update toast expire on Xen's virtual clock, not the wall clock.
        window.advance(Duration::from_secs(10));
        window.frame();
        save(
            &mut window,
            (size.0 * scale, size.1 * scale),
            out.join(format!("{name}.png")),
            texts,
        );
    }
}

fn main() {
    let mut out = None;
    let mut texts = false;
    let mut site = false;
    for argument in std::env::args().skip(1) {
        if argument == "--texts" {
            texts = true;
        } else if argument == "--site" {
            site = true;
        } else if argument.starts_with("--") || out.is_some() {
            eprintln!(
                "demo_shots takes one output directory, --site and --texts, not {argument:?}"
            );
            std::process::exit(2);
        } else {
            out = Some(PathBuf::from(argument));
        }
    }
    let Some(out) = out else {
        eprintln!("demo_shots: name the directory the pictures go to");
        std::process::exit(2);
    };
    if let Err(error) = std::fs::create_dir_all(&out) {
        eprintln!("demo_shots: cannot create {}: {error}", out.display());
        std::process::exit(1);
    }
    if site {
        return site_shots(&out, texts);
    }
    for (layout, size) in [("desktop", DESKTOP), ("narrow", NARROW)] {
        for page in PAGES {
            let args = [
                format!("--demo-page={page}"),
                "--demo-peers=5".to_owned(),
                "--demo-transfers=8".to_owned(),
            ];
            let mut window = open(&args, size, 1);
            save(
                &mut window,
                size,
                out.join(format!("{layout}-{page}.png")),
                texts,
            );
        }
    }
    let settings = ["--demo-page=settings".to_owned()];
    for tab in TABS {
        let mut window = open(&settings, DESKTOP, 1);
        go_to(&mut window, tab);
        let name = format!("desktop-settings-{}.png", tab.to_lowercase());
        save(&mut window, DESKTOP, out.join(name), texts);
    }
    let mut whole = open(&settings, WHOLE, 1);
    save(
        &mut whole,
        WHOLE,
        out.join("compact-settings-whole.png"),
        texts,
    );
}
