#![cfg_attr(windows, windows_subsystem = "windows")]
// The shipped window is not a console program: on Windows it would otherwise open a terminal
// beside it. A failure is still a nonzero exit code; the diagnostics line it writes only has
// nowhere to show itself there, which is right for a window.
fn main() -> std::process::ExitCode {
    peersus_diagnostics::system_copy::leave_no_core();
    let _diagnostics = match peersus_diagnostics::init("ui") {
        Ok(guard) => Some(guard),
        Err(reason) => {
            eprintln!("{reason}");
            None
        }
    };
    match peersus_ui::native::run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(reason) => {
            eprintln!("{reason}");
            std::process::ExitCode::FAILURE
        }
    }
}
