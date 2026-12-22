#!/usr/bin/env bash
# Story 4.1: measure the orphan (stale block) rate at the current small block size: the baseline Story 4.5 measures growth against.
# Options are those of `agcnet.py orphan-baseline --help`. Needs the network from testnet/scripts/up.sh.
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
inhibit_sleep "$@"
exec python3 "$(dirname "${BASH_SOURCE[0]}")/agcnet.py" orphan-baseline "$@"
