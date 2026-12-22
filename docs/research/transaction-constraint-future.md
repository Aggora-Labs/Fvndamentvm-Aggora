# Transaction constraints for the future: what limits AGC as it grows, and how far each limit can be moved

**A dated research record, 2026-10-25, extended 2026-10-26 (§5A). NOT a decision.** It records two investigations the founder asked for on 2026-10-25, the room's
reading of them, and the one decision they put to the founder; §5A (2026-10-26) adds a third: what a hobbyist's node must store, download and verify at 50 million wallets paying 30 times a month, written by the author alone and **not yet reviewed by the room**. Where this file and `docs/design.md` disagree, `design.md` is the
authority until a decision amends it. Constants are defined only in `docs/mechanisms.md` §2; this file quotes, never defines.
Nothing here is audited, and nothing clears **I-9**: every design below is `[CANDIDATE]` or `[RESEARCH]` at best.

**Who did what.**

| part | who | how |
|---|---|---|
| The note tree's capacity: circuit measurements at depths 32–64 | Jawad (Noir expert) | built and proved the payment circuit at every depth in a scratch copy, pinned toolchain |
| The note tree's capacity: node cost, capacity, security, genesis cost | Heiko (cryptographer) | read the node, the circuit and the wallet; timed the `bb` Poseidon2 pipe |
| The nullifier set: literature survey, 7 approaches, ranking | Ege (professor) | web research with sources (§5.8), and the repo |
| Attacks on both | Jean (adversary) | read-only, in two round-tables |
| §5A: the hobbyist node (code read, web survey, model) | Claude (author), with a read-only code-reading agent and a web-research agent | 2026-10-26; the code at `fffbc99`, 193 tool calls; **no room review yet** |
| Both round-tables (party mode) | Heiko, Jean, Ege; the founder present | 2026-10-25, while Story 6.4's run was live |

**Labels.** `[MEASURED]`: run, with machine and conditions stated. `[DERIVED]`: arithmetic on measured or cited inputs, shown.
`[ESTIMATE]`: a judgement nobody has measured. `[CITED]`: read at the source given in §8. `[READ]`: read in this repo's code,
with `file:line` at commit `1ac1286`. `[MINE]`: a derivation by the named person that nobody else has reviewed.

**The measurement programs and raw results are committed** in [`../bench/note_tree_depth/`](../../bench/note_tree_depth), so
every `[MEASURED]` figure in §2 can be re-run (§7).

---

## 0. The answer on one screen

1. **AGC's limits, in the order they bind as usage grows** (§1): first the **note tree's lifetime capacity** (2³² leaves, about
   2.15 billion payments, ever), then **the node's serial tree hashing**, then **bandwidth** (the 2²⁹ B block ceiling), and only
   after decades **the nullifier set**. Disk is never first.
2. **The note tree (DW-37) is the one limit that must be decided before genesis.** Jawad measured that a deeper tree is almost
   free: **each extra level costs about 78 gates and zero bytes on the wire, up to depth 51.** The circuit stays at 2¹³, the
   proof at 6,528 B and the payment at 6,920 B. Proving time barely moves; verify time is flat at about 4.1 ms (§2.3).
3. **The room's unanimous recommendation (Heiko, Jean, Ege), confirmed by the measurement: strategy D, depth 40 at genesis, with
   the DW-37 rollover documented but never built unless needed** (§2.8). Depth 40 lasts 45 years at a billion wallets paying once a
   month, and 27 years with every block full at the byte ceiling. It keeps 877 gates of headroom for later circuit changes. About
   3 points; P5 (T1). ✅ **The founder accepted it on 2026-10-25 (D-227, Q-C41 closed); Story 13.11 builds it, before Story 13.2.**
4. **Found on the way, needed at any depth:** the node hashes the tree one level at a time for every leaf, on one serial hasher.
   **At the billion-wallet design point it cannot keep up even at depth 32** (119–267 s of hashing per 120 s block). Recomputing
   the tree once per block fixes it locally: P3, about 1.5 points (§3).
5. **Found on the way, a trap:** the leaf index is `u32` in the circuit, the harness and the wallet. Deepening the tree without
   widening it would make every note past leaf 2³² **silently unspendable** (§2.6).
6. **The nullifier set needs no genesis decision** (§4). It grows 32 B a payment for ever (about 384 GB a year at a billion wallets
   paying once a month, about $81 of disk), needs no RAM, and is paid for by fees, so I-10 holds. It binds only a lean validator,
   after decades. The best long-term answers are research tracks: Zcash's Tachyon (evolving nullifiers) and cumulative snapshots.
   Every option that would shrink the existing set confiscates and is rejected.
7. **For a hobbyist the nullifier set is the smallest of four walls** (§5A, 2026-10-26). At 50M wallets × 30 payments a month (1.5B a month, 90% of
   the block ceiling) the nullifier row is 4.6% of the 874 B a pruned node keeps; the **lean node** (D-31, decided, **not built**) cuts storage
   from 15.7 to **0.6–0.7 TB a year** and a frontier replaces the tree cells (§5A.6). **Download is the wall:** 10.4 TB a month if each
   payment arrives once, and the relay code pushes every payment to every peer, so by reading it **6–11 copies, 62–114 TB a month**
   (`[DERIVED]`, unmeasured). Only one-proof-per-block aggregation (a recorded kill, D-22 §5, with new evidence) cuts download to ~0.6 TB.
8. **Found on the way (§5A.3):** blocks above **6 MiB cannot be pushed or synced** (DW-553), about 20 million wallets paying once a month;
   the compact block relay is built and wired to nothing (D-201); `design.md` §9's 21 Mbit/s counts each payment once.
   Announce-then-fetch (R-S1) and wiring compact relay (R-S2) are local, non-consensus, and the cheapest large cuts.
9. **The open question for the founder is the design target** (§5A.10): hobbyist nodes at the 4–10 payments a month of D-36 (about 100M–300M
   wallets), or a data-centre chain at 30 a month.

---

## 1. The constraints, in the order they bind

Figures at the design's own sizing: a billion wallets paying once a month is 386 payments a second (`design.md` §9).

| # | constraint | what it is | when it binds | can it move later? | where |
|---|---|---|---|---|---|
| 1 | **note-tree capacity** | 2^d leaves, ever; 2 per payment; never freed | depth 32: **64 days** at 386/s; 7.2 months at 10M wallets × 30/month; 1.3 months with every block full | only by a hard fork (rollover) or before genesis (depth) | §2 |
| 2 | **serial tree hashing** | d Poseidon2 calls per leaf, one level at a time, one `bb` child | 119–267 s of hashing per 120 s block at 386/s, **even at depth 32** | yes, locally (not consensus) | §3 |
| 3 | **bandwidth** | 6,920 B a payment; 2²⁹ B block ceiling | 21 Mbit/s at 386/s; the ceiling caps the chain at ~1.68 B payments a month (D-36) | only by a smaller proof (Q-C39, D-222) | `design.md` §9 |
| 4 | **storage** | ~10 KB a payment kept today; ~0.45–0.85 KB pruned (Story 6.4) | ordinary hardware to ~100M wallets once pruned | yes, locally (Story 6.4) | D-224 |
| 5 | **the nullifier set** | 32 B a payment, for ever | a lean validator's growth after decades | partly, by research designs; never shrinks without confiscation | §4 |
| 6 | **relay repeats bytes** | the code pushes each payment in full to every peer and sends blocks whole; compact relay is built and unwired; a block above 6 MiB cannot move | a block above ~909 payments (~20M wallets × 1 a month); download 6–11× the §9 figure at any load `[DERIVED]` | yes, locally (announce-then-fetch, wire compact relay) | §5A.3 |
| 7 | **joining late** | a new node replays history; peers refuse block sync below their floor | at 50M × 30: 125 TB and 107 days on 8 cores per year of chain | by a snapshot (proof of history), a research track | §5A.5 |

---

## 2. The note tree's capacity (DW-37)

### 2.1 What it is, and what it is not

Every note ever created is a leaf of one append-only Poseidon2 Merkle tree of depth 32 (`circuits/payment/src/params.nr`
`TREE_DEPTH`; `node/base_layer/core/src/chain_storage/notes.rs:31`). A payment spends one note and creates two (the recipient's and
the change), so it appends **two leaves, and no leaf is ever removed** (DW-37). 2³² leaves is **about 2.15 billion payments over
the chain's whole life.** When the tree is full the node refuses to append (`notes.rs:358-363`, loudly), and **no payment can be
made.**

⚠️ This is **not** the per-block limit. Monero's dynamic block size, which grows with recent usage, governs how many payments fit
in one block; AGC already has that (a block width that follows the median of recent blocks under the 2²⁹ B ceiling, D-25). The
tree is a lifetime register with a fixed number of slots.

### 2.2 How long each depth lasts `[DERIVED]`

Lifetime payments = 2^(d−1). "Byte ceiling" is every block full at 2²⁹ B: about 1.68 B payments a month (D-36), the most the chain
can ever carry (Heiko).

| depth | payments, lifetime | 5M × 10/month | 10M × 30/month | 100M × 4/month | 1B × 1/month (386/s) | byte ceiling |
|---|---|---|---|---|---|---|
| **32 (today)** | 2.15e9 | 3.6 yr | **7.2 months** | 5.4 months | **64 days** | 1.3 months |
| 33 | 4.29e9 | 7.2 yr | 1.2 yr | 10.7 months | 4.3 months | 2.6 months |
| 36 | 3.44e10 | 57 yr | 9.5 yr | 7.2 yr | 2.8–2.9 yr | 1.7 yr |
| **40** | 5.50e11 | 916 yr | 153 yr | 115 yr | **45–46 yr** | **27 yr** |
| 44 | 8.80e12 | | | | 722 yr | |
| 48 | 1.41e14 | 2.3e5 yr | 3.9e4 yr | 2.9e4 yr | 1.2e4 yr | 7.0e3 yr |
| 51 | 1.13e15 | | | | 92,000 yr | |
| 63 (node maximum) | 4.6e18 | | | | 3.8e8 yr | |

At D-36's upper design band (420M people paying 10 times a month, 5.04e10 a year), depth 40 lasts 10.9 years and depth 48 lasts
2,790 years (Jawad). Leaves that are not payment outputs are a few a block and are ignored.

**The founder's own sizing (2026-10-25):** "for the first 2 years, with up to 5M wallets we are safe": true at depth 32 (5M wallets at 10
a month uses 56% of the tree in 2 years). At 10M wallets × 30 a month, depth 32 stops payments after about 7 months.

