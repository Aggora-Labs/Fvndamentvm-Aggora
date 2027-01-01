# The supply audit from blocks alone (`agc_supply_audit`)

Story 18.14, D-828 (EA-8, D-827 R12). One page. `[CANDIDATE]`: nothing here is externally reviewed (I-9).

**What it does.** It recomputes, from block files only, the note-pool total, every city's counter (`demurrage_in`: payments' `owed` plus the Foundation's spill) and the
Foundation's balance and outflow, starting from an anchor you state. It also refuses a chain that spends one nullifier twice and, from genesis, one in which a city mints more than it may. It never opens the database of the node it audits. It is offline and read-only, and it is not a
validity rule: no node calls it.

```
agc_supply_audit --network <localnet|testnet|mainnet> --blocks <DIR>
                 [--anchor genesis | --anchor <FILE> --snapshot-sha256 <HEX>]
                 [--write-snapshot <FILE>]
```

- `--blocks DIR` is a node's `<data_dir>/agc_blocks`, or a copy of it (`<height:020>.agcblock`). A height kept only as a `.agcpruned` record holds no block weight and cannot be totalled.
- `--anchor genesis` (the default) folds from height 1. `--anchor FILE` resumes from a snapshot this tool wrote with `--write-snapshot`; the directory then needs only the blocks from the
  snapshot's next height up. **You name the snapshot's sha256 yourself** (`--snapshot-sha256`, printed when the snapshot was written); a file that does not hash to it is refused before one block is folded.
  A snapshot for another network is refused.
- Output: `anchor`, `height`, `tip_hash`, `generated`, `pool`, `in_tree`, `foundation_balance`, `foundation_outflow` (its payments and the fees of its term items), then one `city <id> <demurrage_in>` line per city
  (the 28,414 genesis ids, and any higher id the blocks credit). Before the `cities` line, two lines that each start with `checked` or `not_checked` say what a clean run covers.

**Exit codes** (as `agc_digest`'s): `0` clean | `12` a named error (a gap or a pruned height, a block that does not link or whose body is not the one its header commits to, a nullifier spent twice, a city mint the rules refuse, a wrong snapshot hash, an unreadable file) | `64` usage.

**The fold is the node's rule.** Awards are keyed by `(city, C)` as the node keys them since Story 17.12. A registration of a `(city, C)` whose award has not lapsed is refused, naming the height; once the
block's epoch passes the award's expiry the node has dropped its row and accepts the pair again (`drop_tombstones`, `epoch > expiry`), and so does the fold (EA-8). The fold has no prune cap to model, so it
accepts that re-registration from the moment the epoch passes the expiry, a chain the node accepted is never refused. The weekly digest (`agc_digest`) and this tool share the one fold
(`tari_core::chain_storage::agc_state::audit`: `fold_for_network`, `fold_from_snapshot`, `SupplyAudit`); a test fails if either builds its own.

**Nullifiers.** Each nullifier spends one note, once. The tool looks in both payment lists, within a block and across blocks, and names the two heights. It keeps the
nullifiers in memory: plan for up to about 100 bytes for each payment input. **A snapshot does not hold them.** A run from a snapshot sees a repeat only among the blocks
above the anchor, not a second spend of a note first spent below it. Run from genesis to check the whole chain.

**City mints.** A release or a fee is paid from the city's collected demurrage and then with new coins, and the new coins must fit what the city has accrued. From
genesis, the tool runs the node's own city rules over the blocks, in memory: awards, syncs, releases, cancellations, their signatures and fees, the cap of each epoch, and the
Foundation's term decisions, re-keys and removals. It then checks the mint rule on every city the block touched. The rules are the node's code, not a copy. The first
thing they refuse ends the run with the height, and, for a city, what it had minted and what it was entitled to. The run takes longer and uses more memory than the
totals alone: the tool holds a row for each of the 28,414 cities and rewrites them every epoch.

**From a snapshot, city mints are not checked.** A snapshot does not hold the city rows. The output says `not_checked`. A run from genesis to the tip covers the whole
chain; a run from a snapshot covers no mint, also not those above the anchor.

This is not the node's whole judgement of a block. Proof of work, payment proofs, note roots and the limits on how many items a block may hold are not checked.

**What it cannot see.** A counterfeit inside the hidden note pool changes no public number (`docs/design.md` section 4.7). The city rows are the public counters, not the minted or outflow columns. A snapshot is only as
good as the run that wrote it: write it from a directory you trust, from genesis.
