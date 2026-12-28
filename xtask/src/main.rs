use std::{
    env, fs,
    path::Path,
    process::{Command, ExitCode},
};
mod bench;
mod catalog;
mod judge;
mod languages;
mod manifest;
mod themes;
mod update;

fn run(program: &str, args: &[&str]) -> Result<(), String> {
    run_with(program, args, &[])
}
/// [`run`] with more environment for this one command, so that a demand made of one test run does not reach the others.
fn run_with(program: &str, args: &[&str], environment: &[(&str, &str)]) -> Result<(), String> {
    eprintln!("+ {program} {}", args.join(" "));
    let status = Command::new(program)
        .args(args)
        .envs(environment.iter().copied())
        .status()
        .map_err(|error| format!("cannot execute {program}: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{program} exited with {status}"))
    }
}
fn cargo(args: &[&str]) -> Result<(), String> {
    run("cargo", args)
}

fn identity_test_directory(target_directory: Option<std::ffi::OsString>) -> std::path::PathBuf {
    target_directory
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| "target".into())
        .join("test-identity")
}

/// Both community APKs use the same app signing key and proof of rotation from the earlier signer.
fn sign_with_app_key(input: &Path, destination: &Path, keystore: &Path) -> Result<(), String> {
    if env::var_os("PEERSUS_ANDROID_SIGNING_PASSWORD").is_none() {
        return Err(
            "PEERSUS_ANDROID_SIGNING_PASSWORD is required with PEERSUS_ANDROID_SIGNING_KEYSTORE"
                .into(),
        );
    }
    let earlier = env::var_os("ANDROID_USER_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| Path::new(&home).join(".android")))
        .ok_or("neither ANDROID_USER_HOME nor HOME is set")?
        .join("debug.keystore");
    let signed = destination.with_extension("signed.apk");
    let (apk_text, signed_text, earlier_text, keystore_text) = (
        input.to_str().ok_or("APK path is not UTF-8")?,
        signed.to_str().ok_or("APK path is not UTF-8")?,
        earlier.to_str().ok_or("debug keystore path is not UTF-8")?,
        keystore.to_str().ok_or("keystore path is not UTF-8")?,
    );
    run(
        "apksigner",
        &[
            "sign",
            "--in",
            apk_text,
            "--out",
            signed_text,
            "--ks",
            earlier_text,
            "--ks-pass",
            "pass:android",
            "--next-signer",
            "--ks",
            keystore_text,
            "--ks-pass",
            "env:PEERSUS_ANDROID_SIGNING_PASSWORD",
            "--lineage",
            "android/signing/lineage.bin",
            "--rotation-min-sdk-version",
            "28",
        ],
    )?;
    std::fs::rename(&signed, destination).map_err(|error| error.to_string())
}

/// Stage exactly the Gradle output requested. Only local debug builds may keep Gradle's signer.
fn stage_community_apk(
    variant: &str,
    built_name: &str,
    name: &str,
    keystore: Option<&Path>,
) -> Result<(), String> {
    let built = Path::new("target/android/gradle/app/outputs/apk/community")
        .join(variant)
        .join(built_name);
    let output = Path::new("target/distribution/android/community").join(variant);
    std::fs::create_dir_all(&output).map_err(|error| error.to_string())?;
    let destination = output.join(name);
    if let Some(key) = keystore {
        sign_with_app_key(&built, &destination, key)
    } else {
        std::fs::copy(&built, &destination)
            .map(|_| ())
            .map_err(|error| format!("{built_name}: {error}"))
    }
}

fn output_directory(profile: &str) -> std::path::PathBuf {
    let mut directory = env::var_os("CARGO_TARGET_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| "target".into());
    if let Some(target) = env::var_os("CARGO_BUILD_TARGET").filter(|target| !target.is_empty()) {
        directory.push(target);
    }
    directory.join(profile)
}

fn android_native(
    flavor: &str,
    extensions: bool,
    development: bool,
    channel: UpdateBuild,
) -> Result<(), String> {
    let destination = format!("target/android/jniLibs/{flavor}");
    if env::var("PEERSUS_ANDROID_PREBUILT").as_deref() == Ok("1") {
        // Gradle refuses to package a distribution that lacks one of its libraries.
        return stage_engine_java();
    }
    let chosen = env::var("PEERSUS_ANDROID_ABI").unwrap_or_default();
    let abis = match chosen.as_str() {
        "" => vec!["arm64-v8a", "x86_64"],
        abi @ ("arm64-v8a" | "x86_64") => vec![abi],
        other => return Err(format!("unknown Android ABI {other:?}")),
    };
    let mut args = vec![
        "ndk",
        // The long form: cargo-ndk 3 spells the short one `-p`, cargo-ndk 4 (the one CI installs) `-P`, and there `-p`
        // is Cargo's package.
        "--platform",
        "30",
        "-o",
        &destination,
    ];
    for abi in &abis {
        args.extend(["-t", abi]);
    }
    args.extend([
        "build",
        "--locked",
        "--release",
        "-p",
        "peersus-ui-android",
        "-p",
        "peersus-plugin-android",
    ]);
    let mut features = Vec::new();
    if extensions {
        features.push("peersus-ui-android/native-extensions");
    }
    if development {
        features.push("peersus-ui-android/development-diagnostics");
        if env::var("PEERSUS_PRIVATE_STORE_BUILD").as_deref() == Ok("1") {
            features.push("peersus-ui-android/private-store");
        }
    } else {
        features.push("peersus-ui-android/production-diagnostics");
    }
    features.extend(match channel {
        UpdateBuild::Development => Some("peersus-ui-android/development-channel"),
        UpdateBuild::PreRelease => Some("peersus-ui-android/default-prerelease-channel"),
        UpdateBuild::Stable => None,
    });
    let joined_features = features.join(",");
    if !features.is_empty() {
        args.extend(["--features", &joined_features]);
    }
    cargo(&args)?;
    if extensions {
        let mut loader = vec!["scripts/build-android-native.py", "--output", &destination];
        for abi in &abis {
            loader.extend(["--abi", abi]);
        }
        run("python3", &loader)?;
    }
    stage_engine_java()
}

/// The folder of the one `xen-ui` package in `cargo metadata`'s output.
fn engine_package_directory(metadata: &serde_json::Value) -> Result<std::path::PathBuf, String> {
    let mut manifests = metadata["packages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|package| package["name"] == "xen-ui")
        .filter_map(|package| package["manifest_path"].as_str());
    match (manifests.next(), manifests.next()) {
        (Some(manifest), None) => Path::new(manifest)
            .parent()
            .map(Path::to_path_buf)
            .ok_or_else(|| format!("xen-ui manifest has no folder: {manifest}")),
        (None, _) => Err("the build resolves no xen-ui package".into()),
        (Some(_), Some(_)) => Err("the build resolves more than one xen-ui package".into()),
    }
}

/// Gradle compiles the engine's activity class from the same `xen-ui` version the native library was built with:
/// the class is copied from the resolved package, never kept in this repository.
fn stage_engine_java() -> Result<(), String> {
    let output = Command::new("cargo")
        .args(["metadata", "--format-version", "1", "--locked"])
        .output()
        .map_err(|error| format!("cargo metadata: {error}"))?;
    if !output.status.success() {
        return Err(format!("cargo metadata exited with {}", output.status));
    }
    let metadata = serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("cargo metadata: {error}"))?;
    let source = engine_package_directory(&metadata)?.join("android/java");
    let destination = Path::new("target/android/xen-java");
    if destination.exists() {
        fs::remove_dir_all(destination)
            .map_err(|error| format!("{}: {error}", destination.display()))?;
    }
    let mut pending = vec![source.clone()];
    let mut copied = 0;
    while let Some(folder) = pending.pop() {
        let entries =
            fs::read_dir(&folder).map_err(|error| format!("{}: {error}", folder.display()))?;
        for entry in entries {
            let path = entry
                .map_err(|error| format!("{}: {error}", folder.display()))?
                .path();
            if path.is_dir() {
                pending.push(path);
            } else if path
                .extension()
                .is_some_and(|extension| extension == "java")
            {
                let relative = path
                    .strip_prefix(&source)
                    .map_err(|error| error.to_string())?;
                let target = destination.join(relative);
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent)
                        .map_err(|error| format!("{}: {error}", parent.display()))?;
                }
                fs::copy(&path, &target)
                    .map_err(|error| format!("{}: {error}", target.display()))?;
                copied += 1;
            }
        }
    }
    if copied == 0 {
        return Err(format!("no Java source in {}", source.display()));
    }
    Ok(())
}

