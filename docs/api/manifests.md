# Extension manifests

Authoritative definitions: `peersus-api/src/manifest.rs`, `contributions.rs`, `platform.rs` and `package.rs`. The portable manifest version and module execution ABI are both currently 1, but they are independent versioned contracts.

## Identity and declarations

A plugin does not choose its broker identity in the manifest. The host assigns it from the installed package/channel. Imports select a **named provider**, service and exact service version; another plugin exporting the same service cannot substitute for that provider.

The manifest describes:

| Field | Role |
| --- | --- |
| `manifest_version` | Portable schema version |
| `capabilities` | Capability names mapped to meaningful human descriptions |
| `imports` | Provider/service/version plus requested method/event names |
| `exports` | Service/version/description, consumers and method/event declarations |
| `contributions` | Declarative settings and actions for generic frontends |
| `files` | Optional explicit package file list |
| `program` | Optional program filename; defaults to `plugin` |
| `platforms` | Optional OS compatibility declaration; explicit empty lists are invalid |
| `execution` | Required executor kind and, for modules, ABI version |

Unknown fields are rejected by the typed manifest contract. Capability, export and member descriptions are bounded to 280 characters and must be meaningful nonblank text. `MAX_PARTICIPANTS`, `MAX_MEMBERS` and the validation routines define additional admission bounds; do not assume a deserialized manifest is already valid.

An export's consumer list and the user's grants are separate checks. An export with no consumers is private. Declaring an import or a capability never grants it. A platform declaration describes compatibility, not access to OS resources.