**Where capacity stops being the binding resource (Heiko).** At the byte ceiling the tree outlasts one 25-year Foundation term
(D-208, 300 epochs) when d ≥ ⌈log₂(2 × 1.68e9 × 300)⌉ = **40**; a century at 42; a millennium at 46. Beyond about 40–42 the
**nullifier set** (18–35 TB by the time a depth-40 tree fills) and **bandwidth** bind first, so extra depth buys capacity nothing
else can use.

### 2.3 What a deeper tree costs in the circuit `[MEASURED]` (Jawad)

**Conditions.** Intel i5-1135G7 (4 cores, 8 threads), 15 GB RAM, Linux 7.0.0-38. Pinned toolchain: nargo 1.0.0-beta.22 and bb
5.0.0-nightly.20260522 (binary sha256s match `toolchain/pins.env`), barretenberg-rs =5.0.0-nightly.20260522, configuration D-22
(`-t evm`: UltraHonk, ZK, KZG/BN254, Keccak transcript). The baseline reproduced exactly: 6,682 gates, 2¹³, and a verification
key whose sha256 equals the committed `circuits/payment/vk/agc_payment.vk.sha256`. For every depth above 32 the private witness
`index` was widened from `u32` to `u64` (§2.6). **The machine was loaded** (Story 6.4's run was live; load average 4.7–4.8 during
the pass below): trust the differences between rows, not the absolute times.

| depth | index | gates | 2ⁿ | raw proof | wire proof | payment on the wire | prove, 1 thread, wall/CPU | prove, 8 threads, wall/CPU | peak MB 1t/8t | verify | Merkle path (wallet) | gate headroom left |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 32 | u32 (repo) | **6,682** | 2¹³ | 7,616 B | 6,528 B | **6,920 B** | 0.66 / 0.65 s | 0.40 / 1.66 s | 27 / 35 | 4.14 ms | 1,024 B | ~1,505 |
| 32 | u64 | 6,683 | 2¹³ | 7,616 | 6,528 | 6,920 | 0.66 / 0.66 | 0.37 / 1.65 | 27 / 35 | n/m | 1,024 | ~1,504 |
| 33 | u64 | 6,761 | 2¹³ | 7,616 | 6,528 | 6,920 | 0.65 / 0.64 | 0.38 / 1.64 | 27 / 35 | n/m | 1,056 | ~1,426 |
| 36 | u64 | 6,996 | 2¹³ | 7,616 | 6,528 | 6,920 | 0.66 / 0.65 | 0.39 / 1.71 | 27 / 35 | 4.21 | 1,152 | ~1,191 |
| **40** | u64 | **7,310** | **2¹³** | 7,616 | 6,528 | **6,920** | **0.69 / 0.69** | 0.42 / 1.82 | 28 / 37 | **4.12** | 1,280 | **~877** |
| 48 | u64 | 7,936 | 2¹³ | 7,616 | 6,528 | 6,920 | 0.76 / 0.75 | 0.40 / 1.78 | 29 / 37 | 4.05 | 1,536 | ~251 |
| 51 | u64 | 8,171 | 2¹³ | 7,616 | 6,528 | 6,920 | 0.75 / 0.74 | 0.41 / 1.82 | 28 / 38 | 4.02 | 1,632 | ~16–21 |
| **52** | u64 | 8,250 | **2¹⁴** | 8,000 | 6,880 | **7,272** | 0.80 / 0.80 | 0.43 / 1.87 | 29 / 38 | 4.19 | 1,664 | — |
| 56 | u64 | 8,563 | 2¹⁴ | 8,000 | 6,880 | 7,272 | 0.78 / 0.77 | 0.44 / 1.97 | 30 / 38 | n/m | 1,792 | — |
| 64 | u64 | 9,190 | 2¹⁴ | 8,000 | 6,880 | 7,272 | 0.86 / 0.85 | 0.48 / 2.10 | 30 / 39 | 4.13 | 2,048 | — |

- **Gates, 2ⁿ, proof bytes, verification-key size and hash are exact.** Prove times are the median of 7 runs interleaved across
  depths. Verify is the median of 7 rounds of 40 verifies through the node's own API (barretenberg-rs `PipeBackend`, one thread,
  `circuit_verify`). "n/m": not in the interleaved verify pass. Payment bytes and path bytes are `[DERIVED]`.
- **Every depth swept** (gates): 32→6,683, 33→6,761, 34→6,840, 35→6,918, 36→6,996, 37→7,075, 38→7,153, 40→7,310, 44→7,623,
  48→7,936, 49→8,015, 50→8,093, 51→8,171 (all 2¹³); 52→8,250, 53→8,328, 54→8,406, 55→8,485, 56→8,563, 64→9,190 (2¹⁴). With a
  `u64` index the circuit grows by **78.3 gates a level**: one Poseidon2 node hash plus the select.
- **The 2¹³ → 2¹⁴ step is at depth 52.** `bb prove -v` reported 8,176 rows at depth 51 and 8,255 at depth 52 (gates + 5), so the
  2¹³ ceiling is about **8,187 gates** `[DERIVED]`.
- **What the step costs:** +352 B a payment on the wire (+384 B raw, +5.1%), still inside D-18's 8,000 B budget; **+0.06 s of
  one-thread proving, not 2×**; verify unchanged; +1 MB peak memory. ⚠️ **"Crossing to 2¹⁴ doubles proving time" is false on this
  pin:** the prover sizes its setup to the real trace length, not to 2ⁿ, and sumcheck adds one round, so cost follows the gate
  count. Do not carry the 2× expectation into the design.
- **Every depth is a new verification key** (always 1,888 B, a new sha256), even depth 32 with a `u64` index. Before Story 1.12's
  freeze that is one edit; after an audit starts it is a re-audit (H-4, D-82 §5).
- **Headroom is the real cost of depth.** Every later circuit change (a chain prefix, a wider field, anything) spends the same
  ~1,505 gates of headroom that depth 32 leaves. Depth 40 leaves 877; depth 48 leaves 251; **depth 51 leaves almost none and is a
  trap** (Jawad).

**Proof-size formulas, checked against every proof** (from `archive/experiments/noir-proof-size/vbench/src/codec.rs:89-110`; the codec round trip
was byte-identical and the decoded proof verified at every depth):

- raw proof = 32·(82 + 12·log n) = **2,624 + 384·log n** B (7,616 at 2¹³; 8,000 at 2¹⁴);
- wire proof (D-33) = 32·(61 + 11·log n) = **1,952 + 352·log n** B (6,528 at 2¹³; 6,880 at 2¹⁴);
- raw − wire = 32·(21 + log n). ⚠️ **"raw minus 1,088" holds only at 2¹³**; at 2¹⁴ it is 1,120;
- payment = 392 + wire proof (6,920 at 2¹³; 7,272 at 2¹⁴).

**The phone (D-18 item 11: ≤ 10 s and ≤ 2 GB on a 3–4 year old mid-range phone)** `[ESTIMATE]`; **no phone has been measured
(Q-C6 is open).** Jawad scales the laptop's one-thread prove by 3–5× for a native arm64 prover (1.6–2× single-thread speed,
1.5–2× for field arithmetic without x86-64 ADX/BMI2 assembly, 1.3× thermals) and a further 2–3× for a single-threaded WASM
prover in a webview:

| depth | native arm64 | WASM |
|---|---|---|
| 32 | 2.0–3.3 s | 3.9–9.8 s |
| 48 | 2.3–3.8 s | 4.5–11 s |
| 64 | 2.6–4.3 s | 5.1–13 s |

**The platform decides the phone budget, not the depth.** Native proving fits at every depth. Under WASM the worst corner is
already tight at depth 32 and misses at 48. Memory is 27–39 MB measured, about 100 MB on a phone `[ESTIMATE]`, against 2 GB.

### 2.4 What a deeper tree costs in the node (Heiko)

**One append** `[READ]` (`notes.rs:351-385`): the leaf is written, then for each of d levels a sibling is read, one
`hasher.node` call is made and `set_cell` is called; `set_cell` (`notes.rs:275-284`) reads the old value, pushes a `CellUndo` and
writes the new one. Per leaf: **d Poseidon2 calls, d sibling reads, d+1 old-value reads, d+1 writes and d+1 undo records.** A
payment is two leaves, one call each, no batching (`agc_state/mod.rs:3003-3008`).

**Stored cells do not grow with depth** `[DERIVED]`. Leaves are appended at sequential indices (`notes.rs:364`) and an absent cell
reads as that level's zero hash (`notes.rs:268-273`), so empty subtrees are never stored. A left-packed tree of N leaves stores
about 2N + (d − log₂N) cells: **depth adds fewer than 64 cells to the whole tree (about 3 KB), not per leaf.** Steady state is
about 4 cells a payment (~176 B plus LMDB overhead) at every depth.

**The undo journal grows with depth** `[READ + DERIVED]`. `CellUndo { level: u32, index: u64, old: Option<Field> }`
(`notes.rs:112-116`) is 45 B with an old value and 13 B without; on average d − 1 entries per leaf carry one, so per leaf ≈
**45(d−1) + 26 B**. That is 2,842 B a payment at depth 32, which matches D-224's measured-from-code ~2.9 KB. Nothing deletes it
today; Story 6.4's opt-in pruned mode evicts it below `rewind_floor()`.

**Hash cost** `[MEASURED, loaded]`: a Python client speaking the node's `bb msgpack run` protocol to the pinned `bb`
(`HARDWARE_CONCURRENCY=1`; known answer `H(TAG_NODE, 6, 7)` matched `poseidon2.rs:127-130`) measured 44–111 µs a hash at load
4.0–4.6; Jawad measured 40 µs through the harness pipe at load 7. **This file uses 40 µs (quiet) to 90 µs (loaded). Re-measure on
a quiet machine before quoting.** Almost all of it is the pipe round trip; the permutation itself is a few µs `[ESTIMATE]`.

| depth | hashes a payment | tree hashing a payment | undo journal a payment | wallet path | hasher load at 100M × 4/month (152/s) | at 1B × 1/month (380/s) |
|---|---|---|---|---|---|---|
| 32 | 64 | 2.6–5.8 ms | 2,842 B | 1,024 B | 0.39–0.88 | **0.97–2.19** |
| 33 | 66 | 2.6–5.9 ms | 2,932 B | 1,056 B | 0.40–0.91 | 1.00–2.26 |
| 36 | 72 | 2.9–6.5 ms | 3,202 B | 1,152 B | 0.44–0.99 | 1.10–2.46 |
| **40** | **80** | **3.2–7.2 ms** | **3,562 B** | 1,280 B | 0.49–1.10 | 1.22–2.74 |
| 48 | 96 | 3.8–8.6 ms | 4,282 B | 1,536 B | 0.58–1.31 | 1.46–3.29 |
| 64 | 128 | 5.1–11.5 ms | 5,722 B | 2,048 B | 0.78–1.75 | 1.95–4.38 |

