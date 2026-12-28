//! What the local `iroh` patch (`vendor/iroh/PATCHES.md`, "A device that sleeps reports every five minutes") promises where it
//! matters most: a phone in a pocket, on a network where no relay answers. Nothing is contacted but a closed port of this device.
use std::{
    fmt::Write as _,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};
use tracing::{
    Event, Metadata, Subscriber,
    field::{Field, Visit},
    span,
};

static REPORTS: AtomicU64 = AtomicU64::new(0);

struct Text(String);
impl Visit for Text {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        let _ = write!(self.0, " {}={value:?}", field.name());
    }
}

/// Counts the reports `iroh::net_report` starts.
struct Reports;
impl Subscriber for Reports {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.target().starts_with("iroh::net_report")
    }
    fn new_span(&self, _: &span::Attributes<'_>) -> span::Id {
        span::Id::from_u64(1)
    }
    fn record(&self, _: &span::Id, _: &span::Record<'_>) {}
    fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}
    fn event(&self, event: &Event<'_>) {
        let mut text = Text(String::new());
        event.record(&mut text);
        if text.0.contains("net_report starting") {
            REPORTS.fetch_add(1, Ordering::Relaxed);
        }
    }
    fn enter(&self, _: &span::Id) {}
    fn exit(&self, _: &span::Id) {}
}

async fn reports_in(time: Duration) -> u64 {
    let before = REPORTS.load(Ordering::Relaxed);
    tokio::time::sleep(time).await;
    REPORTS.load(Ordering::Relaxed) - before
}

#[tokio::test(start_paused = true)]
async fn a_device_that_rests_where_no_relay_answers_looks_for_one_every_five_minutes() {
    tracing::subscriber::set_global_default(Reports).unwrap();
    let closed = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let relay: iroh::RelayUrl = format!("https://{closed}").parse().unwrap();
    let endpoint = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
        .relay_mode(iroh::RelayMode::Custom(iroh::RelayMap::from(relay)))
        .bind()
        .await
        .unwrap();
    let half_an_hour = Duration::from_secs(30 * 60);
    let awake = reports_in(half_an_hour).await;
    assert!(
        awake >= 60,
        "{awake} reports in half an hour: awake there is one every 20 to 26 s, or the events have other names now"
    );
    endpoint.set_resting(true);
    let resting = reports_in(half_an_hour).await;
    assert!(
        (5..=7).contains(&resting),
        "{resting} reports in half an hour of rest"
    );
    endpoint.set_resting(false);
    let awake = reports_in(Duration::from_secs(60)).await;
    assert!(awake >= 2, "{awake} reports in the minute after it woke");
    endpoint.close().await;
}
