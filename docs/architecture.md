# Architecture and ownership

## Interactive map and data format

The [Architecture map](https://peersus.axxa.dev/architecture.html) shows source and documentation anchors, not live devices or grants. `scripts/gen-architecture-map.py --data-only --output DIR` writes the single `map.json` document, `peersus/architecture-view@1`. Its source commit and UTC commit time describe the code behind its nodes, links, labelled boards and walkthroughs. The website stages a snapshot and the browser can refresh it from the `architecture-map` publication branch without a site deploy. Readers ignore unrecognized fields, use a generic style for new kinds, and reject an unsupported major version.

CI publishes on relevant `main` pushes or a manual run on `main`; a change on `extensions` alone does not start it. Extension declarations come from the input checkout. The map names a known extension without making contract claims when its manifest is absent.

## Workspace map

| Component | Responsibility | Boundary |
| --- | --- | --- |
| `peersus-core` | Commands, snapshots, settings patches, pairing rules and per-device plugin grants | No GUI toolkit or concrete extension implementation |
| `peersus-net` | Authenticated transport, invitations, reconnect, file and text transfers, and local persistence | Owned by the application; independent of the renderer |
| `peersus-app` | Single owner, commands, local IPC, plugin lifecycle and store policy; brokers a one-use direct worker-to-window canvas connection on desktop and bounds and shares finished rasters on Android | Never rasterizes a plugin's canvas; on desktop the pixels do not pass through the owner |
| `peersus-api` | Shared identifiers, manifests, contributions, page elements, canvas wire formats, permissions and service messages | Plain data and validation; no hub, process, OS handle or GUI toolkit |
| `peersus-plugin` | Runs plugins for the application: the hub that routes calls and events, process supervision, control/data framing and platform-provided launchers | Speaks only the `peersus-api` contract; execution is separate from manifest policy |
| `peersus-plugin-runtime` | WASM interpreter and worker bootstrap with canvas handle and frame transport contracts; separate native helper and C SDK | Runs in the extension's process, not in the application; the light WASM helper does not link Skia |
| `peersus-plugin-canvas` | Dedicated WASM worker backend that adds canvas rendering and picture and audio decoding to the runtime | Heavy work stays in the extension's process, separate from the light interpreter and the window |
| `peersus-render` | Validates `PSD1` drawing commands and rasterizes them with Skia CPU | Linked into the extension's own process (desktop WASM helper, Android isolated WASM worker); neither owner nor window runs it |
| `peersus-plugin-android` | Android extension worker entry | Android lifecycle and Binder integration are platform concerns |
| `peersus-clipboard-platform` | System clipboard owner and change observation | Shared by native extensions and the application's clipboard service; itself not an extension |
| `peersus-diagnostics` | Structured desktop/Android tracing, bounded desktop log retention, development-only desktop incident reports, and starting/stopping opt-in crash capture (`crash_watch`) | Processes configure their own sinks; trusted WASM workers receive the owner's report directory, and the watchdog observes progress without controlling the process. No crash handler runs inside a program |
| `peersus-diag` | Opt-in crash capture helper (Linux): watches the program that started it with `ptrace` and writes a minidump when a signal would end it | Watches only its parent; started and stopped by the owner and each window from the `crash_capture` preference; reports stay in the local diagnostics folder |
| extensions (not in this workspace) | Concrete functionality: clipboard sharing, cloud upload, remote control | Submitted on `submission/<id>-<date>` branches under `extension/<name>/` against the `extensions` base branch. The Store installs reviewed WASM only; manual installs and reviewed local development replacements are separate routes. No extension ships or installs by default. `plugins/` is an ignored local working copy |
| `peersus-store-fetch` | Desktop catalog/archive download helper | Downloads bytes; the application verifies trust and installs |
| `peersus-ui` | Shared Freya `=0.6.0-alpha.3` interface and command adapter | Displays shared lightweight controls and composites finished canvas frames; forwards raw input and exposes accessibility overlays |
| `peersus-ui-android` | Android entry, JNI and platform adapters | Owns Android-specific integration, not domain rules |
| `xtask` | Quality gates, builds, native helpers and catalog tooling | Local build preparation is not publication |

### The crates as Cargo declares them (generated)

What each crate says it is, which other crates of this workspace it builds against (test-only dependencies are left out), and its modules. Lowest first: a crate only builds against crates above it in this table, and the generator refuses a circle. Written by `python3 scripts/gen-docs.py` from the manifests and the source folders; the gate refuses it when it is stale. Do not edit it by hand.

<!-- CRATES-START -->
| Crate | What it is, in its own manifest | Builds against, of this workspace |
| --- | --- | --- |
| [`peersus-api`](../crates/peersus-api) | The Peersus contract shared by plugins and the application: manifests, contributions, elements and messages | none |
| [`peersus-clipboard-platform`](../crates/peersus-clipboard-platform) | Shared isolated system clipboard owner and change observation | none |
| [`peersus-diag`](../crates/peersus-diag) | Opt-in crash capture: watches the program that started it and writes a minidump when it crashes | none |
| [`peersus-store-fetch`](../crates/peersus-store-fetch) | Bounded HTTPS download for the extension store, kept out of the application owner | none |
| [`peersus-core`](../crates/peersus-core) | Toolkit-independent Peersus domain: model, commands, settings and mutual pairing | `peersus-api` |
| [`peersus-diagnostics`](../crates/peersus-diagnostics) | Application-owned structured diagnostics for desktop and Android | `peersus-api` |
| [`peersus-mount`](../crates/peersus-mount) | App-packaged Linux filesystem provider adapter | `peersus-api` |
| [`peersus-render`](../crates/peersus-render) | Bounded CPU rendering for a separately supervised Peersus extension | `peersus-api` |
| [`xtask`](../xtask) | Peersus build and quality gate tooling: checks, builds, catalog packaging | `peersus-api` |
| [`peersus-net`](../crates/peersus-net) | Peersus identity, encrypted transport, mutual pairing, remembered peers and file transfer | `peersus-api`, `peersus-core` |
| [`peersus-plugin`](../crates/peersus-plugin) | Runs Peersus plugins for the application: the hub that routes their calls and each plugin's isolated process | `peersus-api`, `peersus-diagnostics` |
| [`peersus-app`](../crates/peersus-app) | Peersus application owner: runtime, plugin host, command line and local control | `peersus-api`, `peersus-clipboard-platform`, `peersus-core`, `peersus-diagnostics`, `peersus-net`, `peersus-plugin` |
| [`peersus-plugin-runtime`](../crates/peersus-plugin-runtime) | Bounded interpreter and transport for separately supervised plugin modules | `peersus-api`, `peersus-diagnostics`, `peersus-plugin` |
| [`peersus-plugin-canvas`](../crates/peersus-plugin-canvas) | Canvas renderer for dedicated WebAssembly extension workers | `peersus-api`, `peersus-plugin-runtime`, `peersus-render` |
| [`peersus-ui`](../crates/peersus-ui) | Peersus interface: renders the owner's Snapshot and sends it Commands. No business logic. | `peersus-api`, `peersus-app`, `peersus-core`, `peersus-diagnostics`, `peersus-net`, `peersus-plugin` |
| [`peersus-plugin-android`](../crates/peersus-plugin-android) | JNI descriptor adapter for the separately managed Android WASM worker. | `peersus-diagnostics`, `peersus-plugin-canvas`, `peersus-plugin-runtime` |
| [`peersus-ui-android`](../crates/peersus-ui-android) | Peersus on Android: the entry the system calls, and the owner started inside the application. The interface is peersus-ui. | `peersus-api`, `peersus-app`, `peersus-core`, `peersus-diagnostics`, `peersus-net`, `peersus-plugin`, `peersus-ui` |

Modules directly under each crate's `src/`:

- `peersus-api`: `agreement`, `audio`, `canvas`, `chord`, `contributions`, `elements`, `error`, `extension_data`, `filesystem`, `language`, `manifest`, `message`, `name`, `notification`, `package`, `permission`, `pictures`, `platform`
- `peersus-clipboard-platform`: `desktop`, `owner`, `watch`
- `peersus-diag`: `linux`, `report`
- `peersus-store-fetch`: none
- `peersus-core`: `address`, `agreements`, `bindings`, `config`, `layout`, `model`, `nearby`, `pairing`, `peer`, `plugins`, `private_store`, `profile`, `relay`, `secret`
- `peersus-diagnostics`: `android_dev`, `crash_watch`, `incident`, `place`, `trail`
- `peersus-mount`: `linux`
- `peersus-render`: `display`, `picture`, `raster_tests`
- `xtask`: `bench`, `catalog`, `judge`, `languages`, `manifest`, `update`
- `peersus-net`: `admission`, `announce`, `atomic`, `ceremony`, `file_session`, `folder_picked`, `folder_sender`, `grants`, `handshake`, `held`, `history`, `invitation`, `invitations`, `key_file`, `network_host`, `pairing_tasks`, `peers`, `picked`, `picture_owners`, `pictures`, `profile_exchange`, `reconnect`, `relay_policy`, `relay_probe`, `settings`, `streams`, `token_file`, `transfer`, `transfer_tasks`, `transport`, `walk`
- `peersus-plugin`: `data`, `frame`, `hub`, `lease`, `link`, `module`, `pump`, `service`, `supervisor`, `transport`
- `peersus-app`: `aliases`, `app_update`, `archive`, `binary_metadata`, `board`, `catalog`, `cli`, `clipboard_handles`, `crash_capture`, `desktop_capture`, `desktop_clipboard`, `desktop_input`, `desktop_services`, `discovery`, `display_service`, `displays`, `drawing_layers`, `extension_data`, `extension_prompts`, `filesystem`, `identity`, `identity_unlock`, `in_flight`, `inbound_ends`, `input_follow`, `instance`, `ipc`, `kept_pictures`, `languages`, `lifetime`, `local_pipe`, `microphone`, `mounts`, `nearby`, `notifications`, `offer_panel`, `package_languages`, `page_frames`, `page_offers`, `page_views`, `parked`, `pass_through`, `permits`, `platform_calls`, `platform_services`, `plugin_agreements`, `plugin_approval`, `plugin_folder`, `plugin_host`, `plugin_manager`, `plugin_state`, `private_fs`, `private_store`, `receive`, `relay_token`, `running`, `runtime`, `selected_directory`, `service`, `sleep`, `sound_output`, `status_service`, `statuses`, `store`, `store_branch`, `store_runtime`, `store_service`, `store_trust`, `surfaces`, `system_readings`, `transfer_events`, `update_install`, `user_install`
- `peersus-plugin-runtime`: `desktop`, `diagnostic`, `socket`
- `peersus-plugin-canvas`: `sound`, `streams`
- `peersus-ui`: `about`, `accent_picker`, `agreement_flow`, `agreement_overlay`, `appearance`, `avatar`, `avatar_file`, `avatar_view`, `back`, `back_hint`, `binds_page`, `bound_keys`, `canvas_view`, `chords`, `clipboard_files`, `contributed_page`, `demo`, `demo_owner`, `devices_page`, `diagnostics_page`, `field`, `follow`, `font`, `foreground`, `glyph`, `header`, `headless`, `i18n`, `icon`, `intake`, `interface_size`, `language_picker`, `languages_page`, `launch_env`, `layers`, `layout_regression`, `link`, `motion`, `navigation`, `notices`, `offer_window`, `outgoing`, `outside_chords`, `picture_view`, `plugin_controls`, `plugin_manager`, `portal`, `preview`, `private_store`, `probe`, `qr`, `receive_page`, `relay_choice`, `render_budget`, `renderer_bench`, `renderer_settings`, `replay_fixture`, `scanner`, `search_pill`, `segments`, `send_page`, `settings_index`, `settings_navigation`, `settings_page`, `settings_search`, `settings_transfer`, `shelf`, `sidebar`, `sliding_line`, `startup_row`, `support`, `system_theme`, `text`, `text_transfer`, `theme`, `toggle_row`, `tooltip`, `top_sheet`, `transfers_page`, `transitions`, `tutorial`, `view`, `window_chrome`
- `peersus-plugin-android`: `java`
- `peersus-ui-android`: `battery`, `bridge`, `camera_bridge`, `extension_authorization`, `extension_clipboard`, `extension_files`, `extension_services`, `input_clipboard`, `java`, `nearby`, `notifications`, `plugins`, `store`, `text_input`, `tls_init`, `update`
<!-- CRATES-END -->

## Command path

```text
Desktop GUI / CLI / Android UI
             |
             v
  core Command + SettingsPatch
             |
             v
  application Runtime (single owner)
       |             |             |
       v             v             v
  network host   plugin broker   persistence
       |             |
       v             v
 authenticated   supervised extension
 peer transport  + declared services
             |
             v
   snapshot and command reply
```

CLI preference flags become the same typed settings patches as other frontends. `cli::Control` exposes state and command submission; local IPC adapts that interface. The GUI is not a second owner of network or plugin policy.

### Pairing QR camera path

The portal keeps its round finder patterns. `qr::look_in_frame` reads the camera's luminance plane with rxing (ZXing's Rust port): one adaptive binarization, finder patterns found by their 1:1:3:1:1 profile (which a ring has as much as a square), a perspective-corrected grid sampled and decoded. A steep slant defeats rxing's row-wise finder search and its grid-size estimate, so when the first pass reads nothing the same bitmap is searched again transposed, and the grid size and fourth corner are estimated from the pixel pitch measured across each finder before sampling. Only invitation text in the existing Peersus format is passed on (`invitation_to_join`); the owner still validates it and authorizes pairing. A frame also marks what was located (three finder centres and, when found, the alignment pattern) even when error correction cannot read it.