/// Compile the read-only demo and its measuring examples, absent from product builds.
const DEVELOPMENT_INTERFACE: &[&str] = &[
    "--locked",
    "-p",
    "peersus-ui",
    "--all-targets",
    "--features",
    "demo",
];

#[derive(Clone, Copy)]
enum UpdateBuild {
    Development,
    PreRelease,
    Stable,
}

/// Release builds can override the development tasks' default, independently of the extension store.
fn update_build() -> Result<UpdateBuild, String> {
    match env::var("PEERSUS_UPDATE_CHANNEL") {
        Err(env::VarError::NotPresent) => Ok(UpdateBuild::Development),
        Ok(channel) => match channel.as_str() {
            "" | "dev" => Ok(UpdateBuild::Development),
            "pre" => Ok(UpdateBuild::PreRelease),
            "stable" => Ok(UpdateBuild::Stable),
            _ => Err(format!(
                "unknown PEERSUS_UPDATE_CHANNEL {channel:?}: expected dev, pre, or stable"
            )),
        },
        Err(error) => Err(format!("invalid PEERSUS_UPDATE_CHANNEL: {error}")),
    }
}

fn desktop_build_args(task: &str, private_store: bool, channel: UpdateBuild) -> Vec<&'static str> {
    let mut args = vec![
        "build",
        "--locked",
        "-p",
        "peersus-ui",
        "-p",
        "peersus-app",
        "-p",
        "peersus-plugin-runtime",
        "-p",
        "peersus-plugin-canvas",
        "-p",
        "peersus-store-fetch",
        "-p",
        "peersus-diag",
    ];
    if cfg!(target_os = "linux") {
        args.extend(["-p", "peersus-mount"]);
    }
    if task != "dev" {
        args.push("--release");
    }
    match task {
        "build" => args.extend(["--features", "peersus-app/production-diagnostics"]),
        "dev" | "dev-deploy" => args.extend([
            "--features",
            "peersus-app/development-diagnostics,peersus-ui/development-diagnostics,peersus-plugin-runtime/development-diagnostics,peersus-plugin-canvas/development-diagnostics",
        ]),
        _ => unreachable!(),
    }
    // Release jobs use the optimized development task; channel and diagnostics are independent.
    if matches!(task, "dev" | "dev-deploy") {
        if private_store {
            args.extend([
                "--features",
                "peersus-ui/private-store,peersus-app/private-store,peersus-store-fetch/private-store",
            ]);
        }
        match channel {
            UpdateBuild::Development => {
                args.extend(["--features", "peersus-app/development-channel"])
            }
            UpdateBuild::PreRelease => {
                args.extend(["--features", "peersus-app/default-prerelease-channel"])
            }
            UpdateBuild::Stable => {}
        }
    }
    args
}

