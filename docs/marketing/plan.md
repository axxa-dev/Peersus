# Peersus launch and marketing plan (master document)

Purpose: one evidence-based plan a single person can execute for announcing a development prerelease. Researched on 2026-11-12; external research and rules from that date must be rechecked before use.
Companion files: [launch-day.md](launch-day.md), [posting-calendar.md](posting-calendar.md), [website runbook](../website.md), [channels.md](channels.md), [assets-checklist.md](assets-checklist.md).

## 1. Where we actually stand

[The dated go/no-go evaluation](../go-no-go.md) kept a **No-Go for a supported public release on every platform**. The project's source is public and development prerelease artifacts are separate from a supported release. Every posting below is conditional on the preflight in §5 and confirmation of what is actually available; day D is proposed, never promised.

What the repository defines and what the dated records establish:

- Linux and Android have device-level development evidence ([engineering log](../engineering-log.md)). The protected development release workflow prepares a Linux tarball and signed Android community APKs split by ABI; it can include an AppImage when given a runtime digest. The separate manual artifact workflow has unsigned Android, Flatpak and AppImage build paths. None of these definitions validates the exact launch build on devices or proves an external listing exists.
- Windows and macOS are not supported release targets. The Windows implementation has dated guest evidence ([archived E-147](../engineering-log-through-E150.md)); the macOS staging helper makes an ad hoc `.app`, and a software-rendered window was recorded in a guest on 2026-11-12 ([macos-evaluation.md](../macos-evaluation.md)). Neither establishes support on real hardware.
- Ordinary application builds have a compiled extension-store trust root. The development release workflow signs `dev` or `pre` artifacts, and the updater checks the channel and signature. A configured key and a signing path do not establish which app artifacts or extension approvals have been published ([extension-store.md](../extension-store.md), [app-update.md](../app-update.md)).
- "Devices nearby" (BLE) is experimental, off by default, and shipping it at all is an owner decision (blocker 14, [nearby-send.md](../nearby-send.md)). Never a headline feature.
- Google Play and Apple submission decisions remain open. The 2026-11-12 policy research identifies accessibility disclosures, privacy, native extensions, self-update and the Ko-fi link as issues to review ([store-policy-google-play.md](../store-policy-google-play.md), [store-policy-apple.md](../store-policy-apple.md)). Whether Google accepts WASM as an interpreter is unconfirmed.
- The archived engineering log records Android idle CPU and input-control measurements (E-020/E-021 and E-019/E-023). Keep those results dated. The extension broker now rate-limits new operations and temporarily suspends an extension that keeps exceeding the limit.

## 2. Positioning

Peersus is **not** "another AirDrop clone". The honest differentiator set:

