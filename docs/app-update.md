# Application updates

How Peersus replaces itself with a newer build, what it trusts while doing so, and what has and has not been observed running. Extensions are updated by the [extension store](extension-store.md); this page is about the application only.

## What exists

| Part | Where | Role |
|---|---|---|
| Decision and verification | `crates/peersus-app/src/app_update.rs` | Signature, channel, rollback floor, release names, artifact choice. Never fetches, installs or restarts. |
| Scheduling | `crates/peersus-app/src/runtime/packages.rs` (`automatic_update`); six-hour interval in `runtime.rs` | Inspects the installation once, then handles restart, install (including repair) or check, one step at a time. It does not automatically retry the same offered build. |
| Desktop installer | `crates/peersus-app/src/update_install.rs` | Replaces the folder of programs the owner runs from. |
| Android installer | `crates/peersus-ui-android/src/update.rs` and each distribution's `AppUpdate.java` | Hands one package to Android, or says the store keeps the installation current. |
| Publisher tools | `cargo xtask update-keygen`, `cargo xtask update-sign` | Make the key; name and sign the files of one release. Nothing is uploaded by them. |

## Trust

- Each channel (`dev`, `pre`, `stable`) has its own Ed25519 key, separate from the extension store's key. The signed bytes begin with `peersus-sums-v1`, so an extension catalog signature cannot sign an application release.
- Every installation the app updates itself has **Stable** and **Pre-release** in Settings → Device → Updates. Stable follows only `stable`. Pre-release follows the highest build number among `dev`, `pre` and `stable`: until the first stable release the development releases are the prereleases. A development build (`development-channel`) starts on Pre-release, a `default-prerelease-channel` build too, any other build on Stable. The extension catalog choice is independent.
- The signed names must match the release, and the list is verified only with the key for its named channel, never by trying another key.
- The setting is saved. Without a saved choice, the build's release channel sets the default: `default-prerelease-channel` defaults to Pre-release; public builds without it default to Stable, including `./build.sh`.
- Updates must have a higher build number than the running one and cannot decrease its version. Switching from Pre-release to Stable does not roll back; a newer Stable release must be available. The newest signed list verified is kept in `update-floor` and applies across channels. A candidate below that floor or a different signed list reusing its build number cannot be installed.
- Tags, the release listing and the download location are not trusted: they only say where to look. Every artifact is checked against the SHA-256 the signed list gives before any installer sees it; the size the listing gives only bounds the download.
- Release notes are not signed and are not shown by the application.

## A release

One GitHub release per build, under `v<version>-<channel>.<build>` (for example `v0.1.0-dev.42`), created by CI. The application lists the repository's `v` tags and checks the followed channels in descending build-number order. A tag without a published release does not hide a lower published release; the search is bounded. An inconsistent listing or invalid signature is a failure, not a reason to try an older release. The release holds:

- Every artifact is named `peersus-<version>-<channel>.<build>-<platform>-<architecture><suffix>`. The suffix distinguishes a program archive (`.tar.gz`), a self-contained `.AppImage`, a normal `.apk`, or a debuggable `-debug.apk`. Portable archives and images may use `any`; APK updates require the device's exact ABI and the chosen variant. A universal APK is not a substitute.
- `SHA256SUMS`, in the form `sha256sum` reads: one `<hex>  <file>` line per artifact, and one `<hex>  <archive name without .tar.gz>/<program>` line per program in an archive. These names are the only place the version, channel and build are written; every artifact must name the same ones.
- `SHA256SUMS.sig`: the 64-byte signature over the context line and the list.

The four community Android assets use the same release identifier (`<release>` = `<version>-<channel>.<build>`):

| Android ABI | Normal (default) | Debuggable (testers) |
|---|---|---|
| `arm64-v8a` | `peersus-<release>-android-aarch64.apk` | `peersus-<release>-android-aarch64-debug.apk` |
| `x86_64` | `peersus-<release>-android-x86_64.apk` | `peersus-<release>-android-x86_64-debug.apk` |

The first installation (`site/install.sh`) checks the same list with `openssl` and `sha256sum` before anything of the application runs; the website stages the newest development release's list beside itself for it and for the download page.

