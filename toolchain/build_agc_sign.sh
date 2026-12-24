#!/usr/bin/env bash
# Story 26.4: build the signing tool `agc_sign` from ONE reviewed commit, so that two machines can compare one sha256.
#
#   toolchain/build_agc_sign.sh <the reviewed commit, all 40 hex characters>
#
# The same on both machines, or the hashes mean nothing: the operating system release with the same updates (Ubuntu 24.04 LTS, the one the ceremony's live
# system is made from), the same processor family (x86_64), and the Rust toolchain of the commit's `toolchain/pins.env`. It always builds in the SAME
# directory, /tmp/agc-build, from a fresh clone with its own empty cargo home, with a cleared environment: the paths a compiler writes into a binary are
# then the same, and no setting of the person's own shell or cargo reaches the build. Needs: git, rustup, build-essential, cmake, clang, libclang-dev,
# pkg-config, protobuf-compiler, libsqlite3-dev, libssl-dev, libudev-dev. It needs the network (cargo fetches the locked crates): run it on an ORDINARY
# machine, never on the machine or live system that makes keys.
# ⚠️ Not proven: that two machines do give one hash (docs/operations/agc-sign-build.md says what may differ).
set -euo pipefail
die() { echo "FAIL: $*" >&2; exit 1; }
commit="${1:-}"
[[ "$commit" =~ ^[0-9a-f]{40}$ ]] || die "usage: $0 <commit, all 40 hex characters>"
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
work=/tmp/agc-build
[ ! -e "$work" ] || die "$work exists: a build starts clean; remove it first"
for stray in /tmp/.cargo /.cargo; do [ ! -e "$stray" ] || die "$stray exists: cargo would read its settings"; done
git -C "$repo" cat-file -e "$commit^{commit}" 2>/dev/null || die "$repo does not hold commit $commit"
mkdir "$work"
git clone --quiet --no-local --no-checkout "$repo" "$work/src"
git -C "$work/src" checkout --quiet --detach "$commit"
rust="$(grep -E '^RUST_VERSION=' "$work/src/toolchain/pins.env" | cut -d= -f2)"
[ -n "$rust" ] || die "no RUST_VERSION in toolchain/pins.env"
clean=(env -i "HOME=$HOME" "PATH=$HOME/.cargo/bin:/usr/bin:/bin" "RUSTUP_HOME=${RUSTUP_HOME:-$HOME/.rustup}" "RUSTUP_TOOLCHAIN=$rust" "CARGO_HOME=$work/cargo" "CARGO_TARGET_DIR=$work/target"
       "SOURCE_DATE_EPOCH=$(git -C "$work/src" log -1 --format=%ct)" LC_ALL=C TZ=UTC)
(cd "$work/src/node" && "${clean[@]}" cargo build --release --locked -j 4 -p agc_node --bin agc_sign)
tool="$work/target/release/agc_sign"
echo
echo "commit: $commit"
grep -E '^PRETTY_NAME=' /etc/os-release
(cd "$work/src/node" && "${clean[@]}" rustc -vV | grep -E '^(release|commit-hash|host)')
cc --version | head -n 1
ld --version | head -n 1
echo "tool: $tool"
echo "sha256: $(sha256sum "$tool" | cut -d' ' -f1)"
