#!/usr/bin/env bash
# Story 4.1: one line per node: height, tip, accumulated difficulty; and monerod's height.
# Options are those of `agcnet.py status --help`. Needs the network from testnet/scripts/up.sh.
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
exec python3 "$(dirname "${BASH_SOURCE[0]}")/agcnet.py" status "$@"
