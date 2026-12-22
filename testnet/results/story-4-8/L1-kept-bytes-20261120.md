# Story 4.8 L1: bytes a payment keeps, measured live on two machines (DW-635)

2026-11-20, main (i5-1135G7) + server (i7-8700), ten `agc_node` (LocalNet, plain build, `repo_head` 1c50e114 on both, 0 dirty files), HOME shaper. Nodes 3, 4, 8 and 9 pruned (`prune_proofs`), the other six archive. Driver: `l1_kept_bytes.py` (the 4.8 leg drivers join `testnet/scripts/` with T6).

## What ran
- **Measured run** (08:14-14:04): the wallets' coins split into many small notes, then **1,000 payment blocks, each with at least 10 real PLONK payments** (10,000 payments; 10,060 with the fan-out). Wallet A proved on main, B on server, an epoch's stock at a time. Blocks were mined at 5 s intervals. Then 1,441 empty blocks buried the last payment block below the rewind floor (`MAX_REWIND_DEPTH` 1,440). After 60 s settled, it measured at height 2,609. Verdict `complete`, 0 problems, all 10,060 included (`agc_pay confirm`).
- **Control run** (14:05-14:19): a fresh network on the same plan, empty blocks only, to height 2,617 (8 past: lost races), the same measurement. Verdict `complete`.
- **Proving** `[MEASURED]`: server 1.83 s a payment (6,709 payments), main 3.78 s (3,291), 2 threads each, nodes running.

## Result: (measured - control) / 10,060 payments, per node, LMDB pages in use plus kept block files

| host / role | nodes | LMDB tables | kept block files | **total** |
|---|---|---|---|---|
| main / pruned | 3, 4 | 813-815 B | 297.8 B | **1,111-1,113 B** |
| server / pruned | 8, 9 | 813 B | 297.8 B | **1,110-1,111 B** |
| main / archive | 0, 1, 2 | 4,751 B | 777.6 B | **5,528-5,529 B** |
| server / archive | 5, 6, 7 | 4,750-4,752 B | 777.6 B | **5,528-5,529 B** |

All ten nodes agree to within 2 B across both machines. Per-table figures: `L1-per-table-20261120.json`.

**A pruned node (the home node's default since Story 16.27) keeps about 1,111 B a payment.** Of that:
- **297.8 B** is the kept block file. It equals T4's in-process 298 B (`H(proof)` 32 + 266 B statement) exactly.
- **813 B** is LMDB pages in use:

  | table | B a payment |
  |---|---|
  | note cells | 323 |
  | tag index | 224 |
  | tag fields | 120 |
  | nullifiers | 88 |
  | tag byte 0 | 57 |
  | roots | 2 |

**Why live is above T4's 708.1 B** (`design.md` §9): T4 counted the engine's bytes, about 410 B beside the 298 B file. Live LMDB stores them in 4 KiB B-tree pages, and tables with random keys (nullifiers, tags) fill pages only partly. The gap of about 400 B is that page overhead on a young chain. **Both figures are true; they count different things.** The figure for sizing a disk is the live one.

**An archive node keeps about 5,528 B a payment.**
- **3,893 B** is the note undo journal (`agc_notes_journal`). An archive node keeps it for every block (local policy: `agc_state/mod.rs:33`). Below the rewind floor no rewind can read it.
- The block file is 777.6 B, the whole payment with its proof.
- The note journal follows the same pattern as DW-143's city journal, but is about 3.5x the pruned node's whole cost. Filed for the room in the write-up.

## Excluded, and why
- **`agc_city_journal`** (archive 894.9 MB, 2,611 rows; pruned 495.6 MB, 1,442 rows): DW-143's ~3.4 MB per epoch boundary. It is payment-independent.
  - LocalNet's 10-block epoch makes this run cross 261 boundaries. MainNet crosses 12 a year, about 41 MB a year.
  - The control crossed one more boundary (3.23 MB), so this table is excluded rather than subtracted.
- **Raw `du -b` of the data dir** (the driver's own report: 5.3-6.4 KB a payment): it includes LMDB free pages, because the file never shrinks, and the DHT database. It varies by about 4 MB between identical nodes.

## Labels
Everything in the tables is `[MEASURED]`. The chain is young (2,609 blocks; 22,728 notes), so page fill at scale may differ. Nothing clears I-9.
