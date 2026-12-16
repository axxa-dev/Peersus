use std::borrow::Cow;

use crate::platform::TargetPlatform;

pub fn default_fonts() -> Vec<Cow<'static, str>> {
    system_ui_fonts()
        .iter()
        .copied()
        .chain(["Noto Sans", "Arial"])
        .map(Cow::Borrowed)
        .collect()
}

pub(crate) fn system_ui_fonts() -> &'static [&'static str] {
    match TargetPlatform::detect() {
        TargetPlatform::Windows => &["Segoe UI", "Segoe UI Emoji"],
        TargetPlatform::MacOs => &[".AppleSystemUIFont"],
        TargetPlatform::Linux => &["Ubuntu", "Adwaita Sans"],
        TargetPlatform::Android => &["Roboto"],
        TargetPlatform::Ios | TargetPlatform::Unknown => &[],
    }
}

/// Returns the platform's monospace families in preference order.
pub fn default_monospace_fonts() -> Vec<Cow<'static, str>> {
    let platform_fonts: &[&str] = match TargetPlatform::detect() {
        TargetPlatform::Windows => &["Cascadia Mono", "Consolas"],
        TargetPlatform::MacOs => &["Menlo"],
        TargetPlatform::Linux => &["Ubuntu Mono", "Adwaita Mono", "DejaVu Sans Mono"],
        TargetPlatform::Android => &["monospace"],
        TargetPlatform::Ios | TargetPlatform::Unknown => &[],
    };

    platform_fonts
        .iter()
        .copied()
        .chain(["Noto Sans Mono", "Courier New"])
        .map(Cow::Borrowed)
        .collect()
}
