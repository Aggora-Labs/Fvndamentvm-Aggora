#!/system/bin/sh
T=/data/local/tmp/agc_spike; export AGC_REPO=$T/repo; now() { cut -d' ' -f1 /proc/uptime | tr -d .; }
run() { w=$1; th=$2; s=$(now); GOMAXPROCS=$th $T/spike g16prove $w $T/g16_$w >$T/last 2>&1 & pid=$!; hw=0
 while kill -0 $pid 2>/dev/null; do v=$(grep VmHWM /proc/$pid/status 2>/dev/null | tr -s ' ' | cut -d' ' -f2); [ -n "$v" ] && hw=$v; sleep 0.04; done; wait $pid; e=$(now)
 echo "R g16_$w t$th ms=$(( (e-s)*10 )) rss_mb=$(( hw/1024 )) $(tail -1 $T/last | cut -c1-90)"; }
for r in 1 2 3 4 5; do for th in 1 4 8; do run pay $th; run pay2 $th; done; done
