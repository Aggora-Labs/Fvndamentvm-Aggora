#!/bin/bash
# usage: plonk.sh B — the same payment circuit, proved with UltraPlonk.
# UltraPlonk is gone from the pinned bb, so this fetches the last pair that has it into old/
# (never onto PATH), checks each tarball's sha256, ports the circuit to that compiler, and proves.
set -e; cd "$(dirname "$0")"; mkdir -p old; cd old
get() { [ -f "$2" ] || curl -sLf -o "$2" "$1"; echo "$3  $2" | sha256sum -c --quiet; tar xzf "$2"; }
get https://github.com/AztecProtocol/aztec-packages/releases/download/v0.82.2/barretenberg-amd64-linux.tar.gz \
    bb.tgz f813ffe34a3ec6c60d8ffc74fce9ad24ec2a5562588b27a98615b8500ecd5ecd
get https://github.com/noir-lang/noir/releases/download/v1.0.0-beta.3/nargo-x86_64-unknown-linux-gnu.tar.gz \
    nargo.tgz 6fabbfc216dc5d44e937e99e3bd0171f88542a99a8b16d04d38103e2dfb2db2d
python3 ../../noir_cost/gen.py $1 > /dev/null; cd b$1
# nargo 1.0.0-beta.3's poseidon2_permutation takes the state length as a second argument
sed -i -E 's/poseidon2_permutation\((\[[^]]*\])\)/poseidon2_permutation(\1, 4)/; s/s\[3\]\]\)\[0\]/s[3]], 4)[0]/' src/main.nr
../nargo execute > /dev/null
C=target/l2_batch_b$1.json; W=target/l2_batch_b$1.gz; mkdir -p plonk
echo "B=$1 ultra_plonk gates=$(../bb OLD_API gates -b $C 2>&1 | grep -oE '"circuit_size": ?[0-9]+' | grep -oE '[0-9]+')"
../bb OLD_API write_vk -b $C -o plonk/vk > /dev/null 2>&1
/usr/bin/time -f "%e %U %M" -o plonk/p.t ../bb OLD_API prove -b $C -w $W -o plonk/proof > /dev/null 2>&1
set +e; ../bb OLD_API verify -k plonk/vk -p plonk/proof > /dev/null 2>&1; V=$?
# control: the proof file starts with the public inputs; flip one bit of the last one (owed)
python3 -c "p=bytearray(open('plonk/proof','rb').read()); p[$1*160-1]^=1; open('plonk/proof.bad','wb').write(p)"
../bb OLD_API verify -k plonk/vk -p plonk/proof.bad > /dev/null 2>&1; T=$?
echo "B=$1 ultra_plonk: proof_file_B=$(stat -c%s plonk/proof) (includes $(( $1*160 )) B of public inputs) vk_B=$(stat -c%s plonk/vk) prove_s=$(cut -d' ' -f1 plonk/p.t) cpu_s=$(cut -d' ' -f2 plonk/p.t) rss_MB=$(( $(cut -d' ' -f3 plonk/p.t)/1024 )) verify=$([ $V = 0 ] && echo PASS || echo FAIL) tampered_owed=$([ $T = 0 ] && echo ACCEPTED || echo rejected)"
