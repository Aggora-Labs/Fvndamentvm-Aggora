#!/usr/bin/env bash
# Story 28.1: the release build itself. It runs INSIDE the pinned image and nowhere else (toolchain/release_build.sh starts it): the source is at /src,
# the result goes to /out. Every path below is fixed, so that no path of the machine that runs it can reach a file.
set -euo pipefail
die() { echo "release_inside: $*" >&2; exit 1; }
say() { echo "== $*"; }
[ -f /.dockerenv ] && [ "$(id -u)" = 0 ] && [ -d /src/toolchain ] && [ -d /out ] || die "run this through toolchain/release_build.sh"

ROOT=/tmp/agc-release
# Start again with an empty environment: no RUSTFLAGS, CFLAGS, network choice or cargo setting of the caller survives.
if [ "${AGC_RELEASE_CLEAN:-}" != 1 ]; then
  exec env -i AGC_RELEASE_CLEAN=1 PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin HOME="$ROOT/home" LANG=C.UTF-8 LC_ALL=C TZ=UTC \
    HOST_UID="${HOST_UID:-0}" HOST_GID="${HOST_GID:-0}" ${CARGO_BUILD_JOBS:+CARGO_BUILD_JOBS="$CARGO_BUILD_JOBS"} ${AGC_SIGN_ONLY:+AGC_SIGN_ONLY="$AGC_SIGN_ONLY"} bash "$0"
fi
umask 022
mkdir -p "$HOME"
# shellcheck disable=SC1091
source /src/toolchain/pins.env
# shellcheck disable=SC1091
source /src/toolchain/release.env