1. **Send to remembered devices across the room *and* across the internet.** Transfers are direct-first end-to-end encrypted QUIC; when no direct route exists the same encrypted traffic can ride configured relays that see connection metadata, not file contents ([architecture.md](../architecture.md)). The [2026-11-12 competitor research](competitors.md) described LocalSend as LAN-only ([localsend.org](https://localsend.org/)) and PairDrop internet sending via temporary public rooms and browser pairing ([PairDrop README](https://github.com/schlagmichdoch/PairDrop)). Lead with what Peersus does: **a native app where the same paired, remembered device is reachable whether it sits on your LAN or another network** — persistent pairing, per-file consent, no room codes. This is a design claim, not a benchmark: never say "faster" or "more reliable" without numbers.
2. **Consent before receive.** Nothing is written to disk before the receiving person accepts each file; pairing is a deliberate ceremony; devices that paired stay paired ([architecture.md](../architecture.md), [nearby-send.md](../nearby-send.md)).
3. **No product account, no ads, no tracking, no telemetry.** Apache-2.0 source ([README.md](../../README.md)). This is verifiable in the repo — keep it verifiable; it is the whole pitch to the privacy audience.
4. **Extensions that ask permission, checked by a signature.** The store verifies signed maintainer approvals; the site stages approvals supplied to the builder. Every extension carries a licence+notice agreement the application renders itself, and outside-store packages get a scroll-to-end warning before install ([extension-store.md](../extension-store.md)). Describe the grant and agreement model. Name specific catalog entries only after confirming the approvals are offered on the launch site.

The dated competitor snapshots are in [competitors.md](competitors.md) and [competitors-matrix.md](competitors-matrix.md). Don't claim that internet transfers are unique or that anyone shipped first based on those snapshots. Describe the trust design: durable authenticated pairing, per-file consent, honest relay disclosure, and a signed extension model — without disparaging anyone.

### One-line pitch candidates (owner picks one; all use only verified claims)

- **A:** "Peersus sends files between your devices — across the room or across the internet — with the receiver's yes before anything lands. No account, no ads, no tracking. Apache-2.0."
- **B:** "AirDrop-style sending for Linux and Android that also works over the internet, end-to-end encrypted, and asks the receiver first. Free software."
- **C:** "Your files. Your other device. Pair once, approve what arrives, and let relays carry ciphertext — never the payload — when a direct route fails."
- **D (technical, for HN/Lobsters):** "A consent-first file-transfer workspace in Rust: direct-first QUIC with optional relays, per-extension grants, and a signed catalog."

Avoid in any final copy: "secure", "military-grade", "private by design" as an absolute, "faster than", "all platforms", "the LocalSend killer", any store/installer claim before it exists, "background clipboard sync", "resume support" (reconnecting is not resume, [architecture.md](../architecture.md)), and "self-hosted" — the relay server itself is not part of this workspace, so "run your own relay" is only partially true (a custom relay *URL* can be configured; do not promise a server binary).

## 3. Audiences

| Audience | Where | Lead message | Proof required |
|---|---|---|---|
| Linux users who move files to/from an Android phone | r/linux (rules-permitting), Mastodon/Bluesky, OMG!Ubuntu, 9to5Linux, YouTube | "One tool, both directions, no account; receiver approves every file." | The 60–90 s demo video (assets-checklist) |
| FOSS-on-Android users | r/fossdroid, later F-Droid | "Open source, APK from the release page; store flavours differ — say why." | Signed APK + checksums |
| Privacy-conscious users | r/fossdroid, Mastodon, privacy press; **not** r/privacy (self-promo banned) | "End-to-end encrypted, relays see metadata not payload, no telemetry — and nobody independent has audited it yet." | privacy.html + the honest disclaimer |
| Rust/open-source contributors | Lobsters (later), r/rust (case-by-case), TWiR (walkthrough only) | "Interesting architecture: one owner, typed contracts, WASM+native extension isolation." | architecture.md + a technical blog post |
| Over-internet senders (the differentiator audience) | HN, r/selfhosted megathread | "Send to your own devices on another network without a cloud drive." | Relay honesty paragraph |

## 4. Messaging pillars → the words that may be used

Each pillar maps to a repo doc. If a claim is not in the doc, it does not go in the post.

1. **Consent-first transfers** — receiver accepts every file; pairing is deliberate and persistent. ([architecture.md](../architecture.md))
2. **Encrypted end to end, honest about relays** — direct first; relays carry ciphertext and see connection metadata; relays can be turned off. ([architecture.md](../architecture.md))
3. **No account, ads, trackers or telemetry — Apache-2.0.** ([README.md](../../README.md))
4. **Extensions with real boundaries** — per-extension grants shown in plain words, signed catalog, licence+notice agreement before install, outside-store warning. ([extension-store.md](../extension-store.md))
5. **Early and honest** — public development prerelease, not a supported release. Linux and Android development builds have device evidence; Windows and macOS development work is not release support. State what was verified for the actual build, not just the project.

### Never claim (with the doc that forbids it)

- Working installers or store listings on any platform based only on a build recipe. Verify the exact installable artifact at runtime and confirm any listing separately.
- "Audited", "secure", "can't lose files" — the site's own disclaimer says the opposite (site/index.html disclaimer; go-no-go).
- Nearby-send as a feature: it is experimental and off by default (go-no-go 14); if asked, say "an opt-in experiment we are still validating".
- A populated or operating extension catalog based only on the compiled verification key. Confirm the exact signed approvals and archives offered before naming them.
- Anything about remote device control beyond "experimental, accessibility-permission feature under evaluation" — it is the single biggest Google Play risk (store-policy-google-play.md B1).
- Comparison claims: do not rank against LocalSend/PairDrop/Syncthing on speed, security or reliability. LocalSend is Apache-2.0 and well loved ([github.com/localsend/localsend](https://github.com/localsend/localsend)); disparaging it buys nothing.
- "Self-updating" on Play or Apple builds: the Play flavour defers to Google Play and macOS self-update is not implemented ([app-update.md](../app-update.md), store policies).

## 5. Launch sequencing

Day D is the day an authorized, runnable development prerelease is available from the already-public project. Sequence:

- **Preflight (go/no-go rerun):** rehearse the exact candidate Linux tarball and ABI-matched Android community APKs on devices, plus the AppImage if it will be offered. Verify the signed list through the intended channel and review the staged Download and privacy pages and the demo. No public announcement until the published build and its links have been checked — Show HN rules explicitly forbid landing pages without a usable thing ([showhn.html](https://news.ycombinator.com/showhn.html)).
- **Phase 1 — quiet launch (D to D+2):** once authorized, use the protected, manually dispatched development release workflow. Check the release links against the exact output: Linux tarball, per-ABI community APKs, optional AppImage, `SHA256SUMS` plus its signature, and notes. The site's normal staging flow lists the newest `dev` build; use the GitHub release link for an offered `pre` build. Posts: r/fossdroid, Mastodon/Bluesky/X, GitHub release notes. Purpose: shake out install failures before the big threads.
- **Phase 2 — amplification (D+3 to D+7):** regular HN submission (not Show HN unless the artifact is trivially runnable by a stranger — see launch-day.md), r/selfhosted weekly megathread (modmail first), r/androidapps self-promo megathread, press tips (OMG!Ubuntu, 9to5Linux, LWN, It's FOSS), XDA thread, Romanian communities.
- **Phase 3 — distribution & stores (weeks 2–6):** Play closed test (12 testers × 14 days rule for new personal accounts in the dated research, [Play Help](https://support.google.com/googleplay/android-developer/answer/14151465)); AppImageHub after an AppImage candidate from the existing build path is runtime-checked ([submission rules](https://github.com/AppImage/appimage.github.io)); Flathub after a Flatpak candidate is runtime-checked and its submission manifest reviewed against current policy ([docs.flathub.org requirements](https://docs.flathub.org/docs/for-app-authors/requirements); the dated research says Flathub bans AI-authored manifests and requires meaningful development history). F-Droid remains an owner **research task** (Rust/Skia/wasmi build reproducibility; whether the store's GitHub-Release downloads and the relay default trip Anti-Feature flags such as NonFreeNet — [inclusion policy](https://f-droid.org/en/docs/Inclusion_Policy/)). Product Hunt once there is polish + a video (PH is a *product* audience; free FOSS tools land mixed).
- **Windows/macOS:** list neither as a supported release target. Mention implementation or dated guest observations only when relevant, and not as validation on supported hardware. No "coming soon" promises.

## 6. Community & support plan

- **One community channel only.** Recommendation: **GitHub Discussions** on the public repo (zero new infra, searchable, owned by the project) over Discord/Matrix — Discord adds a moderation surface and Matrix hosting adds an identity problem on day one. Owner decision §13.
- **Feedback loop:** every bug report template asks for build number, platform, and a reproducible step list (mirrors [qa-strategy.md](../qa-strategy.md)); every fix lands in the engineering log with evidence. Weekly "fixed/reproduced/can't reproduce" triage posted in Discussions.
- **Support/tips:** Ko-fi stays as the *site's* voluntary-tip page (0% on one-time tips per [Ko-fi help](https://help.ko-fi.com/hc/en-us/articles/360002506494-Does-Ko-fi-take-a-fee) — note the pricing page lists a 5% service fee for non-Gold on some features; quote only "tips", not "free"), but **inside store builds it is a policy risk** ([store-policy-apple.md](../store-policy-apple.md) 3.1.1; [docs/support.md](../support.md) notes Play compatibility is unverified). Owner decision.
- **Support tone:** follows [docs/support.md](../support.md) — no nag screens, no ranking, acknowledgements opt-in only.

## 7. Metrics to watch (no site analytics)

The site must stay analytics-free; measurement is opt-in and coarse (see [measurement rules](../marketing.md#useful-measurements-without-surveillance)):

- **GitHub:** release asset download counts (public API), stars/day, issue+Discussion volume, first-time contributors. The dated LocalSend HN example (Apr 2026, third-party post, ~923 pts / 275 comments; [HN Algolia record](http://hn.algolia.com/api/v1/search?query=LocalSend&tags=story)) is research, not a forecast.
- **Qualitative (the real target):** ≥ 20 distinct pieces of actionable feedback in week 1 (install failures, pairing confusion, consent clarity); every one triaged within 48 h.
- **Store/listing:** Play closed-test opt-ins ≥ 12 (the hard floor for a new personal account), Flathub/AppImageHub listing acceptance.
- **Failure metrics:** install-failure rate in feedback, "couldn't pair" reports, APK download → no-issue silence (unmeasurable — say so).
- Do not buy stars/upvotes: PH bans paid upvotes explicitly ([PH launch guide](https://help.producthunt.com/en/articles/17734306-1-how-product-hunt-works)); GitHub trending is star-velocity based ([community discussion](https://github.com/orgs/community/discussions/163970)) and farmed stars get noticed.

## 8. Risks and crisis replies (pre-written, keep in launch-day.md §6)

| Risk | Prepared reply gist |
|---|---|
| "Why not just use LocalSend?" | "Use it — it's good. Peersus exists for the case it doesn't cover: sending to your own devices over the internet, consent-first, without an account." |
| "Unaudited crypto, why should I trust it?" | "You shouldn't, yet. The disclaimer says so, the relay paragraph says what a relay can see, and independent review is on the roadmap — that honesty is the point." |
| "AI slop" | Disclose actual authorship; check current channel rules before posting. The dated research lists generated-text limits for HN and AI-authored manifest restrictions for Flathub. |
| Security researcher posts a real bug | Take it to the SECURITY.md channel, confirm fast, do not litigate in public; fix before marketing resumes. |
| "This is Snapdrop/PairDrop again" | "PairDrop does internet transfers via temporary rooms and browser pairing; Peersus is a native app where a *remembered, paired device* is reachable whether it's on your LAN or another network — no room codes, plus per-file consent and an extension model." |
| "AlterSend already does exactly this" | Respect the comparison. Describe our durable authenticated pairing, per-file consent and signed extension model without asserting priority or market superiority from [dated research](competitors.md). If another product serves you better, use it. |
| "I can't send to someone who doesn't have the app" | Correct — the receiver needs Peersus (files-code still requires the app). That's a deliberate consent boundary, not an oversight; browser-receive tools trade it away. |
| Shizuku/community APK fear | "Optional community flavour; the Play flavour works without it; it's how the app self-updates on Android per docs/app-update.md." |
| Play/Apple rejection | Expected; say what was rejected, what changes; never rant publicly ([Lobsters brigading rule](https://lobste.rs/about) as a norm). |
| Android battery/CPU complaints ([archived E-020/E-021](../engineering-log-through-E150.md)) | Link the dated measurements and say what build they cover. Ask for the device, build and repeatable symptom; don't present an old measurement or fix status as current. |
| Ko-fi "donation scam" accusation | "Voluntary tips unlock nothing; the app is Apache-2.0; link is external and off by default in store builds." |

## 9. Budget

- **$0 baseline (recommended):** GitHub hosting+releases+Pages, Ko-fi free tier, all community channels free, press tips are free, AppImageHub/awesome-selfhosted listings are PRs. Play publishing deferred until the $25 one-time developer fee is approved ([Play Console sign-up](https://support.google.com/googleplay/android-developer/answer/6112435)); Apple $99/yr is **not** spent at all (macOS unsupported, [Apple Developer Program](https://developer.apple.com/programs/)).
- **Small optionals (owner decision):** domain renewal for the site host; a Product Hunt launch costs $0; do **not** buy ads, upvotes, stars, or a "featured" slot.

## 10. Pre-launch checklist (condensed; per-day detail in posting-calendar.md)

1. Gate: rehearse the exact Linux and Android candidates as applications and complete a transfer; verify the signed list and optional AppImage if offered.
2. Owner decisions in §11 resolved.
3. Check the public source and release notes; after authorized publication, confirm the exact signed checksums and asset links.
4. Website: review the staged Download and privacy pages against the actual offer ([website runbook](../website.md)); check the OG image ([assets checklist](assets-checklist.md)).
5. Assets: demo video + screenshot set + press kit folder (assets-checklist.md).
6. Accounts warmed where required: Lobsters needs 70 days for self-promo ([about](https://lobste.rs/about)); PH personal account; Reddit account with real history.
7. Refresh the [posting drafts](posting-calendar.md) with the actual builds, approved extensions if any, and current channel rules before posting.

## 11. Decisions for the owner

1. **Launch scope:** confirm the exact Linux and Android community prerelease artifacts for day one, whether to offer the optional AppImage, and the Windows/macOS release caveat.
2. **Signing & trust:** choose `dev` or `pre` and confirm the signed list verifies in the intended channel and the APKs match the intended signer. Confirm separately which extension approvals, if any, can be offered.
3. **Devices nearby:** ship behind the off-by-default switch, or exclude from the release build (go-no-go 14).
4. **Remote control / accessibility service:** keep on Play (disclosure+declaration) vs community-only (store-policy-google-play.md B1).
5. **Ko-fi:** keep in app About on non-store builds; decide for Play flavour; keep on website.
6. **Relays default:** project relay + public n0 pool enabled by default is a privacy-relevant choice — confirm it is what the launch copy says.
7. **HN strategy:** regular submission vs Show HN vs waiting for a community member to post (see launch-day.md §3).
8. **Community home:** GitHub Discussions vs Discord vs Matrix.
9. **Store budgets:** approve $25 Play fee; defer Apple; decide domain spend.
10. **Product Hunt:** launch day-one or week 4–6 (recommended: later, when a real demo video and polish exist).
11. **Press embargo:** none vs coordinated same-day tips (recommended: none — too small to embargo).
12. **F-Droid:** pursue (build-from-source audit) or skip this cycle.
13. **Name/legal:** Peersus trademark sanity check before public posts (unconfirmed — no search done).
14. **Romanian communities:** post in Romanian threads personally (authentic) vs English only.

*This document recommends; it does not authorize any posting, account creation, purchase or store submission.*
