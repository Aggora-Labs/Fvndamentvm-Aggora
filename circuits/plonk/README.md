# circuits/plonk: AGC's PLONK payment circuits (Story 14.4, Epic 14, D-233, D-234; the age-free statement since Story 24.7a)

> 📐 **Dated note, 2026-12-08 (Story 24.7a, phase P2; D-837, D-900, D-904, D-909) `[CANDIDATE]`: the circuits in `payment/` and `payment2/` are now the NEW statement** (`REGISTRY.md` section 9): the age and `k` private (looked up in the frozen table's tree, §8), both outputs free of the spender's key, the nullifier over the note's `r`, no `epk`, 4-byte tags, the trailer hash in slot 0's digest; **57,872 constraints + 10 public inputs** (one input) and **106,454 + 13** (two). The circuits written beside the old ones (`payment_v2/`, `payment2_v2/`, Story 17.26a) were moved onto the running names and the old circuits, their cases and their two mutation suites were removed. ⚠️ **The circuits only: the keys, the pins, `vk/`, the prover, the node's verifier, the wallet, the wire and the genesis are still the OLD statement's, and follow in this same story.** Where a paragraph below describes the 12-input, 17-input, 778 B or 822 B circuit, the 46,036 / 82,349 constraint figures or the old mutation counts, it is the OLD circuit's dated record (kept: those are the figures of what is deployed until the later phases land), and says so.

`[CANDIDATE]`. Nothing here is audited and **nothing clears I-9**. The audit is of one circuit and one toolchain (H-4); this directory is that circuit and that toolchain.
**Story 14.8 cut the node and the wallet over to the circuit of that time** (the 778 B payment, verified in process by `plonk-verifier/` under the key committed at `vk/agc_payment.vk`, pinned by its sha256), and removed `circuits/payment/` (the Noir circuit, its harness and its vk), which had been the differential oracle: `parity.py` and its results went with it (`results/parity.txt` stays as the dated record of the one run that proved the two circuits equal). The shared hash, tag and tree registry it held moved to `REGISTRY.md`. No Go enters `node/`, `wallet/` or any crate of the node workspace.

## What it proves, and what it does not

### The circuits now in `payment/` and `payment2/` (Story 24.7a P2; `REGISTRY.md` section 9 is the statement)

**One input, two outputs (10 public inputs: `root, nullifier, out0, out1, epoch, city, fee, owed, ct0, ct1`)** and **two inputs, two outputs (13: `root, nf_a, nf_b, out0, out1, epoch, city_a, owed_a, city_b, owed_b, fee, ct0, ct1`)**: ownership and membership in the depth-40 tree, the nullifier `H(TAG_NULLIFIER, sk, commitment, r)`, the age (`stamp + age == epoch`, private) looked up in §8's tree for `k` (private), `owed` the minimum for that `k`, value conserved over both outputs, each output `H(TAG_NOTE, pk_i, v_i, r_i, epoch)` with a free `pk_i`, and each output's digest over `ciphertext ‖ tag` (44 B) with slot 0 absorbing the trailer hash `h`. Two inputs add: distinct nullifiers and distinct leaf indices, one root, one key. No commitment (`Compile()` refuses one). ⭐ **Neither output is the change by position (Story 22.3, D-837 item 2):** the circuit binds neither slot to a key, and the wallet draws the slot of the payment and of its change at random for each payment (`wallet/src/pair_pay.rs::choose_slot`), so the slot does not label the change (the claim is no larger: it does not say payments cannot be linked). It claims no soundness and no zero knowledge; Heiko's under-constraint read and Jawad's attack are still owed. `payment/spend.go` `SpendChecks` is the per-input function, written once and called once or twice.

### The OLD circuits (history until the later phases of Story 24.7a land; they are no longer in this tree)


A **1-input, 2-output payment on the 778 B layout of D-234 section 2** (root 32, nullifier 32, recipient's commitment 32, change commitment 32, epoch 4, age 2, city 2,
fee 8, owed 8, `epk` 32, recipient's ciphertext 40, tag 1, change ciphertext 40, tag 1, proof 512). The circuit checks what `circuits/payment/src/main.nr` checks:

- the spender owns the note and it is in the depth-40 note tree (`payment/circuit.go` `merkleRoot`, the index exactly 40 bits); the nullifier is the one published;
- `age == epoch - stamp` (all three below 2^32, so exact);
- `owed` is the **minimum** integer the demurrage rule allows: `amount*(2^64-k) + (2^64-1) == owed*2^64 + rem`, `rem < 2^64`, `k <= 2^64` (design 4.1);
- value is conserved, `amount == v + change + owed + fee`, every term a u64 (no wrap);
- both output commitments are stamped with the spend's epoch, the change to the spender's own key (the OLD circuit's rule: the circuit labelled the change; since Story 24.7a neither slot is bound, and the wallet keeps the rule and chooses the slot, Story 22.3); `city < 65,536`;
- **each output's digest binds `epk || ciphertext || tag`, 73 B** (D-234 section 2), packed into three 31-byte words under `TAG_CIPHERTEXT` with the blob length hashed in.

It does **not** prove (the node must check): `root` is in the recent-root window, `epoch` is the block's, `k` is the frozen table's entry for `age`, `fee` meets the
per-byte floor, the nullifier is unspent, each digest is the digest of the bytes the transaction carries. It does **not** prove the encryption (D-17: a hash is bound).
**It claims no soundness and no zero knowledge**: that is Story 14.10's attack.

### The public inputs, in the order of the proof's binding (`payment.Circuit`; `TestPublicInputsOrder` pins it)

`1 root, 2 nullifier, 3 out_recipient, 4 out_change (the OLD circuit's names: the new circuit's are `out0` and `out1`, two slots with no roles, Story 22.3), 5 epoch, 6 age, 7 k, 8 city, 9 fee, 10 owed, 11 ct_recipient, 12 ct_change`.

That is D-234 section 2's wire order for the fields the wire carries, with `k` (the node derives it from `age` and the frozen table; it is not on the wire) directly
after `age`, and the two digests (the node derives them from `epk || ciphertext || tag`) last. Story 14.5 builds the node's public-input vector in exactly this order.
The live Noir circuit's order is different (`root, epoch, k, age, ...`); parity is by NAME. Each input, changed alone, breaks verification
(`keys.TestProofVerifiesAndBindsEveryPublicInput`).

## Story 14.7: the OLD TWO-input circuit (`payment2/` until Story 24.7a P2 replaced it), a separate circuit on its own key. Dated record

D-234 section 3: a holder whose notes have fragmented can spend **two notes of one key in one payment**; a **separate 2-in-2-out circuit on its own key, no padding input**, used only
when one note cannot pay (the wallet's rule: `wallet/src/plonk_pay.rs` `build_payment_plonk`). `[CANDIDATE]`, nothing clears I-9, **not live** until the cutover (Story 14.8).
The one-input circuit, its 778 B layout and its key **did not change** at the time (`keys.TestOneInputKeysAreUnchanged`: pk `7cf27f97...e00f`, vk `0d7f428a...5ec4`; history: the test is `TestOneInputKeysArePinned` since Story 24.7a, whose cutover moved every pin).

- **One shared per-input function.** Ownership, tree membership, nullifier, age and demurrage are `payment.SpendChecks` (`payment/spend.go`), called once by the one-input circuit and twice
  by the two-input one, so the 150 one-input cases (and the 74 one-input mutants) test the per-input rules of both. There is no live two-input Noir circuit, so Noir is not an oracle
  here: the new cases (`testdata/cases2.json`, 80+ of them) come from Rust (`vectors/src/two.rs`, `agc-poseidon2` and `reference/phase1-math`), never Go.
- **Layout, 822 B** (310 B before the 512 B proof): root 32, nullifier_a 32, nullifier_b 32, recipient's commitment 32, change commitment 32, epoch 4, (age 2, city 2, owed 8) x 2, fee 8,
  one `epk` 32, two ciphertexts 80, two tags 2, proof 512. Byte 0 is the top byte of `root`. Integers little-endian, field elements big-endian, each digest binds `epk || ciphertext || tag`
  (73 B). No byte of the 778 B layout changed.
- **17 public inputs, in order:** `1 root, 2 nullifier_a, 3 nullifier_b, 4 out_recipient, 5 out_change, 6 epoch, 7 age_a, 8 k_a, 9 city_a, 10 owed_a, 11 age_b, 12 k_b, 13 city_b, 14 owed_b,
  15 fee, 16 ct_recipient, 17 ct_change` (the OLD circuit's names, as above: today's are `out0`, `out1`, `ct0`, `ct1`; `TestPublicInputsOrder` pins it; each input, changed alone, breaks verification).
- **What it adds to the per-input rules:** the two inputs are two notes (the nullifiers differ and the leaf indices differ: a constraint, not a wallet convention, and not only the node's
  repeated-nullifier rule); value is conserved over both (`amount_a + amount_b = v + change + owed_a + owed_b + fee`, every term a u64, so no wrap); each input has its OWN age, k, city
  and owed (public). Both inputs are under ONE root and belong to ONE key (`Sk`).
- **Size:** 82,349 constraints + 17 public, a **2^17** domain, **131,075 powers of tau** (the builder refuses any other number). `vk` 34,344 B, `pk` 8,423,056 B. Keys: pk `ba88935a...9d03`,
  vk `b2ed8dff...7f8d`, identical across two processes (`results/setup2.txt`); pins `PLONK2_PK_SHA256`, `PLONK2_VK_SHA256`.
- **Measured, this server** (`results/measure2.txt`): prove **8.0 s at 1 thread, 2.4 s at 4, 2.9-3.3 s at 12**; verify 1.2-1.6 ms. The phone figure is Story 3.6's.
- **Mutation suite** (`mutants2.py`, removed by Story 24.7a P2; ~1.5 minutes): 101 mutants, 96 killed, 5 expected survivors explained (the runner's control, two `owed` range checks that are each equivalent by conservation when removed ALONE (removing BOTH is unsound and is a killed mutant, `TestAttackOwedSplitIsRefused`), `k <= 2^65`, and
  **the leaf-index distinctness**: both inputs are under one root, so equal indices with different notes need a hash collision, and with one note the nullifier distinctness already refuses it, so
  no witness separates the index check from the tree and the nullifier checks; it is kept as a two-gate earlier refusal. Heiko to confirm). `results/mutants2.txt` (a dated record). **A passing mutation suite is evidence
  about the TESTS, not about soundness.**
- **Cross-wiring is the class** (a tuple applied to the wrong input): input B built from input A's amount, stamp, age, k, owed, nullifier, index or path are each a killed mutant; so are
  the swapped tuples, owed and ages cases.

## Story 17.26: the `k` lookup (`payment/klookup.go`), built here and used by the circuits since Story 24.7a P2

The frozen `k` table as a depth-13 Merkle tree whose root is a circuit constant, and the gadget that looks `k(age)` up with 13 bits of the age as the path (`REGISTRY.md` section 8). `[CANDIDATE]`; the gadget was measured on the OLD circuits plus one lookup per input (**57,564 of 65,536** and **105,398 of 131,072**, `results/klookup-budget.txt`, a dated record), and the running circuits are the new statement's (below). The new source files in `payment/` move `AGC_PROVER_SHA256` (`results/klookup-prover-pin.txt`): after the cutover completes, run `cmd/agc_prover/install.sh`, or the wallet refuses the old prover. The nine `k lookup` mutants (each required to go red in a named test; `results/klookup-mutants.txt` is the dated record of the old suite) now live in `mutants_v2.py` and `mutants2_v2.py`; the root test rebuilds the whole tree as constraints (about 25 s a run), so the suites take much longer than the figure further below. `testdata/klookup.json` and `payment/kroot_gen.go` are written by `vectors/` (`jsonk`, `kroot`).

## Story 17.26a: the new circuits, written beside the old ones, and since Story 24.7a P2 the circuits of `payment/` and `payment2/`

`[CANDIDATE]`. **Story 24.7a P2 (2026-12-08) moved them onto the running names**; no key is yet made from them, and `vk/`, the pins, `cmd/agc_prover`, the node, the wallet and the genesis are unchanged until the later phases of the same story. The statement is `REGISTRY.md` section 9. Public inputs: **10** and **13**.

- **Size** (`TestStory1726aBudgets`, the dated record `results/payment-v2-budget.txt`): **57,872** constraints + 10 of 65,536; **106,454** + 13 of 131,072. Same domains and powers of tau as the old circuits; no commitment (`Compile()` refuses one). Story 24.7a P2's gate: the moved files differ from Story 17.26a's only in their package clauses, the fold below, and the names listed in the story's change log.
- **One copy (the fold).** Story 17.26a held `payment_v2` beside the old `payment` and COPIED what `payment` did not export. Story 24.7a P2 folded them: `payment/` is the new one-input circuit with ONE copy of the sponge, the tree walk, the demurrage check, the constants (`constants_gen.go`, written only by `gen_constants.py`) and §8's gadget; `payment2/` imports it and calls `payment.SpendChecks` twice. The nine exported names (`Bits`, `CityBits`, `CtLen`, `HashNote`, `HashPK`, `KLookup`, `KTreeDepth`, `NoCommitments`, `TreeDepth`) are kept.
- **Vectors:** `vectors/src/cases.rs` writes `testdata/cases.json` (141 cases, `json`) and `testdata/cases2.json` (165, `json2`); 35 and 70 of them are Story 24.7c's `freed_` attack cases. An attack case carries `forge`: what a freed wire would have to hold. The real circuits have no such wire; the mutation suites make one. The old generators (`main.rs`'s cases and `two.rs`) and the old files' contents were removed, and `jsonv2`/`json2v2` are now `json`/`json2`.
- **Mutants:** `mutants_v2.py` (one input) and `mutants2_v2.py` (two), on `mutants.py`, which is now the shared runner only (the old suite and `mutants2.py` were removed). An assertion is removed by turning it into a product, so no wire goes unconstrained and a "kill" by gnark refusing to compile is reported as a problem. The freed-`r`, freed-age, freed-`k`, crossed-`r` and crossed-lookup mutants are permissive (every honest case stays green) and must be red in their attack tests alone. After the move (Story 24.7a P2, 2026-12-08): **121 of 125** killed with 4 expected survivors (one input: the 116 of Story 24.7c plus the nine `k lookup` mutants of the removed suite; the same four survivors), **143 of 151** with 8 (two: the same eight survivors; two more mutants than the 24.7c record because P1 (DW-2134) added the `sk` and `epoch` freed-wire mutants per input at the two-input circuit's call sites). Each survivor is explained in the script. `results/payment-v2-mutants.txt` is the record of the run before the move (112 of 116 and 141 of 149).
- **Why the `Owed` and `City` range-check survivors are covered outside the circuit too (Story 24.7a P7b; Jawad's read).** `Owed` (and `City`) are PUBLIC inputs. The wire carries `owed` as a u64 and `city` as a u16, and the node builds the words the verifier is given with `from_u64` (`PaymentTransaction::statement_words`, `TwoInputPayment::statement_words`): the verifier's `owed` is below 2^64 and its `city` below 2^16 whatever the proof says, and a prover chooses neither. So the survivor "range check on Owed removed" is equivalent twice over: by conservation inside the circuit (above) and by the encoding of the statement outside it; a circuit's own check is what a verifier with another encoder would rely on. `K` is not a public input, so the wire says nothing of it: its survivor is covered by the circuit alone (the lookup pins `K` to an entry of the frozen table, and the deficit bound holds it at 2^64 by constraints). Heiko to confirm.
- **The multi-site wires (Story 24.7c, D-909; DW-1886, DW-1896).** `mutants_v2.py` holds the wire table (`wire_table()`): the wires of both circuits and the places that read them, with, for a wire read twice, one **freed-wire mutant** per read (that read alone takes a hint that is honest by default) and the **attack case** only it accepts: `pk` per input (a thief's `sk`, the victim's note in the tree), `sk` and the commitment in the nullifier, the stamp and the epoch in the age equation, amount and owed between the demurrage check and conservation, the output stamps, the values, the fee, the six reads inside a level of each tree walk, and for two inputs the root, the nullifiers and the indices. `--check-table` (run by `check.sh`) fails if a wire gains a read, or a row loses its mutant or case; the reads with no mutant carry their reason in the table. It is a text count, with limits: it reads `Define`, `SpendChecks`, `merkleRoot`, `owedHolds` and `kRootFrom` only (not `KLookup`'s body, the hash gadgets or a new helper), in `Define` counts the circuit's own fields and `pk` alone, and skips range checks, hint calls, `return` lines and loop headers. **The exact-set rule:** a new attack mutant's red subtests (`TestStory247cEveryFreedWireIsRefused/<case>`) must be exactly its own listed cases. Two things are not separable by any witness and are listed: the index distinctness alone and the two reads of the age inside the `k` walk. Heiko to confirm.
- **Real proofs (Story 24.7c, then 24.7a T3).** `cmd/agc-prove-v2 -out DIR` proves each circuit with trailer flag 0 and 1 (`DIR` must be outside the repository). **Since Story 24.7a P3 it proves under the REAL pinned keys** (`$AGC_PLONK_DIR`, default `~/.agc-plonk`: each `.pk` and `.vk` is read once and held to its pin in `toolchain/pins.env` and to the committed `vk/` file); `-throwaway` keeps Story 24.7c's mode (a public toxic seed: not a key, verifies nothing real). `TestStory247aRealProofsVerifyUnderTheRealKeys` is its test. The Rust verifier's half reads the committed corpora, which hold real proofs under the real keys: `plonk-verifier/tests/story_24_7a_real_keys.rs` (flag 0 and 1 verified, every public input flipped refused, a proof of one circuit refused under the other's key). `results/payment-v2-prove.txt` is the throwaway-setup record.
- **Not done:** Heiko's under-constraint read (with the written confirmation that nothing else rests on the removed change binding, `REGISTRY.md` section 6) and Jawad's attack.

## Story 18.20: every constraint is shown to bite, every honest payment to prove (D-831)

`[CANDIDATE]`: test tooling and records only, no circuit, key or pin moved; nothing here clears I-9. **Built in the no-test window of 2026-12-09: every run is OWED** (an internal planning record (not published)), and the figures below are what the code is written to show, not results.

- **The census of assertions (criterion 1).** `testdata/assertions.json` has one row per `why:`-tagged line: 29 for one input (`payment/*.go`), 36 for two (`payment2/*.go` and `payment/*.go` but its `circuit.go`). Each row names its removal mutant and the refuse cases or named tests it turns red. `mutants_v2.py --check-census` / `mutants2_v2.py --check-census` (in `check.sh`) and `TestStory1820TheAssertionCensus` fail on an assertion line with no tag, a tag with no row, a row whose mutant, case or test does not exist, or a case that is not `refuse`. The run writes `testnet/results/story-18-20/assertions-{one,two}.tsv`.
- **The survivors (criterion 1b).** Each mutant that survived alone is SETTLED by a pair mutant that removes it with the check that masks it, killed by name (`PAIRED` in the runner, with its argument). The equal leaf indices stay listed as not separable by any witness (`NOT_SEPARABLE`). Since the census notices any removed tagged line, those mutants now die by name in `TestStory1820TheAssertionCensus`, structurally, and the expected survivors are the no-op control alone (DW-2237, for Heiko).
- **The hints (criterion 2).** `TestStory1820TheHintCensus` pins the hint multiset of each compiled circuit: `nBits` 101 and `remainderHint` 1 (one input), 110 and 2 (two), and no `InvZeroHint` (`AssertIsDifferent` compiles to an inverse constraint). `TestStory1820EveryHintKindRefusesADishonestAnswer` overrides `nBits` at every width (8, 13, 16, 32, 40, 64, 65, 128) with a non-boolean compensated bit, the bits of v + 1, too few and too many bits, and the remainder with one outside 64 bits; each is `UnsatisfiedConstraintError`, the honest answer the control. `SubstituteRemainderHint` has no caller outside `_test.go` (a grep test).
- **Joint freedom (criterion 3).** `TestStory1820TheSingleWireSweepOnTheEdgeCases` sweeps every wire of at least 20 valid cases (and the generator's first 20 edges when `AGC_GEN_BIN` is set): the free set stays `City` and `CityA`, `CityB`. `TestStory1820TheJointFreedomIsTheCommittedList` tries compensating pairs (d, -c·d); every accepted change must be in `testdata/freedom.json` with its reason (both pair lists are empty). The default mode is a documented subset of coefficients and tree levels; `AGC_FREEDOM_FULL=1` runs the whole search.
- **The cheating prover (criterion 4).** `results/cheating-prover.sh` copies the module to a scratch directory, applies `results/cheating-prover.patch` to the COPY's gnark (the solver goes on past an unsatisfied constraint; the quotient's remainder is dropped), builds `cmd/agc-cheat` with `-tags agc_cheat` there (the untagged build refuses to start) and forces a proof of every row of `testdata/cheat_expect.json` under the real pinned keys. gnark's unpatched `Verify` (`agc-plonk-oracle verify`) and the Rust verifier (`plonk-verifier/tests/story_18_20_cheating.rs`) must refuse every forced proof, the control first. The repository's vendored tree is checked against `PLONK_VENDOR_TREE_SHA256` before and after.
- **Completeness (criterion 5).** `vectors` gains `gen one|two --seed N --count M [--edges-only]` (one witness per line, the edge statements first, as data; `gen --self-check`). `TestStory1820CompletenessOverTheDomainThroughTheSolver` streams 100,000 statements per circuit through the solver when `AGC_GEN_BIN` is set (it skips otherwise, DW-2236). `plonk-verifier/tests/story_18_20_honest.rs` proves at least 2,000 and 500 through the installed `agc_prover`, and `wallet/tests/story_18_20.rs` proves 200 and 50 through the wallet, the fee at the floor included.
- **The reader (criterion 6).** `cmd/agc_prover`'s witness reader is strict since Story 18.22 (D-915 Q2, DW-2235): every number is `0x` and 64 lower-case hex digits or decimal with no leading zero, below p, and a repeated key (in any case) is refused, each as `witness_malformed`; its tests pin that, and a missing or unknown `-circuit` as usage from the built binary (DW-828).
- **The corpora (criterion 8).** Each of the four corpora opens with `# provenance: maker=… maker_sha256=… agc_prover_pin=… vk_sha256=… commit=… zk=statistical`; `story_18_20_the_corpora_name_the_prover_that_made_them` holds it to `toolchain/pins.env`. The regeneration is owed, and the test fails until it lands.
- **Records:** `testnet/results/story-18-20/` (its README says which command writes which file) and `results/story-18-20/recount.py`.

## Layout of the directory

| Path | What |
|---|---|
| `cmd/agc-prove-v2/` | **Story 24.7c, real keys since 24.7a:** the prove harness (above) |
| `payment2/` | the two-input circuit (10 -> 13 public inputs), its vector reader and tests (`cases_test.go`, `freed_test.go`, `statement_test.go`, `budget_test.go`, `nocommit_test.go`) |
| `payment/` | The one-input circuit (`circuit.go`), the per-input function both circuits share (`spend.go`), the hash as constraints (`hash.go`), the parameters (`params.go`), the vector reader (`assign.go`), `Compile()` which REFUSES a commitment (`compile.go`), §8's `k` lookup (`klookup.go`, `klookup_hash.go`, `kroot_gen.go`), the generated constants (`constants_gen.go`) and the tests |
| `srs/` | The loader of Aztec's Ignition points: pin, curve, subgroup, powers, layout, **refusals by name** (`srs.go` has the file layout, written down) |
| `keys/` | `Build`: circuit + checked setup -> `ccs`, `pk`, `vk`, deterministically. **Story 14.8a:** `TestBothCompiledInKeysAreRebuiltToTheirPinsAndTheCommittedFiles` rebuilds both keys and holds each equal to its pin and to the committed file |
| `vk/agc_payment.vk`, `vk/agc_payment2.vk` (and `.sha256`) | **The two verification keys the node compiles in** (public data; no pk, no SRS is committed): the one-input key (Story 14.8, `PLONK_VK_SHA256` = `f23f200e…ae2f`, the first list) and, ⭐ **Story 14.8a (D-234 §3, D-813), the two-input key** (`PLONK2_VK_SHA256` = `bb483429…f709`, the sixth list: `GENESIS_VK_TWO_INPUT`), copied from a pinned `agc-plonk setup` run, never hand-made. ⭐ **Both keys are the pair-key circuits' since Story 24.7a P3 (2026-12-08; the old `0d7f428a…5ec4` and `b2ed8dff…7f8d` are history): `results/setup-24-7a.txt`.** Each is a genesis input (`artifact.verification_key*.sha256`) |
| `cmd/agc-plonk/` | `setup`, `measure`, `verdicts` |
| `cmd/agc_prover/` | **Story 14.6: the wallet's pinned prover** (witness on stdin only, 512 B proof + 10 or 13 public inputs on stdout, errors by fixed name; `build.sh` builds it reproducibly, `install.sh` makes it and the two keys and checks them against `toolchain/pins.env`). Never committed, never imported by the node. See `wallet/src/plonk_prover.rs` |
| `cmd/agc-plonk-oracle/` | **Story 14.5's test oracle** (never imported by anything; never in a node build): `corpus` makes honest proofs and asks gnark's `Verify` for its verdict on every bit flip and variant, for the Rust verifier in `plonk-verifier/` |
| `vectors/` | **Rust**: every hash, root, nullifier, digest and `owed` the Go tests use, and the cases of both circuits (`json`, `json2`; `kroot`, `jsonk` for §8) |
| `testdata/cases.json`, `testdata/cases2.json` | the Rust bin's output (`json`, `json2`), committed (a Rust test fails if either is stale) |
| `vendor/` | gnark v0.16.4, gnark-crypto v0.22.0 and their dependencies, committed; builds with `-mod=vendor` and no network |
| `gen_constants.py` | writes `payment/constants_gen.go` from `poseidon2/src/constants.rs` (the only way the constants get there) |
| `mutants.py`, `mutants_v2.py`, `mutants2_v2.py`, `check.sh` | the shared mutation runner, the two suites (one-input; two-input) and the whole check (`parity.py` was removed in Story 14.8 with its oracle; the old suites `mutants.py` and `mutants2.py` held by Story 24.7a P2 are removed, the runner is what is left of the first) |
| `REGISTRY.md` | the domain-tag registry, the note tree, the known answers, carried over from the removed `circuits/payment/README.md` section 3 |
| `results/` | `parity.txt`, `setup.txt`, `measure.txt`, and (Story 14.7, the two-input circuit) `setup2.txt`, `measure2.txt`, `mutants2.txt` (dated records of runs), and (Story 16.11) `reproduce-20261114.txt` with its script `reproduce.sh`, and (Story 17.26a) `payment-v2-budget.txt`, `payment-v2-mutants.txt`, and (Story 24.7c) `payment-v2-prove.txt` (dated records; the file names keep "v2") |

## Pins (`toolchain/pins.env`, checked by `toolchain/check.sh`)

`GO_VERSION=1.26.8` (+ tarball and binary sha256; installed at `~/toolchains/go`, not in the repo), `GNARK_VERSION=v0.16.4`, `GNARK_CRYPTO_VERSION=v0.22.0` (checked in
`go.mod` AND in `vendor/modules.txt`), `PLONK_VENDOR_TREE_SHA256` (the vendored tree: one digest of every file in `vendor/`, defined in `pins.env`; Story 16.11), `BN254_CRS_SHA256` (the G1 file, existing) and the new **`BN254_G2_SHA256=01797bfc...c32f`** (the 128 B G2 file; observed equal on this
server and the main machine, fetched from `crs.aztec.network`; **Heiko's check owns this pin**). The SRS files and every key are `.gitignore`d: keys are rebuilt and compared by sha256.

## The setup tool

```
export PATH=$HOME/toolchains/go/bin:$PATH GOTOOLCHAIN=local
cd circuits/plonk
go run -mod=vendor ./cmd/agc-plonk setup -out /some/scratch/dir      # ~16 s (2026-12-08); add `-circuit two` for the two-input keys (~18 s, agc_payment2.*); reads $AGC_CRS_DIR or ~/.bb-crs; writes agc_payment.{ccs,pk,vk} + SHA256SUMS
```

`srs.Load` checks, in order, and a refusal names the check (`srs.Error.Kind`): `G2Hash`, `G1Hash` (sha256 of the whole 256 MiB file against the pin), `G1Short`, `NotCanonical`
(a coordinate >= p: gnark-crypto's `SetBytes` would silently reduce it), `NotOnCurve`, `NotInSubgroup`, `FirstPoint` (not the generator), `G2Layout`, `Powers` (a random linear
combination pairing check that the 65,539 points are consecutive powers of ONE tau whose G2 image is in the G2 file). `Build` also refuses a circuit that needs any number of powers other
than `payment.Powers = 65,539` (growing the circuit is a decision, not a quiet change) and one whose constraint system carries a commitment.

**File layout, found once and now written down** (`srs/srs.go`): G1 is N points of 64 B `x || y`, big-endian, affine, not Montgomery, not compressed, point 0 the generator; G2 is
`[tau]G2` as `x.c0 || x.c1 || y.c0 || y.c1`, four 32-byte big-endian words (`c0 + c1*u`). All 24 orderings of the four words were tried against the pairing check; exactly one lies on
the twist (the spike's loader tried eight orders at every load; this one does not try).

**Determinism**: two runs in separate processes into clean directories give identical `ccs`, `pk` and `vk` (`keys.TestSetupIsDeterministic` in one process, `keys.TestStory247aTwoSetupsInTwoProcessesGiveEqualBytes` in two processes, and the two-process runs in
`results/setup-24-7a.txt`): one input `pk` sha256 `9649f53f...fd6d`, `vk` `f23f200e...ae2f`; two inputs `pk` `3680d1f4...297d`, `vk` `bb483429...f709` (Story 24.7a; the earlier `7cf27f97...e00f` / `0d7f428a...5ec4` are the removed circuit's). Nothing is seeded, sorted afterwards or time-dependent.

## Measured, this server (Intel i7-8700, 6 cores / 12 threads, 14 GB), `[MEASURED]` (`results/measure.txt`)

| | |
|---|---|
| constraints | **46,036** (+ 12 public) in a **2^16** domain; powers of tau used 65,539 (the old layout's spike: 48,312) |
| proof | **520 B** as gnark writes it = **512 B** + two 4-byte slice counts (a count of 6 claimed values, and a count of 0 for the Bsb22 commitments, which this circuit has none of); 9 compressed points + 7 scalars = 512 B |
| transaction | **778 B** = 266 B before the proof + 512 B (`TestLayoutIsD234`); the node's wire today is 6,920 B and is unchanged |
| `ccs` / `pk` / `vk` | 987,205 B / 4,228,752 B / 34,344 B (gnark's compressed serialisation) |
| prove, keys in memory | 1.2 s at 4 threads, 1.6 s at 12, **4.1 s at 1 thread** (key load 0.14-0.63 s on top) |
| verify, in process | 1.3-1.7 ms |

The spike's phone figures (Galaxy A36) were for the old layout; the circuit's size is within 5% of it, so they are indicative, not re-measured here (Story 3.6 and 14.11).

## Where the two circuits differed (the oracle scope of the one parity run; `results/parity.txt`, a dated record: `parity.py` and its oracle are removed)

Scope, as ruled at the start of the story: **(a)** every case of `circuits/payment/src/tests.nr` and of the 83 differential cases of `bench/plonk_spike` whose outcome does not depend on the
ciphertext digest runs through BOTH circuits (the live one via `nargo execute` on a Prover.toml in ITS layout: 88 B ciphertext, 32 B tag field, digests recomputed by Rust); **(b)** the cases
that depend on the digest (what `epk || ciphertext || tag` binds, 73 B, which the 88 B circuit cannot express) are checked against Rust vectors only; **(c)** every disagreement is named.

**Result: 135 oracle cases, 134 agree; 15 digest-dependent cases, all as Rust expects; all 61 `tests.nr` tests have a named counterpart.** The one disagreement:

1. **`m_v_wrap`** (a witness `v + p`): Noir refuses, the new circuit accepts. An INPUT-ENCODING difference, not a circuit one: `nargo` cannot parse a value >= 2^64 for a `u64`; gnark holds only
   field elements, and `v + p` IS the field element `v`, so the assignment is the honest one. A wallet must still hand the prover canonical values; the Rust verifier (Story 14.5) refuses
   non-canonical public inputs.

And two things the spike's parity file listed that no longer differ:

2. **`m_k_p1`, `m_k_m1`** (the spike: gnark refuses, Noir accepts). Neither circuit is stricter. The spike's `Rem` was a gnark *witness* that the mutation did not recompute; Noir computes `rem` by
   a hint. The new circuit uses a hint as well (`remainderHint`, mirroring `remainder_hint`), and both now accept: `owed` is still the minimum for `k +- 1` at that amount, and `k` is the node's
   check against the frozen table (README of `circuits/payment`). `docs/design.md` 4.1 says `owed` is the minimum for the PUBLIC `k`; the circuit does exactly that, so Noir's behaviour was the right one.
3. The spike's `g_rem_p1`, `g_rem_m1` corrupt a remainder *witness*; there is none now. `TestRemainderIsEnforcedByTheCircuitNotTheHint` instead substitutes a dishonest *hint* and shows the 64-bit
   range check on `rem` (not the hint) refuses a wrong `owed`.

## The OLD one-input mutation suite (`mutants.py` until Story 24.7a P2 removed it; a dated record, `results/mutants.txt`)

83 mutants: the nine `k lookup` mutants of Story 17.26 (above) and 74 on the circuit, where each breaks one thing in a scratch copy and requires the payment package's tests to fail: every range check, every assertion, every term of the conservation equation, the owed equation's
parts, the Merkle path's conventions and depth, the sponge (capacity, lanes, output lane, s-box, a round count, a round constant, the diagonal, `M_E`), every domain tag, the digest's parts and length,
the public-input order, a public input made private, and **a mutant that moves the range checks onto `std/rangecheck`, which is RED** (`TestNoCommitments` and `TestNoCommitmentImports`).
**80 killed; 3 expected survivors, explained in `mutants.py`:**

- the runner's own no-op control (it must survive);
- `range check on Owed removed`: **equivalent by conservation**, not "implied by the owed equation" (that wording was circular: without the range check the owed equation fixes `owed` only
  up to a field element). Here `amount = v + change + owed + fee` with every other term range-checked to 64 bits puts `owed` in `(-2^128, 2^64]`, where the owed equation cannot wrap and forces it non-negative, so dropping its check changes no accepted witness. The check
  (64 gates) is kept for parity with Noir's typed `u64`. The same argument is NOT available in the two-input circuit once both checks go (see `mutants2.py`: conservation bounds only the sum);
- `k <= 2^65` (weakening the deficit check from 65 bits): an **equivalent** mutant. `K` is range-checked to 128 bits, so `2^64 - k` is in `(-2^128, 2^64]`: a legal `k` gives a value that fits any width >= 65,
  an illegal one a negative, which is above `p - 2^128 > 2^253` and fits none. Any width from 65 to 253 behaves identically.

Three range checks are only caught because cases were written for them (each makes ONE relation hold modulo p with ONE variable negative, every commitment consistent): the `fee`, `v` and `change`
`..._wraps_modulo_p` cases, `age_wraps_modulo_p`, `stamp_wraps_modulo_p`, `epoch_above_u32`, `amount_2_pow_64_consistent`, `k_is_p_minus_1`, and `TestByteRange` (a "byte" of 256 that packs into the
same word as two legal bytes). **A passing mutation suite is evidence about the TESTS, not about soundness.**

## No Go computes consensus arithmetic

Every golden hash, root, nullifier, digest, `k` and `owed` is in `testdata/cases.json`, written by `vectors/` from `agc-poseidon2` (Story 14.3, itself proven equal to the pinned `bb` by a
100,000-input differential) and `reference/phase1-math` (the `KTable` and `owed`). The permutation's constants are generated from `poseidon2/src/constants.rs` and re-read from it by
`TestConstantsAreRusts`. `TestGoHasNoNativeHash` fails if any Go file declares a function that looks like a hash and does not express constraints; `TestNoCommitmentImports` fails on an import of
`std/rangecheck`, `std/commitments`, `std/hash/...` or Groth16. **What Go does compute:** the remainder *hint* (a witness-generation aid that nothing trusts: the circuit pins it), test mutations
(`+1`, byte folds), and the Rust-independent byte arithmetic of the layout. The circuit itself is, of course, the hash as constraints.

## Review brief (Heiko and Jawad)

Attack these first; each is a place this story is weakest.

1. **Under-constraint.** Read `payment/circuit.go` against `circuits/payment/src/main.nr` line by line. The three survivors above are the places the tests do NOT prove a constraint is needed: argue them or
   break them. Every `bits(...)` is a bit decomposition; check that `ToBinary(v, n)` in gnark v0.16.4 range-checks (it asserts the recomposition and each bit boolean) for n = 8, 16, 32, 40, 64, 65, 128.
2. **The hint.** `remainderHint` is untrusted by construction. A prover may substitute any hint: confirm that the only way to satisfy the equation with a wrong `owed` is a `rem` outside `[0, 2^64)`.
3. **Commitments.** `Compile()` refuses a constraint system with commitments; confirm `GetCommitments().CommitmentIndexes()` sees every kind gnark's scs builder can add (the negative control uses `std/rangecheck`).
4. **The setup.** `srs.Load`: is the random-combination powers check enough (it is sound except with probability about 2^-254, and does not prove the ceremony honest, which is Aztec's assumption, `design.md` 3.3)?
   The G2 pin is new; the layout is by pairing check, not by documentation.
   **The setup's files are traced to the ceremony (Story 16.11, DW-806, `results/reproduce-20261114.txt`)**: `bn254_g1.dat`'s first 131,075 points (both circuits' need) and `bn254_g2.dat` equal the sealed
   Ignition `transcript00.dat` as Aztec published it (`toolchain/trace_ignition.sh`: fetch, the transcript's own BLAKE2b checksum, `srs` `TestFilesAreTheCeremonysTranscript`), and the first 131,072 points
   equal the compressed second encoding (`TestG1MatchesTheCompressedFile`). **This shows our files ARE the ceremony's points; it does not show the ceremony was honest** (one honest participant of 176: Aztec's
   assumption, `docs/design.md` section 3.3). Without network: `toolchain/trace_ignition.sh DIR` needs only the one fetch (`curl` of the URL it prints), then runs offline.
   **`srs.Load` reads each file once** (the G1 digest is of the bytes parsed; `TestLoadOpensEachFileOnceAndParsesWhatItHashed` swaps the file under the open handle), and **no environment variable or flag chooses
   another `pins.env`** (`TestFindPinsIgnoresTheEnvironment`). The vendored tree is a named tree: `PLONK_VENDOR_TREE_SHA256` in `toolchain/pins.env`, checked by `toolchain/check.sh` and `TestVendorTreeMatchesPin`.
5. **Determinism across checkouts, caches and code paths (one CPU class so far).** Run on the server on 2026-11-14 (Story 16.11): `agc_prover` rebuilt from the tree twice, from a `git archive` copy at another path and with an
   empty `HOME` (empty Go build cache), and both circuits' keys twice each with the default (assembly) field code and with `-tags purego` (no assembly in the base-field `fp` code; the E2 tower package `bn254/internal/fptower` keeps its `.s` files under the tag): **all 20 digests equal their pins**
   (`results/reproduce-20261114.txt`; the procedure is `results/reproduce.sh`). ⚠️ **That machine is an i7-8700, the CPU model the pins were first taken on (no AVX-512), so this is NOT a second CPU class.**
   It shows the bytes do not depend on the checkout path, the build cache, or assembly versus pure-Go field arithmetic. **Still open (DW-805): a CPU with AVX-512** (the main machine's i5-1135G7:
   gnark-crypto's `fr` vector code has an AVX-512 path this CPU cannot run). Run `circuits/plonk/results/reproduce.sh` there from a clean checkout of the same commit and compare its twenty ROUTE lines; a `DIFF`
   means a pin per machine class, stated (the audit scope then names the binary it covers), or a build fix: the main machine's decision.
6. **gnark's `Prove` is not exercised for zero knowledge or blinding here** (Story 14.10). The proof's byte layout and legal-encoding set are Story 14.5's.
7. **The digest binds bytes, not meaning**: a ciphertext that does not decrypt to the note still verifies (D-17's accepted case; a test pins it).
8. `epk` is shared by both digests and range-checked once. If a later layout lets the two outputs carry different `epk`s, the digests must bind each.

## Re-run

```
export PATH=$HOME/toolchains/go/bin:$HOME/.cargo/bin:$PATH GOTOOLCHAIN=local
# (the transcript trace and the reproduction record: toolchain/trace_ignition.sh, circuits/plonk/results/reproduce.sh)
# prerequisites (the tests FAIL, naming the file, if absent): the Ignition files bn254_g1.dat (256 MiB) and bn254_g2.dat (128 B) in ~/.bb-crs (the directory name is historical) or $AGC_CRS_DIR; the G2 file must match its sha256 in toolchain/pins.env
circuits/plonk/check.sh            # constants, Rust vectors, go vet, go test -mod=vendor (offline): about a minute
circuits/plonk/check.sh --all      # + mutants_v2.py + mutants2_v2.py (the two suites; mutants.py is their runner)
```

To change the vectors: edit `vectors/src/cases.rs`, then `cd vectors && cargo run --release --locked -- json > ../testdata/cases.json` (and `json2 > ../testdata/cases2.json`). To change a pin: `toolchain/pins.env`, then `go mod vendor`,
and treat the circuit as unaudited again.
