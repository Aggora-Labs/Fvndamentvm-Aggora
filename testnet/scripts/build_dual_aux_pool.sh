#!/usr/bin/env bash
# Story 4.2: build testnet/tools/dual_aux_pool (the stand-in for a merge-mining pool) against Tari's crates at the pinned
# commit, outside the repo. It links Tari's own crates, not node/'s, because it must speak to an UNMODIFIED Tari node with
# Tari's gRPC messages (the AGC fork's block header dropped two of Tari's fields). The checkout is fetch_tari.sh's, which
# also builds the node; the two share one target directory, so most of this is already compiled by then.
# Prints the path of the built binary.
#
#   testnet/scripts/build_dual_aux_pool.sh
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

tari="$("$SCRIPTS/fetch_tari.sh" --src)"
dest="$CACHE/tari-${TARI_COMMIT:0:8}"
work="$dest/dual_aux_pool"; target="$dest/target"
tool="$REPO/testnet/tools/dual_aux_pool"

mkdir -p "$work/src"
sed "s#@TARI@#$tari#g" "$tool/Cargo.toml.in" > "$work/Cargo.toml"
cp "$tool/src/main.rs" "$work/src/main.rs"
# The driver's committed lockfile (H-4): Tari's own Cargo.lock, which every crate Tari's node resolves to (types cross the
# gRPC boundary), plus the driver's own crates as first resolved. Copied every time and built --locked, so a stale lock in
# the cache is never reused and nothing is re-resolved from crates.io.
cp "$tool/Cargo.lock" "$work/Cargo.lock"
(cd "$work" && env RUSTUP_TOOLCHAIN="$RUST_VERSION" CARGO_TARGET_DIR="$target" $(cargo_env) cargo build --release --locked >&2) \
  || die "dual_aux_pool did not build (see the errors above)"
echo "$target/release/dual_aux_pool"
