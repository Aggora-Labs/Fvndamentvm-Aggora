// Copyright 2026. The AggoraCoin Project
//
// Story 2.6c, DW-112 (D-53 §8): **the bad-block list.** The legacy header validator's first check is
// `check_not_bad_block`, and `AgcChainState` dropped it: a block with valid proof of work and one bad payment proof could be
// resubmitted, and the node paid for its payments again every time (~46,295 proof verifications, ~270 core-seconds at the
// 1B-wallet sizing), the attacker's one scarce input, hashrate, spent once and charged to the network N times.
//
// ⚠️ **The fix must not become its own I-10 hole**, so the list is:
//
// - **bounded**: at most `MAX_BAD_BLOCKS` hashes, the least recently *used* evicted first (a block that is resubmitted is
//   touched, so an attacker's repeat keeps its entry and a one-off ages out). A list that grew with what peers send would
//   be attacker-growable state;
// - **keyed on the header *and the exact bytes of the body*** (`BadBlockKey`), not on the block hash alone. `body_root` is
//   checked only after the header's proof of work, so a list keyed on the header hash alone is a weapon: take an honest header
//   (its proof of work paid by someone else), attach a forged body, send it, and this node, judging it honestly, refuses it and
//   lists the *honest* block's hash. That is exactly "a peer makes the node refuse a valid block", reached through the node's
//   own refusal. (Before D-86 the same weapon worked with a swapped proof under an unchanged header hash.) The key is a
//   domain-separated Blake2b over the header hash and every byte of the body (coinbase, count, each payment's statement and
//   proof), so a body that differs by one byte is a different key, and resubmitting **the same bytes** is what costs nothing.
// - **populated only from this node's own refusal**: `AgcChainState` calls `insert` from its own `apply_*` error paths and
//   from nowhere else, after the block's proof of work cleared (so every entry stands for work somebody paid), and **never
//   from a peer's say-so**: there is no public insert, a relay announcement cannot reach it, and a refusal that was this
//   machine's fault (storage, a poisoned lock, a verifier that was down) is not a verdict on the block and is not listed
//   (`AgcStateError::is_the_blocks_fault`). A list a peer could write would let it make this node refuse a valid block.
//
// ⭐ **CLOSED BY D-86 (founder, 2026-10-09; Story 2.6d).** DW-112 was reopened in substance by D-82: with the proof bytes outside
// the header hash (H-7), two blocks with one header and different proofs were indistinguishable by the header, so a list keyed on
// the header had to either *charge once* (and let a peer list an honest block by swapping a proof) or *charge per variant* (and
// let D-53 §8's attack through: one valid proof of work, a garbage last proof, change one proof byte and resubmit, ~46,295
// verifications each time). `body_root` now chains each payment's transaction id, which hashes the proof bytes, so a
// proof-variant is a different body and so a different header that needs **fresh proof of work**: the attacker's one scarce input
// is scarce again. A variant of a refused block is refused as `BodyRootMismatch` (or, with a re-mined header, costs a new proof of
// work) **before any payment proof is touched**, which the successor of D-85's rotation test pins
// (`agc_state_rotating_the_bad_proof_changes_the_header_so_each_variant_needs_fresh_proof_of_work`). The interim `FailureHint`
// (D-82, "verify the blamed payment first") is removed with the residual it half-covered: a marking is checked by a test, and so
// is its removal.
//
// This list is still keyed on the header *and* the exact body bytes, and still must be: `body_root` is checked only after the
// header's proof of work, so a third party could otherwise send an honest header with a forged body and have the honest block
// listed. The cost of a variant that remains is bounded and is not zero (D-34's baseline): one proof-of-work check, one hash over
// the bytes the sender sent, and one `body_root` computation, never a payment verification.
// An entry is sound for good because a block names its parent by hash (`prev_hash`), so the state it is judged against, and
// every verdict that follows from it, is a function of the block alone.
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
};

use blake2::Blake2b;
use digest::{consts::U32, Digest};

use crate::blocks::agc_block::{encode_lists, AgcBlockBody};

/// The most blocks the list remembers (DW-112). A hash is 32 bytes, so the list is at most ~33 KB however long an attacker
/// feeds it; 1,024 is far more distinct refused-with-valid-proof-of-work blocks than hashrate buys in the window that
/// matters. A placeholder like `MAX_REWIND_DEPTH`: a number, not a consensus rule (nodes may differ on it freely, since
/// the list only decides whether to *repeat* work, never what is valid).
pub const MAX_BAD_BLOCKS: usize = 1_024;

/// A bounded, least-recently-used map keyed by a 32-byte hash, so the list cannot grow past `cap`.
#[derive(Debug)]
struct Lru<V> {
    cap: usize,
    tick: u64,
    by_hash: HashMap<[u8; 32], (u64, V)>,
    by_tick: BTreeMap<u64, [u8; 32]>,
}

impl<V: Clone> Lru<V> {
    fn new(cap: usize) -> Self {
        Lru { cap: cap.max(1), tick: 0, by_hash: HashMap::new(), by_tick: BTreeMap::new() }
    }

