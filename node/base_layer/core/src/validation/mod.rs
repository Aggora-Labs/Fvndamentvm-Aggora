// Copyright 2019. The Tari Project
//
// Redistribution and use in source and binary forms, with or without modification, are permitted provided that the
// following conditions are met:
//
// 1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following
// disclaimer.
//
// 2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the
// following disclaimer in the documentation and/or other materials provided with the distribution.
//
// 3. Neither the name of the copyright holder nor the names of its contributors may be used to endorse or promote
// products derived from this software without specific prior written permission.
//
// THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES,
// INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
// DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
// SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
// SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY,
// WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE
// USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

//! The validation module defines the [Validation] trait which describes all code that can perform block,
//! transaction, or other validation tasks. Validators implement the [Validation] trait and can be chained together
//! in a [ValidationPipeline] object to carry out complex validation routines.
//!
//! This module also defines a mock [MockValidator] that is useful for testing components that require validation
//! without having to bring in all sorts of blockchain and communications paraphernalia.

mod error;
pub use error::ValidationError;

pub(crate) mod helpers;

pub mod header;
// Story 2.6: validates one AGC payment (the proof, k, epoch, nullifier, city, fee, cap) against Story 2.5's
// engine and `reference/phase1-math`. See its module doc comment for what remains a follow-up (D-38's
// physical swap-in into `BlockchainBackend`).
pub mod payment;

/// Tests only (Story 24.7a): the frozen `k` table, for a test that computes an `owed` the way the chain's circuits do. ⛔ **Not on the payment path**: nothing in
/// `payment/` reads `k_table.bin` or derives a `k` (a guard test, `story_24_7a_the_old_paths_are_gone`, reads that directory's source); this is a test helper
/// beside it, compiled into no non-test build.
#[cfg(test)]
pub(crate) fn k_table_for_test() -> phase1_math::KTable {
    use sha2::{Digest, Sha256};
    const BYTES: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../reference/phase1-math/k_table.bin"));
    assert_eq!(hex::encode(Sha256::digest(BYTES)), crate::blocks::genesis_manifest::K_TABLE_SHA256, "the embedded k table is the frozen file (D-6)");
    phase1_math::KTable::from_le_bytes(BYTES).expect("the frozen k table")
}
