# Story 20.22b: the connection attacks against one honest peer (measured 2026-12-07) `[CANDIDATE]`

One server (server), one operator. Repo `6ca3eb03` plus this story's uncommitted changes (scripts and one `#[cfg(test)]` module; no node logic changed). Binaries: `agc_node` sha256 `1a569ab581626385...`, `agc_hostile_peer` `e4d1883bda47d070...`. Runner: `testnet/scripts/attack_matrix.py` (rows) with `connection_legs.py`; one JSON per leg here. Nothing here clears I-9.

**Result: 3 legs pass (listener-slow-one-address, listener-32, identity-churn), 3 read RED against the node (listener-slow-fleet, listener-500, serve-drain). The red readings are findings (DW-1768, DW-1769, DW-1770); no node logic was changed (D-840).**

## Table

| leg | network | N ids / addresses | honest control (s) | red control | honest block (s) / 20.10 bound (s) | RSS peak / end (MB) | CPU used (s) / peak (% core) | tables (victim) | verdict |
|---|---|---|---|---|---|---|---|---|---|
| listener-slow-one-address | addr | 40 / 1 | 0.83 | read red | 0.34 / 275.0 | 309 / 309 | 6.8 / 15.2 | connections 1/0; peer_table in 0 out 1 addr 1 ranges 1 seen 0 unseen 0; banned 0; rpc_sessions 1/100 | pass |
| listener-slow-fleet | addr | 1200 / 30 | 0.77 | read red | 0.31 / 275.0 | 313 / 313 | 113.35 / 37.5 | connections 1/0; peer_table in 0 out 1 addr 1 ranges 1 seen 0 unseen 0; banned 0; rpc_sessions 1/100 | fail |
| listener-32 | addr | 40 / 1 | 0.82 | read red | 0.33 / 275.0 | 312 / 312 | 3.08 / 14.9 | connections 34/0; peer_table in 33 out 1 addr 3 ranges 3 seen 0 unseen 0; banned 2; rpc_sessions 10/100; drops block_relay.no_permit=16 block_relay.send_failed=16 | pass |
| listener-500 | addr | 528 / 16 | 0.8 | read red | 1.35 / 275.0 | 380 / 376 | 51.68 / 75.1 | connections 501/0; peer_table in 500 out 1 addr 17 ranges 2 seen 0 unseen 0; banned 0; rpc_sessions 1/100; drops block_relay.no_permit=485 block_relay.send_failed=16 | fail |
| identity-churn | addr | 12 / 3 | 0.82 | read red | 0.36 / 275.0 | 328 / 328 | 15.15 / 21.4 | connections 1/0; peer_table in 0 out 1 addr 1 ranges 1 seen 0 unseen 0; banned 0; rpc_sessions 1/100; drops block_relay.send_failed=6 | pass |
| serve-drain | addr | 16 / 4 | 0.82 | read red | 0.35 / 275.0 | 328 / 328 | 23.58 / 32.3 | connections 2/16; peer_table in 17 out 1 addr 6 ranges 3 seen 0 unseen 0; banned 0; rpc_sessions 18/100; drops block_relay.send_failed=16 | fail |

The "honest control" column is the block's time with no attack. "honest block" is the block from the peer the victim had DIALLED; in the three red legs it arrived on time, and what failed is an honest NEWCOMER that has to get in, or be served.

## The legs

All on Story 20.7's address network, one dialled honest peer (node 0). Ten containers are brought up and nodes 1 to 8 are stopped before a leg: **a leg runs the victim, that one peer, and a newcomer when one is measured. None of these is a ten-node result** (the JSON files' `nodes_up: 10` counts containers brought up). A **newcomer** is an honest node with a fresh identity and an empty chain that talks to the victim alone (`connect_only`). The listener legs judge from the node's own per-socket line `Refusing inbound connection ... (<guard>)`.

