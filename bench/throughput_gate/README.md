# Story 2.8 — the replay and the throughput gate, measured 2026-10-19

**Result: PASS on both halves.** P2's exit gate (`spec-2-8-replay-and-throughput-gate.md`). The two halves are
independent and each is reported on its own evidence.

| Half | Gate | Result |
|---|---|---|
| Replay agreement | every one of 34,100 city counters equals the simulator's, to the unit (a dated run on the roster before D-806, which made it 28,536) | ✅ identical; node == model at every height |
| Determinism | the same plan replayed twice gives byte-identical state | ✅ `state_sha256=913184c8be1b5e7f30f7cf0dde0e1eddae30e7131a5fec0b53421f70734e76bd`, both runs |
| Throughput | ≥ 381 payments/s sustained on the target class (D-18: a 4-core laptop) | ✅ **1,089.2/s** on 4 cores, 300 s |

## The machine

Intel i7-8700 @ 3.20 GHz, 6 physical cores / 12 threads, 15,340 MiB RAM. Every run pinned with `taskset -c 0-3`
(four physical cores, D-18's class). No automated development, cargo or `agc_node` running.

## Throughput (commit `a1407a9`, clean tree)

| Verifier processes | Duration | Payments verified | Payments/s | Per process | Foreign CPU, contention set / machine-wide |
|---|---|---|---|---|---|
| 1 | 300.01 s | 119,456 | **398.2** | 398.2 | 0.08 / 0.15 cores |
| 2 | 300.01 s | 231,562 | **771.8** | 385.9 | 0.08 / 0.40 cores |
| 4 | 300.01 s | 326,779 | **1,089.2** | 272.3 | 0.08 / 0.61 cores |

All three are `SUSTAINED` (min-duration 120 s) and none is TAINTED (threshold 0.15 cores, unchanged). The workload is
the node's own `PaymentValidator::validate` on one honest 6,920-byte payment, proved before the clock starts
(`node/base_layer/core/examples/agc_verify_load.rs`).

- **Scaling:** 1 → 2 processes is near-linear (1.94×); 2 → 4 is 1.41×. Four verifiers on four physical cores lose
  about a third per process — memory bandwidth or turbo, not measured here. ⚠️ Read the per-core figure as 272/s at
  full load, not 398/s.
- **Against S-3** (`docs/research/spike-tari.md`: 171/s per core, 453–485/s on 4 cores, in-process): today's figure is
  higher on the same class of machine. It is the node's validator with its own pinned `bb`, not the spike's loop, so
  the two are not the same measurement; the gate is met either way, with **2.86× headroom** on 381/s.
- ⚠️ **What it does not include:** relay, mempool, state growth and block apply. Like S-3, this is verification only.
  D-18 accepted that bar; it is stated here so nobody reads 1,089/s as node throughput.

### D-133: how "idle" was measured

The first runs (`logs/VOID_pre_D133_procs4.log`, 1,116/s, VOID) were TAINTED by the harness itself: each verifier's
`bb` child is deliberately in its own process group, and was counted as foreign CPU (fixed in `e8f027d`). With that
fixed, ~0.2 cores remained: the two Claude Code clients on this machine. The room (D-133) ruled that foreign CPU
counts against the threshold **only where it can contend**: on the workload's CPUs and their SMT siblings (here
0–3 and 6–9). The clients were pinned to physical cores 4–5 (CPUs 4, 5, 10, 11) for the runs and unpinned after.

⚠️ **Not isolated by this:** the shared L3 cache and the memory bus. The processes on cores 4–5 were light (0.15–0.61
cores machine-wide, printed beside every figure), so this is a residual, not zero.

## Replay (commit `af6ab39`, 2026-10-19 15:57 UTC)

A 1,000,000-wallet plan from `testnet/sim` (3 epochs, 3,000,000 credits; plan checksum `0x992f84643623bbe0`, 36,000,056
bytes; simulator digest `0x3bab1ea967dbfc02`), replayed twice under `taskset -c 0-3`. Logs: `logs/replay1.log`,
`logs/replay2.log`, `logs/sim.log`.

⚠️ **DW-311, stated plainly:** the replay drives **the node's own Story 2.7 engine in-process**
(`tari_core::chain_storage::city_counters::CityCounters`: `begin_block`, `credit`, `commit_block`, on a `MemKvStore`)
via `examples/agc_replay.rs`. It does **not** feed blocks to a running `agc_node` over the network, and it does not
verify proofs (that is the throughput half). It proves the node's city-counter state machine agrees with the model
(`phase1_math::add_demurrage`) at every height, not the network path.

## Re-run it

```bash
(cd testnet/sim && cargo build --release) \
  && testnet/sim/target/release/agc-testnet-sim --wallets 1000000 --roster Resources/city-zone-roster.csv --out plan.bin
taskset -c 0-3 node/scripts/replay.sh plan.bin --compare testnet/sim --state-out state.out   # twice; cmp the two
# idle machine; move anything else off CPUs 0-3 and 6-9 (taskset -a -pc 4,5,10,11 <pid>)
for p in 1 2 4; do
  taskset -c 0-3 node/scripts/bench_verify.sh --sustained --i-assert-machine-idle --procs $p --duration 300 --min-duration 120
done
```
