# Story 15.3: the archive's serving budget, measured

Machine: the server (`server`, 12 cores, 14 GB RAM, Linux 7.0), unloaded apart from other sessions' builds. `[CANDIDATE]`; nothing here clears I-9. Local serving policy: no consensus rule reads it (`story_15_3_serving_budget_is_read_by_no_consensus_path`).

## Constants (all `[ESTIMATE]`, `push_slots.rs`)

`SERVING_WINDOW` 60 s; `SERVING_WINDOW_BYTES` 1 GiB (also the burst); `MAX_CONCURRENT_STREAMS` 16; `DECODE_WEIGHT` 2 (a placeholder, chosen by argument, not measured).

## In process (`node/base_layer/core/src/chain_storage/agc_state/tests/story_15_3.rs`, virtual clock, real `ChainModelHost` over LMDB, real `AgcSyncRpcService`)

| run | result |
|---|---|
| 64 distinct node ids reading headers, blocks, compact blocks and a fetch (300 blocks of 469 B, budget 9,380 B = 20 blocks) on the UNMODIFIED service | 16,689,365 B read (one id alone: 261,233 B), RED |
| the same with the budget | 9,380 B read, GREEN (bound: budget + 16 x largest read = 16,884 B) |
| honest fresh node, 2,000 blocks, default budget | completes in 1 sync run; 1,876,000 B read; 20 streams; 0 `retry later`; 0 s virtual |
| honest fresh node, 2,000 blocks, budget cut to 1.1 rounds (743,000 B a window) | completes in 3 sync runs; 2,011,072 B read; 24 streams; 2 `retry later`; 120 s virtual |

The cut budget is 1.1 rounds, not a tenth: a literal tenth (93,800 B) never finishes, because a sync round fetches all its headers and then all its blocks before applying any, and a `retry later` mid-round discards them (DW-946).

## Live, ten nodes (run by the server's hand-off driver, 2026-11-15, default budget)

Build: `--no-default-features --features failpoints,localnet-foundation-signer`. `up.sh --nodes 10 --no-proxy --prune 1,...,9` (node 0 the archive), `agc_live.sh prune` (the leg's full flow; `--only-fresh` needs a network already past the floor): PASS. Tip 860 on all 10 nodes; node 9 wiped and seeded from pruned node 1 reached the tip 860 in 60.1 s with every block verified, 0 `pruned below` answers, 0 bans, 8,610 hashes equal. `AGC_SERVE_BUDGET_SPENT` lines: none logged (the default 1 GiB budget is not reached by 860 near-empty blocks). Files: `live-prune-PASS.json`, `live-prune.log`.

NOT run live: the budget cut to a tenth. No test-only knob exists, none was added, and a literal tenth never completes (DW-946); the cut is shown in process (1.1 rounds, table above). DW-633 stays carried by name for Story 6.4b / 15.4 for that piece.

## One year of blocks, `[DERIVED]` arithmetic

A fresh node reads each block twice (its header, then the block), so 2 x block bytes a block against 1 GiB (1,073,741,824 B) a minute. Blocks a year: 262,800 at the code's 120 s target, 525,600 at the ruled 60 s.

| block | read a block | blocks a window | time, 120 s blocks | time, 60 s blocks |
|---|---|---|---|---|
| median floor 27,230 B | 54,460 B | 19,716 | 13.3 min | 26.7 min |
| full block, 64 MiB | 134,217,728 B | 8 | 22.8 days | 45.6 days |

One round (720 blocks, both reads) is 39 MB at the median floor, 392 MB at the surge cap (272,300 B), 96.6 GB at the ceiling: the last cannot fit any one 1 GiB window (DW-946).
