//! The proof-size bench (Story 1.19, D-22): `main.rs` measures the codec against the pinned verifier.
//!
//! **The codec is no longer here (Story 13.6, D-217).** It is consensus code, so it lives in `proof-codec/` (crate
//! `agc-proof-codec`), which `tari_core`, the wallet and the payment harness depend on directly. This crate re-exports it as
//! `vbench::codec` so the benches that measure it keep compiling; nothing consensus depends on `vbench`.
pub mod codec {
    pub use agc_proof_codec::*;
}
