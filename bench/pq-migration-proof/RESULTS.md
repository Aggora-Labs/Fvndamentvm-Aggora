# [RESEARCH-GRADE] The migration proof, measured (Story 24.2, D-845)

`[CANDIDATE]`. Prototypes, not audited (I-9). Security figures are each library's own estimate, not a review. Nothing here
makes AGC quantum-safe. Re-run: [`README.md`](README.md).

## Answer

**Both candidates were finished.** Each proves the whole statement (44 Poseidon2 permutations, depth 40, the real tags).

| | A: Goldilocks STARK, non-native, zero-knowledge | B: BN254-field STARK, native, **not zero-knowledge** | today's PLONK payment, for scale |
|---|---|---|---|
| Proof bytes | **about 324 KB** (319,277 to 325,869) | **about 67 KB** (66,923 to 67,754) | 778 B a whole payment |

* A is the only one of the two that could be given a real key, and only as far as Plonky3's hiding claim holds.
* B is not a usable migration proof: **its proof publishes `sk` and the note** (both are constant columns, so every opening
  of them is the secret itself). Its size shows what a native proof of this trace costs without hiding. The size of a hiding
  version **was not measured and is not estimated here**.
* **Neither fits in a block at today's median floor** (below, DW-1404).

## Measured

Server `server`: Intel i7-8700 @ 3.20 GHz, 6 cores / 12 threads, 15 GiB, rustc 1.95.0, `target-cpu=native`. Commit `08aa639c`
plus this directory (source digest `704cf483041b862d`), 2026-12-05. Three runs a row; **median (min to max)**. Load average
read 1.1 to 2.9 around the runs, not all of it from the runs themselves: the machine was not idle. Raw: `results/server-*.txt`.

The story's review then changed the sources (B's verifier refuses an auxiliary trace segment; negative tests added; the
honest trace generator gained test-only fault switches) **without re-measuring**. Today's tree digests to
`3ac6976a9521cfc4`; the rows below are from `704cf483041b862d`. A new run records today's digest.

B's proof length was the same in all three runs of a mode, so 66,923 and 67,754 are two samples, not a spread. A's range is
over the blinding randomness. Both are for one fixed witness: **neither figure is a largest proof size.**

