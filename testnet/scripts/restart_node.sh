#!/usr/bin/env bash
# Story 4.1: kill a node mid-run, restart it, and assert it rejoins and reaches the same tip from disk.
# Options are those of `agcnet.py restart-node --help`. Needs the network from testnet/scripts/up.sh.
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
inhibit_sleep "$@"
exec python3 "$(dirname "${BASH_SOURCE[0]}")/agcnet.py" restart-node "$@"
