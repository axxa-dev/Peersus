# Documentation

Peersus sends files and text between devices, and only when the receiving side says yes. It is in open beta. Linux and Android have been tried on real devices; a build for another platform is not a promise that it runs well there.

## Start here

- [Architecture and ownership](architecture.md): workspace boundaries, commands, networking and extension execution.
- [Extension store](extension-store.md): package provenance, catalog verification and maintainer setup.
- [Application updates](app-update.md): how the application replaces itself, the key and channel it trusts, and what each platform does.
- [Privileged providers on Android](privileged-providers.md): Athena, then Shizuku, for what Android opens only to the shell; what uses which today.
- [API reference](api/README.md): local application control, plugin service messages and source contracts.
- [Development and verification](development.md): toolchain, build outputs and platform-specific checks.
- [Test strategy](qa-strategy.md): what each kind of test is evidence of, what the gate runs, what needs a device or a person, and the known gaps.
- [Engineering log](engineering-log.md): findings, fixes and measurements, each marked verified, fixed, open or unverified.
- [Go/No-Go evaluation](go-no-go.md): the 2026-11-15 assessment, with selected findings updated on 2026-11-17 and an addendum on 2026-11-21. It is not a verdict on the separate development prerelease.
- [macOS evaluation](macos-evaluation.md): source findings and a software-rendered window and ad-hoc `Peersus.app` observed in an Intel guest, not native-hardware acceptance.
- [Devices nearby](nearby-send.md): an opt-in Linux and Android experiment. With files on Send and no destination chosen, Send queues them for the sole eligible paired device held near with Receive open. A separate Receive-only offer path serves unpaired devices; Peers lists devices advertising that they are ready to pair.
- [Website preparation](website.md): static staging, catalog activation and publication boundaries.
- [Support](support.md): voluntary support and public acknowledgements.
- [Release-readiness evidence](release-readiness.md): historical checks, known limitations and unverified paths. Dates and the tested revision matter; earlier passing checks do not validate later changes.
- [iPhone roadmap](iphone-roadmap.md): what an iOS build needs, what blocks it today, the stages and the decisions it requires. A plan; nothing in it was built.

## Source of truth

The implementation, executable tests and package manifests define the current contract. This documentation distinguishes intended behavior from demonstrated behavior. The extension manifest and message types live in `crates/peersus-api`; user commands and snapshots live in `crates/peersus-core`; CLI syntax lives in `crates/peersus-app/src/cli.rs`.

Never put pairing invitations, device identities, relay tokens, signing material or private diagnostic captures in an issue or pull request. Use synthetic examples when reporting a problem.
