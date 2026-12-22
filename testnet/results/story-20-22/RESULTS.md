# Story 20.22a: the gate and stream attacks against one honest peer (measured 2026-12-07) `[CANDIDATE]`

One server (server), one operator. Repo `637784d8` plus this story's uncommitted script changes; no node file changed. Binaries: `agc_node` sha256 `b23e581dfc4a0567...`, `agc_hostile_peer` `9c0d57029cf33e39...`. Runner: `testnet/scripts/attack_matrix.py`; one JSON per leg here. Nothing here clears I-9.

**Result: 7 legs pass, 2 read invalid (push-squat, junk-pieces), none fails. No leg read red against the node.** The five serving legs ran on loopback only. **The four address-mode passes have no independent red control** (see below), so that acceptance criterion is not met for them (DW-1756).

## Table

| leg | network | N ids / addresses | honest control (s) | red control | honest block (s) / 20.10 bound (s) | RSS peak / end (MB) | CPU used (s) / peak (% core) | tables (victim) | verdict |
|---|---|---|---|---|---|---|---|---|---|
| stream-pin | addr | 16 / 4 | 0.81 | judge check only | 0.36 / 275.0 | 319 / 319 | 3.99 / 50.4 | connections 1/16; peer_table in 16 out 1 addr 5 ranges 2 seen 0 unseen 0; banned 0; rpc_sessions 13/100; drops block_relay.send_failed=16 | pass |
| stream-drip | addr | 16 / 4 | 0.82 | judge check only | 0.35 / 275.0 | 320 / 320 | 6.22 / 45.6 | connections 1/16; peer_table in 16 out 1 addr 5 ranges 2 seen 0 unseen 0; banned 0; rpc_sessions 1/100; drops block_relay.send_failed=16 | pass |
| push-squat | loopback: address limits exempt | 10 / 1 | 1.68 | did NOT read red (not_shown) | 1.67 / 295.0 | 309 / 309 | 0.99 / 15.9 | connections 0/0; peer_table in 0 out 0 addr 0 ranges 0 seen 0 unseen 0; banned 0; rpc_sessions 0/100 | invalid |
| tip-flood | loopback: address limits exempt | 10 / 1 | 1.68 | read red | 12.78 / 295.0 | 311 / 311 | 1.26 / 15.3 | connections 0/11; peer_table in 11 out 0 addr 1 ranges 0 seen 0 unseen 0; banned 0; rpc_sessions 11/100; drops sync.no_work_box=1 sync.gate_busy=95 | pass |
| junk-pieces | loopback: address limits exempt | 1 / 1 | 1.68 | did NOT read red (not_shown) | 35.52 / 295.0 | 309 / 309 | 1.04 / 13.0 | connections 0/2; peer_table in 2 out 0 addr 1 ranges 0 seen 0 unseen 0; banned 0; rpc_sessions 2/100; drops sync.gate_busy=1 | invalid |
| header-replay | loopback: address limits exempt | 10 / 1 | 1.68 | read red | 4.45 / 295.0 | 312 / 312 | 1.55 / 15.6 | connections 0/18; peer_table in 18 out 0 addr 1 ranges 0 seen 0 unseen 0; banned 0; rpc_sessions 70/100; drops sync.gate_busy=38 | pass |
| gate-chain | loopback: address limits exempt | 10 / 1 | 1.68 | read red | 2.22 / 295.0 | 311 / 311 | 2.05 / 16.6 | connections 0/11; peer_table in 11 out 0 addr 1 ranges 0 seen 0 unseen 0; banned 0; rpc_sessions 0/100; drops sync.gate_busy=10 | pass |
| configured-peer | addr | 16 / 4 | 0.81 | judge check only | 0.33 / 275.0 | 319 / 319 | 2.98 / 44.4 | connections 1/16; peer_table in 16 out 1 addr 5 ranges 2 seen 0 unseen 0; banned 0; rpc_sessions 13/100; drops block_relay.send_failed=16 | pass |
| pinned-peer | addr | 16 / 4 | 0.83 | judge check only | 0.33 / 275.0 | 319 / 319 | 3.79 / 42.8 | connections 1/16; peer_table in 16 out 1 addr 5 ranges 2 seen 0 unseen 0; banned 0; rpc_sessions 13/100; drops block_relay.send_failed=16 | pass |

