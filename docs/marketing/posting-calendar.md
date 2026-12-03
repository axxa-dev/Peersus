# Six-week posting calendar

Week 1 starts only after the [development prerelease gate](launch-day.md#1-development-prerelease--available-now) passes, not on a fixed date. Use one outward post per week at most, plus replies. The drafts point to `v0.1.0-dev.49` where an exact download is needed; replace it only with a newer application tag that has passed the same gate. Never point to `/releases/latest`. Recheck rules before posting and use drafts only where permitted; for venues that prohibit generated material, write your own post from scratch or skip. The [asset IDs](assets-checklist.md) describe what to show, not existing recordings.

| Week | Action | Asset and decision gate |
| --- | --- | --- |
| 1 — Introduce | Mastodon profile and one introduction. Save the baseline before posting. | **A1** receiver screenshot. Link the download guide only after checking that it leads to the current app build in a real browser. Otherwise use the exact GitHub tag. |
| 2 — Try Android | One r/fossdroid development post, or r/droidappshowcase if that is the eligible option. Not both. | **A2** Linux and Android handoff image; link the community APK release page, not a raw APK. Text-only is fine if a capture isn't ready or allowed. |
| 3 — Explain the route | One Mastodon post about the relay trade-off. Bluesky version is a replacement, not a cross-post requirement. | **A3** Network settings, with no addresses. This copy explains the design, not an observed cross-network benchmark. |
| 4 — Help the next tester | Post or pin the short first-transfer guide on Mastodon. If the captioned demo is ready and the owner chooses YouTube, publish the demo there **instead**. | **A4** real-device walkthrough with captions and text alternative. If there is no video, use the Mastodon draft with **A1** or text only. |
| 5 — Make it findable | One AlternativeTo suggestion if no listing exists and the form accepts the current preview; otherwise take a week off posting. | **A0** official mark and **A1** app image if the form requests them. Use the neutral description; no provisional announcement. |
| 6 — Close the loop | Review the [metrics](plan.md#metrics-free-signals-only). On Mastodon, ask the most useful remaining onboarding question, or send no post if you cannot reply. | **A2** optional, otherwise plain text. If actual findings are worth sharing, write your own short update with a link to the public change; do not make up results. |

## Week 1 — Mastodon introduction

> I’m building Peersus, an open-source file-transfer app for Linux and Android. Pair two devices, pick a file, and choose whether to accept it on the receiver. It remembers the devices you pair, so you don’t have to pair again for each send.
>
> It’s a development prerelease, not a supported release. If you have both devices, try a small, non-sensitive file and tell me where setup got confusing.
>
> https://peersus.axxa.dev/install.html
>
> #Linux #Android #FOSS

## Week 2 — one Android community

**r/fossdroid title:** `Peersus development prerelease: send a file between Linux and Android (Apache-2.0)`  
**Flair:** `Development` if it is still the appropriate flair in the current rules.

> I maintain Peersus and am looking for feedback from people who move files between a Linux computer and an Android phone. Pair the devices in the app, select a small test file, then review and accept the offer on the receiver. The app remembers the pairing, and there’s no Peersus account to create.
>
> This is a development prerelease, not a supported release or a Google Play listing. GitHub has separate arm64 and x86-64 community APKs. Use the release verification notes and keep the original file.
>
> Source (Apache-2.0): https://github.com/axxa-dev/Peersus  
> APKs and Linux packages: https://github.com/axxa-dev/Peersus/releases/tag/v0.1.0-dev.49
>
> If you try it, which step needed clearer instructions: choosing the APK, confirming the pairing, or finding the file after accepting it? Please leave out pairing codes and device names.

**Alternative r/droidappshowcase title:** `Peersus for Android: testing the first file transfer from Linux`  
**Flair:** choose the current developer/showcase flair if available; check links first.

> I’m the developer of Peersus. On Android, the app shows an incoming file offer before it saves anything from the sender. I’m looking for feedback on that step: on your first transfer from Linux, was it clear how to accept, decline and find the received file?
>
> This is an Apache-2.0 development prerelease. It’s a community APK on GitHub, not on Google Play. Use a non-sensitive sample and tell me your Android version, the build and the step you got stuck on. No private device or file details, please.
>
> https://github.com/axxa-dev/Peersus/releases/tag/v0.1.0-dev.49

## Week 3 — direct first, not direct only

**Mastodon:**

> One thing I want Peersus to be clear about: “direct first” doesn’t mean “no relay contact.” A relay can help establish a connection, and if no direct route is available it can carry the already encrypted transfer. It can see connection metadata, not read the file payload by design. You can turn relays off; whether two devices can then connect depends on their networks.
>
> https://peersus.axxa.dev/privacy.html

**Bluesky alternative:**

> Peersus tries a direct path first. A relay can help connect devices and carry encrypted files if there’s no direct route. It can see connection metadata, not read the payload by design. Relays can be turned off; reachability then depends on your networks. https://peersus.axxa.dev/privacy.html

## Week 4 — a first-transfer guide

**Mastodon:**

> First Peersus transfer: open the app on Linux and Android, pair the devices, pick a small test file, and accept the offer on the receiver. Check the saved file before deleting the original. This is a development prerelease; use something non-sensitive.
>
> Downloads and steps: https://peersus.axxa.dev/install.html

**YouTube alternative, only after the actual demo exists:**

**Title:** `Peersus: first file transfer from Linux to Android`  
**Description:**

> A real first transfer with a Peersus development prerelease: open both apps, pair the devices, pick a sample file on Linux, accept it on Android, and check the saved file. This is not a supported release or a speed test. Use a small, non-sensitive file and keep the original.
>
> Text walkthrough: see “First transfer” at https://peersus.axxa.dev/install.html  
> Source and feedback: https://github.com/axxa-dev/Peersus

Add the actual build tag and network conditions to the description before publishing; do not show the pairing invitation or its QR.

## Week 5 — AlternativeTo listing

**Name:** `Peersus` · **Platforms:** Linux, Android · **License:** Apache-2.0 · **Website:** `https://peersus.axxa.dev` · **Download:** `https://peersus.axxa.dev/install.html`.

> Peersus sends files between devices you pair and remember. The person receiving the file chooses whether to accept it. Transfers are end-to-end encrypted and try a direct path first; configurable relays can help when a direct route is unavailable. No Peersus account is required. Linux and Android development prereleases are available.

## Week 6 — feedback, not a vanity milestone

**Mastodon:**

> If you tried Peersus on Linux and Android, where did the first run slow you down: selecting the right download, pairing, or knowing what to accept? I’d like to make the first-transfer instructions clearer. A build tag and the step you were on are enough; don’t post pairing codes or real file names.
>
> https://github.com/axxa-dev/Peersus/issues

**Do not pull milestones forward to fill the calendar.** The Play internal opt-in link goes only to invited testers once their access is verified. Flathub or stable announcements wait for the corresponding [checklist](launch-day.md). No paste-ready drafts for HN, r/rust, or Flathub submissions: the owner must author those directly when eligible.
