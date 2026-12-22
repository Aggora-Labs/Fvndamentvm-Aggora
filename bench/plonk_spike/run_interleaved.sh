#!/bin/bash
# Interleaved: every prover, every thread count, round by round, so load drift falls on all rows alike.
G=/tmp/work/gnark
P=/tmp/work/proto
export AGC_REPO=.
K=$G/keys
cd $AGC_REPO/bench/plonk_spike
for c in pay:log pay2:bin pay2:log; do w=${c%%:*}; m=${c##*:}; [ -f $K/${w}_$m/pk ] || $G/spike setup $w $m $K/${w}_$m | tail -1; done
(cd $P/a; bb write_vk -b target/agc_payment.json -t evm -o vk_out >/dev/null 2>&1)
tm() { /usr/bin/time -f "%e %U %M" -o $G/t "$@" >$G/o 2>&1 || echo FAILED; cat $G/t; }
for round in 1 2 3; do for th in 1 4 8; do
  echo "bb pay t$th $(cd $P/base; HARDWARE_CONCURRENCY=$th tm bb prove -b target/agc_payment.json -w target/w.gz -k vk_out/vk -t evm -o pr$th)"
  echo "bb pay2 t$th $(cd $P/a; HARDWARE_CONCURRENCY=$th tm bb prove -b target/agc_payment.json -w target/w.gz -k vk_out/vk -t evm -o pr$th)"
  for c in pay:bin pay:log pay2:bin pay2:log; do w=${c%%:*}; m=${c##*:}
    echo "gnark $w/$m t$th $(GOMAXPROCS=$th METHOD=$m tm $G/spike prove $w $K/${w}_$m) $(cat $G/o | tail -1)"
  done
done; done
for c in pay:bin pay:log pay2:bin pay2:log; do w=${c%%:*}; m=${c##*:}; echo "verify $w/$m: $(METHOD=$m $G/spike verify $w $K/${w}_$m 2>&1 | tail -2 | tr '\n' ' ')"; done
(cd $P/base; for i in 1 2 3; do /usr/bin/time -f "bb verify (CLI, includes process start) %e s" bb verify -k vk_out/vk -p pr8/proof -i pr8/public_inputs -t evm 2>&1 | tail -1; done)