On Android, Camera2 passes the luminance and centre-square colour planes through JNI as one owned frame. The camera callback only copies it into the scan's latest-frame slot and returns; it never decodes. One worker thread per scan decodes the frame in that slot when a look is due (`scanner::LOOK_EVERY`), so at most one decode is in flight, frames that arrive meanwhile replace each other, and the preview shows every frame whatever the decoder is doing. The worker's result (an invitation, or marks for the preview) is published under the same lock as stopping, so a scan that was stopped, or whose last handle was dropped, hands nothing on and the worker ends.

### Built-in transfers

Send stages selected files and, independently, at most one plain-text draft. Android hands `ACTION_SEND` text to the same Send page as clipboard paste; a granted content URI stays on the file-picker path. Pasting is a foreground, explicit action. The draft itself is local, held in the owner's snapshot, and is not a send. A Send action uses the existing paired-device or single-use code/QR admission, queue and recipient approval. An extension may contribute an extra action for the draft, but it only receives text when chosen, through its existing scoped selected-input contract.

For [contextual extension destinations](api/manifests.md#contextual-actions), a single staged file is offered only to actions accepting its content-derived media class. The window's preview uses the same bounded signature probe as the owner, which checks the actual input again before issuing a context. The guest receives the class and MIME type for a file, or a whole-text HTTP(S) link flag for text; the item itself still requires the scoped redemption call and its grant.

The built-in stream carries an explicit `file` or `text` offer kind; there is no filename convention or legacy decoder. Text carries no file name or folder, is limited to 64 KiB of UTF-8, and uses the same size, checksum and end-of-stream checks as a file. Accepted text does not use the downloads directory or native folder picker. The owner retains verified incoming text in the private, bounded Transfers history; closing its receipt card does not remove it. The card and history can copy text or open one HTTP(S) URL only on a press. Text contents are not sent to transfer-event subscribers or included in system notifications.

### What belongs in an extension

An extension can **provide** a versioned service as well as consume one. The host admits and routes calls; it does not implement the provider's feature. A recipient gets a broker-stamped caller and a ticket, owns the work for that ticket, and can return a result or publish an event it declared. Another extension can consume that contract with an explicit import and the required grants. A page is one possible client, not the lifetime of the service.

For example, a guest can carry geographic outlines, calculate the projection and decide how dragging or zooming changes its view. The window draws lightweight common controls from declarative data; a dense map is computed and rendered in the extension's process and sent to the window as a finished canvas frame. Asking the operating system for a device's current position is a different operation and stays behind a host permission. Drawing a map needs neither that permission nor network access.

**Extension drawing isolation.** The extension computes its content and decides how to respond to input; the window draws common declarative elements and composites finished canvas frames. It measures synchronous paint time on the UI thread by host-assigned extension ID. Sustained over-budget paint suspends that extension's drawings, which keep their size and show only their background, with an application-owned notice and **Resume** control. A temporary pause expires after 10 seconds; three pauses within two minutes require manual resume. The window holds bounded accounts only for extensions with available pages; switching tabs does not clear a pause. This limits sustained painting, not a single synchronous renderer call or GPU work outside the paint callback.

Keep domain state and transitions in ordinary code in the guest; translate host deliveries and platform capabilities at its boundary. A guest restart loses its in-memory state. Do not persist sensitive observations merely to survive a restart, treat a saved preference as authorization, or replay an external operation whose outcome is unknown. See the [module ABI](api/module-abi.md) for the transport and its limits.

### Work per broker call

A reply to an extension and a change to application state are separate events. Reading configuration, language, status or a transfer list replies only to the caller. Listing extension statuses projects the registered IDs and supervisor statuses, not a copy of every manifest. A successful change to page placement, action availability or status can require publication; restating the same placement or withholding the same action does not. A restart is a separate effect performed after the reply.

This matters even when no window redraws: the owner compares a *completed* snapshot with the previous snapshot, so suppressing an equal snapshot at the last step does not save its construction, peer admission calculations or chooser updates. Broker queues and per-extension rate limits bound pending work; they do not by themselves bound the cost of doing one accepted operation for many callers.

The broker checks the current grants on every new method call, including calls from an already connected extension. An exact missing grant is a `blocked` result, distinct from a hard denial, a backend error or a crash. The owner sends an empty readiness notice only to subscribers whose own projection changed; another extension's grant is not a signal. Neither a guest reply nor a readiness notice grants authority or manufactures an owner warning. One reply is a reason for the owner to look: when the extension a device's transfer was for answers `receive` with a missing grant, the owner checks its own state and shows its standard missing-permission notice only for a permission that extension declares and the owner itself finds not granted on this device (without the notice the transfer is dropped and nobody learns what to grant); the extension's word alone shows nothing. The same notice is shown for each grant an update that keeps an extension's permissions could not carry over because its declaration changed.

For extension streams, the owner checks the paired device and exact service/version and reads the reasonless outcome in parallel with the payload. Success also requires acknowledgement of the forward transport. A bounded refusal blocks pending and subsequent claims for that destination; a retired ticket keeps capacity for its neutral answer. A recorded refusal is forgotten when the refused route's acceptance changes, when visibility is lost, or on reconnect. One told during a visit (a person's own crossing) is that visit's: the next crossing asks again, and a refusal that arrives for a visit that is already over is not recorded, so a refusal that only meant "not now" never keeps a person from a device until the application restarts (`runtime/refusals.rs`). Files and pairing do not use this protocol.

