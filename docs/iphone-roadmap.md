# iPhone roadmap

Status on 2026-12-07: **planned, not started.** This is a plan with entry conditions, not a schedule. No iOS code exists, nothing here was built or run, and nothing can be built or tested from the Linux workstation.

Two things hold the start:

1. **The toolkit.** Freya has no iOS code path (checked in the 0.6.0-alpha.3 sources; the alpha.4 release notes list no iOS change). The owner reports that upstream is working on iOS support; that was not verified here.
2. **Resources.** An iOS build needs a Mac with Xcode and the iOS SDK, and a physical iPhone to test on. The project has neither available for this today.

Until both change, the work is this document.

## What already fits

- **The platform boundary exists.** The interface asks a platform for capabilities (safe area, file picker, camera, folder sink, notifications, clipboard, settings) and never names a platform: `crates/peersus-ui/src/link/platform.rs`. Android is the second column of that boundary (`crates/peersus-ui-android`); iOS would be a third.
- **One process works.** On Android the owner already runs inside the application process (`crates/peersus-ui-android/src/lib.rs`). iOS forbids child processes, so it needs the same shape.
- **The extension interpreter needs no JIT.** `wasmi` is a pure interpreter (`crates/peersus-plugin-runtime/Cargo.toml`), so it runs under iOS's ban on executable memory.
- **Skia knows iOS.** The vendored bindings carry rust-skia's iOS build support (`vendor/freya-skia-bindings/build_support/platform/ios.rs`) and a Metal layer wrapper. Never exercised in this repository.
- **winit has an iOS backend** (`winit-uikit`, same 0.31 beta line as the vendored winit).
- **iroh lists iOS as supported.**

## What has to be written

| Gap | Where | Note |
|---|---|---|
| No iOS renderer | `vendor/freya-winit/src/drivers/` | Drivers are gated to Linux, Windows, Android and macOS. The Metal driver accepts only an AppKit window. The software driver is always compiled, and softbuffer's CoreGraphics backend accepts a UIKit view, so software rendering is the shortest first path; Metal on UIKit comes after. |
| Toolkit dependencies without an iOS backend | Freya's own tree | `rfd` (file dialogs) is required on every non-Android target and has no iOS backend; `arboard` (clipboard) has none either. Needs platform gating inside Freya. |
| Text input | winit-uikit | It implements `UIKeyInput` only: Latin typing works, but there is no composition (dead keys, autocorrect preedit, CJK) and the caret position is ignored. Options: accept that limit, contribute `UITextInput` to winit, or drive a hidden native text field from the platform crate. This is the largest schedule risk. |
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

**M0. One Freya screen in the iOS simulator, software-rendered.**
Entry: a Mac with Xcode and the Rust iOS targets; Freya either supports iOS upstream or accepts local gating patches.
Work: make Freya compile for the simulator target (gate `rfd`, clipboard, and whatever else breaks), open a UIKit window, draw one static screen through the software driver.
Result: the answer to the biggest unknown, whether the toolkit compiles and draws on iOS at all.

**M1. The same screen on a real iPhone.**
Entry: M0, a physical iPhone, an Apple ID.
Work: app shell (bundle id, launch screen, permission texts), a Rust `main` that launches Freya, development signing, install on the device. Safe-area insets through the new platform crate. Metal driver branch for UIKit.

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

- Whether Freya compiles for iOS today with only gating changes. No build was attempted.
- Whether the vendored Skia fork builds for iOS; the support code is present and untested here.
- Whether the existing macOS test machine has Xcode, the iOS SDK and room for a Skia source build. It has no Metal, so it could only do the simulator stage.
- Software-rendering frame rate on a phone.
- Whether iroh needs iOS-specific handling around suspension beyond what it documents.
- What upstream Freya's iOS work will cover and when; this roadmap should be re-read against it before M0 starts.

## Before M0 starts

Re-check, in this order: Freya's iOS state at that date; the winit-uikit text-input state; iroh#3038; Apple's sideloading and EU distribution rules, which change often. Then update this file.
