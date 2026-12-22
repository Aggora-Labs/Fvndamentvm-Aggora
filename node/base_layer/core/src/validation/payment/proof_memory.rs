// Copyright 2026. The AggoraCoin Project
//
// Story 14.12 (D-815 §4): **a bounded memory of proofs that PASSED.** A payment's proof is checked when the pool admits it, again when a miner's template is previewed
// and again when its block applies; nothing remembered a pass. This memory answers one question: "did this exact (verification key, shape, proof, public words)
// verify?" It is process memory only: never persisted, never sent, empty at every start. ⛔ It decides nothing a verifier would decide differently: a hit skips ONLY the
// verify call (every cheap check, the roster check and the derivation of the words run as before), a failed check or a fault of this machine is never inserted, and an
// evicted entry costs one re-check.
use std::{
    collections::{BTreeMap, HashMap},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
        Mutex,
    },
};

use agc_plonk_verifier::Shape;
use blake2::Blake2b;
use digest::{consts::U32, Digest};

use super::DEFAULT_MEMPOOL_MAX_BYTES;
use crate::chain_storage::poseidon2::Field;

/// The domain of a memory key (the node's byte-string convention, like `agc-bad-block-v1`); registered in `circuits/plonk/REGISTRY.md`. Namespace: process memory,
/// Blake2b-256, never stored or sent.
pub const PROOF_MEMORY_DOMAIN: &[u8] = b"agc-verified-proof-v1";

/// The wire size of the SMALLEST payment (751 B, Story 24.7a; it was 778 B), the divisor of the relation below: a bound on a COUNT uses the smaller length.
const PAYMENT_WIRE_BYTES: usize = super::PAIR_WIRE_LEN;

/// The most passes the memory holds, least recently used out. Chosen by relation, not by feel: every payment a FULL pool can hold stays remembered until its block.
/// **Bound in bytes:** each entry is one 32-byte key plus its tick, held twice (hash map and tick index): `2 x (32 + 8)` = 80 B of payload, about 100 B with the tables'
/// overhead, so at most 65,536 x ~100 B = ~6.5 MB however long peers feed it. A number, not a consensus rule: nodes may differ freely, since a hit only skips work.
pub const PROOF_MEMORY_ENTRIES: usize = 65_536;
const _: () = assert!(PROOF_MEMORY_ENTRIES as u128 >= DEFAULT_MEMPOOL_MAX_BYTES / PAYMENT_WIRE_BYTES as u128, "a full pool's payments all stay remembered until their block");

/// What the memory has done since it was built (shared by every handle).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProofMemoryStats {
    /// Verify calls made (a hit makes none; a failed or faulted call still counts).
    pub verified: u64,
    pub hits: u64,
    pub misses: u64,
    pub inserted: u64,
    pub evicted: u64,
}

#[derive(Debug)]
struct Table {
    cap: usize,
    tick: u64,
    by_key: HashMap<[u8; 32], u64>,
    by_tick: BTreeMap<u64, [u8; 32]>,
}

#[derive(Debug)]
struct Inner {
    table: Mutex<Table>,
    verified: AtomicU64,
    hits: AtomicU64,
    misses: AtomicU64,
    inserted: AtomicU64,
    evicted: AtomicU64,
}

/// A cloneable handle to one memory: the pool's validator and the chain state's validator hold clones of one.
#[derive(Clone, Debug)]
pub struct ProofMemory(Arc<Inner>);

impl Default for ProofMemory {
    fn default() -> Self {
        Self::with_capacity(PROOF_MEMORY_ENTRIES)
    }
}

impl ProofMemory {
    pub fn new() -> Self {
        Self::default()
    }

    fn with_capacity(cap: usize) -> Self {
        ProofMemory(Arc::new(Inner {
            table: Mutex::new(Table { cap: cap.max(1), tick: 0, by_key: HashMap::new(), by_tick: BTreeMap::new() }),
            verified: AtomicU64::new(0),
            hits: AtomicU64::new(0),
            misses: AtomicU64::new(0),
            inserted: AtomicU64::new(0),
            evicted: AtomicU64::new(0),
        }))
    }

