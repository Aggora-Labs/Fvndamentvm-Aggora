#!/usr/bin/env bash
# Story 4.2: an UNMODIFIED Tari node at the pinned commit (toolchain/pins.env, TARI_COMMIT = v6.0.0, H-4), the second
# aux chain in dual_aux.sh. It is built from Tari's own repository, never from node/ (that is AGC's fork: a Tari node
# built from it would not be a Tari node). Everything lives under $AGC_TESTNET_CACHE (default ~/.cache/agc-testnet);
# nothing is written in the repo and no shell profile is touched.
#
#   testnet/scripts/fetch_tari.sh            # clone (if needed), verify, build (if needed); prints the minotari_node path
#   testnet/scripts/fetch_tari.sh --src      # print the checkout's path instead (for build_dual_aux_pool.sh)
#   testnet/scripts/fetch_tari.sh --record   # print {commit, tree_clean, sha256} of the binary as JSON
#
# "Unmodified" is checked, not assumed: HEAD must be exactly TARI_COMMIT and `git status` must be empty. The binary's own
# sha256 is recorded in every dual_aux result but not pinned: a Rust build is not byte-reproducible across machines.
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

MODE=bin
case "${1:-}" in --src) MODE=src ;; --record) MODE=record ;; "") ;; *) die "unknown option: $1" ;; esac
[[ "$TARI_COMMIT" =~ ^[0-9a-f]{40}$ ]] || die "TARI_COMMIT in toolchain/pins.env is not a full commit id"
dest="$CACHE/tari-${TARI_COMMIT:0:8}"
src="$dest/src"; target="$dest/target"; bin="$target/release/minotari_node"
mkdir -p "$dest"

if [ ! -d "$src/.git" ]; then
  say "fetching Tari $TARI_COMMIT (v6.0.0) into $src" >&2
  rm -rf "$src"; git init -q "$src"
  git -C "$src" remote add origin https://github.com/tari-project/tari
  # A failed fetch must not leave a half-initialised checkout behind: every later run would die on it until it was deleted by hand.
  { timeout 900 git -C "$src" fetch -q --depth 1 origin "$TARI_COMMIT" && git -C "$src" checkout -q FETCH_HEAD; } \
    || { rm -rf "$src"; die "could not fetch Tari $TARI_COMMIT"; }
fi
[ "$(git -C "$src" rev-parse HEAD)" = "$TARI_COMMIT" ] || die "$src is not at TARI_COMMIT ($TARI_COMMIT): delete it and run again"
[ -z "$(git -C "$src" status --porcelain)" ] || die "$src has local changes: the Tari node must be unmodified (delete it and run again)"

if [ "$MODE" = src ]; then echo "$src"; exit 0; fi

# The build is skipped only if the binary is newer than the checkout's HEAD: a pinned tree does not change, so this is
# "was it built at all". Release, --locked (Tari's own Cargo.lock), the pinned Rust (Tari's rust-toolchain.toml says "stable").
if [ ! -x "$bin" ] || [ "$bin" -ot "$src/.git/HEAD" ]; then
  command -v cargo >/dev/null || die "cargo is required to build the Tari node"
  say "building minotari_node at $TARI_COMMIT (release; ~20-30 min on a cold target dir; $target)" >&2
  (cd "$src" && env RUSTUP_TOOLCHAIN="$RUST_VERSION" CARGO_TARGET_DIR="$target" $(cargo_env) \
     cargo build --release --locked -p minotari_node >&2) || die "the Tari node did not build"
fi
[ -x "$bin" ] || die "no $bin after the build"

if [ "$MODE" = record ]; then
  # Measured now, after the build: a build that touched the checkout must not be recorded as an unmodified Tari.
  clean=false; [ -n "$(git -C "$src" status --porcelain)" ] || clean=true
  jq -n --arg commit "$(git -C "$src" rev-parse HEAD)" --argjson clean "$clean" --arg bin "$bin" \
    --arg sha "$(sha256sum "$bin" | cut -d' ' -f1)" '{tari_commit: $commit, tari_tree_clean: $clean, minotari_node: $bin, minotari_node_sha256: $sha}'
else
  echo "$bin"
fi
