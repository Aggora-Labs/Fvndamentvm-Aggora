#!/usr/bin/env bash
# Story 2.6h: the live test of the AGC note model on the private network: propagate | partition-heal | restart | all, and (Story 3.3d) payment.
# Needs the network from `testnet/scripts/up.sh --no-proxy` (agc_node and agc_miner built). Options: `agc_live.py --help`.
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
inhibit_sleep "$@"
exec python3 "$(dirname "${BASH_SOURCE[0]}")/agc_live.py" "$@"