"Hasher load" is the fraction of the node's **one** serial hasher the tree uses; above 1.0 the node cannot keep up (§3). Depth 40
adds 16 hashes a payment (+25%) to an unbatched append and almost nothing to a batched one (§3). The zero table (d+1 fields, d
hashes at start-up) and the 100-root window (`roots.rs:27`) do not depend on depth in any way that matters.

**Limits in the node's code** `[READ]`: `notes.rs:203` refuses depth ≥ 64 (`capacity() = 1u64 << depth`), so **the node's ceiling
is 63** without a type change. `cell_key` (`notes.rs:93-98`, 4-byte level and 8-byte index) is fine to 63. The leaf index is `u64`
in the node, the wallet store and scanner (`wallet/src/store.rs:96`, `scan.rs:100`) and the proto (`base_node.proto:636`).

### 2.5 Security and privacy of a deeper tree (Heiko)

Nothing changes with depth in a way that matters. All of it rests on Poseidon2 (BN254, t = 4, rate 3, capacity 1) at its claimed
~128-bit level, unchanged; I-9 still binds.

- **Membership:** a forged path needs a collision in `H(TAG_NODE, ·, ·)` at some level: about 2¹²⁷ at every depth (a union bound
  over d levels costs at most 6 bits). A multi-target second preimage against ~2N stored nodes is 2²⁵⁴/2N, still 2¹⁸⁹ at N = 2⁶⁴.
  `tree.nr` takes exactly `TREE_DEPTH` bits, so a proof cannot choose its own depth. Leaves (`TAG_NOTE`, arity 5) stay separated
  from nodes (`TAG_NODE`, arity 3).
- **Nullifier:** `H(TAG_NULLIFIER, sk, c)`, position-free (pinned by `the_nullifier_does_not_depend_on_the_leaf_index`). An
  accidental collision among 2^(d−1) honest nullifiers: ≈ 2^(2d−257), 2⁻¹²⁹ at d = 64; griefing at worst, never theft.
- **Commitment:** an accidental collision ≈ 2^(2d−255), 2⁻¹²⁷ at d = 64.
- **Empty leaf** = 0 (`notes.rs:218`): spending an empty slot needs a Poseidon2 preimage of 0 at every depth.
- **Privacy: none lost.** One tree, one anonymity set (every note), the index and path stay private witnesses, and every spend's
  path has the same length. (A wallet that fetches its path from a node leaks its index to that node at every depth, as today.)

### 2.6 The trap: the `u32` leaf index (Heiko; Jean's condition)

The leaf index is `u32` in three places `[READ]`: the circuit witness (`circuits/payment/src/main.nr` `Witness.index: u32`;
`tree.nr` `merkle_root(leaf, index: u32, ...)`), the harness (`harness/src/spend.rs:55, :85`) and the wallet's
`Membership.index: u32` (`wallet/src/send.rs:133`). **Raise `TREE_DEPTH` and leave the index at `u32`, and everything compiles and
every proof stays sound, but no note at leaf ≥ 2³² can ever be spent, while the node keeps appending them.** Funds become
unspendable in silence: confiscation in effect. Jean: "a silent confiscation that starts the day the tree passes 2³² leaves."

**Required of any depth above 32:** widen the index to `u64` in all three places, and a failing-first test that **spends a note at
index 2³², at 2³²+1 and at 2^d − 1 through the circuit, the harness and the wallet.** Jawad's measurement already proved a note at
index 2^(d−1) + 12,345 (top bit set) at every depth, and a wrong root gives `Ok(false)` at every depth. Heiko's Story 2.4
under-constraint read covered the `u32` range check, so the widened decomposition needs a re-read by Heiko and Jawad.

### 2.7 The rollover (DW-37 as proposed), and its privacy: corrected

**The proposal.** When tree A is full, open tree B. New outputs go into B. A's final root stays an accepted root for ever, so a note
in A stays spendable: its proof shows membership against A's root, and its outputs go into B. The circuit proves membership against
a public root and does not care which tree the root belongs to, so DW-37's own text says **no circuit change**. **One nullifier set
across all trees** (I-11), because a nullifier carries no tree position: a note cannot be spent once in each tree. It is a hard
fork, about 3 points (Ege), built before the tree fills.

**Privacy, corrected.** On 2026-10-25 the orchestrator told the founder the rollover costs privacy because a spend reveals which tree its
note is in, and the founder rejected it on that basis. **That was overstated, and the rejection was not recorded.** The correction,
confirmed by Heiko, Jean and Ege:

- Every spend already publishes `(city, owed, age)` (K-2, accepted by the founder) *(Story 17.11, 2026-12-09: true when this was written; since Story 24.7a a spend publishes `(city, owed)` and no age, so the stamp below is NOT public now and a rollover design must be re-checked on that premise before it is built)*. `stamp = epoch − age` is therefore public, and so is
  the creation epoch. **Which tree a note is in is a function of its stamp, provided the switch is made at an epoch boundary.**
  The tree index is coarser than `age`.
- Each tree still hides a spend among about **4.3 billion notes** (spent or not, because the proof does not link a spend to its leaf; Story 17.11, 2026-12-09: what the spend publishes, its city, `owed` and epoch, can still narrow the candidates, `design.md` §7, "The privacy statement").
  Monero hides a spend among a ring of 16.
- The condition (Heiko): the rollover must be scheduled **before** the tree fills, at a boundary. A tree forced to switch mid-epoch
  because it is full splits that one epoch's notes in two, a small leak.

**What the rollover costs, then,** is not privacy but timing (Heiko, Jean): a hard fork with a deadline, at the moment the chain is
largest and hardest to coordinate. If the tree fills before every node has upgraded, the chain refuses every payment. And the
deadline is a weapon (Jean): at the byte ceiling a depth-32 tree fills in 1.3 months, about **1.7M AGC** of fees (Ege's 43,293
AGC/day spam cost, `design.md` §3.2), less than a year of the Foundation's mint; for that price someone forces the fork on a date he
picks, under full load. At depth 40 the same attack costs about **427M AGC over 27 years**: the tree is no longer a weapon.

### 2.8 The strategies, compared (the room)

| strategy | pros | cons | cost | rating |
|---|---|---|---|---|
| **A. Do nothing** (depth 32, accept the limit) | no work; no fork; nothing changes at genesis | payments stop after ~2.15 B lifetime: 64 days at 1B × 1/month, 7.2 months at 10M × 30/month; an attacker can fill it in 1.3 months for ~1.7M AGC | 0 | fails at scale |
| **B. Rollover later** (depth 32, a DW-37 hard fork when needed) | no circuit or key change; no genesis work; no privacy loss beyond K-2 if switched at an epoch boundary; capacity open-ended | a hard fork with a deadline, at peak size; the filling tree is a weapon to force it under load; wallets track which tree a note is in | ~3 points, at fork time | P4 |
| **C. Deeper tree at genesis (depth 40)** | one tree; no fork; no new leak; **zero bytes on the wire**; 45 years at 1B × 1/month, 27 years at the ceiling; the fork-forcing attack costs ~427M AGC | a new circuit, verification key, genesis note root, chain id G and every signed test vector; the wallet; the `u32` index must be widened; +16 hashes and +720 B of undo journal a payment (unbatched); spends ~628 of the 1,505 gates of headroom | ~3 points | P5, T1 |
| **D. Hybrid: depth 40 now, rollover documented, unbuilt** (**the room's choice**) | everything in C, plus a known escape hatch if 40 is ever outgrown; the rollover never needs building in any realistic scenario | the same as C; the rollover design stays untested | ~3 points now; 0 later | P5, T1 |
| **E. Much deeper (48–63)** | capacity effectively infinite | buys nothing: past ~40–42 the nullifier set and bandwidth bind first; depth 48 leaves 251 gates of headroom, 51 almost none; ≥ 52 adds 352 B to every payment for ever; ≥ 64 does not run on the node | ~3 points (≤ 51), ~4.5 (≥ 52) | rejected (Heiko, Jean, Ege) |

**Precedent** (Ege, `[CITED]` where marked in his survey; Namada from memory):

| project | depth | lesson |
|---|---|---|
| Zcash | 29 (Sprout), then 32 (Sapling, Orchard) | no tree ever filled; Zcash "rolled over" by starting a whole new pool each time |
| Namada | 32 | copied Sapling |
| Aztec | 39 in the draft spec, 42 now (notes and nullifiers) | revised upward before freezing |
| Penumbra | 48 | deep from the start |

The trend before a freeze is to revise upward. Ege's rule from over-provisioning frozen parameters (IPv4's 32 bits cost a migration
that has run for 25 years; headroom that crosses a size step is paid on every transaction for ever): **buy headroom up to the next
cost step, never across it.** AGC's step is 2¹³ → 2¹⁴ gates.

**Each member's position:**
- **Heiko:** D at depth 40. "The rollover is not 3 points later. Those 3 points are spent on a hard fork with a deadline, at the
  moment the chain is largest." Do not go deeper "to be safe": past ~42 the nullifier set runs out first.
- **Jean:** D at depth 40, "the cheapest depth that takes the weapon away", with two conditions: if 40 had crossed 2¹⁴, measure 38
  and 39 first (it did not); and a failing test for a note at index 2³²+1 across circuit, harness and wallet. "The hasher matters
  more than the depth: fix it before any load test."
- **Ege:** D at depth 40 if it fits 2¹³ (it does: 7,310 gates), the rollover kept as the escape hatch, the `u32` trap fixed in the
  same story.

### 2.9 The decision put to the founder (P5, T1): ✅ ACCEPTED 2026-10-25 by D-227 (Q-C41 closed; Story 13.11)

> **Accept strategy D at depth 40?** One note tree of depth 40 at genesis (no extra bytes on the wire; 45 years at a billion wallets
> paying once a month); the leaf index widened to `u64` with a test that spends a note past leaf 2³²; the DW-37 rollover documented
> as an unbuilt escape hatch. About 3 points, a genesis gate before Story 1.12, best decided before Story 13.2 runs so its canary
> fixture is not made twice.

**What would have to change** (Heiko, `[READ]`):
1. **Circuit:** `params.nr` `TREE_DEPTH`; `Witness.index` and `merkle_root` widened to `u64`; `tests.nr` (vectors, empty-root known
   answers, the spends at 2³², 2³²+1 and 2^d − 1); the README registry rows; `mutants.py`.
