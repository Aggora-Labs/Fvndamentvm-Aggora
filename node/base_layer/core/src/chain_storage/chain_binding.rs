//! **Story 12.1 (D-212, `mechanisms.md` §1.2): every signed message begins with the chain prefix** `P(tag) = tag ‖ G ‖ 0x00…`
//! (64 bytes), `G` being the network's AGC genesis hash. A signature made for one chain verifies on no other.
//!
//! ⛔ **The rule has one definition, `phase1_math::chain_prefix`** (NFR4); this module only caches the SHA-256 state after that one
//! block. The prefix is exactly one SHA-256 block, so the state after it is built **once per (tag, chain) per process** and cloned
//! per digest: a digest costs no more compression rounds than before the binding (usually one fewer, since the bare tag no longer
//! shares the fields' first block). `G` is never sent, so the wire, `wire_size()` and every fee are unchanged.
use std::sync::{OnceLock, RwLock};

use sha2::{Digest, Sha256};

/// The cache holds at most this many (tag, chain) states: a node knows one chain and five tags; the bound only keeps a test run that
/// invents many genesis hashes from growing it. Past the bound a state is rebuilt per call (correct, one block slower).
const CACHE_LIMIT: usize = 64;

/// One cached state: the tag, the chain, and the SHA-256 state after the 64-byte prefix block.
struct Entry {
    tag: &'static [u8],
    genesis: [u8; 32],
    state: Sha256,
}

/// A short list searched linearly under a read lock: with one chain and five tags it is cheaper than hashing a map key, which matters
/// because the cheapest digest (the checkpoint) is one block long.
fn cache() -> &'static RwLock<Vec<Entry>> {
    static CACHE: OnceLock<RwLock<Vec<Entry>>> = OnceLock::new();
    CACHE.get_or_init(|| RwLock::new(Vec::new()))
}

/// A SHA-256 that has already absorbed `P(tag)` for the chain `genesis`: update it with the message's fields and finalise.
/// **Panics** on a tag over 32 bytes (a defect in a constant: `phase1_math::chain_prefix`).
pub fn prefixed_hasher(tag: &'static [u8], genesis: &[u8; 32]) -> Sha256 {
    let find = |entries: &Vec<Entry>| entries.iter().find(|e| e.genesis == *genesis && e.tag == tag).map(|e| e.state.clone());
    if let Some(state) = find(&cache().read().unwrap_or_else(|e| e.into_inner())) {
        return state;
    }
    let mut state = Sha256::new();
    state.update(phase1_math::chain_prefix(tag, genesis));
    let mut entries = cache().write().unwrap_or_else(|e| e.into_inner());
    if find(&entries).is_none() && entries.len() < CACHE_LIMIT {
        entries.push(Entry { tag, genesis: *genesis, state: state.clone() });
    }
    state
}

/// **Tests only:** the AGC genesis hash of LocalNet, the network almost every unit test runs on.
#[cfg(test)]
pub(crate) fn test_genesis() -> [u8; 32] {
    crate::blocks::genesis_block::agc_genesis_id(tari_common::configuration::Network::LocalNet)
}

#[cfg(test)]
mod tests;
