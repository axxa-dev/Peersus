# Development and verification

## Reproducible entry points

The toolchain is pinned in `rust-toolchain.toml`; `Cargo.toml` declares the minimum supported Rust version separately. CI reads the toolchain file rather than choosing a moving stable channel. Keep the lockfile when reproducing a failure.

| Command | What it checks or creates |
| --- | --- |
| `cargo xtask fmt` | Workspace and canvas guest template rustfmt checks |
| `cargo xtask metadata` | Generated docs, module-cycle checks, AppStream/desktop metadata and Python tooling tests |
| `cargo xtask check` | Desktop workspace and all-target compilation, without lints: the quick check while writing. Not part of the gate, because `clippy` compiles the same targets and stops on the same errors |
| `cargo xtask clippy` | Desktop workspace/all-target linting, warnings denied |
| `cargo xtask test` | Build the hello and canvas guests; run the desktop workspace (including Xen screens), demo and probe tests and isolated owner tests with `cargo-nextest`, plus workspace documentation tests with `cargo test --doc`. Its two halves, `test-workspace` and `test-features`, also run apart |
| `cargo xtask audit` | Dependency advisory audit, warnings denied |
| `cargo xtask gate` | `fmt`, `metadata`, `clippy`, `test` and `audit` in that order, stopping on failure |
| `cargo xtask build` | Release desktop programs and, on Unix, the C native-library helper; rejects development diagnostics at compile time; no extension |
| `cargo xtask native-host` | C native-library helper only; refuses on non-Unix systems |
| `cargo xtask dev` | Desktop programs and, on Unix, the C native-library helper in the development profile, with development diagnostics; no extension |
| `cargo xtask android-dev` | Optimized community native libraries and Gradle-signed debuggable APK; no deployment |
| `cargo xtask android-release-apks` | Signed community APKs for publication: normal and debuggable for each ABI; requires the app signing key and its lineage; no deployment |
| `cargo xtask android` | Android release libraries, both flavors, unsigned packages and inspection |
| `cargo xtask upload-wasm` | Opt-in Upload-specific checks, including a worker test with synthetic host replies, before packaging a manual development archive; not a submission recipe, upload or installation |
| `cargo xtask flatpak` | Local unsigned Flatpak bundle/repository from source |


### Root shell helpers

The root helpers reuse these tasks rather than maintaining another build implementation. `scripts/build_layout.py` supplies the shared directory and target selection; explicit `CARGO_TARGET_DIR` and `CARGO_BUILD_TARGET` overrides are preserved. Helpers work from another current directory:

| Helper | Purpose |
| --- | --- |
| `./dev.sh desktop` | Desktop development build with its sibling helpers; no extension is built or installed |
| `./dev.sh android` | Optimized Rust Android libraries for both ABIs, packaged as a debuggable community APK |
| `./dev.sh desktop --out DIR` | Stage an optimized desktop build in a new directory without installing |
| `./dev.sh deploy msi hp [--stage DIR] [--check]` | Verify and install the desktop build without starting or stopping anything; `--check` leaves the installation unchanged |
| `./dev.sh deploy msi hp nx rog` | Build and stage optimized desktop development programs, build the debug APK and the selected devices' installed extensions, then install and verify the app, restart it, and update only changed installed extensions |
| `./build.sh` / `./build.sh desktop` | Release desktop build; defaults Cargo output to `target/ui/` |
| `./build.sh android` | Existing unsigned Android release-preparation task; defaults Cargo output to `target/android/` |
| `./check.sh` | Full strict gate, including the advisory audit; defaults Cargo output to `target/ui/` |
| `./check.sh fmt` / `metadata` / `check` / `clippy` / `test` / `audit` | Run just that existing gate |
| `./store-demo.sh` | Build and open the real desktop UI with a fresh, isolated owner and the public signed test catalog |
| `./website.sh` / `./website.sh --empty-store` | Offline, loopback-only website preview with labelled store fixtures or the normal empty store |

All helpers run builds directly on the host, support `--help` and install no prerequisites. `dev.sh deploy` uses `cargo xtask dev-deploy` for the optimized desktop build unless it reuses a stage. For phones it uses the Android development build tasks and takes the APK just produced, not an older one. Cargo outputs must not be older than their dep-info inputs.

Desktop-only deploy checks the staged programs' glibc requirements and runs the staged installer's `install --check` on every selected desktop before installing on any. If a target's glibc is too old, build on a host whose C library is no newer than the target's and stage again. The remote check uploads the binaries to temporary staging and removes them afterward; it does not write to the installation. Install mode verifies the installed programs, menu entry and icon. For combined deploys, offline targets are reported and the remaining targets continue. Android deduplicates ADB transports, checks the APK signer, uses replace-install and verifies the installed APK. Deploy never uninstalls an application or clears data. VMs are for tests only, never deployment targets.

