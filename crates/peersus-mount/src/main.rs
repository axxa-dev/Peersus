//! Packaged Linux FUSE adapter. Only the owner can supply its private socket pairs.
#![forbid(unsafe_code)]

#[cfg(target_os = "linux")]
mod linux;

fn main() -> std::process::ExitCode {
    #[cfg(target_os = "linux")]
    if linux::run().is_ok() {
        return std::process::ExitCode::SUCCESS;
    }
    std::process::ExitCode::FAILURE
}
