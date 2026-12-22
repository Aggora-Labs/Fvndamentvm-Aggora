# bench/hobby_node_sizing: what a hobbyist's node stores, downloads and verifies (2026-10-26)

The arithmetic and the outside evidence behind [`docs/research/transaction-constraint-future.md`](../../docs/research/transaction-constraint-future.md) §5A.
**A dated record, not a decision, and not a measurement of a real network:** nothing here was run on a live network. The only relay
measurements AGC has are on loopback (`docs/operations/private-testnet.md`). Nothing clears I-9.

| file | what it is |
|---|---|
| `hobby_node_sizing.py` | the model: payments a second, block fill, download (once each, and by the push flood at 6 and 11 copies), verify cores, storage a year (pruned, lean, whole blocks), joining a year late, the rewind window, and what a given line (cap or Mbit/s) can carry. Standard library only, no I/O. `python3 hobby_node_sizing.py` prints five loads and the tables; its docstring says where every input comes from (`[MEASURED]` Story 6.4 and Jawad's depth work, `[READ]`, `[CITED]`). |
| `web-findings.md` | the outside survey (Zcash Tachyon and witnesses, Bitcoin pruning, assumeutxo, compact blocks and Erlay, Monero, Ethereum, Mina, proof sizes and Barretenberg recursion, aggregation, filters, disk prices and data caps), every figure with a URL and a date, and every unverified figure marked UNVERIFIED. |

## Inputs that matter, and how sure each is

| input | value | status |
|---|---|---|
| payment on the wire | 6,920 B (proof 6,528 B) | `[MEASURED]` Story 2.4, D-33 |
| a pruned node keeps | 874 B a payment (424 files + 234 tag tables + 176 tree cells + 40 nullifier row) | `[MEASURED]` Story 6.4, D-224, `docs/design.md` §9 |
| one proof verifies in | 4.1 ms (one thread); `design.md` still says ~10 ms | `[MEASURED]` (`bench/note_tree_depth/`) |
| verifications of each payment on a node | 1 to 3 | `[READ]` D-217 §5 |
| copies of each payment a node receives | 6 to 11 | `[DERIVED]` from `agc_relay.rs`, `item_relay.rs`; **not measured**: the first thing to measure on the ten-node testnet |
| disk prices | $51.87/TB HDD, $226/TB NVMe (median, 2026-10-26) | `[CITED]` diskprices.com |

## How to re-run

`python3 hobby_node_sizing.py`. To size another load, add a line to `scen` at the bottom of the script. To test a different assumption (a
different proof size, copies per payment, verify time), change the constant at the top and re-run. Decimal units; a month is 30 days.

## What it deliberately does not model

LMDB page overhead (unmeasured; §4.2 of the document uses ×2 as an estimate), real peer degree and latency, mempool churn, the cost of
the tree hashing on one serial hasher (§3, a separate wall), reorgs, and any proof system other than today's.
