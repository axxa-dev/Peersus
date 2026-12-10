# Reddit strategy for Peersus

**Status:** research + drafts only. Nothing here authorises posting. Written 2026-12-04.

## 0. How the rule evidence was obtained (read this before trusting a cell)

Reddit blocks unauthenticated reads from this environment: `www.reddit.com/r/*/about/rules`, `old.reddit.com`, the `.json` API, Google-translate proxy, Jina reader, Firecrawl and Wayback all returned 403/404/500. What *did* work:

- Reddit's **public subreddit metadata**, which contains the sidebar markdown in the `description` field, as archived by Arctic Shift: `https://arctic-shift.photon-reddit.com/api/subreddits/search?subreddit=<name>`. This is Reddit's own text, snapshotted (subscriber counts retrieved ~Nov 2026).
- **Moderator posts** and **observed front pages**, fetched through the mirror `https://safereddit.com`.
- The owner's own dated rule checks of 2026-12-03 already recorded in `docs/marketing/posting-calendar.md` (AndroidClosedTesting, TestersCommunity).

Every subreddit's canonical rules URL (`https://www.reddit.com/r/<name>/about/rules`) is listed so Alex can confirm while signed in; that recheck is still required before any post.

Evidence codes used in the tables:

- **[C]** read directly from Reddit's sidebar text, a moderator post, or the live front page on 2026-12-04.
- **[D]** confirmed by the owner's dated 2026-12-03 check recorded in `docs/marketing/posting-calendar.md`, with the Reddit URL cited there.
- **[S]** secondary/directory summary (dated), not Reddit's own text.
- **[U]** UNVERIFIED — could not be read anywhere; treat as unknown, not as permission.

Sizes are approximate subscriber counts from the Arctic Shift snapshot and will drift.

---

## 1. Fit matrix (all 15)

| Subreddit | ~Members | Fit for Peersus | Why (one line) | Best post type | Hard gate |
|---|---|---|---|---|---|
| r/alphaandbetausers | 54k | **High** | Purpose-built for testable alpha/beta products; tag-and-description convention matches Peersus exactly | `[Android, Beta]` tester request | Product must be testable now; no email-only pages |
| r/BetaTests | 20k | **High** | "All products are welcome"; explicit `[opportunity]` category for beta sign-up links | `[opportunity]` tester request | Category tag mandatory |
| r/TestersCommunity | 27k | **High** (Play-dependent) | Android closed-testing community; test-for-test culture | `Testers Needed` flair request | Needs live Play closed track + real testing, not install swaps |
| r/TestMyApp | 35k | **Medium-high** | Developer/test feedback sub; explicitly dev-only, no advertising | `[Beta]` feedback request | Must be framed as development testing, not marketing |
| r/AndroidClosedTesting | 53k | **High** (Play-dependent) | Exactly the 12-testers/14-days problem Peersus has | "TEST FOR TEST" + Google Group | No links/directing to other subreddits; live Play track |
| r/SideProject | 914k | **Medium** | Showcase + constructive feedback; weak for recruiting | `[Peersus] - [one-line]` showcase | Mandatory title format |
| r/roastmystartup | 37k | **Medium** | Honest critique of product/positioning; not a tester pool | "Roast my startup" post | Own startup only; clickable link if live; expect harsh replies |
| r/opensource | 404k | **Medium** | FOSS-aware audience, `Promotional` flair exists | `Promotional` project post | <10% self-promo; no drive-by posting |
| r/IMadeThis | 59k | **Medium-low** | "I made this" showcase; little tester intent | "I made…" showcase | Rules unread — UNVERIFIED |
| r/buildinpublic | 134k | **Low-medium** | Journey/progress posts; promotion tolerated but buried | Build-journal post | Rules unread — UNVERIFIED |
| r/indiehackers | 203k | **Low** | Self-promo is fenced behind flair, modmail for new accounts, possible weekday limits | Self Promotion post (later) | Account age/modmail; planned weekday restriction |
| r/androidapps | 586k | **Avoid** | Moderators explicitly moved self-promotion, **tester requests** and app feedback out of the sub | — | Hard ban on this content |
| r/Apps | 127k | **Avoid** | Sidebar: "Do not make an account to advertise your app here" | — | Self-promo forbidden in spirit |
| r/InternetIsBeautiful | 16.6M | **Avoid** | Rules exclude anything that must be downloaded; mobile/desktop apps banned outright | — | Explicit exclusion |
| r/Android | 3.2M | **Avoid this cycle** | Rule 4 needs a 3-month-old account **with posting history on r/Android** plus in-thread interaction | Saturday APPreciation thread only | Account cannot qualify before ~Mar 2027 |