Input capture also has a paired visit stream whose forward half stays open across data rotation. The controlled owner ties its replay gate to that authenticated stream and current grants, not to receipt scheduling or the next guest send. Closing the witness, losing the connection or withdrawing the grant releases only that generation's held input. Both inject and release are fenced; Android also invalidates queued Java work before retiring a controller, but cannot recall an already submitted system gesture. Standalone platform calls are scoped by their guard; only newly granted existing event guards can require a rebind.

## The owner, its windows, and recovery (desktop)

The owner (`peersus owner`) holds the network, the saved state and the extensions. Invoking `peersus` without a subcommand opens the adjacent `peersus-ui` instead. The window draws the owner's state, sends commands over the local control channel, and starts `peersus owner` if none is running. On a Linux user installation the `bin/peersus` symlink resolves to the directory shared by the real CLI, window and helpers. Every window keeps a lease on the owner for as long as it lives (`peersus-app/src/lifetime.rs`), and an owner started for a window ends when its last window goes unless the person asked for the background.

How an owner ended decides what its windows do, and the owner says which: as it ends because it was told to (`peersus stop`, a signal, its last window going) it writes one byte on every lease (`ipc::TOLD`).

| The owner | The window |
| --- | --- |
| was told to stop | closes with it |
| restarts for an update | waits for the new one and takes the new window's place |
| ended in any other way | starts it again by replacing itself with a new window, at most three times in five minutes |
| keeps ending, or could not be started again | says so, offers Restart, and rejoins an owner that appears |
| could not start (the identity is not to be had, preferences, another reason) | shows what the owner said; never retried without a person, since a retry asks the system for the keyring again |

