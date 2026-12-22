#!/usr/bin/env bash
# Story 8.7: Mechanism 4 (the Foundation) end to end on the private network: ten agc_node processes, a shortened epoch (localnet's own
# 10 blocks, by configuration; the consensus constant is asserted unchanged), a year boundary, twelve spills, the lap wrap, a partition
# and heal across a boundary, and a real restart. Agreement across ten processes is the claim; loopback proves agreement, not propagation.
# Needs the network from `testnet/scripts/up.sh --no-proxy` (agc_node, agc_miner and the agc_pay example built). ~5 GB RAM: stop it (down.sh) before a loop run.
# Options: `agc_live.py mechanism4 --help`   (e.g. --legs walk, --last-epoch 115)
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
inhibit_sleep "$@"
exec python3 "$(dirname "${BASH_SOURCE[0]}")/agc_live.py" mechanism4 "$@"
