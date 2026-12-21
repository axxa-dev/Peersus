#!/bin/sh
set -eu
# Installs the named Cargo tools on an x86_64 Linux runner from the archives their projects publish, each compared with the
# digest pinned here before it is unpacked. Compiling them took five minutes of every quality gate. A tool's version and
# digest change here and nowhere else. CARGO_INSTALL_ROOT names another place than Cargo's own, as for `cargo install`.
bin=${CARGO_INSTALL_ROOT:-${CARGO_HOME:-$HOME/.cargo}}/bin
mkdir -p "$bin"
for tool in "$@"; do
  case $tool in
    cargo-audit) # 0.22.2
      url=https://github.com/rustsec/rustsec/releases/download/cargo-audit%2Fv0.22.2/cargo-audit-x86_64-unknown-linux-gnu-v0.22.2.tgz
      digest=ab28a1bdb54db4d5d8ad5981cf1f959410370b3d28250dbd35f6a44248620e39 ;;
    cargo-deny) # 0.20.2
      url=https://github.com/EmbarkStudios/cargo-deny/releases/download/0.20.2/cargo-deny-0.20.2-x86_64-unknown-linux-musl.tar.gz
      digest=9f12ed4c49936e09b48bf862b595cde2fe64fcbd9d74dfacac6131ca824c8d5f ;;
    cargo-ndk) # 4.1.2
      url=https://github.com/bbqsrc/cargo-ndk/releases/download/v4.1.2/cargo-ndk-x86_64-unknown-linux-gnu-v4.1.2.tgz
      digest=9451622c4567e8abb2c8005001855e32901c0b716ccdd3a173a4375fd03426e1 ;;
    cargo-nextest) # 0.9.140
      url=https://github.com/nextest-rs/nextest/releases/download/cargo-nextest-0.9.140/cargo-nextest-0.9.140-x86_64-unknown-linux-gnu.tar.gz
      digest=4ee9aaa0d0171a985a5d0eb735b87355894c1c455972e9674fb9fdbd1387c9a3 ;;
    *) echo "install-ci-tools: no pinned archive of $tool" >&2; exit 1 ;;
  esac
  folder=$(mktemp -d)
  curl --fail --location --silent --show-error --retry 3 --output "$folder/archive" "$url"
  echo "$digest  $folder/archive" | sha256sum --check --quiet
  tar -xzf "$folder/archive" -C "$folder"
  # cargo-ndk is several programs, which call each other.
  find "$folder" -type f -name "$tool*" -perm -u+x -exec install -m 755 {} "$bin/" \;
  rm -rf "$folder"
  test -x "$bin/$tool"
done
