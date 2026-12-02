# Test strategy

What is tested, by what, where it runs, and what no test here shows. It describes the repository as it is; a kind of test that does not exist yet is listed under "Gaps", not described as if it ran. Findings and their evidence are in the [engineering log](engineering-log.md) and the [archive through E-150](engineering-log-through-E150.md).

## Levels

| Level | What it is evidence of | Where it lives | Runs in the gate |
| --- | --- | --- | --- |
| Unit | One rule: validation, a state transition, a parser, a view decision. No process, socket or display. | `#[cfg(test)]` modules beside the code, where present | yes, for the desktop gate's targets |
| Integration | Real parts together: a settings store on disk, two endpoints on the loopback, a broker with a real extension process, the owner with a test identity. | `crates/*/tests/` | yes, except the tests marked ignored (below) |
| Interface, no display | The real root component, layout, drawing and input handling on the demo's synthetic snapshot, drawn by the CPU into memory. Includes the guard that no text is broken inside a word on any screen, at the narrowest widths, in every language (the rules it enforces are in `peersus-ui/src/text.rs`). | `crates/peersus-ui/src/headless/tests.rs`, `demo` tests | yes |
| Interface on a real owner, no display | The same window on an owner that runs in the test's own process with an identity of its own, paired with a second one (`Session::paired_for_test`), where the demo cannot go because it hands nothing over: files dropped on the window, what the page then does, and what the two owners record. The window runs on a thread of its own and is given a time, so a window that stops answering fails the test instead of hanging it. | `crates/peersus-ui/src/headless/tests.rs` (`files_listed_on_send_…`) | yes |
| Tooling | The build, packaging, deploy, catalog and extension-submission scripts, on fixtures. | `scripts/test-*.py` | yes (`metadata`) |
| Pictures | Every screen and Settings tab as a PNG at desktop and phone width, for a person to compare before and after an interface change. | `cargo run -p peersus-ui --example demo_shots --features headless -- DIR` | no: a person looks |
| Measurement | Executable and package size; synthetic startup, replay and idle CPU, RSS/PSS, main-thread and helper CPU, heap and Canvas frames where scheduled. No hosted hardware-GPU or device claim. | `./dev.sh bench` and `cargo xtask bench-compare` ([Resource impact](development.md#resource-impact)) | not in the local gate; after Linux and Nix on application PRs, or after independent package validation on extension submissions |
| Device and platform | The installed application on a real phone, a real desktop session, the Windows machine. | by hand, recorded in the engineering log | no |

The gate is `./check.sh` (`cargo xtask gate`): formatting, tooling tests and generated-documentation check, `cargo check`, `clippy -D warnings`, tests, and the dependency audit. The test step builds the hello and canvas SDK guest fixtures, tests the desktop workspace (excluding `peersus-ui-android`), runs the UI library with `headless` and the `demo`, `headless::`, `canvas_view::` and `toolkit_` filters, then tests `peersus-app` with `test-plugin,test-identity` in a separate target directory. The Android UI and native ABI builds are separate. Hosted Linux calls `cargo xtask gate` directly.

Resource comparisons are a separate final PR job. A scheduled sample that is missing or incomparable cannot produce a pass. An extension's first release has no predecessor and is reported as inconclusive even if its submitted samples complete. The protected admission summary uses the exact validation run's evidence, not a previous run or a manual estimate.

## Regression

A defect that is fixed gets a test that fails without the fix, at the lowest level that can show it, named for the behavior and not for the defect's number. Where the defect cannot be reproduced on demand (a failure seen once under load), the entry in the engineering log says so and the test is described as what it is: evidence that the new code holds, not that the old code failed.

An interface defect that the headless window can show (a control that does nothing, a text that is not said, a state that is not put back) is tested there. One that only a real compositor, GPU, keyboard or phone can show is not claimed as tested.

## Extension isolation and stress

The host must stay responsive whatever an extension does. What exists:

- A real extension process that aborts, exits with an error, hangs, ignores a restart, or leaves children behind is contained, restarted within a budget or given up on, and nothing else is affected (`peersus-plugin/tests/isolation.rs`, `external_lifecycle.rs`).
- Time limits a plugin cannot extend for itself; a grant withdrawn while bytes are moving; a stream from a device without the grant; an action pressed twice (`peersus-plugin/tests/host_deadlines.rs`, `peersus-app/tests/plugins.rs`).
- One subscriber that stops reading does not cost the others their events ([archived engineering log](engineering-log-through-E150.md), E-009). Bulk writes are abandoned at the idle limit (`pump.rs`); an outbound control-frame write has no deadline of its own (`link.rs`, `frame.rs`).
- The interpreter bounds a guest's memory and fuel (`peersus-plugin-runtime`).
- The broker refuses an extension over its own rate and temporarily suspends one that keeps flooding. Tests cover the refusal, continued service for other extensions, and admission after the suspension (`peersus-plugin/src/hub/tests.rs`). This is separate from the window's paint budget and does not replace the device stress run.

## What needs something the gate does not have

These tests exist and are marked ignored, each with its reason in the source. They are run on purpose, with what they need, and the run is recorded:

| Needs | Tests |
| --- | --- |
| A dedicated Android emulator and a person to consent in its interface | `peersus-app/tests/emulator_e2e.rs` (pairing, nested folders, many files, background receive and notifications) |
| The public or the project relay | `peersus-net/tests/public_relay.rs`, one test in `crates/peersus-net/src/relay_policy.rs` |
| A built extension guest named by an environment variable | upload and control guests in `peersus-plugin-runtime` and `peersus-app` |
| An interactive desktop, `/dev/uinput`, an isolated X server, a desktop D-Bus session | desktop input, the drawn cursor, the system theme |
| An interactive Windows desktop | `displays.rs` |
| Permission to use the system credential store | `identity.rs` |

## Devices

- A change to the extension host, the protocol or the interface is installed and tried on the desktop and on the designated test phone before it is called working. The owner's personal phone is install-only, on explicit request. `./dev.sh deploy` builds and stages the selected artifacts, including the APK when a phone is selected; it replaces the application without uninstalling it or removing its data. A separate `./dev.sh android` run is not needed beforehand.
- What is tried on an authorized test phone for such a change: the application with no extension and with each one installed; permissions switched repeatedly; restart; the phone locked and in the background; an extension newer than the application and the reverse where both builds exist; an extension that floods, answers late, answers nonsense or dies. The application must stay responsive and connected throughout.
- The level reached is written exactly: compiled, installed, checksum verified, behavior observed, or blocked. A result on one phone is not a result on the other.

## Gaps

Known, and not covered by anything above:

- The Android emulator transfer tests need a person to consent in the interface.
- Synthetic benchmarks count Rust heap bytes allocated, live, peak and retained, not allocation events, the shipped application's heap, or graphics-driver allocations. The desktop renderer comparison measures presented frame intervals on the chosen display; that is not a hosted hardware-GPU measurement. The phone was profiled by hand in [archived entries E-019–E-023](engineering-log-through-E150.md); no command here repeats that run.
- Windows and macOS have no automated runtime gate. The [archived engineering log](engineering-log-through-E150.md) records targeted guest checks on 2026-11-17 (E-147); the [macOS evaluation](macos-evaluation.md) also records a software-rendered guest window on 2026-11-12. Neither is native-hardware acceptance.
- The hosted gate had not finished a run when [E-025](engineering-log-through-E150.md) was written on 2026-11-11. The same archive records green hosted Linux and Nix jobs on 2026-11-17 for the revisions in E-146 and E-147, not for the current checkout.
- Translations are checked for presence and placeholders, not for meaning.
- The opt-in desktop clipboard test uses a real clipboard on isolated X displays; Android instrumentation exercises clipboard data and consent, with additional opt-in device clipboard and extension-file picker cases. These do not provide unattended cross-platform coverage for the clipboard, file dialogs or the system credential store.
