//! Story 14.6 (Epic 14, D-233, D-234): the wallet's PLONK path. ⭐ **The default since the cutover (Story 14.8): PLONK is
//! what `send` builds and the only proof system in the wallet.** The old `nargo`/`bb` path and the old 6,920 B wire and
//! note format are gone.
//!
//! * [`enc`] (`src/enc.rs`): the primitives of the note format (the keystream, `note_r`, the Grumpkin point and the shared secret). The format itself, since
//!   Story 24.7a, is the pair-key format of `src/pair.rs` (`docs/note-encryption.md`, "The pair-key format (D-848)").
//! * [`prover`] (`src/plonk_prover.rs`): the pinned `agc_prover` (Go, `circuits/plonk/cmd/agc_prover/`): hashed binary and keys, the witness over a pipe and nowhere else, every
//!   refusal by name, and the Story 14.5 verifier on every proof before it is returned.
//! * [`pay`] (`src/pair_pay.rs`): the payment builders (751 / 1,551 B with one input, 793 / 1,593 B with two, used ONLY when no single note can pay:
//!   `build_payment_plonk` is the selection rule) and the node-side check of a payment's bytes, as a library.
//!
//! `[CANDIDATE]`: nothing here is audited (I-9). ⚠️ Threat notes, stated and not fixed: `ark-ec`'s scalar multiplication is variable-time and `ivk` and `esk`
//! are secret (Heiko, DW-814); the witness JSON is held in a `Zeroizing` buffer but its pieces pass through ordinary `String`s while it is built, so memory is
//! scrubbed best-effort, not provably. The pinned binary IS the bytes that run (Story 16.10): on Linux the hashed bytes are sealed into a memfd and that
//! descriptor is executed, so a file swapped in after the hash does not run (a non-Linux Unix has no such defence), and a directory or prover another user can
//! write or owns is refused. A malicious prover can still leak `sk` inside a proof that verifies; the pin is the only defence. The whole local threat model,
//! with what is in scope and what is not: `docs/security/wallet-threat-model.md`.
// Flat files, not a directory: `tests/wallet.rs` reads every entry of `src/` as a file (the running path's guards, which stay unchanged).
pub use crate::enc;
pub use crate::pair_pay as pay;
pub use crate::plonk_prover as prover;