Reading the columns.
- **Time and bound.** Seconds until the victim holds the honest block. The bound is 20.10's `dialled_grant_bound` for one dialled peer (230 s, with a 46 s holder turn) plus one tip answer (10 s) plus the sync ceiling (35 s for 1 block, 55 s for 5). The 120 s period and the grant bound's shape come from `agc_node --print-constants`; the rest is read from the node's source. On loopback the tool also applies its own tighter bound per script (`honest_block.tool_bound_s`; tip-flood 80 s).
- **Honest control.** Address legs: the block's time with no attack, on the same network. Loopback legs: one shared run with no hostile peer (`honest-alone-loopback.json`).
- **Memory** is the victim process (MiB shown as MB), **CPU** its processor time over the sampled window and the highest 3 s rate, in percent of one core.
- **Tables** are the last status line the node wrote in the leg. On loopback every attack run's last line reads tip 40, so it predates the honest block, and push-squat's (`connections 0/0`) predates the attack too: do not read the loopback table column as the state under load.

## The legs

**stream-pin** (address mode, 16 streams never read, 4 addresses). The node said `AGC_SERVE_BUDGET_SPENT: streams full ... bytes left 1073741824, streams open 12`. A fresh stranger was refused at 2 s and 40 s and served at 75 s. The line gives 1 GiB of bytes left at the first refusal. The node writes it at most once a minute, so the refusals at 2 s and 40 s have no line of their own and the probe's refusal text is the same for either cause: that the bytes stayed unspent is an inference (the held streams are never read, and the chain is far too small to drain 1 GiB). On it, the 60 s idle limit freed the places and not the bucket's refill: **DW-1144 is closed on this evidence.** The "red control" re-judges the 40 s reading as the late one. It cannot disagree with a pass, so it checks the judge and is not a control of the node.