A window that dies and an owner that no longer answers are not automatically recovered. If an owner dies without a window, the next window can start it; a Linux service owner is supervised as described below. An extension that fails has its own bounded restart budget independent of the owner and other extensions.

### Starting without opening a window on Linux

“Run in the background” controls what happens when the last window closes. “Start when you sign in” controls a separate systemd **user** unit. Enabling it requests future activation, not a second owner immediately. Disabling it prevents future starts without stopping a running transfer. Settings reads the manager's actual state when the row opens and after a change; it keeps no second copy of the switch.

The unit explicitly runs `peersus owner --service`. Ordinarily the user manager starts at login. If the administrator already enabled lingering, it may start at boot; this is not a guarantee of connectivity before login. The service waits for Secret Service to become available and unlocked and for the existing owner to release its lock. It does not enable lingering, request root, export an identity, or restart a healthy owner when a window appears. A service reported as active may still be waiting rather than connected.

### Native desktop session startup

On macOS 13 or later the signed-in window registers the bundle's optional Aqua LaunchAgent using `SMAppService`. The OS may require approval in Login Items. Its `BundleProgram` is the same owner the window uses; the agent refuses root and disallows Keychain prompts. Registration, permission to launch, a running process and a connected device are four distinct states. Unregistering a running macOS agent can terminate it.

