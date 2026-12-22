# Story 20.26: the peer policy and what a node depends on, written (2026-12-09) `[CANDIDATE]`

This is a documents-only story, written on the main machine at baseline `d9e782b0`. **No build and no test ran** (D-838: a documents-only story runs none; the no-test window of 2026-12-09 changes nothing for it). Nothing here clears I-9.

## What was written

| File | What |
|---|---|
| `docs/design.md` | New section **7b**, between 7a and 8. Its nine items: identities are free; what is counted by address range; the pool, the tables and the anchors; the sync gate, its classes and its stated bound; bans, boxes and penalties; what survives a restart; seeds and Tor (Story 20.28's answer); the plain statement of what a node depends on; DW-632 put to the room again. |
| an internal security record (not published) | **§11, the closing record.** Fifteen rows, E1 to E15: the story, the file and symbols of each fix, the named test or run with its date and commit, and the state of the evidence. Then a paragraph that brings §6 up to date. **§5** gains one dated line: the old sentence of dependence is superseded by `docs/design.md` §7b, item 8. |
| `docs/decisions/ledger.md` | DW-632's status comment: put to the room again; the ruling goes in §7b once given. The severity line is left to the room. |
| an internal planning record (not published) | One line: the three slots and the command that fills them. |

## How each claim in §7b is marked

Each claim in §7b carries one of three marks:
- **[measured]**: a result file, its date and its commit;
- **[by test]**: a named test whose run is recorded in its story's close;
- **[by reading]**: a file and line, not run.

Every story the section cites as "by test" ran its named tests at its close, before 2026-12-09. Each close record is quoted in AGC-09 §11. Stories 20.20, 20.21 and 20.23 closed in the window, and their runs are owed.

| §7b item | Measured | By test | By reading |
|---|---|---|---|
| 1 identities | | `story_20_5_` (standing, the per-range cap) | `NodeId::from_key`; `PROVEN_STANDING_PERIOD`; `PROVEN_PEERS_PER_ADDRESS_RANGE` |
| 2 address ranges | stream-pin and stream-drip (20.22a) | 20.3, 20.18, 20.12a, 20.12b | every constant quoted, with path and line |
| 3 pool, tables, anchors | | 20.1, 20.2, 20.15a, 20.15b, 20.16, 20.25; the 20.22b simulation (DW-1454) | config defaults |
| 4 the gate | the 20.22a times (in item 8) | 20.10, 20.11, 20.4 | the bound `agc_sync_gate.rs:142-157` and what it assumes |
| 5 bans, boxes, penalties | `serve-thin` (20.13); DW-1770 (20.22b) | 20.13, 20.4, 20.19 | `ban_policy.rs` `FaultClass` |
| 6 restart | **owed (20.23)** | 20.14 | `agc_standing.rs`, `address_tables.rs` |
| 7 seeds, Tor | seed leg (20.27a) | 20.27a, 20.28 | presets; `listener.rs:399-407` |
| 8 the dependence | 20.22a, 20.22b, 16.17 (legs a and b) | 20.25 | `archive_census.rs:9-12`, `alerts.rs:42, :61` |
| 9 DW-632 | 16.17 leg b; **20.23 owed** | | `agc_state/mod.rs:154`; D-814 item 4 |

The constants quoted were read at `d9e782b0` (file and line in §7b). Two were evaluated from the code's own expressions:
- `dialled_grant_bound(1, 46 s)` = 230 s, the figure in `testnet/results/story-20-22/RESULTS.md`;
- `DIALLED_GRANT_BOUND` = 120 + 16 x (7,230 + 32) + 32 = 116,344 s, "about 32 hours" in `RESULTS.md`.

## The three owed slots (G1)

The exact marker `PENDING-STORY-20.23-RUN` appears three times, all in `docs/design.md` §7b:
1. **Item 6:** the time a node restarted under attack needs to be served again: the least and the most over the `restart-*` legs that pass, with each red or `not_run` leg named.
2. **Item 8:** the time and the words with which a node fed a hostile chain from genesis warns its operator, or "no warning within N s" with the health line the node reported.
3. **Item 9:** the room's DW-632 ruling, filed as a D-entry in `docs/decisions/decision-record.md` and cited with its id and date (a deferral is recorded with its id and its trigger).

The server runs `python3 testnet/scripts/restart_poison_legs.py --leg all` once the window ends, with results in `testnet/results/story-20-23/` (if `hostile-chain-genesis` reads `not_run` for a dirty tree, that leg is re-run alone on a clean tree). The main machine then fills the slots. The rows of AGC-09 §11 that cite Story 20.23 (E14, and the restart and poisoned-start items of the §6 paragraph) then change from "run owed" to "measured". When the slots are filled, `grep -rn "PENDING-STORY-20.23-RUN" docs security-assessment` must print nothing.

## The DW-632 ruling: not made here

The ruling is the room's (D-837). §7b item 9 carries the question, the facts and the two options. The spec's recommendation (Open Questions 1 and 2) is not written into §7b as a ruling.

**A fact for the room, from reading only.** Spec Open Question 2 changes its recommendation "if the owed run shows the node does NOT warn within a minute". By reading `node/applications/agc_node/src/alerts.rs`:
- `stale` needs 600 s (`ALERT_STALE_SECS`);
- `work_not_arriving` needs a whole window of 1,200 s (`ALERT_RATE_WINDOW_SECS`);
- only `cannot_follow` (health `Stuck`) could speak within a minute, and in Story 16.17's leg b the node never reported itself stuck.

So the run is likely to show no warning within a minute. That is an inference, and the run decides.

**A second fact.** D-814 item 4 (2026-11-14) kept DW-632 low because "Story 16.17 shows that the manual resync ... works and is loud". The leg measured on 2026-11-16 (`testnet/results/story-16-17/eclipse_16_17-20261116T170010.json`) found it works (70.1 s) and that the node was **silent** for 180.9 s.

## Consistency (T5)

- `grep -rn "one honest\|honest peer\|honest archive" docs/*.md` finds no other normative statement of the dependence. The AGC-09 report's §5 sentence now points to §7b, and §7b item 8 says what changed since it.
- `docs/operations/eclipse-runbook.md` and `docs/operations/private-testnet.md`: every figure §7b also quotes agrees with the code at `d9e782b0`: the alert constants, `MAX_PINNED_PEERS` 8, the Tor group's 8/2/8, the restart legs. Nothing was corrected.
- **Found, not corrected (outside this story's edit):**
  - `docs/design.md` §9, the Story 15.3 paragraph, gives `MAX_BRANCH_LEN = 720`; the code has 1,440 (`node/base_layer/core/src/chain_storage/agc_state/mod.rs:154-160`). That paragraph derives several figures from 720 and is dated at the 120 s block, so changing one number alone would break its arithmetic.
  - DW-632's title says "past height 721", written at the old cap of 720. §7b and the new status comment give 1,440.

## Not done, and why

- **T8 is owed**: the three slots, after the 20.23 run.
- The ledger entries for E1, E2 and E4 to E13 are not filed (epics.md story 20.6, in the backlog), so AGC-09 §11 cites tests, not ledger ids.
- No matrix cell was changed (spec boundary).

## Review patches (2026-12-09)

A review pass sent 17 findings. Each was checked against `RESULTS.md`, `connection-legs.md`, the code and the close records before it was patched. All 17 were patched, one of them only in part:
- §7b now gives the loopback gate times over the three valid legs only (2.2 to 12.8 s) and names the two invalid readings.
- §7b says how 230 s relates to 20.22a's bounds: 275 s and 295 s add a 10 s tip answer and a 35 s or 55 s ceiling.
- The dependence is qualified by the rewind cap (item 9).
- DW-1769 is explained: two addresses of 32 each per /24 fill exactly the 64 range cap, and 8 ranges fill the 500.
- Every unmarked claim now carries a mark.
- The legend names the three runs made on a commit plus uncommitted files, and says the 20.22a ranges span legs, not trials.
- The Tor exception to the loopback exemption is stated.
- The §9 reference is made explicit.
- §7b gives the reason seed credits are not kept, with `pow_gate.rs:30-45`, and DW-1443 for the host-reboot drop.
- The onion range's proven cap (4) is stated.
- A fresh default node has no dialled peer until a seed is named.
- Finding an archive among pruned peers is untested; the 20.23 `one-honest-archive` leg is owed.
- `sync_ceiling`'s clamp to 35 s .. 7,230 s is stated.
- The three slot texts say what they record in each outcome.
- AGC-09 §11: E6, E7 and the 20.15a test say that no red-first run is recorded.
- AGC-09 §11: close-record pass counts were added to E2, E3, E9, E11, E12 and E14. For 20.12b, the close gives no total for the re-run, and the cell says so.
- AGC-09 §11: E5's 20.4-close pass is qualified (its red reading is Story 20.8's run on the code before the fix).
- The owed row is rewritten as asked: the clean-tree re-run, the D-entry, the §11 re-marking, and the machine column ("main" fills the slots; the legs are the server's).

**Patched only in part (item 11).** The pruning-preset attribution was checked and needed no change: `node/common/config/presets/c_base_node_b_non_mining_allow_methods.toml` itself credits `prune_proofs = true` to Story 16.27, and cites Story 21.8 only for the gRPC routes that answer "not held".

## Attacker read (D-823, 2026-12-09)

`check-stories.py` asks a story in AGC-09..14 whose Code Map names `node/` for an attacker read. A separate read-only Sonnet agent loading `agc-agent-tari-expert` (Vikram) read §7b and §11 against the code at `385e5f224eea2a4e782370359dedf714916fe2d4`. It wrote nothing, ran nothing and kept no sanctum. Every constant value it checked matched the code, and the 20 named tests it looked up resolve. In §11 it checked rows E1–E5, E7 and E9–E15; rows E6 and E8 were not checked by this read. It found five errors in §7b, two of substance (the first and the last below). Each was checked against the code and corrected in `docs/design.md`. The read filed nothing; what it left open is deferred in the spec's frontmatter (`deferred:`). The citations it added were read at `385e5f22`, not `d9e782b0`.

- **Medium.** Item 8 asked for a free place in the serving budget only of a node far behind. Every node that must sync needs it, because the peer it dialled sees it as a stranger: strangers hold 12 of the 16 stream places (`push_slots.rs:644`), and a "retry later" answer boxes the peer for 240 s (`agc_peer_sync.rs:624`, DW-1770).
- **Low-medium.** Item 2 said the operator's exempt ranges are "exempt from every limit below". They are not: the gate's range turn and the range penalty pass no exemption (`agc_peer_sync.rs:433`, `agc_range_penalty.rs:87`).
- **Low.** Item 6 listed the comms ban under "Not kept". It is a column of the on-disk peer database (`schema.rs:20`), so it is kept. It is still not reconciled with AGC's ledger (DW-415).
- **Low.** Item 3 cited the outbound-only recovery floor at the wrong file. It is at `node/comms/core/src/connectivity/manager.rs:643-645`.
- **Low.** Item 3 left out that anchors are ranked with no range limit (`agc_anchors.rs:86`). With DW-1379, an attacker in the pool from two ranges can hold all four anchors across a restart.

**Review of the repair (2026-12-09).** Four review layers read the repair. Their patches:
- Item 2 now names the pool's own list, `dht.pool_group_exempt_cidrs`, beside `listener_per_ip_exempt_cidrs`.
- Item 2 limits loopback's Tor-group exception to the limits item 7 lists.
- Item 3 states the anchor capture's conditions: proven, and older than every proven honest peer. No test or leg shows the capture.
- Item 8 says a node is not a stranger to a peer that has proven or pinned it, names the byte budget beside the stream places, and gives the box period as the default short ban period.
- Item 8's drain is marked measured (20.22b, DW-1770), and DW-1771 is noted: the byte budget was never drained.
- The 230 s bound is qualified: under a sustained drain it gives no limit.

**Follow-up review (2026-12-10).** Four review layers read the whole diff since `d9e782b0`; each finding below was checked against the code before it was patched in `docs/design.md` §7b (documents only, no test run):
- The measured legend named three runs made on uncommitted files; Story 20.22b (`6ca3eb03` plus scripts and one test module) is a fourth.
- Item 5: when the range-penalty table is full of live penalties, a new range is counted only if its units beat the lowest live score (`agc_range_penalty.rs:166-176`).
- Item 6: a restored range restarts its decay step (`agc_range_penalty.rs:213-223`), so frequent restarts slow the decay.
- Item 6: "a SIGKILL loses at most the last 60 s" was false. The standing file is rewritten only when its set of rows changes (`agc_standing.rs:304-308`), so a renewed proven peer is not saved; the code's comment at `agc_standing.rs:76` makes the same claim. The code defect is deferred in the spec.
- Item 6 slot (1) and item 8 slot (2) now say what they record when no leg passes, or when the leg reads `not_run` or invalid on a clean tree.
- Item 8: a peer the serving node dialled is also chosen, not a stranger (`push_slots.rs:640-643`).
- Item 8: `range_concentrated` has no wait (`alerts.rs:217-221`); the old text said only `cannot_follow` could speak within a minute.
- Item 8's "What changed": the restart answer now names its two limits (anchor capture, item 3; lost renewals, item 6).
- an internal planning record (not published): the 20.26 row also lists the §7b sentences that say the 20.23 legs have not run.

**Second follow-up review (2026-12-10).** Four review layers read the whole diff since `d9e782b0`; each code claim was checked by reading before it was patched (documents only, no test run):
- **Ledger ids.** The six entries the orchestrator hoisted for this story were numbered DW-2235..DW-2240, ids that `origin/main` (`a077e576`) had already given to Story 18.20's entries (main reached DW-2247). They are renumbered DW-2248..DW-2253, in the same order, in `docs/decisions/ledger.md` and in the story's spec. "What was written" above lists only DW-632's comment because these six were the orchestrator's, not the dev's. The merge into `main` must still run `check-stories.py` (dw-id-unique): if another worktree takes DW-2248..DW-2253 first, they move again, and the AGC-09 E14 cell's DW-2252 moves with them.
- Item 1: standing can end before two hours, by eviction from the 1,024-entry ledger (`proven_ledger.rs:12, :26`).
- Item 2 and AGC-09 E9: the stream-pin and stream-drip passes have no independent red control (DW-1756).
- Item 5: a box lasts the long ban period for a zero-work or dripping holder and the short one for a sync that ended with no verified work and its claim unmet (`agc_peer_sync.rs:622-624, :774-786`).
- Item 6: the standing file is checked every 60 s and rewritten only on a change (the old first bullet said "written every 60 s"); a forward clock jump expires every row; a refused file starts the node with none of the tables (`agc_standing.rs:22-31, :238-239`).
- Item 8: `range_concentrated` can speak only while fewer than 6 outbound peers are connected, given the pool's 3 a range, unless pinned or other dialled peers share the range; the 32-hour worst case rests on the unenforced 16-waiter limit (DW-1434); pinning names DW-1770.
- Story statuses removed from §7b (status lives in `sprint-status.yaml` only).
- AGC-09 E14 names DW-1443 and the two restart limits found by reading.
- The owed row: the clean-tree re-run covers every leg that reads `not_run` on a dirty tree; a cell becomes "measured" only for a leg that ran validly; the dated §5 line and the §11 paragraph items are updated too; the archive sentence's outcome is stated.
