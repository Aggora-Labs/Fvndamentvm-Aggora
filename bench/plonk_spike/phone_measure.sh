#!/system/bin/sh
# On-phone measurement: wall time and peak RSS (VmHWM) of one prover run, plus battery temperature. Interleaved rounds.
T=/data/local/tmp/agc_spike
export CRS_PATH=$T/crs AGC_REPO=$T/repo
LD="$T/glibc/ld-linux-aarch64.so.1 --library-path $T/glibc"
temp() { cat /sys/class/power_supply/battery/temp; }
now() { cut -d' ' -f1 /proc/uptime | tr -d .; }
run() { # label threads cmd...
  label=$1; th=$2; shift 2
  s=$(now); HARDWARE_CONCURRENCY=$th GOMAXPROCS=$th "$@" >$T/last.out 2>&1 &
  pid=$!; hw=0
  while kill -0 $pid 2>/dev/null; do v=$(grep VmHWM /proc/$pid/status 2>/dev/null | tr -s ' ' | cut -d' ' -f2); [ -n "$v" ] && hw=$v; sleep 0.04; done
  wait $pid; rc=$?; e=$(now)
  echo "R $label t$th rc=$rc ms=$(( (e - s) * 10 )) rss_mb=$(( hw / 1024 )) temp_dC=$(temp) $(tail -1 $T/last.out | cut -c1-60)"
}
bbp() { cd $T/bb_$1; run "bb_$1" $2 $LD $T/bb prove -b agc_payment.json -w w.gz -k vk -t evm -o out; }
gp() { METHOD=bin run "gnark_$1" $2 $T/spike prove $1 $T/$1_bin; }
echo "START temp_dC=$(temp) $(date)"
for round in 1 2 3 4 5; do
  for th in 1 4 8; do
    bbp pay $th; gp pay $th; bbp pay2 $th; gp pay2 $th
  done
done
echo "SUSTAINED: 40 back-to-back proofs of each, 8 threads"
for i in $(seq 1 40); do bbp pay 8; done | awk '{print $5, $7}' | sed -n '1p;10p;20p;30p;40p'
for i in $(seq 1 25); do gp pay 8; done | awk '{print $5, $7}' | sed -n '1p;5p;10p;15p;20p;25p'
echo "VERIFY"
cd $T/bb_pay; for i in 1 2 3; do s=$(now); $LD $T/bb verify -k vk -p out/proof -i out/public_inputs -t evm >/dev/null 2>&1; e=$(now); echo "bb verify (CLI, incl. process start and 256 MB CRS open) ms=$(( (e - s) * 10 ))"; done
for w in pay pay2; do METHOD=bin $T/spike verify $w $T/${w}_bin 2>&1 | tail -2 | tr '\n' ' '; echo; done
echo "END temp_dC=$(temp) $(date)"
