# Privileged providers on Android

Some things Android keeps from an ordinary app and opens to the shell: turning Peersus's own accessibility service back on after Android drops it, installing an update without a question, reading `/proc/stat`, following the clipboard in the background. Peersus asks a **privileged provider** that the person already runs and already allowed. Both distributions, Play and community, carry the same providers and the same remote control service; they differ only where Google Play's written policy names the mechanism: an update comes through Play's own updater there (so the provider's update without a question is community only), and native-library (`.so`) extensions are community only.

## Order

Peersus uses one provider at a time, always in this order:

1. **Athena** (recommended). Our own: its privileged service and its API (`ro.athena.api`, Apache-2.0) are maintained with Peersus.
2. **Shizuku**, only when Athena's service is not there. Stellar is reached the same way, through its Shizuku compatibility.

An unavailable service permits fallback. A provider that is present but incompatible, untrusted or running as root blocks the operation. Missing permission is not absence: Settings requests it from the selected provider only. A refusal does not turn off remote control or clipboard preferences; they cannot use privileged access until permission is granted.

**Reconnection without a window.** While the Android process is alive and remote control or background clipboard access is enabled, the community adapter watches the native Athena Binder for death. If the installed server is stopped, one background task retries after 1, 2, 4, … seconds, up to 60 seconds between attempts. A successful connection cancels the retry, checks the current grant and lets active features rebind. A missing grant never opens a prompt during recovery. Shizuku delivers its own Binder availability callbacks. An Android force-stop of Peersus itself still requires the app to be started again.

**Stellar's own API is not linked (decision, 2026-12-14).** Stellar already answers the Shizuku API, and Stellar-API 1.0.3 states MPL-2.0 and Apache-2.0 in its [README](https://github.com/roro2239/Stellar-API/blob/1.0.3/README.md) but GPLv3 in its published Maven POMs. The community APK carries no Stellar client, provider declaration or licence text.

Settings shows one Binder section with a single Request permission button. The first provider present is marked “in use” only while allowed. Timed grants show minutes left. Other states are Waiting for an answer, Not allowed, Not running, Update needed, Runs as root and Connection failed. Connection failed means that the service could not be verified, not that it is absent; the app does not skip it.

Where it lives: `android/app/src/main/java/dev/peersus/app/Privileged.java` (the order), `InputRecoveryCommands.java` (the accessibility commands, the same for every provider: only Peersus's own service, consent checked again before every write, every command bounded in time and size). The Athena API is vendored unchanged in `android/app/src/main/{aidl,java}/ro/athena/api`; its licence is in `android/app/src/main/assets/`.

Before any of this, the person agrees in the application to what the accessibility service does (`InputConsent.java`, the words in `remote_input_consent_*`): the remote input switch asks no provider, and automatic recovery does not run, until they have. See row B1 of `store-policy-google-play.md`.

## What uses which order today

| Feature | Order | State |
| --- | --- | --- |
| Remote control: put the accessibility service back | Athena → Shizuku | Seen on NX (2026-12-12): asked through `ro.athena.api`, allowed in Athena, then after `am force-stop` the service came back by itself through Athena (`run`) |
| Application update without a question (`app-update.md`) | Athena → Shizuku (`exec` of the same `pm install` script) | Built and installed; not yet tested on a phone |
| Processor readings (`/proc/stat`) | Athena → Shizuku | Built and installed; not yet tested on a phone |
| Clipboard in the background | Athena (user service) → Shizuku (Stellar through its Shizuku compatibility) | Seen on NX (2026-12-12): "On, through Athena", `ClipboardUserService` started through `ro.athena.api`; an Athena server older than the library is told to update and restart, not passed over |

The APK declares `ro.athena.api.NATIVE_ONLY`: Athena then hands Peersus no Shizuku Binder of its own; real Shizuku, and Stellar through its Shizuku compatibility, ignore it and stay the fallback. A provider that is there but cannot be used (another app answering as Athena, an invalid version, root instead of the shell) is said, never passed over; only Athena not installed or its service not running moves to the next one.

## Athena stays a separate app (decision, 2026-12-12)

Athena's privileged server is not built into Peersus, although that would spare the person a second install. Athena has a wider purpose than Peersus and serves other apps; keeping its shell-rights process and its Wireless debugging pairing out of Peersus keeps Peersus an ordinary app that asks, and leaves one app deciding who may do what. A "direct binder" (Athena's server inside Peersus) may come later as one more entry at the head of `Privileged`'s order; the features would not change.

Still to do for the tie between the two: pin Athena's release signing certificate (`Athena.connect(context, sha256)`), so another app installed as `ro.athena` is refused. Until then `connect` checks the package name only. The debug certificate is not a pin.

## Why Athena first

Athena is more than a Shizuku replacement. It is a protocol between two Ed25519 identities over iroh QUIC (`athena/control/1`, `athena/adb/1`; see the Athena project's `docs/protocol.md`), the same transport family Peersus uses, plus a privileged service on the phone. It aims to do for a paired phone what ADB and SSH do: a shell, files, forwarded ports, without a cable, a USB setting or a per-network pairing code. It is not complete yet.

The intended shape for a user: one app on the phone (Athena's privileged service, started once over Wireless debugging) and Peersus on the computer, with an **Athena extension** in Peersus instead of a separate Athena desktop program. Pairing, identity, presence and the encrypted connection are Peersus's; the extension opens the Athena session through them and draws its own pages (terminal, files, ADB tunnel), as every extension does. Nothing about Athena becomes a special case in the Peersus host: what the extension needs that the extension API lacks is added as a generic capability.