A paired bidirectional data receiver declares `receive-duplex` under the exact versioned service, includes `host` in `consumers`, and names a per-device capability on that method. This does not expose an ordinary `receive` method or an input visit. Guests separately import the [duplex, directory, and mount facilities](service-messages.md#filesystem-providers) they use and query their actual platform availability.

Import `peersus.directories.bind` to request the independent per-device permissions `host/directories.read` and `host/directories.write`. The caller-owned `choose` selects a directory at Off, and `set-level` asks the owner to apply a folder ceiling; any increase needs native approval. Neither call grants a device access. The owner intersects the stored level with the authenticated device's grants on offers and bindings, and enforces the current result on each operation. Write alone gives no access. A guest that mounts a provider imports `peersus.mounts.start` and, for remembered mounts, `resume`; these ask for the local `host/mounts.provide` permission. Paths, remembered decisions and device identities stay with the owner.

## Arranged-edge input

An extension that declares `contributions.input` supplies `source`, its per-device `capability`, and an explicit `edge_pressure` policy. Use `{"type":"off"}` or `{"type":"setting","id":"<setting-id>"}`. The latter must reference a global `number` from the same manifest with `min: 0`, `max` from 1 through 400, an in-range default, and exactly `"platforms":["linux"]` on the setting. This stays Linux-only even in a package installed on another platform. Unknown policies and invalid bindings are refused, not treated as Off. The number is the user's extra push in relative motion units; zero means no extra push. See [input forwarding](service-messages.md#one-extension-carries-input-between-devices).

## Public HTTPS settings

A single global toggle with `default: false` may declare `"public_read":{"origin":"https://example.org","root":"/public"}`. The extension imports `peersus.http` version 1 and restores the exact scope with `restore-read`. The host shows the destination and disclosure alongside the switch, checks the current agreement, and saves approval only when the person enables the switch. The effective setting is off without approval, including after removal or permission revocation. Older hosts refuse this manifest field rather than silently enabling access.

## Contextual actions

An action's `"input"` says what it works on; omitting it keeps the plain, no-input action.

A `"selected_file"` action does not set `needs_device`. Send offers it for exactly one staged file (a desktop path or a selection held by the platform) or, when no file is staged, for the text draft. It is not offered in global Settings. It can declare `"accepts":["image","video"]` to limit the classes it takes. The seven values are `image`, `audio`, `video`, `document`, `archive`, `text` and `other`. Omit `accepts` or pass `[]` for every class. An unknown or repeated value, `null`, and `accepts` on any other input mode are invalid. Send filters the actions by the staged file's class or by `text` for a draft. The owner enforces the same filter whichever client asked (the window, `peersus run-file`, local control). An action that is already running stays listed so that it can be cancelled.

The host tells a file's type from its first 8 KiB, read from the open file, and never from its name, extension or picker label. A known signature gives its MIME type; with none, a file that is valid UTF-8 text without control characters is `text/plain`; anything else is `application/octet-stream`. The class follows the MIME type: `image/*`, `audio/*` and `video/*` by their family; PDF, Office, OpenDocument, EPUB, RTF and PostScript are `document`; ZIP, tar, gzip, bzip2, xz, zstd, 7z, RAR and similar are `archive`; `text/*` (RTF aside), JSON, XML and the like are `text`; fonts, executables, databases and every unidentified file are `other`. This is a best-effort reading of a file's leading bytes, not a check that the file is well formed, and it grants nothing. For a file from a path, the host opens it once and the extension later receives that same open file, so the bytes that were read are the bytes it gets.

The declared action method receives these fields directly in its `args`:

```json
{"context":42,"kind":"file","class":"image","mime":"image/png"}
```

The extension redeems the caller-bound, single-use `context` through [`peersus.files.selected`](service-messages.md#file-selection-and-https-host-services). The invocation carries neither the path, a descriptor nor the contents.

For a staged text draft, the action receives `kind: "file"`, `class: "text"` and `mime: "text/plain"`. Redeeming the context returns a file named `text.txt` containing the exact UTF-8 bytes of the draft, without trimming or adding a newline. The owner takes the bytes from the current draft, not from the client, and keeps them in memory. Both file and shared-text destinations can be offered for the same draft; the permissions to redeem a file and authorize an upload are unchanged.

A `"shared_text"` action requires `needs_device: true` and the extension's `peers.send` grant for the chosen paired device. It works on the current Send draft, never on the clipboard. Its method receives:

```json
{"context":43,"peer":"device-alias","kind":"text","link":true}
```

`kind:"text"` is itself the class: a text has no `class` or `mime` field. `link` is true only when the whole trimmed draft is one valid absolute HTTP(S) address, by the same rule as the Open button of a received text. The text itself is not in the arguments: redeem the `context` through `peersus.clipboard.selected`, which needs its own `clipboard.read` grant.

## Suggested chords

An action may carry `"chord"`, the keys its extension suggests for it, as one text: the modifiers `ctrl`, `alt`, `shift`, `super` in that order, each at most once, then one key, joined by `+` and in lower case (`"ctrl+alt+1"`). The key is a letter `a`–`z`, a digit `0`–`9`, `f1`–`f12`, or one of `enter`, `space`, `tab`, `escape`, `up`, `down`, `left`, `right`, `home`, `end`, `delete`. A chord holds `ctrl`, `alt` or `super`, so it is never something typed; any other spelling is refused with the manifest. Only an action a key can run as it is may suggest one: no `input`, not `destructive`; and one manifest does not suggest one chord twice. An application built before the field existed refuses a manifest that has it, like any field it does not know. When the extension is newly installed, the application binds each suggested chord of an action that needs no device (`settings.bindings`, see [local control](local-control.md#key-bindings-desktop)) if the key is free; a key something else holds stays with it, so an extension never takes a key from anything. An update binds nothing new, keeping what the person made of the bindings; removing the extension drops them.

An action may also carry `"help"`: what it does exactly, one line of at most 280 characters, shown under its label on the Binds page (a long one scrolls inside a short box). It is optional; an action without it shows its label alone.

## Execution

Every `plugin.json` or `plugin.toml` must explicitly declare `execution`. A missing declaration is
refused at discovery, installation and submission; no executor is inferred from the program or its
file name. For a standalone executable, declare `{"kind":"process"}` in JSON or
`execution = { kind = "process" }` in TOML. It does not take an `abi` field.

The `execution.kind` values use **snake_case**, unlike the kebab-case service-message variants:

```json
{"kind":"native_library","abi":1}
```

```json
{"kind":"wasm","abi":1}
```

### Support tiers

| Tier | Kind | Status | What is guaranteed |
|---|---|---|---|
| 1 | `wasm` | **Official and recommended.** The store refuses a submission without WASM builds for Linux, Android and macOS. | Same module on every platform; isolated interpreter with no files, network, processes or OS calls of its own; only the brokered services the user granted; bounded memory and fuel; a crash ends only that worker. |
| 2 | `native_library` | Optional second choice, **not recommended**. The reviewed `.so` can accompany a release for manual installation; the store never installs it. | Crash isolation only: a separate helper loads it with the application's OS privileges. The native archive builder packages ELF for Linux and Android only, one build per OS and architecture. |
| 3 | `process` | An optional standalone executable, **not recommended and unsupported**. A reviewed archive may accompany a release, but the store never installs it. | Where the host can launch it, it starts, supervises and stops an arbitrary program with the application user's privileges. Behaviour, portability and safety are the author's responsibility. The submission validator accepts Linux/Android ELF only. |

Why WASM: one portable module is the same bytes on Linux, Android and macOS, so behaviour does not drift between per-OS native builds, and the host can admit it on a new platform without a new compiler toolchain. Its only reach outside itself is the brokered service contract, so a capability the user did not grant does not exist for it. A native library or process can read files, open sockets and call the OS directly, whatever its manifest says; the host can only crash-isolate it, not confine it.

Platform scope: the host has WASM execution paths for Linux and Android, limited macOS development support, and a Windows implementation path, not a promise of Windows product support. On Windows, each connection to a worker uses loopback TCP and must supply its 256-bit bootstrap token; named pipes do not support the half-close used for data exchanges. Plugin folders rely on the user's profile access list and reject links and junctions. Workers are assigned to a job object that ends its processes when closed. `peersus.input` replays through the shared pointer and keyboard on Windows (SendInput) and macOS (Quartz events, which require the person's Accessibility permission). Neither adapter provides a device's own pointer. `peersus.displays` reports local monitors enumerated on Linux and Windows; on macOS no local displays are enumerated for arrangement. An extension reaches a system only if its manifest's `platforms` lists it (or omits `platforms`).

Store submissions must provide WASM for Linux, Android and macOS; Windows WASM may also be included. Neither native alternative is mandatory, and a submission may include either one without the other. Each optional archive must still pass binary, embedded identity and digest checks and independent review. Building an archive does not grant permission to install or run it.

## File ownership

A program name is one plain ASCII filename, up to 64 bytes, not a path, hidden filename, option or manifest filename. The host still validates its existence, ownership and execution suitability.

When `files` is present, it lists additional installed files; the manifest and program are already included. The maximum list length is 512. Paths must remain inside the package; traversal, backslashes, control characters and ambiguous spellings are refused. A package must not contain two competing manifest files. Without the optional list, legacy package installation takes the whole package subject to installer checks. Store validation has additional stricter packaging rules.

## Package metadata

Human metadata lives in a separate `package` block in the manifest file. The parser removes and validates it before deserializing the capability/service manifest. It cannot confer privileges or change participant identity.

Package versions are three unsigned decimal components (`major.minor.patch`), without leading zeroes, prerelease or build suffixes. A newer version compares those numeric components. Names are limited to 80 characters, descriptions to 1000 and changelog text to 4000. An optional public link must be plain HTTPS without credentials, query or fragment. Store packages additionally require author/link metadata and an embedded identity record that matches the manifest and signed catalog.

## Licence and notice (required)

The `agreements` field carries what a person reads and accepts before the extension may be
installed: at least one `licence` page and one `notice` page. It is optional in the type so an
older manifest still parses, but a package without it is not offered for new installation and
cannot be installed; the store's tooling refuses it. An already-installed legacy package can
remain installed, but `extension.tos.accepted` returns false for it.
`cargo xtask check-manifest <package-folder>` runs the application's own check;
`crates/peersus-api/src/agreement.rs` defines the page kinds, blocks, counts and text limits.

```json
"agreements": {
  "pages": [
    {"kind": "licence", "title": "Apache License 2.0",
     "explains": "This extension is licensed under Apache-2.0: you may use, copy, change and share it.",
     "changes": "Accepting lets the application install and run this extension; it grants no extra rights.",
     "spdx": "Apache-2.0",
     "links": [{"label": "Licence text", "url": "https://www.apache.org/licenses/LICENSE-2.0"}]},
    {"kind": "notice", "title": "What this extension does",
     "explains": "What it does, what it uses and who made what it uses, in plain words.",
     "changes": "What changes for the person, their files and their devices once they accept."}
  ]
}
```

The same block as TOML:

```toml
[[agreements.pages]]
kind = "licence"
title = "Apache License 2.0"
explains = "This extension is licensed under Apache-2.0: you may use, copy, change and share it."
changes = "Accepting lets the application install and run this extension; it grants no extra rights."
spdx = "Apache-2.0"
[[agreements.pages.links]]
label = "Licence text"
url = "https://www.apache.org/licenses/LICENSE-2.0"

[[agreements.pages]]
kind = "notice"
title = "What this extension does"
explains = "What it does, what it uses and who made what it uses, in plain words."
changes = "What changes for the person, their files and their devices once they accept."
```

A licence page names an SPDX expression and at least one `https` link to the full text. The
application draws the agreement overlay at a fixed size with `Cancel` at the far left and
`Accept` at the right of the last page; an extension cannot place, size, press or hide those
buttons. It learns of its own agreement only `extension.tos.accepted` — service `peersus.extension`, method `tos`,
answer `{"accepted": true|false}` — true when this user accepted exactly the agreement installed
now. Acceptance is per user and is asked again when any word of the agreement changes. A second
boolean belongs to the person and not to the extension: `extension.tos.outside_store` — same service,
method `outside_store`, answer `{"accepted": true|false}` — true once this user accepted the
application's own warning about installing an extension from outside the store. That warning is
accepted once by the person, before the file is chosen (or at its first step, where a package was
chosen another way), and is not shown again for the next extension; each extension's licence and
notice are a separate agreement and are read for each. An extension cannot change either answer.


Use the real bundled manifests as complete examples. A partial JSON excerpt in this reference is not an installable manifest. Follow [the store contract](../extension-store.md) for archive and provenance requirements, and [service messages](service-messages.md) for runtime operations.