Related venue already researched: **r/droidappshowcase** is where r/androidapps redirects promotional posts, but its rules exclude tester requests, beta feedback and pre-release validation, so it is not usable for this campaign either [D].

---

## 2. Per-subreddit detail

### 2.1 r/alphaandbetausers — 54,003 members — **HIGH**

| Field | Finding |
|---|---|
| Self-promotion | Allowed; the sub exists for it. "Posts must include links to products that are ready to be tested." [C] |
| Title/format | "Please tag title with stage and system, i.e., `[Android, Alpha]` or `[IOS, Beta]`"; add a product description [C]. Observed titles: `[Android, Beta] Lumenspire – …`, `[Beta] CharmDawg: …` |
| Link rules | No links to pages that only collect emails, "registration for launch" or "apply here"; products not believed to be in alpha/beta are removed [C] |
| Karma/age | None stated in the sidebar [C]. A directory summary (2026-10-04) also reports no karma or account-age requirement [S] |
| Days | No restricted days found [C] |
| Tester exchange | Encouraged in the sidebar: "take the time to test someone else's product as well" [C] |
| Activity | ~130 new posts/day, 24% removed, median post gets 0 comments [S]. Front page on 2026-12-04 confirmed high volume |
| Evidence | Sidebar: `https://arctic-shift.photon-reddit.com/api/subreddits/search?subreddit=alphaandbetausers`; canonical `https://www.reddit.com/r/alphaandbetausers/about/rules`; directory `https://spacestationlabs.ai/subreddits/alphaandbetausers` |
| Best post | `[Android, Beta]` title + 3-sentence description + one concrete task + what feedback you want + offer to test back |

### 2.2 r/BetaTests — 20,024 members — **HIGH**

| Field | Finding |
|---|---|
| Self-promotion | "If you have your own product and are looking for testers, feel free to post it here! All products are welcome." [C] |
| Title/format | Category tag in the title is required: `[opportunity]` (open beta sign-up links), `[strategy]`, `[heads up]`, `[question]`, `[suggestion]` [C]. Observed: `[macOS, Beta] SkitchCraft…` |
| Link rules | Not stated beyond the category definition [U] |
| Karma/age | Not stated [U] |
| Days | No restricted days found [C] |
| Tester exchange | Not required; some posts ask for feedback only [C] |
| Activity | Several posts/day; most get 0–2 comments (observed 2026-12-04) |
| Evidence | Sidebar: `https://arctic-shift.photon-reddit.com/api/subreddits/search?subreddit=BetaTests`; canonical `https://www.reddit.com/r/BetaTests/about/rules` |
| Best post | `[opportunity] Peersus: …` with a plain sign-up path and one task |

### 2.3 r/TestersCommunity — 27,438 members — **HIGH (Play-dependent)**

| Field | Finding |
|---|---|
| Self-promotion | Tester requests allowed; product launches, paid promotion, affiliate links and tool/service promotion are not [D] |
| Title/format | **`Testers Needed` flair** required for new requests, with app name, store link and the feedback wanted; `Daily Update` flair for progress posts [D]. Observed: every new post carries `[Testers Needed]` |
| Link rules | Store/test links inside the post; no cross-promotion [D] |
| Karma/age | Not stated [U] |
| Days | No restricted days found [D] |
| Tester exchange | Core culture is test-for-test; commenting on another app's post requires genuine testing and screenshot proof [D] |
| Activity | Many posts per day, heavy test-for-test replies (observed 2026-12-04); pinned welcome post has 496 comments |
| Evidence | Owner's 2026-12-03 check: `docs/marketing/posting-calendar.md` lines 92–95, citing `https://www.reddit.com/r/TestersCommunity/about/`; welcome pin `https://www.reddit.com/r/TestersCommunity/comments/1jk7mmx/` |
| Best post | `Testers Needed` flair, app name + store link + exact feedback wanted + honest test-back offer |

### 2.4 r/TestMyApp — 34,630 members — **MEDIUM-HIGH**

