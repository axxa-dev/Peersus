//! The graphics choices indexed by Settings search.
use crate::settings_index::Index;

const TITLE: &str = "Graphics renderer";
const COMPARE: &str = "Compare renderers";

pub fn search(index: &mut Index) {
    let gl = if cfg!(target_os = "android") {
        "OpenGL ES"
    } else {
        "OpenGL"
    };
    let names = ["Automatic", "Vulkan", gl, "Software"]
        .map(|name| index.tr(name))
        .join(" · ");
    index.add(TITLE, names);
    if !cfg!(target_os = "android") {
        index.add(COMPARE, index.tr("Frame time, CPU and memory"));
    }
}