/// Unsigned release packages and bundle of each distribution (its name, and that name in Gradle's tasks) from the native
/// libraries in place, and their inspection.
fn android_package(distributions: &[(&str, &str)]) -> Result<(), String> {
    let gradle = |splits: Option<&str>, action: &str, checks: &[&str]| {
        let tasks: Vec<String> = distributions
            .iter()
            .map(|(_, name)| format!("{action}{name}Release"))
            .collect();
        // `--stacktrace` prints the cause of a failure, which Gradle otherwise leaves out when it has no message (CI's
        // `packagePlayRelease`, E-147); a run that passes prints nothing more.
        let mut args = vec![
            "android/gradlew",
            "--project-dir",
            "android",
            "--no-daemon",
            "--stacktrace",
        ];
        args.extend(splits);
        args.extend(tasks.iter().map(String::as_str));
        args.extend(checks);
        run("sh", &args)
    };
    // Separate invocations passed after the combined task failed in buildReleasePreBundle.
    gradle(
        Some("-PpeersusReleaseSplits=true"),
        "assemble",
        &["verifyStoreTransport"],
    )?;
    gradle(None, "bundle", &[])?;
    let mut inspection = vec![
        "scripts/inspect-android.py",
        "target/android/gradle/app/outputs",
        "target/distribution/android-size.json",
    ];
    for &(flavor, _) in distributions {
        inspection.extend(["--distribution", flavor]);
    }
    run("python3", &inspection)
}

