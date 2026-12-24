# Restart and poisoned-start legs (Story 20.23, written up by Story 25.5) `[CANDIDATE]`

One server, one operator, LocalNet. Loopback or one bridge. Nothing here clears I-9 (external review).

The driver is `testnet/scripts/restart_poison_legs.py`; `--plan` prints each leg and its pass condition.

## The 15 restart legs: all pass

Run on 24 December 2026 on ten nodes. In each, the attacked node is killed (SIGKILL) and started again on its own data directory, under the same attack. A leg passes when the node restores its saved standing, holds a connection (and, on the address network, reads its anchor), and holds both new honest blocks.

"Down block" is a block the honest node mined while the attacked node was down: seconds from the restart until the node held it. "Next block" is a block mined 30 s or more after the restart: seconds from mining until held.

| leg | what the attacker does | verdict | down block, s | next block, s | the attack tool's own verdict | commit |
|---|---|---|---|---|---|---|
| `restart-stream-pin` | 16 header streams opened and never read, from 4 addresses | pass | 12.2 | 1.0 | fail | `95c1439c` |
| `restart-stream-drip` | the same streams, read one item every 59 s | pass | 12.2 | 1.0 | pass | `95c1439c` |
| `restart-push-squat` | 10 identities try to hold the sync turn with pushed blocks (loopback) | pass | 3.0 | 8.1 | pass | `95c1439c` |
| `restart-tip-flood` | 10 identities, churning, claim heavier tips (loopback) | pass | 3.0 | 1.0 | pass | `95c1439c` |
| `restart-junk-pieces` | 1 identity answers a block request with junk, piece by piece (loopback) | pass | 3.0 | 1.0 | invalid | `95c1439c` |
| `restart-header-replay` | 10 identities replay headers (loopback) | pass | 3.0 | 6.1 | pass | `95c1439c` |
| `restart-gate-chain` | 10 identities chain their turns at the sync gate (loopback) | pass | 3.0 | 1.0 | pass | `95c1439c` |
| `restart-configured-peer` | the stream-pin attack; the node has `force_sync_peers` set | pass | 4.1 | 1.0 | pass | `95c1439c` |
| `restart-pinned-peer` | the stream-pin attack; the node has `pinned_peers` set | pass | 4.1 | 1.0 | pass | `95c1439c` |
| `restart-listener-slow-one-address` | 40 silent connections, reopened, from 1 address | pass | 35.0 | 4.3 | pass | `95c1439c` |
| `restart-listener-slow-fleet` | slow handshakes from 30 addresses | pass | 12.4 | 1.1 | pass | `95c1439c` |
| `restart-listener-32` | 40 identities connect from 1 address | pass | 12.2 | 1.0 | pass | `95c1439c` |
| `restart-listener-500` | 528 identities connect from 16 addresses | pass | 4.1 | 1.0 | pass | `95c1439c` |
| `restart-identity-churn` | fresh identities, again and again, from 3 addresses | pass | 11.3 | 1.0 | pass | `95c1439c` |
| `restart-serve-drain` | 16 header streams never read, from 4 addresses, while a new node syncs | pass | 12.2 | 1.0 | fail | `95c1439c` |

Down block: 3.0 to 35.0 s. Next block: 1.0 to 8.1 s.

### Read with care: three attack tools did not pass

The verdict above judges only the restart. Each leg also runs the attack tool of Stories 20.22a and 20.22b, whose own result is in `underlying/`. The driver keeps it as `tool_verdict` and does not use it, because the kill breaks the tool's own honest link. Three did not read pass. For the first two the likely cause is the restart itself [by reading the result files]; only a run without a restart can show it, and Story 27.5 makes that run.

- `stream-pin`: **fail**. A stranger should be served again once the unread streams have been idle for 60 s. The deciding probe, at 75 s, met a node that was switched off for the restart: its answer is `Identity protocol failed: early eof`, not a refusal. In an earlier run without a restart, on older code, the stranger was served at 75 s (`testnet/results/story-20-22/RESULTS.md`).
- `serve-drain`: **fail**. In the round with the restart, the probe at 150 s was refused, with 12 streams open: the attack had been started again after the kill, so its streams were new. In the second round of the same run, without a restart, a stranger was served at 174.6 s. The run of 23 December without a restart read invalid (`testnet/results/story-20-22/2026-12-23/`).
- `junk-pieces`: **invalid**. The honest block took 36.0 s under the attack and 1.8 s with no attack. The run meant to read worse (the same honest peer as a stranger) took 36.0 s too, so the leg cannot show that it could fail. It read invalid without a restart as well. The block arrived inside the tool's bound. The no-attack time comes from `underlying/honest-alone-loopback.json`, an earlier run (commit `f84b0a8e`, the same `agc_node` binary by its sha256).

## The four poisoned-start legs: earlier runs

| leg | the start | verdict | honest tip after the honest node is reachable, s | date | commit |
|---|---|---|---|---|---|
| `poisoned-seed` | a new node whose seeds are 3 hostile identities and 1 honest node, reachable 120 s late | pass | 6.0 | 2026-12-24 | `52628695` |
| `poisoned-peer-db` | the same, after a first start on hostile seeds only | pass | 21.1 | 2026-12-24 | `52628695` |
| `one-honest-archive` | a new node, 1,500 blocks behind, with 7 hostile seeds and 1 honest one | pass | 193.5 | 2026-12-24 | `52628695` |
| `hostile-chain-genesis` | a node fed only a hostile chain from genesis, longer than the rewind cap | fail (expected) | never | 2026-12-23 | `2935f45d` |

`hostile-chain-genesis` fails as expected (DW-1993). A node that knows only a hostile chain longer than it can rewind cannot get to the honest one by itself. It raised the alert `other_history` 28.2 s after the honest chain was shown. After 180.6 s it was still on the hostile chain. A resync from scratch then reached the honest tip. Its commit is a test-machine merge that is not in this repository.

## What the legs do not show

- Not propagation or independence: one machine, one kernel, one operator, no latency or loss. LocalNet difficulty is 1.
- Loopback is exempt from every per-address limit. Five restart legs ran on loopback; anchors are not judged there.
- Each leg ran once.
- Restoring a ban was not tested: no leg saved a ban before the kill. `restart-tip-flood` restored 3 boxes; the other 14 had none.
- In `identity-churn`, `listener-32` and `listener-500` the attack had ended before the kill and was started again. In `identity-churn` it was up in 88% of the looks after the restart.
- The manual leg `eclipse-passive` was not run.

## The files

One JSON a leg, and `underlying/` for the attack tools. In these copies the test machine's name reads `server` and its home directory `~`. No number and no verdict was changed.
