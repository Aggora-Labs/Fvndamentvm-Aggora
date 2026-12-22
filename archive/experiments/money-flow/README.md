# The AGC test chain — money from wallets to their cities, on Noir and Aleo, up to 1B users

**The founder, 2026-09-18:** *"before we do anything … a simple blockchain where the money is flowing
from the users in their wallet to the city they belong to … up to 1 billion users … both in
Noir and in Aleo."*

⛔ **A test, not AGC's implementation.** The circuits and the Leo program exist to show the
money flow works and is exact. None of them is audited (`I-9`).

> 🌐 **A second thing lives here since Story 4.1 (2026-09-28): the private AGC network.** `scripts/` stands up **10 `agc_node`
> processes and a `monerod v0.18.5.1` regtest chain on this machine** (D-24), merge-mines through the proxy, and tests that every
> node agrees on one tip, that a partition heals onto the heaviest chain, that a killed node rejoins, and what the orphan rate is.
> It is unrelated to the money-flow test below. Stories 4.2, 4.3 and 4.5 run on it.
> ```bash
> testnet/scripts/up.sh --nodes 10 --monero regtest      # ~2 min 10 s; watch: tmux attach -r -t agc-testnet
> testnet/scripts/assert_single_tip.sh                   # every node, every height, one hash; both chains advance per one-at-a-time block
> testnet/scripts/partition_heal.sh                      # two halves mined apart, healed onto the heavier chain
> testnet/scripts/restart_node.sh                        # SIGKILL a node mid-run; it comes back from disk to the same tip
> testnet/scripts/orphan_baseline.sh                     # the stale-block rate Story 4.5 measures growth against
> testnet/scripts/report.sh                              # topology, link speed, machine size, the newest orphan baseline;    down.sh stops it
> testnet/scripts/status.sh                              # one line a node (testnet/scripts/mine.sh --blocks N: just mine; it changes the chain)
> python3 -m unittest testnet/scripts/test_agcnet.py     # the harness's own tests (the coinbase audit's schedule needs cargo: reference/phase1-math)
> ```
> Topology, machine, results and limits: [`../docs/operations/private-testnet.md`](../../../docs/operations/private-testnet.md). Needs the built
> `node/target/release/{agc_node,minotari_merge_mining_proxy}` (`up.sh --build`) and about 5 GB of free RAM.
>
> **Story 4.2 (2026-09-28):** AGC beside an **unmodified Tari v6.0.0 node** in one Monero coinbase, three processes and a stand-in pool (`tools/dual_aux_pool`), ~1.5 GB:
> `testnet/scripts/dual_aux.sh --tari --agc --monero regtest` (`fetch_tari.sh` builds the Tari node from Tari's repository on first use). Results, the aux-chain id and what a pool operator must change:
> [`../docs/operations/merge-mining-beside-tari.md`](../../../docs/operations/merge-mining-beside-tari.md).

## What was run

**One set of rules, [`RULES.md`](RULES.md), in three implementations** that must agree to the
unit:

| | what | size | checks |
|---|---|---|---|
| [`sim/`](../../../testnet/sim) | the rules at scale, in Rust, using `reference/phase1-math` for the arithmetic | **1M → 1B wallets**, 12 epochs (a year) | conservation, accounting, assignment |
| [`noir/`](noir) | a real chain: wallets prove each payment in Noir; a node verifies each proof, keeps a depth-32 note tree and nullifiers, and credits cities | 1,000 wallets × 3 epochs = **3,000 real proofs** | + matches the rules, + 4 attacks |
| [`aleo/`](aleo) | a real Leo program on a local Aleo chain: real accounts, private `Note` records, `finalize` credits cities | 16 wallets × 3 epochs = **48 real private payments** (and an 8 × 1 smoke run) | + matches the rules, + 2 attacks |

## Results — every check passed

**Scale, uniform cities (15,000, the simulator's test mode with no roster; the chain's roster is 28,414, D-808; 28,536 under D-806):** 1M, 10M, 100M and **1B** wallets. At 1B: **12 billion
payments**, 42 min, 5.6 GB; wallets + cities = exactly the starting supply.

**Scale, the frozen 34,100-city roster of the day** (`Resources/city-zone-roster-by-continent.csv`; a dated run, before D-806 made the roster 28,536 cities),
**users assigned in proportion to population** (`sim --roster`):
- 1B wallets × 12 epochs: **12 billion payments in 29 min**. Conservation, accounting and
  assignment all **PASS**, and **all 34,100 cities receive demurrage**. Digest `0xd38954fd52dcd9bf`.
- Users per city range from **3,480** (Rotselaar, 15,007 people) to **6,108,751** (Shanghai).
  The worst deviation from a city's population share is 6.5%, in a small city (ordinary
  sampling noise).
- **~42.18 AGC of demurrage per user per year, in every zone and every continent**: the flow
  follows people. Shanghai receives ~258M AGC a year, Rotselaar ~146k.
