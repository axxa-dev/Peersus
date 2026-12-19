# iPhone roadmap

Status: **planned, not started.** There is no Peersus iOS entry point or verified iOS build. This is a plan with entry conditions, not a schedule.

Two things hold the start:

1. **The window host.** The shared Rust UI composes Xen scenes. The engine's host (`src/host.rs` in the `xen-ui` package) has an Android activity path and a Winit path for non-Android targets. Neither constitutes a verified UIKit integration. Starting, suspending and restoring an iOS window and editing text are open work.
2. **Resources.** An iOS build needs a Mac with Xcode and the iOS SDK, and a physical iPhone to test on. The project has neither available for this today.

Until both change, the work is this document.

## What already fits

- **The platform boundary exists.** The interface asks a platform for capabilities (safe area, file picker, camera, folder sink, notifications, clipboard, settings) and never names a platform: `crates/peersus-ui/src/link/platform.rs`. Android is the second column of that boundary (`crates/peersus-ui-android`); iOS would be a third.
- **One process works.** On Android the owner already runs inside the application process (`crates/peersus-ui-android/src/lib.rs`). iOS forbids child processes, so it needs the same shape.
- **The extension interpreter needs no JIT.** `wasmi` is a pure interpreter (`crates/peersus-plugin-runtime/Cargo.toml`), so it runs under iOS's ban on executable memory.
- **Rendering and input are separate from the owner.** Xen can prepare a scene and rasterise it in software. A simulator experiment must still present those pixels on a UIKit surface. `peersus-render` concerns extension canvases, not the first window.
- **Xen supplies the platform plumbing.** The engine has its own host per window system (Wayland, X11, Win32, AppKit, Android activity) and no UIKit host yet: an iOS window is a new host in the engine, not an adapter here.
- **iroh lists iOS as supported.**

## What has to be written

| Gap | Where | Note |
|---|---|---|
| iOS window and renderer | `src/host.rs` and `src/raster.rs` in the `xen-ui` package | Prove a UIKit lifecycle, input and software presentation on a simulator. The engine's GPU choices are Vulkan and OpenGL ES, not a native Metal backend. Treat accelerated presentation as separate work. |
| Desktop services on non-Android targets | `crates/peersus-ui/Cargo.toml`, the `xen-ui` package's `Cargo.toml` | Audit target gates for desktop dialogs, clipboard and owner startup. Replace desktop actions with iOS platform capabilities. |
| Text input | Xen editor and UIKit adapter | Verify selection, caret placement, marked text and composition with a real iOS keyboard. Xen's Android editor bridge is not a UIKit implementation. |
| Platform adapter | new crate | UIKit implementations of the capability handles: safe-area insets, document picker and share sheet, notifications, clipboard, camera for QR, appearance. |
| Process model | owner, window, extension host | One process hosts all three. |
| Background behaviour | lifecycle | iOS suspends an app about five seconds after it leaves the foreground; there is no foreground-service equivalent. Transfers run only while the app is open (plus a short grace period) and must resume at the protocol level. Receiving while closed is not possible. |
| LAN discovery | `crates/peersus-net` | iroh's mDNS discovery does not work on iOS without Apple's multicast entitlement ([iroh#3038](https://github.com/n0-computer/iroh/issues/3038), still open; see also [iroh#3474](https://github.com/n0-computer/iroh/issues/3474)). Use Bonjour, or accept relay-only discovery at first. The app also needs the local-network permission text. |

## Decisions that belong to the owner

These change the architecture contract in `AGENTS.md`, so they are decided before any code, not during it.

1. **A third crate allowed to use `unsafe`.** UIKit calls are FFI. Today only the two Android platform crates may contain `unsafe`.
2. **Extension isolation on iOS.** iOS has no separate process or isolated service for an extension. The interpreter would run inside the application process, bounded by fuel and memory limits only. That is weaker than the hard isolation rule. Either the rule gets a documented iOS exception, or iOS ships with extensions disabled.
3. **Extension formats.** WASM only. No native library and no standalone executable on iOS.
4. **Distribution account.** See below; a paid Apple Developer membership is needed for anything beyond a seven-day development loop.

## Stages

Each stage has an entry condition. None has a date.

**M0. One software-rendered Xen screen in the iOS simulator.**
Entry: a Mac with Xcode and the Rust iOS targets, plus a review of the current Xen target gates.
Work: build a minimal host, isolate desktop-only dependencies, open a UIKit window and present a static Xen scene.
Result: evidence about actual simulator presentation and input, not just an in-memory raster or a successful link.

**M1. The same screen on a real iPhone.**
Entry: M0, a physical iPhone, an Apple ID.
Work: app shell (bundle id, launch screen, permission texts), a Rust entry that hosts Xen, development signing and installation on the device. Exercise safe-area changes and suspend/resume through the new platform adapter before evaluating GPU presentation.

**M2. A usable interface.**
Entry: M1 and decision 1.
Work: the capability handles for iOS, the mobile layout with safe areas, and text entry (the risk named above).

**M3. Pairing and transfer.**
Entry: M2.
Work: the owner and the iroh endpoint in-process, local-network permission flow, LAN discovery choice, suspension handling with resumable transfers, identity stored in the app container.

**M4. Extensions.**
Entry: M3 and decisions 2 and 3.
Work: a `ModuleFactory` launcher that runs the interpreter in-process, the canvas host in-process, quotas as on the other platforms. Without decision 2, this stage is skipped and iOS ships without extensions.

**M5. Distribution.**
Entry: M3 at least; decision 4.
Work: signing and the chosen route below.

## Distribution

Sideloading is the right first route, not only the easy one: App Store review forbids an app that downloads code changing its features (guideline 2.5.2), which is what the extension store does.

| Route | Cost | Limits |
|---|---|---|
| Free Apple ID with AltStore Classic or SideStore | none | Apps expire after 7 days, at most 3 apps, reduced capabilities. A development loop, not distribution. |
| Paid membership, ad hoc | USD 99 a year | Up to 100 registered devices a year; no review. |
| Paid membership, TestFlight | USD 99 a year | Up to 10,000 external testers; external builds pass a beta review. |
| AltStore PAL (EU alternative marketplace) | paid membership, Apple's commission | Notarized apps, no expiry, no app limit. The owner is in the EU, so this applies. |
| Apple web distribution (EU) | n/a | Eligibility needs two years in good standing with over a million installs, or equivalent corporate proof. Not reachable for a solo developer. |

## Not known yet

- Whether the Xen host and its dependencies compile for the simulator and can present on UIKit. No iOS build was attempted.
- Whether the extension renderer builds for iOS (it is Rust only; not built there yet), if the extension-isolation decision calls for it. It is not a prerequisite for the first Xen scene.
- Whether a suitable Mac with Xcode, an iOS SDK and a simulator is available.
- Software-rendering frame rate on a phone.
- Whether iroh needs iOS-specific handling around suspension beyond what it documents.

## Before M0 starts

Re-check the Xen hosts and whether one exists for UIKit, the desktop-only dependency gates, iroh#3038 and Apple's distribution rules before committing to an implementation.