    /// Touches the entry (it becomes the most recently used) and returns its value.
    fn touch(&mut self, hash: &[u8; 32]) -> Option<V> {
        let (old, value) = self.by_hash.get(hash).cloned()?;
        self.by_tick.remove(&old);
        self.tick += 1;
        self.by_tick.insert(self.tick, *hash);
        self.by_hash.insert(*hash, (self.tick, value.clone()));
        Some(value)
    }

    fn insert(&mut self, hash: [u8; 32], value: V) {
        if let Some((old, _)) = self.by_hash.remove(&hash) {
            self.by_tick.remove(&old);
        }
        self.tick += 1;
        self.by_tick.insert(self.tick, hash);
        self.by_hash.insert(hash, (self.tick, value));
        while self.by_hash.len() > self.cap {
            let Some((&oldest, _)) = self.by_tick.iter().next() else { break };
            if let Some(evicted) = self.by_tick.remove(&oldest) {
                self.by_hash.remove(&evicted);
            }
        }
    }

    fn clear(&mut self) {
        self.by_hash.clear();
        self.by_tick.clear();
    }
}

#[derive(Debug)]
struct Inner {
    refused: Lru<()>,
}

/// A bounded, least-recently-used set of block keys this node has refused. See the module comment.
#[derive(Debug)]
pub struct BadBlocks {
    inner: RefCell<Inner>,
}

impl BadBlocks {
    pub fn new(cap: usize) -> Self {
        BadBlocks { inner: RefCell::new(Inner { refused: Lru::new(cap) }) }
    }

    /// `true` if this node has refused `hash` before. A hit **touches** the entry (it becomes the most recently used), so
    /// a block that keeps being resubmitted is not the one evicted. One hash lookup.
    pub fn contains(&self, hash: &[u8; 32]) -> bool {
        self.inner.borrow_mut().refused.touch(hash).is_some()
    }

    /// Records this node's own refusal of `hash`, evicting the least recently used entry if the list is full.
    /// Crate-private on purpose: only `AgcChainState`'s own refusal paths call it (see the module comment).
    pub(super) fn insert(&self, hash: [u8; 32]) {
        self.inner.borrow_mut().refused.insert(hash, ());
    }

    pub fn len(&self) -> usize {
        self.inner.borrow().refused.by_hash.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn capacity(&self) -> usize {
        self.inner.borrow().refused.cap
    }

    /// Empties the list: a node restart does this, and a test uses it to prove the list is what refused a block.
    pub fn clear(&self) {
        self.inner.borrow_mut().refused.clear();
    }
}

/// What a refused block is remembered by: the header's hash (what the error names) and the digest of the header hash and
/// every byte of the body. See the module comment for why the hash alone is not enough.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct BadBlockKey {
    pub(super) header_hash: [u8; 32],
    pub(super) digest: [u8; 32],
}

const KEY_DOMAIN: &[u8] = b"agc-bad-block-v1";

fn start(header_hash: &[u8; 32]) -> Blake2b<U32> {
    let mut h = Blake2b::<U32>::new();
    h.update(KEY_DOMAIN);
    h.update(header_hash);
    h
}

fn finish(header_hash: [u8; 32], h: Blake2b<U32>) -> BadBlockKey {
    BadBlockKey { header_hash, digest: h.finalize().into() }
}

impl BadBlockKey {
    /// The key of a block that arrived as bytes: the header hash and the bytes after the header, exactly as received (one
    /// pass of a hash over what the sender already sent, before anything is decoded).
    pub(super) fn of_bytes(header_hash: [u8; 32], body_bytes: &[u8]) -> Self {
        let mut h = start(&header_hash);
        h.update(body_bytes);
        finish(header_hash, h)
    }

    /// The key of a block already decoded: the **same stream** as `of_bytes` of its canonical encoding (the coinbase, the
    /// 4-byte little-endian count, each payment's 392 statement bytes then its proof), so a block gets one key whichever way it
    /// arrived. `None` if a payment's statement cannot even be laid out (a wrong length): such a block is refused by its
    /// `body_root` check before any proof is looked at, and is never listed.
    pub(super) fn of_body(header_hash: [u8; 32], body: &AgcBlockBody) -> Option<Self> {
        let mut h = start(&header_hash);
        if let Some(cb) = &body.coinbase {
            h.update(cb.pk);
            h.update(cb.tag_field);
        }
        h.update(u32::try_from(body.payments.len()).ok()?.to_le_bytes());
        for p in &body.payments {
            h.update(p.to_statement_bytes());
            h.update(&p.proof);
        }
        // Story 2.18: then the five lists, exactly as the codec writes them (`encode_lists`), so a block keeps one key whichever
        // way it arrived. A list the codec cannot write has no key (and, like a payment the layout cannot hold, is never listed).
        h.update(encode_lists(&body.awards, &body.stage_actions, &body.cancels, &body.foundation_payments, &body.term_items).ok()?);
        // Story 14.8a: then the sixth list, exactly as the codec writes it: its count, then each two-input payment at its own length (793 or 1,593 B).
        h.update(u32::try_from(body.two_input_payments.len()).ok()?.to_le_bytes());
        for p in &body.two_input_payments {
            h.update(p.to_wire_bytes().ok()?);
        }
        Some(finish(header_hash, h))
    }
}