The build number is `PEERSUS_BUILD_NUMBER` at compile time (0 when unset); a release's build number is at least 1. It distinguishes two builds of one project version without changing that version; on Android a release's `versionCode` is that same number, so Android itself also refuses an older build. A local development package has build number 0 and a `versionCode` of at least what the phone already holds (`PEERSUS_ANDROID_VERSION_CODE`, 1 when nothing is installed).

This example shows the signing format for already built artifacts; it does not build a self-updatable package or publish a release. Use artifacts built for the matching version, channel and compile-time build number, and the signer trusted by that channel. Android packages also need the intended Android signing certificate.

```sh
# With APP_UPDATE_SIGNING_KEY supplied securely for the selected channel:
cargo xtask update-sign --channel dev --version 0.1.0 --build 2 --out release/ \
    --artifact linux:x86_64:programs.tar.gz \
    --artifact android:aarch64:app-community-arm64-v8a-release.apk \
    --artifact android:aarch64:app-community-arm64-v8a-debug.apk \
    --artifact android:x86_64:app-community-x86_64-release.apk \
    --artifact android:x86_64:app-community-x86_64-debug.apk
```

`release/` then holds the renamed artifacts, `SHA256SUMS` and `SHA256SUMS.sig`.

### The development release workflow

A release takes two manual workflows on `main`: one builds and signs, the other publishes what was built. [Which one to run and how to repeat a failed part](development.md#explicit-repository-publication) is described with repository publication.

The [release build](../.github/workflows/release.yml) is manually dispatched, not run on push, tag or schedule. Choose `dev`, `pre` or `stable` and a build number greater than every matching tag across all channels, including tags without a published release. Android's `versionCode` is this same number. The jobs pass `PEERSUS_UPDATE_CHANNEL` and `PEERSUS_BUILD_NUMBER` to the desktop (`dev-deploy`) and community Android (`android-release-apks`) builds. With `dev` they enable `development-channel`; with `pre` they enable `default-prerelease-channel`; with `stable` they enable neither. The extension catalog stays public. Separate jobs package the stripped Linux programs with the AppImage, both APK variants for each ABI, the Google Play bundle, the Windows archive from [windows.yml](../.github/workflows/windows.yml), the Flatpak bundle and the macOS zips; each can be left out. One checksum list is signed with the selected channel's key, only when Linux, Android and Windows were all built: a device whose platform the list lacks could not update. A standalone Windows dispatch builds only the archive and does not sign or publish an application release.

The [release deployment](../.github/workflows/release-deploy.yml) takes the files of that build run. Its GitHub job, in the `application-release-publication` environment, checks that the publication credential belongs to the expected account, creates a draft for the commit that was built and checks its author before publishing. `stable` publishes as a normal release and is marked latest; `dev` and `pre` publish as prereleases and are not marked latest. See [repository publication](development.md#explicit-repository-publication) for the distinction from source snapshots and unsigned artifact preparation.

The release build uses these signing secrets:

- `APP_UPDATE_SIGNING_KEY`: the `dev` update signing seed (base64 of 32 bytes).
- `APP_UPDATE_SIGNING_KEY_PRE`: the separate `pre` update signing seed.
- `APP_UPDATE_SIGNING_KEY_STABLE`: the separate `stable` update signing seed.
- `ANDROID_SIGNING_KEYSTORE`, `ANDROID_APP_SIGNING_KEYSTORE`, `ANDROID_APP_SIGNING_PASSWORD`: the earlier fixed key and its successor, the app signing key. Gradle emits an unsigned community release APK and a debug-signed community tester APK per ABI. `cargo xtask android-release-apks` signs **both** with `apksigner` using the app key and the same rotation proof (`android/signing/lineage.bin`, APK Signature Scheme v3, rotation from API 28). Before staging, CI checks each APK's signer against the pinned fingerprint, compares its lineage to the proof, and verifies its package, build number, single ABI and debuggable flag. It removes the keystores afterward. A locally generated, unrelated debug signer is not part of this lineage. Play signs its own deliveries; GitHub/Play replacement is not claimed until that signer is confirmed on a Play-delivered APK.

The signing step requires precisely the selected channel's secret. A missing key fails signing rather than falling back to another channel. Local development tasks still default to `dev`, with or without `--private-store`.

The transport carries one artifact in one piece, at most 128 MiB, within the store helper's existing deadline (60 s on desktop, 75 s on Android). In the 2026-11-11 trial the two-ABI Android package was 96 MiB; by 2026-11-26 it had exceeded 128 MiB. `android-release-apks` always requests ABI splits; a device downloads one APK, not both variants or both architectures. Local `./dev.sh android` and `./dev.sh deploy` still use the debuggable development APK. The workflow strips copies of the desktop programs it archives.

## Putting damaged programs back

An installation that came from a release keeps that release's `SHA256SUMS` and `SHA256SUMS.sig` beside its programs (`lib/peersus/` on Linux). They are written by the first installation (`site/install.sh` hands them to `peersus install`, which checks every program against them first) and by every in-app update (which also refuses an archive that holds anything other than exactly the programs the list signs, each with its signed digest). A development deploy writes no list and removes one an earlier installation left, so local programs are never "repaired" back to a release.

The first installer checks the list of the release that shipped its executable, using that channel's key and comparing every program with its signed digest.

At startup the owner checks the installed programs in a background task, using a signed list from a followed channel. Damaged programs can be put back from the exact running build when its channel is followed and the rollback floor permits it. This does not need a restart. If a newer release is found instead, it is offered as an ordinary update. No list, or a list the updater cannot verify, means there is nothing to inspect.

What this does not cover: a missing or damaged owner cannot start to repair anything, and a missing window stops `peersus` from opening it (the message says to start `peersus owner` once, or to install again). Unit tests cover the decisions, installer and inspection; they do not establish repair against a hosted release.

## What the person controls

Where Peersus manages updates, changing **Update channel** withdraws the previous offer and starts a fresh check. The same applies to the Android APK choice below. A check or download still in flight cannot apply an offer from the previous choice. An installer that has already started is not interrupted.

On **community Android only**, **Settings → Device → Updates → Install debuggable builds** is off by default. Off selects the normal APK for the device's ABI; on selects `-debug.apk` from the same signed release. A missing tester APK is an explicit error, never a reason to install the normal one. This preference is local to the device and independent of the update channel and automatic installation. Changing it does not reinstall the running version or allow a downgrade: it governs the next eligible update. Both variants use `ro.peersus`, the same signer lineage and the same release build number, so switching in either direction uses Android's normal in-place replacement, without uninstalling or clearing data. This cross-variant update has not yet been exercised on a phone.

Unsupported development builds whose updater only understands the older filenames will reject a list containing `-debug.apk`. Install the matching, newer signed APK manually for that first update; there is no second list or compatibility fallback.

Two switches in Device → Updates, both off by default, also available as flags before the desktop `owner` subcommand: `--update-automatically[=false]` and `--restart-after-update[=false]`:

- **Update automatically**: a verified update is downloaded and put in place without asking. Off: the section says a version is available and waits for "Update now".
- **Restart after an update**: the application starts again by itself once an update is in place, never while a transfer or a pairing is under way. Off: "Restart now" is offered instead.

Each extension keeps its own automatic-update switch in the store. A strictly newer signed Store update over a sound Store installation keeps only unchanged current grants. An explicit reviewed first-party development replacement can preserve grants under the same comparison over a sound owner-registered predecessor; an ordinary manual replacement still resets them. See [manual download versus Store identity](extension-store.md#manual-download-versus-store-identity).

Commands, with the application running: `peersus update`, `update-check`, `update-install`, `update-restart`.

## Per platform

| Installation | What happens | State |
|---|---|---|
| Linux, a writable folder of programs | The archive must be plain files and include the owner. Each file is written beside the one it replaces and moved over it once all are on disk. Running programs keep running; the owner then re-executes itself and the window follows it. | Observed on 2026-11-11 from a published release in the earlier format (one signed JSON document per channel), on a development instance: build 1 found build 2, downloaded and verified it (installed after 7 s), all five programs on disk were the published ones; with "Restart after an update" turned on the owner was back after 6 s and both the owner and the window were running the new programs, extensions restarted, paired devices online. Unit and integration coverage of the current format does not establish a hosted rollout. |
| Linux, Flatpak or AppImage, or a folder the user cannot write | Says who keeps the installation current. No channel choice or switches; no in-app check. | Updater capability checked by tests. |
| Windows | "The application cannot replace itself on this system yet". No in-app update check or channel choice; the archive is updated by hand. | Not implemented. |
| macOS | The Unix program-folder code can describe a writable macOS target, but the workflow supplies no macOS update artifact and the installer has no bundle-aware replacement. | Self-replacement unverified. |
| Android, community distribution | The verified package is streamed to `pm install -r --user <user> --pkg <this application> -S <size>` by a shell-mode privileged provider, in order Athena, Shizuku ([privileged-providers.md](privileged-providers.md)); Athena runs the same script through `exec`, Shizuku through its worker: Android asks nothing, and still refuses another package name, another signer or an older `versionCode`. Replacing the package ends the application; with "Restart after an update" on, the same shell command opens it again. Without a running provider, or before the provider allowed Peersus, nothing is installed and the section says which. | Observed on 2026-11-11 on one phone (Android 16, Stellar in shell mode, already allowed) with both switches on: build 1 downloaded build 2 (96 MiB in 8 s), the package was replaced (`versionCode` 2 to 3) and the window was open again on build 2 about 11 s after the switches were turned on. The refusals (no provider, not allowed, another signer) were not provoked from the application; that a package of another name is refused was seen with the same command run by hand. Downloads on Android take turns with the store's (one worker, one download at a time), so a check made while the store refreshes waits for it: about 8 s at start. |
| Android, Play distribution | No Peersus channel selector. **Google Play testing program** opens Play's opt-in page for the installed package. The Updates section shows the build code and progress reported by Play. Play's flexible consent dialog is still offered once per available version on resume; **Update** can request it again. When Play has downloaded the update, **Restart to finish** hands installation and restart to Play; reopening the app does not force the restart. | Shared UI tested with a store fixture; live behavior requires a Play listing. |

On a Linux user installation, the updater resolves the caller's executable to `lib/peersus` and replaces programs there, leaving the `bin/peersus` symlink in place. Restart uses the explicit `owner` subcommand, with `--service` for a login-service owner.

This describes updates between builds using the current launch contract. Move development desktops from an older launch layout with `./dev.sh deploy`, not an in-app update; the old owner would restart using its old arguments.

Independently of these switches, Android brings the background service back after any update when the person turned background running on (`BootStart`).

## Not done

- Windows in-app replacement and macOS bundle-aware replacement.
- AppImage replacement of `$APPIMAGE`.
- Artifacts above the transport bound, resumable or streamed downloads.
- Some reasons for a failed update are still shown in English only.
- The Updates section shows a repair of the running build as an ordinary available version while it runs.

## Considered for later: a release for only some platforms

Not implemented and not scheduled (noted 2026-12-05). Today every release is built for every platform, even when a change concerns one of them. The idea is to keep what exists, one project version and one build number for all platforms, and let a release hold artifacts for only the platforms chosen when the workflow is dispatched; a device then follows the newest release that has an artifact for it. Separate version or build numbers per platform are not wanted: the build number is what the signed list, the rollback floor and Android's `versionCode` share, and one number says at once whether two devices run the same source.

What it would need, none of which is done:

- The application now inspects only the newest release of the followed channels. When that release has no artifact for the installation it reports "A newer version was published, but not for this kind of installation" and stops, after the rollback floor has already admitted that release (`app_update.rs`). It would have to take the newest release that carries an artifact for its target, and the floor would have to keep refusing an older or re-signed list without refusing a lower build that is still newer than the running one.
- `site/install.sh` and the download page use the newest development release's list; they would need the newest release per platform.
- The release workflow would need a choice of platforms and jobs that run only for the chosen ones, and a rule that refuses a partial release when anything shared between devices changed since the last full one (the device protocol, the extension contract, `peersus-api`, `peersus-core`, `peersus-net`, `peersus-plugin`): otherwise a new phone would talk to an old desktop. `main` is one replaced root commit, so that comparison has to be made between trees (the previous release's source commit, or the `backup/main-<commit>` snapshot), not with a path filter on a push.
- Play and a future App Store listing accept gaps in the build number; a build that has no package for them is simply never uploaded there.