    /// Tests only: a memory of a small capacity.
    #[cfg(test)]
    pub(crate) fn with_test_capacity(cap: usize) -> Self {
        Self::with_capacity(cap)
    }

    /// The key of one check: everything the verifier READS, injectively. The preimage is the domain, the verification key's pinned fingerprint, the shape byte, the
    /// word count and every word (each a fixed 32 bytes), then the proof's length and every byte. Never the transaction id, the nullifier or a prefix.
    pub fn key(fingerprint: &[u8; 32], shape: Shape, proof: &[u8], words: &[Field]) -> [u8; 32] {
        let mut h = Blake2b::<U32>::new();
        h.update(PROOF_MEMORY_DOMAIN);
        h.update(fingerprint);
        h.update([match shape {
            Shape::OneInput => 1u8,
            Shape::TwoInput => 2u8,
        }]);
        h.update((words.len() as u32).to_be_bytes());
        for w in words {
            h.update(w);
        }
        h.update((proof.len() as u64).to_be_bytes());
        h.update(proof);
        h.finalize().into()
    }

    /// Is `key` remembered? A hit touches the entry (it becomes the most recently used). A poisoned lock is a miss, never a verdict and never a panic.
    pub fn contains_and_touch(&self, key: &[u8; 32]) -> bool {
        let hit = match self.0.table.lock() {
            Ok(mut t) => match t.by_key.get(key).copied() {
                Some(old) => {
                    t.by_tick.remove(&old);
                    t.tick += 1;
                    let tick = t.tick;
                    t.by_tick.insert(tick, *key);
                    t.by_key.insert(*key, tick);
                    true
                },
                None => false,
            },
            Err(_) => false,
        };
        let counter = if hit { &self.0.hits } else { &self.0.misses };
        counter.fetch_add(1, Ordering::Relaxed);
        hit
    }

    /// Remembers a check that PASSED. The caller calls this on `Ok` only. A poisoned lock inserts nothing.
    pub fn insert_passed(&self, key: [u8; 32]) {
        let Ok(mut t) = self.0.table.lock() else { return };
        if let Some(old) = t.by_key.remove(&key) {
            t.by_tick.remove(&old);
        } else {
            self.0.inserted.fetch_add(1, Ordering::Relaxed);
        }
        t.tick += 1;
        let tick = t.tick;
        t.by_tick.insert(tick, key);
        t.by_key.insert(key, tick);
        while t.by_key.len() > t.cap {
            let Some((&oldest, &victim)) = t.by_tick.iter().next() else { break };
            t.by_tick.remove(&oldest);
            t.by_key.remove(&victim);
            self.0.evicted.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Counts `n` verify calls (a call that failed or faulted counts too).
    pub fn count_verified(&self, n: u64) {
        self.0.verified.fetch_add(n, Ordering::Relaxed);
    }

    /// The entries held now (0 if the lock is poisoned).
    pub fn len(&self) -> usize {
        self.0.table.lock().map(|t| t.by_key.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn stats(&self) -> ProofMemoryStats {
        ProofMemoryStats {
            verified: self.0.verified.load(Ordering::Relaxed),
            hits: self.0.hits.load(Ordering::Relaxed),
            misses: self.0.misses.load(Ordering::Relaxed),
            inserted: self.0.inserted.load(Ordering::Relaxed),
            evicted: self.0.evicted.load(Ordering::Relaxed),
        }
    }

    /// Tests only: poisons the lock (a thread panics while holding it).
    #[cfg(test)]
    pub(crate) fn poison_for_test(&self) {
        let m = self.clone();
        let _ = std::thread::spawn(move || {
            let _g = m.0.table.lock().unwrap();
            panic!("poisoning the proof memory on purpose");
        })
        .join();
    }
}
