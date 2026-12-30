<p align="center">
  <img src="../assets/hero/hero.png" alt="Peersus — Make files fly. Move it. Don’t store it." width="100%">
</p>

<p align="center">
  <a href="https://github.com/axxa-dev/Peersus/actions/workflows/codeflow-card.yml"><img src="https://raw.githubusercontent.com/axxa-dev/Peersus/codeflow-card/codeflow-card.svg" alt="The source tree's size, languages and structural health, redrawn on every change to main"></a>
</p>

<h1 align="center">Your devices. One deliberate connection.</h1>

<p align="center">
  A Rust-powered connection and transfer workspace for desktop and Android.<br>
  Pair deliberately. Transfer directly when possible. Give extensions only the access they need.
</p>

<p align="center">
  <strong>Active development · Not a supported release · Apache-2.0</strong><br><br>
  <a href="#install">Install</a> ·
  <a href="#start-building">Build</a> ·
  <a href="#how-it-fits-together">Architecture</a> ·
  <a href="#extend-without-forking-the-app">Extensions</a> ·
  <a href="../docs/README.md">Documentation</a> ·
  <a href="../SECURITY.md">Security</a>
</p>

---

## Install

Peersus is in development: every build below is a pre-release test build, not a supported release. The same list, with file sizes, is at **[peersus.axxa.dev/install](https://peersus.axxa.dev/install)**.

| Platform | Recommended | Also |
| :--- | :--- | :--- |
| **Windows** | [Microsoft Store](https://apps.microsoft.com/detail/9nttxldqlr20) (pre-release). The Store installs it and keeps it up to date. | Portable archive from the newest `v0.1.0-dev.*` entry on the [releases page](https://github.com/axxa-dev/Peersus/releases): unpack and run `peersus-ui.exe`. It does not update itself. |
| **Linux** (x86-64) | `curl -fsSL https://peersus.axxa.dev/install.sh \| sh` installs for your user under `~/.local`, with no administrator rights; Peersus then keeps itself current. | AppImage or Flatpak bundle from the newest `v0.1.0-dev.*` entry on the [releases page](https://github.com/axxa-dev/Peersus/releases). |
| **Android** 12+ | Google Play, closed testing (see below). Play keeps it up to date. | APK from the newest `v0.1.0-dev.*` entry on the [releases page](https://github.com/axxa-dev/Peersus/releases) (`android-aarch64.apk` for phones). |
| **macOS** (experimental) | Zip from the newest `v0.1.0-dev.*` entry on the [releases page](https://github.com/axxa-dev/Peersus/releases): `macos-aarch64` for Apple silicon, `macos-x86_64` for Intel. Move Peersus to Applications; the first time, Control-click it and choose Open (macOS 14) or choose Open Anyway in System Settings → Privacy & Security (macOS 15 and later), since it is not notarized. | Tried only in virtual machines. It does not update itself: download the next zip and replace the app. |

**Android testers.** The Play listing is not public yet: Google Play only gives the app to testers, and what they get is a development build. Join with the Google account you use in Play:

1. Join the [Peersus testers group](https://groups.google.com/g/peersus-testers).
2. Open the [Play testing page](https://play.google.com/apps/testing/ro.peersus) and tap **Become a tester**.
3. Install Peersus from Google Play.

The Linux installer checks the release's signed list and the archive's SHA-256 before anything runs; read [`install.sh`](../site/install.sh) first if you prefer. On Windows there is no script: the Store is the installer. The macOS zip is outside the signed list and carries GitHub build provenance (`gh attestation verify FILE --repo axxa-dev/Peersus`). iOS has no build yet.

## Connection without the labyrinth

| Bring your devices together | Keep the decisions yours |
| :--- | :--- |
| **Direct-first connections** — retain configurable relay fallbacks, enable them independently and choose their order. | **Explicit trust** — deliberate pairing, incoming-transfer review and capability grants. |
| **One application owner** — the CLI, desktop and Android frontends share application contracts and transfer policy. | **Visible extension controls** — enable, restart, configure and review installed extensions without opening package details. |
| **Desktop + Android** — native frontends with platform-specific integration, not a desktop package relabelled for phones. | **Extensible by contract** — manifests describe capabilities, settings, actions and versioned services. |

> [!IMPORTANT]
> **The source is public, but Peersus is still in development and is not a supported public release.** The screenshot above is from the actual Android application. A successful build does not establish runtime support on every platform. The extension store is available only when a maintainer trust key and a signed catalog are configured.

<details>
<summary><strong>Workspace metadata</strong> — generated from the actual project</summary>

<!-- STATUS-START -->
Workspace version: **0.1.0** (development; not a release claim). Rust toolchain: **1.101.0**; declared MSRV: **1.96**. License: **Apache-2.0**.
<!-- STATUS-END -->

</details>

## How it fits together

A single owner handles commands, snapshots, pairing, transport and transfers. Frontends present that state; they do not each invent a separate transfer policy.

```mermaid
flowchart TB
    Desktop[Desktop UI] -->|commands| Owner[Application owner]
    Android[Android UI] -->|commands| Owner
    CLI[CLI] -->|commands| Owner
    Owner -. snapshots .-> Desktop
    Owner -. snapshots .-> Android
    Owner -. snapshots .-> CLI
    Owner --> Trust[Pairing and permission policy]
    Owner --> Transport[Connection and transfer coordinator]
    Owner --> Extensions[Extension manager and hosts]
    Transport --> Direct[Direct connection first]
    Transport --> Fallback[Enabled relay fallbacks in configured order]
    Extensions --> Grants[Manifest capabilities and explicit grants]
    style Owner fill:#203b31,stroke:#ef8069,color:#f3eee2
    style Direct fill:#203b31,stroke:#6bab8e,color:#f3eee2
    style Grants fill:#203b31,stroke:#6bab8e,color:#f3eee2
```

**Direct-first is not a claim of zero relay contact:** signalling can use a relay before the transfer path is established. Configured fallbacks and their enabled state remain under your control.

[Architecture guide](../docs/architecture.md) · [Application and API contracts](../docs/api/README.md)

## Extend without forking the app

An extension declares what it offers and what it needs. The host assigns its identity and enforces grants. The interface renders those contracts instead of recognising a plugin by its display name.

```mermaid
flowchart LR
    Package[Extension package] --> Manifest[Manifest and declared capabilities]
    Manifest --> Review[Review identity and permissions]
    Review --> Host[Platform extension host]
    Host --> Services[Versioned services and actions]
    Host --> Controls[Configuration and device controls]
    style Review fill:#203b31,stroke:#ef8069,color:#f3eee2
    style Host fill:#203b31,stroke:#6bab8e,color:#f3eee2
```

Installed and available catalog entries share one list. Store membership stays visible across installation and removal, while installed-plugin configuration and actions remain directly accessible. Manual installation remains an explicit trust decision, not an assertion of official approval.

### Extensions

The application carries no extension. Extensions are submitted to the `extensions` branch, reviewed there, and installed by the person from the store or by hand. The table below is generated from the manifests of extensions that are members of this workspace, and is empty when there are none; declared platforms are not proof of end-to-end validation.

> [!NOTE]
> **macOS is experimental: it has been tested only in virtual machines, not on a real Mac.**
>
> Extensions run as WebAssembly, each in a process of its own with limits on memory, work and messages; on Android, in an isolated service. On a desktop that process is not an operating-system sandbox. An extension gets no file, network or device access until you grant it.

<!-- PLUGINS-START -->
| Extension in this workspace | Declared platforms | Exported services |
| --- | --- | --- |
<!-- PLUGINS-END -->

[Extension-store contract](../docs/extension-store.md) · [Security boundaries](../SECURITY.md)

## Start building

### Desktop development

Use the toolchain in `rust-toolchain.toml` and the platform prerequisites in the development guide. Cold builds fetch the locked dependencies and need network access.

```sh
./dev.sh desktop
```

Root helpers separate development builds, release-artifact preparation, checks, local store fixtures and website previews. They do not implicitly install applications or publish content.

[Development setup and helper reference](../docs/development.md#root-shell-helpers)

<details>
<summary><strong>Release-profile desktop build and Linux staging</strong></summary>

```sh
cargo xtask build
./target/release/peersus-ui
```

This builds the owner, UI, extension hosts and store fetcher. No extension is built: extensions are installed from the store or by hand. Keep the helpers beside the owner. A custom `CARGO_TARGET_DIR` changes the output directory; building only the UI is not a complete distribution.

```sh
python3 scripts/stage-linux.py
```

Staging writes `<target-directory>/distribution/linux/` and refuses to overwrite an existing distribution. It does not install, sign or publish it.

</details>

### Android development

```sh
./dev.sh android
```

Android needs SDK 36, the compatible NDK, Java 17, `cargo-ndk` and the packaged Rust target ABIs. Minimum platform: **API 31**. Building and installing are separate operations; explicit device deployment verifies signing compatibility and preserves application data.

The community flavor enables native extensions. Do not assume the Play flavor has the same executable-extension policy. `cargo xtask android` prepares **unsigned** release artifacts; it does not sign, publish or install them.

[Android build and validation boundaries](../docs/development.md)

### CLI

Run `peersus` to open the desktop window, or `peersus owner` to start headless. Other subcommands control the running owner.

```sh
./target/release/peersus --help
./target/release/peersus peers
./target/release/peersus plugins
```

Pairing, transfers, settings and plugin commands use the same application contracts. Consult each subcommand's `--help` for current syntax. Enter relay credentials through Settings, never through command arguments.

Everything the window can do is reachable without a dedicated subcommand: `peersus commands` lists every command the application accepts from outside, `peersus call '{"command":"test-link","peer":"…"}'` sends one exactly as the window does, `peersus state` prints the state the window draws from (`--watch` prints one line per change), and `peersus page <plugin> <page>` / `peersus page-event <plugin> <page> '<event>'` drive an extension's own page. `peersus status` gathers what a script waits on; `peersus answer <id> --accept --secret-stdin` answers an extension's question with a secret read from standard input, never from arguments. Internal commands that carry handles or platform facts are not accepted.

### Local diagnostics

The application owner and UI share first-party `tracing` configuration. Desktop output
uses a bounded, off-thread stderr writer; keep the initialization guard alive until
shutdown. Queue overflow can drop records and is exposed by the guard's counter.
Android uses the native Logcat backend, not an assumed stderr redirect. Neither
backend opens a listener or sends telemetry. Isolated helpers retain their fixed,
payload-free stderr failure contracts.

Normal output is warn/error. On desktop, `PEERSUS_LOG=peersus_app::runtime=debug`
enables owner context; `PEERSUS_LOG=peersus_ui::gesture=trace` enables local gesture
coordinates and decisions. Third-party targets remain excluded even with `trace`.
An invalid filter falls back to safe defaults without echoing its value. Android
development builds also enable owner/platform debug context and gesture traces.
`android-dev-native` explicitly enables `development-diagnostics`, including for
optimized Rust libraries; release packaging does not enable this feature and
remains warn/error. The APK's debuggable flag alone does not configure Rust logging.
Android can additionally suppress debug/verbose records before Logcat receives them.
For an explicitly selected development device, record the current value of
`log.tag.peersus.android`, temporarily set that tag to `VERBOSE`, and inspect
`logcat -s peersus.android:V`. Restore the original property afterward (including
an originally empty value); do not change the global log level or clear shared logs.

Fields are reviewed at emission sites: fixed reason/operation codes, counts and
local UI state, never credentials, arbitrary plugin error text or file contents.
Opt-in action context includes manifest identities; review local logs before sharing.
Gesture tracing does not create or synchronously append a diagnostic file.

## Verification and security maintenance

```sh
cargo xtask gate
```

Formatting, metadata and Python tooling, desktop-target compilation, Clippy, tests, the advisory audit and the Android upload WASM package gate run together. The upload gate also exercises the real isolated worker with synthetic host responses. Install the declared validators, `cargo-audit` and `cargo-nextest` first; the toolchain declaration includes the WASM target. The gate does not replace real desktop rendering, Android execution or an actual transfer, and failures must not be hidden by suppressing checks.

CodeQL source findings and dependency advisories are separate signals. A source finding is triaged against the scanned revision and the shipping build: fixtures and vendored examples are not automatically runtime vulnerabilities, but shipped vendored code must be reviewed too. A local fix does not clear a hosted finding; verify it against a fresh analysis of the published revision. See [Security](../SECURITY.md) for private reporting.

Dependency maintenance is an active release gate, not a hosted-CI status claim. Local compatibility patches retain upstream licenses and record their source revisions: [network monitoring](../vendor/netwatch/PATCHES.md), [Wayland tablet input](../vendor/winit-wayland/PATCHES.md) and [Android activity lifetime](../vendor/winit-android/PATCHES.md). The application paints its own window frame, so no Wayland title renderer is built. Application About and the prototype's security notes disclose local patches.

The desktop and Android window uses the [Xen engine](https://github.com/axxa-dev/Xen) from crates.io, its controls and SVG support. The desktop executable is `peersus-ui`. Xen screen tests run without a display in the workspace gate. The [development guide](../docs/development.md#graphics-renderer) explains renderer selection, screenshots and measurements.

The direct Linux sleep and desktop-theme watchers use `zbus` 6 (MIT), including its maintained wire-format implementation. Isolated private-bus sleep and initial/live theme tests pass. The credential-related legacy dependency blocker was removed by the compatibility patch described below; these results do not establish full platform behavior or a passing hosted CI run.

The application draws extension controls in the Xen scene. A WebAssembly extension that needs a canvas submits drawing commands to its own helper, which renders them on the CPU with Xen's canvas (`xen-draw`) and sends finished pixels to the window. Xen's scene descriptions support automated interaction tests; test assistive technology separately on each target.

The [keyring compatibility patch](../vendor/keyring/PATCHES.md) omits an unused asynchronous backend and its legacy serialization dependencies. Existing Apple/Windows native backends, synchronous encrypted Secret Service access, credential lookup precedence and legacy fallback remain in place. This internal copy deliberately does not offer upstream async backend features; the application's configured features are preserved. The regenerated root lockfile passes the strict local `cargo xtask audit` gate with no vulnerabilities or warnings; 37 targeted identity, relay-token, upload, About/license and locale tests pass. Actual OS credential access, complete platform-runtime verification and hosted CI success are not claimed.

<details>
<summary><strong>Workflow definitions</strong> — not a live claim that CI is passing</summary>

<!-- CI-START -->
These are workflow definitions, **not live passing-status claims**.

- [Architecture map data](workflows/architecture-map.yml)
- [Local release preparation](workflows/artifacts.yml)
- [Quality gates](workflows/ci.yml)
- [CodeFlow card](workflows/codeflow-card.yml)
- [Dependency news](workflows/dependency-news.yml)
- [Dependency roll into dev](workflows/dependency-roll.yml)
- [Generated documentation](workflows/docs.yml)
- [Admit reviewed extension](workflows/extension-approve.yml)
- [Extension source submission](workflows/extension-validate.yml)
- [Check language files](workflows/languages-check.yml)
- [macOS programs](workflows/macos.yml)
- [Website preview artifact](workflows/pages.yml)
- [Release deployment](workflows/release-deploy.yml)
- [Release build](workflows/release.yml)
- [Runner budget](workflows/runner-budget.yml)
- [Security audit](workflows/security.yml)
- [Check themes](workflows/themes-check.yml)
- [Pull request metadata triage](workflows/triage.yml)
- [Windows programs](workflows/windows.yml)
<!-- CI-END -->

</details>

## Explore the workspace

| You want to… | Start here |
| :--- | :--- |
| Understand ownership and data flow | [Architecture](../docs/architecture.md) |
| Integrate against application contracts | [API reference](../docs/api/README.md) |
| Build, run or inspect validation limits | [Development guide](../docs/development.md) |
| Understand catalog signatures and installation | [Extension store](../docs/extension-store.md) |
| Prepare the static website | [Website guide](../docs/website.md) |
| Check what has and has not been demonstrated | [Release readiness](../docs/release-readiness.md) |
| Contribute or report a security issue | [Contributing](../CONTRIBUTING.md) · [Security](../SECURITY.md) |

The website is dependency-free. Its build validates local resources and stages a fresh output directory; the application, not the website, verifies catalog signatures. Local tooling does not implicitly deploy the website or populate production trust.

<details>
<summary><strong>Latest development changes</strong></summary>

<!-- LATEST-START -->
## Unreleased

### Added

- On the Send page a paper bird comes into the card of the device you pick and flies there; it hurries while you hold to send and while the files go, and leaves when they have arrived. It stands still with reduced motion or behind another window.
- The Clipboard extension keeps a history: what was sent and received, with which device, when and whether it arrived. It can be searched, copied again, sent again and pinned; it has limits of number and age, and a notice with **Clear history** as it grows. It stays on the device and can be turned off.
- The clipboard service carries a picture as well as a text (`peersus.clipboard`: `read` and `observe` with `pictures`, `open-read`, `open-write`). With the Clipboard extension and its synchronization on, a picture copied on one device is on the clipboard of the other, between computers and Android phones.
- On Linux, an extension's page can show a view another application on the same computer lends, for example a terminal (`Node::View`, the page feature `view`, the service `peersus.views` and its permission `views.show`). The window borrows it: the person pairs the two applications once with six digits, the other application asks before it is shown, and it is used on the page as at home. Its name stands over it, painted by the application, and nothing of the page can lie over it. The person can split its place in two and have a second one beside the first, each lent and used on its own. A view goes on while another page is open, and ends with its button, with the extension or with the window. The extension is told nothing of what is seen or typed there.
- On Android privileged work goes through Athena first, in the Play and the community distribution alike: putting the remote control service back, processor readings and the clipboard in the background (and, in the community distribution, installing an update without a question) use Athena's own API (`ro.athena.api`) while its service runs, and a Shizuku-compatible provider (Shizuku, or Stellar through its Shizuku compatibility) only when it does not. Settings shows one Binder section: each provider, its state, which one is in use, and one Request permission button. A provider that is there but cannot be used is said, never passed over. See `docs/privileged-providers.md`.
- Let an extension page offer two options on a pull switch (`pull_switch` in `peersus-api`): the chosen option rests in the accent on the left or right, and a tap, a swipe or an arrow key pulls the other one into it. Each option can carry a count and an attention badge. Only a gesture the person made is animated; a change the extension sends lands at rest, as does every change with reduced motion.
- Extension pages can ask for a live text field (`field` with `live: true` in `peersus-api`): it sends what it shows at each change, the word the keyboard is still composing included, as an `edit` event, and a submit empties it without one.
- Experimental macOS builds on each release: `Peersus.app`, ad hoc signed and not notarized, as one zip for Apple silicon and one for Intel, with GitHub build provenance and the steps to open it the first time in the release notes, the README and the download page. Tried only in virtual machines; it does not update itself, and a failed macOS build does not hold a release back.
- Put the window buttons at the left end of the desktop bar (Settings → Appearance → Window → Buttons side: As the system, Left or Right). The bar is read from the other side: close, minimise and maximise at the window's left edge in macOS's order, with the state and the menu beside them, and the Peersus mark at the right end; the buttons that come out on approach open from the left too. As the system means the left on macOS and the right elsewhere.
- Continue a file after its connection breaks (Settings → Outgoing files → Continue interrupted transfers, `--resume-transfers`, off by default and needed at both devices): for a file of 8 MB or more the receiver keeps what arrived as a hidden part in the folder it was saving to, the sender holds the transfer as Waiting to continue for up to a day while Peersus keeps running, and when the device is back the same file is offered again and goes on from the kept part after both devices check those bytes are the same; Continue (`continue &lt;transfer&gt;`) asks for it at once, Cancel lets go of it, and a part nobody continues is removed after seven days; a folder being sent waits the same way and goes on from the file it had reached, sending again the small files the break ended.
- Pause a file while it is being sent (the Pause button on its card, `peersus pause &lt;transfer&gt;`), and Continue it later from where it stopped. It works for the same files and under the same conditions as continuing after a break: 8 MB or more, Continue interrupted transfers on at both devices, and Peersus kept running on the sending device; the receiver sees the transfer as failed with the reason that it was paused until it is offered again. Only the sending device can pause.
- Open the folder a received file was saved into from the history (the Open folder button on its row, `peersus show-folder &lt;transfer&gt;`), on Linux. On Android, where the system puts the file in the folder you chose, the row has Open, which opens the file itself with an application of yours; it says so when the file was moved or deleted, or when no application there opens it. Other systems say plainly that they cannot.
- Android community updates now install a non-debuggable APK by default. Testers can turn on Settings → Device → Updates → Install debuggable builds, or turn it off to return to the normal APK on the next update. Each ABI has both files, signed with the same app key and individually listed in the signed checksums.
- Keep what has gone by itself in a list the person can read later, behind a small round bell at the right edge of the page, beside the window bar, that is there only while the list has entries and grows into the list in one move as the search of Settings does (the same bell, at the same place, shrinks it back; ten seconds untouched, a press outside, Escape or Back close it too): a notification that goes by itself and opens nothing is kept unless its extension marks it `lifetime: temporary`, so is every sentence the application says of its own (its failures), the same words said again are counted, at most eight of one sender's and thirty-two in all are kept, and each entry's cross or Clear all (`answer-notification`, `clear-notifications`) removes them.
- Walk through a first-run tutorial in the normal desktop or mobile app. Name the device, practise a QR send and a direct send to any saved example device, then accept an offer from the same device. The real transfer cards show progress and elapsed time. Match a new device's pairing number (a wrong choice draws a new round), cancel a running transfer in Transfers, and use the extension switcher. Back restores the previous step; skip any time or replay it from Settings. Nothing goes over the network. Only a confirmed device name and the tutorial-seen flag are saved.
- Put extension pages in one place, Extensions, by default (Settings → Appearance → Extension pages in one place; a file that never held the choice loads with it on, so a person who had turned it on and off again finds it on and can switch it off once more). Exactly one page keeps its own place in the navigation, with its own name and picture, and opens at once with no switcher; two or more share Extensions with its switcher.
- Search Settings with one round button at the foot of the page, the same on a phone (above the bar of places, within reach of the thumb) and on a desktop (above the window bar when that is along the bottom). Pressed, it grows into the search field in one move; the same magnifier, at the same place, shrinks it back, and deleting all the text closes it. With reduced motion it is simply the button or the field.
- Show a hint of the Back gesture when Settings opens on Android: a back arrow comes in from the left edge as a swipe does, ringed in the accent and haloed in the second accent, at the first three entries into Settings and once more in each of the first ten visits when you stay still in it for twenty seconds. With reduced motion it stands still for a moment. The visits are counted in the preferences (`settings_visits`).
- Send text and links directly to a saved device or by code/QR without an extension. Paste on Send or use Android's share sheet, then choose where to send. Accepted text opens a card with Copy and, for a web link, Open; closing it keeps the text in Transfers history.
- Offer extension destinations on Send only for the media classes they accept. File actions receive a type identified from the contents, not the filename; shared-text actions can tell whether the whole draft is a web link. Contents still use the existing permission-checked selection handles.
- Offer file-based extension destinations for staged text and links on Send when they accept text, alongside shared-text destinations. File actions receive the draft as text.txt without changing its contents.
- Capture crashes on Linux, off by default (Settings → Diagnostics, `--crash-capture`): a separate `peersus-diag` program watches the owner and each window from outside and writes a minidump to the local diagnostics folder when one crashes; nothing is sent, and the page lists, opens and deletes the reports.
- Let an extension, with the person's permission, read the date and time on the device to the minute (`peersus.clock` `wall`, `clock.wall`) and record from the microphone into its own storage as a WAV (`peersus.audio` `record`/`finish`/`cancel`, `audio.record`; on Android the system's microphone question is asked from the open window).
- Prepare signed releases through the manually dispatched workflow and publish only through its protected job; Linux and Windows program archives, the AppImage and the community Android APKs are covered by the channel's signed SHA-256 list.
- Let extension pages nest four levels deeper (`MAX_DEPTH` 16) and send only the style properties that differ from the default, so a conversation with threads and voice messages fits on a desktop page.
- Show Restore on the window's enlarge button while it is maximised, with marks drawn like Heresia's and names for screen readers.
- Route Back by scope: what the application opened closes first, then an extension page that takes Back (`back` page feature, `Event::Back`), then the first screen; on Android leaving takes a second Back with a short notice (Settings → Device, on by default). Escape is Back on a desktop.
- Fold each extension on the Permissions tab to its name and how many of its permissions are allowed; a press opens its switches.
- Let an extension page show this device's own picture (`Node::Avatar` with `this-device`).
- Add a searchable Architecture page to the site with five views and guided flows. CI refreshes the public data independently of site deployments; the page keeps a fallback snapshot.
- Move the desktop window bar between the top and bottom in Settings → Appearance. The choice is saved and menus open toward the page.
- Choose how a desktop window shows its own window buttons in Settings → Appearance → Window → Buttons, as in Heresia: Always shown in the bar, or Show on approach, where one Window controls button at the end of the bar brings minimise, maximise and close out of the bar (under it, or over it with the bar at the bottom) while the pointer is near it, keeps them while the pointer is on the way to them, puts them away a moment after it leaves, and keeps them out after a press until a press elsewhere. A press right after they come out does nothing, as it was aimed at what was there before.
- Choose the renderer in Settings → Appearance and see which backend the window actually uses. Vulkan is tried first where supported, including on Android. On desktop, compare local frame times, main-thread CPU and resident memory against the current renderer using the same short synthetic scene.
- Download the person's language for this release from the repository's languages branch (the device's language by default), keep it cached, show English for whatever it does not translate, and add a Languages page to Settings that shows how far each language is translated, imports a language file, saves the template and opens the page to share a translation; extensions can ask for the person's language (`peersus.language`).
- Keep an extension's unchanged permissions across a Store update when its sound predecessor also came from the Store, or across a reviewed development replacement with a sound predecessor. An ordinary file replacement starts with nothing allowed.
- Let an extension page follow a two-finger twist (`rotate` page feature, `Event::Rotate`), so a map can turn on a phone.
- Allow extensions to render accessible canvases in their own process: WASM draws on the CPU in its helper, while native libraries and standalone executables supply their own finished frames. The desktop owner authorizes the handoff and the window receives bounded rasters directly; on Android the owner and window share an in-process frame slot. The window composites the finished frames.
- Attach a paired desktop proportionally to a local edge while keeping its real display sizes. The pointer enters and returns at the corresponding fraction of the edge; free placements still use their original coordinates.
- Copy settings to another device (Settings → Device → Copy settings): choose Export or Import on one selector, whose accent drains out of one option, gathers into a drop and wraps the other; Export offers Copy and Save as…, Import offers Paste and Load file…, sliding out of the selector (rightward on a desktop, downward on a phone). What is read is applied only after asking. Each device keeps its own name, network, folders, pairings and identity; extension values are taken only where the extension is installed and accepts them, key bindings only on a desktop that can bind them.
- Let an extension page offer two to four options side by side on the application's own selector (`segments` page feature, `Node::Segments`), answered with `Event::Select`; the chosen option is wrapped in the accent, which flows to the next option the extension names.
- Fastlane store metadata for Android (descriptions, icon, screenshots) in the repository.
- Settings → Extensions can order the list: not installed first (the default), installed first, or A to Z. Installing or removing an extension no longer moves its card while the page is open.
- Extension pages can draw a `pin` picture, for what is kept in view before the rest (a pinned conversation or message).
- Drop a file anywhere on an extension page, or paste one there (Ctrl+V, Cmd+V on a Mac), on a desktop: a page that asks for it (`file` page feature, `Observe::File`) is handed it as `Event::File`, a context it redeems once with `peersus.files selected`, as a file chosen in the picker. One file at a time, and only for an extension allowed to select files; the page is told what the file is (its kind and type), never its path. Chat attaches a dropped or pasted file to the open conversation.
- Drag a box of a list on an extension page to another place in it (`reorder` page feature, `Observe::Reorder`): with the mouse at once, with a finger after holding it half a second; the box follows the pointer, the others of its list slide aside to make room where it would land, and the page is told where it was let go (`Event::Reorder`). Chat puts pinned conversations in order this way, in place of the Move up and Move down menu items.
- Android: remote control asks for the person's agreement in the application before the accessibility service is turned on or used. The words say that Android's Accessibility API is used, what a controlling device can do and that only the text of the field typed into is read; they appear by themselves when a device is first allowed to control the phone, and on the Settings row and its switch. Declining changes nothing and asks again next time. A phone where the service was already on asks once after the update, and remote control waits for that answer.
- Themes have a tab of their own in Settings: which colours the application takes, the themes others made, and the editor of your own. Press Show themes to fetch the list, press one to try it in the whole window, and save it to keep it. The list is fetched only when you ask, holds colours and nothing else, and stays on the device. You can share a theme of your own through the project's GitHub page.

### Fixed

- On Android, what was copied in another application is synchronized when Peersus comes back to the front, instead of only at the next copy made while it is there.
- The pointer no longer sticks between two computers for up to half a minute when the system's location service hangs on Linux: the desktop, which would stand still with it, is then not asked for the location. A device that does not answer when the pointer crosses to it, or falls silent while it is controlled, gives the pointer back after two seconds.
- On Linux, the clipboard and the pointer that crosses to another device work again after the person logs out and in, or the desktop restarts. The application goes on running between two sessions, and held on to the one that was over: its display, the key to it, and the portal that hands the pointer over. It now finds the new one by itself.
- On a desktop, a clipboard that could not be opened when the application started is tried again when it is next used, instead of staying unusable until a restart.
- The website answers a link checker: a request for a page's headers alone (HEAD) was told that no page exists. A page has one address, `/install`; `/install/` and `/install.html` lead to it. An address where nothing is shows a page that says so. Install, Security and Support use the whole width of a wide screen, long commands in the documents stay on the page, and the sign on the browser's tab stays in every folder.
- On a phone, the window no longer stops following the application after the screen was off and on again. It went on drawing and scrolling, but switches seemed to do nothing, although they were saved, and the place of the extensions was missing: the phone was taken for one still asleep. The other devices saw it sleeping too.
- Every button of a mouse works on the computer the pointer has gone over to: the two under the thumb, which go back and forward, and the further ones of a mouse that has more, up to sixteen. Only left, right and middle were sent before, and the others did nothing there. Windows and macOS have the first five; on a phone the button that goes back goes back.
- A pen works in the window as a mouse does: it lights what it is over, its right button opens the menu, and holding the circle to send goes on while the hand rests. So does the pointer another of your computers has of its own on this one. On GNOME its right click did nothing in this window, and a hold ended after less than half a second.
- On GNOME, a change at the edges of the screen (a device that comes or goes, an extension that is updated) no longer risks ending the whole desktop, with every window in it, while the computer is busy. Peersus could let go of the desktop's input while the desktop was still preparing it, which GNOME does not survive; now it waits until the desktop has finished.
- On Linux, a crash no longer leaves what Peersus worked with on the disk. The optional crash capture held its arguments and its environment, where keys and tokens can be, in plain text. Now it tells where each thread was, and `[redacted]` stands for the values Peersus was started with and for the names of your files. The copy of the memory that the system itself makes (`systemd-coredump`) cannot be cleaned, so none is made of Peersus and its extensions any more. Delete captures made earlier (Settings → Diagnostics → Delete reports) before you share the folder.
- On a phone, the field you write in stays above the keyboard on every page, also in Settings and on an extension's page.
- A small button whose words are wider than a narrow phone makes them smaller; before, they were cut at both ends in some languages.
- A folder mounted from another device stays usable however many files it holds. After 4,096 different files and folders had been seen through it, every new one was answered with "Device or resource busy" until the folder was mounted again; now the ones used longest ago are let go of and found again when they are needed.
- A press on a button that acts on a device or an extension (Forget, Test, a Send destination, an extension's permission, setting, install, update or restart) acts on the one that was under the pointer when it went down: if the list changes before the release, the press does nothing instead of reaching the device or extension that moved into that row.
- Pictures an extension shows without rounded corners are no longer drawn half transparent, and the window keeps at most 64 MiB of cut pictures, whatever sizes an extension asks for.
- An extension page with more than 32 text fields is shown; text typed into an extension page in Settings survives scrolling the page out of view; a refused edit says it was not understood instead of 'too fast'.
- With 'Size text separately', one-line labels, buttons and headlines keep their whole size instead of being shrunk to the room of the unscaled text.
- Keyboard shortcuts work on a non-Latin keyboard layout and with Shift and a digit, as before the move to Xen; a shortcut pressed twice after an idle moment runs once.
- When the owner stops while an install agreement or a received text is open, the window shows the recovery page and can be closed again.
- The Send countdown keeps ticking for codes valid longer than ten minutes; the warning that a permission is missing is shown in the interface's language; the remote-control words appear in the window in front when the background service passes the change on.
- On macOS the renderer choices are the ones the build has (Metal, Vulkan, Software); a preference saved elsewhere stays shown and can be replaced.
- Restored scrollbars in the Xen window, including scrolling lists, menus, dialogs and extension pages. Drag the thumb or press the track to move a page; on a phone, swipe through the indicator. The language picker, long key-binding descriptions and bounded transfer lists keep their bar while they overflow. In the continuous Settings sheet, the group icons stay on the track and jump to their sections.
- An idle Peersus no longer opens a new encrypted connection to every relay at every network report (one every 20 to 26 seconds, for as long as it runs): the local copy of `iroh` 1.7.0 keeps its address-discovery connection and reads it, and probes every relay again only in the full report, now once an hour (upstream: every five minutes), and at a change of network; the cost of the hour is that a slower preferred relay is noticed up to an hour late on an unchanged network. Measured with the five-minute interval on Linux over 320 s with nothing connected: 277 671 bytes sent became 45 501 and 502 715 received became 147 036. The accepted cost: a public address that changes without the device seeing it may be reported up to a minute late, with the relay path kept meanwhile. Not measured on a phone.
- On Android, Peersus finds Athena again by itself after Athena's service stops and starts: remote control and the background clipboard rebind without the window being opened, with a retry after 1, 2, 4 … up to 60 seconds, and no permission question during recovery. A slow Athena no longer holds up Settings, and remote control turned off in Android's own settings while a recovery runs stays off. Seen on one phone: reattached 0.9 s after the service restarted, the application in the background.
- On Android the keyboard is told what the focused field holds, its selection and the word being composed, as an Android text field tells it: a long press after an autocorrection no longer deletes text, a correction of a finished word replaces it, the capital at the start of a sentence follows the text, and the keyboard's cursor keys and select mode move and extend the selection. A secret field's text is never told.
- On Android the notification of an incoming file goes as soon as it is accepted, whether a folder is then chosen or not, instead of staying until the file starts to arrive. On a desktop the Peersus name beside the mark no longer breaks over two lines when the window buttons are at the left.
- A new approved build of an extension at the same version (development extensions stay at 0.1.0) no longer stops the whole store with "The extension approval is older than one already accepted" at every refresh: it is offered as an update (**Update** on its card, and automatic updates take it), keeping what the extension was allowed as a newer version would. Which build is installed is recorded in its folder; an extension installed before that is offered one update. An offer of an older build than the one accepted on a device is now turned down for that extension alone, which keeps its build and says so on its card and in the start-up notice, while the other extensions refresh as usual.
- The tutorial replayed from Settings no longer loops at its QR step (it answered every practice action with "Application stopped"); the page now scrolls by itself to the control a step points at when it is below or above the fold, a place of the bar is lit whole instead of as a sliver at its edge, the tutorial's bar moves out from over the control to press, and a page the person scrolls on purpose is never pulled back.
- Read the pairing QR at hand-held angles and keep the camera preview moving. The code with round finder rings is now read in synthetic camera frames at every tilt tried, 0° to 30° on both axes (before, only when the phone was square to the screen), and the Android camera's thread only hands frames over: one worker per scan decodes the latest frame, which takes about 7 ms for a 1920 by 1440 frame on the build host (50 to 70 ms before).
- Remove the heading of Settings on Android (its title, search and Close, and the choice of its edge in Appearance): Settings is left by Back or by the bar of places, which marks no place while Settings is open and marks the place under it again when it closes.
- Draw a list or picker opened in Settings, such as the language list, above the search button instead of under it.
- Let desktop pages paint and receive pointer input in the gaps of the window bar, without taking away the window controls or resize grips.
- Group desktop Diagnostics into three cards with a report refresh action. Show the active renderer and any fallback or recovery, and include those details and the saved renderer preference in the private copied summary.
- Keep Android Vulkan rendering at the current window size after rotation or resize instead of stretching pixels from a buffer with the previous dimensions.
- Release held input when either device withdraws access or the paired visit disconnects, even between data streams. A remote refusal reveals no reason and is not reported as a transfer error.
- Keep only current grants whose declaration is unchanged in a Store update or reviewed development replacement. An untrusted predecessor or forgotten pairing carries no grants forward.
- Open the desktop window from bare peersus and use peersus owner for headless or login-service starts.
- Keep catalog extensions in one stable list across installation and removal, with a green Store badge, inline enable/disable and update actions, always-visible installed-plugin configuration and actions, expandable package details and installation from file beside shared search.
- Keep direct connections first with independently enabled, reorderable relay fallbacks, retained addresses, advanced timing and credential controls, and a compatible migration to the new project relay default.
- Native helper compilation and Linux staging honor CARGO_TARGET_DIR so desktop programs and their helpers use the same build output.
- Keep one bounded previous generation of the desktop owner log without breaking inherited log handles or the window's startup error reader.
- Install Linux user executables together under lib/peersus behind one bin/peersus symlink, preserving it during in-app updates and reporting legacy files without removing them.
- Linux staging refuses to overwrite an existing distribution; regression scenarios cover default, relative and absolute target paths.
- Use the shared atomic writer for the catalog rollback floor instead of a predictable temporary file.
- Allow full-width extension action labels to wrap rather than forcing them onto one line.
- Keep all desktop header controls visible in narrow windows with flexible navigation and reduced decorative spacing.
- Let the desktop device-name field shrink so its Save button stays readable in narrow windows.
- Keep the language list inside safe window bounds, flip it above the selector when needed, and contain wheel and touch scrolling within the list.
- Include generated AppImage files, checksums and runtime notes in the release-preparation artifact.
- Draw a translucent shape of an extension's drawing in a layer the size of that shape instead of the whole drawing, cutting the window's CPU per map zoom step by about 35-40%.
- Stop the store, updates and languages from running out of GitHub's 60 requests an hour per network address: the store is checked every thirty minutes instead of every five (a person may ask once a minute), and when GitHub says its limit is reached nothing more is asked until it ends, also after a restart, with that said instead of "could not be reached".
- Stop the sliding strip of languages on Settings &gt; Device, and a long line that glides by itself, while the window is not the one in front (behind another, minimized, or an application in the background). The strip stops where it is, instead of jumping back to its start, and goes on from there when the window is in front again; a long line draws nothing while it rests at either end. The fades at the two ends of the strip now cover its whole height instead of its top corners only.
- Draw again only the part of a window that changed while it keeps drawing, instead of every node of it for every frame: with the strip of languages sliding on Settings &gt; Device, the window's work per frame went from about 1.07 ms to 0.62 ms and its CPU from 14.7% to 9.7% of one core; frames compared pixel by pixel on six pages are the same as before.
- Say which permission is missing on the device that receives: when the extension a transfer was for refuses it for a permission it declares and the application itself finds not granted there, the standard missing-permission notice is shown, instead of the transfer being dropped with only the sender told that it was not confirmed. An update that keeps an extension's permissions now also shows that notice for each one it could not carry over (its declaration changed), so a feature does not stop silently after an update.
- Translate every message of the interface in all twelve languages again: the template has 1397 messages, each language file had fallen 118 behind (Romanian 284).
- Note what changed in a window's drawing only while it keeps drawing, so a window at rest, a test or a benchmark pays nothing for the partial redraw.
- Redraw only the changed part of a window on a graphics processor alone: drawn by the processor (software rendering), the kept frames cost 11 MiB more memory and more time than drawing the window whole.
- An extension page's periodic interval no longer wakes the extension while it is scrolled out of view, the application is in the background or the screen is off; it ticks once at once when seen again. Losing focus alone does not stop it.
- The Transfers page lists the newest finished transfer first again, under every filter and search; it had turned the order over twice and put the oldest at the top.
- Settings now opens on a short tap of two fingers, not as soon as two fingers touch: a pinch to zoom or a two-finger swipe no longer opens it.
- On a phone, flicking a page up and down in quick succession no longer throws it back the wrong way: the speed of a fling caught by the finger counts only while the finger keeps the same direction.
- Scrolling costs less processor time: a scroll now moves the page instead of measuring every text of it again at each frame, and scrolled content moves by whole device pixels so its text is not prepared again at each frame. On a 4K 120 Hz desktop the window used about half the processor time on a long list of devices and about a fifth less on other pages.
- The marker of a segmented choice (Stable / Pre-release and the like) stays on its option while the page scrolls instead of trailing it by a frame.
- The extension store no longer comes up empty when one extension's release was published as a draft or a prerelease: that extension is left out and the others are listed.
- An extension page with a fixed-width column no longer runs off a narrow card or a phone screen: the column is narrowed to the room it has.
- A file sent over a slow path (a relay, mobile data, a weak link) no longer fails at the sender as "network operation timed out" with every byte shown as sent while the other device is still receiving it. The sender handed the whole file to the transport at once (up to 16 MiB since the larger windows) and then waited only 30 s for the word that it was kept; it now waits for those bytes to arrive first. Its progress is what the other device says it has taken, told beside the offer as the deadline is, so both devices show the same progress; with a device that does not tell it, what was handed over is shown, and the whole file is counted only when the other device says it kept it. Reproduced on a loopback held to 1 Mbit/s with a 5.5 MB file: timed out after 30 s before, complete after 49 s now.
- When the pointer is carried to another device and that device stops taking input, the notice says what happened to the visit ("The input visit ended: the other device is not available now") instead of "A plugin could not complete the action: what it needs is not available". The pointer was already given back; why the device stopped is now also in the development trace of the transfer that was lost.
- Extension pages that measure themselves with a box placed over the whole page answer to presses again: Chat showed its conversations and buttons, and nothing on it could be pressed. A box with a place of its own (`at`) keeps its turn among its siblings, as before the window moved to Xen; only an `overlay` is raised over them.

### Development

- Move to Xen 0.1.0-dev.11 from 0.1.0-dev.4, all its packages together, and take `xen-lend` for the views of other applications. The first frames no longer wait for the graphics driver, and on Windows the renderer can be changed while a window is open. The engine no longer brings a graphics driver by default, so the window asks for OpenGL, Vulkan and Metal by name; a view of another application is the content of a window now.
- The local iroh copy has two more settings: `Endpoint::set_resting` (fewer periodic reports while the device sleeps) and `Path::set_pulse` (the keep-alive of an open path).
- Move every dependency that can move to its newest release: fuser 0.23 (its typed arguments; locks are still refused as before), minidump-writer 0.15, zune-jpeg 0.5.19, tokio 1.55, zbus 6.9 (RUSTSEC-2026-0724: a message with a header field it does not know no longer cuts the application off from the desktop's bus) and the rest of the lockfile; the Android build to Android Gradle plugin 9.5.3, Kotlin 2.5.0 and Gradle 9.9.4. The Rust toolchain is 1.101.0; what the source declares as the least it needs stays 1.96. Left for later: keyring 4, which replaces the credential backend.
- The end-to-end test of mounted folders follows the Volume extension again: Remember is a switch of each share and mount, and rows are read in the order they are drawn.
- Release deployment: the GitHub release and Google Play are chosen by default and each waits for approval; what is already published, or older than what is, is said before an approval is asked for; publishing a `dev` release removes the older `dev` releases and their tags.
- dev.sh deploy finds each phone again by its identity after the build and before installing, so a wireless adb connection renamed during a long build no longer fails the phone's update.
- A measured demo run that cannot write its report fails instead of exiting successfully.
- Dependencies: rustls 0.23.49, wasmi 2.0.6, rcgen 0.14.12, xcursor 0.3.12 and the rest of the lockfile at its newest compatible releases.
- The interface takes the monospace of its small labels and any letter its own typeface lacks (a name in another script, a symbol) from the system's fonts, through Xen's `xen-fonts` package; the search runs beside the start. The local `winit` manifest is gone with the Wayland title renderer it selected: the application paints its own frame and builds Xen without `wayland-frame`. Measured against the last Freya build on the same phone (median of five runs): scrolling Send 174 against 319 CPU ticks, memory after use 164 against 184 MB, a requested frame on screen after 29 against 44 ms, 47 against 65 threads.
- Use Xen for the desktop and Android interface, including the window frame, tutorial and extension pages. The desktop program is still `peersus-ui`. Screen tests draw the same scenes without a display; the `demo` feature builds the picture and replay tools. Extension canvases are drawn in their helper processes, not the window. Xen comes from crates.io, every package pinned to the same development pre-release (`=0.1.0-dev.4`); no copy of the engine is kept in the repository, and the Android package takes the engine's Java bridge from the resolved `xen-ui` package.
- Lockfile: `tokio` 1.54.2, `socket2` 0.6.7, `indexmap` 2.15.0, `aws-lc-rs` 1.20.0 with `aws-lc-sys` 0.48.0, `ml-kem` 0.3.8, `module-lattice` 0.2.7 and `zruntime` 0.2.5.
- The canvas stream tests stop frame time in their fixtures instead of depending on how fast the machine rasterizes, and the store row test measures the store in a desktop-sized window; both failed now and then under a loaded gate. Socket timeouts and the interpreter's poll stay on the real clock.
- Move the transport from iroh 1.5.0 to 1.7.0 (noq 1.7). Connections between devices and to the relay now prefer the post-quantum hybrid key exchange X25519MLKEM768 (pure Rust ML-KEM on the existing ring backend) and still offer X25519, so a device on an older build still connects. Clients offer relay protocol v3, which binds the handshake to the relay's address, and fall back to v2 for a relay that has not moved. The project relay's site patch moves to iroh-relay 1.7.0 unchanged apart from context. Checked by the desktop gate on Linux (clippy, 2881 + 149 + 1220 tests, dependency audit) and a compile of the patched relay; iroh 1.7.0's sender still drops a failed transmit instead of handing the error to noq, which the local netwatch copy relies on.
- Move the rest of the lockfile to the newest compatible releases (71 packages, among them hyper 1.13.1, http 1.6, minidump-writer 0.14.1 and windows-registry 0.101), raise the exact pins to rustls 0.23.48, object 0.41.1 and wasmparser 0.264 (with wat 1.264, so one wasmparser of this line is built), and move the local accesskit copies to accesskit_atspi_common 0.21.2 and accesskit_unix 0.24.2, which upstream changed only in version and dependency floor. Left for later: atspi 0.30 and zbus-lockstep 0.8 (local copies with patches), keyring 4, winit beta.5 (it follows Freya) and the Rust 1.100 toolchain.
- Move every dependency that can move to its newest release: the transport to iroh 1.5.0 with netwatch 0.20.2 (its local copy now keeps only reported send errors and a Windows build without `chrono`; the `tokio-rustls-acme` copy is gone because 0.10 reads certificate times without it), wasmi 2.0.4, nix 0.32 and minidump-writer 0.14 for crash capture, x11rb 0.14, zbus 6.6, and the Android bridge to jni 0.22, which only one module of each Android crate names now. Checked by the desktop gate on Linux and by Android compiles (arm64 and x86_64, exported native symbols unchanged); nothing was run on a device, and Windows builds and real-device connectivity were not checked.
- Read pairing QR codes from camera frames with rxing (ZXing's Rust port, Apache-2.0) in place of rqrr and a private finder-middle reader, which are removed from the application; rqrr stays only in the opt-in emulator integration test.
- Require every extension manifest to name its execution kind. Discovery, installation and store checks refuse an omitted declaration instead of treating it as a standalone executable.
- Keep pan and zoom previews on finished canvas bitmaps only. Remove declarative subtree following and the unused scale and overscan options; keep small drawings and bounded retained strokes.
- Keep reviewed trace events in optimized desktop deploy builds and add bounded, private development-only panic and hang reports. Desktop release preparation rejects development diagnostics at compile time.
- Backport maintained netlink and title-font dependencies without disabling network monitoring or native window decorations; retain upstream licenses and patch provenance.
- Replace unmaintained token-pasting dependencies through minimal Freya and rav1e compatibility manifests while retaining image-format support.
- Migrate Linux sleep, theme, portal preferences and accessibility wire consumers to zbus 6 while retaining protocol/signature checks and original licenses; full platform runtime verification remains pending.
- Remove the unused asynchronous keyring backend's legacy wire dependencies without replacing the application's native credential stores or lookup behavior; the regenerated root lockfile passes the strict local audit without suppressions, while hosted CI and platform runtime verification remain pending.
- Keep application About, prototype security notes and dependency documentation synchronized with local security patches and their actual verification limits.
- Implement the Android upload WASM guest and explicit caller-scoped file, consent and HTTPS host services, with opaque credentials, cancellation and a manual development package; device and live-upload acceptance remain pending.
- Gate the upload guest's formatting, strict lint, protocol tests, WASM compilation and real isolated-worker exchange with synthetic host replies; retain platform-verifier licenses and pinned Android artifact provenance.
- Package the licensed Upload WASM separately with `cargo xtask upload-wasm` for manual development installation. The Android application build does not seed it or grant it file or network access.
- Add explicit development desktop and Android builds plus signature-checked, data-preserving deployment to selected devices without implicit installation or uninstall.
- Add root build, strict-check, isolated store-demo and loopback-only website-preview shell helpers using the existing build tasks.
- Stage clearly labelled public store fixtures under store-test/ without populating or changing production trust.
- Provide a disposable desktop store owner backed by the real verifier, installer and module hosts.
- Consolidate build caches under target/ and place Android native staging, Gradle intermediates and packages there instead of source directories.
- Pin the Rust build and formatting toolchain and use its declaration in CI and release-artifact workflows.
- Include the toolchain declaration in local Flatpak source snapshots and add staging regression checks to the metadata gate.
- Generate marked README and changelog sections from workspace metadata, plugin manifests, workflow definitions and curated change entries; check reproducibility in CI.
- Wait for sender-side profile exchange completion before checking picture-transfer counters in integration tests.
- Keep translation catalog coverage across multiline Rust calls and include the remaining settings controls in that check.
- Update the withdrawn async-executor 1.14.0 dependency to patch release 1.14.1.
- Describe each application release only by its signed SHA256SUMS: the tag v&lt;version&gt;-&lt;channel&gt;.&lt;build&gt; locates it, the artifact names carry the version, channel and build, and archives list each program's digest. Development builds follow the dev channel; the Linux install script and the download page read the same signed list. On supported program-folder installations, the installer keeps that list beside the programs so the owner can check them once per start and repair missing or damaged programs from the running build's release.
- Move the toolkit to Freya 0.6.0-alpha.3 and Skia m156.7 (bindings 0.105.0-beta.5, which fetch Skia from their author's fork); the vendored copies carry their patches forward. The Android system font size the toolkit now offers is not applied: text size stays the choice made in the application; a touch drag starts after 8 logical pixels instead of 2.
- Move the toolkit to Freya 0.6.0-alpha.4 (Skia and winit unchanged); the vendored copies carry their patches forward, and the patches upstream now has are dropped. A scrolling run of the demo probe (`--demo-probe-scroll`) measures what scrolling a page costs.
- Move the toolkit to Freya 0.6.0-alpha.5 and winit 0.31.0-beta.5 (Skia unchanged); the vendored copies of both carry their patches forward, and the `rfd` 0.18 edit upstream now has is dropped. A window whose graphics backends all fail to start ends the launch with the toolkit's launch error instead of a panic.
- A local development package on a phone no longer shows the version code Android needs for the installation as its build number (it read "build 69" long after that release): `./dev.sh deploy` passes it to Gradle as `PEERSUS_ANDROID_VERSION_CODE`, and the program has a build number only when `PEERSUS_BUILD_NUMBER` is given, as a release does.
- Dependency updates curated from the Dependabot proposals: `serde_json` 1.0.157 (RUSTSEC-2026-0649 and RUSTSEC-2026-0650), the WASM interpreter `wasmi` 2.0.5, and compatible patch releases of terminal, async, image and file-handle helpers. The transport, TLS and Kotlin proposals are deferred.
- `serde`, `serde_core` and `serde_derive` 1.0.230: 1.0.229 was yanked by its authors, which the dependency audit refuses.
- `zbus` 6.10: an earlier one could be cut off from D-Bus, or made to use up memory, by a single message (RUSTSEC-2026-0740).

### Documentation

- The website has a Docs section made from the repository's own documents: how Peersus works, the extension contract, and how to run and build it. The architecture map and the architecture document lead to each other.
- Add architecture, API, development, website, contribution and security documentation.
- Add issue, pull-request and discussion templates with guidance for non-sensitive diagnostics.
- Align website build instructions with the desktop helper and Android distribution-flavor build tasks.
- Check every page of `docs/` against the code: correct the guides and the API pages, mark the dated evaluations and engineering logs as records rather than current instructions, describe source snapshot, artifact preparation and signed prerelease publication separately, and remove two superseded notes.
- An iPhone roadmap (`docs/iphone-roadmap.md`): what an iOS build needs, what blocks it today, the stages and the decisions it requires. Nothing in it was built.

### Changed

- Settings is one page on the desktop too, as it was on the phone: it scrolls from top to bottom through every group, and a tab goes to its group and lights as the page passes it.
- The pictures of the window are its own now: fifty signs drawn for Peersus, cut the way its mark is, with an eye's lids and a seal that is the part in the accent. A sign opens once when somebody comes to it, and where one is it stands open: the arrow comes to rest in the tray, the lock opens, two devices get an eye between them. With reduced motion nothing moves. The pictures taken from IconPark are gone, and so is their licence from About. An extension names the same pictures as before.
- Peersus has a new sign: a P cut in one stroke, whose bowl is an open eye with a red seal in it. It stands for the first letter of the name in the header and on the site, has nothing behind it, and is the same drawing on the desktop, on Android, in the Windows package and in the middle of a code.
- The website has a new look, with the courier who carries the files on its first page and the application to try in the page itself. It is dark only, works from a phone's width up with a menu, and stands still after Pause or when less motion is asked for. The words about Windows, macOS and the extensions in the store say what is true today. The phone on its first page shows the application's own signs, which open there as they do in the application, and the picture of the desktop window is a new one.
- A phone whose screen is off costs far less battery. A paired device that is switched off is looked for less and less often, at most every fifteen minutes, and at once when the screen comes on or the network returns; the relays are asked for this phone's address every five minutes instead of twice a minute, also when none of them answers; connections with a device that sleeps prove themselves alive every 20 seconds instead of 5; and a window nobody sees is no longer kept up to date.
- Opening or listing a folder mounted from another device asks that device for two answers fewer each time (the attributes of the folder itself and of the one above it, which Linux does not use).
- On a Linux system with no graphics device (a virtual machine, a server), Automatic draws with the software renderer from the start instead of loading the GPU drivers' CPU fallback first: the window uses about 31 MB instead of 76 MB there. Xen 0.1.0-dev.2 no longer uses winit; the local copies of winit-android, winit-wayland and sctk-adwaita are gone. 
- A file that arrived opens with one press anywhere on its row or card, on Receive, Send and Transfers alike; the small Open and Open folder buttons are gone. On Linux the press hands the saved file to the desktop's own opener (refused in words when the file is no longer there, or a link or folder stands in its place); on Android it opens the file the system placed, as before. The folder it was saved into is the secondary press (right button or a long press) of the same row.
- Settings → About puts the yellow data and security notice just below the donation button and its terms. It stays open the first time you see it. Next time you open Settings it starts folded; press its heading to open or close it.
- Settings → Appearance holds the desktop window's choices in one card, Window: Bar position, Buttons and Buttons side, each with its choice on the same line. Android no longer shows the desktop-only renderer comparison note.
- Settings → Languages uses shorter cards with coverage, file size and actions at a glance. Wide windows show two cards per row; machine translations are marked with a sparkles icon.
- Name the Appearance switch for extension pages after what turning it on does: "Each extension on its own page", off by default, so the shared Extensions place is the default with nothing ticked. The saved choice keeps its meaning. On a desktop the open Extensions tab is itself the chooser of its page, showing the chosen page's picture and name, instead of a separate chooser beside the mark.
- Update channel, theme, window bar position, window buttons and relay order use the slime selector; the graphics renderer uses it in white.
- The Android version code is now the build number itself, the same number on the release, on Google Play and on the phone.
- The Android certificate verifier library is compiled from its vendored upstream source instead of a prebuilt AAR from a GitHub-hosted Maven repository.
- The desktop application id is now dev.axxa.Peersus (desktop entry, AppStream metadata, icon, window id).
- The Flatpak build installs and runs only WebAssembly extensions; a native or separate-program extension is refused.
- Skia is gone from the build. An extension's canvas is drawn in its own helper by Xen's CPU canvas (`xen-draw`, Xen 0.1.0-dev.4) and its pictures are decoded by Rust decoders, with the same drawing commands, limits and picture formats (PNG, JPEG, WebP, the first frame of a GIF, BMP). A line of text that stands from one frame to the next is shaped and covered once, then drawn from what the helper kept (at most 1 MiB, and only the lines of the last frame); such text sits on whole pixels. A build no longer compiles a C++ graphics library from source and needs none of its tools (gn, ninja, pinned source archives); the local copy of the Skia bindings and its scripts are removed. The window reads the interface font from the program itself instead of keeping a second copy in memory (about 125 KB less).
- The Flatpak manifest builds with no network: crates vendored.
- Extensions use less memory: the helper of an extension lets go of its canvas when nothing shows it, and the WASM host no longer keeps the module file and its parsed form after the extension has started.
- A file sent over a fast link with a long round trip (another continent, a relay) is no longer held to about 100 Mbit/s at 100 ms by the transport's own per-stream window of 1.25 MB: the window is 8 MiB, and what one connected device can make this one hold unread is now bounded at 32 MiB (it had no bound). Measured only on one machine, where nothing changed (130 → 132 MiB/s); the gain on a long link is not measured yet.
<!-- LATEST-END -->

</details>

---

Licensed under [Apache-2.0](../LICENSE). See [NOTICE](../NOTICE) for third-party attribution and [the changelog](../CHANGELOG.md) for the complete development history.

[![Star History Chart](https://gittrend.io/api/badge/chart/axxa-dev/Peersus.svg)](https://gittrend.io/repo/axxa-dev/Peersus)
