# The long rehearsal `[CANDIDATE]`

A run of 48 hours on one machine, before a public test network opens. One command starts it, samples it every minute, judges it and stops everything.
Nobody has to watch. **No run of it has been made yet.**

The limits are written down before the run, in [`long_limits.json`](../../testnet/scripts/long_limits.json). The judge is
[`long_judge.py`](../../testnet/scripts/long_judge.py). It reads the samples and the limits, and nothing else.

## What runs

- Ten nodes on TestNet's own rules, on loopback, as in [§7o of the private network page](private-testnet.md#7o-ten-nodes-on-testnets-own-settings-story-268-candidate).
- One miner with real RandomX work, on node 0. The run picks its threads so that it makes between 700 and 950 hashes a second, if the machine can.
  If it makes under 700 beside ten nodes, five nodes run instead, and the record says so.
- A regtest `monerod`, and a small relay before it ([`monero_relay.py`](../../testnet/scripts/monero_relay.py)).

| Hours | 48-hour run | 3-hour form (minutes) |
|---|---|---|
| Monero stands still: its daemon answers and its height does not move | 6 to 7 | 10 to 30 |
| Monero gets a new mining key (about 2,000 regtest blocks are made) | 7.5 | 41 |
| A window for a second miner | 12 to 16, and 30 to 34 | 45 to 70 |
| A planted fault, only with `--plant` | | 100 (to 120 or 125) |
| End | 48 | 180 |

## Start it

The machine needs 16 GB of memory, 8 GB of it free, and 15 GB of disk free. Nothing else may use it: no node, miner, build or tmux session `agc*`.
If it is busy, the run starts nothing.

```bash
nohup python3 testnet/scripts/long_rehearsal.py > long.log 2>&1 &                                     # 48 hours
nohup python3 testnet/scripts/long_rehearsal.py --short > long.log 2>&1 &                             # 3 hours
nohup python3 testnet/scripts/long_rehearsal.py --short --plant split > long.log 2>&1 &               # 3 hours, with a fault put in
```

The build and the measurement of the hash rate come on top of these times. `--no-build` uses the programs there are. `--threads N` fixes the miner's threads.

**Planted faults** show that the judge is not blind. `stop-node` kills node 9 (the check `nodes_up` must turn red). `split` cuts the network in two
halves for 20 minutes (`splits`); for this fault the nodes name their neighbours as seeds (`up.sh --seeds-not-pins`), because a node never bans a pinned
peer, and the run ends if a link still joins the halves. `stall-miner` stops the miner for 25 minutes (`block_gap`). The record says `plant_caught`, and with `--plant` the
exit status is 0 if the fault was caught and 1 if it was not.

**Stop and go on.**

- Ctrl-C or `kill` (SIGTERM) ends the run, stops everything and judges what was sampled.
- `kill -USR1 PID` ends only the tool and leaves the network up. The log prints the PID. The same is true after `kill -9`.
- `python3 testnet/scripts/long_rehearsal.py --resume` goes on. If more than 10 minutes passed without a sample (5 in the 3-hour form), the run is
  `not measured`.
- `python3 testnet/scripts/long_rehearsal.py --stop` ends a run that was left up.

A change of a program, a setting, the genesis id or the limits makes the run **void**. It stops, and it must start again.

## A second machine, in a window

The run never fails because nobody joined. When a window opens, the log (and `testnet/run/long/<time>/window.txt`) prints two commands: an `ssh` tunnel to
the server, and the `agc_miner` line to run through it. Use the same build of `agc_miner`. Stop it when the window closes. The run notes from the chain what
came: which blocks the other miner found, and about what hash rate that is.

## What it leaves

- `testnet/run/long/<time>/samples.jsonl`: one line a minute, only ever added to.
- `testnet/results/long-rehearsal/<form>-<time>.json`: the record, with a verdict and a reason for each check, and a packed copy of the samples beside it.

Judge a run again, later, from its samples alone:

```bash
python3 testnet/scripts/long_judge.py testnet/results/long-rehearsal/NAME.samples.jsonl.gz
```

## The verdict

Each check says `passed`, `failed` or `not measured`. **What was not measured is never a pass.** The run is `failed` if one check failed. Else it is
`not measured` if it is void, or if a check that must be measured was not. Else it is `passed`, and the record lists what was not measured. Four checks
may stay unmeasured: the city award, the two windows, and one of the two block-time checks (not both).

Exit status: 0 passed, 1 failed, 2 nothing was started, 3 not measured.

## The limits

Blocks are found by chance: the time for one block follows the exponential law. So an honest run can break a limit on a mean or on a gap. The last column
says how often, for the smallest sample the limit is judged on. A mean over more blocks is wrong less often.

