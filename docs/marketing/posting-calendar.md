# Six-week posting calendar with drafts to refresh

Purpose: a dated plan relative to launch day D, per channel, with draft texts for the owner to adapt. Researched on 2026-11-12.
Before posting, refresh every draft against the published prerelease: insert working `URL`s, name only the builds and extension approvals actually offered, and state what ran on those builds. Recheck the current rules in each channel; [channels.md](channels.md) is dated research, not permission to post.

## Week 0 — launch week (D–D+6)

| Day | Channel | Action |
|---|---|---|
| D-1 | (internal) | Rehearse install on a clean machine; final link check. |
| D 08:30 | Mastodon/Bluesky/X | Post §1a. |
| D 09:00 | r/fossdroid | Post §1b. |
| D 11:00 | r/selfhosted megathread | Comment §1c (only in the weekly New Project Megathread). |
| D 11:15 | r/androidapps megathread | Comment §1d (link GitHub, not the APK). |
| D 11:30 | Press tips | Send §1e variants to LWN, OMG!Ubuntu, 9to5Linux, It's FOSS, Android Police. |
| D 14:00–15:00 | Hacker News | Submit §1f + first comment §1g. |
| D 18:00 | XDA Forums | Post §1h. |
| D 20:00 | r/Romania Forum Liber / r/programare | Post §1i (Romanian, personal voice) — owner decision. |
| D+1 | GitHub Discussions | Post §1j day-one note. |
| D+2–6 | All | Replies only; no new posts except fixing real questions. |

### 1a. Mastodon/Bluesky/X post (also fits LinkedIn)

```
Peersus is in development: consent-first file transfer between your own
devices. This prerelease is for Linux and Android. Connections are
end-to-end encrypted and direct-first; when there's no direct route,
configured relays carry ciphertext (they see connection metadata, not files).

No account, no ads, no tracking, no telemetry. Apache-2.0.
Receiver approves every file before anything is written.

Honest limits: development prerelease, not a supported release.
Windows and macOS are outside this prerelease's scope.

URL
```

### 1b. r/fossdroid post

**Title:** `[DEV] Peersus — consent-first file transfer between your devices (Linux + Android, works over the internet too, Apache-2.0, pre-release)`

```
Hi r/fossdroid — I built Peersus, a file-sending app for your own devices.
What it does:

- Pair two devices deliberately (a shared confirmation), then send files;
  the receiver approves each file before it is written.
- Connections are end-to-end encrypted and direct-first. When a direct
  route doesn't exist, configured relays carry the same ciphertext —
  they see connection metadata, not file contents. Relays can be turned
  off, or you can choose an ordered fallback policy in Settings.
  Automatic mode chooses among enabled relays by measured latency,
  not by their row order.
- Works between networks, not only on the same LAN. That's the gap I
  built it for.
- No account, no ads, no tracking, no telemetry. Apache-2.0.
- Extension system: extensions declare named grants and carry their
  licence+notice up front. The Store uses signed maintainer approvals.
  Installing from a file is a separate route, with its own user approval.

Honest limits: Linux and Android are the device-test scope for this
development prerelease. Windows and macOS are not offered as supported
releases. Choose the community APK for your ABI from the confirmed
release assets. This isn't a Google Play offer; see the store-policy doc
for the dated accessibility disclosure research.
The BLE "devices nearby" mode is experimental and off by default.

Repo + releases: URL
I'd value precise feedback: install failures, pairing confusion, or
consent wording that wasn't clear.
```

### 1c. r/selfhosted "New Project Megathread" comment

```
**Peersus** — consent-first file transfer between your own devices
(Linux + Android, Apache-2.0, pre-release). Pair devices once, receiver
approves every file, end-to-end encrypted direct-first connections with
optional relays carrying ciphertext when there's no direct route — so it
works between networks, not just the LAN. No account, no tracking.
Not a server app — but it fits the "my own infrastructure, no cloud
middleman" ethos. Relay can be disabled; a custom relay URL can be
configured.
Limits: development prerelease; Windows and macOS are outside this
build's scope. Android uses community APKs, not a Play listing.
URL (GitHub repo + confirmed prerelease)
```

