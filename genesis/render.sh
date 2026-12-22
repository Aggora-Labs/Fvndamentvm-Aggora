#!/usr/bin/env bash
# Story 7.4a: the ONE writer of the generated genesis files: genesis/MANIFEST.<network>.inputs, genesis/MANIFEST.derived and
# genesis/MANIFEST.sha256. They are GENERATED from the node's compiled-in constants (`node/base_layer/core/src/blocks/genesis_manifest.rs`)
# and are never hand-edited. Run this after an input moves (a constant, a key, an artifact's sha256), then re-pin the genesis hashes
# the tests name (KAT_GENESIS_HASH_LOCALNET; kat_independent.py reads the localnet inputs file itself).
#
# genesis/build.sh never writes over a committed file: it renders into a scratch directory and compares. This script is the exception
# that exists so there is exactly one place the files come from. DRAFT [CANDIDATE]: Story 7.4b, not this, records final hashes.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root/node"
AGC_GENESIS_WRITE="$root/genesis" cargo test --locked --release -p tari_core --lib -- --test-threads=1 \
  the_committed_inputs_files_are_the_rendering the_derived_manifest_is_the_genesis_hashes_as_the_code_makes_them
cd "$root/genesis"
sha256sum MANIFEST.mainnet.inputs MANIFEST.testnet.inputs MANIFEST.localnet.inputs MANIFEST.derived > MANIFEST.sha256
sha256sum -c MANIFEST.sha256
echo "rendered. Re-pin KAT_GENESIS_HASH_LOCALNET (agc_block/tests.rs) if the localnet G moved; then run genesis/build.sh --no-vk"