On Windows, `peersus --install-session-template` registers a native `SERVICE_USER_OWN_PROCESS` template from the machine installation under Program Files. This is an administrator operation, does not replace existing services and opts in no accounts. Windows creates a distinct instance at sign-in using `peersus owner --service`. An instance starts an owner only when the current account opted in; it uses that account's data directory and Credential Manager. An SCM stop requests ordinary owner shutdown rather than stopping a different window's owner. A console invocation of service mode cannot impersonate a service. Neither native session service creates a replacement identity.

Neither path provides access to the login screen. A macOS LaunchDaemon is a distinct system registration that requires a notarized bundle and administrator approval; the development bundle is ad hoc. A Windows machine service runs outside the interactive desktop. Running the extension host under either system identity is not a supported substitute for a session owner.

## Android window lifecycle

`MainActivity` handles orientation and screen-size configuration changes without deliberately restarting the activity. Winit forwards native-window creation and destruction as resume and suspend; Freya releases the graphics driver on suspend and creates a new native surface on resume while keeping the component tree. The Android Vulkan driver checks the live native window size before drawing and rebuilds its swapchain when that size changes. It uses the reported Vulkan extent limits, but does not use Vulkan's cached current extent as the source of the window size. Android still composes the display rotation; the UI does not rotate or stretch its own canvas to compensate.

## Extensions and backend independence

A host assigns each extension ID. The manifest declares capabilities, versioned service imports/exports, actions and typed settings. User-facing labels are presentation, not identifiers or authorization. Core behavior must not select a concrete plugin implementation by its display name.

`ModuleFactory` supplies execution launchers at the platform boundary. The desktop implementation resolves trusted helpers beside the application executable, never from a downloaded package or `PATH`. Packages cannot choose their own interpreter executable. Android supplies its own managed service lifecycle instead of assuming desktop subprocess behavior.

Manifest platform compatibility is a declaration, not an OS permission grant or evidence of runtime support. A new backend must implement the actual launch, transport and filesystem contracts and pass behavioral checks; changing a platform list is insufficient.

Android Play accepts WASM only. The community Android flavor also supplies a native-library service, but neither flavor runs standalone `process` packages. On desktop, native-library execution needs the platform's helper; the stock build supplies it on Unix, not Windows.

Native extensions run with the desktop user's or Android application's privileges. A separate process provides crash isolation, **not an adversarial security sandbox**. WASM has interpreter limits, but host services and permission checks remain security-relevant.

### Extension-rendered canvases

The extension computes and renders its own scene. A WASM extension submits a bounded display list to `canvas_present`, which rasterizes it with Skia CPU inside its own helper or Android isolated worker. Native libraries and standalone executables render with their own engine. All three send finished `PSF1` frames; the desktop owner never receives those frames or rasterizes them.

```text
WASM extension + its process: PSD1 list → Skia CPU → PSF1 RGBA
native library or executable: its own renderer → PSF1 RGBA
desktop owner: authenticate the claim → authorize a one-use connection to the mounted window
desktop extension → private local socket → window: validate → one image draw + accessibility overlays
Android extension → in-process owner slot: validate → window shares the latest raster allocation
window input → page events → extension
```

One desktop window at a time holds a canvas lease. Another window waits without getting pixels until the first unmounts. The lease is also revoked when the declaration disappears or the extension stops. Desktop windows enforce frame and byte limits before reading pixels; Android's in-process owner enforces the same limits and shares the raster with the compositor. Both paths reuse at most two CPU buffers per mounted canvas and apply backpressure before reading another raster when both are held. No pixels travel inside snapshots.

