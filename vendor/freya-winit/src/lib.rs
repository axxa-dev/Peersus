pub mod reexports {
    pub use winit;
}

use std::{
    any::Any,
    cell::RefCell,
    rc::Rc,
    sync::Arc,
};

use freya_core::{
    integration::GlobalContexts,
    prelude::{
        GlobalTasks,
        Platform,
    },
};
use winit::error::EventLoopError;

use crate::{
    config::LaunchConfig,
    drivers::GraphicsContext,
    renderer::{
        LaunchHandle,
        RendererAppMessage,
        RendererMessage,
        WinitRenderer,
    },
};
mod accessibility;
mod clipboard;
pub mod config;
mod data_transfer;
mod drag_preview;
mod drivers;
pub mod extensions;
pub mod integration;
mod platform_drag;
pub mod plugins;
pub mod renderer;
#[cfg(feature = "tray")]
mod tray_icon;
mod window;
mod winit_mappings;

pub use extensions::*;
use futures_util::task::{
    ArcWake,
    waker,
};

use crate::renderer::RendererSender;

pub mod winit {
    pub use winit::*;
}

#[cfg(feature = "tray")]
pub mod tray {
    pub use tray_icon::*;

    pub use crate::tray_icon::*;
}

/// An error that stopped the application from launching or running.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum LaunchError {
    #[error("Failed to create event loop: {0}")]
    CreateEventLoop(#[source] EventLoopError),
    #[error("Failed to run event loop: {0}")]
    RunEventLoop(#[source] EventLoopError),
    #[error("Failed to load font {0}")]
    LoadFont(String),
    #[error("Failed to initialize software renderer: {0}")]
    SoftwareRenderer(#[source] Box<dyn std::error::Error>),
    #[error("The application panicked")]
    Panic(Box<dyn Any + Send>),
}

/// Launch the application.
///
/// If a custom event loop was provided via [`LaunchConfig::with_event_loop`], it will be used.
/// Otherwise a default one is created.
pub fn launch(launch_config: LaunchConfig) {
    let result = try_launch(launch_config);

    #[cfg(all(
        feature = "crash-dialog",
        not(debug_assertions),
        any(target_os = "linux", target_os = "macos", target_os = "windows")
    ))]
    if let Err(error) = &result {
        let description = match error {
            LaunchError::Panic(payload) => payload
                .downcast_ref::<&str>()
                .map(|message| (*message).to_owned())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| error.to_string()),
            _ => error.to_string(),
        };
        rfd::MessageDialog::new()
            .set_title("Fatal Error")
            .set_description(description)
            .set_level(rfd::MessageLevel::Error)
            .show();
        std::process::exit(1);
    }

    result.expect("The application crashed");
}

/// Launch the application and return a [`LaunchError`] on failure.
pub fn try_launch(launch_config: LaunchConfig) -> Result<(), LaunchError> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| launch_inner(launch_config)))
        .map_err(LaunchError::Panic)?
}

fn launch_inner(mut launch_config: LaunchConfig) -> Result<(), LaunchError> {
    use std::collections::HashMap;

    use freya_engine::prelude::{
        FontCollection,
        FontMgr,
        SkData,
        TypefaceFontProvider,
        register_font_typeface,
    };
    use winit::event_loop::EventLoop;

    let event_loop = match launch_config.event_loop.take() {
        Some(event_loop) => event_loop,
        None => EventLoop::builder()
            .build()
            .map_err(LaunchError::CreateEventLoop)?,
    };

    let (sender, receiver) = std::sync::mpsc::channel();
    let proxy = RendererSender::new(event_loop.create_proxy(), sender);

    let mut font_collection = FontCollection::new();
    let def_mgr = FontMgr::default();
    let font_mgr = FontMgr::custom_empty().unwrap_or_default();
    let mut provider = TypefaceFontProvider::new();
    for (font_name, font_data) in &launch_config.embedded_fonts {
        let typeface = font_mgr
            .new_from_data(SkData::new_copy(font_data), None)
            .ok_or_else(|| LaunchError::LoadFont(font_name.to_string()))?;
        register_font_typeface(&mut provider, font_name.as_ref(), typeface);
    }
    let font_mgr: FontMgr = provider.clone().into();
    font_collection.set_default_font_manager(def_mgr, None);
    font_collection.set_dynamic_font_manager(font_mgr.clone());
    font_collection.paragraph_cache_mut().turn_on(false);

    struct FuturesWaker(RendererSender);

    impl ArcWake for FuturesWaker {
        fn wake_by_ref(arc_self: &Arc<Self>) {
            _ = arc_self
                .0
                .send_message(RendererMessage::App(RendererAppMessage::PollFutures));
        }
    }

    let waker = waker(Arc::new(FuturesWaker(proxy.clone())));

    let global_contexts = GlobalContexts::register();
    global_contexts.insert_context(Platform::new({
        let proxy = proxy.clone();
        move |event| {
            let _ = proxy.send_message(RendererMessage::App(RendererAppMessage::Command(event)));
        }
    }));
    global_contexts.insert_context(crate::clipboard::create_clipboard(proxy.clone()));
    for insert_global in launch_config.globals {
        insert_global(&global_contexts);
    }

    let global_tasks = global_contexts.insert_context(GlobalTasks::new(waker));
    for task in launch_config.tasks {
        global_tasks.spawn(task(LaunchHandle(proxy.clone())));
    }

    let launch_error = Rc::new(RefCell::new(None));
    let renderer = WinitRenderer {
        launch_error: launch_error.clone(),
        windows: HashMap::default(),
        global_contexts,
        #[cfg(feature = "tray")]
        tray: launch_config.tray,
        #[cfg(feature = "tray")]
        tray_icon: None,
        resumed: false,
        proxy,
        messages: receiver,
        clipboard_reads: HashMap::default(),
        font_provider: provider,
        font_manager: font_mgr,
        font_collection,
        windows_configs: launch_config.windows_configs,
        plugins: launch_config.plugins,
        fallback_fonts: launch_config.fallback_fonts,
        exit_on_close: launch_config.exit_on_close,
        gpu_resource_cache_limit: launch_config.gpu_resource_cache_limit,
        graphics_context: GraphicsContext::default(),
    };

    #[cfg(feature = "tray")]
    {
        use crate::tray::{
            TrayEvent,
            TrayIconEvent,
            menu::MenuEvent,
        };

        let proxy = renderer.proxy.clone();
        MenuEvent::set_event_handler(Some(move |event| {
            let _ = proxy.send_message(RendererMessage::Tray(TrayEvent::Menu(event)));
        }));
        let proxy = renderer.proxy.clone();
        TrayIconEvent::set_event_handler(Some(move |event| {
            let _ = proxy.send_message(RendererMessage::Tray(TrayEvent::Icon(event)));
        }));
    }

    let result = event_loop.run_app(Box::new(renderer));
    if let Some(error) = launch_error.borrow_mut().take() {
        return Err(error);
    }
    result.map_err(LaunchError::RunEventLoop)
}
