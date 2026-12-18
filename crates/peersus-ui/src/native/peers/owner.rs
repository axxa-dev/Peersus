//! Commands whose answers belong to the control that asked. Dropping a request drops its reply
//! slot, so a result for an earlier code, address or picker can never overwrite its successor.
use super::super::{room::Cx, send::SendNotice};
use crate::{
    Page,
    link::{self, Link},
};
use peersus_core::{
    model::Command,
    nearby::{Takes, Trouble},
    peer::PeerId,
};
use std::time::Duration;
use tokio::sync::{oneshot, watch};

#[derive(Default)]
pub(super) enum Request<T> {
    #[default]
    Idle,
    Waiting(oneshot::Receiver<Result<T, String>>),
    Ready(T),
    Failed(String),
}

impl<T: Send + 'static> Request<T> {
    pub(super) fn callback(
        &mut self,
        cx: &Cx<'_>,
    ) -> impl FnOnce(Result<T, String>) + Send + 'static {
        let (sender, receiver) = oneshot::channel();
        *self = Self::Waiting(receiver);
        let redraw = cx.redraw.cloned();
        move |result| {
            if sender.send(result).is_ok()
                && let Some(redraw) = redraw
            {
                redraw.request();
            }
        }
    }

    pub(super) fn ask<F: Future<Output = Result<T, String>> + Send + 'static>(
        &mut self,
        cx: &Cx<'_>,
        request: impl FnOnce(Link) -> F,
    ) {
        let Some(link) = cx.link else {
            *self = Self::Failed(link::READ_ONLY.to_owned());
            return;
        };
        let answer = self.callback(cx);
        let future = request(link.clone());
        link.executor().spawn(async move { answer(future.await) });
    }

    pub(super) fn update(&mut self) -> bool {
        let Self::Waiting(receiver) = self else {
            return false;
        };
        *self = match receiver.try_recv() {
            Ok(Ok(value)) => Self::Ready(value),
            Ok(Err(reason)) => Self::Failed(reason),
            Err(oneshot::error::TryRecvError::Closed) => {
                Self::Failed("Application stopped".to_owned())
            }
            Err(oneshot::error::TryRecvError::Empty) => return false,
        };
        true
    }
}

/// The platform picker must open on the event that asked for it. It then streams the held files;
/// the desktop instead returns paths, which pass through the same admission rules as Send.
pub(super) fn choose_and_send(
    cx: &Cx<'_>,
    picker: Option<&link::FilePicker>,
    peer: PeerId,
) -> Request<Option<SendNotice>> {
    let mut reply = Request::Idle;
    if let Some(reason) = cx.link.and_then(Link::external_input_error) {
        return Request::Ready(Some(SendNotice::Message(reason)));
    }
    if let Some(picker) = picker {
        reply.ask(cx, move |link| {
            picker.picked.opened_streaming();
            (picker.open)(true);
            let batches = link::await_picked(
                picker.picked.clone(),
                link::LOOK_EVERY,
                link::PICKER_PATIENCE,
            );
            let sent = link.send_picked(vec![peer], batches);
            async move {
                let refused = sent.await.map_err(|_| "Application stopped".to_owned())?;
                Ok((refused > 0).then_some(SendNotice::Refused(refused)))
            }
        });
        return reply;
    }
    #[cfg(not(target_os = "android"))]
    reply.ask(cx, move |link| async move {
        let Some(files) = rfd::AsyncFileDialog::new().pick_files().await else {
            return Ok(None);
        };
        let intake = link
            .blocking(move || {
                crate::intake::accept(files.iter().map(|file| file.path().to_path_buf()))
            })
            .await
            .map_err(|_| "Application stopped".to_owned())?;
        let notice = SendNotice::intake(&intake);
        if intake.is_empty() {
            return Ok(notice);
        }
        let destination = peersus_core::model::FileDestination::Peer { peer };
        let sent = link
            .send_paths(vec![destination], intake.taken, None)
            .await
            .map_err(|_| "Application stopped".to_owned())?;
        Ok(if sent.refused > 0 {
            Some(SendNotice::Refused(sent.refused))
        } else {
            notice
        })
    });
    #[cfg(target_os = "android")]
    {
        reply = Request::Failed("Choosing files is not available on this device.".to_owned());
    }
    reply
}

/// One lease for the whole window. The owner needs a renewal every four seconds while discovery
/// is on, and an immediate change of what the device offers when the person switches pages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Seek {
    #[default]
    Off,
    On(Option<Takes>),
}

impl Seek {
    pub(super) fn for_page(on: bool, page: Page) -> Self {
        if !on {
            return Self::Off;
        }
        Self::On(match page {
            Page::Peers => Some(Takes::Pairing),
            Page::Receive => Some(Takes::Files),
            _ => None,
        })
    }

    pub(super) fn follow(link: &Link) -> watch::Sender<Self> {
        let (sender, mut changes) = watch::channel(Self::Off);
        let client = link.client().clone();
        link.executor().spawn(async move {
            loop {
                let current = *changes.borrow_and_update();
                if let Self::On(takes) = current {
                    let _ = client.command(Command::SeekNearby { takes }).await;
                    tokio::select! {
                        change = changes.changed() => if change.is_err() { break },
                        () = tokio::time::sleep(Duration::from_secs(4)) => {},
                    }
                } else if changes.changed().await.is_err() {
                    break;
                }
            }
        });
        sender
    }
}

pub(super) fn nearby_trouble(trouble: Trouble) -> &'static str {
    match trouble {
        Trouble::NoRadio => {
            "This device has no Bluetooth that can be used to find devices brought near."
        }
        Trouble::Off => "Bluetooth is off. Turn it on to find devices brought near.",
        Trouble::NotAllowed => {
            "The system does not let this program use Bluetooth to find devices brought near."
        }
        Trouble::Failed => "Bluetooth refused. It is asked again by itself.",
        Trouble::ListenOnly => {
            "This system lets this device find devices brought near but not be found by them."
        }
    }
}