The window updates one texture per canvas while its size and graphics context remain unchanged. A window without GPU rendering draws the same raster directly. The main window limits Skia's budgeted GPU resource cache to 64 MiB on Android and desktop; this is not a limit on driver memory or resources in use. Leaving a canvas drops its texture and purges unlocked resources on the window's render pass. Opt-in pan and zoom preview transforms only the last bitmap and its overlays, then retires the steps acknowledged by the new frame. The [canvas contract](api/service-messages.md#extension-rendered-canvases) specifies the wire fields and budgets.

Desktop canvas routing uses the same-user trust boundary of local control IPC. A random, one-use token binds the direct connection to the admitted extension and mounted view. It is not isolation from native code already running with that user's rights.

Declarative `drawing` nodes remain for small graphics such as icons, gauges and sparklines. `peersus.drawings` remains a caller-scoped, bounded cache for reusing strokes. These drawings never use gesture preview; dense and continuously redrawn scenes belong in an extension-rendered canvas.

## Input carried across screen edges

On Linux the owner takes this computer's pointer and keyboard at the edges of the layout (`desktop_capture.rs`, the desktop's InputCapture portal) and forwards them to the device placed there through whichever extension declares an input transport (`input_follow.rs`, which drives the capture by the layout's geometry in `pass_through.rs`; neither of those two needs it); no host code names that extension.

The shared plane can also attach one relative desktop to a side of this computer. Its drawing uses one scale for all its monitors, but entry and return use the fraction of the whole edge and replay still uses real coordinates. Free placements use their original unscaled topology. The [arrangement contract](api/service-messages.md#arranging-desktops) defines what the editor saves and draws.

The rules that keep a person from being locked out are the host's, not the extension's:

- The pointer comes back when it is pushed back, when the visited device goes offline or sleeps, or when forwarded input is refused, fails, or runs out of time. Genuine transport failures keep an edge closed for ten seconds; queued input is discarded, never replayed late.
- A remote refusal or withdrawal of a grant needed by the visit is not a transport error. The owner ends the visit and releases the capture, discards queued samples, and sends the carrier one empty stopped end so it can discard its gesture. The receiving owner releases that peer's held input. Grant restoration does not restart the visit; only a deliberate fresh crossing can begin another.
- A desktop visit survives rest: its idle data copy closes but its paired visit stream stays open. Motion resumes on the same visit. Only a real departure or failure closes the witness. A refused or interrupted visit is reported by the owner; a reasonless remote refusal does not reveal the other device's grants.
- **Both Control keys held together give the pointer back at once.** The capture session does this itself, with no word from the visited device, its extension or the network.
- On the receiving computer, whatever a controller that has sent nothing for thirty seconds still holds (a button, a key) is let go (`desktop_input.rs`, `HELD_LIMIT`, the same time a silent connection is given).
- A carrier can bind a Linux-only global number to edge pressure or explicitly turn the extra push off. With a positive threshold, the Linux owner measures relative motion at the local barrier before forwarding anything. It also measures motion beyond the visited screen's return edge before releasing the grab; the receiving adapter only replays positions. Pulling back, sliding sideways or resting cancels the current measurement, using capture timestamps so a queued sample cannot prolong a push after a pause. A key, button or wheel during the outbound measurement also gives the pointer back. At zero the first eligible activation or return overshoot crosses without extra pressure.
- A scroll is passed on in whole notches: the capture sums what the desktop says during one frame, a wheel's 120ths or a smooth scroll's distance, and keeps what is short of a notch for the next frame of the same scroll.
- The sender coalesces continuous absolute positions into 8 ms frames (`input_follow::FRAME`). With one replay call per frame, one visit costs about `1,000 / 8 = 125` calls/s, leaving about `600 − 125 = 475` calls/s for other work in the same extension. Discrete input is sent immediately and can add calls, as can stream setup and release. The broker allows 600 calls/s sustained with 300 calls of burst credit. At a sustained unpaced 1,000 replay calls/s, the extra 400 calls/s can exhaust that credit in about `300 / 400 = 0.75` s. Coalescing never crosses a press, key, wheel or visit end.
- A device with a pointer of its own (a pen on the receiving desktop) has no wheel there: its notch goes to the shared mouse, which turns what is under the desktop's own pointer. That pointer is brought under the device's pointer before each notch (`desktop_input.rs`, `Pen::under`).
- The desktop decides when the pointer is stopped. Where something else on the desktop keeps a pointer barrier of its own on the same edge (a shell extension that switches workspaces at the screen edges does), the desktop may stop the pointer at that one and reach the capture's only at the first motion away from the edge. The portal accepts a capture barrier only on a screen edge, so this cannot be worked around here.

## API expansion (TODO)

**Telemetry is never part of the application.** The application has no usage analytics or advertising. This is not a promise of no automatic traffic: peer and relay signalling, opted-in nearby announcements and update, catalog and language checks have their own roles. Measuring how the application is used, to improve it, would be a job for an *extension*, with only the data and permissions the person grants. Nothing of that extension exists. This item is to make sure the application, which knows no extension by name, already offers what such an extension would need, and nothing more. A first reading of what is missing or unproven:

- **Data classes, one permission each.** An extension that wants to observe the application asks for named, narrow read capabilities (for example transfer counts and sizes, extension health, errors without file names or device names, application and platform version), each described in words for the person who grants it. The services that exist today (`peersus.platform`, `peersus.transfers`, `peersus.status`, `peersus.plugins`) say what is already readable; the gaps are to be listed against that. A person can grant some and refuse others, and the application must work whichever they choose. This is the property that makes the design unlike a general consent switch: the choice is per kind of datum, never all or nothing.
- **Where the device is** is its own class, `location.read`, granted outright to one extension: the application asks the system once per call (the desktop's location portal on Linux, which follows the person's own location setting, the location manager on Android, nothing elsewhere) and keeps nothing. The system may look the position up with an online service of its own; the application sends nothing for it, and what the extension does with the position (sending it to a paired device) needs that device's own permission.
- **Never by default, never by name.** Names of devices, file names and paths, addresses, keys and the contents of anything are never offered as a class a telemetry extension can ask for; the application has no "everything" permission to reach them with.
- **What leaves is what was shown.** An extension that sends data out needs a network permission of its own (today an extension reaches the network only through host services that are guarded); the open question is whether the person is shown the exact payload, or a fixed schema of it, before it is sent, and can see a history of what was sent. The agreement every extension must carry (see "Trust and installation") already requires it to say what it does and how things change; a telemetry extension would also have to say where the data goes and how long it is kept.
- **Revocation and deletion.** Taking a permission away stops that data at once; removing the extension removes its record of acceptance, so installing it again asks again.
- **Verify store declarations against each distribution.** Before introducing a telemetry extension, check which data practices Google Play's Data safety form and Apple's privacy label would need to describe, including how the extension is distributed and enabled. That policy interpretation has not been reviewed or approved.
- **To check before building one:** which events the owner can already publish to an extension without a name in them; whether per-class grants exist for the events in `peersus.transfers` and `peersus.status`; the network egress path an extension has today and what stops it sending more than it was granted; and how a person sees, exports and deletes what an extension holds.

## Transfers and relay configuration

The authenticated QUIC transport establishes peer identity. Pairing and transfer consent are separate decisions. The receive path validates portable names and sizes, uses private staging and verifies the digest before publishing without overwriting an existing destination. Reconnecting is not file-transfer resume.

A files code and a paired device are two ways to send the same selection, and only one is used. While a code nobody has scanned is shown, choosing a device asks the owner to take the code back (`withdraw-files-invitation`, by the code's generation); the owner refuses if the code was scanned or is no longer the newest, and then the code stays. Once taken back, the code admits nobody and the files it held are staged again for the hold-to-send circle. A selection too large to be held twice (more than the 64 files the window may keep open at once) cannot be staged again and the code stays.

Accepting an offer takes the window to Receive and scrolls to the list of what is being received: the rule (`view::accepted_between`) compares two consecutive snapshots and fires only for a file that waited and now moves or has arrived, so a refusal, a timeout or history loaded at start moves nothing. An offer is also announced while no window is in front, at the edge of the screen the person chose (`settings.notice_place`): how each platform does it, and where it does not, is in [local control](api/local-control.md#an-offer-announced-outside-the-window). The owner decides when; the surface that draws it only reads state and submits the ordinary accept and cancel commands.

How a transfer that did not complete is recorded tells who ended it. An offer nobody accepted (refused, cancelled by either person, or run out) is `cancelled`. A file that was moving and that the other device let go of is `failed` with "the other device stopped the transfer"; only a connection that itself broke is a network failure. None of this is a message of its own: a device that lets go of a transfer ends its streams, and the other reads that while the connection stands.

Completed pairings have no expiry: restarting, sleeping or losing a route does not revoke them. Invitation and consent deadlines apply only while establishing a pairing. On desktop, an absent credential lookup is not first use when the saved peer store contains pairings; startup refuses to generate a replacement identity, leaving the credential and pairing records untouched. Invalid pairing state also cannot authorize identity creation. This safeguard prevents replacement after lookup failure; it does not recover an already-mismatched identity.

With the Linux and Android [devices-nearby experiment](nearby-send.md) enabled (off by default), Bluetooth Low Energy announces a rotating tag and, while the corresponding page is in front, an offer to pair (Peers) or receive files (Receive). Peers lists unpaired devices offering to pair. With files listed and no destination hand-picked, Send queues them to the sole reachable paired device held near with Receive open. There is a separate offer path for a sole eligible unpaired device brought near with Receive open; neither path bypasses the receiver's consent. No Bluetooth connection or Bluetooth pairing takes place. The rules are in `peersus-core::nearby`; `peersus-app::nearby` joins them to the BlueZ and Android adapters. A pairing begun from the list uses the nearby invitation gate and the ordinary pairing ceremony; an unpaired file offer uses the separate `Purpose::NearbyFiles` gate and pairs nobody. A nearby invitation can be heard by every radio in range, and signal strength is not proof of identity.

On Linux, an already-paired desktop profile resolves Secret Service access before loading its identity. Locked identity items and collections are unlocked through the provider's native prompt; the application never asks for or handles the keyring password. Collections must be checked because some providers hide locked entries from search. Cancelling, refusing or timing out leaves credentials and pairings unchanged and is reported as an identity startup failure, not peer presence. A provider that fails to show its prompt is reported as exactly that, distinct from a keyring that cannot be reached: the application cannot make it show one, and the collection has to be unlocked by the desktop's own means. More than one record matching the identity is refused, never chosen between. First use does not run this paired-profile recovery. The prompt is bounded to 60 seconds, and the desktop startup wait allows it to finish.

Direct IP paths always take priority. New installations enable the project relay and public n0 pool in Automatic mode: the transport measures relay latency and selects a live candidate, using hysteresis to avoid oscillating over small differences. The shared desktop/Android Network editor can disable, re-enable and reorder candidates without losing their saved addresses or positions. Priority and Sequential instead configure one enabled fallback tier at a time and advance after its failure deadline or immediately on authentication refusal; Priority also retries the preferred tier while application traffic is idle, whereas Sequential retains a working fallback. Advanced options retain the direct-path, failover and preferred-tier retry deadlines and separate custom-relay credential controls. Existing relay-only settings migrate without silently enabling additional services.

Relay signalling may already participate in NAT traversal before a direct path is established. After the handshake, application streams wait a bounded opportunity for a selected direct path; if that opportunity expires, end-to-end encrypted application traffic may use the relay. Relays are therefore **not connection-establishment-only**: they cannot read file contents, but can observe connection metadata. Turning relays off does not prevent direct connections between networks that permit them. The application does not send telemetry.

`RelayPolicy` and its timing bounds live in `peersus-core/src/relay.rs`; the owner-supervised coordinator lives in `peersus-net/src/relay_policy.rs`. The policy orders this device's home-relay services, not a firewall allowlist for the peer's discovered relay addresses. A custom relay token is not a field in serialized settings or snapshots and is not accepted as a CLI flag. Desktop storage uses the credential store; Android uses a private token file. It is attached only to the custom target, never to the project relay or public pool. See [local settings control](api/local-control.md#relay-policy-settings) for the serialized contract.

### Filesystem boundaries

The [filesystem contracts](api/service-messages.md#filesystem-providers) are extension-agnostic. The owner admits a separate bidirectional lane over an existing paired QUIC connection and attaches only an authenticated worker from the same broker instance. A lane is not an ordinary extension copy and never uses an input visit. The WASM programs, not the application owner, implement the catalog, remote operation envelopes and volume selection.

On Linux the publisher's owner pins the user-selected directory. It stores one per-folder ceiling, initially Off, and raises it only after native approval of the original folder label. Offer, bind and operation admission intersect that ceiling with the current grants for the inbound lane's authenticated device. The owner updates bound workers from its own grant decisions; no guest field can set the device, ceiling or live permission. A bounded worker resolves relative names with `openat2`, uses verified directory-relative operations and checks the live root and lease before returning results. Write bodies and file reads have separate, bounded binary frames. Ordinary local writers and remote writers use the same underlying files; no offline writeback or distributed lock is implied.

Narrowing rejects new operations outside the reduced mode and marks only existing, affected file handles as draining. Each withdrawn read or write direction has its own 30-second idle timer, renewed only by moving bytes in that direction. Releasing a handle or pressing Stop now ends its exception. No descriptor operation or filesystem call runs with the policy locked. Losing all access retires the directory binding, with only an EACCES responder left for the attachment so Linux never uses an exposed local folder. The same worker sends status and complete result frames in order; permission changes cannot interrupt binary payloads. An actual connection loss, shutdown or package retirement still fences the lanes immediately.

The mounter's app-packaged `peersus-mount` process talks to the owner over inherited private socket pairs. It negotiates READDIRPLUS and short metadata TTLs; file data uses direct I/O. A new slot stays unpublished until attachment succeeds and the pre-attach backing descriptor has been made inaccessible. The owner then atomically exchanges the verified empty folder, the same remembered mount's previous link, or, when the person chooses that folder again, a link the application left there with nothing attached behind it. A dead helper or connection fails I/O and detaches the kernel mount without exposing a writable local directory. An owner or extension restart ends a mount that was not remembered, and its chosen folder is given back as an empty folder: at once when its extension goes away, and otherwise at the next owner start, which detaches what was still attached, gives back the chosen folder of every mount nothing can resume (every unremembered one, and a remembered one whose record is gone) and removes their empty slots. The owner notes privately where each slot is shown for this. A folder is given back only when its slot is the application's own empty folder with nothing attached (it is removed with `rmdir` first) and the chosen place is still the application's own link to exactly that slot; anything the person put there since stays, and a slot something still holds attached keeps its link until a later start. Only mounts of the application's own kind inside its private slot folder are ever detached, so another program's FUSE mount is never touched.

Remembered decisions live in a private host record in the installed extension's data namespace, separate from guest objects. A share is reopened only if its device and inode still match; it resumes at the stored level, including Off. A remembered mount uses only the same stable paired identity and volume with an accepted location and no increase beyond local consent. An attached read-only kernel mount stays read-only even when a new bind can write; the guest shows when remounting can offer the higher mode. The guest sees only its opaque identifiers, current device aliases and display data. Removing the extension retires its consent namespace.

## Trust and installation

Manual, development and Store installation share the package installer. Store installation additionally checks the maintainer signature, catalog rollback floor, archive digest and size, and agreement between catalog, manifest and embedded program metadata. A trusted signature attests approval of bytes, not harmlessness of code. A new or ordinary replacement install starts without grants. A strictly newer Store update over a sound Store predecessor and an explicit reviewed development replacement over a sound registered predecessor share one grant comparison: keep only unchanged current declarations. A different or refused predecessor carries no consent, and a matching ID alone never suffices.

**Licence and notice.** Every extension carries an agreement in its manifest (`agreements`, contract in `peersus-api::agreement`): at least one licence page and one notice page, each saying what it is and what changes for the person, in plain words, with plain content blocks and `https` links. A package without one is refused at staging, at confirmation and by the installer itself, so no install path (window, store, command line) skips it. The application, never the extension, draws the one standard overlay: the panel's size, `Cancel` at the far left, `Accept TOS` at the right of the last page, and the order of the pages are fixed in `peersus-ui::agreement_flow`, and nothing in an agreement can size, place, press or hide them. Installing is one button: it opens the overlay, and the package installs when the agreement is accepted; the owner installs only if the digest it is given is the agreement of the very package it holds. The acceptance is per user (`agreements.json` in the person's data directory), outlives updates that change no word of the agreement, is asked again when any word changes, and goes when the extension is removed. An extension learns one thing of it: `extension.tos.accepted`, a boolean (`peersus.extension`, method `tos`). A package from outside the store has one step more, before its pages: the application's own warning, which must be scrolled to its end and then held, and which the owner requires (`risk_acknowledged`) before it installs such a package.

This tree compiles the maintainer's development verification key for versioned extension approvals. A build without a key reports the Store as not set up and refuses Store operations. The trust key for a final release is a separate maintainer decision. Desktop downloads use a dedicated helper; Android uses platform HTTPS in a private, non-exported `:store` service and shares the catalog verifier and installer. The Android service has the same UID as the application: process separation is not an adversarial sandbox. Local tests do not establish hosted Store deployment or complete phone UX verification.

## Reading and validating changes

Start from `crates/peersus-core/src/model.rs` for commands and snapshots, `crates/peersus-app/src/runtime.rs` for execution, and `crates/peersus-api/src/manifest.rs` for extension declarations. Follow the platform adapter only after understanding the common policy path.

Use `./check.sh` for the shared local/CI gate (`cargo xtask gate`), `./build.sh` for product build preparation (`cargo xtask build` on desktop, `cargo xtask android` for Android), and `./dev.sh` for development builds. See [Development](development.md#explicit-repository-publication) for the separate source snapshot and signed binary prerelease routes. Build and check commands do not prove visual correctness, device lifecycle behavior or publication; see the dated [readiness evidence](release-readiness.md) for those distinctions.
