#!/bin/bash
# usage: targets.sh B — prove the B-payment circuit under every verifier target of the pinned bb
# (toolchain/pins.env), then verify each proof. Circuit: ../noir_cost/gen.py, unchanged.
cd "$(dirname "$0")" && python3 ../noir_cost/gen.py $1 && cd b$1 || exit 1
nargo execute > /dev/null 2>&1 || { echo "execute failed"; exit 1; }
C=target/l2_batch_b$1.json; W=target/l2_batch_b$1.gz
echo "B=$1 gates=$(bb gates -b $C 2>/dev/null | grep -oE '"circuit_size": [0-9]+' | grep -oE '[0-9]+')"
for T in noir-recursive noir-recursive-no-zk evm evm-no-zk noir-rollup noir-rollup-no-zk starknet; do
  O=out_$T; rm -rf $O; mkdir -p $O
  bb write_vk -b $C -t $T -o $O > /dev/null 2>&1 || { echo "B=$1 $T: write_vk FAILED"; continue; }
  /usr/bin/time -f "%e %U %M" -o $O/p.t bb prove -b $C -w $W -k $O/vk -t $T -o $O > $O/prove.log 2>&1 || { echo "B=$1 $T: prove FAILED"; continue; }
  /usr/bin/time -f "%e" -o $O/v.t bb verify -k $O/vk -p $O/proof -i $O/public_inputs -t $T > /dev/null 2>&1; V=$?
  echo "B=$1 $T: proof_B=$(stat -c%s $O/proof) pi_B=$(stat -c%s $O/public_inputs) vk_B=$(stat -c%s $O/vk) prove_s=$(cut -d' ' -f1 $O/p.t) cpu_s=$(cut -d' ' -f2 $O/p.t) rss_MB=$(( $(cut -d' ' -f3 $O/p.t)/1024 )) verify_s=$(cat $O/v.t) verify=$([ $V = 0 ] && echo PASS || echo FAIL)"
done
