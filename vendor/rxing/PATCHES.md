# Local dependency patches

Baseline: rxing 0.9.4, upstream `https://github.com/rxing-core/rxing`, imported from the published crates.io source on 2026-12-02 (crate checksum `6fbf2a0e464c316b30b4cab99e898f20a9d8e42ca3d7a767e670c9a330f2202f`). The upstream Apache-2.0 `LICENSE` is retained. Peersus uses it as the QR reader of the camera scanner (`crates/peersus-ui/src/qr.rs`) with the features `decoders`, `qrcode`, `encoding_rs` and `multi_barcode_readers`.

1. `Cargo.toml` (and `Cargo.toml.orig`): `chrono` is optional, enabled only by `client_support` (whose calendar results use its date types) and `wasm_support` (chrono's browser clock). Upstream requires it always, so every user of rxing pulled the unmaintained chrono (RUSTSEC-2026-0543, no patched version).
2. `src/rxing_result.rs`, `src/aztec/aztec_reader.rs`: the timestamp of a result (`chrono::Utc::now().timestamp_millis()`, the only use outside `client_support`) comes from one helper, `now_millis()`, which reads the standard library's clock (`SystemTime` since `UNIX_EPOCH`, 0 for a clock before it) and keeps chrono's clock only under `wasm_support`.
3. `Cargo.toml` (and `Cargo.toml.orig`): `regex` is optional, enabled only by `client_support` (its result parsers) and `encoders` (the Telepen writer), its only users outside the tests (a dev-dependency for those). Upstream requires it always, with its default features: in a build of several Peersus programs at once Cargo unified those features (all of Unicode, the meta engine) into every program that also uses `regex-automata`, and the plugin helper `peersus-wasm-host`, which never scans a code, grew by about 0.5 MiB.

Purpose: keep the scanner's dependency tree free of unmaintained crates and of features the scanner does not use, without suppressing an advisory, changing the reader's results or its public interface.

Removal: drop this copy when upstream makes `chrono` optional or replaces it (for example with `jiff` or `time`). Verify with `cargo tree -i chrono` (empty) and `./check.sh audit`, then the angle probe in `qr.rs` (`how_far_the_camera_reader_follows_a_tilted_and_unevenly_lit_code`).