| Field | Finding |
|---|---|
| Self-promotion | Development testing only. Sidebar rule 10: **"No advertising apps. This is for development only."** [C] |
| Title/format | Allowed stages: pre-alpha, alpha, beta, RC, RTM, GA. Observed tags: `[Beta]`, `[Test For Test]`, `[14 Days Test]` [C] |
| Feedback format | Sidebar requires: device, OS + version, modifiers (root/jailbreak), review and bugs — "Any submissions that do not follow these rules will be deleted" [C] |
| Link rules | No separate link rule stated; other rules ban spam, vote manipulation, personal info, off-topic [C] |
| Karma/age | Not stated [U] |
| Days | No restricted days found [C] |
| Tester exchange | Common but not mandatory; many `[Test For Test]` posts [C] |
| Activity | Several posts/day, low comment counts (observed 2026-12-04) |
| Evidence | Sidebar: `https://arctic-shift.photon-reddit.com/api/subreddits/search?subreddit=TestMyApp`; canonical `https://www.reddit.com/r/TestMyApp/about/rules` |
| Best post | `[Beta]` + what to test + explicit request that replies include device/OS/version |

### 2.5 r/AndroidClosedTesting — 53,483 members — **HIGH (Play-dependent)**

| Field | Finding |
|---|---|
| Self-promotion | Tester recruitment allowed; the sub exists for Play Store testing links [C] |
| Title/format | No written title rule read [U]; the overwhelming convention is `TEST FOR TEST – <app> …` or `[Test for Test] <app>` [C] |
| Link rules | Public rules **prohibit linking to or indirectly directing people to other subreddits**, and prohibit hate/harassment [D]. Google Group + Play opt-in + store link are the normal payload [C] |
| Karma/age | Not stated [U] |
| Days | No restricted days found [D] |
| Tester exchange | Expected in practice: posters offer to test back for 14 days [C] |
| Activity | Very high: 81k posts / 512k comments archived; many posts per day (observed 2026-12-04) |
| Evidence | Owner's 2026-12-03 check: `docs/marketing/posting-calendar.md` line 92, citing `https://www.reddit.com/r/AndroidClosedTesting/about/`; group-setup pin `https://www.reddit.com/r/AndroidClosedTesting/comments/1ptyqc5/`; the 2023 pin still says 20 testers and is outdated — Google's current rule is 12 [D] |
| Best post | `TEST FOR TEST – Peersus: …` + Google Group join link, opt-in, store link, 14-day promise, test-back offer |

### 2.6 r/Apps — 127,008 members — **AVOID**

| Field | Finding |
|---|---|
| Self-promotion | Sidebar: **"Do not make an account to advertise your app here."** Low-quality posts removed at mod discretion [C] |
| Title/format | Not specified [U] |
| Link rules | Giveaways need moderator approval [C] |
| Karma/age | Not stated [U] |
| Tester exchange | Not part of the sub [C] |
| Evidence | Sidebar: `https://arctic-shift.photon-reddit.com/api/subreddits/search?subreddit=Apps`; canonical `https://www.reddit.com/r/Apps/about/rules` |
| Verdict | A dedicated dev account posting Peersus is precisely what the rule targets. Do not post. |

### 2.7 r/Android — 3,205,801 members — **AVOID THIS CYCLE**

| Field | Finding |
|---|---|
| Self-promotion | Rule 4: developers may post their own app only if (1) it is a self post with a detailed description, (2) the account is **at least three months old AND has a reasonable posting history on r/Android**, (3) the developer interacts in the thread [C] |
| Title/format | Rule 6: no editorialising titles; images/videos must be self posts [C] |
| Days | Weekly **Saturday APPreciation** thread is the natural home for an app mention [C] |
| Link rules | No affiliate links; no reposts/blog-spam [C] |
| Karma/age | Effectively a 3-month + history gate [C] |
| Evidence | Sidebar: `https://arctic-shift.photon-reddit.com/api/subreddits/search?subreddit=Android`; canonical `https://www.reddit.com/r/Android/about/rules`; detailed rules `https://www.reddit.com/r/Android/w/rulesandregs/` |
| Verdict | Impossible for a fresh `u/axxadev` account in a 5-week window. Revisit after months of genuine participation, via Saturday APPreciation. |

### 2.8 r/androidapps — 585,959 members — **AVOID**

