# Local dependency patch

Baseline: iroh 1.7.0, upstream `https://github.com/n0-computer/iroh`, the revision in `.cargo_vcs_info.json`. Copied
from the published crates.io source on 2026-12-13, without its `Cargo.lock`. The licence files the crate ships are
retained. Three changes, all in `src/net_report.rs`: two in `run_probe_v4` and `run_probe_v6`, one constant.

# A kept address-discovery connection answers the next report

`src/net_report.rs`, `run_probe_v4` and `run_probe_v6`: the connection's `observer` starts with the report the probe
has just made, not with nothing.

Upstream keeps one address-discovery (QAD) connection to a relay for each family, so that a later report reads the
address from it (`QadConns::current_v4`, `current_v6`) and probes nothing. That read asks the `observer`, and upstream
fills the `observer` only when the relay reports an address a second time, which it does when the address changes. So
the kept connection never answers, `needs_v4_probe` is true in every report, and every report (one every 20 to 26
seconds, for as long as the endpoint lives) opens a new QUIC connection to every relay, for each family that has an
address: a TLS handshake each, with its certificate chain verified. The new connections are then closed, because one is
already kept.

Seen on 2026-12-13, before the change:

* Linux, 80 s of Athena's `athena serve --internet` (the sibling project, where this was found) with `iroh::net_report=trace`: 4 reports (1 full, 3 incremental), and
  "v4 QAD probe starting" 16 times: four relays in each of the four reports.
* A phone (arm64, Android 16), Athena in the background, 12 s of `simpleperf`: 40 % of the process's cycles under
  `webpki` certificate verification, reached from `iroh_relay::quic::QuicClient::create_conn`.

After the change a report that is not full reads the kept connection; every relay is still probed in a full report
(the first, one every hour (see below), and one at every major change of network), which is where the preferred relay is
chosen. A kept connection that closes is dropped and probed for again, as before. Measured after the change in Athena
(its `docs/engineering-log.md`, E-007): on Linux, 320 s, 217 936 bytes sent before and 43 578 after.

Measured in Peersus on 2026-12-14 (Linux, 320 s, one idle endpoint bound by `peersus_net::transport::bind` with the
default settings, four relays, a disposable identity; the unchanged crates.io source and this copy run side by side
under `strace`): unchanged, 13 reports started 52 IPv4 handshakes (four in every report), 277 671 bytes sent and
502 715 received; with the changes, 14 reports started 8 (four in each of the two full reports, none in the twelve
between), 45 501 bytes sent and 147 036 received. Both were online. Not measured: a phone, and a device with a
connection open.

What it does not change: a device that has an IPv6 address and no IPv6 route still starts its IPv6 probes in every
report; they cost a lookup and no handshake, since nothing is sent.

# The kept connection owns its watcher

The task that renews the kept address when the relay reports a new one ran under the token of the round of probes
that made the connection, and that token is cancelled when the round has enough answers. So the address kept was the
first one for as long as the connection lasted. The task now belongs to the kept connection (it is aborted when the
connection is dropped, as before) and `QadConn::_handle` is an `AbortOnDropHandle<()>`.

Not tested: a public address that changes under a kept connection. No test here changes one.

Upstream knows: n0-computer/iroh issues 4715 (open, the first change proposed, with measurements), 4589 (open: pause
the periodic report while nothing is connected), 4752 (closed: both changes described) and 4523 (closed); pull request
4524 with the first change was closed unmerged. The maintainers' objection, which holds here too: the relay reports an
address again only when the client sends something (its keep-alive, every 25 s), and a kept connection that died is
noticed only when its idle timer fires (35 s). So after a change of the public address that the device itself cannot
see, a report may repeat the old address for up to a minute, where upstream's fresh handshakes would have seen it at
once. A change of the local network makes a full report, which probes anew, and so does every hour. That is
accepted here: a relay path remains meanwhile. Their rule asks for an issue labelled `ready-for-pr` before any pull
request; none of these has it, so nothing was sent from here.

# A full report once an hour

`src/net_report.rs`, `FULL_REPORT_INTERVAL`: 60 minutes, upstream 5. A full report probes every relay again (a new
handshake with each, for each family) and chooses the preferred relay from the latencies. With the kept connection
answering the reports between, the full report was the remaining periodic handshake with every relay. What still makes
a full report at once is unchanged: the first report, a major change of network, and a report after a captive portal
with no UDP.

The accepted cost: on a network that does not change, the preferred relay is chosen again once an hour, not every five
minutes, so a relay that became slower (or a nearer one that came back) is noticed up to an hour late.

Not measured: the figures above were taken with the five-minute interval (two full reports in 320 s). With one hour a
320 s run holds one full report; no run long enough to show the hourly one was made. Athena carries the same value.

Removal: drop this copy when a released iroh fills the `observer` at once, stops keeping the connection, or pauses the
report while idle. Until then, at every iroh update: copy the new source, make the same changes, and run
`cargo test --locked -p peersus-net --test idle_reports -- --ignored --nocapture` (it fails when a report that is not
full opens new connections to the relays). Upstream `main` (395220b, 2026-12-10) still had the empty `observer`.

# A device that sleeps reports every five minutes

`src/endpoint.rs` `Endpoint::set_resting`, `src/socket.rs` `resting`, `last_report`, `RESTING_REPORT_INTERVAL`: while the
application says that its device rests (a phone whose screen is off), the periodic report runs every five minutes, not
every 20 to 26 seconds. On a phone the kept connection does not survive between two reports, so every second one probed
all relays again: with four relays of which three did not answer, about 43 KB of handshakes a time, and a radio that
never slept. A change of the network still makes a report at once, and so does the application when the device wakes.
The five minutes are counted from when a periodic report begins: a report that finds what the last one found, or nothing
at all, is not told to the actor, so a device that reaches no relay would otherwise go on reporting at the usual pace.
`cargo test --locked -p peersus-net --test resting_reports` counts them with a relay that never answers.

The accepted cost: a public address that changes without the device noticing, while it sleeps, is told to others up to
five minutes late; they reach it through the relay meanwhile.

# The pulse of a path can be set

`src/socket/remote_map/remote_state/path_watcher.rs` `Path::set_pulse`: the keep-alive and the idle time of one open path,
which upstream fixes at 5 s and 15 s. The application slows both ends down while one of them sleeps, and gives a path
through a relay 30 s in either case: a relay that restarts, or a phone that changes networks, is back within that time, and
the path it carried is then still there.

Removal: when a released iroh offers the two settings.