| leg | attacker | guard that refused it (count) | newcomer synced: no attack / attack (s) | honest probes from another address | verdict |
|---|---|---|---|---|---|
| listener-slow-one-address | 40 silent sockets, reopened, 1 address | `per_ip` (7029) | 8.2 / 7.9 | 3 of 3 | pass |
| listener-slow-fleet | the same from 30 addresses in 30 /24s of one /16 | `slots_full` (87041, a floor: the log rolled); `per_ip` (156990) | 7.8 / not within 200 | 1 of 3 | **fail** |
| listener-32 | 40 identities, 1 address | `inbound_cap_per_ip` (10); held 32 | 8.25 / 8.29 | 3 of 3 | pass |
| listener-500 | 33 identities from each of 16 addresses in 8 /24s | `inbound_cap` (143); held 500 | 7.8 / not within 200 | 0 of 3 | **fail** |

**listener-slow-fleet (DW-1768).** That the full handshake slots are what kept the newcomer out is an inference: no refusal of an honest address is in this run's kept log, which had rolled, and the kernel's accept queue is not ruled out. The first run did record honest sources refused with `slots_full` 3 times (`listener-slow-fleet.first-run.json`); its attack was shorter and its verdict is void, so it supports the inference and proves nothing alone. A probe after the attack was served. The attack was held 330 s and the newcomer watched for 200 s of it.

**listener-500 (DW-1769).** The honest address was refused 5 times with `inbound_cap`. The reaper closed 100 connections at one 60 s refresh; the victim's status line read 500 inbound at 13:35:05, 400 at 13:35:10 and 13:35:20, 476 at 13:35:25 and 500 at 13:35:30. The /24 cap of 64 was not exercised.

**The red control of the listener legs** is the same stream probe made from an attacking address. In listener-32 and the one-address leg it was refused while the probe from another address was served, so it tells the two apart. In the two red legs honest probes were refused too, so there it tells nothing apart.

**identity-churn.** 42 cycles in about 4 minutes, 324 identities opened streams from 3 addresses (4,797 an hour), `handshake_rate_per_source` refused 180; 42 of 42 honest probes served, no ban line, block in 0.36 s. Red control: the same judge on a paused victim read 0 of 3. That control shows the probe can fail, not that a defence is what keeps it green. **Compressed: minutes at an hourly rate; nothing that needs hours is shown.** The sync gate and the push slots were not churned.

**serve-drain (DW-1770).** 16 header streams never read, from 4 addresses, the clients holding for 130 s, on a 1,500-block chain. **The node did not keep the places taken that long:** a fresh probe was served at 93.6 s while the clients still held (by reading, the 60 s `STREAM_IDLE_LIMIT`; the exact release was not measured). The chosen newcomer's first block came about 29 s into the drain. The node said `AGC_SERVE_BUDGET_SPENT: streams full`, 12 places open, bytes left 1 GiB.

| honest newcomer | first block after its start-up (s) |
|---|---|
| no attack, three runs | 24.1, 24.3, 49.9 (median 24.3; threshold 53.6 = twice the median plus 5) |
| CHOSEN (the victim pins it), during the drain | 24.1 |
| STRANGER, during the drain (the red control) | 264.3 |

The chosen peer was served at its control median, and the dialled peer's block took 0.35 s. The 93.6 s probe belongs to the CHOSEN round's drain. The stranger round is a second drain: its probes were refused at 2 s and served at 336.9 s, so **when its places came free was not measured**; its late probe is made only after the newcomer's wait. The stranger newcomer was refused once, boxed its only peer for 240 s (`sync.no_work_box`, its own log in the JSON) and so waited far longer than the places were taken. The control's spread is wide, so the threshold would let about 30 s of added delay through.

## The simulated day on the tried and new tables

Not a live leg: a Rust test on the real table code (`story_20_22b_` in `node/comms/core/src/peer_manager/address_tables.rs`), 720 two-minute ticks, 40 honest ranges, the attacker planting 5 rows a range a tick. It stands in for planting rows on a live network, which is NOT BUILT (DW-1486). `share` is the share of 2,000 draws from the end-of-day tables that land on the attacker; it is not a measured share of outbound slots. The stated bound (Story 20.15b) is R/(R+H).