- Totals are identical to the uniform run: **assignment decides *which* city is paid, never
  *how much* demurrage is paid.**
- Per-city output: `sim/roster_1B_city_in.csv` (⛔ moved 2026-11-13, D-807, with `sim/city_in_1000x3.csv`, `sim/city_in_16x3.csv`, `sim/run_1B_roster.log` and `noir/city_in_1000x3.csv`, to the private social-layer repository's `retired-from-aggoracoin/simulator-runs/`: per-city dumps of dated runs on the retired 34,100-city roster).

**Noir chain, 1,000 × 3:** 3,000 payments accepted, 0 rejected. Its city counters are
**identical to the Rust simulator and the Python rules** (digest `0x1b651c0e8db755e1`), and
conservation passes. **Attacks, all rejected:**
- a tampered `owed` (the proof fails);
- a wrong `k` (the node checks its table);
- a replayed proof (stale root);
- a fresh double-spend (the nullifier).

⚠️ `noir/city_in_1000x3.csv` was written *after* the attack checks, so it includes the one
honest attack-check payment: city 1363 is higher by exactly 7,128,239,700, which the rules
predict independently. **The chain matched at the end of epoch 3.** ✅ Fixed: the harness now
writes its results before the attack checks.

**Aleo chain, 16 × 3:** 48 private payments. **The on-chain `city_in` equals the rules**,
every decrypted record holds exactly the amount the rules say, and conservation passes.
**Attacks rejected:** a wrong `k` (the city is unchanged) and a double-spent record.

## Throughput and cost at 1B wallets — [`cost_1B.py`](cost_1B.py)

`python3 archive/experiments/money-flow/cost_1B.py`. Load: 12 billion payments a year = **381 tx/s sustained**.

| | **Noir, AGC's own chain** | **Aleo L1** | **Aleo + AGC-run L2** |
|---|---|---|---|
| carries 381 tx/s? | ✅ with the limits below | ❌ **7.6× over the whole chain** | ✅ |
| cost / year | **$76k – $198k** (100 nodes) | $636k *if it could* (3,442 µc/payment `[MEASURED]`) | **$10.1M – $10.2M** |
| paid to | **AGC's own miners, in AGC** | Aleo, in credits (2.9% of circulating ALEO/yr) | cloud + Aleo |
| who sees payments | nobody | nobody | the L2 operator |

### Noir throughput, measured on this laptop (i5-1135G7, 4 cores / 8 threads)

| | tx/s |
|---|---|
| verifying proofs, 1 process | 52 |
| **verifying proofs, 4 processes** | **235** |
| verifying proofs, 8 processes × 1 thread | 200 |

🔴 **Superseded 2026-09-18 by `docs/research/spike-tari.md`:** verifying in-process with a persistent
verifier on a quiet machine gives **171 proofs/s per core and 453–485/s on this 4-core laptop,
enough for 1B wallets (381/s).** The table above spawned one `bb` process per proof.

⚠️ **Every figure includes starting a `bb` process and loading the key**, most of the ~19 ms
per proof. A node verifying in-process would be faster, but that is **not measured**. So
235 tx/s is a floor on this laptop. It carries **~620M wallets at one payment a month**;
**1B needs 381 tx/s**, which is ~1.6× this laptop, or a server-class CPU. `[DERIVED]`

**The other limits, at 1B:** a **685 MB block every 2 min** (~5.5 s per hop at 1 Gbit/s),
**46 Mbit/s** into every node, and **3.5 TB/yr** of state once proofs are pruned (180 TB/yr if
kept). **Bytes, not compute, are the harder wall** (`docs/design.md` §9).

## Reproduce

```bash
cd testnet/sim && cargo build --release
./target/release/agc-testnet-sim 1000000000 12 3 --roster ../../Resources/city-zone-roster.csv --dump out.csv
# (the dated run above used Resources/city-zone-roster-by-continent.csv, which D-807 moved to the social layer's retired-from-aggoracoin/resources-analysis-2026-09/; the
#  simulator now groups by country_iso2, not continent)
# (removed by Story 14.8: `archive/experiments/money-flow/noir/chain.py`, the Noir spike's simulator, needed the retired nargo and bb; its results stay as dated records)
cd ../aleo && python3 chain.py 16 3 --negative          # needs leo 4.4.4; starts its own devnode
python3 ../cost_1B.py
```

✅ **Fixed 2026-09-18:** the Noir circuit, the Noir node and the Leo program now bound the city by
the frozen roster, `city < 34100` (D-9). Checked at the boundary: city 34,099 is accepted, and
34,100 fails exactly on the roster assertion (Noir `pay/src/main.nr:22`; Leo `pay` instruction 1). *(D-9's roster; D-806 made it
28,536, and these retired spike circuits were not updated: they are dated records.)*
The Noir harness also has a sixth attack test for it. City *assignment* is unchanged, so every
result above still reproduces.
