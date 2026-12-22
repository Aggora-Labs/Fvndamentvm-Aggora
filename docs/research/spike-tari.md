# Spike: fork Tari's base layer as AGC's node? — Q-C25

> 💻 **Amelia, 2026-09-18.** P0 item 1 of [`implementation-plan.md`](../../archive/planning/implementation-plan-2026-09.md).
> **Recommendation: GO.** Fork Tari's base layer. Keep its networking, chain mechanics and
> Monero merge-mining. Replace its transactions and its wallet; re-parameterise its block reward
> to AGC's Monero schedule (D-10).
>
> Tari at commit **`5e3d1d7`** (2026-09-18, `5.7.0-pre.9`), BSD-3-Clause. Built and run on this
> laptop (i5-1135G7, 4 cores / 8 threads, 15 GB). `[MEASURED]` means run here; `[READ]` means
> read in Tari's source, with the path; `[ESTIMATE]` is judgement. Nothing was added to this
> repo except this report: all clones, builds and chains ran in a scratch directory.

## S-1 · It builds

`[MEASURED]` `cargo build --release -p minotari_node -p minotari_merge_mining_proxy`:
**~18 min** from clean on 4 cores, peak 2.1 GB RAM. `minotari_node` 80 MB, proxy 25 MB.
A 45-crate workspace; 898 crates in the lock file.

⚠️ One local snag, not Tari's: this machine lacks the `libsqlite3.so` linker symlink (the
`-dev` package). Worked around with a local symlink and `LIBRARY_PATH`. On a build server:
`apt install libsqlite3-dev`.

## S-2 · The mining algorithms: "Monero merge-mining only" is mostly configuration

