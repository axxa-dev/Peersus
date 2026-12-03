# Six-week posting calendar

Week 1 starts only after the [development prerelease gate](launch-day.md#1-development-prerelease-exact-tag-gate) passes. Drafts for downloads point to [`v0.1.0-dev.51`](https://github.com/axxa-dev/Peersus/releases/tag/v0.1.0-dev.51); hold them until the tag is public and the transfer has been rehearsed on those files. Never point to `/releases/latest`. Use one outward post per week at most, plus replies, with one optional reuse of the real demo as a Short and a Reel. Publish as **AXXA.DEV** and lead with `Peersus:`. Recheck rules before posting and use drafts only where permitted. The [asset IDs](assets-checklist.md) describe what to show, not existing recordings.

| Week | Action | Asset and decision gate |
| --- | --- | --- |
| 1 — Introduce | AXXA.DEV Mastodon profile and one introduction. Save the baseline before posting. | **A1** receiver screenshot. Link the download guide only after checking in a real browser that it leads to the rehearsed build. Otherwise use the exact GitHub tag. |
| 2 — Try Android | One r/fossdroid development post, or r/droidappshowcase if that is the eligible option. Not both. | **A2** Linux and Android handoff image; link the community APK release page, not a raw APK. Text-only is fine if a capture isn't ready or allowed. |
| 3 — Explain the route | One Mastodon post about the relay trade-off. Bluesky version is a replacement, not a cross-post requirement. | **A3** Network settings, with no addresses. This copy explains the design, not an observed cross-network benchmark. |
| 4 — Help the next tester | Publish the real demo on AXXA.DEV YouTube Shorts; optionally reuse the same clip on Instagram Reels. If there is no real demo, use the Mastodon guide instead. | **A4** clean, captioned vertical edit, with text alternative; **A1** or text only for Mastodon. |
| 5 — Make it findable | One AlternativeTo suggestion if no listing exists and the form accepts the current preview; otherwise take a week off posting. | **A0** official mark and **A1** app image if the form requests them. Use the neutral description; no provisional announcement. |
| 6 — Close the loop | Review the [metrics](plan.md#metrics-free-signals-only). On Mastodon, ask the most useful remaining onboarding question, or send no post if you cannot reply. | **A2** optional, otherwise plain text. If actual findings are worth sharing, write your own short update with a link to the public change; do not make up results. |

## Week 1 — Mastodon introduction

> Peersus: I’m building an open-source file-transfer app for Linux and Android. Pair two devices, pick a file, and choose whether to accept it on the receiver. It remembers the devices you pair, so you don’t have to pair again for each send.
>
> It’s a development prerelease, not a supported release. If you have both devices, try a small, non-sensitive file and tell me where setup got confusing.
>
> https://github.com/axxa-dev/Peersus/releases/tag/v0.1.0-dev.51
>
> #Linux #Android #FOSS

## Week 2 — one Android community

**r/fossdroid title:** `Peersus: development prerelease for sending files between Linux and Android (Apache-2.0)`  
**Flair:** `Development` if it is still the appropriate flair in the current rules.

> I maintain Peersus and am looking for feedback from people who move files between a Linux computer and an Android phone. Pair the devices in the app, select a small test file, then review and accept the offer on the receiver. The app remembers the pairing, and there’s no Peersus account to create.
>
> This is a development prerelease, not a supported release or a Google Play listing. GitHub has separate arm64 and x86-64 community APKs. Use the release verification notes and keep the original file.
>
> Source (Apache-2.0): https://github.com/axxa-dev/Peersus  
> APKs and Linux packages: https://github.com/axxa-dev/Peersus/releases/tag/v0.1.0-dev.51
>
> If you try it, which step needed clearer instructions: choosing the APK, confirming the pairing, or finding the file after accepting it? Please leave out pairing codes and device names.

**Alternative r/droidappshowcase title:** `Peersus: testing the first Android file transfer from Linux`  
**Flair:** choose the current developer/showcase flair if available; check links first.

> I’m the developer of Peersus. On Android, the app shows an incoming file offer before it saves anything from the sender. I’m looking for feedback on that step: on your first transfer from Linux, was it clear how to accept, decline and find the received file?
>
> This is an Apache-2.0 development prerelease. It’s a community APK on GitHub, not on Google Play. Use a non-sensitive sample and tell me your Android version, the build and the step you got stuck on. No private device or file details, please.
>
> https://github.com/axxa-dev/Peersus/releases/tag/v0.1.0-dev.51

## Week 3 — direct first, not direct only

**Mastodon:**

> Peersus: “direct first” doesn’t mean “no relay contact.” A relay can help establish a connection, and if no direct route is available it can carry the already encrypted transfer. It can see connection metadata, not read the file payload by design. You can turn relays off; whether two devices can then connect depends on their networks.
>
> https://peersus.axxa.dev/privacy.html

**Bluesky alternative:**

> Peersus: the app tries a direct path first. A relay can help connect devices and carry encrypted files if there’s no direct route. It can see connection metadata, not read the payload by design. Relays can be turned off; reachability then depends on your networks. https://peersus.axxa.dev/privacy.html

## Week 4 — a first-transfer guide

**Mastodon:**

> Peersus: open the app on Linux and Android, pair the devices, pick a small test file, and accept the offer on the receiver. Check the saved file before deleting the original. This is a development prerelease; use something non-sensitive.
>
> Download: https://github.com/axxa-dev/Peersus/releases/tag/v0.1.0-dev.51

**YouTube Shorts / Instagram Reels, only after the actual demo exists:**

**Title:** `Peersus: first file transfer from Linux to Android`  
**Description:**

> Peersus: a real first transfer with a development prerelease. Open both apps, pair the devices, pick a sample file on Linux, accept it on Android, and check the saved file. This is not a supported release or a speed test. Use a small, non-sensitive file and keep the original.
>
> Exact build: https://github.com/axxa-dev/Peersus/releases/tag/v0.1.0-dev.51  
> Source and feedback: https://github.com/axxa-dev/Peersus

Identify the actual build tag and network conditions in the description before publishing; do not show the pairing invitation or its QR. On Instagram, direct viewers to the official project link in the profile if the caption link isn't clickable.

## Week 5 — AlternativeTo listing

**App:** `Peersus` · **Platforms:** Linux, Android · **License:** Apache-2.0 · **Descriptions:** below. Use the project site and [rehearsed release](https://github.com/axxa-dev/Peersus/releases/tag/v0.1.0-dev.51) where the form permits.

> Peersus sends files between devices you pair and remember. The person receiving the file chooses whether to accept it. Transfers are end-to-end encrypted and try a direct path first; configurable relays can help when a direct route is unavailable. No Peersus account is required. Linux and Android development prereleases are available.

## Week 6 — feedback, not a vanity milestone

**Mastodon:**

> Peersus: if you tried it on Linux and Android, where did the first run slow you down: selecting the right download, pairing, or knowing what to accept? I’d like to make the first-transfer instructions clearer. A build tag and the step you were on are enough; don’t post pairing codes or real file names.
>
> https://github.com/axxa-dev/Peersus/issues

**Do not pull milestones forward to fill the calendar.** Flathub or stable announcements wait for the corresponding [checklist](launch-day.md). No paste-ready drafts for HN, r/rust, or Flathub submissions: the owner must author those directly when eligible.

## Play closed-test recruitment

The internal track has a draft, not a public listing. For applicable personal accounts created after 2023-11-13, [Google Play's requirement, read 2026-12-03](https://support.google.com/googleplay/android-developer/answer/14151465), is **at least 12 real testers continuously opted in for at least 14 consecutive days** before applying for production access. Leaving and rejoining restarts that tester's count. The internal track doesn't count, and reaching the threshold doesn't guarantee approval; Google asks how testers actually used the app, what feedback they gave and how it was addressed.

1. **Prepare the closed track.** In Play Console, choose **Closed testing → Manage track → Testers**. Use **Email lists** for a small invited cohort (collect the Google-account email privately) or **Google Groups** for a larger cohort (add the group address in Console; share the join link, not the membership list). Configure eligible countries and a feedback email or URL. With the Google Group route, join it first using the same account used in Google Play. In either route, each tester must open the Console-provided opt-in link, opt in and install via Play. A group join or a GitHub install is not a Play opt-in. Confirm the closed release is available and both links work with one eligible tester before recruiting. See the [Play track guide, read 2026-12-03](https://support.google.com/googleplay/android-developer/answer/9845334).
2. **Recruit a few extra people.** Start with people who actually have Linux and Android, then try **one** relevant test-for-test community if needed. Aim for 15–18 volunteers so one dropout doesn't stop the test. Offer to genuinely test an app you can use back, not swap ratings or installs, and do not promise reciprocity you can't honor. Ask testers to stay opted in, install the Play build, pair and transfer a small dummy file, try again during the test, and report build, Android version, exact steps and expected vs. actual result. Invite general install/onboarding feedback even from people who don't have Linux; don't count it as a transfer run.
3. **Keep the evidence private.** Check actual enrolled counts and dates in Console; record feedback and fixes without collecting public Google emails, device identities, pairing codes, QR images, raw logs or real filenames. Do not buy fake testers, make duplicate accounts to fill slots, solicit public reviews, or use scripted installs or opt-ins. Start a new recruitment round if the minimum is not maintained.

| Community | Current requirements and pins, read 2026-12-03 |
| --- | --- |
| r/AndroidClosedTesting | The [public rules](https://www.reddit.com/r/AndroidClosedTesting/about/) prohibit linking to or indirectly directing people to other subreddits, and prohibit hate/harassment. The [group setup pin](https://www.reddit.com/r/AndroidClosedTesting/comments/1ptyqc5/stepbystep_instructions_to_create_a_google_group/) shows how to share a Google Group join link; it is guidance, not a rule to make members publicly visible. The [2023 pin](https://www.reddit.com/r/AndroidClosedTesting/comments/186o19d/app_testing_requirements_for_new_personal/) still says 20; use Google's current 12 instead. No AI-writing ban was found in the visible rules or pins. Recheck when signed in; if authorship is restricted or unclear, Alex writes from scratch using the checklist below or skips. |
| r/TestersCommunity | The [public rules](https://www.reddit.com/r/TestersCommunity/about/) require genuine testing, screenshot proof when commenting on an app post, **Testers Needed** flair for new requests with app name, store link and the feedback wanted, and **Daily Update** for progress. No paid promotion, affiliate links, tools/services promotion or spam; a testing request is not a product launch. Share only redacted screenshots when responding. The [welcome pin](https://www.reddit.com/r/TestersCommunity/comments/1jk7mmx/need_12_testers_for_14_days_get_google_play/) gives its community Google Group route and asks for an app description, Play test link and specific feedback; the [newer pin](https://www.reddit.com/r/TestersCommunity/comments/1sgmuqs/testers_community_20_is_out_pack_of_wolves_ui/) adds a separate app-based test-group option. No AI-writing ban was found in the visible rules or pins; recheck while signed in before using any draft. |

If a venue disallows drafts, Alex writes only from these points: affiliation and `Peersus:` title; what the app does; supported test setup and eligible regions; tested group/opt-in and Play install links; 14-day enrollment and one real transfer task; private feedback route; any real test-for-test offer. Do not direct readers to another subreddit.

### Recruitment post draft

Use only after live rule and link checks. Replace the bracketed fields with the approved closed-track links and actual region/availability; omit the group line if you use the private email list instead.

**Title:** `Peersus: looking for Android testers for a 14-day Google Play closed test`

> I’m Alex, the developer of Peersus, an open-source file-transfer app for Linux and Android. I’m looking for people to try the first transfer: pair the devices, send a small dummy file, accept it on the phone and find the saved copy.
>
> Join the test group with the Google account you use in Play: [Google Group join link]. Then opt in at [Play closed-test opt-in link] and install from [Google Play test listing link]. Android availability: [eligible regions/devices]. Please stay opted in for 14 days and try the app again during the test.
>
> I’d like to know which step was confusing or failed, even if you only got as far as installing. Share the build, Android version and what happened via [feedback route]. Please leave out pairing codes and real file names. If you're also running a closed test for an app I can use, I can try it and give you feedback in return.

### Tester instruction message

> Peersus: thanks for testing. Use the same Google account in Google Play and on the invitation. If I sent you a Google Group link, join it first. If I added your email directly, wait until I confirm it’s on the tester list. Open [Play closed-test opt-in link], tap **Become a tester**, then install from [Google Play test listing link]. If Play says you aren’t eligible, tell me which step failed privately; don’t post your email.
>
> On Linux, use the rehearsed Peersus release from https://github.com/axxa-dev/Peersus/releases/tag/v0.1.0-dev.51. Pair Linux and Android, send a small file such as `sample.txt`, accept it on Android and check the saved copy. Please stay opted in for 14 days and try again during the test. Send your build, Android version and first confusing step to [feedback route]. No pairing codes, QR images, private files or full logs.