| Field | Finding |
|---|---|
| Self-promotion | Moderator update (2026-05-27) plus a mod comment (2026-09-03): **"Self-promotion, tester requests, new app ideas or app feedback are not allowed in r/androidapps"**, redirected to r/droidappshowcase [C] |
| Title/format | Post flair in use: `[QUESTION/HELP]`, `[LOOKING FOR APP]`, `[📢 MOD POST 📢]` [C] |
| Evidence | `https://www.reddit.com/r/androidapps/comments/1tphf6p/randroidapps_mod_update_quality_over_quantity/`; owner's 2026-12-03 note in `docs/marketing/channels.md` line 38 |
| Verdict | Hard exclusion. Do not use, and do not pose as an unaffiliated recommender. |

### 2.9 r/SideProject — 913,956 members — **MEDIUM**

| Field | Finding |
|---|---|
| Self-promotion | The sub is for sharing side projects and getting constructive feedback [C]; no explicit self-promo restriction in the sidebar [U for hidden rules] |
| Title/format | **Mandatory:** `[Project name] - [Short description]`, e.g. "Reddit - A website for sharing and discussing links." [C] |
| Link rules | Not stated beyond the format [U] |
| Karma/age | Not stated [U] |
| Evidence | Sidebar: `https://arctic-shift.photon-reddit.com/api/subreddits/search?subreddit=SideProject`; canonical `https://www.reddit.com/r/SideProject/about/rules` |
| Best post | `[Peersus] - Open-source file transfer between Linux and Android` + short build story + one question |

### 2.10 r/roastmystartup — 37,372 members — **MEDIUM**

| Field | Finding |
|---|---|
| Self-promotion | Allowed, but only **your own** startup; moderators check post history and ban impostors [C] |
| Title/format | No fixed tag; convention "Roast my startup / Roast X" [C] |
| Link rules | **"YOU MUST POST A CLICKABLE LINK IF YOUR BUSINESS IS ALREADY OUT THERE."** [C] |
| Tone | Explicitly harsh; "don't post here if you're in a deep trough"; roasters must be accurate, no personal attacks [C] |
| Karma/age | Not stated [U] |
| Activity | Low volume (a handful of posts per week), so replies are likely [C] |
| Evidence | Sidebar: `https://arctic-shift.photon-reddit.com/api/subreddits/search?subreddit=roastmystartup`; canonical `https://www.reddit.com/r/roastmystartup/about/rules` |
| Best post | Positioning roast: "Roast my positioning, not the code" + the honest one-liner + {SITE} |

### 2.11 r/opensource — 403,606 members — **MEDIUM**

| Field | Finding |
|---|---|
| Self-promotion | Allowed to a degree: Reddit's <10% guidance, "be a redditor with a website, not a website with a reddit account"; no drive-by posting, no karma farming [C] |
| Flair | Correct flair required; **`Promotional`** is the flair when sharing a project, yours or otherwise [C] |
| Title/format | No sensationalised titles; on-topic only [C] |
| Link rules | No link aggregators; link the actual story/repo [C] |
| Karma/age | Not stated numerically [U] |
| Evidence | Sidebar: `https://arctic-shift.photon-reddit.com/api/subreddits/search?subreddit=opensource`; canonical `https://www.reddit.com/r/opensource/about/rules`; flair announcement `https://www.reddit.com/r/opensource/comments/xrw5s9/new_postflairs/` |
| Best post | `Promotional` flair, Apache-2.0 + repo + release link, one design decision explained (pairing vs. permission), one question |

### 2.12 r/indiehackers — 202,972 members — **LOW**

| Field | Finding |
|---|---|
| Self-promotion | Must use the **`Self Promotion`** flair; using a story flair for promotion → warning then ban [C]. "New reddit accounts will need to wait and ask questions through modmail only." [C] |
| Timing | Moderators are "looking at restricting self promotion to certain week days" — the restriction is announced as intent, the exact days are [U] |
| Content rules | Metrics claims must be backed up; no fake Q&A; zero tolerance for vote manipulation [C] |
| Evidence | `https://www.reddit.com/r/indiehackers/comments/1uzsfzy/` (2026-07-18) and `https://www.reddit.com/r/indiehackers/comments/1pj44es/` (2025-12-10); canonical `https://www.reddit.com/r/indiehackers/about/rules` |
| Best post | A real build/positioning story under `Self Promotion`, not a tester request |