`[READ]` Tari's RFC says two algorithms. **The code has four:** `RandomXM` (merge-mined with
Monero), `Sha3x`, `RandomXT` (Tari's own RandomX) and `Cuckaroo` —
`base_layer/transaction_components/src/tari_proof_of_work/proof_of_work_algorithm.rs`.

**How the split is set:** a per-network map of `PowAlgorithmConstants` (target time, min/max
difficulty per algorithm) in
`base_layer/transaction_components/src/consensus/consensus_constants.rs`. The permitted
algorithms are simply that map's keys (`current_permitted_pow_algos()`). **A network with only
`RandomXM` in its map accepts only Monero-merge-mined blocks.**

**Three things that go beyond configuration:**
1. **Chain weight is the *product* of the algorithms' accumulated difficulties**
   (`base_layer/core/src/blocks/accumulated_data.rs`). With one algorithm the other factors
   stay at their genesis values, so the product reduces to Monero-merge-mined difficulty.
   ⬜ Confirm the genesis values are non-zero, and simplify it to one factor.
2. **`pow_backoff_cap`** (TIP-RFC-MT-0004) exponentially penalises *consecutive blocks from
   the same algorithm*. With one algorithm every block is "the same algorithm". **It must be set
   to 1 (disabled)**, or the chain penalises itself.
3. Delete the SHA3, RandomXT and Cuckaroo miner and validation paths (cleanup, not
   correctness).

`[ESTIMATE]` **S-2 total: ~1–2 weeks** including tests.

## S-3 · The transaction model: replace, and the boundary is clean

`[MEASURED]` Mimblewimble types (`TransactionOutput`, `TransactionKernel`, `Commitment`,
`RangeProof`, `TariScript`, `Covenant`) appear in **26 of `base_layer/core`'s 197 source files**
and **almost none of `minotari_node`**. **`comms` and `p2p` (~53,000 lines) contain none.**

| Area (non-blank, non-comment lines) | Lines | Fate |
|---|---|---|
| `comms` + `base_layer/p2p` | 52,900 | ✅ **keep untouched**: networking, DHT, peer management |
| `chain_storage`: headers, accumulated difficulty, orphans, reorgs, bad blocks, Monero seed tables | part of 15,350 | ✅ keep |
| `chain_storage`: UTXO, input and kernel tables and indexes, SMT/JMT | part of 15,350 | 🔁 replace with **note tree (Poseidon2, depth 32) + root window, nullifier set, 34,100 city counters** (the roster of 2026-09-18; 28,536 under D-806; 28,414 since D-808, Story 1.24) |
| `transaction_components` (Mimblewimble types, scripts, covenants) | 27,815 | 🔁 replace with **AGC transaction = Noir proof + public inputs + note ciphertexts** (much smaller) |
| `validation` | 4,074 | 🔁 rewrite: proof verification, `k`-table check, nullifiers, per-byte fee, city bound |
| `mempool` | 5,203 | 🔧 adapt: fee-per-byte ordering, nullifier conflicts |
| block header: `input_mr`, `output_mr`, `block_output_mr`, `kernel_mr`, both offsets, `validator_node_mr` | — | 🔁 replace with AGC roots. ✅ **`pow` and `nonce` (the merge-mining proof) stay** |
| block reward / emission: consensus manager, genesis block, block-body validation | — | 🔧 **re-parameterise to AGC's Monero schedule** (D-10 restored the block reward; was "fees-only" under K-4) |
| validator-node and template tables (Tari's own second layer) | — | 🗑 delete |
| `base_layer/wallet` | 28,726 | 🗑 replace with AGC's wallet (P3) |

**The consensus arithmetic is not re-implemented:** the node calls `reference/phase1-math`
(`design.md` §3.4).

### In-process proof verification works, and it is fast

`[MEASURED]` **`barretenberg-rs 5.0.0-nightly.20260522`** (Aztec's Rust bindings, **the exact
version** that produced our proofs) verifies the test chain's payment proof in-process
(Poseidon2 transcript). **A tampered public input is rejected.** Clean machine, persistent
verifier:

| Verifiers | Proofs/s |
|---|---|
| 1 process × 1 thread | **171** (5.9 ms each) |
| 1 process × 2–8 threads | 162–171 (threads don't help) |
| 2 processes × 1 thread | 280 |
| **4 processes × 1 thread** | **453** |
| 8 processes × 1 thread | 485 |

📐 **A billion wallets need 381/s. This laptop verifies 453–485/s**, and a node dedicates
**~2.2 cores** to it at 1B. ⚠️ **This corrects two earlier figures:**
- `testnet/README.md`'s *"235 tx/s"* was spawning one `bb` process per proof.
- A mid-spike *"~21 ms per core"* was measured while this build saturated the CPU.

Also found:
- ✅ **The same library exposes Poseidon2**, so the node builds the note tree natively (no
  helper circuits).
- ✅ **Prebuilt static libraries for iOS and Android**: a direct lead for **Q-C6**, proving on
  phones.
- ⬜ The faster FFI backend needs `libc++`, which isn't installed here, so it's **not measured**.

`[ESTIMATE]` **S-3 total: ~3–5 months** for one experienced Rust engineer to reach a
single-node chain that validates AGC transactions (P2's exit gate). Wide range; it depends on
how much of `chain_storage` is entangled with Mimblewimble's pruning horizon (40 references).

> ⛔ **MEASURED 2026-10-10 (D-89 §8). The "(40 references)" above is this estimate's own stated
> basis, and it counts only part of the surface.** `pruning_horizon` in `node/`:
>
> | | mentions | files |
> |---|---|---|
> | **production code** | **55** | 8 |
> | **test files** | **71** | 6 |
> | comments | 5 | — |
> | **total** | **126** | **14** |
>
> ⭐ **Against production, 40 → 55 is 1.4×**, and 40 was most probably a production count when this
> was written — so **the estimate's basis is roughly right about the code it meant.**
> ⚠️ **An earlier claim of "3.15×" was Amelia's, and it is WITHDRAWN: it compared the 126 total
> against a 40 subset** (D-89 §8).
> ⛔ **What the figure genuinely omits is the TEST surface: 71 mentions across 6 files, none of them
> counted.** `tests/tests/horizon_sync.rs` alone has **41 — more than any production file.** A
> retyping does not merely change 55 call sites; **it breaks 71 test sites**, and that work was never
> in the range.
> ⭐ **The ~3–5 months stands AS AN `[ESTIMATE]`** — it was always a range — and Stories 2.6e and
> 2.6f keep 13 points each (D-87 §2: *"overrunning this is expected, not a failure"*).

## S-4 · Merge-mining runs end to end, and AGC can ride alongside Tari

`[MEASURED]` A local run on this machine:
- `monerod v0.18.5.1` (sha256 checked against getmonero.org) on a regtest chain at fixed
  difficulty 1;
- `minotari_node` on `localnet`;
- `minotari_merge_mining_proxy` between them;
- a dummy miner that fetches a template from the proxy and submits it.

**Three blocks mined.** Each submission extended **both chains**: Monero height 1 → 4, and
Tari's node logged *"Best chain is now at height: 1, 2, 3"*. Each response carried Tari's
aux-chain block hash.

📐 `[READ]` **Tari implements P2Pool's merge-mining tag format with multiple aux chains**
(`base_layer/core/src/proof_of_work/monero_rx/merkle_tree_parameters.rs`: chain count, aux
nonce and a per-chain Merkle proof). **AGC can be one more aux chain in the same Monero
coinbase**, beside Tari. That is the strongest answer yet to **M-2**: pools already
merge-mining Tari could add AGC at almost no extra cost.

Setup lessons, recorded so nobody loses the hour again:
- the proxy wants `http://host:port` for the base node, not a multiaddr;
- `monerod` takes port 18082 for ZMQ;
- coinbase can't pay a Monero *subaddress*;
- the proxy checks the Tari address's network.

## Risks

1. **Tari moves fast** (`5.7.0-pre`, commits daily). **Fork at a tagged release and rebase
   deliberately**, never continuously.
2. **`chain_storage` is the entangled part.** Mimblewimble's pruning horizon and kernel MMR
   reach into sync and reorg. Most of the uncertainty in the S-3 estimate is here.
3. **Tor is the default transport** (with `libtor`). Right for privacy, but it is Tari's
   choice, not yet AGC's: a P4 decision.
4. **Two ecosystems to track:** Tari (node) and Aztec's Barretenberg (proofs), both
   pre-release. H-4 applies to both: pin exact versions.
5. **AGC's merge-mining security depends on Monero pools adding AGC** (M-1, M-2). Riding beside
   Tari helps; it does not guarantee it.

## Go / no-go

✅ **GO: fork Tari's base layer.** Writing our own node would mean rebuilding ~53,000 lines of
networking, the chain storage mechanics, and a working Monero merge-mining implementation, all
of which Tari already has and this spike ran.

**What the fork costs** `[ESTIMATE]`: ~1–2 weeks for merge-mining only (S-2), plus ~3–5 months
for the transaction model, storage and the re-parameterised coinbase (S-3), to reach P2's single-node gate.

⬜ **Before P2 starts:** pick the Tari release tag to fork from; confirm the genesis
accumulated-difficulty values (S-2 §1); and try the FFI verification backend on a machine with
`libc++`.