say "system packages, from Ubuntu's snapshot $RELEASE_APT_SNAPSHOT"
rm -f /etc/apt/sources.list /etc/apt/sources.list.d/*
cat > /etc/apt/sources.list.d/snapshot.sources <<SOURCES
Types: deb
URIs: https://snapshot.ubuntu.com/ubuntu/$RELEASE_APT_SNAPSHOT
Suites: noble noble-updates noble-security
Components: main universe
Signed-By: /usr/share/keyrings/ubuntu-archive-keyring.gpg
Check-Valid-Until: no
SOURCES
export DEBIAN_FRONTEND=noninteractive
apt=(apt-get -qq -o APT::Update::Error-Mode=any -o Acquire::Retries=5)
# The bare image has no certificates, so the one package that brings them is fetched without checking the server's certificate. What it installs is
# still checked: apt verifies the archive's signature, and every package's hash against the signed index.
"${apt[@]}" -o Acquire::https::Verify-Peer=false update
"${apt[@]}" -o Acquire::https::Verify-Peer=false install -y --no-install-recommends ca-certificates >/dev/null
"${apt[@]}" update
"${apt[@]}" install -y --no-install-recommends build-essential cmake pkg-config protobuf-compiler libprotobuf-dev libssl-dev libsqlite3-dev libudev-dev \
  perl git curl >/dev/null

fetch() { curl -sSfL --retry 5 --retry-all-errors "$@"; }
check() { echo "$1  $2" | sha256sum -c --quiet || die "$2 does not match its pin"; }
dl="$ROOT/dl"; mkdir -p "$dl"

say "Rust $RUST_VERSION"
export RUSTUP_HOME="$ROOT/rustup" CARGO_HOME="$ROOT/cargo"
fetch -o "$dl/rustup-init" "https://static.rust-lang.org/rustup/archive/$RUSTUP_VERSION/x86_64-unknown-linux-gnu/rustup-init"
check "$RUSTUP_INIT_SHA256" "$dl/rustup-init"
chmod +x "$dl/rustup-init"
"$dl/rustup-init" -y -q --no-modify-path --profile minimal --default-toolchain "$RUST_VERSION"
export PATH="$CARGO_HOME/bin:$PATH"

# Story 26.4: AGC_SIGN_ONLY (set by toolchain/build_agc_sign.sh) builds the signing tool alone, which needs neither Go nor the setup points.
if [ -z "${AGC_SIGN_ONLY:-}" ]; then
say "Go $GO_VERSION"
fetch -o "$dl/go.tgz" "$GO_URL"
check "$GO_TARBALL_SHA256" "$dl/go.tgz"
mkdir -p "$HOME/toolchains"
tar -xzf "$dl/go.tgz" -C "$HOME/toolchains"

say "the setup points (Aztec's Ignition), checked against their pins"
crs="$ROOT/crs"; mkdir -p "$crs"
if [ -f /crs/bn254_g1.dat ] && [ -f /crs/bn254_g2.dat ]; then
  cp /crs/bn254_g1.dat /crs/bn254_g2.dat "$crs/"
else
  fetch -r 0-268435455 -o "$crs/bn254_g1.dat" https://crs.aztec.network/g1.dat
  fetch -o "$crs/bn254_g2.dat" https://crs.aztec.network/g2.dat
fi
check "$BN254_CRS_SHA256" "$crs/bn254_g1.dat"
check "$BN254_G2_SHA256" "$crs/bn254_g2.dat"
fi

say "the source"
git config --global --add safe.directory '*'
src="$ROOT/src"
git clone --quiet --no-local /src "$src"
commit="$(git -C "$src" rev-parse HEAD)"

# Everything that could make two builds differ, set in one place.
SOURCE_DATE_EPOCH="$(git -C "$src" show -s --format=%ct HEAD)"; export SOURCE_DATE_EPOCH
export CARGO_INCREMENTAL=0
# One CPU baseline for Rust, C and C++ (no `native`); no linker build id; the fixed build path is written as /agc.
export RUSTFLAGS="-C target-cpu=x86-64 -C link-arg=-Wl,--build-id=none --remap-path-prefix=$ROOT=/agc"
export CFLAGS="-march=x86-64 -mtune=generic -ffile-prefix-map=$ROOT=/agc"
export CXXFLAGS="$CFLAGS"
# The `const-random` macro (in the node's dependency tree) draws a random number AT COMPILE TIME unless this is set.
export CONST_RANDOM_SEED=agc-release
# The node is built for TestNet and LocalNet; it refuses MainNet (node/common/src/network_check.rs).
export TARI_TARGET_NETWORK=testnet
export GOTOOLCHAIN=local GOAMD64=v1

# Story 26.4: the founder's signing tool alone, in the same system and the same environment as a release, so that two machines can compare one sha256.
if [ -n "${AGC_SIGN_ONLY:-}" ]; then
  say "agc_sign (no feature flag: every test feature is off)"
  (cd "$src/node" && cargo build --locked --release -p agc_node --bin agc_sign)
  bash "$src/testnet/scripts/check_no_localnet_seed.sh" "$src/node/target/release/agc_sign"
  install -m 0755 "$src/node/target/release/agc_sign" /out/agc_sign
  {
    echo "commit $commit"
    echo "image $RELEASE_IMAGE"
    echo "apt_snapshot $RELEASE_APT_SNAPSHOT"
    rustc -vV | sed 's/^/rustc: /'
    echo "needs: agc_sign: $(readelf -d /out/agc_sign | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p' | sort | tr '\n' ' ')"
  } > /out/MANIFEST.txt
  dpkg-query -W -f='${Package} ${Version}\n' | sort > /out/packages.txt
  (cd /out && sha256sum agc_sign MANIFEST.txt packages.txt > SHA256SUMS)
  chown "$HOST_UID:$HOST_GID" /out/*
  say "done: commit $commit"
  cat /out/SHA256SUMS
  exit 0
fi

say "agc_node and agc_miner (no feature flag: every test feature is off)"
(cd "$src/node" && cargo build --locked --release -p agc_node --bin agc_node --bin agc_miner)
say "agc-wallet"
# The wallet has no build script: `--version` takes its commit from here (Story 28.7).
(cd "$src/wallet" && AGC_COMMIT="$commit" cargo build --locked --release --bin agc-wallet)
say "agc_prover and the proving keys, each against its pin"
assets="$ROOT/assets"
AGC_CRS_DIR="$crs" bash "$src/circuits/plonk/cmd/agc_prover/install.sh" "$assets" >/dev/null
cmp "$assets/agc_payment.vk" "$src/circuits/plonk/vk/agc_payment.vk" || die "the one-input verification key is not the committed one"
cmp "$assets/agc_payment2.vk" "$src/circuits/plonk/vk/agc_payment2.vk" || die "the two-input verification key is not the committed one"

name="agc-${commit:0:12}-linux-x86_64"
stage="$ROOT/stage/$name"
mkdir -p "$stage/bin" "$stage/plonk"
install -m 0755 "$src/node/target/release/agc_node" "$src/node/target/release/agc_miner" "$src/wallet/target/release/agc-wallet" "$stage/bin/"
install -m 0755 "$assets/agc_prover" "$stage/plonk/"
install -m 0644 "$assets/agc_payment.pk" "$assets/agc_payment.vk" "$assets/agc_payment2.pk" "$assets/agc_payment2.vk" "$stage/plonk/"
install -m 0644 "$src/LICENSE" "$src/NOTICE" "$stage/"
install -m 0755 "$src/toolchain/agc-report.sh" "$stage/"
install -m 0644 "$src/node/applications/agc_node/deploy/seeds.toml" "$stage/"

say "no published test seed or test-feature marker in any program"
bash "$src/testnet/scripts/check_no_localnet_seed.sh" "$stage"/bin/* "$stage/plonk/agc_prover"

cat > "$stage/README.txt" <<README
AGC (AggoraCoin), built from commit $commit. [CANDIDATE]: research-grade, not audited. Coins of a test network are worth nothing.

bin/agc_node, bin/agc_miner, bin/agc-wallet    the node, the miner, the wallet (TestNet and LocalNet; not MainNet)
plonk/                                         the prover and the proving keys the wallet uses
seeds.toml                                     the first contacts of a node; it names none (docs/operations/seed-operator.md)

A problem:        ./agc-report.sh writes a text file to read and then send; it sends nothing (docs/operations/report-a-problem.md).
For the wallet:   export AGC_PLONK_DIR="\$PWD/plonk"   (an absolute path; keep it writable by you alone)
Check the files:  sha256sum -c SHA256SUMS
Built for Ubuntu 24.04 (x86-64). The node uses the system's libssl.so.3 and libstdc++.so.6, and ca-certificates for HTTPS.
Rebuild and compare: docs/operations/verify-a-build.md in the source.
README

{
  echo "commit $commit"
  echo "source_date_epoch $SOURCE_DATE_EPOCH"
  echo "target x86_64-unknown-linux-gnu, cpu x86-64, network testnet"
  echo "image $RELEASE_IMAGE"
  echo "apt_snapshot $RELEASE_APT_SNAPSHOT"
  rustc -vV | sed 's/^/rustc: /'
  echo "cargo: $(cargo -V)"
  echo "go: $("$HOME/toolchains/go/bin/go" version)"
  for p in gcc-13 g++-13 binutils libc6 libssl-dev cmake protobuf-compiler; do
    echo "package: $(dpkg-query -W -f='${Package} ${Version}' "$p")"
  done
  for f in bin/agc_node bin/agc_miner bin/agc-wallet plonk/agc_prover; do
    echo "needs: $f: $(readelf -d "$stage/$f" | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p' | sort | tr '\n' ' ')"
  done
} > "$stage/MANIFEST.txt"
(cd "$stage" && find . -type f ! -name SHA256SUMS | sed 's|^\./||' | sort | xargs sha256sum > SHA256SUMS)
chmod 0755 "$stage" "$stage/bin" "$stage/plonk"
chmod 0644 "$stage/README.txt" "$stage/MANIFEST.txt" "$stage/SHA256SUMS"

say "the archive: entries sorted, one time, one owner; gzip without name or time"
tar --sort=name --format=gnu --mtime="@$SOURCE_DATE_EPOCH" --owner=0 --group=0 --numeric-owner -C "$ROOT/stage" -cf - "$name" | gzip -n -9 > "/out/$name.tar.gz"
cp "$stage/MANIFEST.txt" /out/MANIFEST.txt
dpkg-query -W -f='${Package} ${Version}\n' | sort > /out/packages.txt
(cd /out && sha256sum "$name.tar.gz" MANIFEST.txt packages.txt > SHA256SUMS)
chown "$HOST_UID:$HOST_GID" /out/*
say "done"
cat /out/SHA256SUMS "$stage/SHA256SUMS"