### 2.13 r/buildinpublic — 133,648 members — **LOW-MEDIUM**

| Field | Finding |
|---|---|
| Self-promotion | Sub is for sharing products, progress, challenges, wins and lessons [C]; detailed rules not readable [U] |
| Title/format | No tag system observed; narrative titles ("Building X solo: …", "26,000 users and $3,448 …") [C] |
| Link rules | [U] |
| Evidence | Sidebar: `https://arctic-shift.photon-reddit.com/api/subreddits/search?subreddit=buildinpublic`; canonical `https://www.reddit.com/r/buildinpublic/about/rules` |
| Best post | Build journal with a real decision and a real number, app link at the end |

### 2.14 r/IMadeThis — 59,340 members — **MEDIUM-LOW**

| Field | Finding |
|---|---|
| Self-promotion | "A place for them to show off a little… Are you a part of a wicked cool open source project?" [C]; explicit rules not readable [U] |
| Title/format | First-person showcase titles: "I made…", "I built…" [C] |
| Link rules | [U] |
| Evidence | Sidebar: `https://arctic-shift.photon-reddit.com/api/subreddits/search?subreddit=IMadeThis`; canonical `https://www.reddit.com/r/IMadeThis/about/rules` |
| Best post | "I made an open-source file-transfer app because…" + one screenshot + repo |

### 2.15 r/InternetIsBeautiful — 16,648,778 members — **AVOID**

| Field | Finding |
|---|---|
| Self-promotion | 90/10 rule: 90% of your Reddit activity must be unrelated to your site [C] |
| Hard exclusions | **"Extensions or Downloads — Extensions, software (mobile or desktop), or other content which requires being downloaded before being used are not allowed."** Also: sites requiring an account/email, paid or freemium services, AI-driven functionality [C] |
| Evidence | Sidebar: `https://arctic-shift.photon-reddit.com/api/subreddits/search?subreddit=InternetIsBeautiful`; canonical `https://www.reddit.com/r/InternetIsBeautiful/about/rules`; detailed `https://www.reddit.com/r/InternetIsBeautiful/w/rules` |
| Verdict | Peersus is a downloadable app. Posting here would be removed and could burn the account. Do not attempt. |

---

## 3. Sequenced plan (5 weeks, no two posts on the same day)

Order: Phase 1 tester communities → feedback/roast → showcase → build-in-public → stop. Large subs are excluded by their own rules, not by choice.

| # | Date (2026–27) | Subreddit | Post type | Gate before posting |
|---|---|---|---|---|
| 1 | Mon **Dec 7** | r/alphaandbetausers | `[Android, Beta]` tester request | {TESTER_LINK} resolves; product testable now |
| 2 | Thu **Dec 10** | r/BetaTests | `[opportunity]` tester request | Same link check; no duplicate text across subs |
| 3 | Sun **Dec 13** | r/TestersCommunity | `Testers Needed` flair request | **Play closed track live**, opt-in verified by one tester |
| 4 | Wed **Dec 16** | r/TestMyApp | `[Beta]` development feedback request | Dev framing, never "launch" |
| 5 | Sat **Dec 19** | r/AndroidClosedTesting | `TEST FOR TEST` + Google Group | Play track live; no links to other subreddits in the post |
| 6 | Tue **Dec 22** | r/roastmystartup | Positioning roast | Only after real replies from posts 1–5 exist to learn from |
| 7 | Sun **Dec 27** | r/SideProject | `[Peersus] - …` showcase | Title format exact |
| 8 | Wed **Dec 30** | r/IMadeThis | "I made…" showcase | No tester ask in the body |
| 9 | Sat **Jan 2** | r/opensource | `Promotional` flair | Account has non-promotional activity; <10% rule |
| 10 | Tue **Jan 5** | r/indiehackers | `Self Promotion` story | Account old enough per modmail rule; check weekday policy |
| 11 | Fri **Jan 8** | r/buildinpublic | Build journal | No metrics claims unless verifiable |

Gaps: 3, 3, 3, 3, 3, 5 (Christmas), 3, 3, 3, 3. No day carries two posts.

**Notes and conflict handling**