For desktops, use `--restart` to opt into the combined app restart and extension update; a deploy that includes phones already uses that flow. `--app-only` keeps the restart but skips extension work. This flow checks the login unit, current owner and graphical launch environment before installing. It restarts a current active login service or opens a window with the installed launcher, then checks the new executable and control socket. Deploy never writes login units. See [extension deployment](#sandboxed-upload-extension) for consent flags.

For selected extension updates, the owner privately unpacks the staged archive before showing it. At confirmation it compares that reviewed manifest against the sound predecessor it already registered, and keeps only current grants whose declaration is unchanged, using the same comparison as a Store update. A refused or changed-on-disk predecessor keeps nothing; the result says so and names the dropped grants. The script provides no declaration, fingerprint or grant evidence. A forgotten and re-paired device never inherits its old grant. The replacement still needs its own agreement and outside-Store consent. Normal in-app review follows the ordinary manual replacement rule.

Development packaging uses Gradle's existing local debug signer; release packaging remains unsigned. None of these commands commits, pushes, publishes a release or deploys the website. The store launcher stops only its own processes when its window closes or it receives an interrupt; it leaves its disposable data under `target/store-demo/`. See [the demo scope and extension submission flow](extension-store.md#a-local-store-ux-demonstration).

### Explicit repository publication

**Signed source snapshot.** `python3 scripts/deploy.py dev` reads remote refs and prints a plan. Without `--publish` it does not stage files, create commits or tags, or write remote refs. Use a clean committed source checkout and run the quality gates before publication; this helper does not build or upload binaries.

Before the first stable `vMAJOR.MINOR.PATCH` tag, `python3 scripts/deploy.py dev --publish` replaces `main` with one signed root commit containing the committed `HEAD` tree. In the same atomic push, with exact leases on every ref, the previous tip becomes `backup/main-<old-short-sha>` (the first seven characters) and every older backup (`backup/main-<sha7>`, and the earlier unprefixed `main-<sha7>`) is deleted, so only the newest backup remains. The helper reads back the refs and fails if an older backup survived. Tags such as `v<version>-dev.<build>` and `v<version>-pre.<build>` do not end this snapshot mode.

**Never replace `main` with a fresh root while an open pull request targets it.** That replacement permanently closes every open PR based on `main`; push a fix to the PR's own branch instead. Before replacing an existing branch with a fresh root, `scripts/deploy.py` refuses to publish if an open PR targets it or if the lookup fails. The `main` scope of `scripts/sync-github.py` uses the same publication helper and guard.

After a stable tag exists, development publication defaults to `dev` and refuses to overwrite `main`; `--target BRANCH` chooses another development branch. Existing signing configuration is reused with explicit signature verification; signing failure never falls back to unsigned commits. The caller's branch, index, working tree and untracked files are left untouched. The helper also has a `release --version` mode that can create a signed source commit and tag matching the committed workspace version. That is a code capability, not authorization to use it: [project policy](../AGENTS.md#fluxul-git) reserves tags and releases to CI. It is not the binary prerelease route.

`python3 scripts/sync-github.py` plans the same source publication (`main` before the first stable tag), updates to extension submission branches, and a fast-forward of the local `languages` branch. It can fetch remote commits to compare them while planning, but writes no remote refs without `--publish`. It selects existing remote `submission/<id>-<date>` branches with matching working copies in `plugins/peersus-<id>/`; use the branch of the open submission, since the script matches refs rather than checking PR state for those branches. Source changes become a signed commit limited to that extension's directory, excluding build output; linked or credential-like source files are refused. `languages` must have a clean checkout and continue the remote branch. `--only main|extensions|languages` limits the scope and `--message <id>="…"` sets a submission commit's message. Every pushed ref is leased and read back; an unchanged tree needs no snapshot. Review the plan before adding `--publish`. A rejected lease or atomic push is not permission to force an update; after an uncertain network outcome, inspect the actual remote refs before retrying.

**Unsigned artifact preparation.** The manually dispatched [artifact workflow](../.github/workflows/artifacts.yml) prepares one selected output: Linux staging, Android release APKs and bundles for both flavors, Flatpak or AppImage. The AppImage choice requires the runtime's published SHA-256. The workflow uploads unsigned outputs as a run artifact for review, not as a GitHub release.

**Signed binary release.** Two workflows, both run only by hand from `main` in the project repository:

1. **[Release build](../.github/workflows/release.yml)** builds and signs, and publishes nothing. Linux, Android, Windows, the Google Play bundle, Flatpak and macOS are separate jobs with a checkbox each, and each Android library is compiled on a machine of its own. One that fails leaves the others alone; **Re-run failed jobs** repeats only that one. The files are kept 14 days.
2. **[Release deployment](../.github/workflows/release-deploy.yml)** takes the channel and number of a release build and sends it to the destinations ticked: GitHub release, Google Play, Microsoft Store. It builds nothing. Google Play and the Microsoft Store need only their own file, so they can go while the rest still builds; a GitHub release waits for the whole build. Each destination is its own job, so a refused Google Play upload stops only Google Play, and **Re-run failed jobs** repeats only that one. GitHub and Google Play are ticked by default; with nothing ticked it only lists what the build holds. Each destination waits for approval in the `application-release-publication` environment. Publishing a `dev` release then removes the older `dev` releases and their tags (`scripts/prune-dev-releases.py`); `pre` and `stable` ones stay.

Repeating a deployment publishes nothing twice. Google Play is left alone on every track that already holds the build, also when it was uploaded by hand; an older build, or another bundle of the same number, never replaces what is there. A published GitHub release is never changed, so repeat a failed Flatpak or macOS job of the build before deploying it to GitHub: the application refuses a release while one of its files is still uploading.

For the release build, choose `dev`, `pre` or `stable` and a build number greater than every tagged build across the channels. The tag is `v<version>-<channel>.<build>`. The channel's signed `SHA256SUMS` covers the Linux and Windows x86_64 program archives, the x86_64 AppImage (its runtime digest is pinned or supplied at dispatch) and four community APKs: `peersus-<version>-<channel>.<build>-android-<arch>.apk` and `peersus-<version>-<channel>.<build>-android-<arch>-debug.apk`, with `<arch>` equal to `aarch64` or `x86_64`. Use the unsuffixed APK for normal installs and store submissions; `-debug` is only for testers who need Android debugging.

A GitHub release needs the signed list, which exists only when Linux, Android and Windows were all built. The Flatpak bundle and the experimental macOS zips are outside it and carry GitHub build provenance (`gh attestation verify FILE --repo axxa-dev/Peersus`); a release can go out without them. Google Play receives the bundle on the `internal` and `alpha` testing tracks, and on open testing (`beta`) when that is ticked as well; production stays a manual promotion. Neither workflow replaces `main` or deploys the website. See [Application updates](app-update.md#the-development-release-workflow) for channel trust and package compatibility.


The metadata gate needs `appstreamcli` and `desktop-file-validate`. The audit gate needs `cargo-audit` and the test gate needs `cargo-nextest` (the CI workflow pins both versions). Linux rendering builds need the compiler and graphics prerequisites listed by `scripts/install-linux-deps.sh`. Never assume a missing validator means the metadata passed.

The test gate builds both generic SDK guests (hello and canvas), then makes three `cargo nextest run` invocations. Each test runs in a process of its own, so a test cannot lean on what another left in the process. Documentation tests of the desktop workspace run after the first, with `cargo test --doc`:

1. The desktop workspace, excluding `peersus-ui-android`. The Xen window and its scene, input and raster tests are part of the ordinary `peersus-ui` build. Native Android ABI coverage is separate.
2. The `peersus-ui` library with `--features demo --lib -- demo:: probe::`. This covers the synthetic fixtures and timing helpers without replacing the ordinary desktop binary. The check and Clippy tasks also compile the demo examples.
3. `peersus-app` with `test-plugin,test-identity`, covering plugin processes, Store fixtures and an owner with an in-memory identity. It uses `<Cargo target dir>/test-identity/` so it cannot replace the ordinary desktop executable. Ordinary development and release builds do not enable test identity.

A bare `cargo test --workspace` is not equivalent to the test gate.

## Output directories

The desktop executable is `peersus-ui`. Run `./dev.sh desktop` for a development build with the owner and helpers beside the window, then start `"$(python3 scripts/build_layout.py desktop --artifacts debug)/peersus"` on a graphical desktop. The launcher finds its sibling `peersus-ui`. To compile only the window, use `cargo build --locked -p peersus-ui`; this does not stage the owner or its helpers. The same [Xen interface](architecture.md#the-shared-xen-window) is compiled into the Android library.

Desktop helpers use `CARGO_TARGET_DIR=target/ui` and select the native Rust target explicitly, so Cargo supplies `target/ui/<rust-target-triple>/debug/` or `release/`. This uses Cargo's own grouping, not hand-written names such as `linux-x64`. Development and release programs each keep their matching helpers beside them. The same resolver is used by the store launcher; Linux staging honors the configured target and never silently falls back to stale flat-directory binaries.

Desktop deploy builds use a `dev-deploy/` child of the selected Cargo target directory (by default `target/ui/dev-deploy/<rust-target-triple>/release/`). This keeps their diagnostics-enabled programs out of the output directory used for release staging.

Android compilation already uses Cargo's target grouping: `target/android/{aarch64-linux-android,x86_64-linux-android}/release/`. Gradle inputs remain `target/android/jniLibs/{play,community}/<abi>/`; Gradle cache/intermediates/raw packages stay under `target/android/gradle/`. The ready-to-install community development APK is copied to `target/distribution/android/community/debug/app-community-debug.apk` only after packaging and the JVM transport checks pass. `dev.sh deploy` builds its own APK rather than accepting a path to an existing APK.

Bare Cargo retains its normal `target/<profile>/` behavior when no build environment is selected. For a helper-compatible staging shell, select the same environment first. No command migrates or removes older caches. Target directory names do not imply that Windows/macOS cross-compilation or packaging has been implemented.

Staging is deliberately fresh-output-only:

```sh
build_environment="$(python3 scripts/build_layout.py desktop)"
eval "$build_environment"
cargo xtask build
python3 scripts/stage-linux.py
```

If the default staging directory already exists, keep it: use `python3 scripts/stage-linux.py --out NEW_DIRECTORY` for a product build or `./dev.sh desktop --out NEW_DIRECTORY` for an optimized development build. A desktop-only deploy can reuse either with `--stage`.

### Installing for one user (Linux)

`peersus install [--prefix DIR] [--check]` installs the seven adjacent programs under `<prefix>/lib/peersus/`, reads them back byte for byte and publishes `<prefix>/bin/peersus` as a relative symlink. With the default prefix (`~/.local`), the menu entry, icon and AppStream metadata go under an absolute `XDG_DATA_HOME` or fall back to `~/.local/share`; an explicit prefix keeps these files under `<prefix>/share`. The launcher uses an absolute `Exec` path and preserves `%u` for store links. The installer refuses to overwrite an unrelated menu entry, verifies its installed files and starts or stops nothing. `--check` performs the same preflight without installing. Signed archives retain their verified sums and signature for [repair](app-update.md#putting-damaged-programs-back). AppImage, Flatpak and Nix use their own launchers.

A first installation on a machine without Peersus is `site/install.sh`, served as `https://peersus.axxa.dev/install.sh` (`curl -fsSL … | sh`). It downloads the newest development release's `SHA256SUMS` and `SHA256SUMS.sig` that the site stages beside itself (see [application updates](app-update.md#a-release)), verifies the signature with the development channel's public key written in it (`openssl` 3), takes the one `peersus-<version>-<channel>.<build>-linux-<arch>.tar.gz` line, downloads that archive from the release `v<version>-<channel>.<build>`, checks it with `sha256sum -c`, unpacks it in a temporary folder and runs its `peersus install`. Nothing runs before every check holds.

`peersus` opens the adjacent window (including when given a supported store link). Use `peersus owner` for a headless session, or put optional preference flags before `owner`, for example `peersus --background owner`. The window starts `peersus owner` without a preference override. An unavailable Linux display is an error, not an implicit owner start.

On Linux/glibc, early window startup re-executes itself once with `MALLOC_MMAP_THRESHOLD_=4194304` if that variable is unset or empty. The default is set in the process's starting environment so it remains visible to the memory gate. Explicit values, including 4 MiB, are preserved. Only the window that applied the default marks its window-started owner; the two WASM hosts drop the injected default but keep a person's override. Native and standalone workers keep the inherited setting. An independently started owner receives no application default. An exec failure prints one warning and continues. Other platforms do not perform this re-exec. [E-156](engineering-log.md#e-156--extension-canvases-owner-memory-regression) measured 68.5–69.6 MiB window RSS after closing a canvas with the 4 MiB setting, versus 104.1 MiB with glibc defaults; measure again on the new startup path.

There is no cleanup of names left in `<prefix>/bin` by older layouts: they were development layouts only.

The window announces the application id `dev.axxa.Peersus` (`peersus_ui::APPLICATION_ID`): the Wayland application id and the X11 class. A desktop matches a window to its entry, and so to its name and icon, by that id; the entry is named by it and carries it as `StartupWMClass`, and a test holds the three together. A window with another id is shown by the dock as an unknown application with no icon, whatever is installed.

### The macOS bundle

`scripts/stage-macos.py` makes `Peersus.app` on a Mac, from the programs built there, into `<target>/distribution/macos/`. It is what a person opens: one icon, the name in the menu bar, the window and the owner with its helpers side by side in `Contents/MacOS` (the window starts the owner that lies next to it). It runs with macOS's own `sips`, `iconutil` and `codesign` and refuses without them.

```sh
cargo xtask build                # the six bundled programs, release
python3 scripts/stage-macos.py   # ordinary bundle; no renderer environment variable
```

What it is not: a release. The signature is ad hoc (no Developer ID), nothing is notarized, and there is no disk image. On macOS `xtask` leaves out the explicit `-pie` and ELF `-z` linker flags for the C helper. The bundle carries all six programs: the window, owner, both WASM hosts, native helper and fetcher. The script refuses if any is missing; the Linux crash capture helper is not bundled. The native helper carries no embedded `Info.plist` of its own, unlike the Rust programs. `--environment` writes `LSEnvironment`, which macOS applies only when the bundle is opened as an application (Finder, Dock, `open`), not when the program inside is run by hand. `--profile debug` stages a development build.

The release workflow builds the same bundle in `.github/workflows/macos.yml`, once for each processor (`macos-15` for Apple silicon, `macos-15-intel` for Intel), and attaches it as `peersus-<version>-<channel>.<build>-macos-<aarch64|x86_64>.zip` (made with `ditto`, so the ad hoc signature survives). The zip is outside the signed update list, which the application reads and which takes only the kinds of file it knows, and carries GitHub build provenance instead, as the Flatpak bundle does. It is experimental: a failed macOS job leaves the zips out and does not hold the release back. Peersus does not replace itself on macOS; a person downloads the next zip.

### The Windows MSIX

`packaging/windows/pack-msix.ps1` packs the five Windows programs (the window, owner, both WASM hosts and fetcher) into one MSIX with the Windows SDK's `makeappx`: `AppxManifest.xml` with its identity, publisher and version (`0.1.<build>.0`) filled, and the logos in `packaging/windows/assets/`. The package starts `peersus-ui.exe`, puts the command line on `PATH` as `peersus` (an execution alias: a packaged program cannot be started by its path) and asks for full trust and both network client/server capabilities.

```powershell
pack-msix.ps1 -Programs <folder with the .exe files> -Output peersus.msix -Build <number>        # test identity, unsigned
pack-msix.ps1 ... -Certificate test.pfx -CertificatePassword <password>                         # signed for a test machine
pack-msix.ps1 ... -Identity <name> -Publisher <CN=…> -PublisherDisplay <name>                    # Store upload, unsigned
```

The Windows workflow packs it as the `windows-msix` artifact only when the repository variables `MSIX_IDENTITY` and `MSIX_PUBLISHER` (and optionally `MSIX_PUBLISHER_DISPLAY`) hold the identity Partner Center reserved; the Store signs what it accepts. A test package installs only where its signing certificate is trusted (`Cert:\LocalMachine\TrustedPeople`), and `Add-AppxPackage` must run in the signed-in user's session: over SSH it fails with `0x80070005`. Starting at sign-in (the per-user service) has not been tried from the package.

**What a system monitor shows for each program.** On Linux, the AppStream file (`packaging/linux/…metainfo.xml`) describes each shipped program. On Windows, the version resource identifies each Rust `.exe` to Task Manager. On macOS, the Rust helper binaries embed an `Info.plist` for their code-signing identifiers (`.core`, `.wasm-host`, `.wasm-canvas-host`, `.store-fetch`); the window uses the bundle's identity. `build-support/program_identity.rs` supplies those resources and uses `PEERSUS_BUILD_NUMBER` for the fourth Windows version component. The GNU Windows toolchain gets no resource.

The desktop owner selects `peersus-wasm-canvas-host`, which links the renderer (`peersus-render`), when a WASM extension declares a version-1 `host` import for `peersus.canvas/open`, `peersus.pictures/decode` or `peersus.audio/decode`. Otherwise it uses `peersus-wasm-host`, which links no renderer. Both executables use the same interpreter and transport; neither runs inside the owner or window.

### Graphics renderer

The root manifest supplies `xen` (package `xen-ui`), `xen-kit`, `xen-vector`, `xen-fonts` and `xen-lend` from crates.io, each pinned with `=` to the same development pre-release (`0.1.0-dev.N`): any two pre-releases of the [engine](https://github.com/axxa-dev/Xen) may differ in API, so moving to another `N` is a deliberate change made together with the engine's migration notes. They are ordinary dependencies of `peersus-ui`; no copy of the engine is kept in this repository, and a build never reads a sibling checkout. An engine change is made in the engine's repository, published there, and only then adopted here by changing the one version.

Nothing links Skia. The extension canvas helper draws with `peersus-render` on Xen's CPU canvas (`xen-draw`, Rust only), so desktop and Android builds have no C++ graphics source build.

In **Settings → Appearance → Graphics renderer**, read **In use now** separately from **Saved preference**. The first is Xen's current backend; the second comes from the owner's snapshot. A change requests a settings patch. When the snapshot changes, the main window asks Xen to apply it on a draw; Xen can reuse the renderer or reattach its surface. Check the reported backend and failure messages rather than assuming a saved choice took effect. Reopening the window also reads the saved choice.

**Automatic** starts with Metal on macOS. On every platform it then tries Vulkan, then OpenGL (labelled OpenGL ES on Android), then the software rasterizer. It rejects GPU adapters identified as software. On Linux, a system with no graphics device a program can render on (no `/dev/dri/renderD*`, `/dev/nvidiactl` or `/dev/dxg`: a virtual machine, a server, a CI runner) goes straight to the software rasterizer, because probing there finds only Mesa's CPU drivers, which Automatic rejects but which stay loaded in the process (measured: 76 MB of window memory against 31 MB). A manual preference starts at the selected backend, permits a software adapter and tries only later entries if necessary: OpenGL can fall back to Software, never to Vulkan. On macOS, OpenGL is not compiled in and Vulkan needs a separate loader and driver such as MoltenVK. There is no renderer environment override. A GPU API name alone does not establish hardware acceleration. See the selection policy (`src/renderer.rs`) and the window host (`src/host.rs`) in the `xen-ui` package.

**Android renderer resize checks:** Read **In use now** in **Settings → Appearance → Graphics renderer** before testing; **Automatic** is a preference, not proof that Vulkan started. With Vulkan active, rotate portrait → landscape in both directions → portrait. Enter split screen, move its divider, and exit; on hardware that supports it, fold and unfold or resize the window. Lock and unlock in landscape. The UI should fill the available window with undistorted text, retain the current page, and respond to taps where controls are drawn. A successful native-library build does not verify these checks.

On desktop, **Compare renderers** runs a disposable window for each exact backend, starting with the active one. Each child draws synthetic transfer history, checks the warm-up scene for a coloured swatch, skips 12 warm-up frames and records 72 intervals between Xen frame completions, main-thread CPU as a share of one core and process resident memory. It does not read pixels back from the display. Each child has an eight-second deadline; cancelled or unavailable runs are not scores. No owner, extension or real file participates. Results are local to the comparison; they are not a device-wide recommendation. This control is not offered on Android.

For a single sample on a disposable Linux display, run `xvfb-run -a env -u WAYLAND_DISPLAY -u WAYLAND_SOCKET timeout 8s path/to/peersus-ui --renderer-sample Software`. The other accepted backend names are `Vulkan` and `OpenGL`. The worker emits JSON with a reading or a failure; it cannot report a fallback as the requested backend.

## Extension execution by distribution

This is the application's distribution policy. Do not describe all Android builds as WASM-only, and do not treat the Google Play restriction as a desktop restriction.

| Application distribution | External extension formats |
| --- | --- |
| Android from Google Play | **WASM only**, through the interpreter; no downloaded native `.so`, external process, DEX or JAR execution |
| Android APK from any other store or direct distribution | **Native `.so` and WASM** in the community flavor; no standalone `process` packages |
| Linux and macOS desktop | **WASM and native libraries** via the stock Unix helper. Standalone executables can run manually but are not a supported extension tier. |
| Windows desktop | **WASM**; the desktop launcher can run standalone executables as on other desktop platforms, but they are not a supported extension tier. The stock build does not supply a native-library helper. |

The source of an Android download is not detected at runtime to grant extra privileges: the Play and external/community build flavors enforce their own execution policy. Every non-Play distribution must use the external/community flavor when providing the native-extension contract; changing a store name must not silently remove `.so` support or enable native code in a Play build.

This is not the [public store submission matrix](extension-store.md#what-a-package-must-be). That requires
WASM for Linux, Android and macOS; Windows WASM is optional. WASM is the only Store install format. Native
ELF libraries and standalone executables are optional manual-install alternatives, not recommended; process
extensions are unsupported. The project requires [more forms for its own extensions](#checking-first-party-extension-recipes).

Keep format support separate from verified platform readiness. The outstanding OS-specific implementation and acceptance checks are recorded in [release readiness](release-readiness.md); this contract is not evidence that every desktop OS has passed end-to-end testing. Native process/library separation does not by itself provide an adversarial OS sandbox; WASM resource access remains mediated by explicit host services and permissions.

### Exercising a Linux provider mount

Use two Linux Peersus instances with a disposable pairing and no production directories. Each needs the same app, packaged `peersus-mount` beside the owner, and the same Volume WASM guest. The publisher must have a usable native folder chooser; the mounter needs unprivileged Linux FUSE (`/dev/fuse` and `fusermount3`). Building and staging are not installation or authorization to mount.

```sh
CARGO_TARGET_DIR="$PWD/target/ui" ./dev.sh desktop
cargo build --locked --release --target wasm32-unknown-unknown \
  --manifest-path plugins/peersus-volume/wasm/Cargo.toml --target-dir "$PWD/target/volume"
python3 scripts/package-native-extension.py --source plugins/peersus-volume/wasm \
  --sdk "$PWD" --target-dir "$PWD/target/volume" --out "$PWD/target/volume-packages" \
  --platform linux --id volume
```

1. Install the same Volume WASM package on both disposable instances and pair them. On the publisher give the mounter `volume/serve` and `host/directories.read`, plus `host/directories.write` only for write authorization. On the mounter give the publisher `volume/serve`, `host/peers.send`, and `host/peers.watch`, and give Volume the local `host/mounts.provide` permission.
2. On the publisher, enable **Remember this share** if testing restart, then **Share a folder…** and select it in the native chooser. Confirm that the folder starts **Off** and is absent on the mounter. Choose **Read** or **Read and write** under that folder and approve the named folder and mode in the native dialog. Decline once to check the selector stays Off. A device with only `directories.read` must see a read-only offer even when the folder allows writing; a device without read gets no offer.
3. On the mounter, enable **Remember the mount location** if testing restart. Press **Mount…** beside the offer, choose an empty folder of yours, and confirm the mode shown. Check the page for the resulting mode and location. Compare `ls -la` of a 500-file directory, and read a file from both sides. On a writable mount, create, append, rename, truncate, sync and remove disposable files; verify results at the publisher. Modify a file at the publisher and verify the bytes at the mount. Lookups across a symlink, special file creation, and writes from a read-only mount must fail.
4. Open a file through a read-write mount and start copying a large file. Partway through, lower that folder to **Read**, or withdraw that device's write grant on the publisher. Verify the page reports the drain, a new create returns `EROFS`, and the same open handle completes. Compare the full file length and SHA-256 at the publisher. A separately writable folder still accepts writes after only the first folder is lowered. Verify that **Stop now** ends a drain immediately and that a handle idle for 30 seconds in the withdrawn direction loses that access: reads do not keep a withdrawn write alive. Setting a folder **Off** removes its offer; withdrawing read for the device removes all its offers. A real connection loss, unlike narrowing, must fail a pending write without a writable local fallback.
5. Test **Unmount** with a shell using the mount as its working directory: while live and busy it must refuse, then restore the empty selected folder on explicit successful unmount. **Stop sharing** leaves a remembered folder disabled; **Forget** removes the decision. Both let already-open files finish. Forgetting a mount leaves a live mount alone but prevents automatic restoration. A read-only attachment does not become writable in place when the publisher raises its offer; unmount and mount again with the higher local consent.
6. Restart both disposable owners without selecting paths again. Check that the stable share IDs and chosen per-folder levels persist, and that a remembered mount follows the current offer up to its saved consent. A replaced source directory or a now-nonempty mount location must remain unmodified and show as unavailable.

The opt-in integration fixture drives both owners through their real page and data interfaces. It covers both kinds of mid-copy narrowing with complete byte and checksum checks, two independent folder levels, refusal and re-attachment, idle expiry, forced stop, disconnect and restart. Run it from the workspace with the desktop binaries and WASM built above (the separate mount namespace is needed where the harness cannot attach FUSE in the default namespace):

```sh
export CARGO_TARGET_DIR=target/ui CARGO_BUILD_TARGET=x86_64-unknown-linux-gnu
export PEERSUS_VOLUME_DESKTOP_BIN="$PWD/target/ui/x86_64-unknown-linux-gnu/debug"
export PEERSUS_VOLUME_WASM="$PWD/target/volume/wasm32-unknown-unknown/release/peersus_volume_wasm.wasm"
unshare --user --map-current-user --keep-caps --mount --propagation private \
  cargo test --locked -p peersus-app --test volume_wasm volume_end_to_end -- --ignored --nocapture
```

These are behavior checks, not a claim of NFS parity. In-place content changes are visible through direct I/O; a remote metadata change may take up to the one-second cache TTL to show. Renamed or replaced objects and changed directory contents can stale handles and pagination cookies. A provider holds at most 4,096 inode records, 512 continuation cookies and 64 open file handles per binding.

### Checking first-party extension recipes

The six [first-party extensions](extension-store.md#first-party-extension-recipes) declare four WASM
archives (Linux, Android, macOS and Windows) plus the Linux native library and standalone process.
Location is the sole form exception: it ships four WASM archives and omits both Linux native ones
because its map requires host display-list rasterization, not just a native stream for finished frames.

From the SDK checkout, run `python3 scripts/check-first-party-extensions.py` before preparing a
submission. It checks the full known roster in the ignored `plugins/` working copies. To check just
the extension being submitted, pass `--source plugins/peersus-<id>`. The same command can read the
one source directory selected by an `extensions` branch submission: the workflow could call the script
from its pinned trusted SDK on that directory after ownership verification, for first-party submissions
only. The workflow is not wired to call it today. The main checkout's gate runs its fixture tests, not
the live scan of ignored sources.

This check reads only `submission.toml` and `wasm/plugin.json`. It compares the declared artifact set and
ordered build, test and packaging arguments; it does not build, load or run a guest. The source build
still checks that every declared archive was produced, and the separate data-only validator checks its
contents. Neither a declared platform nor a validated archive substitutes for a run on that platform.

For a change to the guest protocol, check the exact SDK copies with
`python3 scripts/check-guest-glue.py plugins/peersus-<id>` and compile every execution form in the
recipe. Use scripted guest tests for partial grants, revocation while input is held, a neutral remote
refusal, and a genuine failed delivery. Verify that ticks and a restored grant do not replay the
stopped gesture. Test host arrangement geometry and saved placements separately from guest drawing;
those tests do not exercise the real capture portal or the native receivers.

## Built-in transfer checks

Run `cargo test -p peersus-net --lib` for offer framing and validation, and
`cargo test -p peersus-app --test runtime staged_text` for encrypted text delivery
between isolated owners, both through a code without pairing and through a paired session.
Use `cargo nextest run -p peersus-ui --lib -- native::send:: native::receive::` for Send and receipt behavior on Xen.
On an Android development build, share text or a link from another app on cold and
warm starts; it should simply be staged on Send. Also share a `text/plain` attachment
to check that its granted URI is handled as a file. On both layouts, check that text
requires acceptance but no folder, leaves the clipboard unchanged until **Copy**,
and stays usable in **Transfers** after **Close**.

### Pairing QR checks

The Xen screen tests decode invitations from software-rendered pixels. The QR and scanner tests exercise rxing, frame replacement and stopping a decode. For perspective coverage and decoder timing on synthetic 1920×1440 frames, run these ignored probes in release:

```sh
cargo test -p peersus-ui --lib --release -- --ignored --nocapture \
  how_far_the_camera_reader_follows_a_tilted_and_unevenly_lit_code \
  how_long_the_camera_reader_takes_on_a_1920x1440_frame \
  how_code_size_affects_camera_tilt_tolerance
```

These are not a device camera test. On a development phone, check the preview and first read while moving from a straight view to a handheld angle, at different distances and with uneven light. Verify that Stop during a scan never starts pairing.

## Android

Install Java 17, SDK 36, build-tools 36.0.0, NDK 27.2.12479018, `cargo-ndk` 4.1.2 and the `aarch64-linux-android`/`x86_64-linux-android` Rust targets as described by `.github/workflows/artifacts.yml`. `./dev.sh android` and `./build.sh android` take the SDK from `ANDROID_HOME` (or `ANDROID_SDK_ROOT`, or Gradle's `android/local.properties`) and derive `ANDROID_NDK_HOME`, `ANDROID_NDK`, the platform and the build tools from it (`scripts/build_layout.py`); a value already set is kept, and with no SDK named both refuse before building. Bare `cargo xtask android` reads only what is exported.

Both distributions compile the engine's Java bridge as a main source directory: before every package build `cargo xtask` copies `android/java` from the `xen-ui` package Cargo resolved into `target/android/xen-java`, so the class always matches the native library's engine version. A build that resolves no `xen-ui`, or more than one, stops with an error. The [Android window](architecture.md#android-window-lifecycle) requires `dev.xen.ui.XenActivity` and its JNI methods under their original names, including in minified builds. Keep `android/app/proguard-rules.pro` aligned with Xen's Java bridge when updating the engine.

`cargo xtask android` builds the Play and community libraries into `target/android/jniLibs/{play,community}/`, enables `native-extensions` only for community, builds community native hosts, invokes Gradle for both unsigned release APKs/AABs, and inspects native artifacts. It does not retrieve signing keys. Never publish unsigned development packages as installable releases.

For publication, `cargo xtask android-release-apks` builds the optimized community Rust libraries once, with production diagnostics, the public catalog and the chosen release channel. From these same inputs Gradle assembles `communityRelease` (non-debuggable) and `communityDebug` (debuggable), splitting each by ABI. `apksigner` signs both with the app key and the same lineage; the signed files are staged under `target/distribution/android/community/{release,debug}/`. The publishing workflow verifies the manifest flags, package name, `versionCode`, ABI and signer before signing the checksum list. This does not change `./dev.sh android` or `./dev.sh deploy`: they still build the debuggable development package, with development diagnostics.

**Size, separately:** the Gradle release type uses R8, resource shrinking and JNI keep rules. Community packages keep native symbol tables. If size becomes a problem, measure bytes per library first, then evaluate shipping native symbols separately while retaining symbolication for tester crash reports. Neither stripping community native libraries nor further shrinking is part of this change.

`android-dev-native` enables the `development-diagnostics` Cargo feature explicitly, including the isolated WASM worker. The desktop `dev` and `dev-deploy` tasks enable the same support in the owner, window and both WASM hosts. Android development libraries and desktop deploy programs are optimized, but are not product releases. Both desktop and Android release preparation fail compilation if development diagnostics are enabled.

### Diagnostic contract

Development builds default to `warn,peersus::dev=trace`, including a desktop build installed by `./dev.sh deploy`. To explicitly enable the reviewed events, set `PEERSUS_LOG=peersus::dev=trace` in the **owner process's startup environment**. A newly launched window (`PEERSUS_LOG=peersus::dev=trace peersus-ui`) passes it to an owner that it starts, not to one already running. For an owner started by a login service, set it in that service's environment and restart the owner. `PEERSUS_LOG=warn` leaves only warnings and errors. A target-specific value adds to existing warnings and errors; a global level such as `debug` or `off` replaces that default. Product releases cannot emit these development events even with `PEERSUS_LOG=trace`.

Each reviewed event identifies a fixed stage and process, with numeric broker connection/generation/call/ticket IDs, service/method ordinals, closed outcome categories, byte counts or elapsed times. Broker admission, refusal, routing, reply, expiry and disconnect correlate with deferred platform work, interpreter validation/entry/traps, data handles and stream read/write/shutdown failures.

Desktop diagnostics go to stderr (the owner launched by the UI retains its log). Only the trusted WASM interpreter inherits that diagnostic sink in development; arbitrary native/process plugin stderr remains discarded. Development guests can opt into the scalar-only `diagnostic` import documented in the module ABI: closed stage/outcome vocabulary, bounded counters and 64 events per second per isolated generation, with no fuel renewal. Production hosts never emit those decisions. No payloads, clipboard text, typed input, filenames, device identities, endpoints, credentials or bearer claims are emitted. Unknown guest error text is reduced to a fixed category, never printed.

On an Android development build, read the buffered trace with `adb logcat -d -s 'peersus-dev:I'`. If the device suppresses INFO (for example `log.tag=S`), first run `adb shell setprop log.tag.peersus-dev INFO` on the development device; restore the previous tag setting after capture. The owner/UI and isolated WASM worker use this same tag; `role`, `process`, and system-wide monotonic `mono_ms` distinguish and order their events. The reviewed `peersus::dev` events still use the TRACE filter but are written at Android INFO. The sink accepts up to 64 ordinary records and reserves 8 canvas milestones per process in each one-second rate window; it may drop records under load. It does not open a file or grant any permission.

For a black canvas, distinguish a worker's `canvas-present` outcome from display. A successful write is not evidence that the window displayed a frame. Check that the page is mounted, the claim reached the worker, and the reported size matches the submitted raster. The window consumes the latest accepted frame in [native/canvas.rs](../crates/peersus-ui/src/native/canvas.rs); the [contributed-page painter](../crates/peersus-ui/src/native/contributed/paint.rs) clips and paints the Xen surface. Reproduce with `cargo nextest run -p peersus-ui --lib -- native::canvas:: native::contributed::` before checking the actual display.

The desktop writer has a bounded 1,024-line queue and may drop records under overload; `Guard::dropped_lines()` exposes the count. Android Logcat is also bounded by the OS. These are diagnostic traces, not a lossless audit trail. Capture a bounded reproduction window, keep it local, and do not attach private logs to issues. No diagnostic path grants permissions, bypasses consent or opens a network listener.

On desktop the owner started by a window shares `owner.log` with its trusted WASM workers. At about 16 MiB the writer copies the latest complete-line tail (up to 16 MiB) to `owner.log.1`, then truncates the active file **in place**, preserving inherited descriptors and the window's startup-error reader. Only one previous generation is kept. The 32 MiB combined target has the same 256 KiB size-check cadence and is not a hard cap on concurrent/direct stderr writes. If the archive cannot be written the active log is left intact and a later check retries. This retention works in release too.

Desktop development builds only: the owner, regular window and trusted Rust WASM hosts can write local text incidents in `diagnostics/` under the application's data directory. Keep the newest 20 panic/hang reports in total, each at most 4 KiB. On Unix the directory is `0700` and new files are `0600`; on Windows files inherit the user's local application-data permissions. Panic reports contain build information, a safe thread label and source location; raw messages and backtraces are not recorded. Desktop release builds still print the same place-only panic line to stderr without changing Rust's unwind or abort behavior. The development watchdog reports once when the owner loop or regular window event loop has made no progress for roughly 10 seconds; it includes the latest 32 reviewed trace stages when available, rearms on progress, and never kills or restarts anything.

The regular Xen window ticks the development watchdog from its event loop while visible and focused. It requests a frame after one second to keep that heartbeat alive. A hidden or unfocused window drops its heartbeat; an idle development window and a product build need not have the same redraw rate.

**Crash capture (every build, opt-in).** Settings → Diagnostics → *Capture crashes* (`crash_capture`, CLI `--crash-capture`, off by default) makes the owner and each window start `peersus-diag watch <program> <data>/diagnostics` beside themselves and name it as tracer (`PR_SET_PTRACER`, which Yama `ptrace_scope` 1 requires); no signal handler or dump code runs in the programs. The helper sleeps in `waitpid` and wakes only for signals delivered to its parent. A signal the program catches is handed back untouched (Rust's handler turns a stack overflow into an abort); one that would end it (`SIGSEGV`, `SIGBUS`, `SIGILL`, `SIGFPE`, `SIGABRT`, `SIGSYS` with no handler) stops every thread, writes `crash-<program>-<ms>.dmp` (a minidump; read it with `minidump-stackwalk`) and a short `.txt`, then lets the program end exactly as it would have. A dump tells where the program was, not what it worked with or whose it is: its stacks and registers keep only addresses and small numbers. `[redacted]` stands for the values of the arguments and of the environment, whose names stay, and for the files that were open or loaded and are not the system's. A loaded file keeps its own name, without its folder: to read a dump with the names of its functions, lend the folder of the same build under that name (`ln -s <folder> '[redacted]'`, then `minidump-stackwalk --use-local-debuginfo <file>` beside it). It is cleaned in memory, before it is written, and one that cannot be cleaned is not kept. Both files are `0600` in the `0700` folder; the newest 10 dumps are kept; nothing is sent anywhere. Linux only: elsewhere, under `ptrace_scope` 2/3, inside a sandbox that forbids `ptrace` (a Flatpak without `--allow=devel`) or with a debugger attached, the page says why capture is not running. While capture runs, a `SIGSTOP` reaches the program only as a pause that ends at once (`ptrace` gives no safe way to hold a group stop), and a debugger cannot attach. Release programs keep no debugging symbols, so a dump of one is read against the same build's symbols. `cargo test -p peersus-diag` drives real aborts and stack overflows through the same client the programs use, with a made-up key among the arguments, in the environment and on the stack and a made-up file open, neither of which a report may hold.

**The system's own copy (Linux).** Many distributions keep the whole memory of a program that crashed on the disk, and its arguments and environment in the journal (`systemd-coredump`), as they were. Nothing in that copy can be written over, so none is made: the owner, the window and the extension hosts call `system_copy::leave_no_core()` first, and the helpers they start inherit it. It lowers the soft limit on a core to one byte, which the kernel takes for no copy at all (`coredump: … RLIMIT_CORE is set to 1, aborting core`). With a limit of zero `systemd-coredump` still starts and writes the arguments and the environment down. A program of the person's (`xdg-open`), and a Peersus program that starts such programs, is started through `system_copy::as_before` with the limit Peersus was given; code that starts another program has to choose between the two. A system that takes crashes over a socket (a `core_pattern` that begins with `@`) does not look at the limit. A debugger works as before while capture is off.

On Linux/Wayland, independent pointers and their device-name labels are drawn by the owner, not by an open application window. If the inherited environment omits Xwayland authentication, the owner resolves the same-user local display socket's server and its exact authority file without changing global environment variables or the server's access policy. Authentication is never logged or persisted. A failed renderer is discarded and retried on subsequent input instead of leaving an invisible pointer cached for the remainder of the session.

### Sandboxed upload extension

The standalone guest in `peersus-upload/wasm` uses the same WASM runtime on Linux and Android. Both adapters use the application's shared file/HTTP authority: explicit file selection, caller-scoped immutable file snapshots, origin-bound upload consent and opaque credential/session handles. Neither credential values nor native file paths are returned to the guest. HTTP redirects and automatic retries are disabled. Cancellation and permission withdrawal release outstanding host work. Platform UI and encrypted credential storage remain platform-specific; the native upload extension's existing credential scope is not borrowed or migrated.

Extension sources are not part of `main`. Each is submitted from a `submission/<id>-<date>` branch under
`extension/<name>/`, as a pull request against the `extensions` base branch. Normal distribution is through
the [Store](extension-store.md); manual laboratory installs are also supported. The ignored `plugins/<name>/`
directory holds the local working copy. Application builds do not build or ship those sources. The host
gate uses generic SDK guests; each extension's own recipe tests and packages its source independently.

For a local guest test and build, use the lockfile and a chosen target directory outside the extension source:

```sh
guest="$PWD/plugins/peersus-upload/wasm"
guest_target="$PWD/target/extension-upload"
cargo test --manifest-path "$guest/Cargo.toml" --locked --target-dir "$guest_target"
cargo build --manifest-path "$guest/Cargo.toml" --locked --release --target wasm32-unknown-unknown --target-dir "$guest_target"
python3 scripts/package-native-extension.py --source "$guest" --sdk "$PWD" --target-dir "$guest_target" \
  --out "$PWD/target/extensions/upload-wasm" --platform linux --id upload
```

Packaging does not install or approve the artifact. The separate opt-in `cargo xtask upload-wasm` helper
includes an isolated Linux worker/hub test of the compiled Upload guest with synthetic host responses.
It is not run by Upload's submission recipe and does not exercise the device picker or a live upload.

For a manual CLI installation, unpack the validated archive into a fresh directory and pass its `upload/` directory to `peersus plugin-install PATH_TO_UNPACKED/upload`; this command accepts a package directory, not a `.tar.gz` file. It does not approve permissions or read credentials. Restart the application with the updated host before testing, then approve the extension and configure its API key through its explicit action. A native and a WASM build use the same extension ID: they are alternative implementations, not two extensions to install side by side.

Run without options, `plugin-install` installs nothing: it prints the warning for a package from outside the store, the package's licence and notice, and the command that accepts them (`--accept <digest> --accept-outside-store-risk`). The digest is of the licence and notice as printed, so a package whose text differs by one word needs its own acceptance.

`dev.sh deploy` uses the same extension build and installer as `scripts/deploy-plugin.py all`. Before changing devices it reads each selected device's installed inventory, builds each required WASM once from its source under `plugins/*/wasm/`, and packages it for each needed platform. If a device's extension source, build, or packaging is missing or fails, deploy leaves that device's application unchanged. After the restart deploy replaces an installed extension only if the manifest or module bytes differ. A package with the same licence and notice already accepted on that device does not need a new decision. A package whose licence or notice changed is left with that device's application, in place of the installed version in Settings > Extensions, where the person reads the new text and accepts it or not; until then the installed version keeps running, and deploy reports it as waiting. Passing `--accept-current-agreement` instead accepts the new text for that run (only when the person said so); deploy reports which package digest was accepted on which device. Review the outside-store warning before passing `--accept-outside-store-risk` on a device that has not yet accepted it. A sleeping phone may not answer; wake it before deployment.

An extension archive that somebody asked for in a phone's `Download/` is copied there from the local artifact for that platform, and its size and checksum on the phone are compared with the local ones. A copy on a computer, the installed extension or an earlier transfer does not show that the file is on that phone.

For an extension-only operation, `scripts/deploy-plugin.py ID` builds and packages the selected extension by default and deploys through the running application (local, over SSH, or over ADB for debuggable Android). `--no-build` uses the existing build output and `--accept DIGEST` accepts only the agreement shown by `peersus plugin-install`. Both automated deployment commands report the owner’s permission decision and verify the installed bytes and running or disabled state. `--review-in-app` instead uses normal manual confirmation without development grant retention.

Android refuses a development package whose `versionCode` is lower than the installed one. Deploy builds with at least the highest `versionCode` found on the selected online phones, or with a higher number requested through `PEERSUS_BUILD_NUMBER`. That `versionCode` reaches Gradle as `PEERSUS_ANDROID_VERSION_CODE` and is only what Android compares: a local development package has no build number and shows its version alone, unless `PEERSUS_BUILD_NUMBER` was asked for. If a phone changed after preflight and still refuses the APK, it is reported as failed without a restart or extension update.

**Memory acceptance after a deployment.** Run the Linux check on the installed release with the same launcher/allocator environment, extensions, effective renderer and window size on both builds. Open and close the same extension canvas once, return to Send with no contributed pages open, then start sampling when the youngest measured process is about five minutes old. Hold the page, window, and peer state fixed for the whole minute. Set `PX_RENDERER` to the active backend (`software`, `opengl`, or `vulkan`), not the configured preference, and `PX_WINDOW_SIZE` to the visible window content size in pixels (`WIDTHxHEIGHT`). Both are required with the page and peer conditions; the script does not query the app. For four paired devices and three online:

```sh
python3 scripts/memory-gate.py --check target/memory-baseline.json \
  --page send --extension-pages 0 --canvas opened-and-closed --paired 4 --online 3 \
  --renderer "$PX_RENDERER" --window-size "$PX_WINDOW_SIZE"
```

Only the installed executables are eligible (`--bin-dir`, defaulting to `~/.local/lib/peersus`). The owner must hold the selected profile's instance lock (`--data-dir`, defaulting to the current XDG profile); the window must be in the same owner/window ancestry and helpers must descend from the owner. If the window is detached from that tree or two candidates could fill a role, the check is inconclusive rather than guessing. Separate test copies do not take over a role.

The gate compares the median `Pss_Anon + SwapPss` from five samples 15 seconds apart against the baseline plus the larger of 2 MiB or 15%. RSS, PSS, `AnonHugePages` and starting ages are printed separately. If the range of huge-page readings at either tied median could tip a verdict, the check is inconclusive. Swapping or subtracting a whole huge page cannot grant a pass.

The gate refuses different stated conditions, profiles, role sets, starting ages more than two minutes apart for any role (no role younger than five minutes), or changed installed module/helper digests. It names a difference by role number, not by the extension's name or file path. It reads each verified process's startup environment only to distinguish the packaged 4 MiB `MALLOC_MMAP_THRESHOLD_` from no setting; it stores a boolean and refuses custom thresholds rather than storing their values. Keep any other allocator tuning unchanged. Overall build fingerprints still identify the owner/window builds, which may differ. `RESULT` and the exit status distinguish pass/recorded (0), growth (1), inconclusive (2), and a legacy RSS-only baseline (3).

Once the reference build and its workload are accepted, explicitly record it by replacing `--check` with `--record` above, using the observed conditions. Older baseline layouts lack the necessary comparison data and must be recorded again; `--check` never rewrites them. Phones are measured separately: `adb shell dumpsys meminfo <pid>` (PSS) for `ro.peersus` and each `ro.peersus:wasm:*` worker.

The offline command-line installer refuses a different package already installed under the same ID. Use a disposable profile for an isolated trial, or explicitly review removal before switching implementations; do not rename the ID to make a second provider for the same service. `plugin-remove` takes the package out of the store, and offline `plugin-install` marks its new folder `new-install`. At the next owner start, before registration, grants for removed and marked names are cleared and the marker is removed. Every worker launch checks that its package was not replaced outside this owner. For an owned development replacement use `scripts/deploy-plugin.py`; see the [grant rules](extension-store.md#manual-download-versus-store-identity).

The application carries no extension. No package is built into the APK or installed at first start: every extension, upload and clipboard included, is installed by the person, from the store or by hand, through the ordinary package manager and its approval screen, with all host permissions initially denied. The archives a recipe produces are for that: they are also available for manual development installation, and they are not signed store submissions. Automated worker tests use synthetic file, consent and provider responses, not real credentials or a live upload. Device picker/consent behavior and live-upload verification remain separate acceptance checks.

Host interpreter tests include compiled generic SDK fixtures and bounded malformed/spam cases.
Extension-specific integration tests take explicit module and manifest paths (for example,
`PEERSUS_UPLOAD_WASM` and `PEERSUS_UPLOAD_MANIFEST`); the application workspace does not need those
sources for ordinary builds. Such tests cover the exercised host path only; a real platform test is
still needed to claim device behavior. The 64-bit guests require a nightly toolchain with a built
standard library; absence of such a build is not 64-bit acceptance.

Android HTTPS uses the unmodified upstream `rustls-platform-verifier` 0.7.1 (MIT OR Apache-2.0). Its Android library (the Kotlin `CertificateVerifier`, version 0.2.0 of `rustls-platform-verifier-android`) is compiled from source vendored from tag `v/0.7.1` in `vendor/rustls-platform-verifier-android` (see its `PATCHES.md`), not fetched as a prebuilt AAR; Gradle checks the crate version against the workspace lockfile. JNI initialization precedes native application startup, and release shrinking retains the verifier bridge (consumer rules of the library). This is trust-store integration, not a certificate-validation bypass.


Test with disposable application data or keep existing data in place. An uninstall is not a safe default for an upgrade. Use an emulator or a device that is explicitly available for testing; device availability does not authorize reading its private files.

## Behavioral verification

A change to relay selection needs a first-configuration test with no saved custom URL, not just a parser test. An Android layout change needs a narrow viewport, long translated labels, scrolling, keyboard visibility and touch-target inspection. A plugin action needs permission-denied, disconnected, running, cancel and failure states. A packaging change needs a staged executable and helper lookup, not only compilation.

Record the exact command, revision/worktree state, toolchain and result for meaningful claims. Compilation and unit tests do not prove a desktop window rendered or an Android application launched. A historical successful device run does not validate a later build.

## Interface demo and snapshot replay

`peersus-ui --demo` (a `demo` feature build) opens the same screens on one fixed synthetic snapshot: no owner is looked for or started, no socket, saved state, credential store or platform service is touched, and every command the window issues is refused with an explicit read-only answer. The fixture's own device is named so the window cannot be taken for a real one. `--demo-page` can open `send`, `receive`, `peers`, `transfers`, `settings`, `device`, `appearance`, `diagnostics`, `extensions` (Settings → Extensions with its synthetic Store), `plugins` (the same Settings tab), or `about`. Diagnostics shows example reports and elapsed events, Extensions includes a sample startup measurement, and Device shows a fictional application update offer. `--demo-peers=N` (at most 64) and `--demo-transfers=N` (at most 1024) size the fixture; `--demo-language=FILE` shows it in the language of that language file (`languages/<release>/ro.po` of a copy of the languages branch, or a test file under `crates/peersus-ui/src/i18n/fixtures/`). `--demo-replay=HZ` (at most 120) changes the snapshot that many times a second, going round eight deterministic frames in which the moving transfers progress. Any other argument fails before an owner would be found.

```
cargo run -p peersus-ui --features demo -- --demo
cargo run -p peersus-ui --features demo -- --demo --demo-page=peers --demo-peers=5
```

`--demo-extension=DIR` shows an extension as it really runs instead of the fixture; given several times (at most eight), it shows each of them, so that their pages side by side, and with Appearance's "Each extension on its own page" off (the default) the shared Extensions place and its switcher, can be seen (`--demo-page=extensions` opens that place). `DIR` is the folder of its unpacked package (the `plugin.json` and its program, as `scripts/package-native-extension.py` makes it, unpacked). The demo then starts two owners of its own inside the window's process, "Demo device" and "Demo peer", paired with each other, each with an identity made in memory (never the credential store), listening on the loopback address only with no relay or discovery, and keeping everything in a temporary folder removed with the window. Each package is shown to the first as a package the person chose: the window shows its licences, notice and the warning for a package from outside the store, and the person accepts there and allows on its Permissions what they want, exactly as for an install. Nothing is accepted or allowed by the demo itself. The extension's own program runs, through the helpers beside the window's program; the application's platform services (files, clipboard, input, HTTPS) are not given to those owners. `--demo-language=FILE` also applies, imported into that owner; `--demo-replay` and `--demo-probe` measure the fixture and are refused with it. The person's own owner, settings and data are never reached.

```
./dev.sh desktop                                    # the window and the helpers that run an extension, side by side
scripts/package-native-extension.py --source plugins/peersus-monitor/wasm --sdk . --target-dir plugins/peersus-monitor/wasm/target --out target/extension-preview --platform linux --id monitor
tar -xzf target/extension-preview/monitor-linux.tar.gz -C target/extension-preview
eval "$(python3 scripts/build_layout.py desktop)"   # the same target directory, so the helpers are beside the demo window
cargo run -p peersus-ui --features demo -- --demo-extension=target/extension-preview/monitor --demo-page=settings
```

Run with bare `cargo` and no layout, the window is built in `target/debug`, where no helper is: the extension is then shown as one that could not start.

Building the program with the feature replaces the ordinary development executable in the same profile directory until the next ordinary build. The `demo_window` example opens exactly the same demo as a program of its own and leaves the product executable alone; the measuring tools below use it.

### Headless screens

The [native screen tests](../crates/peersus-ui/src/native/tests.rs) use `xen::Headless` on desktop without an extra feature. The host mounts the real application, resolves input against the last composed scene and uses a private clipboard. `frame()` composes; `advance()` advances virtual time; `pixels()` rasterises the latest scene on the CPU. The `demo` feature adds synthetic data and the measuring and screenshot programs, not a second interface.

```
cargo nextest run -p peersus-ui
cargo nextest run -p peersus-ui --features demo --lib -- demo:: probe::
cargo run -p peersus-ui --example demo_shots --features demo -- target/demo-shots
```

`demo_shots` captures Send, Receive, Peers, Transfers and Settings at 1200×780 and 412×915, seven desktop Settings tabs and one tall compact Settings view. Pass `--texts` to print the painted text, or `--site` for the [website captures](website.md#pictures-of-the-application). To save the frames explicitly marked by native tests, set `PEERSUS_XEN_SHOTS` to an existing output directory when running those tests. These are software-rendered scenes, not evidence about a GPU surface, real frame pacing, platform dialogs or an installed phone.

### Measuring

`./dev.sh bench` builds the measuring programs in release, runs them and writes `target/bench/latest.json`. `--sizes` also builds the product and adds the size of each of its programs.

```
./dev.sh bench --sizes --save baseline
./dev.sh bench --sizes --save change
cargo xtask bench-compare --base=baseline --head=change
```

- `replay_bench` runs the demo fixture through `View::of`, unchanged and changed `view::refresh` calls and the snapshot JSON codec. Each `screen.open_and_draw.<page>` sample opens a fresh desktop-size Xen window without a display, composes its opening scene, advances virtual time past the transition, composes again, rasterises once on the CPU and drops the window. Times are in microseconds. `allocated_bytes` counts bytes requested per call; `retained_bytes_per_open` measures the change in live heap between completed opens when there is more than one sample. This is not a GPU, transport or steady-state frame test. For a short run: `cargo run --release -p peersus-ui --features demo --example replay_bench -- --warmup=1 --iters=2 --peers=3 --transfers=6`.
- `crates/peersus-net/examples/benchmark.rs` measures encrypted loopback transfer and history updates; it is unrelated to the interface.
- `demo_window --demo --demo-probe=SECONDS [--demo-probe-out=PATH]` measures the real window, drawn by the software presenter unless `--demo-renderer` names another: the automatic choice tries the machine's GPU drivers first, and a software driver it rejects stays loaded in the process (measured on a display without a GPU: 74 MB of window memory instead of 29 MB), so a report would depend on the drivers installed. The first frame is separate. Later samples report `render` (scene composition including layout), `present` (rasterisation and presentation together) and `whole_frame`. Frame completion is not physical scan-out. The example records Rust heap counters; Linux also reports process CPU, resident memory, context switches and disk bytes. The probe writes JSON and closes the window. The suite runs `window_quiet`, `window_still` (active rows on a fixed snapshot) and `window_replay` (30 snapshot changes per second).
- `demo_window --demo --demo-page=about --demo-probe=SECONDS --demo-probe-scroll` injects scrolling over the middle of the composed page, alternating direction. Use the same page, display and renderer on both builds. This optional scenario is not in the default suite.

Two kinds of number are in a report. The measuring programs report their own times and Rust heap, counted by the allocator in `crates/peersus-ui/examples/benchmark_support/counted_heap.rs`; the product binaries do not use it, and it does not count allocations made by graphics drivers. On Linux the benchmark also reads process CPU, RSS high-water mark, sampled peak PSS (shared pages divided between their users), peak anonymous memory, thread count, and window main-thread CPU from `/proc`. GPU metrics require driver counters.

`frames_per_second` counts completed redraws, not data changes or monitor refreshes. `steady.settled` counts only the second half of the run so an initial burst does not conceal an idle screen. Check `window.graphics_driver` before comparing two runs.

The default window runs on a private `Xvfb` display. Backend selection still depends on the available adapters; do not infer a GPU or a frame rate from the display server. `--on-screen` uses the session display and `--no-window` omits the window runs. `--save NAME` keeps a run in the untracked `benchmark-results/`; `--compare NAME` prints a comparison with a kept run.

To see where the time of a window run goes, record the same program under a sampling profiler, for example `samply record -- target/ui/<rust-target-triple>/release/examples/demo_window --demo --demo-probe=10 --demo-page=peers` after `./dev.sh bench` has built it (the release profile keeps function names). Sampling as an ordinary user needs `kernel.perf_event_paranoid` at 1 or lower, a system setting of the workstation; the bench itself needs no such permission.

The default replay is synthetic and local. No personal owner, real device or saved state participates. Compare revisions on the same machine and display server. The `demo` feature is off in product builds.

### Measuring a plugin canvas

On Linux, `cargo xtask bench --surface [--seconds=N]` builds `templates/canvas-guest` and runs the real desktop window, owner and WASM helper separately. It creates a disposable owner and memory-only identity, uses private Xvfb with the software compositor by default, and never installs an extension in the running application. Use `--programs=DIR` to measure an existing release directory without rebuilding (build the WASM template into `target/canvas-guest` first).

The benchmark opens the demo through the normal page offer, verifies that a drag produces a new guest image, and compares an idle interval with scenes of **30** and **1,500** stroked paths plus text. Both active intervals push the same wheel input at a **60 Hz target** and report actual distinct canvas frames presented, not input ticks or preview redraws. Linux `schedstat` provides CPU time for the main window thread and the window, owner, and helper processes. CPU per frame divides by the number of composited guest images; the helper number includes interpreter, native drawing, and transport work. It is not an isolated drawing timer.

The report is `target/bench/canvas.json`. For `target/bench/canvas.png`, Xen rasterises the same composed scene once in software before the measured intervals. This is not a display-server or GPU readback. The guest-window harness requests software rendering. These figures do not establish Android, Windows, macOS or hardware-GPU performance.

`--save=NAME` keeps the Canvas numbers for comparison. To include Canvas in the application suite, run `cargo xtask bench-fixture` once and put `templates/canvas-guest/plugin.json` and the resulting `canvas_guest.wasm` in a shared fixture directory. Pass `--with-surface=DIR` for both revisions. Both release directories must contain a Canvas-capable `demo_window` and `peersus-wasm-canvas-host`; use the same fixture bytes on both sides.

### Resource impact

`cargo xtask bench-compare --base=NAME[,NAME…] --head=NAME[,NAME…] [--markdown=PATH]` compares saved runs from the same machine. The Markdown table shows each metric's values, delta, observed spread and verdict. Run names must be distinct; use `PEERSUS_BENCH_RESULTS` to put the raw JSON and report in a dedicated directory.

| Overall verdict | Meaning |
| --- | --- |
| **PASS** | All scheduled, applicable metrics have complete samples and are within limits. |
| **REGRESSION** | At least one metric crossed a limit. A `REVIEW` row needs an explanation; a `REJECT` row blocks unless a maintainer explicitly accepts it. |
| **INCONCLUSIVE** | A baseline, run or required metric is missing, or the runs are not comparable. The command writes any available evidence and exits unsuccessfully. A missing sample is not zero and gets no delta. |

`xtask/src/judge.rs` is the source for thresholds and absolute noise floors. The comparison takes the best sample per side and suppresses relative changes within either side's observed spread. Some metrics (such as retained heap) use absolute growth limits instead. Spread is not a confidence interval. GPU counters unavailable on **both** sides of a software-rendered run and CPU per frame for a zero-frame idle phase do not apply. If a scheduled counter has only some of its samples, the result is inconclusive. The stages of a window's frame are compared only when both revisions divide a frame into the same stages. Where the stage names differ (a change of toolkit: one that keeps a tree times its update and layout apart, one that composes every frame cannot), each stage other than `whole_frame` is listed under *Frame stages divided differently* with its samples, neither compared nor counted as missing; the whole frame, CPU and memory are compared as always.

**Application PRs:** `Quality gates` runs the resource job after the Linux and Nix checks on open, reopen and each push of a same-repository PR to `main` or `dev`. Forks need the maintainer's `run:ci` label. The checkout's merge parents must match the event's base and head SHAs; those two exact revisions are built and measured, not the merge tree. Manual runs use the named `baseline` or the newest verified snapshot backup. The baseline's measuring tool is used if it supports the current comparison; the summary identifies a fallback.

**Runners and cost.** The heavy jobs (the Linux quality gate, the PR resource comparison and the release build on 8 vCPUs, the build of an extension submission on 4) run on Blacksmith while its free monthly minutes and its health allow, else on the fallback. A small first job chooses (`scripts/ci-runner.py pick`); it reads the ledger that the `Runner budget` workflow writes every 15 minutes on GitHub's own runner: this repository's Blacksmith minutes of the month in Blacksmith's unit (the x64 2-vCPU minute; running jobs reserved), and whether a job of ours waited more than 15 minutes for a Blacksmith runner. Such a wait sends the heavy jobs to the fallback for an hour and re-runs that run once, so it chooses again. A missing, stale (over 3 hours) or last month's ledger also chooses the fallback, so a broken count cannot spend past the free minutes. Repository variables: `CI_RUNNER_MODE` (`auto` by default; `blacksmith` or `fallback` force one), `CI_BLACKSMITH_BUDGET` (default 2400 of the 3000 free minutes, the rest covering the count's lag and the organization's other repositories) and `CI_FALLBACK_RUNNER` (default `ubuntu-24.04`, GitHub's own, free for this public repository and without a monthly limit). The release build holds the channel's update key and the Android signing key on whichever runner is chosen (an ephemeral machine); extension admission, which holds the catalog key, and release deployment stay on GitHub's own runner whatever the variables say. The extension resource comparison against its published baseline, the Nix check, artifact preparation and the light jobs use the fallback. A provider with a monthly allowance named as the fallback, as Avrea was, cancels every run once that allowance is spent. The runner labels do not imply a repository-wide cost guarantee.

**What a check waits for.** Nothing waits for a job it does not need. The tasks of `cargo xtask gate` run as three jobs at once: style, documents, lints and advisories; the workspace tests; the tests with test features. The resource comparison starts together with them: six jobs build the programs of both revisions (what ships, the window's examples, an owner with an in-memory identity), then one job samples both sides. A pull request that changes no file a program is made of (only documents, workflows, scripts, the website, the Android project or tests) is not measured. The Cargo tools come from their projects' own archives, each compared with the digest pinned in `scripts/install-ci-tools.sh`, instead of being compiled on every run. No job restores compiled dependencies: the repository's 10 GB of Actions cache are filled by CodeQL's own, so nothing else survives there.

Triage runs per PR: events on one PR fold into its newest pending run (the older one shows as cancelled), events on different PRs never cancel each other, and a review by a person (a thread reply, a comment) is skipped without a runner, since only a reviewer bot's review changes a label. Replies to several review threads therefore go in one submitted review, not one review per reply.

Both revisions are sampled three times each on the same runner, alternating which goes first. Canvas is scheduled only if both revisions expose the probe; a scheduled probe failure is inconclusive. There is no hosted hardware-GPU claim. The report appears in the job summary and with raw JSON in the run artifact. On same-repository PRs, the report also replaces the section between `<!-- peersus-benchmark:start -->` and `<!-- peersus-benchmark:end -->` in the author's PR description, or appends it when absent. It checks the live head and base first, does not change text outside the markers, and never posts a benchmark comment. Fork PRs keep the report in the job summary. The `impact:accepted` waiver of a measured blocking regression requires an explicit `run:ci` rerun; it does not waive a missing sample.

The updater skips ambiguous markers and any concurrent author edit it detects on re-reading the live PR. GitHub's PR update replaces the body as a whole and has no documented compare-and-swap; an author edit between the final read and update can still race.

The Program resources table reports the real `peersus-ui` window, the real `peersus-wasm-host` and (when both versions have it) `peersus-wasm-canvas-host`, and a `peersus-test-identity` owner built in release so no system credential store is used. It samples the isolated application with fixed repository WASM fixtures, a fresh profile, loopback only, and a private Xvfb window verified by `xwininfo`. The owner size is the ordinary `peersus` binary, not the test-identity build. Each entry keeps base, head, absolute delta, percent and verdict separate; a GPU field without driver accounting says why it was not measured. Results vary by runner. Extension submission runs put only the actual selected helper in this table; their instrumented demo roles and published package-size comparisons are shown separately.

The isolated executable directory does not contain the store/update fetcher, even when the measured release has a catalog key. The shipped fetcher's size is still measured from its original release directory.

To reproduce the executable workload, stage each side's ordinary release binaries first, then build `cargo build --locked --release -p peersus-app --features test-identity --bin peersus` in an isolated Cargo target directory and copy that output into the corresponding stage as `peersus-test-identity`. Run `cargo xtask bench-fixtures`, stage `plugin.json` and the built `.wasm` under `hello/` and (if supported on both sides) `canvas/`, and pass `--measure-programs=FIXTURE_DIR` alongside `--programs` to both sides. Never point the product sampler at a live profile or at third-party fixtures.

To reproduce with two local release directories, build each from its own checkout with `cargo xtask build bench-build`. From the checkout with this comparison tool, set `BASE_RELEASE` and `CHANGE_RELEASE` to the two absolute release directories, then run:

```sh
measure() { cargo xtask bench --programs="$1" --sizes --save="$2-$i"; }
for i in 1 2 3; do
  if [ "$i" = 2 ]; then
    measure "$CHANGE_RELEASE" change && measure "$BASE_RELEASE" baseline || break
  else
    measure "$BASE_RELEASE" baseline && measure "$CHANGE_RELEASE" change || break
  fi
done
cargo xtask bench-compare --base=baseline-1,baseline-2,baseline-3 \
  --head=change-1,change-2,change-3 --markdown=benchmark-results/impact.md
```

Use fresh run names or a fresh results directory. To check the workflows offline with an installed or cached Actionlint, run `actionlint .github/workflows/ci.yml .github/workflows/extension-validate.yml .github/workflows/extension-approve.yml`; this does not exercise GitHub event delivery, job permissions, artifact transfer or its approval UI.

**Extension submissions:** after the untrusted build and independent data-only validation, a separate job compares every package's size and measures the previous and submitted Linux WASM versions with three interleaved startup/idle samples on the same trusted release window, scratch owner and helper. This records startup to the authenticated helper, window main-thread and process CPU, helper CPU, and sampled RSS/PSS. It does not run submitted build code, native variants, extension actions, or grant capabilities; it does not measure an arbitrary extension's interactive pages, canvas animation, providers or devices. The app PR's Canvas benchmark is the fixed interactive workload. With no published predecessor, the verdict is **INCONCLUSIVE** and submitted absolute values are retained; a verified first release can proceed only if all three submitted samples completed. An update with missing samples cannot proceed.

For local extension comparison, `python3 scripts/extension-impact.py --candidate REVIEWED --baseline PREVIOUS --out RESULTS --runtime-inputs INPUTS` stages the exact reviewed Linux WASM from each archive and records all package sizes. Build the trusted harness with `cargo xtask bench-extension-build`; `cargo xtask bench --extension=INPUTS/change --package-report=RESULTS/extension-change.json --no-build --save=extension-change-1` records one sample. Repeat for `INPUTS/baseline` and both sides' remaining samples, then compare their saved names as above.

The protected extension admission run shows the version transition, source PR and commit, successful validation run, platform/execution/archive SHA-256 inventory, benchmark verdict and licence/notice comparison **before** requesting approval. It rechecks the exact evidence after approval; a newer published predecessor requires fresh validation. Approval signs and stages the reviewed artifacts; it never merges, publishes, installs or grants permission.

## Languages

English is written in the code. The template of every message is `crates/peersus-ui/languages/messages.pot` (gettext; the English text is the message id); a test fails when a screen hands the translator a literal that is not in it, so a new message is added there in the same change. Every other language is a PO file on the repository's `languages` branch, never on `main`: `languages/<release>/<tag>.po`, beside `languages/<release>/languages.json`, the offer the application reads (which languages there are, the name each gives itself in its `X-Language-Name` header, how many template messages it translates, its size, and `machine`). A file whose header says `X-Translation: ai` is offered and listed with `machine: true` and tagged "AI translated" on the Languages page; `person`, or no such header, is not. The tag is not permanent: once a fluent speaker has checked the whole file, a review changes `ai` to `person` and the offer is written again.

```
cargo xtask languages-offer [languages/<release>]   # writes languages.json from the files
cargo xtask check-languages [languages/<release>]   # every file fits the template, the offer is current
```

The branch is laid out as the `extensions` branch is: at its root `.github/workflows/languages-check.yml` (a copy of the one on `main`, which runs only there) and `languages/<release>/`. That workflow checks out `main` for the template and the checker and runs `check-languages` on the branch's files on every push and pull request; nothing on the branch is executed. Because it needs the template on `main`, the copy is added to the branch only once `main` carries the template; until then the branch holds only `languages/<release>/`, and its files are checked locally with `check-languages`. Locally `/languages/` is git-ignored on `main`; a copy of the branch adds it with `git add -f languages`.

The application fetches the offer and the file of the person's language (chosen, else the device's) through the same fetcher as the store, keeps them under its data directory, and shows English for whatever a file leaves out or translates with different placeholders. A file of an earlier release is used until this release's arrives. Language files are NOT signed: they change only the words shown, and a translation that does not fit its English text is dropped where it is read. A person can also import a file (Settings → Languages), which is kept beside the downloaded ones and takes precedence; the same page saves the template and opens the upload page of the release's directory on the branch, where a maintainer reviews a shared translation before it is offered.

## Themes

A theme is one JSON text, written and read by `peersus_core::themes`: what the editor in Settings → Themes exports and imports. The themes that are offered to everybody are on the repository's `themes` branch: one such file for each theme in `themes/`, and beside them `themes/themes.json`, the list with all of them in it, which is the only file the application fetches.

```
cargo xtask themes-offer [themes]   # writes themes.json from the files beside it
cargo xtask check-themes [themes]   # every file can be offered, the list is current
```

At the root of the branch is `.github/workflows/themes-check.yml` (a copy of the one on `main`, which runs only there). It checks out `main` for the checker and runs `check-themes`: a file has to be a theme, to say both colours of every pair in `READ_ON` with a contrast of at least 4.5, and to have a name no other file has. The local copy in `themes/` is not tracked by the application's branch.

The application asks for the list only when a person presses the button for it, keeps it as `themes.json` in its data directory until they ask again, and reads it theme by theme: one that is broken, or whose words could not be read, is passed over. Trying a theme changes the window only; it is kept when the person saves it to their library. Until the branch exists the application says that no themes are offered yet.

## GitHub dependency and security automation

- **Dependencies are kept current by CI, not by hand** (owner's rule of 2026-11-15); only this project's own patches to vendored copies and personal hotfixes are done by hand.
  - `.github/dependabot.yml` proposes weekly updates for the Cargo workspace, pinned GitHub Actions and the Android Gradle project, each ecosystem as ONE grouped pull request (major updates included) against the `dev` branch. Cargo includes indirect dependencies; no private registry credentials are configured.
  - `Dependency roll into dev` (`dependency-roll.yml`, `scripts/dependency-roll.py`) runs after Dependabot on Mondays, or by hand. It makes `dev` from `main` the first time, squashes every open Dependabot pull request for `main` or `dev` onto it in turn (oldest first; one that does not apply cleanly is left out and named, never merged by guessing), and writes ONE commit authored and committed as the owner given by the repository variables `DEV_COMMIT_NAME` and `DEV_COMMIT_EMAIL` (without them it does nothing). It pushes `dev` without force, comments on each folded pull request, and starts `Quality gates` on `dev`. It never touches `main`, tags or publishes.
  - `Dependency news` (`dependency-news.yml`, `scripts/dependency-news.py`) keeps one issue listing every dependency with a newer release, **alpha and beta included** (Dependabot offers a pre-release only for a crate already on one), compared with the version the lockfile resolved, and every vendored copy under `vendor/` whose upstream has a newer release (those are re-made by hand with the changes their `PATCHES.md` lists). It only reports.
  - Publishing this project's crates to crates.io is done only on the owner's explicit command; no workflow or script publishes.
- The full `Quality gates` workflow includes the strict dependency audit on eligible application PRs to `main` or `dev` and on manual dispatch, not on branch pushes. The separate `Security audit` (`security.yml`) runs `cargo xtask audit` (warnings remain errors) and `cargo deny check` against `deny.toml` on every push to `main`, on pull requests changing the selected dependency, toolchain or policy files, daily and on manual dispatch. Scheduled and manual runs also repeat both checks after `cargo update`. This workflow does not build the application or upload a dependency snapshot.
- These configuration files become active only after publication to the repository's default branch. Local YAML/schema validation is not a successful hosted workflow run. Scheduled jobs use Actions runner time.
- Dependency graph, Dependabot alerts, security updates and Dependabot runner selection are repository settings, not enabled by `dependabot.yml`. Use GitHub-hosted runners unless a real private-network requirement justifies registered self-hosted runners. Selecting a labeled runner without a matching runner prevents those jobs from running.
- Automatic dependency submission is separate from Dependabot update PRs. Gradle's resolved transitive graph can use automatic submission on GitHub-hosted runners; Cargo does not use GitHub's automatic-submission workflow. Do not register a runner merely to silence an unused-label warning.
- CodeQL/code-scanning and secret-scanning availability depends on repository ownership, visibility and the licensed products. Do not enable a paid product, grant new workflow write permissions, or claim coverage merely because its settings page exists. Verify actual analysis runs before calling it active. Never expose secret-scanning alert payloads in logs.
- For a CodeQL finding, record the scanned commit and analysis configuration, then trace the reported flow and check whether the path runs in the actual target and feature set. Distinguish shipped code (including vendored code), test fixtures and tools. Verify a fix with the relevant local tests and a fresh hosted analysis of the published commit; a local patch or a missing file on a different revision is not alert closure.

Reference: [Dependabot options](https://docs.github.com/en/code-security/reference/supply-chain-security/dependabot-options-reference), [automatic dependency submission](https://docs.github.com/en/code-security/how-tos/secure-your-supply-chain/secure-your-dependencies/submit-dependencies-automatically), [CodeQL](https://docs.github.com/en/code-security/concepts/code-scanning/codeql/codeql-code-scanning).

### Local dependency compatibility patches

These notes describe patch scope and earlier patch-specific checks, not the gate status of the current tree. [E-162](engineering-log.md#e-162--2026-11-25--crash-capture-from-outside-window-buttons-no-bundled-extensions) records an advisory gate failure on 2026-11-25 because the tested lockfile contained yanked `wasmi` 2.0.2. The gate still denies warnings. Each local patch retains its published source's license files and records the upstream revision, exact change and removal condition in `vendor/<package>/PATCHES.md`:

- `netwatch` 0.20.3: the release the transport and the port mapper now ask for, which carries the maintained netlink set itself. The [local copy](../vendor/netwatch/PATCHES.md) keeps two changes: send errors are reported instead of silently accepted, and Windows network monitoring does not bring the unmaintained `chrono`. Upstream keeps the deprecated silent send because a caller that hands the error to the QUIC stack ends the connection; iroh 1.7.0 does not (it drops the transmit), and only a reported error lets a broken socket be bound again, so the change stays and that property of iroh is checked again at each update. Import-time checks were the desktop gate on Linux and an Android compile; Windows builds and real-device connectivity are not established by them.
- `iroh` 1.7.0: a kept address-discovery connection answers the next network report, where upstream opened a new QUIC and TLS connection to every relay at every report (one every 20 to 26 seconds, for as long as an endpoint with relays lives). The [local copy](../vendor/iroh/PATCHES.md) makes five small changes (the third: a full report once an hour, upstream every five minutes; the fourth and fifth: fewer reports and a slower keep-alive while a device sleeps) and records the accepted costs (a changed public address may be reported up to a minute late; the preferred relay is chosen again once an hour on an unchanged network) and the upstream issues. Measured here with the five-minute interval on Linux over 320 s with one idle endpoint and the four default relays: 52 IPv4 handshakes became 8 (only the two full reports), bytes sent 277 671 became 45 501 and received 502 715 became 147 036. `cargo test --locked -p peersus-net --test idle_reports -- --ignored --nocapture` repeats the check against the real relays. Not measured on a phone.
- Window system: none. Since `0.1.0-dev.2` the Xen engine talks to each window system itself (its own Wayland, X11, Win32 and AppKit hosts, and `android-activity` on Android) and no longer uses `winit`, so the former local copies `winit-wayland` (tablet aliases, implicit grabs) and `winit-android` (replacement activity loops) and the `sctk-adwaita` title renderer are gone with it. The application paints its own frame and builds Xen without its Wayland title bar (`wayland-frame`). Pen and tablet input on Wayland is now whatever Xen's own Wayland host handles; it was not re-checked on a tablet after the change.
- `zbus` 6: migrate the application's direct Linux sleep and desktop-theme watchers to the maintained integrated wire-format API. Earlier validation covered isolated private-bus sleep and initial/live theme tests, not complete platform behavior.
- `keyring` 3.6.3: the application retains the existing Apple/Windows native and synchronous encrypted Secret Service backends. A [local feature-surface patch](../vendor/keyring/PATCHES.md) removes the unused asynchronous backend and its optional legacy serialization dependencies. Credential APIs, native implementations, lookup precedence and the legacy default-collection fallback are retained. This internal copy does not offer upstream async features; the application's configured features are preserved. The patch notes record the local audit and targeted regressions for that lockfile; they do not establish hosted CI or full platform-runtime behavior.
- `rxing` 0.9.4 (the camera scanner's QR reader): upstream requires `chrono`, which RUSTSEC-2026-0543 marks unmaintained with no fixed release, only to timestamp a result outside its calendar parsing. The [local copy](../vendor/rxing/PATCHES.md) makes `chrono` optional (still enabled by `client_support` and `wasm_support`, which Peersus does not use) and reads that timestamp from the standard clock. The reader, its results and its interface are unchanged; the scanner's tests and the angle probe in `qr.rs` cover the import.

These patches remove dependency chains rather than adding audit exceptions. Earlier passing local audits are not results for this tree, hosted CI, an independent security assessment or proof of complete runtime compatibility.

## Website

See [website staging](website.md). The website build is separate from the desktop and Android release-artifact workflow. Catalog signatures are checked in the application; static-site validation alone does not establish signature authenticity.