"One core" is `taskset -c 0` with one thread (the core's second hyperthread was not held idle). **It is this machine's stand-in for a laptop core, not a laptop.**
Prove time is trace generation plus proving. Peak memory is `/usr/bin/time -v` of the whole process (proving sets it).
Verify time is the median of 11 verifications from the proof bytes, decoding included.

| candidate | cores | proof bytes | prove, s | peak memory | verify, ms |
|---|---|---|---|---|---|
| **A** (zero-knowledge) | all (12 threads) | 323,565 (319,277 to 324,365) | 7.33 (7.29 to 7.62) | 3.18 GiB | 3.66 (3.64 to 3.69) |
| **A** (zero-knowledge) | one core | 323,757 (319,981 to 325,869) | 14.24 (14.19 to 14.24) | 3.12 GiB | 3.69 (3.62 to 3.74) |
| **B** (not zero-knowledge) | all (12 threads) | 66,923 (all three) | 0.35 (0.33 to 0.44) | 71 MiB | 9.35 (9.08 to 11.69) |
| **B** (not zero-knowledge) | one core | 67,754 (all three) | 0.79 (0.78 to 0.85) | 71 MiB | 12.65 (12.64 to 12.82) |
| A without hiding (comparison) | all | 213,045 (209,205 to 213,525) | 1.84 (1.78 to 1.89) | 0.99 GiB | 3.15 (3.15 to 3.19) |
| A without hiding (comparison) | one core | 212,309 (all three) | 3.85 (3.84 to 3.90) | 0.99 GiB | 2.81 (2.81 to 2.82) |
| A | **laptop** | | | | |
| B | **laptop** | | | | |

The comparison rows are not "A minus hiding" exactly: the lookup argument packs into 14 columns with hiding and 24 without,
so the byte and time differences also carry that change of layout.

**Laptop rows: empty, for the main machine (DW-1406).** `cd bench/pq-migration-proof && cargo fetch --locked && ./measure.sh a && ./measure.sh b`

Not in the prove time: candidate A's setup (committing the fixed program and the range table), 0.51 s on all cores and
1.23 s on one. A verifier needs that commitment once. In this prototype the zero-knowledge configuration salts it at random,
so there is no fixed verification key to publish; a product would have to fix it. A therefore has no verifier an outsider
could run: its verify call uses the commitment from the prover's own setup, and the verify time assumes a trusted one.

## What was built

| | A | B |
|---|---|---|
| Trace | 32,768 rows x 208 columns, 57 program columns, plus a 65,536-row range table | 8,192 rows x 7 columns |
| Security claimed by the library | conjectured 102.8 bits (binds: LogUp fingerprint); proven 65.5 bits | conjectured 114 bits; proven 43 (unique decoding) / 65 (list decoding) |
| Field | 64-bit trace, 128-bit challenges | 254-bit |
| Commitment hash | Keccak-256 | Blake3-256 |

The estimates differ in method (`p3-security` against Winterfell's), so the two rows are not strictly comparable. A's is `p3-security` fed a shape
stated by hand in `src/a/mod.rs`, which nothing checks against the constraints. None is a
review. The proven figures are well below 100 bits at 33 queries; a parameter set aimed at proven soundness would be larger
and **was not measured**. Quantum attacks on the hashes (Grover, collision search) are not in either figure.

**Tests** (`cargo test --release --locked story_24_2_`, 11 tests): the registry's section 4 values; every hash output of
both trace generators equals `agc_poseidon2::hash` (the state between the note hash's two blocks is not compared on its
own); each verifier refuses another root, another nullifier, a note that is not a leaf, a proof whose root alone or whose
nullifier alone is false, and a public value written as `x + p`. A also refuses a wrong result limb, a wrong quotient limb
with its lookup counts moved (only the emulation identity can refuse it), a carry limb outside 16 bits, a register that does
not hold and a path bit of 2. B also refuses traces with one witness link, one load constraint or one kind of round row
broken, another trace shape and weaker parameters. These are chosen cases, not a proof that either AIR is complete.

## Against what the frozen format can carry

**D-222's hook states no size.** `docs/design.md` section 3.3a and D-222 define a new body list, its relay kind, id label and
compiled-in key; neither gives a largest proof. The limits that would apply today are the block's
(`mechanisms.md` section 2: fee weight at most `min(2 x M, 2^25)`; `fees.md` section 9: floor `M` 27,230 B, surge cap
272,300 B at that floor):

| block limit | bytes | A proofs that fit (323,565 B) | B proofs that fit (66,923 B) |
|---|---|---|---|
| at the median floor | 54,460 | **0** | **0** |
| surge cap over the floor | 544,600 | 1 | 8 |
| ceiling | 33,554,432 | 103 | 501 |

`[DERIVED]`, counting proof bytes only; a real item carries a statement too. So on a quiet chain, where the median sits at
the floor, **no block could carry either proof** under today's constants. B fits once `M` is above about 33,500 B, A once
`M` is above about 162,000 B, and the median rises only with blocks that are already accepted. **A fit is not a free fit:** a block above `M`
burns `C1 x (W - M)^2 / M` of its fees (`docs/fees.md` section 9), and at `W = 2M` that is `C1 x M`. Without any penalty
`M` itself must reach the proof's size: about 67,000 B for B and 324,000 B for A, the second above the 272,300 B surge cap on
`M` while the long-term median is at the floor. A hard fork that adds the list
can also change the limit, so this does not close the door for ever, but it is a rule the fork would have to add, and the
question D-845 asks before the freeze. Filed as **DW-1404** for Story 24.3 and the room. Both proofs are inside the 6 MiB RPC
frame and the 8 MiB messaging frame. Mempool lanes, relay kinds and decoders were **not** checked here; Story 24.3 has since checked the limits (`docs/security/quantum-playbook.md` section 7a, with current figures).

**Capacity, as arithmetic.** One proof moves one note. If blocks held nothing but migrations, at 1,440 blocks a day: at the
surge cap over the floor, 1,440 notes a day (A) or 11,520 (B); at the ceiling, 148,320 (A) or 721,440 (B). At today's 894
atomic units a byte, A's bytes alone would cost about 0.29 AGC and B's about 0.06 AGC, against 0.0007 AGC for a payment.

**Verifying** costs a node 3.7 ms (A) or 9 to 13 ms (B) a proof here, against about 1.9 ms for a PLONK payment
(`docs/design.md` section 9).

## What this measurement does not settle

* **The statement is ownership only** (DW-1405). Its public inputs are `root` and `nullifier`, as the story states it. It
  does not make `amount` public (I-12 requires every amount leaving the tree to be public) and binds no destination, so a
  proof seen in a pool could be re-submitted with another one. A real migration statement needs both; they add little to
  these circuits `[ESTIMATE, not built]`.
* **It also says nothing about demurrage.** `amount` and `stamp` stay private and no `owed`, `age` or city is published, so an
  exit built on this statement as it stands would escape the upkeep every spend pays. A real statement must settle it; its
  cost was not estimated.
* **Neither verifier decodes strictly.** Both ignore bytes after the proof, and Winterfell 0.13.1's decoder asserts on some
  malformed headers (B's verifier can panic on hostile bytes). A list on the chain needs exact, non-panicking decoding
  (not built by Story 24.3, which built no list: DW-2123).
* Nothing says either AIR is sound. Candidate A's emulation argument, for a reviewer: registers hold 16-bit limbs after
  every multiplication; a linear layer multiplies a limb by at most 16 and the program reduces before limbs pass about
  2^22; with every `r`, `q` and carry limb in 16 bits, each limb equation stays far below the Goldilocks modulus, so it holds
  over the integers. Values are representatives below 2^256, not canonical ones; the two results are forced to the public
  limbs, and the verifier refuses a public value of `p` or more (without that, `x + p` would be a second nullifier).
* Neither is tuned. Query count, blowup, trace shape and hash all trade size against time; one parameter set each was
  measured (plus A without hiding). B's verifier interpolates six trace-length periodic columns each time.
* Making B zero-knowledge needs another library or a STARK with a hiding commitment over a 254-bit field: Winterfell 0.13.1
  has none, and Plonky3 0.8.0's STARK does not accept a trace field wider than 64 bits.