- Posts 3 and 5 are **conditional**: the Play closed track is still a draft. If the track is not live by Dec 11, swap 3 and 5 with 6 and 7 (move tester posts later) rather than posting a dead {TESTER_LINK}.
- `docs/marketing/posting-calendar.md` sets a stricter global cap of "one outward post per week". If Alex keeps that cap, stretch this table to 11 weeks by putting 7 days between entries; the ordering still holds. The 3-day cadence above is the ticket's requirement and is only safe because each entry is a different community, each posted once, with no cross-posting.
- Never post the same body twice. Rewrite the opening sentence per community; the facts stay identical.
- After a removal, do not repost. Ask the moderators once via modmail, wait 7 days, and only then decide.

---

## 4. Ready-to-post drafts (Phase 1)

**Placeholders:** `{TESTER_LINK}` = Google Group join link or Play opt-in link (whichever the flow starts with); `{PLAY_APP_LINK}` = the Play listing for the closed track; `{SITE}` = the project site. If the private email-list route is used, delete the group step and say the invite arrives by email.

**Non-negotiable honesty lines** (keep in every draft): development prerelease, not stable; Linux and Android tested, Windows portable newly available but not part of this test, macOS not verified; end-to-end encrypted with an optional relay that can see connection metadata but not file contents; no account, no analytics.

### 4.1 r/alphaandbetausers

**Title:**

```
[Android, Beta] Peersus — open-source file transfer between your Linux PC and Android phone (14-day Play closed test)
```

**Body:**

```
I'm Alex, I build Peersus: an open-source (Apache-2.0) app that sends files between devices you pair once and keep. I'm looking for Android testers for the Google Play closed test, because that track needs 12 people opted in for 14 straight days.

What it does: pick a file on Linux, choose the paired phone, and the phone decides whether to accept it. Pairing is separate from permission to send, so a remembered device can't silently write to your phone. Core transfers are end-to-end encrypted. If no direct route exists, an optional relay can carry the already-encrypted traffic; it can see connection metadata, not the file contents.

What a test actually involves (about 10 minutes on day one):
1. Join the test group with the Google account you use in Play: {TESTER_LINK}
2. Opt in and install from Play: {PLAY_APP_LINK}
3. Pair the Android phone with a Linux machine, send a small dummy file such as sample.txt, accept it on the phone, and check the saved copy.
4. Open the app again on another day during the 14 days.

Honest status: this is a development prerelease, not a stable release. Linux and Android are the tested platforms. A Windows portable build is newly available but not part of this test; macOS is not verified. There is no independent security audit, so please don't use it for anything sensitive yet.

If you only get as far as installing, that's still useful. Tell me which step was confusing, plus your Android version and the build you installed. Please leave out pairing codes, QR images and real file names.

If you're running a closed test for an app I can actually use, leave the link and I'll test it back for the full period. Details and source: {SITE}
```

### 4.2 r/BetaTests

**Title:**

```
[opportunity] Peersus — open-source file transfer between Linux and Android (14-day Google Play closed test)
```

**Body:**

```
Peersus is an open-source file-transfer app for Linux and Android. I'm Alex, the developer, and I need Android testers to keep a Google Play closed test running for 14 days.

The idea is deliberately boring: you pair a Linux machine and a phone once, then send a file from either side. The receiver accepts or declines each offer, so pairing never implies permission to write. Transfers are end-to-end encrypted. A relay is optional and can help when a direct connection fails; it sees connection metadata, not file contents.

To join:
- Group / opt-in: {TESTER_LINK}
- Play listing: {PLAY_APP_LINK}
- Then pair with a Linux machine and send one small dummy file.

Status, stated plainly: development prerelease, not stable. Linux + Android are tested; Windows has a new portable build that is not part of this test; macOS is not verified. No independent audit yet, so keep test files non-sensitive.

What I want to learn: where the first run stops making sense — install, pairing, the accept prompt, or finding the saved file. Reply here or use the feedback route on {SITE}. No pairing codes, QR images or real file names, please.

I'm happy to test someone else's beta in return if it's something I can run.
```

### 4.3 r/TestersCommunity

**Flair:** `Testers Needed`

**Title:**

```
Peersus — open-source file transfer between Linux and Android | 14-day closed test, test for test
```

**Body:**

