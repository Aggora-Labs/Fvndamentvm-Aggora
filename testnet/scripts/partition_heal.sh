#!/usr/bin/env bash
# Story 4.1: split the network into two halves, mine both apart, heal, and assert every node converges on the heaviest chain with no coin double-counted.
# Options are those of `agcnet.py partition-heal --help`. Needs the network from testnet/scripts/up.sh.
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
inhibit_sleep "$@"
exec python3 "$(dirname "${BASH_SOURCE[0]}")/agcnet.py" partition-heal "$@"