fn task(name: &str) -> Result<(), String> {
    match name {
        "fmt" => {
            cargo(&["fmt", "--all", "--", "--check"])?;
            cargo(&[
                "fmt",
                "--manifest-path",
                "templates/canvas-guest/Cargo.toml",
                "--",
                "--check",
            ])
        }
        "check" => {
            cargo(&[
                "check",
                "--locked",
                "--workspace",
                "--all-targets",
                "--exclude",
                "peersus-ui-android",
            ])?;
            cargo(&[&["check"], DEVELOPMENT_INTERFACE].concat())
        }
        "clippy" => {
            cargo(&[
                "clippy",
                "--locked",
                "--workspace",
                "--all-targets",
                "--exclude",
                "peersus-ui-android",
                "--",
                "-D",
                "warnings",
            ])?;
            cargo(
                &[
                    &["clippy"],
                    DEVELOPMENT_INTERFACE,
                    &["--", "-D", "warnings"],
                ]
                .concat(),
            )
        }
        // Two halves of about the same length, which CI runs on two machines at once.
        "test" => {
            task("test-workspace")?;
            task("test-features")
        }
        "test-workspace" => {
            // The host gate exercises the generic SDK guest. Independent extension
            // sources and their acceptance gates live on the extensions branch.
            bench::build_hello_guest()?;
            bench::build_canvas_guest()?;
            // nextest runs each test in a process of its own and all test programs at once: the same tests, the
            // workspace in about a third of the time. It runs no documentation tests, so Cargo's own runner
            // keeps those.
            cargo(&[
                "nextest",
                "run",
                "--locked",
                "--workspace",
                "--exclude",
                "peersus-ui-android",
            ])?;
            cargo(&[
                "test",
                "--locked",
                "--doc",
                "--workspace",
                "--exclude",
                "peersus-ui-android",
            ])
        }
        "test-features" => {
            // Xen screen tests run in the default workspace gate. Exercise the additional
            // fixture and timing paths, which require the development-only feature.
            // Library tests only: an integration test would make Cargo build the program with
            // the feature on, in the place where the ordinary development build is expected.
            cargo(&[
                "nextest",
                "run",
                "--locked",
                "-p",
                "peersus-ui",
                "--features",
                "demo",
                "--lib",
                "--",
                "demo::",
                "probe::",
            ])?;
            // Integration tests build an executable with an ephemeral identity. Cargo would
            // otherwise replace the ordinary executable in the shared development directory.
            let isolated = identity_test_directory(env::var_os("CARGO_TARGET_DIR"));
            let isolated = isolated
                .to_str()
                .ok_or("test output directory is not valid UTF-8")?;
            cargo(&[
                "nextest",
                "run",
                "--locked",
                "-p",
                "peersus-app",
                "--features",
                "test-plugin,test-identity",
                "--target-dir",
                isolated,
            ])
        }
        "audit" => cargo(&["audit", "--deny", "warnings"]),
        "metadata" => {
            run("python3", &["scripts/test-gen-docs.py"])?;
            run("python3", &["scripts/gen-docs.py", "--check"])?;
            run("python3", &["scripts/test-gen-architecture-map.py"])?;
            run("python3", &["scripts/package-metadata.py", "check"])?;
            // Modules of one crate that need each other: Cargo refuses that between crates and nothing does within one.
            run("python3", &["scripts/module-cycles.py"])?;
            run("python3", &["scripts/test-inspect-android.py"])?;
            run("python3", &["scripts/test-stage-linux.py"])?;
            run("python3", &["scripts/test-stage-macos.py"])?;
            run("python3", &["scripts/test-root-helpers.py"])?;
            run("python3", &["scripts/test-dev.py"])?;
            run("python3", &["scripts/test-deploy.py"])?;
            run("python3", &["scripts/test-sync-github.py"])?;
            run("python3", &["scripts/test-memory-gate.py"])?;
            run("python3", &["scripts/test-site-preview.py"])?;
            run("python3", &["scripts/test-deploy-site.py"])?;
            run("python3", &["scripts/test-catalog-fixtures.py"])?;
            run("python3", &["scripts/test-extension-source.py"])?;
            run("python3", &["scripts/test-first-party-extensions.py"])?;
            run("python3", &["scripts/test-extension-admission.py"])?;
            run("python3", &["scripts/test-prune-extension-releases.py"])?;
            run("python3", &["scripts/test-extension-impact.py"])?;
            run("python3", &["scripts/test-update-resource-impact.py"])?;
            run("python3", &["scripts/test-review-readiness.py"])?;
            run("python3", &["scripts/test-extension-ownership.py"])?;
            run("python3", &["scripts/test-prepare-extension-branch.py"])?;
            run("python3", &["scripts/test-package-native-extension.py"])?;
            run("python3", &["scripts/test-triage-pull-request.py"])?;
            run("python3", &["scripts/test-ci-runner.py"])?;
            run("python3", &["scripts/test-play-upload.py"])?;
            run("python3", &["scripts/test-prune-dev-releases.py"])?;
            run("python3", &["scripts/test-dependency-news.py"])?;
            run("python3", &["scripts/test-dependency-roll.py"])?;
            run("python3", &["scripts/test-extension-tools.py"])
        }
        "gate" => {
            // No "check" here: clippy compiles the same crates and targets and stops on the same errors, and it
            // shares none of that work with `cargo check`, so the gate would do it twice. `check` stays a task
            // of its own, the quick one while writing.
            for gate in ["fmt", "metadata", "clippy", "test", "audit"] {
                task(gate)?;
            }
            Ok(())
        }
        "build" | "dev" | "dev-deploy" => {
            let args = desktop_build_args(
                name,
                env::var("PEERSUS_PRIVATE_STORE_BUILD").as_deref() == Ok("1"),
                if name == "build" {
                    UpdateBuild::Stable
                } else {
                    update_build()?
                },
            );
            cargo(&args)?;
            if cfg!(unix) {
                task(if name == "dev" {
                    "native-host-dev"
                } else {
                    "native-host"
                })?;
            }
            Ok(())
        }
        "native-host" | "native-host-dev" => {
            if !cfg!(unix) {
                return Err("the native helper currently requires a Unix platform".to_owned());
            }
            let output = output_directory(if name == "native-host" {
                "release"
            } else {
                "debug"
            })
            .join("peersus-native-host");
            std::fs::create_dir_all(output.parent().expect("release directory"))
                .map_err(|error| error.to_string())?;
            let output = output
                .to_str()
                .ok_or("non-UTF8 native helper output path")?;
            let compiler = env::var("CC").unwrap_or_else(|_| "cc".to_owned());
            let mut arguments = vec![
                "-std=c11",
                "-O2",
                "-Wall",
                "-Wextra",
                "-Werror",
                "-fstack-protector-strong",
                "-fPIE",
            ];
            // ELF linkers take `-pie` and the read-only relocations; Apple's links every program position independent and has
            // neither option (`-pie` unused is an error under `-Werror`, `-z` unknown to its linker).
            if !cfg!(target_os = "macos") {
                arguments.push("-pie");
            }
            arguments.push("crates/peersus-plugin-runtime/native/host.c");
            if !cfg!(target_os = "macos") {
                arguments.push("-Wl,-z,relro,-z,now");
            }
            arguments.extend(["-ldl", "-o", output]);
            run(&compiler, &arguments)
        }
        "flatpak" => run("python3", &["scripts/package-metadata.py", "flatpak"]),
        "upload-wasm" => run("python3", &["scripts/package-upload-wasm.py"]),
        "android-dev-native" => android_native("community", true, true, update_build()?),
        "android-dev-apk" => {
            let private_store = env::var("PEERSUS_PRIVATE_STORE_BUILD").as_deref() == Ok("1");
            // One package per ABI instead of one holding both: what a release carries, since each must fit the
            // updater's single-artifact bound. A device install still takes the default universal package.
            let split = env::var("PEERSUS_ANDROID_ABI_SPLIT").as_deref() == Ok("1");
            // Packaging alone, after an earlier native build, must not depend on what that build left behind.
            stage_engine_java()?;
            run(
                "sh",
                &[
                    "android/gradlew",
                    "--project-dir",
                    "android",
                    "--no-daemon",
                    if private_store {
                        "-PpeersusPrivateStore=true"
                    } else {
                        "-PpeersusPrivateStore=false"
                    },
                    if split {
                        "-PpeersusReleaseSplits=true"
                    } else {
                        "-PpeersusReleaseSplits=false"
                    },
                    "assembleCommunityDebug",
                    "verifyStoreTransport",
                ],
            )?;
            let key = env::var_os("PEERSUS_ANDROID_SIGNING_KEYSTORE");
            let names: &[&str] = if split {
                &[
                    "app-community-arm64-v8a-debug.apk",
                    "app-community-x86_64-debug.apk",
                ]
            } else {
                &["app-community-debug.apk"]
            };
            for name in names {
                stage_community_apk("debug", name, name, key.as_deref().map(Path::new))?;
            }
            Ok(())
        }
        "android-dev" => {
            task("android-dev-native")?;
            task("android-dev-apk")
        }
        "android-release-apks" => {
            let key = env::var_os("PEERSUS_ANDROID_SIGNING_KEYSTORE")
                .filter(|key| !key.is_empty())
                .ok_or("PEERSUS_ANDROID_SIGNING_KEYSTORE is required to build release APKs")?;
            // One set of public, production native libraries for the selected channel.
            // Android's debug flag is a packaging choice, not a different Rust build or a different identity.
            task("android-libraries-community")?;
            run(
                "sh",
                &[
                    "android/gradlew",
                    "--project-dir",
                    "android",
                    "--no-daemon",
                    "--stacktrace",
                    "-PpeersusPrivateStore=false",
                    "-PpeersusReleaseSplits=true",
                    "assembleCommunityRelease",
                    "assembleCommunityDebug",
                    "verifyStoreTransport",
                ],
            )?;
            for abi in ["arm64-v8a", "x86_64"] {
                let debug = format!("app-community-{abi}-debug.apk");
                stage_community_apk(
                    "release",
                    &format!("app-community-{abi}-release-unsigned.apk"),
                    &format!("app-community-{abi}-release.apk"),
                    Some(Path::new(&key)),
                )?;
                stage_community_apk("debug", &debug, &debug, Some(Path::new(&key)))?;
            }
            Ok(())
        }
        // The native libraries of each release distribution. A release builds them on a machine per ABI
        // (PEERSUS_ANDROID_ABI) and packages them on another (PEERSUS_ANDROID_PREBUILT=1).
        "android-libraries-play" => android_native("play", false, false, UpdateBuild::Stable),
        "android-libraries-community" => android_native("community", true, false, update_build()?),
        "android" => {
            task("android-libraries-play")?;
            android_native("community", true, false, UpdateBuild::Stable)?;
            android_package(&[("play", "Play"), ("community", "Community")])
        }
        // What Google Play receives, without building the other distribution.
        "android-play" => {
            task("android-libraries-play")?;
            android_package(&[("play", "Play")])
        }
        "bench-build" => bench::build(),
        "bench-fixture" => bench::build_canvas_guest(),
        "bench-fixtures" => {
            bench::build_hello_guest()?;
            bench::build_canvas_guest()
        }
        "bench-extension-build" => bench::build_guest_window(),
        "help" | "--help" | "-h" => {
            println!(
                "cargo xtask [TASK ...]\nTasks: gate fmt metadata check clippy test test-workspace test-features audit build dev native-host native-host-dev flatpak android android-play android-libraries-play android-libraries-community android-release-apks android-dev android-dev-native android-dev-apk upload-wasm check-manifest help\nGate is local/CI identical; build checks compilation, not desktop/device operation.\nandroid creates UNSIGNED release APKs/AABs, android-play only Google Play's; android-release-apks signs normal and debuggable community packages per ABI with the app key. android-dev packages the debuggable community APK for local development. No task installs or uninstalls an application.\nupload-wasm builds a manually approved Android development extension archive; never installs, signs or uploads.\nFlatpak exports a LOCAL unsigned repository and bundle; never uploads.\n\ncargo xtask check-manifest <package-folder-or-manifest-file>\n  Scripts and CI: refuses a package whose manifest lacks a valid licence-and-notice agreement, using the application's own validation.\ncargo xtask catalog-keygen --out PATH\n  Maintainer-only. Makes the catalog signing seed (0600, never printed) and prints the PUBLIC key.\ncargo xtask catalog-sign --archive A --report R --out DIR [--previous C]\n  Maintainer-only (protected CI). Signs the extension catalog; the key is read only from CATALOG_SIGNING_KEY."
            );
            println!(
                "\ncargo xtask languages-offer [DIRECTORY]\n  Writes languages.json, the offer of one release's language files (default languages/<version>/ of a local copy of the languages branch): each language, the name it gives itself and how many template messages it translates. Problems are printed; the files are offered for what fits.\ncargo xtask check-languages [DIRECTORY]\n  CI on the languages branch: fails when a file does not fit the template (crates/peersus-ui/languages/messages.pot) or languages.json is not the offer of its files."
            );
            println!(
                "\ncargo xtask themes-offer [DIRECTORY]\n  Writes themes.json, the list of the themes that are offered, out of the theme files beside it (default themes/, a local copy of that directory of the themes branch). A file that cannot be offered is printed and left out.\ncargo xtask check-themes [DIRECTORY]\n  CI on the themes branch: fails when a file is no theme, its words could not be read, two have one name, or themes.json is not the list of its files."
            );

            println!(
                "\ncargo xtask bench [--seconds=N] [--save=NAME] [--compare=NAME] [--sizes] [--programs=DIR] [--no-build] [--no-window] [--on-screen] [--with-surface=DIR] [--measure-programs=DIR]\n  Builds and measures synthetic application workloads (bench-build only builds). --sizes adds desktop executable sizes; --with-surface uses the same prepared Canvas fixture for each revision. --measure-programs measures actual staged desktop executables on Linux against the fixed repository fixtures; it requires a staged test-identity owner and private Xvfb.\ncargo xtask bench-compare (--base=NAME[,NAME…] | --no-baseline) --head=NAME[,NAME…] [--markdown=PATH]\n  Compares kept samples from the same runner. Fails for a blocking regression or an inconclusive comparison."
            );
            println!(
                "\ncargo xtask bench --map-zoom=MANIFEST --map-wasm=MODULE [--programs=DIR] [--steps=N] [--interval-ms=N]\n  Linux only. Measures the real window, owner and Wasm helper on regional and street Location pages on private Xvfb. Uses a fixed position and tile fixture without installing an extension. Writes target/bench/map-zoom.json."
            );
            println!(
                "\ncargo xtask bench --surface [--seconds=N] [--programs=DIR|--no-build] [--on-screen] [--save=NAME]\n  Linux only. Measures the real Canvas window, owner and WASM helper. Writes target/bench/canvas.json and canvas.png. bench-fixture builds just the Canvas module.\ncargo xtask bench --extension=INPUT [--programs=DIR|--no-build] [--seconds=N] [--save=NAME] [--package-report=JSON]\n  Linux only. Measures startup and idle on a disposable owner/window and a reviewed WASM module without a live session or grants. bench-extension-build builds the trusted window and interpreters."
            );
            Ok(())
        }
        other => Err(format!("unknown task {other:?}; use cargo xtask help")),
    }
}
fn main() -> ExitCode {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root");
    if let Err(error) = env::set_current_dir(root) {
        eprintln!("{error}");
        return ExitCode::FAILURE;
    }
    let tasks: Vec<_> = env::args().skip(1).collect();
    // The catalog and bench tasks take options, so they are not one of the name-only tasks below.
    let optioned = tasks.first().map(String::as_str);
    if matches!(
        optioned,
        Some(
            "catalog-sign"
                | "catalog-keygen"
                | "update-sign"
                | "update-keygen"
                | "bench"
                | "bench-compare"
                | "check-manifest"
                | "languages-offer"
                | "check-languages"
                | "themes-offer"
                | "check-themes"
        )
    ) {
        let result = match optioned {
            Some("catalog-sign") => catalog::run(&tasks[1..]),
            Some("catalog-keygen") => catalog::keygen(&tasks[1..]),
            Some("update-sign") => update::run(&tasks[1..]),
            Some("update-keygen") => update::keygen(&tasks[1..]),
            Some("check-manifest") => manifest::run(&tasks[1..]),
            Some("bench-compare") => bench::compare(&tasks[1..]),
            Some("languages-offer") => languages::write(&tasks[1..]),
            Some("check-languages") => languages::check(&tasks[1..]),
            Some("themes-offer") => themes::write(&tasks[1..]),
            Some("check-themes") => themes::check(&tasks[1..]),
            _ => bench::run(&tasks[1..]),
        };
        return match result {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("xtask: {error}");
                ExitCode::FAILURE
            }
        };
    }
    for name in if tasks.is_empty() {
        vec!["help".to_owned()]
    } else {
        tasks
    } {
        if let Err(error) = task(&name) {
            eprintln!("xtask: {error}");
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::{
        UpdateBuild, desktop_build_args, engine_package_directory, identity_test_directory,
    };
    use std::path::PathBuf;

    #[test]
    fn desktop_release_checks_that_diagnostics_are_off_and_development_tasks_enable_them() {
        let release = desktop_build_args("build", true, UpdateBuild::PreRelease);
        assert!(release.contains(&"--release"));
        assert!(release.contains(&"peersus-app/production-diagnostics"));
        assert!(
            !release
                .iter()
                .any(|arg| arg.contains("/development-diagnostics"))
        );
        for (task, optimized) in [("dev", false), ("dev-deploy", true)] {
            let args = desktop_build_args(task, false, UpdateBuild::Development);
            assert_eq!(args.contains(&"--release"), optimized);
            assert!(!args.contains(&"peersus-app/production-diagnostics"));
            let features = args
                .windows(2)
                .find_map(|pair| (pair[0] == "--features").then_some(pair[1]))
                .unwrap();
            for package in [
                "peersus-app",
                "peersus-ui",
                "peersus-plugin-runtime",
                "peersus-plugin-canvas",
            ] {
                assert!(
                    features
                        .split(',')
                        .any(|feature| feature == format!("{package}/development-diagnostics"))
                );
            }
        }
        for task in ["dev", "dev-deploy"] {
            assert!(
                desktop_build_args(task, true, UpdateBuild::Development)
                    .contains(&"peersus-ui/private-store,peersus-app/private-store,peersus-store-fetch/private-store")
            );
            assert!(
                !desktop_build_args(task, false, UpdateBuild::Development)
                    .iter()
                    .any(|arg| arg.contains("private-store"))
            );
        }
        // A product build is public with default Stable and reads only the public store.
        assert!(
            !desktop_build_args("build", true, UpdateBuild::PreRelease)
                .iter()
                .any(|arg| arg.contains("private-store") || arg.contains("-channel"))
        );
        // Release jobs select their build identity without affecting the catalog.
        for private_store in [false, true] {
            for (channel, feature) in [
                (
                    UpdateBuild::Development,
                    Some("peersus-app/development-channel"),
                ),
                (
                    UpdateBuild::PreRelease,
                    Some("peersus-app/default-prerelease-channel"),
                ),
                (UpdateBuild::Stable, None),
            ] {
                let args = desktop_build_args("dev-deploy", private_store, channel);
                assert_eq!(
                    args.into_iter().find(|arg| arg.ends_with("-channel")),
                    feature
                );
            }
        }
    }

    #[test]
    fn the_engine_java_comes_from_exactly_one_resolved_package() {
        let package = |name: &str, manifest: &str| serde_json::json!({ "name": name, "manifest_path": manifest });
        let one = serde_json::json!({ "packages": [
            package("xen-kit", "/registry/xen-kit-1/Cargo.toml"),
            package("xen-ui", "/registry/xen-ui-1/Cargo.toml"),
        ] });
        assert_eq!(
            engine_package_directory(&one),
            Ok(PathBuf::from("/registry/xen-ui-1"))
        );
        let none = serde_json::json!({ "packages": [package("xen-kit", "/registry/xen-kit-1/Cargo.toml")] });
        assert!(engine_package_directory(&none).is_err());
        assert!(engine_package_directory(&serde_json::json!({})).is_err());
        let two = serde_json::json!({ "packages": [
            package("xen-ui", "/registry/xen-ui-1/Cargo.toml"),
            package("xen-ui", "/registry/xen-ui-2/Cargo.toml"),
        ] });
        assert!(engine_package_directory(&two).is_err());
    }

    #[test]
    fn ephemeral_identity_outputs_never_replace_the_product_executable() {
        for root in [None, Some("target/ui".into()), Some("custom cache".into())] {
            let product = root
                .clone()
                .map(PathBuf::from)
                .unwrap_or_else(|| "target".into());
            let isolated = identity_test_directory(root);
            assert_eq!(isolated.parent(), Some(product.as_path()));
            for triple in ["x86_64-unknown-linux-gnu", "x86_64-pc-windows-gnu"] {
                for profile in ["debug", "release"] {
                    assert_ne!(
                        product.join(triple).join(profile).join("peersus"),
                        isolated.join(triple).join(profile).join("peersus")
                    );
                }
            }
        }
    }
}
