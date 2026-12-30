//! The picture side of the system clipboard by hand, against other programs: `read` writes the picture to standard output,
//! `hold FILE` offers a PNG until it is stopped, `watch` says when one is copied. It works on the clipboard of the display it
//! is started on, so a trial starts it on a display of its own.
use peersus_clipboard_platform::{Reading, desktop::open};
use std::{io::Write, time::Duration};

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    let mut arguments = std::env::args().skip(1);
    let mut owner = open();
    let done = match (arguments.next().as_deref(), arguments.next()) {
        (Some("read"), None) => match owner.picture().await {
            Some(png) => std::io::stdout().write_all(&png).is_ok(),
            None => false,
        },
        (Some("hold"), Some(file)) => {
            let Ok(png) = std::fs::read(file) else {
                return std::process::ExitCode::FAILURE;
            };
            if owner.set_picture(png).await {
                std::future::pending::<()>().await;
            }
            false
        }
        (Some("watch"), None) => loop {
            if let Reading::Picture(png) = owner.observe_all(true).await {
                println!("a picture of {} bytes", png.len());
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        },
        _ => false,
    };
    if done {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    }
}
