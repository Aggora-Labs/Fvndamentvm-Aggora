# The second oracle: a reference verifier in Python (Story 18.21, criterion 3)

`verify_ref.py` verifies AGC's 512 B PLONK proof under a gnark v0.16.4 verifying key, written from `plonk-verifier/README.md` (the codec, the transcript,
the linearisation with `_s1` and `_s2`, the fold, λ and the one pairing equation) and NOT from `src/verify.rs`. It shares no code with gnark or arkworks:
its BN254 field, Fq2 and Fq12 towers, G1 and G2 arithmetic, the optimal ate Miller loop and the final exponentiation are its own, in the Python standard
library (`hashlib` for SHA-256). It is slow (seconds a proof), and it is meant to be.

- `python3 -I verify_ref.py --self-check`: its known answers (SHA-256 of the empty message, the generators on their curves and in their subgroups, an Fq2
  square root, an Fq12 inverse, the pairing non-degenerate, of order r and bilinear). Run FIRST: a reference that fails it is wrong, and no verdict of it is
  believed.
- `python3 -I verify_ref.py --serve`: one request a line on stdin, one reply a line on stdout.
  `key <id> <n_inputs> <path>` answers `ok` or `reject:Key:<why>`; `verify <id> <proof hex | -> <inputs hex,comma | ->` answers `accept`,
  `reject:AlgebraicRelation`, `reject:OpeningCheck` or `reject:<structural reason>`. An unknown command exits 2.

**It is a test tool, never part of a build.** No `Cargo.toml`, `build.rs`, `include_str!` or `include_bytes!` names it
(`tests/story_18_21_reference.rs`, `story_18_21_the_reference_is_not_part_of_any_build`); the Rust tests spawn it as a child process. A difference between
it and the Rust verifier is a FINDING (R6): the test prints the case and gnark's verdict (through `agc-plonk-oracle serve`), so the room can tell which of
the three differs; neither side is edited quietly.

**Status (2026-12-09): written, never run.** The story was built in the no-test window of 2026-12-09 (founder); the self-check and the agreement test are
OWED (an internal planning record (not published)). `[CANDIDATE]`; nothing clears I-9.

## The limits of its independence (said plainly)

- **One author for both texts.** The same dev session (Story 18.21, 2026-12-09) wrote the README's new linearisation text (`_s1`, `_s2`, `L1(ζ)`, the fold's
  digests and weights), reading it off the Rust verifier, and then wrote this reference from the README. A misreading of the Rust copied into the README
  would be copied into the reference too, and the two would agree on it. The independence is in the CODE (field, curves, pairing, transcript, codec written
  anew, no shared library), not in the reading of the protocol. gnark, the third verifier, is the check on the reading: a case where the reference and Rust
  agree and gnark differs is reported by the test with gnark's verdict.
- **Structural refusals compare only as `reject`.** The reference names its structural reasons in its own words; the test compares `accept`,
  `reject:AlgebraicRelation` and `reject:OpeningCheck` exactly, and every other refusal (length, flags, a point off the curve, a word not below r, a
  degenerate challenge) only as `reject`. A refusal for the WRONG structural reason is not caught here (the codec's own tests name those).
- **No published known answer for the pairing yet.** `--self-check` tests the pairing by its properties (non-degenerate, of order r, bilinear, the product
  checks), not against a published value of `e(G1, G2)` from an independent implementation. A pairing that is bilinear and non-degenerate but a different
  pairing (a wrong twist or final exponentiation that keeps those properties) would pass the self-check; it would then disagree with Rust on every honest
  proof, which the agreement test sees at once, but the self-check alone would not name it. Filed as DW-2016.
