# rustls-platform-verifier (Android library)

Source: https://github.com/rustls/rustls-platform-verifier, tag `v/0.7.1` (commit `252e25161a91af476cbea620e29d277592d27ec7`),
directory `android/rustls-platform-verifier/`. At that tag `android-release-support` (the crate
`rustls-platform-verifier-android` in `Cargo.lock`) is version 0.2.0, the AAR this source replaces. `CertificateVerifier.kt` is
git blob `618f5eef30b4e5f305b00fbbc3bc019ca39da5ea`, the same as upstream's at that tag.
Licence: MIT or Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`, copied from the same tag).

Copied unchanged: `src/main/java/org/rustls/platformverifier/CertificateVerifier.kt`, `src/main/AndroidManifest.xml`,
`src/main/res/xml/network_security_config.xml` (blob `b245638d64d668799a5e61dc522ac2ff2ca3fd5e`: cleartext only to the
certificate revocation list hosts the verifier must reach, as in the AAR) and `proguard-rules.pro`.

Replaced: `build.gradle`. Upstream's builds the library together with its test-only native library and ktlint; here only the
library is built, with this project's SDK levels and `TEST = false`. `proguard-rules.pro` is kept for reference but not passed on
as consumer rules: it starts with the global `-dontobfuscate`, which a library may not give an application (the release build
fails on it). The application's own `proguard-rules.pro` keeps `org.rustls.platformverifier.**`.

Why: the application used the prebuilt `org.rustls:rustls-platform-verifier:0.2.0` AAR from upstream's GitHub-hosted Maven
directory. Building it from source removes that repository and the only prebuilt Java/Kotlin class in the APK.

Updating: when `rustls-platform-verifier` in `Cargo.lock` moves, copy the three files above from the matching tag and keep this
`build.gradle`.
