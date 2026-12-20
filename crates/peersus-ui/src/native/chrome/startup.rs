//! Decide the run before opening an owner. In particular a bad demo flag cannot start a real session.
use super::State;
use crate::native::Action;
#[cfg(not(target_os = "android"))]
use crate::native::App;
use peersus_core::config::Renderer;
use xen::{Scene, Scroll, WindowCommand};

pub(super) fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |t| t.as_secs())
}

#[cfg(not(target_os = "android"))]
pub(in crate::native) fn launch(args: Vec<String>) -> Result<(), String> {
    use crate::link::Session;
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    if crate::launch_env::prepare().is_err() {
        eprintln!(
            "Could not restart the Peersus window to apply its allocator default; continuing"
        );
    }
    if let Some(result) = crate::native::settings::run_renderer_sample(&args) {
        return if result == std::process::ExitCode::SUCCESS {
            Ok(())
        } else {
            Err("Renderer sample failed".to_owned())
        };
    }
    crate::native::fonts::prepare();
    #[cfg(target_os = "linux")]
    if args == [peersus_app::offer_panel::ARGUMENT] {
        return crate::native::receive::panel::run_panel(Session::beside()?);
    }
    if peersus_diagnostics::DEVELOPMENT
        && let Some(dir) = peersus_app::instance::data_directory()
    {
        peersus_diagnostics::incident::install("peersus-ui", &dir);
    }
    #[cfg(feature = "demo")]
    if args
        .iter()
        .any(|a| a == "--demo" || a.starts_with("--demo-"))
    {
        let started = Instant::now();
        let spec = crate::demo::parse(&args)?;
        let mut app = App::new(Session::demo(&spec)?)?;
        app.chrome.probe = spec.probe.map(|run| Probe::new(run, started));
        let unwritten = app.chrome.probe.as_ref().map(Probe::unwritten);
        let shown = if let Some(backend) = spec.renderer {
            let options = window_options(Renderer::Auto).renderer(xen::Renderer::Exact(backend));
            xen::run_with_options(options, app)
                .map_err(|why| format!("The {backend:?} demo renderer failed: {why}"))
        } else {
            window(app)
        };
        // The window closes as usual after measuring, so only the probe knows its report is missing.
        if shown.is_ok()
            && unwritten.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire))
        {
            return Err("Could not write the demo report".to_owned());
        }
        return shown;
    }
    let address = address(&args)?;
    window(App::new(Session::open_with(address)?)?)
}

/// No other argument is a profile, file to send or request to start an owner.
#[cfg(not(target_os = "android"))]
pub(super) fn address(args: &[String]) -> Result<Option<String>, String> {
    match args {
        [] => Ok(None),
        [url] if peersus_core::model::store_link_plugin(url).is_some() => Ok(Some(url.clone())),
        [first, ..] => Err(format!(
            "Unknown argument {first}: this program takes none{}",
            if cfg!(feature = "demo") {
                " outside a --demo run"
            } else {
                ""
            }
        )),
    }
}

/// The undecorated application window. The separate offer panel has its own bounds and level.
pub fn window_options(choice: Renderer) -> xen::WindowOptions {
    let (width, height) = crate::native::INITIAL_WINDOW_SIZE;
    xen::WindowOptions::new("Peersus")
        .app_id(peersus_core::APPLICATION_ID)
        .size(width, height)
        .min_size(Some((760., 560.)))
        .decorations(false)
        .transparent(!cfg!(target_os = "android"))
        .renderer(crate::renderer_settings::engine_renderer(choice))
}

#[cfg(not(target_os = "android"))]
fn window(app: App) -> Result<(), String> {
    let choice = app
        .view
        .as_ref()
        .map(|v| v.settings.renderer)
        .unwrap_or_default();
    xen::run_with_options(window_options(choice), app)
}

impl State {
    pub(in crate::native) fn frame_started(&mut self) {
        #[cfg(all(feature = "demo", not(target_os = "android")))]
        if let Some(probe) = &mut self.probe {
            probe.begin_frame();
        }
    }
    pub(in crate::native) fn frame_finished(&mut self) {
        #[cfg(all(feature = "demo", not(target_os = "android")))]
        if let Some(probe) = &mut self.probe {
            probe.finish_frame();
        }
    }
    pub(in crate::native) fn probe_frame(
        &mut self,
        _scene: &mut Scene<Action>,
        _command: &mut Option<WindowCommand>,
    ) -> Option<Scroll> {
        #[cfg(all(feature = "demo", not(target_os = "android")))]
        if let Some(probe) = &mut self.probe {
            return probe.draw(_scene, _command, self.renderer.as_ref());
        }
        None
    }
}

#[cfg(all(feature = "demo", not(target_os = "android")))]
use crate::probe::Probe;
#[cfg(all(feature = "demo", not(target_os = "android")))]
use std::time::Instant;