```
App: Peersus (open source, Apache-2.0) — send files between a Linux computer and an Android phone that you pair once.
Store / test link: {PLAY_APP_LINK}
Group / opt-in: {TESTER_LINK}
Feedback I want: the first step that confused you (install, pairing, accept prompt, or where the file landed), plus your Android version and build.

What it does: the phone decides whether to accept each incoming file, pairing is separate from that permission, and transfers are end-to-end encrypted. An optional relay can carry encrypted traffic when a direct connection isn't possible; it can see connection metadata, not contents.

Status, honestly: development prerelease, not stable. Linux and Android are tested; Windows portable is new and not part of this test; macOS is not verified. No independent audit yet.

Test plan: join the group, opt in, install, pair with a Linux machine, send a small dummy file such as sample.txt, accept it on the phone and check the saved copy. Then open it once more during the 14 days. Android-only testers are still useful for install/onboarding feedback, but the transfer task needs both devices.

Test for test: I'll genuinely install and use your app for the full 14 days and reply with real observations — not a rating swap. Leave your group/opt-in links in a comment; I'll reply with a screenshot once I've joined, and I'll only comment on your post after I've actually tested.

Source and install notes: {SITE}
```

### 4.4 r/TestMyApp

**Title:**

```
[Beta] Peersus — open-source Linux ↔ Android file transfer (Android closed test, development feedback)
```

**Body:**

```
Developer here (Alex). Peersus is an open-source file-transfer app for Linux and Android, still in development. I'm looking for Android testers for a Play closed test, mainly to find out where the first run breaks.

Test path:
1. Group / opt-in: {TESTER_LINK}
2. Install from Play: {PLAY_APP_LINK}
3. Pair with a Linux machine and send a small dummy file (sample.txt). Accept it on the phone and confirm the saved copy.

If you don't have a Linux machine handy, install/open feedback is still welcome — just say so, and I won't count it as a transfer run.

When you reply, please include what the sidebar here asks for: device model, Android version, any modifiers, and the exact step where something looked wrong plus what you expected.

Scope, so nobody is surprised: development prerelease, not stable. Linux and Android are tested; Windows portable is new and excluded from this test; macOS is not verified. End-to-end encrypted, optional relay that sees metadata but not file contents, no account and no analytics. No independent audit yet.

Source and build notes: {SITE}
```

### 4.5 r/AndroidClosedTesting

**Title:**

```
TEST FOR TEST – Peersus: open-source file transfer between Linux and Android (need 12+ testers for 14 days)
```

**Body:**

```
Hi all — I'm Alex, the developer of Peersus, an open-source file-transfer app for Linux and Android. I'm running a Google Play closed test and need testers who can stay opted in for 14 days.

How to join (same Google account everywhere):
1. Join the group: {TESTER_LINK}
2. Opt in as a tester: {TESTER_LINK}
3. Install from Play: {PLAY_APP_LINK}
4. Open the app once, then again on another day during the test.

Full transfer task, if you also have a Linux machine: pair the phone with the computer, send a small dummy file such as sample.txt, accept it on the phone, and check the saved copy. Android-only testers are still useful — install and open it, and tell me if anything in the first screen is unclear.

About the app: the phone accepts or declines each incoming file, pairing is separate from that permission, and transfers are end-to-end encrypted. An optional relay can carry encrypted traffic when no direct route works; it can see connection metadata, not the file contents. No account, no analytics.

Honest status: development prerelease, not stable. Linux and Android are tested; Windows portable is new and not part of this test; macOS is not verified. No independent security audit yet — please use a dummy file.

Test for test: I'll join your test, install, open it daily and stay opted in for 14 days. Leave your group and opt-in links in a comment and I'll reply when I've joined. If something fails, tell me the build, Android version and the step; no pairing codes or real file names.

Source and install notes: {SITE}
```

---

## 5. Reply playbook

