# Story 22.25: where payments come from, on a network with real addresses

Three runs, 2026-12-07, on `server`. `[CANDIDATE]`; nothing clears I-9.

**What this does NOT show, first.** One machine, one kernel, one Docker bridge: there is **no real latency, loss or routing**, so first-seen still measures
scheduling. The spy held a connection to **all ten** nodes; a real attacker reaches only a fraction. **Nothing here is a claim about a real network.**
Ege reads the figure before any sentence of Story 22.29a quotes it. The fuller list is the last section; each `report.json` (`does_not_show`) holds a shorter one.

## The setup

- Story 20.7's network (`up.sh --mode addr --nodes 10`): ten containers, ten addresses, five IPv4 /16 ranges. A fresh network for each run. No netem, no monerod
  (`agc_miner` uses its canned Monero template; 22.22 had a regtest monerod).
- The spy: `agc_hostile_peer spy` in its own labelled container at `10.247.0.10`, a /16 no node uses; one connection to each node. Every node's own
  connection list showed the spy at that address. No `node/` file changed.
- Each run: 120 real one-input payments from 120 distinct notes, 12 to each node as origin; 30 blocks, 3 mined on each node. The seeds (22251, 22252, 22253)
  fix the assignment; the ground truth (`truth.json`) was written before any payment was submitted. All 360 payments were mined.
- The address checks of 20.7 (no loopback peer, planned ranges) were green before and after every run.
- The nodes' mesh as measured (`run.json`, `peer_graph`): each node held 7 to 9 of the 9 other nodes (it differs between runs). Each node was therefore probably one hop
  from almost every origin. A sparser network was not measured.

- **Only 5 of each run's 30 blocks carried payments** (24 each); the other 25 were mined with an empty pool, as in 22.22. For blocks with payments the block
  figure rests on 15 blocks, not 90.
- The oracle control scores the truth against itself, so its 100 % says nothing about the log, the node numbering or the estimator. The shuffled control does read
  the guesses.

## Relay policy that was running

Flood: every admitted item and every applied tip block is offered at once to every active connection but the one it came from; no delay, no stem, no choice of
peers. The node's own constants (`agc_node --print-constants`, in each `run.json`): relay send deadline 10,000 ms, block relay send deadline 10,000 ms,
3 attempts, 500 ms retry delay, 30,000 ms retry window, peer sync poll 2,000 ms. The policy sentence is the scorer's own text; the constants are the node's.

## The result beside 22.22's loopback run

Estimator: first-seen (the node whose delivery arrived first). The loopback column is `testnet/results/story-22-22/report.json`, one run, not re-run. This table
is the output of `spy_run.py --compare` (also in `comparison.json`).

| | Loopback (22.22) | Address run1 | Address run2 | Address run3 |
|---|---|---|---|---|
| Payments: right / items | **119 / 120 (99.2 %)** | **116 / 120 (96.7 %)** | **116 / 120 (96.7 %)** | **119 / 120 (99.2 %)** |
| Payments: heard / items | 120 / 120 | 120 / 120 | 120 / 120 | 120 / 120 |
| Payments: false attributions | 1 | 4 | 4 | 1 |
| Payments: baseline: chance | 10.0 % | 10.0 % | 10.0 % | 10.0 % |
| Payments: baseline: all relay at once | 10.0 % | 10.0 % | 10.0 % | 10.0 % |
| Payments: control: shuffled origins | 10.0 % | 9.9 % | 10.1 % | 10.0 % |
| Payments: control: oracle | 100.0 % | 100.0 % | 100.0 % | 100.0 % |
| Payments: median lead of first over second | 56.0 ms | 55.1 ms | 55.0 ms | 55.8 ms |
| Blocks: right / items | **30 / 30 (100.0 %)** | **30 / 30 (100.0 %)** | **30 / 30 (100.0 %)** | **30 / 30 (100.0 %)** |
| Blocks: heard / items | 30 / 30 | 30 / 30 | 30 / 30 | 30 / 30 |
| Blocks: false attributions | 0 | 0 | 0 | 0 |
| Blocks: baseline: chance | 10.0 % | 10.0 % | 10.0 % | 10.0 % |
| Blocks: baseline: all relay at once | 10.0 % | 10.0 % | 10.0 % | 10.0 % |
| Blocks: control: shuffled origins | 9.8 % | 10.2 % | 10.1 % | 9.6 % |
| Blocks: control: oracle | 100.0 % | 100.0 % | 100.0 % | 100.0 % |
| Blocks: median lead of first over second | 133.1 ms | 155.2 ms | 162.9 ms | 168.1 ms |

Payments: address runs 96.7 % to 99.2 %, pooled 97.5 % (351 of 360); pooled minus loopback -1.7 points (by run: -2.5, -2.5, +0.0).
Blocks: 100 % in all three runs (90 of 90); no difference.

## The difference, plainly

**The address mode reads about the same as loopback.** At this network size a high figure does not need nodes that share the loopback address: with
ten distinct addresses, a spy that reaches every node still names the origin of 96.7 to 99.2 % of payments and of every block, against a 10 % chance.

