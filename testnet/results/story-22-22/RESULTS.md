# Story 22.22: a spy peer measures where payments come from

One run, 2026-12-06. `[CANDIDATE]`; nothing clears I-9. One machine, loopback: **not a figure for a real network** (see the last section).

## The network and the volumes

Ten `agc_node` processes (LocalNet) and a `monerod` regtest on one machine, an uncommitted tree on `1cc8fe40`, built with
`--no-default-features --features localnet-foundation-signer`. The spy held ONE connection to each of the ten.

- 120 real one-input payments (each from its own coinbase), 12 to each node as origin, offered by `agc_pay submit` in five batches of 24, 0.3 s apart.
- 30 blocks (heights 140 to 169), 3 mined on each node, one at a time.
- All 120 payments were mined. The spy was started after the funding blocks, so it heard only what was measured.

## Relay policy that was running

Flood: every admitted item and every applied tip block is offered at once to every active connection but the one it came from; no delay, no stem,
no choice of peers. Story 22.19 is not built. The node constants are in `report.json` (`relay_policy`), read from the tree the tool was built from.

## Attribution (first-seen: the node whose delivery arrived first)

| | Payments | Blocks |
|---|---|---|
| Items in the truth (the denominator) | 120 | 30 |
| Heard by the spy | 120 | 30 |
| Attributed to the right origin | **119 (99.2 %)** | **30 (100 %)** |
| False attributions | 1 | 0 |
| Baseline, chance (1 in 10 nodes) | 10.0 % | 10.0 % |
| Baseline, all nodes relay at once (any of the senders) | 10.0 % | 10.0 % |
| Control, origins shuffled (1,000 seeded shuffles) | 10.0 % | 9.8 % |
| Control, an oracle given the truth | 100 % | 100 % |

Every item reached the spy from all ten nodes. The first delivery led the second by a median of 56 ms (payments) and 133 ms (blocks); what that time
is made of (a receiving node's checks, its send, scheduling) was not measured. In the one miss the origin was second
(read from `spy_log.jsonl`; `report.json` does not show it). The tool's "median" is the upper of the two middle values when the count is even.

The "all relay at once" baseline is this tool's reading of the spec: if every node that delivered an item had sent at the same moment, the first to
arrive would be any one of them. Here every node delivered every item, so it equals the chance baseline and adds nothing.

## The pool poll (Story 22.17's finding)

Every 3 s, of each node: its tip, that block's announcement, then method 6 (`fetch_agc_payments`) twice.

| | Ids asked | Payments returned |
|---|---|---|
| Control: ids the tip block names | 5,376 | 5,376 |
| Payments relayed to the spy and named by no announced block yet (pooled) | 3,941 | **0** |

Both counts are ids **requested**, repeated over the rounds and the ten nodes, not distinct payments (120 exist). 520 polls, 222 of which asked any pooled id;
"pooled" is inferred from the relay and the announced blocks, and the asked node's pool was not inspected. Method 6 is meant to answer from the named block
alone, so the zero is a check that this one path still does. No error, no refusal. The spy computed all 5,376 control ids itself from the payments it had been relayed, so the ids it asked in the
second row are the node's own form. **Through method 6 the poll learnt nothing about a pool.** Methods 7 and 9 were not probed (below).

The flood makes the poll's question small here: the spy had already been sent every payment it asked about.

## Did the nodes put up with it

All ten connections held for the whole run and answered at its end; none was lost. The nodes polled the spy's tip 790 times (it answers "no chain").
It answers a relayed item "accepted" and a pushed block "already known", asks only methods 1, 5 and 6, and advertises itself as a client.

## What this does NOT show

- One machine, loopback: link latencies differ by almost nothing, so first-seen mostly measures local scheduling, not network position. Story 20.7's
  address mode with `tc netem` latency is the next step and **was not run**.
- The spy was connected to every node. A real adversary reaches some fraction; nothing here says what a partial spy would get.
- `up.sh`'s ten nodes are close to a full mesh (its own comment; the graph of this run was not recorded), so each node was probably one hop from every
  origin. A sparser network was not measured.
- The result is for the flood above. Story 22.19 (and the relay stories after it) may change it.
- Payments entered through a node's own gRPC route, one at a time, with nothing else in flight but this run's own traffic. A home wallet's path,
  load, and two-input payments were not exercised. Every block arrived by method 9; the spy's method 8 handler never ran.
- The method 7 and method 9 probes of DW-1401 and DW-1400 were not run (a method 7 probe of a payment a node lacks would relay it and disturb the
  measurement).
- One run, one seed. No spread is known.

## Files and how to repeat it

| File | What it is |
|---|---|
| `report.json` | the scorer's output |
| `run.json` | volumes, timings, the payments' states after the run |
| `truth.json` | the driver's ground truth (payments written before any was submitted; each block's origin planned before, its hash after) |
| `spy_log.jsonl` | every delivery and poll, nanoseconds on the spy's one monotonic clock |

```
(cd node && cargo build --release --locked --no-default-features --features localnet-foundation-signer -p agc_node --bins --examples)
AGC_CARGO_FLAGS=--no-default-features testnet/scripts/up.sh --nodes 10 --monero regtest --build
python3 testnet/scripts/spy_run.py --out <a new directory>
testnet/scripts/down.sh
# re-scores this record (every line here runs from the repository root)
node/target/release/examples/agc_hostile_peer spy-score --log testnet/results/story-22-22/spy_log.jsonl --truth testnet/results/story-22-22/truth.json
```