### 1d. r/androidapps "Self Promotion Megathread" comment

```
Peersus — consent-first file transfer between your own devices. This
development prerelease is for Linux and Android, not a supported release
for Windows or macOS. End-to-end encrypted, direct-first, works over the
internet via optional relays that only see metadata. No
account/ads/trackers; receiver approves every file. Apache-2.0.
Source + confirmed prerelease assets on GitHub: URL
```

### 1e. Press tip email (per outlet, personalize the first line)

```
Subject: New open-source file-transfer app — Linux + Android, works over
the internet, pre-release

Hi <name>,

I think this fits <outlet>'s coverage of Linux/Android FOSS. Peersus is a
new Apache-2.0 file-transfer app I've built: deliberate pairing between
your own devices, the receiver approves every file, and transfers are
end-to-end encrypted — direct connection first, with optional relays that
carry ciphertext (they see connection metadata, not file contents) when no
direct route exists. So a paired, remembered device is reachable whether
it's on your LAN or on another network — without an account or cloud drive.

This is a development prerelease. Linux and Android are the device-test
scope; Windows and macOS development work isn't release support. I can
point you to the dated evidence in the engineering log and say what ran
on the specific builds linked below.

Site: URL · Repo/release: URL · Short demo video: URL (if ready)

Thanks for your time — <name>
```

### 1f. HN submission

- **Title:** `Peersus: consent-first file transfer for Linux and Android, works over the internet`
- **URL:** the repo URL (per HN evidence, the repo itself is the strongest link for this category) — or the site download page if the owner prefers. No `utm_` parameters (they get stripped on Lobsters and look spammy everywhere).

### 1g. HN first comment (post immediately after submitting)

```
I built Peersus. What it is: consent-first file transfer between your own
devices — deliberate pairing, receiver approves every file, end-to-end
encrypted QUIC, direct path first and configured relays carrying
ciphertext when there isn't one, so it works across networks rather than
only LAN. No account/ads/trackers; Apache-2.0; Rust.

What's verified: Linux and Android have real-device evidence from
development builds. The engineering log records what ran and what didn't.
What's not: Windows and macOS are outside this prerelease's support scope.
Store availability depends on which signed approvals are actually offered,
not just the signing setup. The BLE "devices nearby" mode is experimental
and off by default; nobody has audited the app independently.

Happy to answer anything — I'd most like feedback on pairing/consent
clarity and install friction.
```

### 1h. XDA thread (Android Apps & Games)

```
[APP][FREE][FOSS] Peersus — consent-first file transfer between your own
devices (pre-release)

Peersus pairs your Android phone with your Linux machine (or another
phone) deliberately — no accounts, no ads, no tracking, Apache-2.0.
The receiver approves every file before anything is written.
Transfers are end-to-end encrypted: direct connection first, optional
relays (ciphertext only — they see metadata, not contents) when there's
no direct route, so it also works between networks, not just the same
Wi-Fi.

The honest part: this is a development prerelease for Linux and Android,
not release support for Windows or macOS. The off-by-default BLE
"devices nearby" mode is experimental. This is a community APK offer,
not a Google Play listing; see the repo's dated store-policy research for
accessibility disclosures.
Source + confirmed community APKs by ABI: URL (GitHub)
Feedback wanted: install issues, pairing confusion, consent wording.
```

### 1i. Romanian personal post (owner's voice — adjust freely)

```
Salut — am construit Peersus, o aplicație open-source (Apache-2.0) pentru
transfer de fișiere între dispozitivele tale: Linux și Android, pre-release.
Fără cont, fără reclame, fără tracking. Destinatarul aprobă fiecare fișier,
conexiunile sunt criptate cap-coadă și funcționează și între rețele
diferite (relee opționale care văd doar metadate, nu conținutul).
Limitări spuse direct: este o versiune preliminară pentru Linux și Android,
nu o versiune cu suport pentru Windows sau macOS.
Cod + buildurile preliminare publicate (APK-uri pe arhitecturi): URL
Orice feedback — mai ales instalare și pairing — e binevenit.
```

### 1j. GitHub Discussions day-one note

