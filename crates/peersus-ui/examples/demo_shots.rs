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
//!     --site     draw the website's six dark, double-density pictures instead

use peersus_ui::native::INITIAL_WINDOW_SIZE;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use xen::{Headless, Primitive, Render, Role};

type Size = (u32, u32);
const DESKTOP: Size = (INITIAL_WINDOW_SIZE.0 as u32, INITIAL_WINDOW_SIZE.1 as u32);
const NARROW: Size = (412, 915);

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
        .flat_map(|&p| [(p >> 16) as u8, (p >> 8) as u8, p as u8, 255])
        .collect();
    if let Err(error) = image::save_buffer(&path, &pixels, width, height, image::ColorType::Rgba8) {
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

/// Same read-only fixture as the window, at the site's fixed density and device counts.
fn site_shots(out: &Path, texts: bool) {
    const SCALE: u32 = 2;
    let shoot = |name: &str, page: &str, size: Size, option: &str| {
        let args = [
            "--demo-theme=dark".to_owned(),
            format!("--demo-page={page}"),
            "--demo-peers=3".to_owned(),
            option.to_owned(),
        ];
        let mut window = open(&args, size, SCALE);
        // Let the fixture's update toast expire on Xen's virtual clock, not the wall clock.
        window.advance(Duration::from_secs(10));
        window.frame();
        save(
            &mut window,
            (size.0 * SCALE, size.1 * SCALE),
            out.join(format!("{name}.png")),
            texts,
        );
    };
    for page in ["send", "receive", "peers", "transfers"] {
        shoot(&format!("phone-{page}"), page, NARROW, "--demo-transfers=6");
    }
    shoot(
        "phone-store",
        "send",
        NARROW,
        "--demo-link=peersus://store/synthetic-maps",
    );
    shoot("desktop-send", "send", DESKTOP, "--demo-transfers=6");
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
        if !window.click_on(Role::Tab, tab) {
            eprintln!("error: demo_shots: Settings shows no {tab} tab");
            std::process::exit(1);
        }
        settle(&mut window);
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
