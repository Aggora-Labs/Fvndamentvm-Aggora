#!/usr/bin/env bash
# Story 10.7: the Foundation's term decision across the first term boundary (epoch 300 = height 3,000 at LocalNet's 10-block epoch, by configuration) on
# ten agc_node processes. TWO legs, EACH from a CLEAN genesis (a network crosses its first boundary once): `--tb-legs undecided` (scenario a: no decision,
# the genesis schedule) and `--tb-legs decided` (the default; scenarios b-h). Agreement across ten processes is the claim; loopback proves agreement, not propagation.
# Needs the network from `testnet/scripts/up.sh --build` (agc_node, agc_miner built WITH the localnet-foundation-signer feature) and the agc_pay example built the same way:
#   (cd node && cargo build --release -p agc_node --bins --examples --features localnet-foundation-signer)
# ~5 GB RAM: stop it (down.sh) before a loop run. About 20 minutes a leg (measured: testnet/results/story-10-7). Options: `agc_live.py term-boundary --help`.
set -euo pipefail
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
inhibit_sleep "$@"
exec python3 "$(dirname "${BASH_SOURCE[0]}")/agc_live.py" term-boundary "$@"
