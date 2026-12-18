# Store submissions: F-Droid and IzzyOnDroid

Drafts only; each is filed by the owner from his own account. Read 2026-12-04.

## IzzyOnDroid (faster path)

## Blockers found 2026-12-04 (IzzyOnDroid policy read against the dev.53 release APK)

| Requirement ([App Inclusion Policy](https://izzyondroid.org/docs/general/AppInclusionPolicy/)) | Peersus today |
| --- | --- |
| APK signed with a release key, **not `android:debuggable`** | The released community APK is built by the development path and is `application-debuggable`. |
| About **30 MB per app** (rule of thumb, exceptions possible) | The aarch64 APK is about 95 MB. |
| **No code created by generative AI** ("vibe-coded apps will be rejected"; lack of transparency leads to rejection) | Much of the code was written with AI agents. Saying so is required; the policy says such apps will most likely be rejected. |
| Fastlane metadata in the repo (short and full description, icon, screenshots) | Not present. |
| Self-updater opt-in, with words that say it bypasses the repository's checks | Installing is off by default; the words about bypassing the repository are missing. |

Until the first three change, an IzzyOnDroid request is not worth filing.

IzzyOnDroid takes the APK from the GitHub release itself (`releases/` assets, tagged), checks permissions, libraries and VirusTotal, and keeps up to three versions. Request: an issue in the repodata tracker at Codeberg, using its app-inclusion template ([info page](https://apt.izzysoft.de/fdroid/index/info), [inclusion policy](https://izzyondroid.org/docs/general/AppInclusionPolicy/)).

Points the reviewer will ask about (sensitive permissions in `android/app/src/main/AndroidManifest.xml`):

| Permission | Why Peersus needs it |
| --- | --- |
| `SYSTEM_ALERT_WINDOW` | The panel of an incoming offer drawn over other apps, only when the person enables it. |
| `CAMERA` | Scanning a pairing QR code. |
| `RECORD_AUDIO` | Voice messages of the optional Chat extension, asked only when used. |
| `ACCESS_FINE_LOCATION` / `ACCESS_COARSE_LOCATION` | The optional Location extension, foreground only. |
| `BLUETOOTH_SCAN` (`neverForLocation`), `BLUETOOTH_ADVERTISE` | Nearby discovery. |
| `FOREGROUND_SERVICE_CONNECTED_DEVICE` | Keeping a transfer to a paired device going. |

Open question for the owner: the community APK's self-updater. IzzyOnDroid tolerates an in-app updater only if it is opt-in (off by default) and says where updates come from.

Issue draft:

> **App:** Peersus (`ro.peersus`), Apache-2.0
> **Source:** https://github.com/axxa-dev/Peersus
> **APK:** GitHub releases, tags `v0.1.0-dev.N`, asset `peersus-0.1.0-dev.N-android-aarch64.apk` (community flavor)
> **What it does:** sends files between paired Linux, Android and Windows devices, end-to-end encrypted, direct first with an optional relay. No account, no analytics, no ads.
> **Status:** development prerelease, updated often.
> **Sensitive permissions:** see the table above.

## F-Droid (builds from source)

First-time apps go through an RFP issue at https://gitlab.com/fdroid/rfp/-/issues (template filled), or a merge request adding `metadata/ro.peersus.yml` to a fork of fdroiddata that passes `fdroid lint` and `fdroid build` ([CONTRIBUTING](https://gitlab.com/fdroid/fdroiddata/blob/master/CONTRIBUTING.md)). F-Droid rebuilds the app on its servers, so the recipe must build Rust for two Android ABIs, the Xen window and the separate Skia canvas renderer from source and the Gradle app with no prebuilt binaries. Expect the review to take a while; start with the RFP so a packager can judge feasibility.

RFP draft:

> **Name:** Peersus · **Package:** `ro.peersus` · **License:** Apache-2.0
> **Source:** https://github.com/axxa-dev/Peersus · **Issues:** https://github.com/axxa-dev/Peersus/issues
> **Build:** Rust workspace (MSRV 1.96) via `cargo xtask`, Android NDK 27, Xen UI and source-built Skia for extension canvases, Gradle `community` flavor, no Google services.
> **Anti-features to consider:** NonFreeNet? no (relay is self-hostable and optional).
> **Description:** as the IzzyOnDroid draft.
