//! The connection over which the desktop tells what the hand does while it holds the pointer for this application.

use futures_lite::StreamExt;
use reis::{
    PendingRequestResult, ei,
    event::{EiEvent, EiEventConverter},
    tokio::EiEventStream,
};
use std::{cell::Cell, error::Error, os::unix::net::UnixStream, rc::Rc};

/// GNOME's desktop (Mutter 51 with libeis 1.6) ends itself, and with it every window of the person, when a connection goes away
/// after it asked for its devices and before the desktop made them. A busy desktop needs a while for that, so a connection is
/// never just dropped: it is let go of with [`Self::done`].
pub struct Connection {
    events: EiEventStream,
    converter: EiEventConverter,
}

impl Connection {
    /// Greets the desktop, which then says what it offers.
    pub async fn open(socket: UnixStream) -> Result<Self, Box<dyn Error>> {
        let context = ei::Context::new(socket)?;
        let mut events = EiEventStream::new(context.clone())?;
        let greeting = reis::tokio::ei_handshake(
            &mut events,
            "io.peersus.Peersus",
            ei::handshake::ContextType::Receiver,
        )
        .await?;
        Ok(Self {
            events,
            converter: EiEventConverter::new(&context, greeting),
        })
    }

    /// Sends what was asked of the desktop.
    pub fn flush(&self) -> std::io::Result<()> {
        Ok(self.converter.connection().flush()?)
    }

    /// The next thing the desktop says, or `None` once it closed the connection.
    pub async fn next(&mut self) -> Option<Result<EiEvent, Box<dyn Error>>> {
        loop {
            if let Some(event) = self.converter.next_event() {
                return Some(Ok(event));
            }
            if let Err(error) = self.hear().await? {
                return Some(Err(error));
            }
        }
    }

    /// Lets go of the connection, once the desktop has done everything it was asked or is gone itself.
    pub async fn done(mut self) {
        let answered = Rc::new(Cell::new(false));
        let answer = self.converter.connection().connection().sync(1);
        let told = answered.clone();
        self.converter
            .add_callback_handler(answer, move |_| told.set(true));
        if self.flush().is_err() {
            return;
        }
        while !answered.get() && matches!(self.hear().await, Some(Ok(()))) {}
    }

    async fn hear(&mut self) -> Option<Result<(), Box<dyn Error>>> {
        Some(match self.events.next().await? {
            Ok(PendingRequestResult::Request(event)) => {
                self.converter.handle_event(event).map_err(Into::into)
            }
            Ok(PendingRequestResult::ParseError(error)) => Err(error.into()),
            // Said about something that was already let go of here.
            Ok(PendingRequestResult::InvalidObject(_)) => Ok(()),
            Err(error) => Err(error.into()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Connection;
    use reis::{
        PendingRequestResult, ei, eis,
        event::{DeviceCapability, EiEvent},
        handshake::EisHandshaker,
        request::{EisRequest, EisRequestConverter},
    };
    use std::{os::unix::net::UnixStream, time::Duration};

    const WAIT: Duration = Duration::from_secs(10);

    fn next(context: &eis::Context) -> Option<eis::Request> {
        loop {
            if let Some(PendingRequestResult::Request(request)) = context.pending_request() {
                return Some(request);
            }
            match context.read() {
                // Nothing for now.
                Ok(0) => std::thread::sleep(Duration::from_millis(1)),
                Ok(_) => {}
                Err(_) => return None,
            }
        }
    }

    /// A desktop that is busy for `busy` when it finds the request for its devices. Whether whoever asked was still there to get
    /// them, or `None` if nobody asked.
    fn desktop(socket: UnixStream, busy: Duration) -> Option<bool> {
        let context = eis::Context::new(socket).unwrap();
        let mut greeting = EisHandshaker::new(&context, 1);
        context.flush().unwrap();
        let shaken = loop {
            if let Some(shaken) = greeting.handle_request(next(&context)?).unwrap() {
                break shaken;
            }
            context.flush().unwrap();
        };
        let mut converter = EisRequestConverter::new(&context, shaken, 1);
        let offered = DeviceCapability::Pointer | DeviceCapability::Keyboard;
        let seat = converter.handle().add_seat(Some("seat"), offered);
        context.flush().unwrap();
        loop {
            while let Some(request) = converter.next_request() {
                if matches!(request, EisRequest::Bind(_)) {
                    std::thread::sleep(busy);
                    for one in [DeviceCapability::Pointer, DeviceCapability::Keyboard] {
                        seat.add_device(
                            Some("device"),
                            ei::device::DeviceType::Virtual,
                            one.into(),
                            |_| {},
                        );
                        if context.flush().is_err() {
                            return Some(false);
                        }
                    }
                    return Some(true);
                }
            }
            converter.handle_request(next(&context)?).unwrap();
            context.flush().unwrap();
        }
    }

    async fn ask(connection: &mut Connection) {
        while let Some(event) = connection.next().await {
            if let EiEvent::SeatAdded(added) = event.unwrap() {
                added
                    .seat
                    .bind_capabilities(DeviceCapability::Pointer | DeviceCapability::Keyboard);
                connection.flush().unwrap();
                return;
            }
        }
        panic!("the desktop offered nothing");
    }

    #[tokio::test]
    async fn a_busy_desktop_has_made_the_devices_it_was_asked_for_before_the_connection_goes() {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let desktop = std::thread::spawn(|| desktop(theirs, Duration::from_millis(200)));
        let mut connection = Connection::open(ours).await.unwrap();
        ask(&mut connection).await;
        tokio::time::timeout(WAIT, connection.done()).await.unwrap();
        assert_eq!(desktop.join().unwrap(), Some(true));
    }

    #[tokio::test]
    async fn a_desktop_that_is_gone_is_not_waited_for() {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let desktop = std::thread::spawn(|| desktop(theirs, Duration::ZERO));
        let mut connection = Connection::open(ours).await.unwrap();
        ask(&mut connection).await;
        // It ends as soon as it has given its devices, and answers nothing any more.
        assert_eq!(desktop.join().unwrap(), Some(true));
        tokio::time::timeout(WAIT, connection.done()).await.unwrap();
    }
}
