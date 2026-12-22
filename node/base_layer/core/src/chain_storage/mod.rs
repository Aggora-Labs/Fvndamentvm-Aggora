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

//! This module is responsible for handling logic responsible for storing the blockchain state.
//!
//! It is structured in such a way that clients (e.g. base nodes) can configure the various components of the state
//! (kernels, utxos, etc) in whichever way they like. It's possible to have the UTXO set in memory, and the kernels
//! backed by LMDB, while the merkle trees are stored in flat files for example.

// Story 2.14: moved out of `tests/` (Story 2.6t deleted that directory's legacy modules). Story 2.5's note tree / root window /
// nullifier set test; still under `chain_storage::`, so `cargo test -p tari_core chain_storage` and `root_matches_circuit` find it.
#[cfg(test)]
mod notes_roots_nullifiers_tests;
// Story 2.6t: the legacy difficulty walk, kept as a TEST-ONLY oracle for DW-115 / DW-229 (`agc_state` tests) and `target_difficulties`.
#[cfg(test)]
pub(crate) mod legacy_difficulty_walk;

mod block_add_result;

pub use block_add_result::BlockAddResult;
use primitive_types::U512;
use serde::{Deserialize, Serialize};

mod error;
pub use error::{ChainStorageError, Optional, OrNotFound};
mod reorg;
pub use reorg::Reorg;
// Story 2.5: AGC's note tree, root-history window and nullifier set (docs/design.md §3.4 H-2; Code Map). New,
// additive modules that sit beside the tables above rather than inside them; see the story's final report for
// what wiring into `LMDBDatabase`/`BlockchainBackend` (Task 3) is left for a follow-up story.
pub mod agc_block_store;
pub mod agc_selector;
pub mod agc_state;
pub mod atomic;
// Story 23.2 (D-844): the one hybrid authority-signature verifier (Ed25519 AND SLH-DSA). A neutral module, as `key_check` is; no live caller yet.
pub mod authority_sig;
pub mod awards;
pub mod chain_binding;
pub mod chain_model_driver;
pub mod chain_model_watchdog;
pub mod city_counters;
pub mod city_keys;
pub mod foundation;
pub mod kv;
pub(crate) mod key_check;
pub mod mint;
pub mod term_resolver;
pub mod notes;
pub mod nullifiers;
pub mod poseidon2;
pub mod roots;
// Story 2.6: the block-width consensus state (D-25, D-30, D-31, D-34) the fee/median-width arithmetic in
// `phase1_math` needs. Same additive-module shape as Story 2.5's; see `validation::payment` and the story's
// final report for what live wiring into `BlockchainBackend`/`ConsensusManager` is left for a follow-up.
pub mod block_width;
// Story 19.13b (D-834): the start gate and marker of the test-only LocalNet profile whose difficulty is free to move.
pub mod free_difficulty;
mod target_difficulties;
pub use target_difficulties::TargetDifficulties;
// Story 2.1: `active_validator_node::ValidatorNodeEntry` (Tari's LMDB validator-node row type) is deleted, not
// kept unused -- AGC has no DAN-style second layer (docs/design.md). Story 2.5, DW-13: the
// `ValidatorNodeRegistrationInfo` query-API stub Story 2.1 kept (design.md's Code Map §2.4) is deleted too, along
// with the header fields `validator_node_mr`/`validator_node_size` (`node_components::blocks::BlockHeader`).
use tari_common_types::types::HashOutput;
mod template_registation;
pub use template_registation::TemplateRegistrationEntry;
mod kernel_merkle_proof;
pub use kernel_merkle_proof::*;
mod smt_hasher;

pub use smt_hasher::SmtHasher;

#[derive(Debug, Serialize, Deserialize, Default, Clone, PartialEq, Eq)]
pub struct ChainTipData {
    pub hash: HashOutput,
    pub total_accumulated_difficulty: U512,
}
