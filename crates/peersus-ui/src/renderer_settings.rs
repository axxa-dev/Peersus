//! Graphics preferences shared by startup, Settings search and the live renderer report.
use crate::settings_index::Index;
use peersus_core::config::Renderer;
use xen::Backend;

const TITLE: &str = "Graphics renderer";
const COMPARE: &str = "Compare renderers";

/// The renderers this build can start, in Automatic's order. The engine's `wgpu` builds Metal (and Vulkan
/// through MoltenVK) on Apple systems, where OpenGL would need ANGLE, which it does not enable; elsewhere it
/// builds Vulkan and OpenGL. The picker, the search and the comparison all offer exactly these.
pub(crate) const BACKENDS: [Backend; 3] = [
    #[cfg(target_vendor = "apple")]
    Backend::Metal,
    Backend::Vulkan,
    #[cfg(not(target_vendor = "apple"))]
    Backend::OpenGl,
    Backend::Software,
];

pub(crate) fn backend_name(backend: Backend) -> &'static str {
    match backend {
        Backend::Metal => "Metal",
        Backend::Vulkan => "Vulkan",
        Backend::OpenGl if cfg!(target_os = "android") => "OpenGL ES",
        Backend::OpenGl => "OpenGL",
        Backend::Software => "Software",
    }
}

/// What a renderer that did not start (or stopped) says, as a message with a `{renderer}` slot.
/// The Appearance card and the diagnostics report both use it, so they never disagree.
pub(crate) fn failure_words(failure: xen::RendererFailure) -> &'static str {
    match failure {
        xen::RendererFailure::NotCompiled => "{renderer} is not included in this build.",
        xen::RendererFailure::SoftwareAdapter => {
            "Automatic selection skipped the basic {renderer} software adapter."
        }
        xen::RendererFailure::Presentation => {
            "{renderer} stopped working while this window was open."
        }
        _ => "{renderer} could not start on this display.",
    }
}

pub(crate) fn saved_backend(saved: Renderer) -> Option<Backend> {
    match saved {
        Renderer::Auto => None,
        Renderer::Metal => Some(Backend::Metal),
        Renderer::Vulkan => Some(Backend::Vulkan),
        Renderer::OpenGl => Some(Backend::OpenGl),
        Renderer::Software => Some(Backend::Software),
    }
}

/// The saved preference that names `backend`.
pub(crate) fn preference(backend: Backend) -> Renderer {
    match backend {
        Backend::Metal => Renderer::Metal,
        Backend::Vulkan => Renderer::Vulkan,
        Backend::OpenGl => Renderer::OpenGl,
        Backend::Software => Renderer::Software,
    }
}

/// The engine's renderer for a saved preference. Automatic on a Linux system with no graphics device at all goes
/// straight to the software renderer: probing Vulkan and OpenGL there finds only Mesa's CPU drivers, which Automatic
/// rejects but which stay loaded in the process (measured on a display without a GPU: 83 MB of window memory instead of
/// 31 MB). A named preference is always honoured.
pub(crate) fn engine_renderer(saved: Renderer) -> xen::Renderer {
    match saved_backend(saved) {
        Some(backend) => xen::Renderer::Prefer(backend),
        None if !graphics_device() => xen::Renderer::Prefer(Backend::Software),
        None => xen::Renderer::Auto,
    }
}

#[cfg(target_os = "linux")]
fn graphics_device() -> bool {
    graphics_device_in(std::path::Path::new("/dev"))
}

/// Every GPU a Linux driver offers to a program has a render node (`dri/renderD*`); NVIDIA's own driver without its DRM
/// module has `nvidiactl` and WSL's GPU is `dxg`. A folder that cannot be read counts as having one, so that a check that
/// cannot be made never takes a GPU away.
#[cfg(target_os = "linux")]
fn graphics_device_in(dev: &std::path::Path) -> bool {
    if dev.join("nvidiactl").exists() || dev.join("dxg").exists() {
        return true;
    }
    match std::fs::read_dir(dev.join("dri")) {
        Ok(entries) => entries
            .flatten()
            .any(|entry| entry.file_name().as_encoded_bytes().starts_with(b"renderD")),
        Err(error) => error.kind() != std::io::ErrorKind::NotFound,
    }
}

#[cfg(not(target_os = "linux"))]
fn graphics_device() -> bool {
    true
}

pub fn search(index: &mut Index) {
    let mut names = index.tr("Automatic");
    for backend in BACKENDS {
        names.push_str(" · ");
        names.push_str(&index.tr(backend_name(backend)));
    }
    index.add(TITLE, names);
    if !cfg!(target_os = "android") {
        index.add(COMPARE, index.tr("Frame time, CPU and memory"));
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::graphics_device_in;
    use std::fs;

    #[test]
    fn only_a_system_without_any_graphics_device_skips_the_gpu_probe() {
        let dev = tempfile::tempdir().unwrap();
        // No `dri` folder at all, then one with only a display node: no device a program could render on.
        assert!(!graphics_device_in(dev.path()));
        fs::create_dir(dev.path().join("dri")).unwrap();
        fs::write(dev.path().join("dri/card0"), []).unwrap();
        assert!(!graphics_device_in(dev.path()));
        fs::write(dev.path().join("dri/renderD128"), []).unwrap();
        assert!(graphics_device_in(dev.path()));
        for node in ["nvidiactl", "dxg"] {
            let other = tempfile::tempdir().unwrap();
            fs::write(other.path().join(node), []).unwrap();
            assert!(graphics_device_in(other.path()), "{node}");
        }
    }
}
