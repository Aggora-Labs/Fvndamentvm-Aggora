#!/bin/bash
export PATH="$HOME/.aztec/current/bin:$HOME/.aztec/current/node_modules/.bin:$HOME/.aztec/bin:$PATH"
cd "$(dirname "$0")"; W=$PWD/wallet
est(){ fn=$1; shift; aztec-wallet -d $W send $fn --from accounts:test0 --contract-address token --args "$@" --estimate-gas-only > est_$fn.log 2>&1; echo "== $fn exit=$?"; sed 's/\x1b\[[0-9;]*m//g' est_$fn.log | grep -vE "^\[..:..:..\.[0-9]+\] (INFO|WARN)" | grep -vE "^\s*$" | tail -12 | cut -c1-180; }
est transfer accounts:test1 100
est transfer_to_public accounts:test0 accounts:test2 100 0
