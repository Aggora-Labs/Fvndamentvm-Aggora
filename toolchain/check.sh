#!/bin/bash
# Verify the installed toolchain matches toolchain/pins.env exactly. Exits non-zero on any mismatch.
set -u
source "$(dirname "$0")/pins.env"   # the one pins file: no environment variable chooses another (Story 16.11)
fail=0
ok()  { printf "  ✅ %s\n" "$1"; }
bad() { printf "  ❌ %s\n" "$1"; fail=1; }
same() { [ "$2" = "$3" ] && ok "$1: $2" || bad "$1: expected $3, found ${2:-<missing>}"; }
CRS_DIR="${AGC_CRS_DIR:-$HOME/.bb-crs}"   # the Ignition setup files (circuits/plonk/srs reads the same directory); only the G2 file is pinned here
hash() { [ -f "$1" ] && sha256sum "$1" | cut -d' ' -f1; }

# Story 14.4: the PLONK side. Go (installed at ~/toolchains/go, not in the repo), gnark and gnark-crypto as circuits/plonk/go.mod names them, the
# vendored copies agreeing, and the G2 half of the setup. A mismatch in any is a different circuit as far as an audit is concerned (H-4).
export GOTOOLCHAIN=local   # never let go download another toolchain
if [ "${AGC_SKIP_PLONK:-}" = 1 ]; then
  echo "  - SKIPPED (AGC_SKIP_PLONK=1): go version/binary, gnark and gnark-crypto pins, BN254 G2 setup (not available on this machine)"
else
GO_BIN="${GO:-$(command -v go || echo "$HOME/toolchains/go/bin/go")}"
PLONK="$(dirname "$0")/../circuits/plonk"
same "go version"     "$("$GO_BIN" version 2>/dev/null | sed -n 's/^go version go\([0-9.]*\) .*/\1/p')" "$GO_VERSION"
same "go binary"      "$(hash "$GO_BIN")" "$GO_BIN_SHA256"
same "gnark (go.mod)"        "$(sed -n 's|^\s*github.com/consensys/gnark \(v[0-9.]*\).*|\1|p' "$PLONK/go.mod")" "$GNARK_VERSION"
same "gnark-crypto (go.mod)" "$(sed -n 's|^\s*github.com/consensys/gnark-crypto \(v[0-9.]*\).*|\1|p' "$PLONK/go.mod")" "$GNARK_CRYPTO_VERSION"
same "gnark (vendored)"        "$(sed -n 's|^# github.com/consensys/gnark \(v[0-9.]*\)$|\1|p' "$PLONK/vendor/modules.txt")" "$GNARK_VERSION"
same "gnark-crypto (vendored)" "$(sed -n 's|^# github.com/consensys/gnark-crypto \(v[0-9.]*\)$|\1|p' "$PLONK/vendor/modules.txt")" "$GNARK_CRYPTO_VERSION"
# Story 16.11: the vendored tree as a whole (the definition is in toolchain/pins.env; the Go test recomputes it the same way).
same "vendored tree (PLONK_VENDOR_TREE_SHA256)" "$(cd "$PLONK/vendor" && find . -type f -print0 | LC_ALL=C sort -z | xargs -0 -r sha256sum | sha256sum | cut -d' ' -f1)" "$PLONK_VENDOR_TREE_SHA256"
same "Ignition G1 points (BN254_CRS_SHA256)" "$(hash "$CRS_DIR/bn254_g1.dat")" "$BN254_CRS_SHA256"
same "BN254 G2 setup" "$(hash "$CRS_DIR/bn254_g2.dat")" "$BN254_G2_SHA256"
# Story 14.6: the wallet's pinned prover (rebuilt here, reproducibly, and compared) and the two keys (checked where the wallet looks for them; absent is
# reported, not failed: they are MADE by `circuits/plonk/cmd/agc_prover/install.sh`, never committed).
PBUILD="$(mktemp -d)"; trap 'rm -rf "$PBUILD"' EXIT
same "agc_prover (rebuilt)" "$("$PLONK/cmd/agc_prover/build.sh" "$PBUILD" | tail -1)" "$AGC_PROVER_SHA256"
PLONK_DIR="${AGC_PLONK_DIR:-$HOME/.agc-plonk}"
for k in "pk:$PLONK_PK_SHA256" "vk:$PLONK_VK_SHA256"; do
  f="$PLONK_DIR/agc_payment.${k%%:*}"
  if [ -f "$f" ]; then same "PLONK ${k%%:*} ($f)" "$(hash "$f")" "${k#*:}"; else echo "  - PLONK ${k%%:*} not installed at $f (run circuits/plonk/cmd/agc_prover/install.sh)"; fi
done
# Story 14.7: the TWO-input circuit's keys, on their own pins (the one-input pins above do not change).
for k in "pk:$PLONK2_PK_SHA256" "vk:$PLONK2_VK_SHA256"; do
  f="$PLONK_DIR/agc_payment2.${k%%:*}"
  if [ -f "$f" ]; then same "PLONK two-input ${k%%:*} ($f)" "$(hash "$f")" "${k#*:}"; else echo "  - PLONK two-input ${k%%:*} not installed at $f (run circuits/plonk/cmd/agc_prover/install.sh)"; fi
done
fi
same "rustc"          "$(rustc --version 2>/dev/null | cut -d' ' -f2)" "$RUST_VERSION"
# The node builds under node/rust-toolchain.toml, which overrides the default toolchain there (H-4).
NODE_TOOLCHAIN="$(dirname "$0")/../node/rust-toolchain.toml"
[ -f "$NODE_TOOLCHAIN" ] && same "node toolchain" "$(sed -n 's/^channel *= *"\(.*\)"/\1/p' "$NODE_TOOLCHAIN")" "$RUST_VERSION"
WALLET_TOOLCHAIN="$(dirname "$0")/../wallet/rust-toolchain.toml"
[ -f "$WALLET_TOOLCHAIN" ] && same "wallet toolchain" "$(sed -n 's/^channel *= *"\(.*\)"/\1/p' "$WALLET_TOOLCHAIN")" "$RUST_VERSION"
FUZZ_TOOLCHAIN="$(dirname "$0")/../fuzz/rust-toolchain.toml"
[ -f "$FUZZ_TOOLCHAIN" ] && same "fuzz toolchain" "$(sed -n 's/^channel *= *"\(.*\)"/\1/p' "$FUZZ_TOOLCHAIN")" "$RUST_VERSION"
same "python3"        "$(python3 --version 2>/dev/null | cut -d' ' -f2)" "$PYTHON_VERSION"
[ $fail = 0 ] && echo "toolchain matches pins" || echo "TOOLCHAIN DOES NOT MATCH PINS"
exit $fail
