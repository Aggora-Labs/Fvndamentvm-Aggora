#!/system/bin/sh
# gnark 0.16.4 on Aztec's setup. "big+little" = all 8 cores; "little" pins to the 4 x 1.8 GHz cores, the kind budget phones are built from.
T=/data/local/tmp/agc_spike; export AGC_REPO=$T/repo METHOD=bin
now() { cut -d' ' -f1 /proc/uptime | tr -d .; }
run() { label=$1; mask=$2; th=$3; w=$4; s=$(now); GOMAXPROCS=$th taskset $mask $T/spike prove $w $T/${w}_bin >$T/last 2>&1 & pid=$!; hw=0
 while kill -0 $pid 2>/dev/null; do v=$(grep VmHWM /proc/$pid/status 2>/dev/null | tr -s ' ' | cut -d' ' -f2); [ -n "$v" ] && hw=$v; sleep 0.04; done; wait $pid; e=$(now)
 echo "R $label $w t$th ms=$(( (e-s)*10 )) rss_mb=$(( hw/1024 )) $(tail -1 $T/last | cut -c1-70)"; }
for r in 1 2 3; do run all ff 8 pay; run little 0f 4 pay; run little2 03 2 pay; run little 0f 4 pay2; done