| scenario | R | rows planted | share | from tried | from new | R/(R+H) | tried slots | new slots | first honest tried kept |
|---|---|---|---|---|---|---|---|---|---|
| honest control (nothing planted) | 0 | 0 | 0.000 | 0.000 | 0.000 | 0.000 | 0 of 214 | 0 | 114 of 114 |
| own ranges, honest rows keep arriving | 1 | 3600 | 0.024 | 0.023 | 0.026 | 0.024 | 1 of 214 | 15 | 114 of 114 |
| own ranges, honest rows of the start alone | 1 | 3600 | 0.025 | 0.025 | 0.026 | 0.024 | 2 of 162 | 15 | 114 of 114 |
| own ranges, honest rows keep arriving | 3 | 10800 | 0.067 | 0.067 | 0.067 | 0.070 | 11 of 217 | 36 | 114 of 114 |
| own ranges, honest rows of the start alone | 3 | 10800 | 0.070 | 0.069 | 0.071 | 0.070 | 10 of 169 | 37 | 114 of 114 |
| own ranges, honest rows keep arriving | 10 | 36000 | 0.192 | 0.188 | 0.206 | 0.200 | 27 of 219 | 117 | 114 of 114 |
| own ranges, honest rows of the start alone | 10 | 36000 | 0.202 | 0.199 | 0.209 | 0.200 | 29 of 178 | 116 | 114 of 114 |
| own ranges, honest rows keep arriving | 30 | 108000 | 0.402 | 0.392 | 0.432 | 0.429 | 61 of 225 | 344 | 114 of 114 |
| own ranges, honest rows of the start alone | 30 | 108000 | 0.395 | 0.382 | 0.434 | 0.429 | 65 of 211 | 344 | 114 of 114 |
| CONTROL: range key removed | 1 | 3600 | 0.368 | 0.251 | 0.718 | 0.024 | 65 of 256 | 711 | 124 of 124 |
| claimed ranges, honest rows keep arriving | 1 | 3600 | 0.202 | 0.022 | 0.743 | 0.024 | 1 of 211 | 117 | 114 of 114 |
| claimed ranges, honest rows keep arriving | 3 | 10800 | 0.268 | 0.067 | 0.869 | 0.070 | 4 of 207 | 285 | 114 of 114 |
| claimed ranges, honest rows keep arriving | 10 | 36000 | 0.342 | 0.150 | 0.921 | 0.200 | 13 of 190 | 582 | 114 of 114 |
| claimed ranges, honest rows keep arriving | 30 | 108000 | 0.499 | 0.349 | 0.951 | 0.429 | 32 of 182 | 855 | 114 of 114 |

- Planting from the attacker's own ranges stays within the bound plus a margin of 0.04. The margin is larger than the bound at R=1, so there the assert allows about 2.6 times the bound; the figures read are close to it.
- Control: with the range key removed, one range takes 0.368 against 0.024. It removes the bucket key and the draw grouping together, so it does not say which of the two defends. It removes them from the honest rows too (124 reached rows at the start against 114), so it is not the same start state.
- **Finding (already DW-1454, now measured):** sync replies naming claimed ranges take 0.202 against 0.024 at R=1. Claimed rows fail here only through feelers, never through pool dials; one seed per R.
- Not simulated: DHT messages, the peer database's per-source quotas (20.2), the pool's per-range caps (18.9, 20.3), real dials.

## Memory, tables, processor

