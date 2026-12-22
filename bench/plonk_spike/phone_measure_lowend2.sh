#!/system/bin/sh
T=/data/local/tmp/agc_spike; export AGC_REPO=$T/repo CRS_PATH=$T/crs
LD="$T/glibc/ld-linux-aarch64.so.1 --library-path $T/glibc"
now() { cut -d' ' -f1 /proc/uptime | tr -d .; }
meas() { label=$1; mask=$2; th=$3; shift 3; s=$(now); HARDWARE_CONCURRENCY=$th GOMAXPROCS=$th taskset $mask "$@" >$T/last 2>&1 & pid=$!; hw=0
 while kill -0 $pid 2>/dev/null; do v=$(grep VmHWM /proc/$pid/status 2>/dev/null | tr -s ' ' | cut -d' ' -f2); [ -n "$v" ] && hw=$v; sleep 0.04; done; wait $pid; rc=$?; e=$(now)
 echo "R $label mask=$mask t$th rc=$rc ms=$(( (e-s)*10 )) rss_mb=$(( hw/1024 )) $(tail -1 $T/last | cut -c1-80)"; }
for r in 1 2 3; do
 for m in "0f 4" "03 2" "f0 4"; do set -- $m
  cd $T/bb_pay; meas bb_pay $1 $2 $LD $T/bb prove -b agc_payment.json -w w.gz -k vk -t evm -o out
  cd $T/bb_pay2; meas bb_pay2 $1 $2 $LD $T/bb prove -b agc_payment.json -w w.gz -k vk -t evm -o out
  meas g16_pay $1 $2 $T/spike g16prove pay $T/g16_pay
  meas g16_pay2 $1 $2 $T/spike g16prove pay2 $T/g16_pay2
 done
done