| Check | 48 hours | 3 hours | Why | An honest run breaks it |
|---|---|---|---|---|
| `duration` | 48 h, no hole over 10 min | 3 h, no hole over 5 min | Time nobody sampled was not watched. | not by chance |
| `nodes_up` | no node down in any sample | same | Nothing is planned to stop. | not by chance |
| `no_crash` | no restart, no panic | same | A node that came back still crashed. | not by chance |
| `no_ban` | no ban of a peer | same | Every peer here is honest. | not by chance |
| `one_genesis_one_program` | one genesis id, one program hash | same | Ten nodes must be the same network. | not by chance |
| `one_chain_at_end` | one hash at every height on every node | same | Nodes that agree on one chain is the point. | not by chance |
| `splits` | none longer than 10 min (3 blocks apart, or two hashes) | 5 min | Ten block times. Nodes on one machine hear a block in seconds. | not expected [ESTIMATE] |
| `floor_block_time` | mean within 10 % of 60,000 / hash rate, over 700 blocks or more | within 35 %, over 60 | On the floor every block costs the same work. | 0.8 % at 700 blocks; 0.7 % at 60 |
| `above_floor_block_time` | mean 54 to 66 s over 12 h above the floor | 42 to 78 s over 100 min | The target is 60 s. Only one long stretch counts: single slow blocks would be picked out otherwise. | 0.7 %; 0.3 % |
| `window_1`, `window_2` | difficulty rose above the floor, and was down again 135 blocks after | 90 blocks | One and a half difficulty windows of 90 blocks. | at most 0.3 %; 0.7 % [ESTIMATE, from a model] |
| the same windows | not `failed` unless all miners surely made 1,500 H/s or more, over 135 blocks, and the difficulty never passed the floor | over 30 blocks | 1,500 H/s is 1.5 times what holds the floor. "Surely" is the low end, at 99 %, of what the server's share of the blocks allows. | under 0.000001 %; 0.0001 % |
| `miner_rate` | at least 700 H/s | same | Below that, blocks are too slow to fill the run. | not by chance |
| `block_gap` | no 30 min without a block | 20 min | The miner stopped, or nobody took its block. | under 0.001 %; 0.01 % |
| `monero_stall` | Monero still for 1 h, AGC makes 20 blocks, Monero moves within 10 min after | 20 min, 3 blocks | AGC must go on when Monero does not. | 0.006 %; 0.009 % |
| `key_change` | AGC makes 5 blocks after Monero's new key | same | The miner and all nodes took the new key. | not by chance |
| `city_counters` | equal on every node | same | Same chain, same money. | not by chance |
| `liveness_drops` | no message dropped (the node's own counters) | same | The network is honest and small. | not expected [ESTIMATE] |
| `memory` | no process grows over 8 MB an hour | 40 MB | Ten nodes growing 8 MB an hour add 3.8 GB in two days. | not by chance |
| `open_files` | no process gains over 2 an hour | 20 | A leak of about 100 in two days. | not by chance |
| `disk` | under 312 MB an hour | same | 15 GB spread over 48 hours. [ESTIMATE] | not by chance |
| `log_size` | under 156 MB an hour | same | Half of the disk limit. [ESTIMATE] | not by chance |
| `clock_steps` | no step over 2 s | same | A stepped clock bends block times. | not by chance |
| `city_award` | not run | not run | TestNet's city keys are still placeholders, so no award can be signed. The run notes the epoch boundaries it passed. | |

Growth (`memory`, `open_files`, `disk`, `log_size`) is the slope over the second half of the run, after the caches have filled. The memory, open-file and
3-hour limits are first guesses. A first run may show that one is wrong. Then change it in `long_limits.json`, say why, and run again.

The 3-hour form has wider limits on block times: with about 150 blocks, a 10 % limit on the floor would fail an honest run about one time in five.
Its purpose is to show that the script and the judge work.

## What to expect in the windows

- **Above the floor for 12 hours will most likely be `not measured`.** One miner near the floor leaves the difficulty on the floor. It rises while a
  second miner is in, and the windows are 4 hours.
- **No second miner: both windows say `not exercised`.** Then the difficulty was not tried at TestNet's settings, and the record says so.
- A difficulty that never passes the floor **fails** the run if the second miner was surely strong enough (the row above). A weaker second miner reads
  `not exercised`, so read the window's line in the record.

## What it does not show

- One machine, loopback, one operator. It shows agreement, never how blocks spread over the internet.
- One honest miner, sometimes two. Nothing here is an attack, and nobody outside the project has reviewed anything by it.
- A sample is taken once a minute. A split or a node silent for less than that can be missed. A restart is not missed: the process changes.
- No payments and no city awards are made, so the check on the city counters sees no money move.
- 48 hours is not a year. A slow leak under the limits stays hidden.
- It changes no rule of the chain. A passed run does not make the software secure or ready for production.
