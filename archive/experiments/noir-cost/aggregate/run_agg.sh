#!/bin/bash
# usage: run_agg.sh K TYPE [corrupt]
cd "$(dirname "$0")"; python3 gen_agg.py $1 $2
if [ "$3" = corrupt ]; then python3 - <<'PY'
s=open('Prover.toml').read(); i=s.index('proofs = [["')+len('proofs = [["'); j=s.index('"',i)
v=s[i:j]; nv=hex(int(v,16)+1) if v.startswith('0x') else str(int(v)+1); open('Prover.toml','w').write(s[:i]+nv+s[j:]); print('corrupted proof[0][0]')
PY
fi
nargo execute > ex.log 2>&1 || { echo "K=$1 type=$2 $3: nargo execute FAILED"; exit 0; }
G=$(bb gates -b target/agg.json 2>/dev/null | grep -oE '"circuit_size": [0-9]+' | grep -oE '[0-9]+')
bb write_vk -b target/agg.json -o target/ > /dev/null 2>&1
rm -f target/proof target/public_inputs; /usr/bin/time -f "%e %U %M" -o p.t bb prove -b target/agg.json -w target/agg.gz -k target/vk -o target/ > prove.log 2>&1; P=$?
bb verify -k target/vk -p target/proof -i target/public_inputs > /dev/null 2>&1; V=$?
echo "K=$1 type=$2 $3: gates=$G prove_exit=$P prove_s=$(tail -1 p.t | cut -d" " -f1) cpu_s=$(tail -1 p.t | cut -d" " -f2) rss_MB=$(( $(tail -1 p.t | cut -d" " -f3)/1024 )) verify=$([ $V = 0 ] && echo PASS || echo FAIL)"