2. **Harness:** `spend.rs` and `tree.rs` index widened (the patch Jawad used is in `bench/note_tree_depth/`); `kat.rs`;
   `tests/registry.rs`.
3. **Verification key:** `vk/regenerate.sh` → a new `agc_payment.vk` and `.sha256`, and `GENESIS_VK_SHA256`
   (`validation/payment/mod.rs:138`) with `GENESIS_VK_LEN_BYTES`, in one commit (Story 2.6a's rule); every committed real proof
   regenerated.
4. **Node:** `notes.rs:31`; the known-answer tests; the genesis `note_root` pins (`agc_block/tests.rs:1292`); **the genesis
   `note_root` changes the genesis hash and so `agc_genesis_id` G** (`genesis_block.rs:259-263`), which D-212's chain prefix binds
   into every signed message, so **every signed-message test vector over G is re-pinned**. (`aux_chain_id`, the merge-mining slot,
   is the legacy genesis, DW-334, and does not move.)
5. **Wallet:** `send.rs:38` `TREE_DEPTH`, `Membership.index` to `u64` (`send.rs:133`), `tests/send.rs`, `public_notes.rs`,
   `award.rs`.
6. **Docs:** I-11's row in `design.md` §10 names "the depth-32 tree" as a note-layer constant: amend it, pre-genesis; `design.md`
   §3.1; the DW-37 closure; a decision entry.
7. **Freezes and stories:** Story 1.12 is not done, so no rework there. Story 13.2's canary is not built yet: decided first, no
   rework; decided after, the canary and its sha literal are regenerated (~0.25 points). Stories 13.8 and 13.9 do not depend on
   depth.

**Points** `[ESTIMATE]` (Heiko): circuit and tests 1.0; harness, key and fixtures 0.5; node, known answers and G 0.5; wallet 0.5;
docs and re-review 0.5: **3.0** (at 2¹³, which depth 40 is).

---

## 3. The node's serial tree hashing (Heiko's finding; independent of depth)

`agc_state` owns **one** `Poseidon2` hasher, a `bb` child over a pipe, and the tree is hashed **one level at a time for every
leaf** (§2.4). At the billion-wallet design point (D-36):

- a full 46,296-payment block takes **119–267 s of tree hashing against a 120 s block**, at depth 32 `[DERIVED]`;
- at 100M wallets × 4 a month, catching up one year of chain takes **142–320 days** of serial hashing at depth 32 (178–400 at
  depth 40). That is longer than verifying the same year's proofs (~328 core-days, which parallelise across cores; tree appends do
  not).

Jean: "at 119–267 s per 120 s block, filling blocks already stalls honest nodes. Fix it before any load test."

**The fix is local and not consensus: recompute dirty nodes once per block.** For L contiguous new leaves the internal nodes to
recompute number about L + d, so a payment costs about **2 hashes, plus d per block**, nearly independent of depth. A de-duplicated
journal costs about 2L + d entries, ~180 B a payment instead of ~2.8 KB. A full billion-wallet block then takes about 4–9 s, and a
year of catch-up at 100M × 4 about 4.5–10 days `[DERIVED]`. The root is a function of the leaves alone, so this is not a fork, but
two code paths now compute one root, so it needs a differential test against the sequential path and the harness's
`root_through`. Whether `bb msgpack run` accepts several commands per call (the request is already a `vec![command]`) is
**unverified**; if it does, one round trip is shared across a batch.

**Rating P3, about 1.5 points**, needed before any public network at scale, whatever the depth. (Not yet a story; recorded here for
the queue.)

---

## 4. The nullifier set (Ege's survey, with the room's corrections)

### 4.1 What AGC keeps today `[READ]`

