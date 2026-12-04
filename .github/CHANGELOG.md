# Changelog

Generated sections come from `docs/changes.json`. Edit that source and run `python3 scripts/gen-docs.py`; text outside the markers remains manual. Development entries do not imply a published release, passing CI, deployment or platform runtime verification.

<!-- CHANGES-START -->
## Unreleased

### Added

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
- Prepare signed `dev` or `pre` prereleases through the manually dispatched development release workflow and publish only through its protected job: a Linux program tarball, community Android APKs signed with the fixed development key (one per ABI), an optional AppImage when a runtime digest is supplied, and the signed SHA-256 list.
- Let extension pages nest four levels deeper (`MAX_DEPTH` 16) and send only the style properties that differ from the default, so a conversation with threads and voice messages fits on a desktop page.
- Show Restore on the window's enlarge button while it is maximised, with marks drawn like Heresia's and names for screen readers.
- Route Back by scope: what the application opened closes first, then an extension page that takes Back (`back` page feature, `Event::Back`), then the first screen; on Android leaving takes a second Back with a short notice (Settings → Device, on by default). Escape is Back on a desktop.
- Fold each extension on the Permissions tab to its name and how many of its permissions are allowed; a press opens its switches.
- Let an extension page show this device's own picture (`Node::Avatar` with `this-device`).
- Add a searchable Architecture page to the site with five views and guided flows. CI refreshes the public data independently of site deployments; the page keeps a fallback snapshot.
- Move the desktop window bar between the top and bottom in Settings → Appearance. The choice is saved and menus open toward the page.
- Choose how a desktop window shows its own window buttons in Settings → Appearance → Window buttons, as in Heresia: Always shown in the bar, or Show on approach, where one Window controls button at the end of the bar brings minimise, maximise and close out of the bar (under it, or over it with the bar at the bottom) while the pointer is near it, keeps them while the pointer is on the way to them, puts them away a moment after it leaves, and keeps them out after a press until a press elsewhere. A press right after they come out does nothing, as it was aimed at what was there before.
- Choose the renderer in Settings → Appearance and see which backend the window actually uses. Vulkan is tried first where supported, including on Android. On desktop, compare local frame times, main-thread CPU and resident memory against the current renderer using the same short synthetic scene.
- Download the person's language for this release from the repository's languages branch (the device's language by default), keep it cached, show English for whatever it does not translate, and add a Languages page to Settings that shows how far each language is translated, imports a language file, saves the template and opens the page to share a translation; extensions can ask for the person's language (`peersus.language`).
- Keep an extension's unchanged permissions across a Store update when its sound predecessor also came from the Store, or across a reviewed development replacement with a sound predecessor. An ordinary file replacement starts with nothing allowed.
- Let an extension page follow a two-finger twist (`rotate` page feature, `Event::Rotate`), so a map can turn on a phone.
- Allow extensions to render accessible canvases in their own process: WASM uses Skia CPU in its helper, while native libraries and standalone executables supply their own finished frames. The desktop owner authorizes the handoff and the window receives bounded rasters directly; on Android the owner and window share an in-process frame slot. The window composites the finished frames.
- Attach a paired desktop proportionally to a local edge while keeping its real display sizes. The pointer enters and returns at the corresponding fraction of the edge; free placements still use their original coordinates.
- Copy settings to another device (Settings → Device → Copy settings): choose Export or Import on one selector, whose accent drains out of one option, gathers into a drop and wraps the other; Export offers Copy and Save as…, Import offers Paste and Load file…, sliding out of the selector (rightward on a desktop, downward on a phone). What is read is applied only after asking. Each device keeps its own name, network, folders, pairings and identity; extension values are taken only where the extension is installed and accepts them, key bindings only on a desktop that can bind them.
- Let an extension page offer two to four options side by side on the application's own selector (`segments` page feature, `Node::Segments`), answered with `Event::Select`; the chosen option is wrapped in the accent, which flows to the next option the extension names.
- Fastlane store metadata for Android (descriptions, icon, screenshots) in the repository.

### Fixed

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

### Development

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

### Documentation

- Add architecture, API, development, website, contribution and security documentation.
- Add issue, pull-request and discussion templates with guidance for non-sensitive diagnostics.
- Align website build instructions with the desktop helper and Android distribution-flavor build tasks.
- Check every page of `docs/` against the code: correct the guides and the API pages, mark the dated evaluations and engineering logs as records rather than current instructions, describe source snapshot, artifact preparation and signed prerelease publication separately, and remove two superseded notes.

### Changed

- Update channel, theme, window bar position, window buttons and relay order use the slime selector; the graphics renderer uses it in white.
- The Android version code is now the build number itself, the same number on the release, on Google Play and on the phone.
- Skia and everything its build reads (its dependencies and gn) can be taken from exact pinned commits (packaging/skia-sources.json, scripts/skia-sources.py), so a distribution builds with the network off; gn is built from source.
- The Android certificate verifier library is compiled from its vendored upstream source instead of a prebuilt AAR from a GitHub-hosted Maven repository.
- The desktop application id is now dev.axxa.Peersus (desktop entry, AppStream metadata, icon, window id).
- The Flatpak build installs and runs only WebAssembly extensions; a native or separate-program extension is refused.
- The Flatpak manifest builds with no network: crates vendored, Skia and gn from pinned sources.
<!-- CHANGES-END -->