**stream-drip** (the same with one item read every 59 s). Same readings: places taken (12; the tools asked for 16 and each address's fourth stream was refused because the 12 stranger places were full, not by the per-address cap of four), freed by 75 s. The judge would also accept a release as late as 180 s, which the rate floor could explain; this run was served at 75 s. The clients went on reading from their own buffers (3 items a stream), so an application-level drip does not keep a place on the node (DW-1484 updated).

The 12 is by design: strangers hold at most 12 of 16 places and 4 are kept for chosen peers. A stranger refused during the pin is the expected cost, not a finding. Whether a chosen peer's stream is served from the reserve during the pin was not probed here.

**push-squat** (10 identities, loopback). Chosen peer 1.7 s; the same peer as a stranger 3.3 s, 1.97 times, under the 2.0 threshold fixed in `push_squat.compare_control`. **Invalid:** the block is on time but nothing shows the leg could have failed. The threshold was not moved and the leg was not re-sampled (DW-1754).

**tip-flood** (10 identities with churn, loopback). Chosen 12.8 s; as a stranger it was not delivered within the tool's 80 s. Pass.

**junk-pieces** (1 identity: the tool has no more, loopback). Chosen 35.5 s, stranger 35.4 s: both wait out the junk holder (36 s, stated bound 46 s). **Invalid** as a defence reading (DW-1754); the block arrived inside the bound.

**header-replay** (10 identities, loopback). Chosen 4.5 s, stranger 29.0 s. Pass.

**gate-chain** (10 identities, loopback). Chosen 2.2 s, stranger 204.1 s. Pass. **No churn** (DW-1752), and the identities stay inbound strangers, so 20.10's E6 is not exercised (DW-1433).

**configured-peer** (`force_sync_peers` naming the one honest peer) and **pinned-peer** (`pinned_peers`), each under the **stream-pin** attack. The node's log confirms each setting took effect (`setup.setting_took_effect`). Both read like stream-pin: places freed by 75 s, block in 0.33 s. This attack goes against the victim's serving side, not its own sync, so it shows that the settings do no harm under it, **not** that they help. Under the gate attacks neither setting was run.

## What the memory figures say, and do not

On the address legs the victim read about 55 MB at the first sample and about 320 MB at the peak and the end, in every leg. The loopback targets read about 310 MB. The first sample is just after a restart and before the first block it verifies. What allocates the difference was not measured, and there is no memory sample of an identical run without the attackers, so these figures do not attribute any of it to the attack or clear the attack of it.

## What a green here does mean

- Against these scripts, at these sizes, the one honest peer that the victim dialled delivered its block inside the stated bound.
- On real addresses, 16 unread or slowly read streams asked from 4 addresses got the 12 stranger places, and a fresh stranger was served again at 75 s.
- For tip-flood, header-replay and gate-chain, the same honest peer as a stranger did measurably worse, so the leg can tell the two apart. Only tip-flood's stranger run missed a bound: header-replay's (29 s) and gate-chain's (204 s) are inside the 295 s the leg is judged by, and read red by the 2.0 ratio alone.

## What it does not mean, and what is NOT RUN

- **Not independence, not propagation.** One kernel, one bridge or loopback, no latency or loss, one operator.
- **NOT RUN: the five serving legs on real addresses** (DW-1753). Loopback is exempt from every address-keyed limit. Their 10 identities share one address.
- **NOT RUN: gate chaining with churn** (DW-1752).
- **NOT RUN: any node build with a defence switched off.** The red controls change the honest peer's standing (a stranger) or, for the streams, judge the reading taken before the release.
- **NOT RUN: the configured and pinned peer under a gate attack.** With `force_sync_peers` the node polls no stranger, so the tip flood cannot arm; no variant was built.
- Each leg ran once. One sample shows no spread.
- The 295 s and 275 s bounds are for one dialled peer with a 46 s holder turn. The node's own `DIALLED_GRANT_BOUND`, for the most waiters and the longest turn, is about 32 hours (DW-1434).
- The runner was tightened after these runs, in review: a broken probe, a failed no-attack control or a hostile container that ends early now reads invalid or not run. No leg was re-run under it.
- The stream legs' honest block arrives by relay in under a second; the stream attack does not touch that path.
- N is small (1 to 16 identities, at most 4 hostile addresses, all in one /16).
- The per-address stream cap of four was not shown to bind: the 12 stranger places ran out first.
- **The victim's transaction pool size was not read.** The status line gives the pool's configured limit (`PoolMax`) and this runner does not record it.
- The four stream result files say "the byte bucket was never spent" in `reasons`. Read it as the inference described under stream-pin. The judge's wording is corrected; the files are left as recorded.
- A follow-up review changed the runner's judges again (late probes, a failed no-attacker control, a stale summary row). No leg was re-run under them.

## History of this run

- The first stream-pin attempt was recorded NOT RUN: the teardown met a hostile container still removing itself. The runner now waits for the containers and tries the teardown twice.
- Two runs were cut short by the session's own command timeout and torn down by hand; neither wrote a result.
- The first loopback results reported push-squat and junk-pieces as pass although their red controls read nothing. The judge was corrected to require a red control that reads red and a no-attacker honest control, and the five files were **re-judged from their recorded runs** (not re-run; each file says so in `judged`).
- configured-peer ran twice. The first run read `Banned: 1` on the victim with no log kept; the second (the file here) recorded the ban lines and read 0 (DW-1755).

## Re-running

`python3 testnet/scripts/attack_matrix.py --all` (about an hour; see `docs/operations/private-testnet.md` 7d). Exit 0 all pass, 1 a fail, 2 an invalid or a leg not run: with the two invalid legs above, `--all` exits 2 today.

## Story 20.22b: the connection legs

In [`connection-legs.md`](connection-legs.md), with the simulated day's table (R, rows planted, attacker share, stated bound). The summary above is Story 20.22a's; 20.22b's six legs read 3 pass, 3 red against the node (DW-1768, DW-1769, DW-1770).