`node/base_layer/core/src/chain_storage/nullifiers.rs`: one LMDB table maps `nullifier (32 B) → first spending height (u64, 8 B)`,
plus a per-height index used only for rollback (D-224 evicts it below the rewind floor in Story 6.4). `contains` takes no root, so a
nullifier is refused whatever root its proof used (Story 2.5's rule). A payment spends one note, so it adds one nullifier.

### 4.2 Sizing `[DERIVED]`

| scenario | payments a year | raw nullifiers a year | at 16 B (§4.4, option 4) | NVMe per year of growth ($105/TB, ×2 LMDB overhead) |
|---|---|---|---|---|
| 10M × 1/month | 1.2e8 | 3.8 GB | 1.9 GB | ~$1 |
| 100M × 1/month | 1.2e9 | 38 GB | 19 GB | ~$8 |
| 10M × 30/month | 3.6e9 | 115 GB | 58 GB | ~$24 |
| 1B × 1/month | 1.2e10 | **384 GB** | 192 GB | **~$81** |
| 300M × 4/month | 1.44e10 | 461 GB | 230 GB | ~$97 |
| **ceiling: every 2²⁹ B block full** (77,582 a block × 262,800 blocks) | 2.04e10 | **652 GB** | 326 GB | ~$137 |

- $105/TB: the cheapest tracked NVMe terabyte on 2026-08-20, after a price surge `[CITED]`. The ×2 LMDB overhead (50–70% page
  fill on random keys, the 8 B value, node headers) is `[ESTIMATE]`.
- Cumulative: at 1B × 1/month, ten years is 3.8 TB raw, ~6–8 TB on disk, ~$600–800 at today's prices.
- **RAM: none needed** `[ESTIMATE]`. At 1.2e11 entries the B+tree's branch pages (~117 GB) do not fit in RAM, so a lookup costs
  about 2 random NVMe reads; at 386 payments a second, verified 2–3 times (D-217), that is ~2,400 reads a second against a consumer
  drive's 100k+ IOPS. A Bloom or cuckoo filter in front would cost ~15 GB of RAM a year at 1B to save a read the drive does not
  miss. Writes: ~1.6 MB/s, ~50 TB a year of SSD wear, inside a consumer rating; an LSM store cuts write amplification.
- **Its share of node cost:** 4–7% of a pruned node's growth. **For a lean validator (D-31) it is essentially the whole of its
  growth**, which is where "it becomes a problem after a point" is true: for the lean validator, at large scale, over decades.
- **I-10 already holds:** only fee-paying payments add a nullifier, capped by the block ceiling at ≤ 652 GB a year, at a spam cost
  of 43,293 AGC a day (`design.md` §3.2).

### 4.3 Four facts that decide the survey (Ege `[MINE]`, checked by Heiko)

- **F1. The nullifier is public** (public input 7, `circuits/payment/README.md`), so proving it unspent needs no zero knowledge.
  Every committed-set design can attach a Merkle witness beside the transaction, checked by the node: **no circuit change, no new
  key, not T1.** A hard fork can add one later, building the structure from history.
- **F2. K-2 already makes a note's creation epoch public** (`stamp = epoch − age`), so splitting nullifiers by epoch costs AGC no
  new privacy. (In Zcash or Penumbra the same move would leak.)
- **F3. Bytes bind AGC, not disk.** Removing 32 B a payment of disk by adding a per-spend witness costs bandwidth on every payment by
  every node. **Corrected by Heiko:** the witness is 576–680 B, **+8% to +17% on a 6,920 B payment**, not "15–35× the disk saved";
  that still passes I-10, so the stateless option is rejected as a *mandatory* block format on **bandwidth policy**, not because the
  cryptography fails. A batched indexed Merkle tree costs about 1× a sparse tree's witness, not 2×.
- **F4. A frozen set's non-membership witness never goes stale.** The Christ–Bonneau lower bound (eprint 2022/1478) applies to a
  set that is still changing; freezing by epoch is how Miden's and Tachyon's designs escape it.

### 4.4 The approaches

| # | approach | saves | costs | privacy beyond K-2 | must be decided before genesis? | maturity | rating and verdict |
|---|---|---|---|---|---|---|---|
| 1 | **Accept linear growth, with three node-local changes**: (i) drop the 8 B height below the rewind floor (−20%); (ii) key the table by `stamp ‖ nullifier` for hot/cold locality; (iii) measure LMDB against a log-structured store | 20–50% | ≤ $81–137 of disk per year of growth at 1B or the ceiling | none | no | universal (Zcash, Monero key images, Penumbra, Iron Fish, Namada, Aleo) | **P3: adopt as the baseline** |
| 2 | **Committed nullifier tree + stateless validators** (Aztec's indexed Merkle tree; sparse Merkle trees; Utreexo-style bridges) | validator disk: 32 B a payment → 0 | 576–680 B a payment of witness (+8–17%); producers still hold everything | none if the producer supplies witnesses | no (F1) | production in rollups (Aztec) | P5 when adopted; **rejected as mandatory** (bandwidth policy); the header root alone goes to the proof-of-history track |
| 3 | **Sunset, expiry or forced refresh** | bounds the set at rate × T, after T years | **confiscates**: an expired note still holds 94.2% after 1 year, 74.0% after 5, **54.8% after 10**, 22.2% after 25, 4.9% after 50 (0.995^n); forced refresh re-raises D-7; contradicts D-221 §4 ("a pool is never closed") | none | no | Zcash ZIP 211 (stopped new Sprout value); ZIP 2003 would close Sprout, contested | **P5 (T3, T7): rejected.** Honesty rule (Ege): an expiry may bind only notes created after it is announced |
| 4 | **128-bit stored-prefix rule** (store 16 B, refuse a match) | halves the set | none measurable: honest false refusal N/2¹²⁸ ≈ 3·10⁻²⁷ a spend, ≈ 1.5·10⁻¹⁵ over all time; targeted front-running 2¹²⁸; grinding 2⁶⁴ only blocks the attacker's own note | none | no; **must be consensus-wide** (a node truncating alone splits on a ground collision) | Ege's derivation, **checked by Heiko**: store the **LOW** 128 bits (a BN254 element's top bits are biased) | P4 as a later soft fork; P5 if frozen at genesis; not needed now |
| 5 | **Cryptographic accumulators** (RSA, class groups, bilinear; Utreexo) | validator state → constant | trusted setup (RSA, bilinear) or slow class groups; a witness-update tax on every holder (Christ–Bonneau); new cryptography under I-9 | **an unspent-set accumulator breaks privacy**: deleting a leaf reveals which note was spent; mutator sets (Neptune) avoid it at a cost | yes (a new proof system) | mutator sets in production; the rest research | **P5 (T1, I-9): rejected** |
| 6 | **Evolving nullifiers / Zcash Tachyon** (Bowe–Miers, eprint 2025/2031): `nf_e = PRF(k, ρ‖e)`; validators keep only the recent epoch; an *untrusted* syncing service extends each note's unspent proof by recursion | validator nullifier state → the recent epoch; **nothing confiscated** | recursion in every spend; sync services and a data-availability layer; **amends I-11** (a new nullifier function); I-9 | the epoch reveal, which K-2 already pays | no: arrives as a new pool by fork (D-222's list hook); genesis notes join by freezing the v1 set's root at the fork | a preprint; Zcash engineering in progress | **P5: research track R-N1.** Jean: a service cannot steal, but every service can refuse; a liveness risk while a wallet cannot sync itself (D-22 item 5) |
| 7 | **Frozen snapshots of the set** (Ege's variant of Miden 2022; **revised after Jean's attack**) | validators keep the set since the last snapshot plus the snapshot roots | an old-note spend carries one witness of ~1.2 KB, **flat at any age**; producers keep everything | none (F2) | no | Ege's design, after the round-table | **P5 when adopted: research track R-N2; never mandatory** |
| 8 | **Sharding the set across nodes** | 1/n per node | either trust in shard holders (a quorum signature, UTT) or per-shard witnesses (option 2's bandwidth) | none | no | research | P5 (T3): rejected for validators |
| — | **Fewer on-chain payments: channels, L2 (Q-C31)** | nullifiers scale with on-chain spends; every option above only changes the constant | | | | | already a research track |

**Jean's attack on Ege's first version of option 7, and the fix (round-table, 2026-10-25).** Ege first proposed freezing the set
**per epoch**, with an old-note spend proving absence from each frozen epoch since its note's creation: ~1 KB × ⌈age/E⌉ of
witnesses. Jean: a 10-year note at E = 1 month carries ~120 KB, roughly 18× a normal fee, **rising with age: the dormancy
surcharge D-7 removed, rebuilt out of proof bytes.** Refreshing becomes cheaper after about six epochs, so every rational holder
refreshes every six epochs, which is the upkeep `a_refresh_never_saves_more_than_the_fee_floor`
(`reference/phase1-math/tests/spec_claims.rs:193`) exists to forbid. **HIGH, a purpose kill; conceded by Ege.** Fixed by
**cumulative** snapshots: freeze a root of the *whole* set every E, so an old note carries one flat ~1.2 KB witness at any age; a
refresh then saves nothing, because a refresh is itself a spend that pays the same witness (Ege's argument; needs a test of the
refresh test's shape). Jean's two further findings, both MEDIUM and both accepted: a lean solo miner simply *cannot* include an
old-note spend (the capability concentrates in a few producers), and a lean relay cannot check an old nullifier, so a long-spent old
note could be re-broadcast for free (an I-10 breach) unless **the witness travels with the transaction from its first full-set
hop**. Ege's lesson, recorded: **any cost that rises with age is a surcharge, whatever it is paid in.**

**Heiko's check of option 1's `stamp ‖ nullifier` key.** Sound, and the binding argument is load-bearing, not optional: with
`stamp ‖ nf` keys every exact lookup sees one partition, so a nullifier must have exactly one stamp. It does: `nf = H(sk, c_in)`
(`circuits/payment/src/main.nr:94`); `c_in` binds `stamp` (`hash.nr:38`); `stamp + age = epoch` (`main.nr:99`); the node pins
`epoch` (`validation/payment/mod.rs:517`). A second stamp for one nullifier needs a Poseidon2 collision, about 2¹²⁷. Each partition
is bounded (partition s receives only spends of notes stamped s). It gets a test, not a caveat.

### 4.5 Recommendation (Ege, after the round-table)

**Decide before genesis: nothing.** (📐 *Story 24.7a, 2026-12-09: this research note's premise that `age` is public holds of the statement before the cutover; since it the age is private and the nullifier is over `r` too, so F2 below and the "`stamp = epoch − age` is public" line are history; the note is a dated record and is not re-derived.*) The nullifier is public (F1), `age` is public (F2), D-225 split the transaction id, and D-222's
list hook admits a future pool. ⛔ **Do not** pre-adopt an epoch-dependent nullifier: without the cross-epoch unspent proof, which
AGC cannot build today, it is a double spend across epochs.

**Ranking:** (1) linear growth with `stamp ‖ nf` keys (binding argument tested) and the height dropped below the floor, P3;
(2) Tachyon, research track R-N1; (3) cumulative snapshots, never mandatory, research track R-N2; (4) the low-128-bit prefix rule,
a later soft fork.

**Research tracks:** **R-N1** evolving nullifiers for AGC, with the freeze-the-v1-root migration and the I-11 amendment it needs;
**R-N2** cumulative snapshots with producer-supplied witnesses, including AGC's measured spend-age distribution on testnet (which
demurrage shapes); **R-N3** a committed nullifier root coupled to the proof of history. **Trigger:** a projected lean-validator
nullifier growth above an agreed disk budget (for example 1 TB within 5 years, near 300M wallets × 4 a month). **Owner:** Ege, when
the founder schedules it.

**What the founder should know (information, not decisions):**
1. At 1B × 1/month the set costs ~$81 of disk per year of growth and needs no RAM: a lean-validator problem of decades, not years;
   the tree and bandwidth bind first.
2. **I-11 (D-222) freezes the nullifier function** and keeps one set for every payment list, so Tachyon needs a later P5 fork that
   amends it.
3. **D-221 §4 ("a pool is never closed") means the genesis set can stop growing but never shrink.** Every design here bounds future
   growth, never the past.

---

## 5. How the pieces fit together, long term

| problem | fixed by | status |
|---|---|---|
| the tree fills and payments stop | **a deeper tree at genesis** (strategy D, depth 40) | ✅ accepted, D-227; Story 13.11 |
| the node cannot hash fast enough | the per-block recompute (§3) | P3, not yet a story |
| storage of old blocks | proof pruning (Story 6.4) | in progress |
| a new node's sync and the trust in old history | a **proof of history**: a succinct proof at each release checkpoint that the chain was valid (the founder's idea, Q-C31 note) | research; **not needed for the MVP, open for future work** (founder, 2026-10-25) |
| deleting very old blocks safely | the proof of history, or an archive role (Story 6.4b, not filed) | open, P5 (T3) |
| a frozen tree's cells on every node | rollover + proof of history: a spend from a frozen tree needs only its final root; wallets keep their own paths | only if the rollover is ever built |
| the nullifier set | linear growth now; Tachyon or cumulative snapshots later (§4) | research tracks R-N1, R-N2 |
| bandwidth | a smaller proof as a new list (Q-C39, D-222, Story 13.8); fewer on-chain payments (Q-C31) | research |
| the relay repeats bytes; blocks over 6 MiB cannot move | announce-then-fetch (R-S1), wire the compact block relay (R-S2, D-201, DW-553) | P3, local; **not queued** (§5A.10) |
| a hobbyist's storage | the lean node (D-31) with a tree frontier (R-S3) | decided 2026-09-27, **unbuilt**; P3, 2 points |
| download and verify at 50M × 30 | one proof per block (R-S5) | research, P5 (T1); a recorded kill (D-22 §5) with new evidence |
| a late node cannot replay | a snapshot, pinned then trustless (R-S4) | research, P5 |

A proof of history compresses the **past**; it does not shrink the state a validator needs **now** (Ege). A node still needs the
current nullifier set to validate the next block, so a proof of history implies a committed nullifier root at the same fork (R-N3).
D-225's split transaction id keeps it possible without a fork of every block.

---

## 5A. The hobbyist node: what it stores, downloads and verifies at 1.5 billion payments a month (added 2026-10-26)

**Status: the author's analysis, NOT yet reviewed by the room (Heiko, Jean, Ege).** The founder asked on 2026-10-26: at 50 million wallets
paying 30 times a month, does the nullifier set (576 GB a year) make AGC impossible for someone running a node as a hobby, and how
much can each idea help? The first answer looked at the nullifier set alone. This section replaces it with the whole node, because
the nullifier set turned out to be the smallest of four walls.

**How it was made.** (1) A read-only sweep of the code on `main` at `fffbc99` (every `[READ]` below has a `file:line` from it).
(2) A web survey with a source for every figure; the full record, with every URL, is
[`../bench/hobby_node_sizing/web-findings.md`](../../bench/hobby_node_sizing/web-findings.md). (3) A model,
[`../bench/hobby_node_sizing/hobby_node_sizing.py`](../../bench/hobby_node_sizing/hobby_node_sizing.py), that holds every input and
prints every `[DERIVED]` figure here; re-run it, do not trust the prose. Nothing below was measured on a real network: the only
relay measurements AGC has are on loopback (`docs/operations/private-testnet.md`).

### 5A.1 The load, and the four walls

| | |
|---|---|
| load | 50M wallets × 30 payments a month = **1.5B payments a month, 579 a second, 69,444 a block, 90% of the 2²⁹ B block ceiling** (77,582 a block, D-36) `[DERIVED]` |
| where it sits against the design | D-36 sets the on-chain design point at **4–10 payments a person a month** and sends everyday payments (40–60 a month) to a second layer (Q-C31). 30 a month is outside it. |

Four things a node must do, each with its own wall:

| wall | what it is | today, per node, at this load | section |
|---|---|---|---|
| **download** | every payment's 6,920 B, plus whatever relay repeats | 10.4 TB a month if each arrived once (32 Mbit/s); **more, by the code as read** | 5A.3 |
| **verify** | check every proof, 2–3 times each (D-217 §5) | 2.4–17 cores | 5A.4 |
| **storage** | what is kept after pruning | 15.7 TB a year (logical bytes) | 5A.2 |
| **joining** | a new node replays history | 125 TB and 854 core-days per year of chain | 5A.5 |

### 5A.2 Storage: where the 874 bytes go `[MEASURED]`

Story 6.4 measured **874.1 B a payment** with proofs pruned (D-224; `docs/design.md` §9, a full-window run, `prune_measure`).
The nullifier is **4.6%** of it.

| part | B a payment | share | TB a year at this load `[DERIVED]` | who needs it |
|---|---|---|---|---|
| kept block files: the 392 B statement and the 32 B id | 424 | 49% | 7.63 | serving block sync, header sync and wallet reads below the floor |
| the scanner's three per-leaf tag tables | 234 | 27% | 4.21 | serving wallets' scans (Story 3.2) |
| note-tree cells | 176 | 20% | 3.17 | serving Merkle paths to wallets; **validation does not read them** (5A.6) |
| nullifier row (32 B + 8 B first-spend height) | 40 | 4.6% | 0.72 | **every validator** |
| **total, pruned (Story 6.4, opt-in, built)** | **874** | | **15.73** | |
| for scale: no pruning (proofs kept) | ~7,420 | | 133.5 | |

- **Stored twice.** Story 6.4 found 128 B a payment is held twice, once in the kept 392 B statement and once in the tree cells and
  tag tables (64 B + 64 B). Storing each once saves 14.6% (15.73 → 13.43 TB a year). It is a local change.
- **A fixed window, not growth.** Above the floor a pruned node holds the last 720 blocks whole (**348 GB** at this load) and their
  note-tree undo journals (2,922 B a payment, **146 GB**) `[DERIVED]`. A node that joins pays this at once.
- **Logical bytes.** LMDB's page overhead is extra and has not been measured (`design.md` §9). §4.2 used ×2 as an estimate.
- **Cost of a year's growth** (diskprices.com, 2026-10-26, `[CITED]` in web-findings.md): pruned 15.7 TB is about **$816** on HDD
  ($51.87/TB median); the lean node's 0.72 TB is about **$163** on NVMe ($226/TB), because nullifier lookups are random reads.
  Both are before LMDB overhead, and NAND prices were still rising in Q4 2026 (TrendForce, `[CITED]`).

### 5A.3 Download: the code relays more than the design counted `[READ]`

`docs/design.md` §9 sizes bandwidth by counting each payment **once** (21 Mbit/s at a billion wallets paying monthly). Reading the
relay code shows it does not move bytes that way. Evidence, all in `node/`:

| fact | where |
|---|---|
| a node **pushes every admitted payment, full wire bytes, to every active connection** except the one it came from; there is no "I have X" announcement and no fetch step | `applications/agc_node/src/agc_relay.rs:60-87,98` |
| **dedup happens after the bytes arrive**: the sender remembers what each peer was sent (a per-peer ledger), the receiver reads the whole request before it checks kind, size, ban or slot, and answers busy or known afterwards | `base_layer/core/src/agc_service/item_relay.rs:9-11,63-70,229-246`; `base_node/sync/agc_sync/service.rs:668-711` |
| limits: 16 sends in flight, a 10 s deadline, a send with no free slot is **skipped** on the assumption the block will carry the payment; 4 relay admissions at once node-wide, 2 per peer | `agc_relay.rs:33-36,76-81`; `agc_sync/push_slots.rs:32-36` |
| a node's degree is about 12 or more: DHT pool 6 neighbours + 6 random, extra connections not culled, a dialing floor of 8, and the relay also sends to inbound connections | `comms/dht/src/config.rs:171-173`; `base_layer/p2p/src/config.rs:212` |
| **blocks are pushed whole** (`block.bytes`), and the poll sync also streams whole blocks (method 4); a receiver that already has the block answers "already known" only after the download | `applications/agc_node/src/agc_block_relay.rs:129`; `agc_sync/compact.rs:18-19`; `service.rs:599-636` |
| the **compact block relay exists** (`AgcCompactBlock`, `rebuild_block`, `serve_fetch`; RPC methods 5 and 6; the short id is the 32 B nullifier) **but nothing in the running node calls it**, as D-201 found | `agc_service/relay.rs:89-99,253-391`; `agc_sync/compact.rs:18-19`; `validation/payment/mod.rs:249-251`; `spec-4-5-relay-large-blocks.md:11` |
| the RPC frame is **6 MiB** and chunking is commented out, so **a block above 6 MiB can be neither pushed nor synced** (DW-553) | `comms/core/src/protocol/rpc/mod.rs:33`; `rpc/server/mod.rs:23`; `deferred-work.md:3737-3742` |

**What follows `[DERIVED]`, not measured.**
- Each of my ~12 neighbours sends me a payment unless it got it from me first, so I receive it between **about 6 and 11 times** (the
  per-peer ledger bounds it by the degree minus one). At 579 a second one copy is 32 Mbit/s, so the push flood is **about 190–350
  Mbit/s and 62–114 TB a month, before blocks**. The skip rule above caps what a sender manages, so the real figure is lower; nobody
  has measured it.
- **Blocks arrive whole as well**, from several peers, on top of the payments already received.
- **A block above 6 MiB cannot move at all.** 6 MiB holds 909 payments of 6,920 B: **7.6 payments a second, or about 20 million
  wallets paying once a month**, is where today's transport stops. Compact relay (or chunking) is therefore **required**, not an
  optimisation, for every load in `design.md` §9 above 20M wallets. D-201 and DW-501 already record the gap; DW-553 records the limit.
- If compact relay were wired, a block announcement is about 32 B a payment, **about 2.2 MB for a 69,444-payment block**, against 481 MB.

| load | payments a second | block fill | download, each payment once | by the push flood (6–11 copies) `[DERIVED, unmeasured]` |
|---|---|---|---|---|
| 1B × 1 a month (`design.md` §9) | 386 | 60% | 6.92 TB a month (21 Mbit/s) | 42–76 TB |
| 100M × 1 | 39 | 6% | 0.69 TB | 4.2–7.6 TB |
| 100M × 4 | 154 | 24% | 2.77 TB | 17–30 TB |
| 10M × 30 | 116 | 18% | 2.08 TB | 12.5–23 TB |
| **50M × 30** | **579** | **90%** | **10.38 TB (32 Mbit/s)** | **62–114 TB** |

### 5A.4 Verify

Verifying one proof takes about **4.1 ms** on one thread (Jawad, `bench/note_tree_depth/`, `[MEASURED]`; `design.md` §9 says ~10 ms).
Each payment is verified **2 or 3 times** on a node (D-217 §5: relay admission, the mempool, the block). At 579 a second:

| | at 4.1 ms | at 10 ms |
|---|---|---|
| once each | 2.4 cores | 5.8 cores |
| three times each | **7.1 cores** | **17.4 cores** |

Cores run in parallel, so this is a hardware cost and not a hard wall; but on a 4-core laptop (the D-18 server class) it is past the
limit, and the tree hashing on one serial hasher (§3) is a separate wall that does not parallelise.

### 5A.5 Joining: a late node cannot replay

A node that joins after one year of chain at this load must fetch **125 TB** of blocks (whole, 6,966 B a payment) and verify
**18 billion proofs: 854 core-days, 107 days on 8 cores** at 4.1 ms `[DERIVED]`. Even pruned peers refuse to serve block sync below
their floor ("pruned below F", `agc_selector.rs:542-548`). So at this load **only a node that starts from a snapshot can ever join**.
At 100M wallets paying once a month the same year is 8.4 TB and 7 days on 8 cores.

### 5A.6 The lean node (D-31): decided, not built

**Decided** (D-31, the founder, 2026-09-27): a hobbyist runs a lean node that keeps the **nullifier set, the last 100 roots, the note-tree
frontier, the city counters and its own notes**, verifies every payment as it arrives and discards the rest. D-31 §3 states what it
does not change: *"a lean node still downloads and verifies every payment, so bandwidth and CPU are unchanged."*
**Not built.** `node/` has no lean mode and no tree frontier; no story or sprint row carries it. Story 6.4's spec lists it as
*"Ege's S3, P3, 2 points, not MVP"* (D-224). The only mode is `prune_proofs`, opt-in (`agc_selector.rs:226-230`).

**Does validation need the interior tree cells? No `[DERIVED]` from the code `[READ]`.**
- Appending a leaf reads the sibling at each of the 40 levels and the old value of every cell it writes, for the journal
  (`chain_storage/notes.rs:275-284,365-378`); `root()` reads one cell (`notes.rs:286-288`). The alignment and read-back checks need only
  the root and the leaf count (`agc_state/mod.rs:1876-1891,3200-3214`).
- Leaves are appended left to right, so a right sibling is always empty and a left sibling is a finished subtree: **a 40-hash
  frontier (1,288 B with the next index) is enough to validate and to compute every new root.** The path, commitment, tag lookups have only test callers.
- Validation reads one nullifier (`nullifiers.rs:159-161`), checks the anchor root against the last 100 (`roots.rs:27,58-63`), the
  city row (`agc_state/mod.rs:2860-2878`), and the matured coinbase and width windows (`:2918-2920`).
- **A frontier snapshot per block can also replace the note-tree undo journal** inside the 720-block rewind window: 1,288 B a block
  instead of about 203 MB, **146 GB** over the window at this load. Restoring after a refused reorg still needs the old branch's whole blocks, which a pruned node already keeps above the floor.
- This claim needs Heiko's review and a differential test (frontier root against the cell tree) before it is relied on.

**What a lean node cannot do.** It cannot answer a wallet: no Merkle paths (it has no cells), no compact outputs or tag lookups (no
tag tables), and block sync below its floor is refused already. **Today no node serves paths to wallets at all** (DW-69: `send` and
`sweep` refuse, `wallet/src/main.rs:381-385`), and a wallet finds its notes by two passes, `GetAgcEncryptedOutputs` + `GetAgcPublicNotes`,
then `GetAgcCiphertexts` (`wallet/src/scan.rs:1-30`, `wallet/src/grpc.rs:1010-1057`). So lean nodes need **serving nodes** that keep the 234 B + 176 B
and the statements: a role, not a mode.

**Result `[DERIVED]`:** 32 B (height dropped below the floor) to 40 B a payment: **0.58–0.72 TB a year** at this load (a 4 TB disk
lasts five years), against 15.73 TB. The 95–96% saving is the largest single storage lever, and it is a local change that moves
no consensus rule.

### 5A.7 The ideas, assessed

The six ideas offered on 2026-10-26, two found on the way, and the one the code read forced. Effects are at 50M × 30; "−" is a cut.
Storage is TB a year, download TB a month (each payment once, the unavoidable floor), verify is cores. Every figure is `[DERIVED]`
unless it cites a record.

| # | idea | storage | download | verify | joining | consensus change? | status and verdict |
|---|---|---|---|---|---|---|---|
| 0 | **store commitments and tags once** (6.4's double store, 128 B) | −14.6% (to 13.4) | 0 | 0 | 0 | no, local | **P3, small; not a story yet** |
| 1 | **aggregate proofs per block** (one proof a block) | 0 (proofs already pruned); the 348 GB window falls to about 21 GB | **−94%** for a node that reads blocks only: 10.38 → **0.64** (424 B a payment, 392 B statement + 32 B id) | one aggregate per block, **about 0 cores** for payment proofs | 125 → **7.6 TB** a year | **yes: a new proof system** (a new body list, D-222; Story 13.8 is its hook) | **research, P5, T1; a recorded kill for today's provers (D-22 §5) with new evidence below** |
| 2 | **snapshot sync** (a proof of history or a pinned snapshot) | −49% (drops the 424 B of history) | removes the one-time replay | removes the 854 core-days | 125 TB → the **snapshot**, 0.6–0.7 TB for each year of nullifiers | trustless needs a committed state root (R-N3); a pinned hash needs none | **research; not MVP (founder, 2026-10-25)** |
| 3 | **nullifier compression** | the nullifier row only: ≤ 4.6% today; a lean node's 0.58 → 0.29 TB with a 128-bit prefix rule (−50%, a consensus-wide soft fork) | 0 | 0 | the snapshot shrinks | Tachyon and filters: yes; prefix: soft fork | **research tracks R-N1, R-N2; nothing before genesis (Ege)** |
| 4 | **tiered roles: the lean node + serving nodes** | **−95–96%** (to 0.58–0.72) | 0 | 0 | 0 | **no, local** (D-31 decided) | **P3, 2 points, never queued** |
| 5 | **fewer on-chain payments** (channels, Q-C31) | proportional | proportional | proportional | proportional | no, a product choice | research track |
| 6 | **state-weighted fees** | 0 (who pays, not how much is stored) | 0 | 0 | 0 | yes, a fee rule | small; barely helps |
| 7 | **announce-then-fetch for payments** (found on the way) | 0 | **62–114 → about 11** (one copy plus 32 B announcements from ~12 peers) | 0 | 0 | **no, local** | **P3; the cheapest large cut** |
| 8 | **wire the compact block relay** (built, unwired; and the 6 MiB limit) | 0 | block bytes 481 MB → about 2.2 MB announcement + what the mempool missed | 0 | 0 | no | **required above ~20M wallets × 1 a month; D-201, DW-501, DW-553** |

**Idea 1 in full (the only lever on download and verify and joining at once).**
- **Already killed once.** D-22 §5 ruled out one proof per block: ~84 CPU-s per inner proof, about 29,400 cores at 350 a second, and users still send full proofs through the mempool, so bandwidth does not fall. Folding (Nova, ProtoGalaxy) needs the users' witnesses and breaks D-8 ("no operator sees a payment").
- **New evidence, [CITED] in web-findings.md §7–8:** (a) an untrusted aggregator *can* do it without witnesses, by verifying each proof inside a circuit (Halo-style accumulation; what Aztec does), and Tachyon's design states the same goal, *"an entire block contains just one recursive SNARK"* (Bowe, 2025-05-15). (b) **Barretenberg cannot verify AGC's Keccak-transcript proof inside a circuit**; in-circuit verifiers exist only for Poseidon2-transcript proofs, which D-22 measured at 14,656 B against 8,000 B. So users would send *bigger* proofs to the mempool and only the block would shrink. (c) One in-circuit verification is **702,688 gates**; at 579 a second that is on the order of **1,600–7,900 laptop-class provers running continuously** `[DERIVED]` (older bb: 20.3 s for 2²⁰ gates; the current speed is UNVERIFIED), a cost that falls on whoever aggregates, not on hobbyists, but it concentrates block production: Jean's old finding (*"the capability concentrates in a few producers"*) applies. (d) SnarkPack (Groth16, 8,192 proofs in 8.7 s, under 40 KiB) shows the size is achievable in principle, for a different proof system.
- **So:** aggregation is the only idea that makes download and verify hobby-sized at this load; it needs a new proof system and a proving market, it is P5 (T1, I-9), and nobody has built or measured it for AGC.

**What combinations buy a hobbyist at 50M × 30:**

| stack | storage a year | download a month | verify | joining |
|---|---|---|---|---|
| today, pruned | 15.7 TB | 10.4 TB at best; 62–114 TB by the flood | 7–17 cores | 125 TB, 107 days on 8 cores |
| + 4 (lean) + 7 (announce-fetch) + 8 (compact) | **0.6–0.7 TB** | **~11 TB** | 7–17 cores | still replay |
| + 2 (snapshot) | 0.6–0.7 TB | ~11 TB | 7–17 cores | **the snapshot (~0.7 TB per year of chain)** |
| + 1 (aggregation) | 0.6–0.7 TB | **~0.64 TB** | **about 0** | 7.6 TB |

### 5A.8 What a hobbyist can host `[DERIVED]`

A hobbyist's line decides: what payment rate fits (every payment once, no repeats)?

| line | payments a month | payments a second | wallets at 30 a month | at 4 a month | at 1 a month |
|---|---|---|---|---|---|
| 1.2 TB a month (Xfinity legacy cap) | 173M | 67 | 5.8M | 43M | 173M |
| 3.3 TB (Indian fibre fair-use) | 477M | 184 | 15.9M | 119M | 477M |
| 25 Mbit/s sustained, uncapped | 1.17B | 452 | 39M | 293M | |
| 100 Mbit/s sustained, uncapped | 4.68B | 1,806 | 156M | 1.17B | |

- **At 50M × 30 no capped home line carries a full node**, whatever is done about storage. Only a 50 Mbit/s uncapped line does, at
  one copy a payment, and only if the relay stops repeating bytes (ideas 7 and 8).
- **`design.md`'s "ordinary infrastructure up to ~100M wallets paying once a month" holds** (0.69 TB a month once each) **only if the
  relay stops repeating**: by the push flood it is 4–8 TB a month, past every US cap. The claim in `design.md` §9 should say so until
  announce-then-fetch exists (or is measured otherwise).
- **Storage is not the hobbyist's wall once the lean node exists.** Download is. This is the opposite of where the question started.
- **A wallet that scans every block has its own wall `[DERIVED]`.** D-32's scan fetches a 32 B key and a 1 B view tag for every output, 33 B each, and a payment makes 2 outputs: **99 GB a month, 3.3 GB a day, per wallet** at this load (D-32's own figure at 1B × 1 is 2.21 GB a day, which this reproduces). Not a node cost, but it is why Zcash's Tachyon moves delivery out of band and why a phone (D-18 item 11) cannot scan this chain. Zcash's compact outputs are 116–148 B; AGC's are 33 B, so the scan is already lean. Detection keys, oblivious sync or out-of-band delivery are the remedies; none is designed for AGC.
  📐 **Dated note, 2026-11-28 (Story 22.6, D-836) `[CANDIDATE]`:** the 33 B an output, and *"the scan is already lean"*, are for a wallet that fetches a ciphertext only where the tag matches. Since Story 16.9 the wallet fetches every ciphertext of every scanned block that has one: 122 B an output as measured on the wire (`design.md` §9). The figures above are too low for that wallet.
- US data caps: Xfinity's 1.2 TB now applies to legacy plans only; Cox 1.25 TB; AT&T unlimited at 100 Mbps and up; most EU fixed lines
  are uncapped (no regulator survey found) `[CITED]`.

### 5A.9 What other chains do, read 2026-10 `[CITED]` (every URL in web-findings.md)

- **Bitcoin.** A pruned node needs ~550 MiB for blocks (288 blocks plus undo). Its state is bounded by *unspent* coins (173M UTXOs,
  ~11 GB, April 2025); AGC's nullifier set is bounded by *every spend ever*: the structural difference. **assumeutxo** (hash-pinned
  snapshots compiled in at 840k, 880k, 910k, 935k and 965k, ~9.5–9.8 GB, then background verification) is the model for idea 2.
  **BIP-152 compact blocks** use 6 B short ids (deployed). **Erlay** (BIP-330) cuts announcement bandwidth 84% and node bandwidth 40% for
  ~2.6 s of latency, and is **still not merged** (a 2026-06-23 PR is marked "do not merge"); a typical node moves ~200 GB a month up and ~20 GB down.
- **Monero.** 265 GiB full, 105 GiB pruned (2026-10-05); pruning keeps 1/8 of the prunable data and the last 5,500 blocks whole. No measured monthly bandwidth (UNVERIFIED).
- **Ethereum.** Partial history expiry (2025-07) drops 300–500 GB of pre-Merge history; a node "fits comfortably on a 2 TB disk"; state is
  ~390 GiB growing ~116 GiB a year; a home node needs a 2–4 TB NVMe and 25–50 Mbit/s. **PeerDAS** (live since 2025-12-03) has a node download
  **1/8** of blob data to check availability, the precedent for checking data without holding it all. Binary-trie work (EIP-7864) is paused.
- **Zcash.** Compact outputs are 116 B (Sapling) and 148 B (Orchard); wallets keep witnesses with ShardTree over 2¹⁶-leaf shards, a
  server serves one 32 B root per shard (~1 MB a month). **Tachyon** (eprint 2025/2031) is an 8-page note **with no benchmarks**; its own
  caveat is that at payment scale the epochs shrink toward a block and the history "can only be stored by a few highly centralized
  providers". Ragu, its recursion library, was audited in 2026 without zero-knowledge. It removes validator nullifier state, not the history.
- **Mina.** The chain proof is 7,063 B and the bundle a light client checks is ~11 KB with its key (2021 measurement), not the marketed 22 KB; it fixes first sync, not steady-state download, and Mina carries a handful of transactions a block; every node type needs 32 GB RAM. At 69,444 payments a block the "producer" tier would be a proving farm.
- **Filters (bits an entry at false-positive 2⁻¹⁰ / 2⁻²⁰ / 2⁻³²):** Bloom 14.4 / 28.9 / 46.2; cuckoo 13.6 / 24.1 / 36.6; xor 12.3 / 24.6 / 39.4;
  binary fuse 10.8 / 21.6 / 34.6. At 18 billion nullifiers a year that is **24–78 GB** against 576 GB. Two catches: xor and fuse filters
  cannot grow (one per epoch), and an attacker can grind a note until its nullifier is a false positive, so "not in the filter" is safe but
  "in the filter" must be settled by a ~1.3 KB proof against a committed nullifier root. **No production chain stores its consensus spent-set as a filter** (UNVERIFIED negative).
- **Recorded as unverified in the survey:** Mediacom's cap, Bitcoin's 2026 UTXO count, Monero's bandwidth, fflonk's element count, and
  Barretenberg's *current* proving speed (the only figures found are for bb 0.63).

### 5A.10 Research tracks and what to know (information, not decisions)

Under the keep-it-MVP rule these are **research notes with triggers**, not stories, unless the founder accepts one.

| track | what | rating | trigger |
|---|---|---|---|
| **R-S1** announce-then-fetch for payments (idea 7) | send an announcement (a 32 B id), fetch on request; Bitcoin's inv/getdata; Erlay later | P3, local | before any public network above ~20M wallets × 1 a month; **first measure the real copies per payment on the ten-node testnet** (a counter) |
| **R-S2** wire the compact block relay and lift the 6 MiB limit (idea 8) | Story 2.6c's relay is built; D-201/DW-501 | P2–P3 | the same trigger; blocks above 6 MiB cannot move today (DW-553) |
| **R-S3** the lean node (idea 4) | D-31, unbuilt; the frontier claim of 5A.6 needs Heiko's review | P3, 2 points | a hobbyist target is agreed |
| **R-S4** snapshot sync (idea 2) | a pinned hash at first (founder checkpoints cannot move money, I-8), trustless later with R-N3 | P5 | a joining cost above an agreed budget |
| **R-S6** wallet detection at scale | out-of-band delivery, detection keys or oblivious sync, so a wallet need not scan every output (99 GB a month at this load) | P5 | a wallet-side budget above what a phone can take (D-18 item 11) |
| **R-S5** proof aggregation (idea 1) | a new proof list (D-222, Story 13.8's hook), a Poseidon2-transcript or other recursion-friendly proof, a proving market | P5 (T1, I-9) | the load passes ~100M wallets × 4 a month, or a design target of 50M × 30 is adopted |

1. **Storage stopped being the hobbyist's problem the day the lean node is built; download is the wall.** At 50M × 30 even a perfect
   relay moves 10.4 TB a month; only aggregation cuts that, and it is the least mature idea here.
2. **The relay code is not what `design.md` §9 assumes.** The sizing counts each payment once, the code pushes each one to every peer, and
   blocks above 6 MiB cannot move. None of this is a genesis decision, and none of it needs a fork.
3. **Nothing here changes a genesis rule.** Depth 40 (D-227) stays. Every idea that does need a fork arrives as a new list (D-222, I-11).
4. **The design target is the open question for the founder.** If the chain is meant to serve 50M × 30 on-chain, it is a data-centre chain
   (D-36 already says everyday payments belong to a second layer); if hobbyists are to run nodes, the target is the 4–10 a month of D-36,
   about 100M–300M wallets, where idea 4 with ideas 7 and 8 suffices.

---

## 6. Related records

- **D-31** (the lean node), **D-36** (the sizing bands), **D-22 §5** (one proof per block ruled out), **D-201** (compact relay built and unwired),
  **D-217 §5** (each payment verified 2–3 times), **D-32** (the wallet scan); **DW-553** (a block over 6 MiB cannot move), **DW-69** (no node serves
  paths to a wallet), **DW-501**, **DW-635**: the records behind §5A.
- **DW-37** (`docs/decisions/ledger.md`): the tree's capacity; open. The founder's rejection of the rollover
  (2026-10-25) rested on the overstated privacy claim corrected in §2.7 and was not recorded; the decision is §2.9.
- **D-221, D-222** (Q-C39): a later proof system arrives as a new body list; I-11 (the note layer does not depend on the proof
  system; one nullifier set across lists) and I-12; D-221 §4's "a pool is never closed".
- **D-224** (Story 6.4): the rewind floor, the ~10 KB a payment kept today, the ~2.9 KB undo journal; §5 the 10-year sizing.
- **D-225** (Q-C40): the transaction id splits statement and proof (Story 13.9).
- **Q-C31**: channels and aggregation; the proof-of-history note (2026-10-25).
- **K-2**: every spend publishes `(city, owed, age)`. **D-7**: no cost may rise with age. **I-10 / D-26**: node cost grows only with
  real use. **D-18 item 11**: the phone budget. **D-36**: the sizing bands.

---

## 7. Reproducing the measurements

Everything in §2.3 was produced by the programs in [`../bench/note_tree_depth/`](../../bench/note_tree_depth), which also holds the
raw output of every run (`results/`). Its README gives the exact steps: copy `circuits/payment` out of the repo, set
`TREE_DEPTH`, widen the private `index` to `u64` in `src/main.nr` and `src/tree.nr` (and in the harness, with the committed patch),
then `nargo compile`, `bb gates`, `bb write_vk -t evm` and the `deeptree` binary for a real spend at index 2^(d−1) + 12,345, with
interleaved timing. Heiko's hash timing is `p2bench.py` in the same directory. **Re-run on a quiet machine before quoting any
absolute time**; gate counts, proof sizes and key hashes are exact on any machine with the pinned toolchain.

Every `[DERIVED]` figure in §5A comes from [`../bench/hobby_node_sizing/hobby_node_sizing.py`](../../bench/hobby_node_sizing/hobby_node_sizing.py)
(`python3 hobby_node_sizing.py`, no dependencies, no I/O); its docstring lists each input and where it came from. Change an input there and
re-run; do not edit a derived number in this file by hand. The code facts in §5A.3 and §5A.6 are `file:line` reads at `fffbc99` and must be
re-checked if the relay or the state code changes.

---

## 8. Sources

**External** (Ege's survey; read 2026-10-25):
- Bowe and Miers, *A Note on Notes: Towards Scalable Anonymous Payments via Evolving Nullifiers and Oblivious Synchronization*,
  eprint 2025/2031: https://eprint.iacr.org/2025/2031 (PDF via
  https://eips.ethereum.org/assets/eip-8222/evolving-nullifiers/evolving-nullifiers.pdf)
- Sean Bowe, *Tachyon: Scaling Zcash with Oblivious Synchronization* (2025-04-02):
  https://seanbowe.com/blog/tachyon-scaling-zcash-oblivious-synchronization/
- Alin Tomescu, *Notes on scaling nullifier sets*: https://alinush.github.io/nullifiers
- Aztec indexed Merkle tree: https://docs.aztec.network/aztec/concepts/storage/trees/indexed_merkle_tree ; state spec:
  https://docs.aztec.network/protocol-specs/state ; tree implementations: https://docs.aztec.network/protocol-specs/state/tree-implementations
- Aztec forum, *Reducing nullifier set state growth* (2023): https://forum.aztec.network/t/reducing-nullifier-set-state-growth/155 ;
  *Global state epochs* (2024): https://forum.aztec.network/t/global-state-epochs/2704
- Miden, *Epoch-based nullifier database* (2022): https://github.com/0xMiden/miden-vm/discussions/356
- Penumbra SCT: https://protocol.penumbra.zone/main/sct.html ; *Bounded nullifier state* (community issue, 2026-09-18):
  https://github.com/penumbrafi/penumbra/issues/25
- Christ and Bonneau, *Limits on revocable proof systems, with applications to stateless blockchains*, eprint 2022/1478:
  https://eprint.iacr.org/2022/1478 ; follow-on, eprint 2025/1558: https://eprint.iacr.org/2025/1558
- Boneh, Bünz and Fisch, *Batching techniques for accumulators*, eprint 2018/1188: https://eprint.iacr.org/2018/1188
- Dryja, *Utreexo*, eprint 2019/611: https://eprint.iacr.org/2019/611
- Szepieniec and Værge, *Mutator Sets*, eprint 2023/1208: https://eprint.iacr.org/2023/1208
- UTT, eprint 2022/452: https://eprint.iacr.org/2022/452
- Zcash ZIP 211 (Sprout value pool), Zebra check:
  https://zebra.zfnd.org/internal/zebra_consensus/transaction/check/fn.disabled_add_to_sprout_pool.html ; ZIP 2003 / NU7 Sprout
  closure reporting: https://www.kucoin.com/news/flash/zcash-s-nu7-upgrade-to-freeze-sprout-pool-rendering-funds-unspendable ,
  https://www.bankless.com/read/news/zcash-sprout-holders-have-two-weeks-to-move-their-zec (outcome not verified)
- Monero pruning: https://getmonero.org/resources/moneropedia/pruning.html
- Mina, *22kb sized blockchain: a technical reference*: https://minaprotocol.com/blog/22kb-sized-blockchain-a-technical-reference
- EIP-7864 (unified binary tree, Draft): https://eips.ethereum.org/EIPS/eip-7864 ; Vitalik Buterin, *Resurrection-conflict-minimized
  state bounding, take 2*: https://ethresear.ch/t/resurrection-conflict-minimized-state-bounding-take-2/8739
- SSD prices, 2026: https://capitalandcompute.net/ssd-prices/

**For §5A** (read 2026-10-26; the full list with dates and quotations is [`../bench/hobby_node_sizing/web-findings.md`](../../bench/hobby_node_sizing/web-findings.md)):
- Zcash compact blocks: https://github.com/zcash/lightwallet-protocol/blob/main/walletrpc/compact_formats.proto ; shards: https://github.com/zcash/librustzcash/blob/main/zcash_client_backend/src/data_api.rs ;
  Tachyon recursion and block-level aggregation: https://seanbowe.com/blog/tachyaction-at-a-distance/ ; Ragu audit: https://qed-it.com/services/audits/ragu-tachyon/
- Bitcoin: assumeutxo https://assumeutxo.com/ ; UTXO set https://research.mempool.space/utxo-set-report/ ; Erlay https://arxiv.org/abs/1905.10518 and https://github.com/bitcoin/bitcoin/issues/30249 ; pruned floor `MIN_DISK_SPACE_FOR_BLOCK_FILES`, https://github.com/bitcoin/bitcoin/blob/master/src/validation.h
- Monero node sizes: https://docs.getmonero.org/running-node/monerod-systemd/ ; Ethereum: https://eips.ethereum.org/EIPS/eip-8037 (state growth), https://eips.ethereum.org/EIPS/eip-7864 ; Mina: https://minaprotocol.com/blog/22kb-sized-blockchain-a-technical-reference
- Barretenberg recursion and gate counts: https://github.com/AztecProtocol/aztec-packages/blob/next/barretenberg/docs/docs/cli_options.md ,
  https://github.com/AztecProtocol/aztec-packages/blob/next/barretenberg/cpp/src/barretenberg/dsl/acir_format/gate_count_constants.hpp ; SnarkPack https://eprint.iacr.org/2021/529 ; filters: Graf and Lemire 2020 and 2022, Fan et al. 2014 (details in web-findings.md)
- Disk prices and caps: https://diskprices.com (2026-10-26), TrendForce Q4 2026, ISP pages (web-findings.md §10)

**This repo** (at `1ac1286`): `circuits/payment/README.md`, `src/params.nr`, `src/main.nr`, `src/tree.nr`, `src/hash.nr`;
`circuits/payment/harness/src/spend.rs`, `tree.rs`; `archive/experiments/noir-proof-size/vbench/src/codec.rs`;
`node/base_layer/core/src/chain_storage/notes.rs`, `nullifiers.rs`, `poseidon2.rs`, `roots.rs`, `agc_state/mod.rs`;
`node/base_layer/core/src/validation/payment/mod.rs`; `node/base_layer/core/src/blocks/genesis_block.rs`;
`wallet/src/send.rs`, `store.rs`, `scan.rs`; `reference/phase1-math/tests/spec_claims.rs`; `docs/design.md` §3, §4.3, §9, §10;
`docs/decisions/decision-record.md` D-7, D-18, D-22, D-25, D-36, D-208, D-212, D-221, D-222, D-224, D-225; `docs/decisions/open-questions.md` Q-C31,
Q-C39, Q-C40.
