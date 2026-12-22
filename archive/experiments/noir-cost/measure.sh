#!/bin/bash
# usage: measure.sh B — execute, gate count, prove (x2, with vk), verify; all timed
cd "$(dirname "$0")" && python3 gen.py $1 && cd b$1
nargo execute > /dev/null 2>&1 || { echo "execute failed"; exit 1; }
G=$(bb gates -b target/l2_batch_b$1.json 2>/dev/null | grep -oE '"circuit_size": [0-9]+' | grep -oE '[0-9]+')
/usr/bin/time -f "%e %M" -o vk.t bb write_vk -b target/l2_batch_b$1.json -o target/ > /dev/null 2>&1
for r in 1 2; do /usr/bin/time -f "%e %U %M" -o prove$r.t bb prove -b target/l2_batch_b$1.json -w target/l2_batch_b$1.gz -k target/vk -o target/ > /dev/null 2>&1; done
/usr/bin/time -f "%e" -o verify.t bb verify -k target/vk -p target/proof -i target/public_inputs > verify.log 2>&1; V=$?
echo "B=$1 gates=$G vk_s=$(cut -d' ' -f1 vk.t) prove_s=$(cut -d' ' -f1 prove1.t),$(cut -d' ' -f1 prove2.t) cpu_s=$(cut -d' ' -f2 prove2.t) rss_MB=$(( $(cut -d' ' -f3 prove2.t)/1024 )) proof_B=$(stat -c%s target/proof) vk_B=$(stat -c%s target/vk) verify_s=$(cat verify.t) verify_ok=$([ $V = 0 ] && echo yes || echo NO)"