```
Title: Day one — what people asked and what's next

Body: <the 3 most-asked questions, each with a straight answer and a link
to the doc/issue that covers it>. Repro template reminder. "What would
make you trust this enough to use weekly?" as the one open question.
```

## Week 2 — consolidation (D+7–D+13)

| Day | Channel | Action |
|---|---|---|
| D+7 | Repo | Publish "week one" changelog/discussion post listing fixed issues w/ evidence links. |
| D+8 | Blog/site | Technical post draft begins (see below); not promotional. |
| D+9 | r/selfhosted megathread | Only if last week's comment got questions; otherwise skip — no double-dipping. |
| D+10 | Press | Second tip wave ONLY to outlets that didn't get one; never re-tip. |
| D+11 | Mastodon/Bluesky | One screenshot post: "what week-1 feedback changed" — proof over hype. |
| D+12 | GitHub | Ensure issues have repro fields; add `good first issue` where real. |

**Week-2 technical post idea (for site/blog → then submit to TWiR-adjacent places):** "Designing per-extension grants: how Peersus renders an extension's licence+notice contract before install." TWiR no longer takes bare project PRs but takes human-written walkthroughs ([README](https://github.com/rust-lang/this-week-in-rust)); r/rust and Lobsters tolerate exactly this kind of post.

## Week 3 — distribution groundwork (D+14–D+20)

- Start Google Play closed test if $25 fee + disclosures approved: recruit ≥12 testers from early adopters; 14-day clock starts ([Play rule](https://support.google.com/googleplay/android-developer/answer/14151465)).
- Build an AppImage candidate with the existing recipe and pinned runtime digest, then verify it at runtime before considering the `data/Peersus` PR to [appimage.github.io](https://github.com/AppImage/appimage.github.io) (their dated test runs it screenshot-less on oldest Ubuntu LTS, offline).
- Use the generated local Flatpak manifest and unsigned bundle as build references, not a Flathub submission. Verify a candidate at runtime; separately prepare a human-written submission manifest if required by the current [Flathub rules](https://docs.flathub.org/docs/for-app-authors/requirements). Open a pre-submission question in their Matrix room.
- F-Droid feasibility notes (build-from-source with Skia/wasmi; extension-download consent wording vs [inclusion policy](https://f-droid.org/en/docs/Inclusion_Policy/) item 5; relay Anti-Feature). Record outcome in the repo.
- No new promo posts except substantive replies and the technical article.

## Week 4 — second wave (D+21–D+27)

| Channel | Action |
|---|---|
| r/linux | One post **after modmail OK**: release + honest limits + link (original source, original title norm). |
| r/opensource | One substantive post (what's verified/what isn't) if week-0 traffic justified it. |
| Lobsters | Only if account ≥70 days and <25% self-promo ([rules](https://lobste.rs/about)) — submit the technical article, tags `rust` `show`. |
| This Week in Rust | PR the technical article link into the draft (walkthrough category). |
| Mastodon/Bluesky | Milestone post only if real (N testers, first outside contributor, first store extension). |

## Week 5 — Product Hunt (if owner approved; otherwise week 6)

- Schedule launch 12:01 AM PT on a **Tuesday–Thursday** (norm; unconfirmed preference, verify). Prepare: thumbnail 240×240, gallery images (1270×760 norm — verify current spec on the [launch guide](https://www.producthunt.com/launch)), demo video, maker comment, tagline 60 chars, first-comment FAQ. All-day replies (PH runs on the maker's presence).
- Same day: no other big pushes — PH is a full-day job.

## Week 6 — durability (D+35–D+42)

- Evaluate F-Droid decision outcome; submit or close.
- If a Flathub-ready Flatpak exists and manifest is human-written: submit.
- First "state of the project" post: numbers that are true (download counts, issues fixed, contributors), roadmap honesty.
- Set the ongoing cadence: one substantive post per month max per channel; every release note on the repo; quarterly technical article.

## Standing rules every week

- Never cross-post identical text the same day to two subreddits; rewrite per community.
- Never post where self-promo is banned (channels.md ❌ list).
- Refresh every draft before posting: state the exact build, checks, offered assets and any Store approvals; check current channel rules and disclose actual authorship where relevant.
- Log every post in a scratch file: URL, date, response — week-6 review needs it.
