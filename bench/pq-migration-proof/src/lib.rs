//! [RESEARCH-GRADE] Story 24.2 (D-845): can AGC leave BN254 after genesis, and how big is the proof that does it?
//!
//! Two hash-based proofs of ONE statement ([`statement`]), measured. Nothing here is audited (I-9), nothing here is wired
//! to a node, a wallet or a circuit, and a measurement is the only thing this crate is for.

pub mod a;
pub mod b;
pub mod params;
pub mod statement;
