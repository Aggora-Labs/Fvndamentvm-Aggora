# `bench/note_encryption/` — Story 1.6 (Q-C24, D-17, D-32): what a note's encryption costs, on the wire and in a wallet

**Findings: [`../../docs/note-encryption.md`](../../docs/note-encryption.md) §"Measured for AGC" and [D-32](../../docs/decisions/decision-record.md).**
This is how to re-run them. Nothing here is AGC code: it is the construction D-17 states, built so it can be measured.

⚠️ **`[CANDIDATE]`, research-grade, not reviewed by Heiko, I-9 stands.** D-17 fixes the scheme (Zcash's construction, Grumpkin, a 1-byte view tag
in a 32-byte reserved field, a hash-bound ciphertext, no memo). It does **not** fix the details a measurement needs, so this crate chooses them, and
they are stand-ins until Story 2.4 (the circuit) and Story 3.2 (the wallet) decide: the plaintext layout `value (8) || rseed (32)`; BLAKE2b as the KDF
and as the view-tag hash; `esk` and the commitment randomness derived from `rseed` (ZIP 212's shape); the note commitment itself, **a BLAKE2b stand-in
for the circuit's Poseidon2 `h4(pk, v, r, epoch)`**. Grumpkin's scalar multiplication is `ark-ec`'s, **variable-time**: a measurement, not a wallet.

⛔ **A wallet requirement this construction carries (Stories 3.2 and 3.3)** `[DERIVED]`: ChaCha20-Poly1305 is used with an **all-zero nonce**, which is
safe **only because the key is fresh for every note** (the KDF is over a fresh ECDH secret, and `esk` comes from `rseed`). So **`rseed` must be 32
fresh random bytes for every note, and never reused**: two notes with one `rseed` share `esk`, and to one recipient they share the key and the nonce. Reuse also repeats the note's commitment randomness (`note_r` comes from `rseed`), so two such notes of one value in one epoch have one commitment: they are linkable, and share one nullifier, so only one can ever be spent.
(This bench derives `rseed` deterministically, `src/block.rs`, so a re-run builds the same bytes; a wallet must not.)

## Re-run

```
toolchain/check.sh                                      # from the repo root: the pinned nargo, bb, rustc
cd bench/note_encryption
cargo test --release --locked                           # 46 tests: the size assertions, the matrix, the binding, the keys, the harness (§6)
cargo run --release --locked --bin note_encryption      # §1-§3. ~4 minutes: it builds a 92,592-output block first
bind/payment.sh                                         # §5. Story 2.4's circuit at CT_LEN = 88, in a scratch copy; minutes, most of it the first build
bind/bind.sh                                            # §5, the labelled alternative on archive/experiments/money-flow/noir/pay. ~3 seconds
python3 throughput.py                                   # design.md §9, recomputed; asserts it reproduces the old table first
                                                        # (--best-us / --sustained-us and --full-best-us / --full-sustained-us override the four measured µs)
./mutants.sh                                            # §6. ~90-100 seconds: 13 deliberate breakages, each must fail a test
```

`--quick` shrinks the block to 2,000 outputs (~10 s). `--outputs N`, `--scan-reps N`, `--build-threads N`, `--settle SECONDS`, `--trace` (one line a rep) are the other
knobs (after cargo's `--`); a flag that is present but has no value or an unparsable one, an unknown flag, a flag given twice and a zero `--outputs`,
`--scan-reps` or `--build-threads` exit with status 2.

**Recorded** (`results/`, never edited after the fact):
[`2026-09-27.txt`](results/2026-09-27.txt) the first full run: tests, the 92,592-output block (4 paired reps), `bind.sh`, `throughput.py`;
[`2026-09-27-quick-60reps.txt`](results/2026-09-27-quick-60reps.txt) `--quick --scan-reps 60 --trace`, the source of the best-case scan cost;
[`2026-09-27-after-review.txt`](results/2026-09-27-after-review.txt) the tests, `bind.sh`, `throughput.py` and `mutants.sh` after the review patches;
[`2026-09-27-review-pass-2.txt`](results/2026-09-27-review-pass-2.txt) the 43 tests and `mutants.sh` after review pass 2;
[`2026-09-27-payment-ct88.txt`](results/2026-09-27-payment-ct88.txt) `bind/payment.sh` (review pass 2): Story 2.4's `spends.rs` and `measure` on `circuits/payment` at `CT_LEN` = 88;
[`2026-09-27-review-pass-3.txt`](results/2026-09-27-review-pass-3.txt) the tests, `mutants.sh` and `bind/payment.sh` after review pass 3's patches (the stricter mutant judge, the whole-state check).
[`2026-09-27-followup-review.txt`](results/2026-09-27-followup-review.txt) the tests (46), `mutants.sh`, `bind/bind.sh` and `bind/payment.sh` after the follow-up review's patches (the toolchain-pin refusal, the non-proof total read from `measure`), and the `throughput.py` figures that moved when every tag-path download counts the ~1/256 ciphertexts.
⚠️ In every record of `bind/payment.sh`, `measure`'s lines still say `CT_LEN ... [OPEN - Story 1.6: a placeholder, D-17's ceiling]` at 88: that label is hard-coded in Story 2.4's harness, whose owner updates it with the constant.
⚠️ **Noted 2026-09-27 (review pass 2), and the file is not edited:** the command line recorded at the head of the run section of `2026-09-27.txt`
(`cargo run --release --locked --bin note_encryption --scan-reps 4 --trace`) lacks the `--` separator. As printed, cargo would take `--scan-reps`
as its own flag and refuse it, so the run must have been `cargo run --release --locked --bin note_encryption -- --scan-reps 4 --trace`.
⚠️ **`2026-09-27.txt` was printed by the harness before the review patches.** Its `median` lines are the *upper* middle value for an even count (the harness
returned `v[n/2]`), so its "median of 4 paired reps: 1.1%" is not the median; §3 gives the corrected figures. Its banner's "rustc 1.95" was the declared minimum,
not the compiler (rustc 1.95.0 built it). Nothing else in it changed: the timings are of the same scan code.

**Bytes reproduce exactly. Times reproduce only as ranges (§3):** this laptop is shared and has two speeds. Never point a second checkout at this `target/`
(cargo reuses artifacts by workspace-relative path and mtime and will silently link the other tree's crate; this happened once during this story, and a clean
rebuild showed it; `mutants.sh` builds in a target dir of its own for that reason).

**Machine** `[MEASURED]`: Intel i5-1135G7 (4 cores / 8 threads, `powersave` governor), 15 GB, no GPU, **shared with a running VM, a browser and other Claude
sessions** (load average 1.4-2.6 at the start of the recorded run). `rustc 1.95.0`, `nargo 1.0.0-beta.22`, `bb 5.0.0-nightly.20260522` (`toolchain/pins.env`).
Crates, exact: `zcash_note_encryption 0.5.0`, `ark-grumpkin / ark-ec / ark-ff / ark-serialize 0.5.0`, `chacha20poly1305 0.10.1`, `blake2b_simd 1.0.5`,
`curve25519-dalek 4.1.3` (control only). Release profile, no `target-cpu`, no assembly.

## 1. Bytes per output — `[MEASURED]`, `len()` of a real encrypted output (`tests/sizes.rs` asserts each)

| part | bytes | what it is |
|---|---|---|
| note commitment | 32 | one BN254 field element; **already in the transaction** before this story |
| ephemeral key `epk` | 32 | one compressed Grumpkin point (x, and the sign of y in a spare bit) |
| tag field | 32 | **byte 0 the view tag**, 31 reserved (zero here). D-17 |
| note ciphertext | **56** | 40 B plaintext (`value` 8, `rseed` 32) + 16 B Poly1305 tag. **No memo, no version byte, no diversifier** |
| **note encryption, added** | **120** | `epk` + tag field + ciphertext |
| **the whole output record** | **152** | |

Zcash's Sapling output ciphertext is 580 B; 512 of them are the memo. `zcash_note_encryption` **0.5.0** (released 2026-09-15, twelve days before this run) carries its sizes as associated
types of `Domain` (`NotePlaintextBytes = NoteBytesData<40>`), which is what lets AGC drop the memo; its CHANGELOG records the removal of the fixed
`COMPACT_NOTE_SIZE`, `NOTE_PLAINTEXT_SIZE` and `ENC_CIPHERTEXT_SIZE` constants of the 0.4 line. D-17's "under 100 bytes" holds for `epk` +
ciphertext (88 B); **it did not count the tag field D-17 itself reserves, so an output's encryption is 120 B.**

## 2. One output, stage by stage — `[MEASURED]`, microseconds per output not ours (median of 7 rounds x 1,000 calls; best in brackets)

| stage | µs | |
|---|---|---|
| decode `epk` (one square root in Grumpkin's base field) | 14.3 (14.1) | 11% |
| **ECDH: one variable-base scalar multiplication** + normalise | **114.2 (111.5)** | **89%** |
| view tag (one BLAKE2b, one byte kept) | 0.16 | 0.1% |
| KDF (BLAKE2b) | 0.18 | 0.1% |
| **an output that is not ours, view-tag path** (decode + ECDH + tag) | **128.7** | |
| a **matching** output, the whole `try_note_decryption` | 257.4 (252.6) | a second scalar multiplication: the crate re-derives `epk` from `rseed` (ZIP 212) |

**The view tag is a hash of the ECDH shared secret, so it cannot exist until the ECDH has run.** Everything the tag lets a wallet skip (KDF, the AEAD, the
commitment check) is under 1% of what it already paid. That is the finding; §3 measures it end to end.

## 3. Scanning one block, one thread — `[MEASURED]`

A block of **92,592 outputs** (46,296 transactions x 2: the 1B-wallet block of `design.md` §9), 8 of them ours, built deterministically (`src/block.rs`), 14.1 MB.
The two modes alternate rep by rep, **the view-tag scan first and the full trial decryption second in every pair** (see the limitation below). Every run found
exactly our 8 notes. Recorded in `results/2026-09-27.txt`, 4 paired reps, µs an output:

| rep | view-tag path | full trial decryption | the tag "saved" |
|---|---|---|---|
| 0 | 143.6 | 190.3 | **24.5%** (an artifact, below) |
| 1 | 184.2 | 186.9 | 1.4% |
| 2 | 185.0 | 187.1 | 1.1% |
| 3 | 186.2 | 186.6 | 0.2% |

- **The tag's saving is about 1%: 0.2-1.4% in the three settled reps, and a true median of about 1.3% over all four** (the mean of 1.1% and 1.4%; the recorded
  run printed **1.1%**, the upper of the two middle values, by the `median()` bug above). Percentages here are computed from the printed µs.
- **Rep 0's 24.5% is the harness, not the tag.** The tag scan always runs first in a pair, and this machine is fast for its first ~10 s of a scan and then settles
  slower (below): rep 0's tag scan ran in the burst and its full-trial scan after it. **A known limitation of the harness, stated and not changed** (the order is
  fixed so that a re-run is comparable with the recorded one); read reps 1 onward.
- **The 60-pair run** (`results/2026-09-27-quick-60reps.txt`, a 2,000-output block, 60 paired reps): median saving **-0.9%**, mean +0.4%, single reps from -13.8% to
  +36.5% (the extremes sit where the machine changes speed: reps 3, 11, 14, 15, 23, 24, 50), the tag scan faster in 23 of 60 pairs. Two other 60-rep and 2-rep runs
  during the story, not recorded, gave -0.4% and -0.2%.
- **So: no measurable saving, within a few percent either way.** Not "between -0.4% and +2% in every run": the recorded runs are -0.9% (60 pairs), +1.3% (4 pairs)
  and 24.5% in one rep with a cause.

| whole 92,592-output block | best rep | median (settled reps 1-3) |
|---|---|---|
| view-tag path | 13.29 s (143.6 µs) — rep 0, in the burst | **17.13 s** (185.0 µs) |
| full trial decryption | 17.28 s (186.6 µs) | 17.31 s (186.9 µs) |

**Two speeds, and how the figures below relate.** Short scans and the stage costs (§2) run at **125-129 µs** an output; a scan that has run ~10 s settles at
**~185 µs** (`results/2026-09-27-quick-60reps.txt`: 12 of the 60 reps ran below 140 µs, 45 at or above 170; median 184.9 µs; best 126.7 µs tag, 126.0 µs full trial).
It is the machine's sustained state under its usual background load, **not the block size or the code.** `throughput.py` carries **126.7 µs (best, that file's fastest
tag rep) and 185.0 µs (sustained, the median of the block run's settled reps)**; its first draft used 127.4 µs from a 60-rep run that was not saved, and the recorded
one wins. **"13.3 s at best" and "11.7-17.1 s" are different things:** 13.29 s is the fastest whole-block rep actually recorded (rep 0, 143.6 µs an output, partway
between the two speeds); **11.7 s is 92,592 x 126.7 µs, the burst rate applied to a whole block, which no whole-block run reached**; 17.1 s is the settled whole-block
median. A phone throttles too, and is neither.

| at | outputs a block | CPU a block, tag path | of a core | core-minutes a day, with the tag (without) | download a day, with the tag (without) |
|---|---|---|---|---|---|
| 1M wallets | 92 | 0.01-0.02 s | 0.0% | 0.1-0.2 (0.1-0.2) | 2.2 MB (5.8 MB) |
| 10M | 926 | 0.12-0.17 s | 0.1% | 1.4-2.1 (1.4-2.1) | 22 MB (59 MB) |
| 100M | 9,260 | 1.2-1.7 s | 1.0-1.4% | 14-21 (14-21) | 222 MB (587 MB) |
| **1B** | **92,592** | **11.7-17.1 s** | **9.8-14.3%** | **141-206 = 2.3-3.4 h (140-208 = 2.3-3.5 h)** | **2.21 GB (5.87 GB)** |

`[DERIVED]` by `throughput.py` from the measured µs and `design.md` §9's block rate (2 outputs a transaction; the coinbase and city-payout outputs of a block are not
counted). "Without the tag" is full trial decryption at 126.0-186.9 µs. **The tag saves DOWNLOAD, not CPU:** with it a wallet fetches the 32-byte `epk` and the tag
byte of every output (33 B) and the 56-byte ciphertext of the ~1/256 that pass; without it, `epk` and ciphertext of every output (88 B): **2.6x less to download,
~1% less CPU.** Neither counts the 32-byte commitment a wallet needs to keep its own Merkle paths, which both modes need. **D-17 derived ~96 MB and ~2 minutes a day
with the tag and ~7.6 GB and ~3.7 hours without it** at 1B wallets; it assumed the tag skips the elliptic-curve work, and the tag needs the ECDH first.

📐 **Dated note, 2026-11-28 (Story 22.6, D-836) `[CANDIDATE]`:** the download saving measured here is for a wallet that fetches a ciphertext only for
the tag survivors. AGC's wallet has fetched every ciphertext of every scanned block that has one since Story 16.9, so it
does not get that saving (`docs/design.md` §9, "What a wallet asks a node"). The figures stay as measured.

## 4. Two controls — what the ECDH costs elsewhere

- **X25519** (`curve25519-dalek 4.1.3`, constant-time ladder, no decode step; **not AGC**): **47.5 µs (47.2)** an ECDH against Grumpkin's 128.7 for decode + ECDH:
  **2.7x** (2.59x in the 60-rep file). `[MEASURED]` ⚠️ **The ratio compares two implementations as much as two curves:** hand-optimised, constant-time `curve25519-dalek`
  against generic, variable-time `ark-ec`, so implementation quality is part of the 2.7x. A different curve is not what D-17 chose; this prices the alternative only.
- **Assembly** (`--features asm`, `RUSTFLAGS="-C target-feature=+bmi2,+adx"`, ark-ff's x86-64 field multiplication): **0.75-0.81x** the time in two paired runs
  taken while the machine was in its slow state, so read the ratio. GLV (Grumpkin has the endomorphism), batching, and constant-time code are **not measured**.
  A phone is not an x86-64 with ADX; the default build is the fairer floor.
- **Cheap levers nobody has measured** `[CANDIDATE]`: an **uncompressed `epk`** would remove the ~14 µs square root (11% of a scan) for +32 B an output, and **batch
  inversion** would amortise the ~5 µs affine normalisation over a block (`zcash_note_encryption 0.5.0`'s `BatchDomain` is the hook for both).
  ⚠️ **The uncompressed `epk` is not tuning: it is a wire-format change** `[DERIVED]` (an output record 152 → 184 B, `CT_LEN` 88 → 120, and every figure built on 152 B moves),
  so it must be **decided before Story 1.12 freezes the spec, or not at all**; it cannot be switched on later. Batch inversion is wallet-side and changes no byte.

## 5. Binding the ciphertext in the payment circuit — `bind/payment.sh`, `[MEASURED]` on the pinned `nargo` and `bb`

D-17: the circuit binds a **hash of the ciphertext** and does not prove the encryption. **The binding AGC has is Story 2.4's**, in `circuits/payment/`
(built at `1e662a7`, awaiting its operator): for each output, an **in-circuit, domain-tagged Poseidon2 digest** (`hash_ciphertext` in `src/hash.nr`, under
`TAG_CIPHERTEXT`, H-1) over `CT_LEN` ciphertext bytes followed by the 32-byte tag field, checked against the public inputs `ct_recipient` / `ct_change`. The
node recomputes each digest natively from the bytes the transaction carries (Story 2.5's library, Story 2.6's check) and rejects a transaction whose proof then
fails. **This story hands Story 2.4 its `CT_LEN`, and what it covers:**

- **`CT_LEN` = 88** `[DERIVED from the measured layout, §1]`: **`epk` (32) ‖ the AEAD ciphertext (56)**, then the tag field (32): all 120 bytes of the note
  encryption are bound. **`epk` must be inside the bound bytes.** Nothing else in a transaction binds it, so if it were outside, any relay could replace it and
  the recipient could neither detect nor decrypt the note: griefing by a third party, not by a sender who burns their own money, which is the only griefing D-17
  accepted.
- **Story 2.4's itemisation agrees exactly with this story's.** Its non-proof part is `216 + 2 × CT_LEN` = 216 + 176 = **392 B**; this story's is nullifier 32 +
  root 32 + epoch 4 + accounting 12 + fee 8 + 2 × 152 = **392 B**. (Same fields: Story 2.4 counts the commitments and tag fields in its 216, this story counts them
  inside the 152 B record.)

`bind/payment.sh` copies `circuits/payment` (its `Nargo.toml`, `src/` and `harness/`) into a scratch directory, changes the one `CT_LEN` line to 88, and runs
**Story 2.4's own harness** there: all of `harness/tests/spends.rs` and the `measure` binary. Every digest is computed by that harness (barretenberg-rs's
Poseidon2), never by a copy made here (NFR4's rule, applied to the hash). The script **fails** unless every `spends.rs` test passes (the three this story names
among them, none ignored or filtered), `log_circuit_size` is 13, `nargo` and `bb` are the pinned binaries (version and sha256, `toolchain/pins.env`), `measure`'s own non-proof total is 216 + 2 × `CT_LEN` (the 392 B D-32 itemises), and `circuits/payment` and the four directories the copy links to have the same git state and content after the run as before. The length 88 is read from this crate (`PAYMENT_CT_LEN`, pinned to `epk || ciphertext` by `tests/sizes.rs`), not typed into the script. Recorded in
`results/2026-09-27-payment-ct88.txt`:

| `circuits/payment`, D-22 (UltraHonk, ZK, Keccak transcript) | `CT_LEN` 100 (the placeholder) | **`CT_LEN` 88** |
|---|---|---|
| gates (`bb gates`) | 6,866 | **6,682** |
| `log_circuit_size` | 13 | **13** |
| proof | 7,616 B | **7,616 B** (6,784 B with Story 1.19's compressed points, D-23 pending) |
| transaction: proof + `216 + 2 × CT_LEN` | 8,032 B | **8,008 B** (7,176 B compressed) |
| `spends.rs` | | **15 of 15 pass**, including `a_ciphertext_or_tag_field_swapped_after_proving_is_rejected`, `a_valid_spend_proves_and_verifies_under_the_genesis_configuration` and `accepted_case_a_ciphertext_that_does_not_decrypt_to_the_note_still_verifies` |

⚠️ 8,008 B is 8 B over D-18's 8,000 B uncompressed, and 184 B under 8,192 B. **Which reading of "8 KB" applies, and D-23, are the founder's** (Story 2.4's operator
action 3); this reports, it does not decide. Not run here: the circuit's own `nargo test` suite, whose one ciphertext known answer in `src/tests.nr` is tied to
`CT_LEN` and is regenerated by Story 2.4's owner with `cargo run --release --bin kat` when the constant is changed in the tree.

### The labelled alternative: one node-supplied hash — `bind/bind.sh`, on the superseded `archive/experiments/money-flow/noir/pay`

⚠️ **Not AGC's binding, and not what Story 2.4 built.** Recorded only as an input to Story 2.4's pending operator action on the shape of the digests.
`bind/bind.sh` takes the superseded test circuit `archive/experiments/money-flow/noir/pay` unchanged, adds **one** public input `ct_binding: pub Field` that nothing in the circuit
constrains, proves under the Keccak transcript (D-22), and verifies. The node would hash every output's `epk ‖ tag field ‖ ciphertext` (`ct_binding()` in
`src/lib.rs`: BLAKE2b-256, personalised, truncated to 31 bytes, `[CANDIDATE]`) and supply it; a proof made for one value does not verify against another.

| | gates | `log_circuit_size` | proof | public inputs (not on the wire) | verify |
|---|---|---|---|---|---|
| `archive/experiments/money-flow/noir/pay` | 9,025 | 14 | 8,000 B | 288 B | PASS |
| + `ct_binding` | **9,026 (+1)** | **14** | **8,000 B** | 320 B | PASS |
| + `ct_binding`, one ciphertext bit flipped, hash recomputed | | | | | **FAIL** |

It would itself be **a new public input** (on Story 2.4's `Ask First` list), and it is **not** "any hash": a consensus hash must be collision-resistant,
domain-tagged and frozen byte for byte, with cross-implementation vectors. A result on `archive/experiments/money-flow/noir/pay` says nothing about `circuits/payment`.
(8,979 is what `archive/experiments/noir-cost/gen.py`'s circuit measures; `archive/experiments/money-flow/noir/pay` measures 9,025.)

## 6. The tests: 46, and what each group is for

| group (file, tests) | scenario | tests |
|---|---|---|
| `tests/scheme.rs` (15): the frozen spec's matrix | recipient scans a block with notes for them and for others: **finds exactly their notes** | `a_recipient_finds_exactly_their_notes_in_a_block_of_others`, `two_recipients_in_one_block_each_find_only_their_own`, `the_view_tag_and_full_trial_decryption_find_the_same_notes` |
| | wrong key: **not detected, not decryptable** | `a_note_for_someone_else_is_neither_detected_nor_decryptable`, `the_wrong_key_cannot_open_the_ciphertext_at_the_aead_level` (the AEAD itself refuses), `the_wrong_epoch_context_does_not_let_a_note_be_misread` |
| | malformed bytes: **the wallet skips them, never crashes**, with **exact** counts per mode | `bytes_that_do_not_parse_are_skipped_and_counted_never_a_panic`, `the_ephemeral_key_decoder_refuses_every_bad_encoding_and_accepts_a_good_one`, `an_x_at_or_above_the_modulus_is_refused_for_that_reason_with_the_flag_bits_clear` (`x = p`, `p+1`, `p+2`, `2^254-1`, flags clear, refused by `ark` as invalid data and not as flags), `a_flipped_ciphertext_bit_is_refused_by_the_aead`, `an_epk_taken_from_another_output_no_longer_opens_the_ciphertext` |
| | ZIP 212: a note must reproduce its own `epk` | `the_zip_212_check_refuses_an_output_whose_aead_opens_and_whose_commitment_matches` (built by hand: the view tag matches, the AEAD opens, the commitment matches, only the `esk` is not the one `rseed` derives; a control with the derived `esk` is found) |
| | D-17's accepted failure, **griefing, never theft** | `griefing_a_commitment_to_100_and_a_ciphertext_for_5_is_caught_by_the_recipient_and_only_burns_the_sender` |
| | the harness: a "mine" position past the end of a block, or given twice, is refused, not silently dropped | `make_block_refuses_a_mine_position_past_the_end`, `make_block_refuses_a_mine_position_given_twice` |
| `tests/binding.rs` (9): `ct_binding()`, **the labelled alternative (§5)** | any single bound byte of either output, any bit; a swap; a dropped or duplicated output; the top byte is 0; a **known-answer vector from Python's `hashlib.blake2b`** | `flipping_any_single_bound_byte_of_either_output_changes_the_binding` (2 x 120 positions), `every_bit_of_a_byte_matters_not_only_the_lowest`, `swapping_the_two_outputs_...`, `dropping_or_duplicating_an_output_...`, `the_top_byte_is_zero_...`, `known_answer_vectors_from_an_independent_blake2b`, and three more |
| `tests/keys.rs` (6): degenerate keys | the identity and an off-curve pair are not points; a zero `ivk` is refused; the identity has no shared secret; an address cannot carry an identity key; `derive_esk` is never `None` or zero | six tests |
| `tests/sizes.rs` (7): the bytes | 152 / 120 / 56 / 40, asserted on a real output; what Story 2.4 calls the ciphertext, `epk || ciphertext` = 88 B (`PAYMENT_CT_LEN`, the value `bind/payment.sh` sets); and that `throughput.py` types the same four sizes, so its figures cannot drift from the layout | seven tests |
| `src/main.rs` (9): the harness | `median()` of an even count is the mean of the two middle values (the recorded reps included), of nothing is NaN, and does not reorder its input; `parse_args` takes defaults and values, and refuses an unknown flag, a missing value, an unparsable value, a zero count and a repeated flag (each an exit status 2 from `main`) | nine tests |

*"The node rejects if the circuit binding fails"* is the other half of the malformed row: §5 shows the proof failing on `circuits/payment` (Story 2.4's
`a_ciphertext_or_tag_field_swapped_after_proving_is_rejected`, at `CT_LEN` 88); **the circuit's input is Story 2.4's; the node's recompute-and-reject is Story 2.6's.**
`ScanStats.malformed` means different things in the two modes, on purpose (a pre-decode in `TrialDecryptAll` would change the cost it measures): the view-tag scan
decodes `epk` and counts a bad one as malformed; full trial decryption hands it to the crate, which returns `None`, and counts it as a decrypt attempt. The test pins
both.

**Mutation checks, `[MEASURED]`, recorded: `./mutants.sh`** (`results/2026-09-27-after-review.txt`; re-run after review pass 2 in `results/2026-09-27-review-pass-2.txt`, same verdicts, 92 s). 13 deliberate breakages, each applied to a scratch copy and built
in a target dir of its own; **12 are caught by a test and one survives because it is equivalent** (a `from_bytes` that accepts a longer record: the fixed-size
conversion refuses it anyway). They are: a constant view tag; a commitment that ignores the value; `Point::new` accepting the identity; a wallet that accepts a tag
mismatch; a KDF that ignores the shared secret; a plaintext one byte longer; `ct_binding` hashing only the first output; `ct_binding` keeping 32 hash bytes;
`shared_secret_x` defaulting an identity to `x = 0`; a view-tag scan that does not count a bad `epk`; a scan that does not count wrong-length records; the longer
record (the survivor); and **the crate's own ZIP 212 check switched off** in a patched copy of `zcash_note_encryption`, which the ZIP 212 test above catches.
(Earlier in the story six of these were run by hand and not recorded; this script supersedes that.) **How a mutant is judged:** DID NOT BUILD only when
the compiler fails; once built, it is CAUGHT if any test fails **or if a test binary crashes with no `FAILED` line** (cargo's own line is printed), and the
same rule applies to M13's patched-crate build.

## 7. What this does not measure

- **A phone** (Q-C6's twin): everything above is one x86-64 laptop.
- **The real note commitment.** It is Poseidon2 in Noir; here a BLAKE2b stand-in. It runs only on the ~1/256 + own outputs that pass the tag, so it moves the per-output
  mean by well under 1% even at 100 µs, `[DERIVED]`, but the Poseidon2 cost is not measured.
- **Constant-time Grumpkin.** A wallet's `ivk` is a secret scalar; `ark-ec`'s multiplication is not constant-time, and a safe one is slower.
- **The real transaction format** (Story 2.6): the 88 B of non-output fields in `throughput.py` are `[DERIVED]` from `design.md` §3.1 and §4.7.
- **The node side.** The node never parses `epk` or the ciphertext (D-17); it checks lengths and recomputes Story 2.4's two Poseidon2 digests natively (Stories 2.5
  and 2.6). Not benchmarked here.
- **Batch and multi-key scanning**, and any GLV or lock-step ladder: `zcash_note_encryption 0.5.0` has a `BatchDomain` hook for them; nothing here uses it.

## Files

`src/lib.rs` the scheme (an `AgcDomain` over the crate's `Domain` trait, the output record, the scanner, `ct_binding`; `Point`, `Ivk` and `Esk` cannot be the identity or zero) ·
`build.rs` records the compiler that built the binary · `src/block.rs` deterministic blocks ·
`src/main.rs` the benchmark · `src/bin/binding.rs` prints the honest and tampered `ct_binding` (the alternative) · `tests/` · `bind/payment.sh` (Story 2.4's circuit) · `bind/bind.sh` (the alternative) · `mutants.sh` · `throughput.py` ·
`results/` the recorded runs · `Cargo.lock` (commit it; `--locked`).
