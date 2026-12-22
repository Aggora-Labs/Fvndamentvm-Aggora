#!/system/bin/sh
T=/data/local/tmp/agc_spike; export AGC_REPO=$T/repo HOME=$T NARGO_HOME=$T
LD="$T/glibc/ld-linux-aarch64.so.1 --library-path $T/glibc"
now() { cut -d' ' -f1 /proc/uptime | tr -d .; }
meas() { label=$1; mask=$2; th=$3; shift 3; s=$(now); HARDWARE_CONCURRENCY=$th GOMAXPROCS=$th taskset $mask "$@" >$T/last 2>&1; rc=$?; e=$(now); echo "R $label mask=$mask t$th rc=$rc ms=$(( (e-s)*10 )) $(tail -1 $T/last | cut -c1-95)"; }
for r in 1 2 3; do for m in "0f 4" "f0 4"; do set -- $m
 RAWPK=1 METHOD=bin meas plonk_rawpk $1 $2 $T/spike prove pay $T/pay_bin
 RAWPK=1 meas g16_rawpk $1 $2 $T/spike g16prove pay $T/g16_pay
 cd $T/noir; meas nargo_execute $1 $2 $LD $T/nargo execute w
done; done
