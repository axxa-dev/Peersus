//! Revocable lifetime and bounded backpressure for long-lived extension data connections.
use std::time::Duration;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    sync::watch,
    time,
};

pub const CLAIM_WAIT: Duration = Duration::from_secs(8);
const WRITE_WAIT: Duration = Duration::from_secs(4);
const BLOCK: usize = 32 * 1024;
const BYTE_RATE: u64 = 16 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum End {
    Closed,
    Disconnected,
    Revoked,
    Unavailable,
}

/// The first end reason wins. Consumers cannot take a revoked lease back into use.
#[derive(Clone, Debug)]
pub struct Lease(watch::Sender<Option<End>>);

impl Default for Lease {
    fn default() -> Self {
        Self::new()
    }
}

impl Lease {
    pub fn new() -> Self {
        Self(watch::channel(None).0)
    }

    pub fn active(&self) -> bool {
        self.reason().is_none()
    }

    pub fn reason(&self) -> Option<End> {
        *self.0.borrow()
    }

    pub fn end(&self, reason: End) {
        self.0.send_if_modified(|held| {
            if held.is_some() {
                return false;
            }
            *held = Some(reason);
            true
        });
    }

    pub async fn ended(&self) -> End {
        let mut live = self.0.subscribe();
        match live.wait_for(Option::is_some).await {
            Ok(reason) => reason.unwrap_or(End::Disconnected),
            Err(_) => End::Disconnected,
        }
    }
}

/// Supervises every exit from a worker, including abort/panic during setup.
pub struct Fence(Lease);

impl Fence {
    pub fn new(lease: Lease) -> Self {
        Self(lease)
    }
}

impl Drop for Fence {
    fn drop(&mut self) {
        self.0.end(End::Disconnected);
    }
}

/// At most one block is held in each direction. Reads are backpressured by writes;
/// both halves end on loss or cancellation. A steady transfer has no age limit.
pub async fn bridge<L, R, W>(lease: &Lease, local: L, remote_read: R, remote_write: W) -> End
where
    L: AsyncRead + AsyncWrite + Unpin,
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let (read, write) = tokio::io::split(local);
    tokio::select! {
        biased;
        ended = lease.ended() => ended,
        _ = direction(read, remote_write) => End::Disconnected,
        _ = direction(remote_read, write) => End::Disconnected,
    }
}

async fn direction<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    mut read: R,
    mut write: W,
) -> std::io::Result<()> {
    let mut buffer = vec![0; BLOCK];
    let mut available_at = time::Instant::now();
    loop {
        let size = read.read(&mut buffer).await?;
        if size == 0 {
            return Ok(());
        }
        // Accumulate small fragments into an accounting clock: the rate, not timer
        // precision on each individual one-byte read, determines when to yield.
        available_at = available_at.max(time::Instant::now() - Duration::from_millis(4))
            + Duration::from_nanos(size as u64 * 1_000_000_000 / BYTE_RATE);
        time::sleep_until(available_at).await;
        time::timeout(WRITE_WAIT, write.write_all(&buffer[..size])).await??;
    }
}

#[cfg(test)]
mod tests;
