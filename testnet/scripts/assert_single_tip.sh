#!/usr/bin/env bash
# Story 4.1: merge-mine blocks through the proxies, then assert that every AGC node reports the same tip hash at every height (and that each submission advanced both chains).
# A network without proxies (every one up.sh starts since Story 2.6x) takes --no-mine: mine first with mine.sh; the hashes are compared, the supply is not audited.
# Options are those of `agcnet.py assert-single-tip --help`. Needs the network from testnet/scripts/up.sh.
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
inhibit_sleep "$@"
exec python3 "$(dirname "${BASH_SOURCE[0]}")/agcnet.py" assert-single-tip "$@"
