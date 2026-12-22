# bench/note_merge_pricing: what a note-merging circuit costs (2026-11-06)

The measurement behind road-to-genesis step 5 (DW-133, AL-2). **A dated record, not a decision and not a soundness claim.** The two variants
were compiled and counted; they were **not tested, not executed with a witness, not proved, and have had no under-constraint review**
(Heiko, Jawad). Nothing here clears I-9.

`./run.sh` rebuilds all three circuits in a scratch directory outside the repo (it never touches `circuits/payment`) and prints
gates and the verification key's `log_circuit_size`. Pinned `nargo` 1.0.0-beta.22 and `bb` 5.0.0-nightly.20260522 only.

| circuit | gates | `log_circuit_size` | note |
|---|---|---|---|
| live circuit (control) | **7,310** | 13 | reproduces the README's figure, so the toolchain is right |
| `variants/two_in_two_out.nr` | **10,736** | **14** | two inputs, one shared root, two nullifiers, both outputs; an input flagged `real = false` must carry amount 0 and skips the membership check (that is how a one-note spend still fits) |
| `variants/two_in_one_out.nr` | **10,242** | **14** | consolidation only: two inputs, one output to self |

Both variants cross 2^13 (8,192), because a second depth-40 path costs about 3,100 gates alone. The wire proof follows
`2,624 + 384 × log n` bytes before compression (D-33); the figures in the brief are `[DERIVED]` from that formula, not measured on a built transaction.

## Added 2026-11-06, for the room's sitting on transaction size

| circuit | gates | note |
|---|---|---|
| `variants/live_no_ct_binding.nr` | 6,927 | the live circuit without D-17's digests: that binding costs 383 gates, and 2^12 stays out of reach |
| `variants/two_in_one_out_no_ct.nr` | 10,049 | merge only, self-output's digest dropped |
| `variants/two_in_one_out_no_ct_no_padding.nr` | 10,035 | also no padding input. Still 2^14; at depth 32 about 8,790 `[DERIVED]`, still above 8,192 |

`analyse_canary.py`: **8 of the proof's 42 sumcheck evaluations are all zero, 256 B**, in the same positions as the 8 identity commitments in the vk (`canary_zero_words.txt`). `[MEASURED]` on one proof; the vk match says it is structural (`[DERIVED]`). Not reviewed; dropping them is a candidate, not a decision.

## Added 2026-11-06: how small can it get, with privacy kept

`replay_transcript.py` replays the Keccak transcript of the committed canary from its wire bytes (results in `replay_transcript.txt`, order read from `bb write_solidity_verifier -t evm`). `[MEASURED]` on one proof:
- `g(0) + g(1)` equals the running target in **13 of 13** sumcheck rounds, so each round's `g(1)` can be computed: **416 B**.
- `LAGRANGE_FIRST` and `LAGRANGE_LAST` each match exactly one row (4 and 7,314) of a plain multilinear evaluation at the sumcheck challenges. So fixed polynomials are computable by a node that holds them. `[DERIVED]` for the other 18: **640 B** for the 20 non-zero ones. Not tested for the rest, and it needs the fixed tables in the node (up to 5 MB) and more verify work (roughly +10 ms `[ESTIMATE]`).
- `bb` would still verify the whole rebuilt proof, so a wrong rebuild refuses an honest proof; it cannot pass a bad one. `[DERIVED]`, not reviewed.

`gnark_shape/` measures a maintained PLONK prover on an AGC-SHAPED circuit (60 Poseidon2 permutations at width 3, not AGC's real circuit or hash parameters; width 4 is unsupported in the gadget, so this undercounts): **a 520 B proof at any size**, ~4 ms to verify, but ~45,100 constraints and **~3.1 s to prove at 160 MB** on this laptop, against `bb`'s 0.19-0.33 s and 31 MB. Run with `go run .` after `go mod init` and fetching gnark v0.14.0 and zerolog. Test-only setup (`unsafekzg`). No phone figure.
