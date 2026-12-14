//! Opt-in network verification of the local `iroh` patch (`vendor/iroh/PATCHES.md`): an idle endpoint with the default
//! relays and a disposable identity. Only the relays are contacted. Repeat it at every `iroh` update:
//! `cargo test --locked -p peersus-net --test idle_reports -- --ignored --nocapture`
use std::{
    fmt::Write as _,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::{Duration, Instant},
};
use tracing::{
    Event, Metadata, Subscriber,
    field::{Field, Visit},
    span,
};

static IN_FULL: AtomicBool = AtomicBool::new(false);
static FULL: AtomicU64 = AtomicU64::new(0);
static INCREMENTAL: AtomicU64 = AtomicU64::new(0);
static PROBES_IN_FULL: AtomicU64 = AtomicU64::new(0);
static PROBES_IN_INCREMENTAL: AtomicU64 = AtomicU64::new(0);

struct Text(String);
impl Visit for Text {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        let _ = write!(self.0, " {}={value:?}", field.name());
    }
}

/// Counts the reports `iroh::net_report` starts and the IPv4 address-discovery handshakes each kind of report starts.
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
            let full = text.0.contains("do_full=true");
            IN_FULL.store(full, Ordering::Relaxed);
            if full { &FULL } else { &INCREMENTAL }.fetch_add(1, Ordering::Relaxed);
        } else if text.0.contains("v4 QAD probe starting") {
            if IN_FULL.load(Ordering::Relaxed) {
                &PROBES_IN_FULL
            } else {
                &PROBES_IN_INCREMENTAL
            }
            .fetch_add(1, Ordering::Relaxed);
        }
    }
    fn enter(&self, _: &span::Id) {}
    fn exit(&self, _: &span::Id) {}
}

#[tokio::test]
#[ignore = "contacts public relay infrastructure with a disposable generated identity"]
async fn a_kept_address_connection_answers_the_reports_between_full_ones() {
    tracing::subscriber::set_global_default(Reports).unwrap();
    let endpoint = peersus_net::transport::bind(
        iroh::SecretKey::generate(),
        &peersus_core::config::NetworkSettings::default(),
    )
    .await
    .unwrap();
    tokio::time::timeout(Duration::from_secs(60), endpoint.online())
        .await
        .expect("no relay answered: nothing can be said about the reports");
    // A report is made every 20 to 26 seconds; a full one only at the start and once an hour.
    let started = Instant::now();
    while INCREMENTAL.load(Ordering::Relaxed) < 3 && started.elapsed() < Duration::from_secs(150) {
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    let (full, incremental) = (
        FULL.load(Ordering::Relaxed),
        INCREMENTAL.load(Ordering::Relaxed),
    );
    let (in_full, in_incremental) = (
        PROBES_IN_FULL.load(Ordering::Relaxed),
        PROBES_IN_INCREMENTAL.load(Ordering::Relaxed),
    );
    println!(
        "full reports {full}, incremental reports {incremental}; IPv4 handshakes in full reports {in_full}, in incremental ones {in_incremental}"
    );
    endpoint.close().await;
    assert!(incremental >= 3, "too few incremental reports to judge");
    // Without this the names of the library's events changed and the count below would be empty for that reason alone.
    assert!(
        in_full > 0,
        "no IPv4 address-discovery handshake was seen at all"
    );
    assert_eq!(
        in_incremental, 0,
        "an incremental report opened new connections to the relays"
    );
}