| Incoming message | Answer |
|---|---|
| "How is this different from LocalSend?" | "LocalSend is LAN-first. Peersus pairs devices you keep and tries a direct encrypted connection; an optional relay helps only when no direct path exists. I'm not claiming to be first or faster — AlterSend already documents similar pairing-plus-internet behaviour." |
| "KDE Connect does this." | "It does, and it's good. Peersus is narrower: send a file, receiver accepts, remembered devices, no phone integration. If KDE Connect already fits you, keep it." |
| "Has it been audited?" | "No independent audit. Encryption is by design and the code is public, but until an audit exists I wouldn't trust it with sensitive files and I say so in the post." |
| "Does the relay see my files?" | "No. The relay can observe connection metadata and carry the already-encrypted stream. It cannot read the payload by design. You can disable relays; then reachability depends on both networks." |
| "Why isn't it on F-Droid / stable Play?" | "It's a development prerelease. Play is a closed test right now; F-Droid/Flathub are not done. I'd rather say that than ship a listing I can't support." |
| "Windows/macOS?" | "Windows has a new portable build that isn't part of this test and isn't verified for this outreach. macOS is not verified. I'm not claiming either." |
| "Did you use AI to build this?" | Answer from facts, not from a script: state exactly how the project is built and point at the public source. Never deny or minimise something verifiable in the repo. |
| Bug report | Thank, then ask: build/tag, Android or Linux version, exact step, expected vs. actual. Move reproducible issues to GitHub Issues; ask them to leave out pairing codes, QR images and file names. |
| "This is spam / another file app" | One short factual reply ("fair — here's the exact scope and the limits"), then stop. Do not argue a second time. |
| Harsh roast | Take the specific point, concede what is true, ask one clarifying question. Never defend the whole product against a criticism aimed at one sentence. |
| Mod removal notice | Read the stated rule, do not re-post. One modmail asking which rule and whether a corrected version is acceptable. Wait 7 days. |

### What NOT to do

- Do not post in **r/androidapps**, **r/InternetIsBeautiful**, **r/Apps**, **r/droidappshowcase** (tester requests are excluded), or **r/Android** this cycle.
- Do not cross-post the same body, or post in two communities on the same day.
- Do not ask for upvotes, comments, ratings, or "please install and leave 5 stars" — Play policy and Reddit rules both treat that as manipulation.
- Do not use alt accounts, "I found this app…" framing, or an unaffiliated-recommender voice.
- Do not call it "LocalSend over the internet", "faster", "safer", "first", or "stable".
- Do not promise dates for stable, F-Droid, Flathub, macOS or Windows support.
- Do not paste pairing codes, QR images, real filenames, IPs or logs into a public reply.
- Do not DM strangers from the thread; answer in the thread only.
- Do not edit a title to dodge a filter, and do not delete/repost after removal.
- Do not buy testers or run scripted opt-ins; Google checks whether testers actually used the app.

---

## 6. Pre-post checklist (per post, 2 minutes)

1. Open the canonical rules URL while signed in and compare it with this document; anything changed wins over this file.
2. Confirm the flair/tag this sub requires is applied.
3. Confirm `{TESTER_LINK}` and `{PLAY_APP_LINK}` work from a logged-out browser, and that one real tester completed group → opt-in → install.
4. Confirm the body contains no claim from the "do not say" list and no second community's link.
5. Confirm this subreddit has not been posted to in this campaign.

### Items still UNVERIFIED (recheck signed in)

- Karma/account-age thresholds for: alphaandbetausers, BetaTests, TestersCommunity, TestMyApp, AndroidClosedTesting, SideProject, IMadeThis, buildinpublic, roastmystartup, opensource.
- Exact rules text for r/buildinpublic and r/IMadeThis (sidebar only describes purpose).
- r/BetaTests link policy and whether it enforces its category tags by automod.
- r/AndroidClosedTesting written title rule (the `TEST FOR TEST` format is convention, not read policy).
- r/indiehackers weekday restriction for self-promotion (announced as intent in 2026-07-18, days never stated).
- Whether any of these subs run an undisclosed minimum-account-age automod — the only reliable test is one post from the real account and reading the removal reason.

### Source list

- Sidebar/metadata snapshots (read 2026-12-04): `https://arctic-shift.photon-reddit.com/api/subreddits/search?subreddit=<name>` for each of the 15 names above.
- Canonical rules pages for the same 15: `https://www.reddit.com/r/<name>/about/rules`.
- Moderator posts: `https://www.reddit.com/r/androidapps/comments/1tphf6p/`, `https://www.reddit.com/r/indiehackers/comments/1uzsfzy/`, `https://www.reddit.com/r/indiehackers/comments/1pj44es/`, `https://www.reddit.com/r/TestersCommunity/comments/1jk7mmx/`, `https://www.reddit.com/r/AndroidClosedTesting/comments/1ptyqc5/`.
- Internal dated notes: `docs/marketing/posting-calendar.md` (2026-12-03 checks), `docs/marketing/channels.md` (r/androidapps, r/droidappshowcase decisions).
- Secondary: `https://spacestationlabs.ai/subreddits/alphaandbetausers` (2026-10-04 volume/removal data).