The payments figure is 0 to 2.5 points lower by run. Whether that is a real effect is not known: the loopback side is one run, so its own spread was never
measured, and the highest address run equals it. The sentence above is about **addressing** only. It says nothing about latency, which this network does not have
either. Whether any per-address limit acted was not read; the spy opens one connection per node.

**The two columns differ in more than addressing.** The loopback run was on `1cc8fe40` and the address runs on `84daf34c`; `node/` changed between them (the
comms listener, the connection pool, the RPC server, Story 20.12b among others), though the two relay source files (`agc_relay.rs`, `agc_service/relay.rs`) did not. The loopback run had a regtest monerod and the address runs had none, and its peer
graph was not recorded. So the two columns are not a controlled experiment, and a small difference between them cannot be assigned to the addresses.

The first delivery's median lead over the second is about the same for payments (about 55 ms in both modes); what it is made of was not measured. The block lead is larger in the address runs (155 to 168 ms against 133 ms); the cause was not looked for.

In the 9 misses of the three runs the true origin was second in 8 and fourth in 1, 1.2 to 32.0 ms behind the first (read from the `spy_log.jsonl` files and
`truth.json`; `report.json` does not show it).

## Before and after

| Story | State | In these figures |
|---|---|---|
| 22.17 (`22-17-a-node-s-pool-is-not-a-public-index`) | done | **In** these runs and in 22.22's. A run without it was **NOT RUN**: no "before" figure for it exists. It would need a build from before 22.17, which this story did not make; 22.22's run is also after it. |
| 22.19 (`22-19-the-node-s-fingerprint-its-logs-and-its-relay-order-give-away-less`) | backlog | "after" **NOT RUN**: the relay order is not built. |
| 22.26b (`22-26b-a-stem-phase-hides-a-payment-s-origin`) | backlog | "after" **NOT RUN**: not ruled (22.26a) and not built. |

Today's flood relay is the "before" of 22.19 and 22.26b. No "after" is modelled here.

### What the spy's pool poll returns with 22.17 in

| Run | Control: ids the tip block names, asked / returned | Pooled payments' ids asked | Returned |
|---|---|---|---|
| 1 | 5,448 / 5,448 | 3,961 | **0** |
| 2 | 5,304 / 5,304 | 3,985 | **0** |
| 3 | 5,352 / 5,352 | 3,963 | **0** |

Counts are ids requested, repeated over rounds and nodes, not distinct payments. No poll error. Through method 6 the poll learnt nothing about a pool; methods 7
and 9 were not probed. In every run all ten connections held to the end and none was lost.

## Cost and incidents

- Cost: about 11 minutes a run (about 4 to start the network, then 403 to 417 s, of which 207 to 222 s proving); host peak RAM about 3.3 to 3.9 GB above the
  level before the start (read from `MemAvailable` on a shared machine, so approximate; these three `run.json` files do not record whether the level was
  passed in).
- **One start failed** before run 1: `up.sh --mode addr` ended with `agc-addr-node2: no p2p connection at all` and tore itself down (20.7's own check). In that
  node's log (read then, not kept) the DHT bootstrap timed out after 2 minutes with no connection. It was started again unchanged and the three starts that followed passed. No run's
  figures come from the failed start. The cause was not established.
- After each run `down.sh --mode addr` reported no `agc-addr-*` object left.

## What this does NOT show

- One machine, one kernel, one bridge: no real latency, loss or routing, so first-seen still measures scheduling. `tc netem` was not added.
- The spy was connected to every node. Nothing here says what a spy that reaches a fraction of the nodes would get.
- A near-complete mesh of ten nodes. A larger or sparser network was not measured.
- Payments entered through a node's gRPC route, one at a time, with only this run's own traffic. No home wallet path, no load, no two-input payments.
- The p2p transport is IPv4 only. Methods 7 and 9 (DW-1401, DW-1400) were not probed.
- Three runs are three samples, not a distribution.
- Nothing here is a claim about a real network. Story 22.27 is the two-host run.

## Files and how to repeat it

`run1/`, `run2/`, `run3/` each hold `report.json` (the scorer's output; only its `does_not_show` list, written in the tool for the loopback run, is replaced, and a
`network` line added), `run.json`, `truth.json` and `spy_log.jsonl`. `comparison.json` is the table's data.

```
(cd node && cargo build --release --locked --no-default-features --features localnet-foundation-signer -p agc_node --bins --examples)
grep MemAvailable /proc/meminfo                                                          # before the start, in MB, for --mem-before-mb
testnet/scripts/up.sh --mode addr --nodes 10
python3 testnet/scripts/spy_run.py --mode addr --out <a new directory> --seed 22251 --mem-before-mb <MB>   # 22252, 22253: each on a fresh network
testnet/scripts/down.sh --mode addr
python3 testnet/scripts/spy_run.py --compare testnet/results/story-22-22/report.json --runs testnet/results/story-22-25/run{1,2,3}          # add --out <a new file> to write comparison.json
```

The three recorded runs were made before the review added the launcher's refusals (address checks after the run, unplanned peers, the node count, what
`--compare` accepts: complete, green, distinct seeds, the same binaries and settings; a node with no node peer); their records meet them by reading. Their
`run.json` also predates two fields' present form: `mine_retries` reads 0 although the address mode has no retry to count (the launcher now writes null), and
`mem_before_given` is absent. The review changed no figure.
