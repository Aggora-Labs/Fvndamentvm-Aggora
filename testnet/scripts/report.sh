#!/usr/bin/env bash
# Story 4.1: record the topology, link speeds and machine size of the running private network.
# Options are those of `agcnet.py report --help`. Needs the network from testnet/scripts/up.sh.
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
exec python3 "$(dirname "${BASH_SOURCE[0]}")/agcnet.py" report "$@"
