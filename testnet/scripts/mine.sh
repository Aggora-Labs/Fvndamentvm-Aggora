#!/usr/bin/env bash
# Story 4.1: merge-mine a few blocks through the proxies (a manual driver).
# Options are those of `agcnet.py mine --help`. Needs the network from testnet/scripts/up.sh.
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
inhibit_sleep "$@"
exec python3 "$(dirname "${BASH_SOURCE[0]}")/agcnet.py" mine "$@"
