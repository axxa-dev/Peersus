# Peersus discovery strategy

**Recommendation:** find Linux and Android users who already move files between the same two devices. Show one real handoff and ask where it breaks. GitHub is the source of truth; begin with Mastodon and one community post at a time. Use one **AXXA.DEV** publisher account per selected network for Peersus and future tools. Open with `Peersus: …` and link to the project's own repo, site or store page.

## Current offer

Public source, Apache-2.0, active development. The planned outreach build is [`v0.1.0-dev.51`](https://github.com/axxa-dev/Peersus/releases/tag/v0.1.0-dev.51), a **development prerelease, not a supported release**. On **2026-12-03** its tag page and [asset list](https://github.com/axxa-dev/Peersus/releases/expanded_assets/v0.1.0-dev.51) returned 404. Publication, final files and the transfer rehearsal are not verified. Wait for the exact tag to go live and rehearse the advertised Linux and Android formats before using it in a post. GitHub's `/releases/latest` can point at an extension release instead.

Linux and Android have development device evidence ([documentation index](../README.md), [dated readiness records](../release-readiness.md)). A Windows x86-64 portable build is coming with the next release; Windows and macOS are not runtime-verified for users and are not part of this outreach. Google Play internal testing has a draft, not a live track. The GitHub Flatpak bundle is not a Flathub listing. Do not promise listing or release dates.

**One-line pitch:** Peersus is an open-source app for sending files between Linux and Android devices you pair and remember. The receiver chooses what to accept. Available as a development prerelease.

## Audiences and message order

| Audience | Show first | Ask for |
| --- | --- | --- |
| Linux users with an Android phone | Pick a file, review it on the phone, show it saved; then show the remembered device. | Where did the first install or transfer get stuck? |
| Open-source Android users willing to sideload | Point to the community APK and verification notes; disclose the development status. | Which APK and Android version did you try, and what was the first unexpected step? |
| People sending between different networks | Explain direct-first connections and relay metadata; show one cross-network run only after observing it. | Was the route available in your setup? Report only a coarse network description. |
| Rust contributors and extension authors | Lead with one concrete design trade-off: shared transfer policy across frontends, or declared capabilities and explicit grants. | Which boundary or failure case should the tests cover? |

## Claims to use and claims to leave out

| Pillar | Say this | Do not say this |
| --- | --- | --- |
| Deliberate trust | Pairing is separate from permission to receive a file. Peersus remembers paired devices; the receiver can accept or decline an incoming offer. [Pairing contract](../../AGENTS.md#contractul-de-asociere), [transfer design](../architecture.md#transfers-and-relay-configuration). | A file send silently pairs the receiver, or a remembered device can write without consent. Do not show a live invitation. |
| Direct first, not direct only | Core transfers are end-to-end encrypted. A configured relay can help establish a connection and carry encrypted traffic when the direct path is unavailable. It can observe connection metadata, not read the file payload by design. Relays can be turned off; reachability depends on both networks. [Transfer design](../architecture.md#transfers-and-relay-configuration). | Servers are never contacted, it always works offline or across any network, or relays see nothing. No independent audit or comparative security claim. |
| No product account | The core app requires no product account and has no usage analytics or advertising. Pairing information and transfer history are kept locally; normal network requests still occur. [Privacy notes](https://peersus.axxa.dev/privacy.html), [architecture](../architecture.md#api-expansion-todo). | Nothing is stored or transmitted, including metadata; privacy promises for third-party services or optional extensions. |
| Extensions are optional | WebAssembly extensions use an interpreter with limits and declared capabilities. Store installs verify signed maintainer approval; installation and capability grants are separate decisions. [Store contract](../extension-store.md), [isolation scope](../../AGENTS.md#hard-rule--pluginurile-sunt-programe-peersus-le-găzduiește). | A signature proves code harmless, the desktop helper is an OS sandbox, or an extension is bundled or installable based on a screenshot, source file or store key alone. Do not promote automatic background clipboard, remote control or live cloud upload as part of the transfer app. |
| Honest preview | Linux and Android development downloads. Use a small, non-sensitive sample and keep the original. Link to evidence for the exact build and format when claiming a run. | Stable, universal compatibility, guaranteed delivery, interrupted-transfer resume without its limits (opt-in, both devices, files of 8 MB or more, the sending application kept running), continuous folder sync, browser/no-install receiving, or that it is faster, safer or the first to do this. Keep experimental nearby discovery out of the pitch. |

The alternatives are good at different jobs. Do not call Peersus “LocalSend but over the internet” as a claim of novelty: AlterSend already documents remembered pairing, Internet transfer and browser receiving. Use the [comparison by job](competitors-matrix.md) for private planning and the [research notes](competitors.md) to check a comparison before using it. Never promote in another project's issue tracker.

## Discovery and feedback loop

1. Point people to the verified [download guide](https://peersus.axxa.dev/install.html) for the first transfer, the exact rehearsed [application prerelease](https://github.com/axxa-dev/Peersus/releases/tag/v0.1.0-dev.51) for the binaries, and the [public repository](https://github.com/axxa-dev/Peersus) for source and feedback. Keep `a@axxa.dev` as the public project contact, not a new inbox for every platform.
2. Start with the AXXA.DEV Mastodon profile and one eligible Android community after the [prerelease gate](launch-day.md#1-development-prerelease-exact-tag-gate) passes. Prefer replies over another announcement. Use GitHub Issues for reproducible bugs; answer ordinary questions where they were asked and turn recurring ones into documentation when useful. No new chat server or newsletter.
3. Ask for the version/tag, OS version or Linux packaging format, exact step, and what the person expected versus saw. No real file names, IP addresses, device identities, pairing details or raw diagnostics. Use the repository's [security policy](../../SECURITY.md) for suspected vulnerabilities instead of a public issue.
4. [Six-week calendar](posting-calendar.md): separate practical topics rather than repeating the announcement. [Channel decisions](channels.md) own external rules; [asset checklist](assets-checklist.md) owns captures. This plan does not authorize public actions.

## Metrics: free signals only

Capture a baseline before the first post, then one snapshot per week at the same UTC cut-off. Keep a private plain-text log: date, public post URL, build tag, counters, distinct actionable reports, and one next action. No tracking parameters or new analytics.

| Signal | Collect | Use and limits |
| --- | --- | --- |
| GitHub stars | Total and change since last snapshot. | Interest, not installations or repeat use. |
| GitHub traffic | With repository push access, record views, unique visitors and useful referrers from **Insights → Traffic**. Capture weekly because the view covers the last 14 days. [GitHub guide, read 2026-12-03](https://docs.github.com/en/repositories/viewing-activity-and-data-for-your-repository/viewing-traffic-to-a-repository). | Use comparable non-overlapping date windows when visible; don't add daily uniques or attribute a spike to a post just because the dates match. If unavailable, record N/A. |
| Release asset downloads | Record `download_count` per asset and tag, excluding signatures, checksums and auto-generated source archives. Subtract the previous value for each unchanged asset; start a new row for a new build/asset. [GitHub release asset API, read 2026-12-03](https://docs.github.com/en/rest/releases/assets#list-release-assets). | Compare Linux formats and Android ABIs separately. Counts include repeats and automatic fetches; not people or confirmed installs. |
| Actionable feedback | Count distinct blockers and first-transfer confirmations reported voluntarily. Group by install, pairing, receiving and connectivity; deduplicate reports of the same failure. | Main success signal: a finding that changes an instruction or yields a reproducible issue. No reported failures does not mean zero failures. |
| Site and Play | Site: N/A; the [published privacy notes](https://peersus.axxa.dev/privacy.html) say the site has no tracking/analytics code. Play: once a track is active, record aggregate tester or installation figures actually exposed for that track; later track relevant acquisition and install statistics separately. [Play statistics, read 2026-12-03](https://support.google.com/googleplay/android-developer/answer/139628). | Do not infer cross-channel conversion, transfers or retention; no joining identities or adding instrumentation. |

At week six, fix the most common reproducible problem first. Keep a channel that produced useful feedback the owner could answer. If none did, improve the install and demo before trying more networks; do not treat lower reach as a reason to increase posting.
