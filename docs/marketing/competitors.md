# Comparison notes: what the sources establish

Use these notes to check claims, not for competitive attack copy. The links are the projects' own descriptions, not an independent comparison or a promise that a feature works in every setup. Sources read **2026-12-03** unless noted. Recheck if naming another tool in public.

## LocalSend: the local-network reference

[LocalSend's upstream README](https://raw.githubusercontent.com/localsend/localsend/main/README.md) describes file and message sharing with nearby devices on the local network without needing the Internet, and lists downloads for more platforms than Peersus. This makes the familiar local handoff the bar for explaining Peersus, not an excuse to claim LocalSend is insecure or to assert what it cannot do outside its documented normal flow. Pairing is deliberately visible in Peersus, so the first-transfer instructions should explain why it happens, not pretend it adds no steps.

The repository's [positioning notes](../marketing.md#evidence-not-market-size-fiction) cite a LocalSend issue requesting interrupted-transfer resume. Catching an issue is useful for test design, but does not establish prevalence, a current competitor limitation or demand for Peersus. In [Peersus's own design](../architecture.md#transfers-and-relay-configuration) reconnecting resumes a file only when Continue interrupted transfers is on at both devices (off by default) and within its limits; do not imply more than that.

## AlterSend: the closest overlap

[AlterSend's upstream README](https://raw.githubusercontent.com/denislupookov/altersend/main/README.md) lists local and Internet transfers, remembered paired devices, no account, browser receiving, a relay fallback, and downloads for Linux, Android, Windows, macOS and iOS. Neither Internet reach nor remembering a device is exclusive to Peersus. Browser receiving and wider platform availability matter when selecting a tool; Peersus requires the app on both ends and does not have those platforms in its distributed preview. A more useful Peersus demonstration is how the receiver reviews a file and how the app separates optional extension grants from core transfer. That is a product choice, not a claim that AlterSend lacks consent or is less safe.

## Adjacent jobs

- [PairDrop](https://github.com/schlagmichdoch/PairDrop) documents browser transfers, persistent device pairing and temporary rooms. A no-install workflow is a real advantage for a one-off recipient. Do not say either that browser tools can't remember peers or that Peersus serves link-only recipients.
- [Syncthing](https://syncthing.net/) is for continuous folder synchronization. Peersus offers a discrete handoff that the receiver can choose to accept; it is not a synchronization or backup product.
- [KDE Connect](https://kdeconnect.kde.org/) is a broader device integration suite, with file/link sharing and other desktop/phone workflows. Don't match that feature list by counting optional or experimental Peersus extensions as shipped core functionality.

**Use this in outreach:** lead with the actual Linux-to-Android handoff, tell people who should skip the preview, and collect evidence about the first use. Do not quote stars as adoption, platform coverage as quality, or differences in transport or implementation language as security or speed measurements. The [quick comparison](competitors-matrix.md) is a job-selection aid, not a feature leaderboard.