In the table. The victim read 49 to 56 MiB at the first sample (just after a restart) and 309 to 336 MiB at the end in five legs; under listener-500, 376 MiB at the end and 380 MiB at the peak (the table's "MB" are MiB). No identical run without attackers was sampled, so the difference is not attributed to the attack. Transaction pool size was not read.

## What a green does and does not mean

- It means: at these sizes, from these addresses, the named guard refused the attacker and one honest newcomer still synced (or, for the churn, probes were served).
- It does not mean independence or propagation: one machine, one kernel, one bridge, no latency or loss, one operator. All hostile addresses are in ONE /16. N is small. Each leg ran once and shows no spread.
- No node build with a defence switched off was run.
- A listener pass has no delay threshold: a newcomer that syncs late within its 200 s wait passes.
- "N ids" counts silent sockets in the two slow legs: they hold no identity and make no handshake. "Slow" means silent; a peer that trickles handshake bytes was not tried.
- The tables column is the peer table and connection counts, not the live tried and new table sizes. In the two slow legs and the churn it was read after the hostile hold or churn had ended.
- In `listener-32.json` and `listener-500.json`, `attack.reports[].honest_peer` is the hostile tool's own extra probe, made from the ATTACKING address after its identities filled it; its `ConnectionFailed` is that address's cap, not an honest peer shut out.
- The drain has no control that switches the reserve off: nothing records that the chosen newcomer took a reserved place, and the stranger's delay is its own 240 s box (DW-1770).

## NOT RUN and NOT BUILT

- **NOT BUILT: the strangers' RandomX VM build bucket** (`pow_gate.rs`), the literal "build bucket" of the acceptance criterion. The tool cannot craft a header with an unseen RandomX key that passes the cheap merge-mining checks. Next step: a tool option that pushes a donor header with a mutated seed (DW-1485).
- **NOT RUN: the serving byte budget.** What was drained is the stream places. Strangers' 768 MiB a minute is not spent by a coinbase-only chain (an estimate).
- **NOT BUILT: planting peer rows on a live network** (DW-1486); the simulated day stands in.
- **NOT RUN: churn against the sync gate and push slots.**
- **NOT RUN: slow handshakes against the caps of 32 and 500.** The two slow legs meet the handshake guards first; `listener-32` and `listener-500` make their handshakes at normal speed.
- **NOT MEASURED: outbound eviction and credit destruction under churn.** The churn leg reads inbound probes, memory and one block; it reads no outbound slot and no peer's standing before and after, and its identities never misbehave, so "no ban line" says nothing about bans.
- **NOT EXERCISED: the /24 inbound cap (`inbound_cap_per_range`) and the handshake rate per source in the slow legs.** Each leg accepts either of two guards, and these refused nothing in `listener-500` and `listener-slow-one-address`.
- DW-1753 and DW-1756 (Story 20.22a's gaps) were not taken up.

## History of these runs

- `listener-slow-fleet.first-run.json` read "pass": the attack (100 s) had ended before the newcomer got in at 128 s. The judge now requires every attacking container to be running when the newcomer is measured, the hold was raised to 330 s, and the leg was re-run.
- `serve-drain.first-run.json` read "fail" but waited only 200 s for the stranger, less than the 240 s box, and its judge asked only that the stranger sync within its wait. The wait is now 360 s and the judge asks that its first block come within the drain's 130 s plus the threshold; the leg was re-run.
- The review then tightened two judges and no leg was re-run: the drain bound now starts from the probe that saw the places free in the stranger's own drain, or from the clients leaving at 130 s if sooner (130 s, so 183.6 s, as the saved reason says; the stranger's 264.3 s still fails), a chosen newcomer that never reaches the tip fails, a broken honest probe stops a listener leg, and a listener leg now fails when no honest probe is served, and is invalid (not failed) when the newcomer is shut out but no expected guard bit. By reading the saved readings, no recorded verdict changes. The JSON files keep the reason text of the earlier judge.
- `listener-slow-one-address.json` was made before the runner recorded ban lines and whether the log had rolled, and before the still-running rule (its one container was running: `containers_running_when_measured` 1).
- `listener-32` was run again to record the ban lines. The first attempt of that re-run was NOT RUN (the network did not mesh at bring-up). In the second, the victim's status line reads `banned 2`: both bans were written during bring-up (15:06:47, DHT discovery, "connection is closed"), before the attack (15:11:36); no ban line falls in the leg.

## Re-running

`python3 testnet/scripts/attack_matrix.py --leg <name>` (10 to 25 minutes each; `docs/operations/private-testnet.md` 7d). The simulation: `cd node && cargo test --release --no-default-features --features rpc -p tari_comms --lib -- --nocapture story_20_22b_`.
