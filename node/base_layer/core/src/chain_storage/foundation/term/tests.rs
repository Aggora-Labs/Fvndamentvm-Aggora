// Story 10.2 (D-208, D-211, D-214, D-215): the Foundation's term decision, carried as a seal and chunks. Account-level tests: the wire, the Merkle
// tree, the seal's signature, every refusal by name, the exact total at completion, the rewind row for row, and the known-answer vectors of
// `docs/mechanisms.md` §11 (T29, T30), which `reference/phase1-math` does not model and a separate Python implementation derived.
//   cd node && cargo test --release -p tari_core --lib foundation::term -- --test-threads=1
use std::sync::{Arc, Mutex};

use crate::chain_storage::authority_sig::test_keys::TestKey;
use sha2::{Digest, Sha256};
use phase1_math::{BLOCKS_PER_EPOCH, CITY_ACCRUAL_CEILING, COIN};

use super::*;
use crate::chain_storage::{
    city_counters::Roster,
    foundation::{FoundationSignerSet, BALANCE_KEY, SETTLED_KEY, SIGNERS_KEY},
    kv::{KvStore, MemKvStore, StoreError},
};

/// A store the test keeps a handle on, so it can compare every row before and after.
#[derive(Clone, Default)]
struct Shared(Arc<Mutex<MemKvStore>>);

impl KvStore for Shared {
    fn get(&self, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
        self.0.lock().unwrap().get(key)
    }

    fn put(&mut self, key: &[u8], value: &[u8]) -> Result<(), StoreError> {
        self.0.lock().unwrap().put(key, value)
    }

    fn delete(&mut self, key: &[u8]) -> Result<(), StoreError> {
        self.0.lock().unwrap().delete(key)
    }

    fn seek_prefix(&self, prefix: &[u8], from: &[u8]) -> Result<Option<(Vec<u8>, Vec<u8>)>, StoreError> {
        self.0.lock().unwrap().seek_prefix(prefix, from)
    }
}

impl Shared {
    /// Every row, in key order: the store's whole content as one comparable value.
    fn rows(&self) -> String {
        format!("{:?}", self.0.lock().unwrap())
    }
}

/// The genesis annual rate of a roster city, from the frozen roster (what the node's `genesis_rate_of` reads): its own frozen amount
/// (Story 1.24; it was its zone's).
fn rate(city: u32) -> Option<u128> {
    let roster = Roster::frozen().expect("the frozen roster");
    roster.get(city).map(|r| r.genesis_rate())
}

/// A block height inside epoch `epoch` of an account on mainnet's epoch length.
fn height_in(epoch: u32) -> u64 {
    u64::from(epoch) * BLOCKS_PER_EPOCH + 1
}

struct Rig {
    account: FoundationAccount,
    store: Shared,
    key: TestKey,
    /// Blocks applied so far: each gets its own height (the undo log is keyed by height, and a chain never has two blocks at one).
    applied: u64,
    last_height: u64,
}

impl Rig {
    fn with_balance(balance: u128) -> Self {
        let key = TestKey::from_bytes(&[7; 32]);
        let set = FoundationSignerSet::new(vec![key.verifying_key().to_bytes()], 1).unwrap();
        let mut store = Shared::default();
        store.put(&SIGNERS_KEY, &set.encode()).unwrap();
        store.put(&BALANCE_KEY, &balance.to_be_bytes()).unwrap();
        store.put(&SETTLED_KEY, &0u64.to_be_bytes()).unwrap();
        let account = FoundationAccount::load(Box::new(store.clone()), &set).unwrap();
        Rig { account, store, key, applied: 0, last_height: 0 }
    }

    fn new() -> Self {
        Self::with_balance(1_000_000 * COIN)
    }

    fn genesis(&self) -> [u8; 32] {
        *self.account.chain_genesis()
    }

    /// Signs `seal` with the account's one key for THIS account's chain.
    fn sign(&self, seal: &mut TermDecisionSeal) {
        let digest = seal.digest(&self.genesis());
        seal.signatures = vec![(0, self.key.sign(&digest).to_bytes())];
    }

    /// Applies `items` as the next block, at a height inside `epoch` (every call a different height).
    fn apply(&mut self, epoch: u32, items: &[TermItem]) -> Result<u128, FoundationStoreError> {
        let height = height_in(epoch) + self.applied;
        let fee = self.account.apply_term_items(height, items, &rate)?;
        self.applied += 1;
        self.last_height = height;
        Ok(fee)
    }

    /// The error's term reason, or a panic that prints what it was.
    fn refusal(&mut self, epoch: u32, items: &[TermItem]) -> TermError {
        match self.account.apply_term_items(height_in(epoch) + self.applied, items, &rate) {
            Err(FoundationStoreError::Term(e)) => e,
            other => panic!("expected a term refusal, got {other:?}"),
        }
    }
}

/// The total a decision makes, written out independently of `verify_complete`: the ceiling (the genesis schedule's total), plus each rate entry's
/// difference and each addition's amount. ⛔ Story 10.5 (D-215 item 3 (iii)): a city the decision REMOVES still counts at its genesis rate, so
/// a removal subtracts nothing (it frees no room in the decision that makes it).
fn total_of(entries: &[TermEntry]) -> u64 {
    let mut total = i128::try_from(CITY_ACCRUAL_CEILING).unwrap();
    for e in entries {
        match e {
            TermEntry::Rate { city, amount } => total += i128::from(*amount) - i128::try_from(rate(*city).unwrap_or(0)).unwrap(),
            TermEntry::Add { amount, .. } => total += i128::from(*amount),
        }
    }
    u64::try_from(total).expect("a total in u64")
}

fn removal(city: u32) -> TermRemoval {
    TermRemoval { city, reason_code: 1, reason_text: b"no outflow during the whole term".to_vec() }
}

/// `n` rate entries for cities `0..n`, each `delta` base units BELOW its genesis rate. (The genesis schedule's total IS `CITY_ACCRUAL_CEILING`,
/// so a decision that lowers nothing would exceed it: the Foundation can redistribute and lower, never raise.)
fn rate_entries_by(n: u32, delta: u64) -> Vec<TermEntry> {
    (0..n).map(|city| TermEntry::Rate { city, amount: u64::try_from(rate(city).unwrap()).unwrap() - delta }).collect()
}

fn rate_entries(n: u32) -> Vec<TermEntry> {
    rate_entries_by(n, 1)
}

/// A signed seal for `boundary` at `revision` over `entries`, and its chunks.
fn decision(rig: &Rig, boundary: u32, revision: u32, entries: &[TermEntry], removals: Vec<TermRemoval>) -> (TermDecisionSeal, Vec<TermDecisionChunk>) {
    let (chunks, root) = build_chunks(boundary, revision, entries).unwrap();
    let mut seal = TermDecisionSeal {
        boundary_epoch: boundary,
        revision,
        chunk_count: u32::try_from(chunks.len()).unwrap(),
        merkle_root: if chunks.is_empty() { empty_root() } else { root },
        total: total_of(entries),
        removals,
        signatures: Vec::new(),
    };
    rig.sign(&mut seal);
    (seal, chunks)
}

fn seal_item(s: &TermDecisionSeal) -> TermItem {
    TermItem::Seal(s.clone())
}

fn chunk_item(c: &TermDecisionChunk) -> TermItem {
    TermItem::Chunk(c.clone())
}

// ---- the wire -----------------------------------------------------------------------------------------------------------

/// ⭐ **Acceptance: the round trip of both messages.** A seal and a chunk read back to what was written; their `wire_len` is the length
/// written (the fee is charged on it); and every cut of either is an error, never a panic.
#[test]
fn story_10_2_both_messages_round_trip_their_wire_bytes_and_every_cut_is_an_error() {
    let rig = Rig::new();
    let entries = vec![
        TermEntry::Rate { city: 3, amount: u64::try_from(rate(3).unwrap()).unwrap() + 9 },
        TermEntry::Add { city: 40_000, zone: 2, amount: 5, key: TestKey::from_bytes(&[3; 32]).verifying_key().to_bytes() },
    ];
    let (seal, chunks) = decision(&rig, 300, 3, &entries, vec![removal(7), removal(9)]);
    for item in [seal_item(&seal), chunk_item(&chunks[0])] {
        let wire = item.to_wire();
        assert_eq!(wire.len(), item.wire_len(), "wire_len IS the length written");
        let mut input: &[u8] = &wire;
        assert_eq!(TermItem::read_wire(&mut input), Ok(item.clone()));
        assert!(input.is_empty());
        for cut in 0..wire.len() {
            let mut input: &[u8] = &wire[..cut];
            assert!(TermItem::read_wire(&mut input).is_err(), "cut at {cut}");
        }
    }
    // An unknown tag, and an unknown entry kind.
    let mut input: &[u8] = &[9u8, 0, 0];
    assert!(TermItem::read_wire(&mut input).is_err());
    let mut bad = chunk_item(&chunks[0]).to_wire();
    bad[1 + 4 + 4 + 2] = 7;
    let mut input: &[u8] = &bad;
    assert!(TermItem::read_wire(&mut input).is_err());
    // A declared count the bounds cannot back is refused before anything is allocated for it.
    let mut greedy = vec![0u8];
    greedy.extend_from_slice(&[0; 4 + 4 + 4 + 32 + 8]);
    greedy.extend_from_slice(&u16::MAX.to_le_bytes());
    let mut input: &[u8] = &greedy;
    assert!(TermItem::read_wire(&mut input).is_err(), "65,535 removals do not fit a seal");
}

/// The size bounds: a chunk over `TERM_CHUNK_MAX_BYTES` and a seal over `TERM_SEAL_MAX_BYTES` are refused by name, and a chunk that
/// `build_chunks` makes is as full as it can be and still inside the bound, with the deepest path.
#[test]
fn story_10_2_the_size_bounds_are_refused_by_name_and_build_chunks_fills_a_chunk_to_the_bound() {
    let rig = Rig::new();
    let (chunks, _) = build_chunks(300, 1, &rate_entries(2_000)).unwrap();
    assert!(chunks.len() > 5 && chunks.len() as u32 <= phase1_math::TERM_MAX_CHUNKS);
    for c in &chunks {
        assert!(c.wire_len() <= phase1_math::TERM_CHUNK_MAX_BYTES, "{} bytes", c.wire_len());
    }
    let mut fat = chunks[0].clone();
    while fat.wire_len() <= phase1_math::TERM_CHUNK_MAX_BYTES {
        let next = fat.entries.last().unwrap().city() + 1;
        fat.entries.push(TermEntry::Rate { city: next, amount: 1 });
    }
    assert!(matches!(fat.check_form(), Err(TermError::ChunkTooLarge { .. })));
    let mut seal = decision(&rig, 300, 1, &[], vec![]).0;
    // Story 23.3 (D-846): the seal's bound is 24,576 B (8,192 B before): 600 removals, each a 43-byte reason and its framing, come to more than that (400 did not: about 20 KB), so the seal is refused SealTooLarge.
    for city in 0..600 {
        seal.removals.push(TermRemoval { city, reason_code: 1, reason_text: b"a reason that is long enough to fill a seal".to_vec() });
    }
    assert!(matches!(seal.check_form(), Err(TermError::SealTooLarge { .. })));
    // The most chunks a seal may commit to.
    let mut many = decision(&rig, 300, 1, &[], vec![]).0;
    many.chunk_count = phase1_math::TERM_MAX_CHUNKS + 1;
    assert!(matches!(many.check_form(), Err(TermError::ChunkCountOverBound { .. })));
    // A decision that would need more chunks than the bound cannot be built.
    let city_ids: Vec<TermEntry> = (0..(phase1_math::TERM_MAX_CHUNKS * 400))
        .map(|city| TermEntry::Add { city: 40_000 + city, zone: 0, amount: 1, key: [1; 64] })
        .collect();
    assert!(matches!(build_chunks(300, 1, &city_ids), Err(TermError::ChunkCountOverBound { .. })));
}

// ---- the tree -----------------------------------------------------------------------------------------------------------

fn fake_leaves(n: usize) -> Vec<[u8; 32]> {
    (0..n).map(|i| sha(&[&[i as u8], b"leaf"])).collect()
}

/// ⭐ The tree: for every size from 1 to 40 and every index, the path verifies against the root; it fails for another index, another size, another
/// leaf, a flipped path hash, a path one hash short or long; the root differs for every size; and a leaf and a node hash the same two
/// inputs differently (separate tags).
#[test]
fn story_10_2_the_merkle_tree_verifies_every_leaf_of_every_size_and_nothing_else() {
    assert_ne!(empty_root(), sha(&[]), "the empty root has its own tag");
    let mut seen = std::collections::HashSet::new();
    for n in 1..=40usize {
        let leaves = fake_leaves(n);
        let root = merkle_root(&leaves);
        assert!(seen.insert(root), "size {n} has its own root");
        for i in 0..n {
            let path = merkle_path(&leaves, i).unwrap();
            assert!(path.len() <= MAX_PATH_LEN);
            assert!(verify_path(&leaves[i], i as u64, n as u64, &path, &root), "size {n} index {i}");
            if n > 1 {
                assert!(!verify_path(&leaves[i], ((i + 1) % n) as u64, n as u64, &path, &root), "another index, {n} {i}");
                let mut flipped = path.clone();
                flipped[0][0] ^= 1;
                assert!(!verify_path(&leaves[i], i as u64, n as u64, &flipped, &root));
                assert!(!verify_path(&leaves[i], i as u64, n as u64, &path[..path.len() - 1], &root), "a path one hash short");
            }
            let mut longer = path.clone();
            longer.push([0; 32]);
            assert!(!verify_path(&leaves[i], i as u64, n as u64, &longer, &root), "a path one hash long");
            assert!(!verify_path(&leaves[(i + 1) % n].map(|b| b ^ 1), i as u64, n as u64, &path, &root), "another leaf");
        }
        assert_eq!(merkle_path(&leaves, n), None);
        // No duplicate-last padding: a tree of 3 is not the tree of those 3 leaves and the last again.
        if n == 3 {
            let mut padded = leaves.clone();
            padded.push(leaves[2]);
            assert_ne!(merkle_root(&padded), root);
        }
    }
    assert!(!verify_path(&[0; 32], 0, 0, &[], &empty_root()), "an empty tree holds no leaf");
    let (a, b) = ([1u8; 32], [2u8; 32]);
    assert_ne!(node_hash(&a, &b), sha(&[TERM_LEAF_DOMAIN, &a, &b]), "a node is not a leaf of the same bytes");
    // A path alone does not bind the tree's size (a root of 3 leaves verifies the same hashes at size 4), so the LEAF does: it commits the
    // boundary, the revision, the index and the chunk count, and a leaf of another decision is another hash.
    let entries = [TermEntry::Rate { city: 1, amount: 2 }];
    let leaf = leaf_hash(300, 1, 0, 3, &entries);
    for (what, other) in [
        ("boundary", leaf_hash(600, 1, 0, 3, &entries)),
        ("revision", leaf_hash(300, 2, 0, 3, &entries)),
        ("index", leaf_hash(300, 1, 1, 3, &entries)),
        ("chunk count", leaf_hash(300, 1, 0, 4, &entries)),
        ("entries", leaf_hash(300, 1, 0, 3, &[TermEntry::Rate { city: 1, amount: 3 }])),
    ] {
        assert_ne!(leaf, other, "the leaf commits the {what}");
    }
}

/// ⭐ **T29 and T30 of `mechanisms.md` §11**, derived by an implementation that shares no code with the node (Python's `hashlib`): the seal's
/// digest under a given chain, and the root of three chunks. A different chain changes the digest.
#[test]
fn story_10_2_the_seal_digest_and_the_merkle_root_reproduce_the_published_vectors() {
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    let chunks = [
        vec![TermEntry::Rate { city: 0, amount: 100 }],
        vec![TermEntry::Rate { city: 5, amount: 200 }, TermEntry::Add { city: 40_000, zone: 2, amount: 5, key: [0xA2; 64] }],
        vec![TermEntry::Rate { city: 9, amount: 7 }],
    ];
    let leaves: Vec<[u8; 32]> = chunks.iter().enumerate().map(|(i, c)| leaf_hash(300, 2, i as u32, 3, c)).collect();
    assert_eq!(hex(&leaves[0]), "68bab31c6e0381d1567ac2ccedd9f2889c7fa07f904e79e6693c920c7917ac9b");
    assert_eq!(hex(&leaves[1]), "d6b71e16ded0431d2e322641381e682786f56a82bed79d642f491a012eda831d");
    assert_eq!(hex(&leaves[2]), "259a00c5e9cc2c5fef6715f5866778b290883523a4c9e2c072b2eb4646bdc86c");
    let root = merkle_root(&leaves);
    assert_eq!(hex(&root), "f7b463857f2ce6860f90aadcbb6bb4b646669e731d9b48fbaa2ef8dc26535650");
    assert_eq!(hex(&merkle_path(&leaves, 2).unwrap()[0]), "e3db1100965e8ad0f740d5b82064494f7217463d064d03bab249a9492181dcab", "chunk 2's one sibling");
    assert_eq!(hex(&empty_root()), "5d4f59dce94b09db5f91a4c419542bf68d80df8d6addd93f57c80788ea876c8b");
    let seal = TermDecisionSeal {
        boundary_epoch: 300,
        revision: 2,
        chunk_count: 3,
        merkle_root: root,
        total: 307_000_000_000_000_000,
        removals: vec![TermRemoval { city: 7, reason_code: 3, reason_text: b"no outflow in the term".to_vec() }],
        signatures: vec![],
    };
    assert_eq!(hex(&seal.digest(&[0x11; 32])), "7fc75388e80dcedff7189cc5be8a25a1ec57996c0f195ca18e3a8601537e1eda");
    assert_eq!(hex(&seal.digest(&[0x12; 32])), "318c5c9574fe2d4908c484cfc93d432c81706bdc3ee7f450273340de80c951f2", "another chain, another digest");
    // The signatures are not part of the digest, and every other field is.
    let mut signed = seal.clone();
    signed.signatures = vec![(0, [1; phase1_math::HYBRID_SIGNATURE_BYTES])];
    assert_eq!(signed.digest(&[0x11; 32]), seal.digest(&[0x11; 32]));
    for (what, change) in [
        ("boundary", Box::new(|s: &mut TermDecisionSeal| s.boundary_epoch += 300) as Box<dyn Fn(&mut TermDecisionSeal)>),
        ("revision", Box::new(|s| s.revision += 1)),
        ("chunk count", Box::new(|s| s.chunk_count += 1)),
        ("root", Box::new(|s| s.merkle_root[0] ^= 1)),
        ("total", Box::new(|s| s.total += 1)),
        ("a removal's city", Box::new(|s| s.removals[0].city += 1)),
        ("a removal's code", Box::new(|s| s.removals[0].reason_code += 1)),
        ("a removal's text", Box::new(|s| s.removals[0].reason_text[0] ^= 1)),
        ("a removal added", Box::new(|s| s.removals.push(TermRemoval { city: 8, reason_code: 0, reason_text: b"x".to_vec() }))),
    ] {
        let mut other = seal.clone();
        change(&mut other);
        assert_ne!(other.digest(&[0x11; 32]), seal.digest(&[0x11; 32]), "{what} is in the digest");
    }
}

// ---- landing a decision -------------------------------------------------------------------------------------------------

/// ⭐ **A chunked decision lands seal first, then chunks, two a block, and is complete only when the last chunk lands.** The Foundation's balance pays
/// each item's per-byte fee (`FEE_PRICE_PER_BYTE x wire_len`), which is returned to join the block's fees; and `decision_for` answers `None` until then.
#[test]
fn story_10_2_a_chunked_decision_lands_seal_first_then_chunks_and_is_complete_only_when_the_last_chunk_lands() {
    let mut rig = Rig::new();
    let entries = rate_entries(900);
    let (seal, chunks) = decision(&rig, 300, 1, &entries, vec![]);
    assert!(chunks.len() >= 3, "{} chunks", chunks.len());
    let b0 = rig.account.balance().unwrap();
    let fee = rig.apply(5, &[seal_item(&seal)]).expect("the seal lands");
    assert_eq!(fee, phase1_math::FEE_PRICE_PER_BYTE * seal.wire_len() as u128, "the derived per-byte fee");
    assert_eq!(rig.account.balance().unwrap(), b0 - fee, "the Foundation pays");
    assert_eq!(rig.account.term_seal(300).unwrap().map(|s| s.height), Some(height_in(5)));
    assert_eq!(rig.account.term_chunks_received(300).unwrap(), 0);
    assert_eq!(rig.account.decision_for(300).unwrap(), None, "a seal alone decides nothing");
    // Two a block, in a different order than the index: the order does not matter, the count does.
    let order: Vec<usize> = (0..chunks.len()).rev().collect();
    let mut epoch = 6;
    let mut landed = 0usize;
    for pair in order.chunks(phase1_math::TERM_CHUNKS_PER_BLOCK) {
        let items: Vec<TermItem> = pair.iter().map(|i| chunk_item(&chunks[*i])).collect();
        let before = rig.account.balance().unwrap();
        let fee = rig.apply(epoch, &items).expect("the chunks land");
        assert_eq!(fee, items.iter().map(|i| phase1_math::FEE_PRICE_PER_BYTE * i.wire_len() as u128).sum::<u128>());
        assert_eq!(rig.account.balance().unwrap(), before - fee);
        landed += items.len();
        assert_eq!(rig.account.term_chunks_received(300).unwrap() as usize, landed);
        if landed < chunks.len() {
            assert_eq!(rig.account.decision_for(300).unwrap(), None, "incomplete: {landed} of {}", chunks.len());
        }
        epoch += 1;
    }
    let complete = rig.account.decision_for(300).unwrap().expect("every chunk has landed");
    assert_eq!(complete.seal, seal);
    assert_eq!(complete.chunks, chunks, "in index order");
    verify_complete(&complete.seal, &complete.chunks, &rate).expect("and it is exactly what the seal says");
    // A boundary nobody sealed has no decision: the genesis schedule applies.
    assert_eq!(rig.account.decision_for(600).unwrap(), None);
}

/// A decision of removals alone, with no chunk, is complete the moment its seal lands; and sealing nothing at all is a way to withdraw.
#[test]
fn story_10_2_a_seal_with_no_chunks_is_complete_at_once_and_a_later_empty_seal_withdraws_an_earlier_decision() {
    let mut rig = Rig::new();
    let (v1, chunks) = decision(&rig, 300, 1, &rate_entries(10), vec![]);
    rig.apply(5, &[seal_item(&v1)]).unwrap();
    rig.apply(6, &chunks.iter().map(chunk_item).collect::<Vec<_>>()).unwrap();
    assert!(rig.account.decision_for(300).unwrap().is_some());
    // v2 commits to nothing and removes one city: complete as it lands, replacing v1 (whose chunks stay in the table and are never read).
    let (v2, none) = decision(&rig, 300, 2, &[], vec![removal(3)]);
    assert!(none.is_empty());
    rig.apply(280, &[seal_item(&v2)]).expect("a removal inside the window");
    let d = rig.account.decision_for(300).unwrap().expect("complete as it lands");
    assert_eq!((d.seal.revision, d.chunks.len(), d.seal.removals.len()), (2, 0, 1));
    // A seal whose total is not the ceiling less the removed city's rate is refused at once.
    let mut wrong = decision(&rig, 300, 3, &[], vec![removal(3)]).0;
    wrong.total -= 1;
    rig.sign(&mut wrong);
    assert!(matches!(rig.refusal(281, &[seal_item(&wrong)]), TermError::TotalMismatch { .. }));
}

// ---- every refusal, by name ---------------------------------------------------------------------------------------------

/// ⭐ **Acceptance: each of these is refused with a named error, and a refusal writes nothing.**
#[test]
fn story_10_2_each_refusal_is_named_and_writes_nothing() {
    let mut rig = Rig::new();
    let entries = rate_entries(900);
    let (seal, chunks) = decision(&rig, 300, 1, &entries, vec![]);
    let rows = |rig: &Rig| (rig.store.rows(), rig.account.balance());
    let must = |rig: &mut Rig, epoch: u32, items: &[TermItem], want: &dyn Fn(&TermError) -> bool, what: &str| {
        let before = rows(rig);
        let got = rig.refusal(epoch, items);
        assert!(want(&got), "{what}: {got:?}");
        assert_eq!(rows(rig), before, "{what}: a refusal writes nothing");
    };

    // A chunk before its seal.
    must(&mut rig, 5, &[chunk_item(&chunks[0])], &|e| matches!(e, TermError::NoSealForChunk { boundary: 300 }), "a chunk before its seal");

    // An unsigned seal, and a seal signed for another chain (a wrong digest).
    let mut unsigned = seal.clone();
    unsigned.signatures.clear();
    must(
        &mut rig,
        5,
        &[seal_item(&unsigned)],
        &|e| matches!(e, TermError::Signature(FoundationPaymentError::ThresholdNotMet { have: 0, need: 1 })),
        "an unsigned seal",
    );
    let mut foreign = seal.clone();
    foreign.signatures = vec![(0, rig.key.sign(&seal.digest(&[0x55; 32])).to_bytes())];
    must(&mut rig, 5, &[seal_item(&foreign)], &|e| matches!(e, TermError::Signature(FoundationPaymentError::BadSignature { index: 0 })), "a seal signed for another chain");
    let mut edited = seal.clone();
    edited.total -= 1;
    must(&mut rig, 5, &[seal_item(&edited)], &|e| matches!(e, TermError::Signature(FoundationPaymentError::BadSignature { .. })), "a seal edited after signing");
    let stranger = TestKey::from_bytes(&[9; 32]);
    let mut by_stranger = seal.clone();
    by_stranger.signatures = vec![(0, stranger.sign(&seal.digest(&rig.genesis())).to_bytes())];
    must(&mut rig, 5, &[seal_item(&by_stranger)], &|e| matches!(e, TermError::Signature(FoundationPaymentError::BadSignature { .. })), "a seal by another key");

    // A total over the ceiling is a form error, before any state.
    let mut over = seal.clone();
    over.total = u64::try_from(CITY_ACCRUAL_CEILING).unwrap() + 1;
    rig.sign(&mut over);
    must(&mut rig, 5, &[seal_item(&over)], &|e| matches!(e, TermError::CeilingExceeded { .. }), "a total over the ceiling");

    // Notice: epoch 288 is the last that lands, 289 is after the cutoff.
    must(&mut rig, 289, &[seal_item(&seal)], &|e| matches!(e, TermError::SealAfterCutoff { boundary: 300, epoch: 289 }), "a seal after the cutoff");
    // A seal for a boundary that is not the next one.
    let (far, _) = decision(&rig, 600, 1, &entries, vec![]);
    must(&mut rig, 5, &[seal_item(&far)], &|e| matches!(e, TermError::NotTheNextBoundary { boundary: 600, expected: 300, .. }), "a seal for the boundary after next");
    let mut odd = seal.clone();
    odd.boundary_epoch = 301;
    must(&mut rig, 5, &[seal_item(&odd)], &|e| matches!(e, TermError::NotATermBoundary { boundary: 301 }), "a boundary that is not a term boundary");
    let mut zero = seal.clone();
    zero.revision = 0;
    must(&mut rig, 5, &[seal_item(&zero)], &|e| matches!(e, TermError::RevisionOutOfRange { revision: 0, .. }), "revision 0");

    // Now the real seal lands, and the chunks are judged against it.
    rig.apply(5, &[seal_item(&seal)]).unwrap();
    // A tampered chunk: one entry's amount, one path hash, one index, one boundary.
    let mut tampered = chunks[0].clone();
    if let TermEntry::Rate { amount, .. } = &mut tampered.entries[0] {
        *amount += 1;
    }
    must(&mut rig, 6, &[chunk_item(&tampered)], &|e| matches!(e, TermError::ChunkNotInSeal { index: 0 }), "a tampered chunk");
    let mut bad_path = chunks[1].clone();
    bad_path.merkle_path[0][0] ^= 1;
    must(&mut rig, 6, &[chunk_item(&bad_path)], &|e| matches!(e, TermError::ChunkNotInSeal { index: 1 }), "a tampered path");
    let mut moved = chunks[0].clone();
    moved.index = 1;
    must(&mut rig, 6, &[chunk_item(&moved)], &|e| matches!(e, TermError::ChunkNotInSeal { index: 1 }), "a chunk claiming another index");
    let mut out_of_range = chunks[0].clone();
    out_of_range.index = chunks.len() as u32;
    must(&mut rig, 6, &[chunk_item(&out_of_range)], &|e| matches!(e, TermError::ChunkIndexOutOfRange { .. }), "an index past the count");
    let mut other_boundary = chunks[0].clone();
    other_boundary.boundary_epoch = 600;
    must(&mut rig, 6, &[chunk_item(&other_boundary)], &|e| matches!(e, TermError::NoSealForChunk { boundary: 600 }), "a chunk of a boundary nobody sealed");
    // A chunk in the revision's place of a different decision: the leaf commits the revision, so a chunk built for revision 2 fails revision 1.
    let (_, other_rev_chunks) = decision(&rig, 300, 2, &entries, vec![]);
    must(&mut rig, 6, &[chunk_item(&other_rev_chunks[0])], &|e| matches!(e, TermError::ChunkNotInSeal { index: 0 }), "a chunk of another revision");
    // A chunk after the cutoff.
    must(&mut rig, 289, &[chunk_item(&chunks[0])], &|e| matches!(e, TermError::ChunkAfterCutoff { boundary: 300, epoch: 289 }), "a chunk after the cutoff");

    // A duplicate: in two blocks, and twice in one.
    rig.apply(6, &[chunk_item(&chunks[0])]).unwrap();
    must(&mut rig, 7, &[chunk_item(&chunks[0])], &|e| matches!(e, TermError::DuplicateChunk { index: 0, .. }), "a duplicate index in a later block");
    must(&mut rig, 7, &[chunk_item(&chunks[1]), chunk_item(&chunks[1])], &|e| matches!(e, TermError::DuplicateChunk { index: 1, .. }), "a duplicate index in one block");
    assert_eq!(rig.account.term_chunks_received(300).unwrap(), 1, "the refused block's first chunk was not kept either");

    // A missing chunk: the last one never lands, and no decision is ever read.
    for c in &chunks[1..chunks.len() - 1] {
        rig.apply(8, &[chunk_item(c)]).unwrap();
    }
    assert_eq!(rig.account.term_chunks_received(300).unwrap() as usize, chunks.len() - 1);
    assert_eq!(rig.account.decision_for(300).unwrap(), None, "a missing chunk: the genesis schedule applies");
}

/// The per-block counts and the order, by name; and the balance that cannot pay.
#[test]
fn story_10_2_a_block_over_the_quota_or_out_of_order_or_unable_to_pay_is_refused_by_name() {
    let mut rig = Rig::new();
    let (seal, chunks) = decision(&rig, 300, 1, &rate_entries(2_000), vec![]);
    assert!(chunks.len() >= 4);
    let three: Vec<TermItem> = chunks[..3].iter().map(chunk_item).collect();
    assert_eq!(check_block_form(&three), Err(TermError::TooManyChunks { count: 3, max: phase1_math::TERM_CHUNKS_PER_BLOCK }));
    assert_eq!(rig.refusal(5, &three), TermError::TooManyChunks { count: 3, max: 2 });
    let two_seals = [seal_item(&seal), seal_item(&seal)];
    assert_eq!(check_block_form(&two_seals), Err(TermError::TooManySeals { count: 2 }));
    assert_eq!(check_block_form(&[chunk_item(&chunks[0]), seal_item(&seal)]), Err(TermError::SealNotFirst));
    assert_eq!(check_block_form(&[seal_item(&seal), chunk_item(&chunks[0]), chunk_item(&chunks[1])]), Ok(()), "a seal and two chunks is the most a block carries");
    // A seal and its first chunk in ONE block land: the seal comes first and the chunk is judged against it.
    rig.apply(5, &[seal_item(&seal), chunk_item(&chunks[0]), chunk_item(&chunks[1])]).expect("seal then two chunks");
    assert_eq!(rig.account.term_chunks_received(300).unwrap(), 2);

    // A balance that cannot pay the fee refuses the block, whole.
    let mut poor = Rig::with_balance(1);
    let (seal, _) = decision(&poor, 300, 1, &rate_entries(3), vec![]);
    let before = poor.store.rows();
    assert!(matches!(poor.refusal(5, &[seal_item(&seal)]), TermError::ExceedsBalance { balance: 1, .. }));
    assert_eq!(poor.store.rows(), before);
}

/// ⭐ **Revisions** (D-214): v1 then v2 then v1 again is refused (a replayed older seal), so is the same revision twice; revision 8 is the last
/// and 9 is refused; and an INCOMPLETE replacement seal at the cutoff gives the genesis schedule, not the earlier complete seal.
#[test]
fn story_10_2_a_replayed_older_seal_is_refused_and_an_incomplete_replacement_gives_the_genesis_schedule() {
    let mut rig = Rig::new();
    let entries = rate_entries(900);
    let (v1, c1) = decision(&rig, 300, 1, &entries, vec![]);
    rig.apply(5, &[seal_item(&v1)]).unwrap();
    for pair in c1.chunks(2) {
        rig.apply(6, &pair.iter().map(chunk_item).collect::<Vec<_>>()).unwrap();
    }
    assert_eq!(rig.account.decision_for(300).unwrap().map(|d| d.seal.revision), Some(1), "v1 is complete");
    // v2: a different decision (one more base unit), sealed but not uploaded.
    let more = rate_entries_by(900, 2);
    let (v2, c2) = decision(&rig, 300, 2, &more, vec![]);
    rig.apply(7, &[seal_item(&v2)]).unwrap();
    assert_eq!(rig.account.term_seal(300).unwrap().map(|s| s.seal.revision), Some(2), "the last seal wins");
    assert_eq!(rig.account.decision_for(300).unwrap(), None, "an incomplete replacement gives the genesis schedule, NOT v1");
    // v1 again, and v2 again: refused for ever.
    assert_eq!(rig.refusal(8, &[seal_item(&v1)]), TermError::RevisionNotNext { latest: 2, got: 1 });
    assert_eq!(rig.refusal(8, &[seal_item(&v2)]), TermError::RevisionNotNext { latest: 2, got: 2 });
    // v1's chunks no longer reach the root, and v2's chunks do; uploading v2 completes it.
    assert_eq!(rig.refusal(8, &[chunk_item(&c1[0])]), TermError::ChunkNotInSeal { index: 0 });
    for pair in c2.chunks(2) {
        rig.apply(9, &pair.iter().map(chunk_item).collect::<Vec<_>>()).unwrap();
    }
    assert_eq!(rig.account.decision_for(300).unwrap().map(|d| d.seal.revision), Some(2));
    // Revisions 3 to 8 land; the ninth is refused by name.
    for r in 3..=phase1_math::TERM_SEAL_MAX_REVISIONS {
        let (s, _) = decision(&rig, 300, r, &entries, vec![]);
        rig.apply(10, &[seal_item(&s)]).unwrap_or_else(|e| panic!("revision {r}: {e}"));
    }
    let (ninth, _) = decision(&rig, 300, phase1_math::TERM_SEAL_MAX_REVISIONS + 1, &entries, vec![]);
    assert!(matches!(rig.refusal(10, &[seal_item(&ninth)]), TermError::RevisionOutOfRange { revision: 9, max: 8 }));
}

/// ⭐ **Story 17.19 (EA-6, D-829 A5): a seal's revision is exactly the latest plus one.** The first seal is revision 1; a skip, a repeat, a regress, 0 and a ninth are
/// each refused by name and write nothing; "nothing is final before the cutoff" is unchanged: a completed decision at revision 2 is void once revision 3 is
/// sealed with no chunks, and the director answers with revision 4.
#[test]
fn seal_revision_is_latest_plus_one() {
    let mut rig = Rig::new();
    let entries = rate_entries(900);
    let seal_at = |rig: &Rig, r: u32| decision(rig, 300, r, &entries, vec![]);
    // S1/S5: the first seal must be revision 1; 2 (a skip from none), 0 and 9 are refused.
    let (two, _) = seal_at(&rig, 2);
    assert_eq!(rig.refusal(5, &[seal_item(&two)]), TermError::RevisionNotNext { latest: 0, got: 2 }, "a first seal at 2 skips 1");
    assert!(rig.account.term_seal(300).unwrap().is_none(), "nothing was written");
    let (zero, _) = seal_at(&rig, 0);
    assert!(matches!(rig.refusal(5, &[seal_item(&zero)]), TermError::RevisionOutOfRange { revision: 0, max: 8 }));
    let (nine, _) = seal_at(&rig, phase1_math::TERM_SEAL_MAX_REVISIONS + 1);
    assert!(matches!(rig.refusal(5, &[seal_item(&nine)]), TermError::RevisionOutOfRange { revision: 9, max: 8 }));
    let (v1, c1) = seal_at(&rig, 1);
    rig.apply(5, &[seal_item(&v1)]).unwrap();
    // S3: a skip.
    let (three, _) = seal_at(&rig, 3);
    assert_eq!(rig.refusal(6, &[seal_item(&three)]), TermError::RevisionNotNext { latest: 1, got: 3 });
    assert_eq!(rig.account.term_seal(300).unwrap().map(|s| s.seal.revision), Some(1), "the refused skip wrote nothing");
    // S2: the next one.
    for pair in c1.chunks(2) {
        rig.apply(6, &pair.iter().map(chunk_item).collect::<Vec<_>>()).unwrap();
    }
    let (v2, c2) = seal_at(&rig, 2);
    rig.apply(7, &[seal_item(&v2)]).unwrap();
    for pair in c2.chunks(2) {
        rig.apply(7, &pair.iter().map(chunk_item).collect::<Vec<_>>()).unwrap();
    }
    assert_eq!(rig.account.decision_for(300).unwrap().map(|d| d.seal.revision), Some(2), "revision 2 is complete");
    // S6: revision 3 with no chunks voids the completed decision (nothing is final before the cutoff) ...
    let (v3, _) = seal_at(&rig, 3);
    rig.apply(8, &[seal_item(&v3)]).unwrap();
    assert_eq!(rig.account.decision_for(300).unwrap(), None, "a higher revision with missing chunks voids the completed decision");
    // S4: a repeat and a regress.
    assert_eq!(rig.refusal(9, &[seal_item(&v3)]), TermError::RevisionNotNext { latest: 3, got: 3 });
    assert_eq!(rig.refusal(9, &[seal_item(&v2)]), TermError::RevisionNotNext { latest: 3, got: 2 });
    // ... and the director answers it with revision 4, which completes.
    let (v4, c4) = seal_at(&rig, 4);
    rig.apply(9, &[seal_item(&v4)]).unwrap();
    for pair in c4.chunks(2) {
        rig.apply(9, &pair.iter().map(chunk_item).collect::<Vec<_>>()).unwrap();
    }
    assert_eq!(rig.account.decision_for(300).unwrap().map(|d| d.seal.revision), Some(4));
}

/// ⭐ **The removal window and its cutoff** (T22): a seal that removes a city is refused outside the last two years of the term.
#[test]
fn story_10_2_a_seal_that_removes_a_city_is_refused_outside_the_removal_window() {
    let (open, closed): (Vec<u32>, Vec<u32>) = (0..=300).partition(|e| phase1_math::removal_window_open(300, *e));
    assert_eq!((open.first(), open.last()), (Some(&276), Some(&288)), "T22: epochs 276 through 288");
    assert!(closed.contains(&275) && closed.contains(&289));
    for epoch in [275u32, 289] {
        let mut rig = Rig::new();
        let (s, _) = decision(&rig, 300, 1, &[], vec![removal(3)]);
        let e = rig.refusal(epoch, &[seal_item(&s)]);
        match epoch {
            275 => assert_eq!(e, TermError::RemovalOutsideWindow { boundary: 300, epoch: 275 }),
            _ => assert_eq!(e, TermError::SealAfterCutoff { boundary: 300, epoch: 289 }),
        }
    }
    for epoch in [276u32, 288] {
        let mut rig = Rig::new();
        let (s, _) = decision(&rig, 300, 1, &[], vec![removal(3)]);
        rig.apply(epoch, &[seal_item(&s)]).unwrap_or_else(|e| panic!("epoch {epoch}: {e}"));
    }
    // A decision with no removal needs no window: epoch 5 is fine.
    let mut rig = Rig::new();
    let (s, _) = decision(&rig, 300, 1, &rate_entries(3), vec![]);
    rig.apply(5, &[seal_item(&s)]).unwrap();
}

/// The removals' form: strictly ascending, a reason that is present, readable and bounded, a city under `CITY_ID_BOUND`.
#[test]
fn story_10_2_a_removal_needs_a_public_reason_and_the_removals_are_ascending() {
    let rig = Rig::new();
    let base = decision(&rig, 300, 1, &[], vec![]).0;
    let with = |removals: Vec<TermRemoval>| TermDecisionSeal { removals, ..base.clone() };
    assert!(matches!(with(vec![removal(5), removal(5)]).check_form(), Err(TermError::RemovalsNotAscending { previous: 5, city: 5 })));
    assert!(matches!(with(vec![removal(6), removal(5)]).check_form(), Err(TermError::RemovalsNotAscending { .. })));
    assert!(matches!(with(vec![removal(65_536)]).check_form(), Err(TermError::RemovalCityOutOfBound { city: 65_536 })));
    for (text, want) in [
        (&b""[..], "missing"),
        (b"  ...  ", "missing"),
        (b"\xE2\x80\x8B", "missing"),
        (&[b'x'; 257][..], "long"),
        (b"\xFF\xFE", "not text"),
        (b"two\nlines", "not text"),
    ] {
        let r = TermRemoval { city: 1, reason_code: 0, reason_text: text.to_vec() };
        let got = with(vec![r]).check_form();
        match (want, got) {
            ("missing", Err(TermError::RemovalReasonMissing { city: 1 })) |
            ("long", Err(TermError::RemovalReasonTooLong { city: 1, len: 257, max: 256 })) |
            ("not text", Err(TermError::RemovalReasonNotText { city: 1 })) => {},
            (_, got) => panic!("{text:?}: wanted {want}, got {got:?}"),
        }
    }
    let ok = TermRemoval { city: 1, reason_code: 9, reason_text: vec![b'x'; 256] };
    assert_eq!(with(vec![ok]).check_form(), Ok(()), "exactly REMOVAL_REASON_MAX_BYTES is allowed");
}

/// The chunk's entries: ascending across chunks, never the genesis rate, a rate only for a roster city, an addition only off it, nothing for a
/// removed city, the running sum never past the total, and the exact total when the last chunk lands.
#[test]
fn story_10_2_the_entries_are_judged_against_the_roster_the_removals_the_total_and_each_other() {
    let g = |city: u32| u64::try_from(rate(city).unwrap()).unwrap();
    // Form: ascending within a chunk, under the bound, a usable key, a real zone.
    let rig = Rig::new();
    let (chunks, _) = build_chunks(300, 1, &rate_entries(5)).unwrap();
    let mut desc = chunks[0].clone();
    desc.entries.swap(0, 1);
    assert!(matches!(desc.check_form(), Err(TermError::EntriesNotAscending { .. })));
    let mut hi = chunks[0].clone();
    hi.entries = vec![TermEntry::Rate { city: 65_536, amount: 1 }];
    assert!(matches!(hi.check_form(), Err(TermError::EntryCityOutOfBound { .. })));
    let mut zone = chunks[0].clone();
    zone.entries = vec![TermEntry::Add { city: 40_000, zone: 5, amount: 1, key: TestKey::from_bytes(&[1; 32]).verifying_key().to_bytes() }];
    assert!(matches!(zone.check_form(), Err(TermError::AddZoneOutOfRange { zone: 5, .. })));
    let mut key = chunks[0].clone();
    key.entries = vec![TermEntry::Add { city: 40_000, zone: 1, amount: 1, key: [0; 64] }];
    assert!(matches!(key.check_form(), Err(TermError::AddKeyUnusable { city: 40_000 })));
    let mut empty = chunks[0].clone();
    empty.entries.clear();
    assert_eq!(empty.check_form(), Err(TermError::EmptyChunk));
    let _ = rig;

    // State: each of these is a decision the Foundation signed, so the SEAL lands and the offending CHUNK is the one refused.
    let land = |entries: Vec<TermEntry>, removals: Vec<TermRemoval>, total: Option<u64>| {
        let mut rig = Rig::new();
        let (mut seal, chunks) = decision(&rig, 300, 1, &entries, removals);
        if let Some(t) = total {
            seal.total = t;
            rig.sign(&mut seal);
        }
        rig.apply(280, &[seal_item(&seal)]).unwrap();
        let items: Vec<TermItem> = chunks.iter().map(chunk_item).collect();
        (rig, items)
    };
    // The genesis rate itself.
    let (mut rig, items) = land(vec![TermEntry::Rate { city: 2, amount: g(2) }], vec![], Some(u64::try_from(CITY_ACCRUAL_CEILING).unwrap()));
    assert_eq!(rig.refusal(281, &items), TermError::RateEntryEqualsGenesis { city: 2 });
    // A rate for a city that is not on the roster, and an addition of one that is.
    let (mut rig, items) = land(vec![TermEntry::Rate { city: 40_000, amount: 5 }], vec![], Some(10));
    assert_eq!(rig.refusal(281, &items), TermError::RateEntryNotARosterCity { city: 40_000 });
    let key = TestKey::from_bytes(&[2; 32]).verifying_key().to_bytes();
    let (mut rig, items) = land(vec![TermEntry::Add { city: 2, zone: 0, amount: 5, key }], vec![], Some(10));
    assert_eq!(rig.refusal(281, &items), TermError::AddEntryOnRoster { city: 2 });
    // An entry for a city the same seal removes.
    let (mut rig, items) = land(vec![TermEntry::Rate { city: 4, amount: g(4) + 1 }], vec![removal(4)], Some(u64::try_from(CITY_ACCRUAL_CEILING).unwrap()));
    assert_eq!(rig.refusal(281, &items), TermError::EntryForRemovedCity { city: 4 });
    // The running sum past the total: the seal says 5 and the chunk's amounts are more.
    let (mut rig, items) = land(rate_entries(3), vec![], Some(5));
    assert!(matches!(rig.refusal(281, &items), TermError::SumExceedsTotal { total: 5, .. }));
    // The exact total at completion: a seal that is a base unit off is refused when the last chunk lands, and no decision is ever read.
    let (mut rig, items) = land(rate_entries(3), vec![], Some(total_of(&rate_entries(3)) + 1));
    assert!(matches!(rig.refusal(281, &items), TermError::TotalMismatch { sealed, computed } if i128::from(sealed) == computed + 1));
    assert_eq!(rig.account.decision_for(300).unwrap(), None);
    // Ascending across chunks: chunk 1's first city must be above chunk 0's last. Swap the two chunks' cities by building the decision from two
    // overlapping city ranges.
    let rig = Rig::new();
    let first = rate_entries(300);
    let (mut seal, chunks) = decision(&rig, 300, 1, &first, vec![]);
    assert_eq!(chunks.len(), 2, "300 rate entries are two chunks");
    // Re-commit chunk 1 with cities that start BELOW chunk 0's last: build the tree over doctored entries.
    let mut doctored = chunks.clone();
    doctored[1].entries[0] = TermEntry::Rate { city: 0, amount: g(0) + 1 };
    let leaves: Vec<[u8; 32]> = doctored.iter().enumerate().map(|(i, c)| leaf_hash(300, 1, i as u32, 2, &c.entries)).collect();
    seal.merkle_root = merkle_root(&leaves);
    for (i, c) in doctored.iter_mut().enumerate() {
        c.merkle_path = merkle_path(&leaves, i).unwrap();
    }
    let mut rig = rig;
    rig.sign(&mut seal);
    rig.apply(5, &[seal_item(&seal)]).unwrap();
    rig.apply(6, &[chunk_item(&doctored[1])]).unwrap_or_else(|e| panic!("chunk 1 alone has no neighbour yet: {e}"));
    assert!(matches!(rig.refusal(7, &[chunk_item(&doctored[0])]), TermError::CitiesNotAscendingAcrossChunks { before: 0, after: 1, .. }));
}

// ---- the rewind ---------------------------------------------------------------------------------------------------------

/// ⭐ **Rewindable**: undoing the block that applied term items restores every row and the balance exactly, block by block, newest first; a block
/// that applied none has nothing to undo; and a replacement seal's rewind brings back the earlier seal.
#[test]
fn story_10_2_undoing_a_block_restores_every_row_and_the_balance_exactly() {
    let mut rig = Rig::new();
    let entries = rate_entries(900);
    let (v1, c1) = decision(&rig, 300, 1, &entries, vec![]);
    let (v2, _) = decision(&rig, 300, 2, &entries, vec![]);
    let mut states = vec![(rig.store.rows(), rig.account.balance())];
    let mut heights = Vec::new();
    for (epoch, items) in [
        (5u32, vec![seal_item(&v1)]),
        (6, vec![chunk_item(&c1[0]), chunk_item(&c1[1])]),
        (7, vec![chunk_item(&c1[2])]),
        (8, vec![seal_item(&v2)]),
    ] {
        rig.apply(epoch, &items).unwrap();
        heights.push(rig.last_height);
        states.push((rig.store.rows(), rig.account.balance()));
    }
    assert!(states.windows(2).all(|w| w[0] != w[1]), "every block changed something");
    assert_eq!(rig.account.term_seal(300).unwrap().map(|s| s.seal.revision), Some(2));
    for (i, h) in heights.iter().enumerate().rev() {
        assert!(rig.account.rollback_term_at(*h).unwrap(), "block {i} applied term items");
        assert_eq!((rig.store.rows(), rig.account.balance()), states[i], "after undoing block {i}");
        assert!(!rig.account.rollback_term_at(*h).unwrap(), "and a second undo is a no-op");
    }
    assert_eq!(rig.account.term_seal(300).unwrap(), None);
    // `undo_block` is the one statement of how a block's Foundation effects are undone, and it undoes the term items first.
    rig.apply(5, &[seal_item(&v1)]).unwrap();
    rig.account.undo_block(rig.last_height).unwrap();
    assert_eq!((rig.store.rows(), rig.account.balance()), states[0]);
}

/// A malformed undo log is refused whole and writes nothing.
#[test]
fn story_10_2_a_malformed_undo_log_is_refused_and_writes_nothing() {
    let mut rig = Rig::new();
    let (seal, _) = decision(&rig, 300, 1, &rate_entries(3), vec![]);
    rig.apply(5, &[seal_item(&seal)]).unwrap();
    let at = rig.last_height;
    let key = term_journal_key(at);
    let good = rig.store.get(&key).unwrap().unwrap();
    for bad in [good[..good.len() - 1].to_vec(), [good.clone(), vec![0]].concat(), vec![1, 2, 3]] {
        let mut store = rig.store.clone();
        store.put(&key, &bad).unwrap();
        let before = rig.store.rows();
        assert!(matches!(rig.account.rollback_term_at(at), Err(FoundationStoreError::Term(TermError::Malformed(_)))));
        assert_eq!(rig.store.rows(), before, "nothing was written");
    }
}

/// Under the `localnet-foundation-signer` feature (published, worthless key; off in every release profile) the LocalNet signer signs a seal for
/// LocalNet's own chain, and the account whose genesis set is that key accepts it. A default-features build has no `sign_seal` at all.
#[cfg(feature = "localnet-foundation-signer")]
#[test]
fn story_10_2_the_localnet_signer_signs_a_seal_for_localnet_alone() {
    let set = FoundationSignerSet::genesis();
    let mut store = Shared::default();
    store.put(&SIGNERS_KEY, &set.encode()).unwrap();
    store.put(&BALANCE_KEY, &(1_000_000 * COIN).to_be_bytes()).unwrap();
    store.put(&SETTLED_KEY, &0u64.to_be_bytes()).unwrap();
    let mut account = FoundationAccount::load(Box::new(store), &set).unwrap();
    let (mut seal, _) = decision(&Rig::new(), 300, 1, &rate_entries(3), vec![]);
    crate::chain_storage::foundation::localnet_signer::sign_seal(&mut seal);
    account.apply_term_items(height_in(5), &[seal_item(&seal)], &rate).expect("the LocalNet signer's seal lands on LocalNet");
    assert!(account.term_seal(300).unwrap().is_some());
    // And the same seal is a bad signature on any other chain.
    let digest_elsewhere = seal.digest(&[0x77; 32]);
    assert_ne!(digest_elsewhere, seal.digest(&crate::blocks::genesis_block::agc_genesis_id(tari_common::configuration::Network::LocalNet)));
}

/// A height's undo log is written once: a second apply at the same height is refused by name, before anything is judged or written, and the first
/// block's rewind is still exact.
#[test]
fn story_10_2_a_second_apply_at_one_height_is_refused_and_writes_nothing() {
    let mut rig = Rig::new();
    let (seal, chunks) = decision(&rig, 300, 1, &rate_entries(900), vec![]);
    let start = (rig.store.rows(), rig.account.balance());
    rig.apply(5, &[seal_item(&seal)]).unwrap();
    let after_first = (rig.store.rows(), rig.account.balance());
    let again = rig.account.apply_term_items(rig.last_height, &[chunk_item(&chunks[0])], &rate);
    assert!(matches!(again, Err(FoundationStoreError::Term(TermError::JournalAlreadyExists { height })) if height == rig.last_height), "{again:?}");
    assert_eq!((rig.store.rows(), rig.account.balance()), after_first, "nothing was written");
    assert!(!TermError::JournalAlreadyExists { height: 1 }.is_a_verdict_on_a_block(), "a machine's inconsistency, not the block's fault");
    rig.account.rollback_term_at(rig.last_height).unwrap();
    assert_eq!((rig.store.rows(), rig.account.balance()), start, "the first block's rewind is still exact");
}

// ======================================================================================================================================
// Story 10.3 (D-208, D-211, D-214): a sealed decision becomes the city's entitlement. The resolver reads the decision store of Story 10.2 through a
// second, read-only view; `phase1_math::entitlement` is the one function that computes (NFR4). These tests drive the REAL store (this rig's
// account applies seals and chunks and rewinds them) and read what a `CityCounters` says.
//   cd node && cargo test --release -p tari_core --lib story_10_3 -- --test-threads=1
// ======================================================================================================================================
mod story_10_3 {
    use std::collections::BTreeMap;

    use phase1_math::{entitlement, TermSchedule, DECISION_TERM_EPOCHS};

    use super::*;
    use crate::chain_storage::{
        city_counters::{CityCounters, CityError},
        mint::{check_entitlement, total_accrued},
    };

    /// A `CityCounters` over a genesis block whose term decisions are read from `rig`'s store.
    fn counters_over(rig: &Rig) -> CityCounters {
        let set = FoundationSignerSet::new(vec![rig.key.verifying_key().to_bytes()], 1).unwrap();
        let mut c = CityCounters::in_memory();
        c.write_genesis_roster().unwrap();
        c.begin_block(0).unwrap();
        c.commit_block().unwrap();
        c.set_term_source(crate::chain_storage::term_resolver::TermResolver::new(FoundationAccount::load(Box::new(rig.store.clone()), &set).unwrap()));
        c
    }

    fn genesis_rate(city: u32) -> u64 {
        u64::try_from(rate(city).unwrap()).unwrap()
    }

    /// A roster city's own genesis rate in base units (Story 1.24: what `entitlement` and `deposit_in` take; it was the zone index).
    fn own_rate(city: u32) -> u128 {
        Roster::frozen().unwrap().get(city).unwrap().genesis_rate()
    }

    /// Lands a whole decision for `boundary`: its seal in one block at `seal_epoch`, then its chunks two a block at `chunk_epoch`.
    fn land(rig: &mut Rig, seal_epoch: u32, chunk_epoch: u32, seal: &TermDecisionSeal, chunks: &[TermDecisionChunk]) {
        rig.apply(seal_epoch, &[seal_item(seal)]).unwrap();
        for pair in chunks.chunks(phase1_math::TERM_CHUNKS_PER_BLOCK) {
            rig.apply(chunk_epoch, &pair.iter().map(chunk_item).collect::<Vec<_>>()).unwrap();
        }
    }

    /// The definition written out epoch by epoch with ONE floor at the end, independent of `entitlement`'s shortcut and of the node: a city
    /// accrues `rate` for each epoch of `[0, now)`, `rate` being the decided amount of the epoch's term or the city's genesis rate.
    fn spec(city: u32, decided: &BTreeMap<u32, BTreeMap<u32, u64>>, now: u32) -> u128 {
        let mut numerator: u128 = 0;
        for e in 0..now {
            let term = e / DECISION_TERM_EPOCHS;
            let amount = decided.get(&term).and_then(|t| t.get(&city)).copied().unwrap_or_else(|| genesis_rate(city));
            numerator += u128::from(amount);
        }
        numerator / 12
    }

    /// The model's schedule for `city`, built from the expected tables (not from the node).
    fn model_schedule(city: u32, decided: &BTreeMap<u32, BTreeMap<u32, u64>>) -> TermSchedule {
        TermSchedule::new(decided.iter().filter_map(|(term, t)| t.get(&city).map(|a| (*term, u128::from(*a)))).collect()).unwrap()
    }

    fn table_of(entries: &[TermEntry]) -> BTreeMap<u32, u64> {
        entries.iter().map(|e| (e.city(), e.amount())).collect()
    }

    /// A tiny deterministic generator (xorshift64*), so the randomised test replays.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }

        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
    }

    /// Entries that LOWER a random set of cities below `2,500` and, half the time, raise one other city by exactly what was lowered, so the
    /// decision sits AT the ceiling (a redistribution).
    fn random_entries(rng: &mut Rng) -> Vec<TermEntry> {
        let mut chosen = BTreeMap::new();
        for _ in 0..(1 + rng.below(40)) {
            let city = rng.below(2_500) as u32;
            let g = genesis_rate(city);
            chosen.insert(city, g - 1 - rng.below(g - 1));
        }
        let lowered: u64 = chosen.iter().map(|(c, a)| genesis_rate(*c) - a).sum();
        let mut entries: Vec<TermEntry> = chosen.iter().map(|(c, a)| TermEntry::Rate { city: *c, amount: *a }).collect();
        if rng.below(2) == 0 {
            let city = 2_500 + rng.below(26_000) as u32; // below 28,414 (D-808's roster; it was 30,000 at 34,100)
            entries.push(TermEntry::Rate { city, amount: genesis_rate(city) + lowered });
        }
        entries.sort_by_key(TermEntry::city);
        entries
    }

    /// ⭐ **Acceptance (I13): a randomised chain of decisions, node vs the model, equal at every epoch for every city touched** and for cities
    /// the decisions never named, across two boundaries, with a decision replaced before its cutoff, a decided term followed by a lapsed one, and
    /// the whole-roster total.
    #[test]
    fn story_10_3_differential_the_node_equals_the_specification_and_the_model_at_every_epoch() {
        for seed in 1..=6u64 {
            let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let mut rig = Rig::new();
            let mut decided: BTreeMap<u32, BTreeMap<u32, u64>> = BTreeMap::new();

            // Term 1 (boundary 300): a first decision, and (on even seeds) a replacement before the cutoff at 288.
            let first = random_entries(&mut rng);
            let (seal, chunks) = decision(&rig, 300, 1, &first, vec![]);
            land(&mut rig, 100, 101, &seal, &chunks);
            let mut winner = first;
            if seed % 2 == 0 {
                let second = random_entries(&mut rng);
                let (seal, chunks) = decision(&rig, 300, 2, &second, vec![]);
                land(&mut rig, 200, 201, &seal, &chunks);
                winner = second;
            }
            decided.insert(1, table_of(&winner));
            // Term 2 (boundary 600): decided on seeds divisible by 3, otherwise it lapses to the genesis schedule.
            if seed % 3 == 0 {
                let third = random_entries(&mut rng);
                let (seal, chunks) = decision(&rig, 600, 1, &third, vec![]);
                land(&mut rig, 400, 401, &seal, &chunks);
                decided.insert(2, table_of(&third));
            }

            let mut sample: Vec<u32> = decided.values().flat_map(|t| t.keys().copied()).collect();
            sample.extend((0..20).map(|_| rng.below(28_414) as u32)); // cities no decision named
            sample.extend([0, 1, 28_413]);
            sample.sort_unstable();
            sample.dedup();

            let mut c = counters_over(&rig);
            c.begin_block(1).unwrap();
            for city in &sample {
                c.credit(*city, 7 * COIN).unwrap();
            }
            c.commit_block().unwrap();
            let epochs = [0u32, 1, 12, 150, 287, 299, 300, 301, 302, 450, 599, 600, 601, 900];
            for city in &sample {
                for e in epochs {
                    let want = spec(*city, &decided, e) + 7 * COIN;
                    assert_eq!(c.available(*city, e).unwrap(), want, "seed {seed} city {city} epoch {e}: node vs the specification");
                    let model = entitlement(own_rate(*city), &model_schedule(*city, &decided), e, 0).unwrap();
                    assert_eq!(model + 7 * COIN, want, "seed {seed} city {city} epoch {e}: the model vs the specification");
                }
            }
            for e in [299u32, 300, 301, 601, 900] {
                let model: u128 = (0..28_414u32)
                    .map(|city| entitlement(own_rate(city), &model_schedule(city, &decided), e, 0).unwrap())
                    .sum();
                assert_eq!(total_accrued(&c, e).unwrap(), model, "seed {seed}: the roster total at epoch {e}");
                assert!(check_entitlement(&c, e).unwrap().is_none(), "seed {seed} epoch {e}");
            }
        }
    }

    /// ⭐ **No decision: byte-for-byte as before.** Every city's `available` is the genesis schedule's, the resolver writes nothing to the store, and a
    /// city row has no new byte (the schedule is never stored).
    #[test]
    fn story_10_3_with_no_decision_the_node_behaves_as_before_and_writes_nothing() {
        let rig = Rig::new();
        let rows = rig.store.rows();
        let mut c = counters_over(&rig);
        c.begin_block(1).unwrap();
        c.open_epoch_all(450).unwrap();
        c.commit_block().unwrap();
        for city in [0u32, 5, 777, 28_413] {
            for e in [450u32, 451, 1_000] {
                assert_eq!(c.available(city, e).unwrap(), phase1_math::deposit_in(own_rate(city), e, 0).unwrap());
            }
            assert_eq!(c.state(city).unwrap().epoch_cap, phase1_math::deposit_in(own_rate(city), 450, 0).unwrap() / 10);
        }
        assert_eq!(total_accrued(&c, 301).unwrap(), (0..28_414u32).map(|k| phase1_math::deposit_in(own_rate(k), 301, 0).unwrap()).sum::<u128>());
        assert_eq!(rig.store.rows(), rows, "reading entitlement writes nothing");
    }

    /// ⭐ **A lower decision lowers entitlement from its boundary only; the cap is a plain 10 % of a term-aware `available` and `open_epoch`
    /// stores it.** Nothing accrued before the boundary changes, and the cap snapshot taken before the decision became effective is untouched.
    #[test]
    fn story_10_3_a_lower_decision_binds_from_its_boundary_and_the_cap_follows_available() {
        let mut rig = Rig::new();
        let entries = vec![TermEntry::Rate { city: 0, amount: genesis_rate(0) / 2 }];
        let (seal, chunks) = decision(&rig, 300, 1, &entries, vec![]);
        land(&mut rig, 10, 11, &seal, &chunks);
        let mut c = counters_over(&rig);
        for e in [0u32, 100, 299, 300] {
            assert_eq!(c.available(0, e).unwrap(), phase1_math::deposit_in(own_rate(0), e, 0).unwrap(), "epoch {e}: before the boundary nothing changes");
        }
        assert!(c.available(0, 301).unwrap() < phase1_math::deposit_in(own_rate(0), 301, 0).unwrap());
        assert_eq!(c.available(1, 301).unwrap(), phase1_math::deposit_in(own_rate(1), 301, 0).unwrap(), "another city is untouched");
        c.begin_block(1).unwrap();
        c.open_epoch(0, 299).unwrap();
        let before = c.state(0).unwrap().epoch_cap;
        c.open_epoch(0, 450).unwrap();
        let s = c.state(0).unwrap();
        assert_eq!(s.epoch_cap, c.available(0, 450).unwrap() / 10, "the stored cap is a plain 10 % of the term-aware available");
        assert_eq!(before, phase1_math::deposit_in(own_rate(0), 299, 0).unwrap() / 10);
        assert!(s.epoch_cap < phase1_math::deposit_in(own_rate(0), 450, 0).unwrap() / 10);
    }

    /// A redistribution at exactly the ceiling lands, and moves the entitlement of both cities, nothing else.
    #[test]
    fn story_10_3_a_redistribution_at_exactly_the_ceiling_moves_two_cities_and_nothing_else() {
        let mut rig = Rig::new();
        let (a, b) = (0u32, 1u32);
        let moved = genesis_rate(a) / 4;
        let entries = vec![
            TermEntry::Rate { city: a, amount: genesis_rate(a) - moved },
            TermEntry::Rate { city: b, amount: genesis_rate(b) + moved },
        ];
        let (seal, chunks) = decision(&rig, 300, 1, &entries, vec![]);
        assert_eq!(u128::from(seal.total), phase1_math::CITY_ACCRUAL_CEILING, "AT the ceiling");
        land(&mut rig, 20, 21, &seal, &chunks);
        let c = counters_over(&rig);
        let decided = BTreeMap::from([(1u32, table_of(&entries))]);
        for city in [a, b, 2, 500] {
            assert_eq!(c.available(city, 360).unwrap(), spec(city, &decided, 360), "city {city}");
        }
        assert!(c.available(a, 360).unwrap() < phase1_math::deposit_in(own_rate(a), 360, 0).unwrap());
        assert!(c.available(b, 360).unwrap() > phase1_math::deposit_in(own_rate(b), 360, 0).unwrap());
    }

    /// ⭐ **D-211: nothing is final until the cutoff.** The last seal before it wins, and an incomplete REPLACEMENT gives the genesis schedule, not the
    /// seal it replaced.
    #[test]
    fn story_10_3_the_last_seal_before_the_cutoff_wins_and_an_incomplete_replacement_gives_the_genesis_schedule() {
        let mut rig = Rig::new();
        let first = vec![TermEntry::Rate { city: 0, amount: genesis_rate(0) - 100 }];
        let second = vec![TermEntry::Rate { city: 0, amount: genesis_rate(0) - 200 }];
        let c = counters_over(&rig);
        let genesis_at = c.available(0, 400).unwrap();
        let (s1, c1) = decision(&rig, 300, 1, &first, vec![]);
        land(&mut rig, 10, 11, &s1, &c1);
        let one = c.available(0, 400).unwrap();
        assert_eq!(one, spec(0, &BTreeMap::from([(1, table_of(&first))]), 400), "the first decision binds (the resolver was reading before it landed)");
        assert!(one < genesis_at);
        let (s2, c2) = decision(&rig, 300, 2, &second, vec![]);
        land(&mut rig, 100, 101, &s2, &c2);
        assert_eq!(c.available(0, 400).unwrap(), spec(0, &BTreeMap::from([(1, table_of(&second))]), 400), "the second replaces it");
        // A third seal whose chunks never land: nothing decided, NOT the second.
        let third = vec![TermEntry::Rate { city: 0, amount: genesis_rate(0) - 300 }];
        let (s3, _c3) = decision(&rig, 300, 3, &third, vec![]);
        rig.apply(150, &[seal_item(&s3)]).unwrap();
        assert_eq!(c.available(0, 400).unwrap(), genesis_at, "an incomplete replacement is the genesis schedule");
    }

    /// A decision lasts one term: the next term accrues at the genesis rate again, with no action, and the amount accrued stays.
    #[test]
    fn story_10_3_a_one_term_decision_lapses_to_the_genesis_schedule_at_the_next_boundary() {
        let mut rig = Rig::new();
        let entries = vec![TermEntry::Rate { city: 4, amount: 1 }];
        let (seal, chunks) = decision(&rig, 300, 1, &entries, vec![]);
        land(&mut rig, 10, 11, &seal, &chunks);
        let c = counters_over(&rig);
        let (a, b, d) = (c.available(4, 600).unwrap(), c.available(4, 601).unwrap(), c.available(4, 602).unwrap());
        assert!(b > a, "the genesis schedule is back at the boundary");
        assert_eq!(b - a, phase1_math::deposit_in(own_rate(4), 601, 600).unwrap());
        assert_eq!(d - b, phase1_math::deposit_in(own_rate(4), 602, 601).unwrap());
        assert_eq!(c.available(4, 300).unwrap(), phase1_math::deposit_in(own_rate(4), 300, 0).unwrap(), "nothing accrued before the boundary changed");
    }

    /// ⭐ **D-214: a city fully minted at epoch 299, then decided to zero: the mint invariant holds at 301** (entitlement never falls).
    #[test]
    fn story_10_3_a_city_fully_minted_at_299_and_decided_to_zero_keeps_the_mint_invariant_at_301() {
        let mut rig = Rig::new();
        let city = 4u32;
        let entries = vec![TermEntry::Rate { city, amount: 0 }];
        let (seal, chunks) = decision(&rig, 300, 1, &entries, vec![]);
        land(&mut rig, 10, 11, &seal, &chunks);
        let mut c = counters_over(&rig);
        let accrued = phase1_math::deposit_in(own_rate(city), 299, 0).unwrap();
        c.tamper_state(city, |s| {
            s.outflow = accrued;
            s.minted = accrued;
        });
        for e in [299u32, 300, 301, 450, 600, 601] {
            assert!(check_entitlement(&c, e).unwrap().is_none(), "epoch {e}");
        }
        assert_eq!(c.available(city, 301).unwrap(), c.available(city, 300).unwrap(), "a zero term accrues nothing more");
    }

    /// ⭐ **Reorg (I12): a decision sealed in the losing branch is gone after the rewind, every entitlement is the winner's, and the resolver that
    /// read the loser's table does not serve it again.**
    #[test]
    fn story_10_3_a_decision_in_the_losing_branch_is_gone_after_the_rewind_and_the_winners_takes_its_place() {
        let mut rig = Rig::new();
        let c = counters_over(&rig);
        let genesis_at = c.available(0, 450).unwrap();
        let start = rig.store.rows();

        let loser = vec![TermEntry::Rate { city: 0, amount: genesis_rate(0) - 1_000 }, TermEntry::Rate { city: 3, amount: 5 }];
        let (ls, lc) = decision(&rig, 300, 1, &loser, vec![]);
        land(&mut rig, 50, 51, &ls, &lc);
        assert!(c.available(0, 450).unwrap() < genesis_at, "the loser's decision binds while it is the tip");
        let loser_3 = c.available(3, 450).unwrap();

        // Rewind every block of the losing branch, newest first.
        let mut undone = 0;
        for height in (0..rig.applied).map(|i| height_in(if i == 0 { 50 } else { 51 }) + i).rev() {
            assert!(rig.account.rollback_term_at(height).unwrap());
            undone += 1;
        }
        assert_eq!(undone, rig.applied);
        assert_eq!(rig.store.rows(), start, "the store is exactly what it was");
        assert_eq!(c.available(0, 450).unwrap(), genesis_at, "the entitlement returned to the genesis schedule");
        assert_ne!(loser_3, c.available(3, 450).unwrap());
        assert_eq!(c.available(3, 450).unwrap(), phase1_math::deposit_in(own_rate(3), 450, 0).unwrap());

        // The winner's branch seals something else; the same resolver serves it.
        let mut winner_rig = rig;
        winner_rig.applied = 0;
        let winner = vec![TermEntry::Rate { city: 0, amount: genesis_rate(0) - 500 }];
        let (ws, wc) = decision(&winner_rig, 300, 1, &winner, vec![]);
        land(&mut winner_rig, 60, 61, &ws, &wc);
        assert_eq!(c.available(0, 450).unwrap(), spec(0, &BTreeMap::from([(1, table_of(&winner))]), 450));
        assert_eq!(c.available(3, 450).unwrap(), phase1_math::deposit_in(own_rate(3), 450, 0).unwrap(), "and nothing of the loser's survives");
    }

    /// Plants `row` as the seal row of `boundary` straight into the store (a stored seal is `height ‖ wire`).
    fn plant_seal(rig: &Rig, seal: &TermDecisionSeal) {
        let mut row = 1u64.to_be_bytes().to_vec();
        TermItem::Seal(seal.clone()).write_wire(&mut row);
        let mut key = vec![0x40u8];
        key.extend_from_slice(&seal.boundary_epoch.to_be_bytes());
        let mut store = rig.store.clone();
        store.put(&key, &row).unwrap();
    }

    /// ⭐ **A stored decision that fails `verify_complete` is an error, never a silent fall back to the genesis schedule** (review finding 2):
    /// the seal's total is altered in the store after a valid decision landed, so the chunks no longer add up to it.
    #[test]
    fn story_10_3_a_stored_decision_that_fails_verify_complete_is_a_named_error_not_the_genesis_schedule() {
        let mut rig = Rig::new();
        let entries = vec![TermEntry::Rate { city: 0, amount: genesis_rate(0) - 5 }];
        let (mut seal, chunks) = decision(&rig, 300, 1, &entries, vec![]);
        land(&mut rig, 10, 11, &seal, &chunks);
        assert!(counters_over(&rig).available(0, 450).is_ok(), "the valid decision reads");
        seal.total += 1; // the chunks sum to one less: TotalMismatch
        plant_seal(&rig, &seal);
        let c = counters_over(&rig);
        assert!(matches!(c.available(0, 450), Err(CityError::Terms(_))), "{:?}", c.available(0, 450));
        assert!(matches!(c.available(7, 450), Err(CityError::Terms(_))), "any city: the store is corrupt, not one city");
        assert!(matches!(total_accrued(&c, 450), Err(CityError::Terms(_))));
        assert!(matches!(check_entitlement(&c, 450), Err(CityError::Terms(_))));
    }

    /// The resolver refuses a stored boundary that is 0 or not a multiple of the term length, and a term source with no roster.
    #[test]
    fn story_10_3_a_malformed_boundary_or_a_missing_roster_is_an_error() {
        let rig = Rig::new();
        let (mut seal, _) = decision(&rig, 300, 1, &[], vec![]);
        for bad in [0u32, 301] {
            seal.boundary_epoch = bad;
            plant_seal(&rig, &seal);
            let c = counters_over(&rig);
            assert!(matches!(c.available(0, 450), Err(CityError::Terms(_))), "boundary {bad}");
            let mut key = vec![0x40u8];
            key.extend_from_slice(&bad.to_be_bytes());
            let mut store = rig.store.clone();
            store.delete(&key).unwrap();
        }
        assert!(counters_over(&rig).available(0, 450).is_ok(), "with the planted rows gone it reads again");
        let set = FoundationSignerSet::new(vec![rig.key.verifying_key().to_bytes()], 1).unwrap();
        let mut no_roster = CityCounters::in_memory();
        no_roster.set_term_source(crate::chain_storage::term_resolver::TermResolver::new(FoundationAccount::load(Box::new(rig.store.clone()), &set).unwrap()));
        assert!(matches!(no_roster.term_tables(), Err(CityError::Terms(_))), "a term source with no roster is an error, not the empty schedule");
    }

    /// A removal in the decision store is NOT a flag until `CityCounters::apply_removals` writes it (Story 10.5, at the end of the epoch before the
    /// boundary): the resolver alone leaves the city accruing at its genesis rate, and a rate entry beside it (and, since Story 10.4, an addition)
    /// still binds.
    #[test]
    fn story_10_3_a_removal_in_the_store_is_no_flag_until_apply_removals_writes_it() {
        let mut rig = Rig::new();
        let entries = vec![
            TermEntry::Rate { city: 1, amount: genesis_rate(1) - 6 },
            TermEntry::Add { city: 28_414, zone: 2, amount: 5, key: TestKey::from_bytes(&[3; 32]).verifying_key().to_bytes() },
        ];
        let (seal, chunks) = decision(&rig, 300, 1, &entries, vec![removal(2)]);
        land(&mut rig, 280, 281, &seal, &chunks);
        let c = counters_over(&rig);
        assert_eq!(c.available(2, 450).unwrap(), phase1_math::deposit_in(own_rate(2), 450, 0).unwrap(), "a removal is a flag only once apply_removals wrote it");
        assert!(c.available(1, 450).unwrap() < phase1_math::deposit_in(own_rate(1), 450, 0).unwrap());
        assert_eq!(DECISION_TERM_EPOCHS, 300);
    }

    // ==================================================================================================================================
    // Story 10.4 (D-208, D-211, D-215 item 2): a decision ADDS a city. It is read from the decision store like a rate entry (no second table, no
    // apply step), admitted at its boundary, and accrues zero in a term with no decision.
    //   cd node && cargo test --release -p tari_core --lib story_10_4 -- --test-threads=1
    // ==================================================================================================================================

    /// A usable hybrid public key made from a one-byte seed (so the tests can also sign with it; Story 23.3).
    fn key_of(n: u8) -> phase1_math::CityPublicKey {
        TestKey::from_bytes(&[n; 32]).verifying_key().to_bytes()
    }

    /// The decision that adds the cities in `adds` (each `(city, amount, key seed)`, zone 2) and LOWERS city 0 by their sum, so it sits at the
    /// ceiling: the Foundation can redistribute, never raise.
    fn adding(rig: &Rig, boundary: u32, revision: u32, adds: &[(u32, u64, u8)]) -> (TermDecisionSeal, Vec<TermDecisionChunk>) {
        let sum: u64 = adds.iter().map(|(_, a, _)| *a).sum();
        let mut entries = vec![TermEntry::Rate { city: 0, amount: genesis_rate(0) - sum }];
        entries.extend(adds.iter().map(|(city, amount, k)| TermEntry::Add { city: *city, zone: 2, amount: *amount, key: key_of(*k) }));
        decision(rig, boundary, revision, &entries, vec![])
    }

    const ADDED: u32 = phase1_math::CITY_COUNT as u32;

    /// ⭐ **Add at the boundary: zero in the epoch of admission, one twelfth the next** (`mechanisms.md` §3 item 7, D-14: rounded once), and zero in
    /// every epoch before it. The city is on the live roster from the moment its decision is complete, a destination from its boundary only.
    #[test]
    fn story_10_4_an_added_city_accrues_zero_in_its_admission_epoch_and_a_twelfth_the_next() {
        let mut rig = Rig::new();
        let (seal, chunks) = adding(&rig, 300, 1, &[(ADDED, 1_000, 11)]);
        land(&mut rig, 280, 281, &seal, &chunks);
        let c = counters_over(&rig);
        assert_eq!(c.live_len().unwrap(), phase1_math::CITY_COUNT + 1);
        assert_eq!(c.available(ADDED, 299).unwrap(), 0, "before the boundary");
        assert_eq!(c.available(ADDED, 300).unwrap(), 0, "the epoch of admission accrues nothing");
        assert_eq!(c.available(ADDED, 301).unwrap(), 1_000 / 12, "one twelfth the next epoch");
        assert_eq!(c.available(ADDED, 312).unwrap(), 1_000, "a full year, rounded once");
        // The model says the same thing: the added city's entitlement is `entitlement` under `TermSchedule::added`.
        let sched = TermSchedule::added(vec![(1, 1_000)]).unwrap();
        for now in [300u32, 301, 313, 599, 600, 900] {
            assert_eq!(c.available(ADDED, now).unwrap(), entitlement(0, &sched, now, 300).unwrap(), "epoch {now}");
        }
        // The decision lowers city 0 by the same amount: nothing was raised.
        let lowered = TermSchedule::new(vec![(1, u128::from(genesis_rate(0) - 1_000))]).unwrap();
        assert_eq!(c.available(0, 301).unwrap(), entitlement(own_rate(0), &lowered, 301, 0).unwrap(), "city 0 binds from its boundary, not before");
        assert_eq!(c.available(0, 300).unwrap(), phase1_math::deposit_in(own_rate(0), 300, 0).unwrap());
    }

    /// ⭐ **In a term with no decision an added city accrues ZERO** (D-215 item 2), and a LATER decision may re-rate it (a rate entry for an
    /// added city, default zero), the total counting it.
    #[test]
    fn story_10_4_an_added_city_accrues_zero_in_an_undecided_term_and_a_later_decision_may_rate_it() {
        let mut rig = Rig::new();
        let (seal, chunks) = adding(&rig, 300, 1, &[(ADDED, 120, 11)]);
        land(&mut rig, 280, 281, &seal, &chunks);
        let c = counters_over(&rig);
        assert_eq!(c.available(ADDED, 600).unwrap(), 3_000, "the whole decided term: 300 epochs of 10");
        assert_eq!(c.available(ADDED, 900).unwrap(), 3_000, "no decision for term 2: nothing more accrues, NOT the zone's genesis rate");
        // The next decision (boundary 600) gives it 240 a year, lowering city 0 by the same: a rate entry for the added city.
        let entries = vec![
            TermEntry::Rate { city: 0, amount: genesis_rate(0) - 240 },
            TermEntry::Rate { city: ADDED, amount: 240 },
        ];
        let (seal2, chunks2) = decision(&rig, 600, 1, &entries, vec![]);
        land(&mut rig, 580, 581, &seal2, &chunks2);
        let c = counters_over(&rig);
        assert_eq!(c.available(ADDED, 900).unwrap(), 3_000 + 6_000, "term 2 decided at 240 a year");
        assert_eq!(c.available(ADDED, 1_200).unwrap(), 3_000 + 6_000, "and term 3 is undecided again: zero");
        // A rate entry of zero for an added city is "equal to its default", refused like a genesis-rate entry; and one for an id nobody added is refused.
        let mut rig2 = Rig::new();
        let (s, ch) = adding(&rig2, 300, 1, &[(ADDED, 120, 11)]);
        land(&mut rig2, 280, 281, &s, &ch);
        let zero = vec![TermEntry::Rate { city: ADDED, amount: 0 }];
        let (s2, ch2) = decision(&rig2, 600, 1, &zero, vec![]);
        rig2.apply(580, &[seal_item(&s2)]).unwrap();
        assert_eq!(rig2.refusal(581, &[chunk_item(&ch2[0])]), TermError::RateEntryEqualsGenesis { city: ADDED });
        let nobody = vec![TermEntry::Rate { city: 0, amount: genesis_rate(0) - 5 }, TermEntry::Rate { city: ADDED + 1, amount: 5 }];
        let (s3, ch3) = decision(&rig2, 600, 2, &nobody, vec![]);
        rig2.apply(582, &[seal_item(&s3)]).unwrap();
        assert_eq!(rig2.refusal(583, &[chunk_item(&ch3[0])]), TermError::RateEntryNotARosterCity { city: ADDED + 1 });
    }

    /// ⭐ **The ceiling counts added cities** (`mechanisms.md` §3 item 9): an addition with nothing lowered to pay for it is over `CITY_ACCRUAL_CEILING`
    /// and the seal is refused; a seal whose total hides an addition is refused when its last chunk lands.
    #[test]
    fn story_10_4_the_ceiling_counts_added_cities() {
        let mut rig = Rig::new();
        let entries = vec![TermEntry::Add { city: ADDED, zone: 2, amount: 1, key: key_of(11) }];
        let (seal, _) = decision(&rig, 300, 1, &entries, vec![]);
        assert_eq!(seal.total as u128, CITY_ACCRUAL_CEILING + 1, "the genesis schedule IS the ceiling, so one more base unit is over it");
        assert!(matches!(rig.refusal(280, &[seal_item(&seal)]), TermError::CeilingExceeded { .. }));
        // The same addition, paid for by lowering city 0, is at the ceiling and lands.
        let (ok, chunks) = adding(&rig, 300, 1, &[(ADDED, 1, 11)]);
        assert_eq!(ok.total as u128, CITY_ACCRUAL_CEILING);
        land(&mut rig, 280, 281, &ok, &chunks);
        // A seal that says the ceiling while its chunks add one more is refused at completion (TotalMismatch), and nothing completes.
        let mut rig = Rig::new();
        let (mut hidden, chunks) = adding(&rig, 300, 1, &[(ADDED, 5, 11)]);
        hidden.total -= 5;
        rig.sign(&mut hidden);
        rig.apply(280, &[seal_item(&hidden)]).unwrap();
        assert!(matches!(rig.refusal(281, &[chunk_item(&chunks[0])]), TermError::SumExceedsTotal { .. } | TermError::TotalMismatch { .. }));
    }

    /// ⭐ **Ids are strictly sequential and never reused**: a duplicate of an earlier addition, a gap, a skip back and the genesis roster's own ids
    /// are each refused by name; an id past the circuit's bound is refused by its own name, before any state is read.
    #[test]
    fn story_10_4_a_duplicate_a_gap_and_an_id_past_the_circuit_bound_are_refused_by_name() {
        let mut rig = Rig::new();
        let (seal, chunks) = adding(&rig, 300, 1, &[(ADDED, 10, 11), (ADDED + 1, 10, 12)]);
        land(&mut rig, 280, 281, &seal, &chunks);
        assert_eq!(counters_over(&rig).live_len().unwrap(), phase1_math::CITY_COUNT + 2);
        // The next decision (boundary 600), judged against the two that exist.
        let try_add = |rig: &mut Rig, revision: u32, adds: &[(u32, u64, u8)], epoch: u32| -> TermError {
            let (s, ch) = adding(rig, 600, revision, adds);
            rig.apply(epoch, &[seal_item(&s)]).unwrap();
            rig.refusal(epoch + 1, &[chunk_item(&ch[0])])
        };
        assert_eq!(try_add(&mut rig, 1, &[(ADDED, 10, 13)], 570), TermError::AddEntryAlreadyAdded { city: ADDED }, "a city id is never reused");
        assert_eq!(try_add(&mut rig, 2, &[(ADDED + 1, 10, 13)], 572), TermError::AddEntryAlreadyAdded { city: ADDED + 1 }, "nor the last one");
        assert_eq!(
            try_add(&mut rig, 3, &[(ADDED + 3, 10, 13)], 574),
            TermError::AddNotSequential { city: ADDED + 3, expected: ADDED + 2 },
            "a gap: the next free id is 28,538 (ADDED + 2)"
        );
        assert_eq!(
            try_add(&mut rig, 4, &[(ADDED + 2, 10, 13), (ADDED + 4, 10, 14)], 576),
            TermError::AddNotSequential { city: ADDED + 4, expected: ADDED + 3 },
            "a gap inside one decision"
        );
        assert_eq!(try_add(&mut rig, 5, &[(5, 10, 13)], 578), TermError::AddEntryOnRoster { city: 5 }, "a genesis id");
        // An id at the circuit's bound is refused by its own name (the form check, before any state), even though it is also not the next free id.
        let bound = phase1_math::CITY_ID_BOUND;
        assert_eq!(try_add(&mut rig, 6, &[(bound, 10, 13)], 580), TermError::EntryCityOutOfBound { city: bound });
        // And the right id lands: sequential from the last addition, never reusing one.
        let (ok, ch) = adding(&rig, 600, 7, &[(ADDED + 2, 10, 13)]);
        land(&mut rig, 582, 583, &ok, &ch);
        assert_eq!(counters_over(&rig).live_len().unwrap(), phase1_math::CITY_COUNT + 3);
    }

    /// **The account's own reserved set holds the network's founder checkpoint keys** (D-45 item 4): the pure-judgement case above cannot see a
    /// dropped `founder_checkpoint_keys` term in `term_reserved_keys`, so this one opens an account on MainNet, whose set is not empty.
    #[test]
    fn story_10_4_the_reserved_keys_hold_the_networks_founder_checkpoint_keys() {
        use tari_common::configuration::Network;
        let account = FoundationAccount::from_store_for_epoch(Box::new(Shared::default()), Network::MainNet, phase1_math::BLOCKS_PER_EPOCH).unwrap();
        let checkpoints = tari_transaction_components::consensus::ConsensusConstants::founder_checkpoint_keys(Network::MainNet);
        assert!(!checkpoints.is_empty(), "MainNet carries a founder checkpoint key");
        let reserved = account.term_reserved_keys().unwrap();
        for k in checkpoints {
            // Story 23.5: the founder key is hybrid, and each of its halves is reserved.
            let (ed, slh) = phase1_math::key_halves(k);
            assert!(reserved.contains(ed) && reserved.contains(slh), "both halves of a founder checkpoint key are reserved");
        }
    }

    /// ⭐ **A new city's key is one key per city** (D-45 item 4, the room's rule): not a genesis city's, not the Foundation's, not a founder checkpoint's,
    /// not another addition's (earlier or in the same decision); and a key that is not a usable point is refused by the chunk's own form check.
    #[test]
    fn story_10_4_an_added_cities_key_is_distinct_from_every_other_key() {
        use crate::chain_storage::city_keys::CityKeySet;
        let genesis_key = *CityKeySet::frozen_for(tari_common::configuration::Network::LocalNet).unwrap().get(5).unwrap();
        let checkpoint = tari_transaction_components::consensus::ConsensusConstants::founder_checkpoint_keys(tari_common::configuration::Network::MainNet)[0];
        // Story 23.3 (D-844): the Foundation's signer and the founder checkpoint key have two 32-byte halves each (Stories 23.4 and 23.5); as a HALF of a new city's
        // hybrid key each is refused.
        let with_ed_half = |ed: [u8; 32]| -> phase1_math::CityPublicKey { [ed.as_slice(), &key_of(21)[32..]].concat().try_into().unwrap() };
        let try_key = |key: phase1_math::CityPublicKey, revision: u32, epoch: u32| -> TermError {
            let mut rig = Rig::new();
            let entries = vec![
                TermEntry::Rate { city: 0, amount: genesis_rate(0) - 5 },
                TermEntry::Add { city: ADDED, zone: 2, amount: 5, key },
            ];
            let (s, ch) = decision(&rig, 300, revision, &entries, vec![]);
            rig.apply(epoch, &[seal_item(&s)]).unwrap();
            rig.refusal(epoch + 1, &[chunk_item(&ch[0])])
        };
        assert_eq!(try_key(genesis_key, 1, 280), TermError::AddKeyNotDistinct { city: ADDED }, "a genesis city's key");
        let foundation = Rig::new().key.verifying_key().to_bytes();
        let (foundation_ed, foundation_slh) = phase1_math::key_halves(&foundation);
        assert_eq!(try_key(with_ed_half(*foundation_ed), 1, 280), TermError::AddKeyNotDistinct { city: ADDED }, "the Foundation's Ed25519 half");
        assert_eq!(
            try_key([&key_of(23)[..32], foundation_slh.as_slice()].concat().try_into().unwrap(), 1, 280),
            TermError::AddKeyNotDistinct { city: ADDED },
            "the Foundation's SLH-DSA half"
        );
        // Per half (Story 23.3): a fresh Ed25519 half over a genesis city's SLH-DSA half, and the reverse, are refused too.
        assert_eq!(try_key([&key_of(22)[..32], &genesis_key[32..]].concat().try_into().unwrap(), 1, 280), TermError::AddKeyNotDistinct { city: ADDED }, "a genesis SLH-DSA half");
        assert_eq!(try_key([&genesis_key[..32], &key_of(22)[32..]].concat().try_into().unwrap(), 1, 280), TermError::AddKeyNotDistinct { city: ADDED }, "a genesis Ed25519 half");
        // A founder checkpoint key (its Ed25519 half): LocalNet has none, so the rule is shown on the pure judgement with MainNet's set reserved, and the account's own
        // reserved set is shown to hold the genesis keys and the Foundation's (and the network's checkpoint keys, none on LocalNet).
        {
            let rig = Rig::new();
            let entries = vec![
                TermEntry::Rate { city: 0, amount: genesis_rate(0) - 5 },
                TermEntry::Add { city: ADDED, zone: 2, amount: 5, key: with_ed_half(*phase1_math::key_halves(&checkpoint).0) },
            ];
            let (s, ch) = decision(&rig, 300, 1, &entries, vec![]);
            assert_eq!(
                verify_complete_with(&s, &ch, &rate, &[], &|k| k[..] == checkpoint[..32]),
                Err(TermError::AddKeyNotDistinct { city: ADDED }),
                "a founder checkpoint key"
            );
            let reserved = rig.account.term_reserved_keys().unwrap();
            assert!(reserved.contains(<&[u8; 32]>::try_from(&genesis_key[..32]).unwrap()) && reserved.contains(<&[u8; 32]>::try_from(&genesis_key[32..]).unwrap()));
            assert!(reserved.contains(foundation_ed) && reserved.contains(foundation_slh));
            assert_eq!(rig.key.verifying_key().to_bytes(), foundation);
            assert_eq!(reserved.len(), 2 * phase1_math::CITY_COUNT + 2, "28,414 genesis keys as 56,828 halves and the Foundation's two (LocalNet has no checkpoint key)");
        }
        assert_eq!(try_key([0; 64], 1, 280), TermError::AddKeyUnusable { city: ADDED }, "a small-order key");
        // Two additions of one decision, or one decision after another, may not share a key.
        let mut rig = Rig::new();
        let (s, ch) = adding(&rig, 300, 1, &[(ADDED, 10, 11), (ADDED + 1, 10, 11)]);
        rig.apply(280, &[seal_item(&s)]).unwrap();
        assert_eq!(rig.refusal(281, &[chunk_item(&ch[0])]), TermError::AddKeyNotDistinct { city: ADDED + 1 }, "the same key twice in one decision");
        let mut rig = Rig::new();
        let (s, ch) = adding(&rig, 300, 1, &[(ADDED, 10, 11)]);
        land(&mut rig, 280, 281, &s, &ch);
        let (s2, ch2) = adding(&rig, 600, 1, &[(ADDED + 1, 10, 11)]);
        rig.apply(580, &[seal_item(&s2)]).unwrap();
        assert_eq!(rig.refusal(581, &[chunk_item(&ch2[0])]), TermError::AddKeyNotDistinct { city: ADDED + 1 }, "an earlier addition's key");
    }

    /// ⭐ **A reorg removes an addition**: the live roster is a function of the decision store, so undoing the blocks that carried the decision undoes
    /// the city, step by step (an incomplete decision adds nothing), and a counter written for it is not left behind as a destination.
    #[test]
    fn story_10_4_a_reorg_removes_an_addition() {
        let mut rig = Rig::new();
        let (seal, chunks) = adding(&rig, 300, 1, &[(ADDED, 10, 11)]);
        rig.apply(280, &[seal_item(&seal)]).unwrap();
        let seal_height = rig.last_height;
        assert_eq!(counters_over(&rig).live_len().unwrap(), phase1_math::CITY_COUNT, "a seal alone adds nothing: the decision is incomplete");
        rig.apply(281, &[chunk_item(&chunks[0])]).unwrap();
        let chunk_height = rig.last_height;
        let mut c = counters_over(&rig);
        assert_eq!(c.live_len().unwrap(), phase1_math::CITY_COUNT + 1);
        c.begin_block(1).unwrap();
        c.credit_at(ADDED, 7, 300).unwrap();
        c.commit_block().unwrap();
        assert_eq!(c.demurrage_in(ADDED).unwrap(), 7);
        // The chunk's block is undone: the city is gone (the incomplete decision is the genesis schedule again), and so is its destination.
        assert!(rig.account.rollback_term_at(chunk_height).unwrap());
        let c = counters_over(&rig);
        assert_eq!(c.live_len().unwrap(), phase1_math::CITY_COUNT);
        assert!(matches!(c.state(ADDED), Err(CityError::CityNotInRoster { city, .. }) if city == ADDED));
        // The seal's block too; then the decision lands again and the city comes back, as a function of the store alone.
        assert!(rig.account.rollback_term_at(seal_height).unwrap());
        assert!(rig.account.term_seal(300).unwrap().is_none());
        assert_eq!(counters_over(&rig).live_len().unwrap(), phase1_math::CITY_COUNT);
        land(&mut rig, 282, 283, &seal, &chunks);
        assert_eq!(counters_over(&rig).live_len().unwrap(), phase1_math::CITY_COUNT + 1);
    }

    /// ⭐ **An added city is a destination from its admission epoch and not before** (a test per side of the epoch), by the node's own check
    /// (`payment_city_reject`, the function the mempool and the block call): a not-yet-admitted id is `CityNotYetAdmitted`, an id on no roster
    /// is `CityNotOnRoster`, past the circuit's bound is `CityOutOfRange`, and every genesis city is a destination at every epoch. The credit
    /// is held to the same rule, so a payment's demurrage never lands in a counter nobody can use.
    #[test]
    fn story_10_4_an_added_city_is_a_demurrage_destination_from_its_epoch_and_not_before() {
        use crate::{chain_storage::agc_state::payment_city_reject, validation::payment::RejectReason};
        let mut rig = Rig::new();
        let (seal, chunks) = adding(&rig, 300, 1, &[(ADDED, 10, 11)]);
        land(&mut rig, 280, 281, &seal, &chunks);
        let mut c = counters_over(&rig);
        let check = |c: &CityCounters, city: u32, epoch: u32| payment_city_reject(c, None, city, epoch);
        assert_eq!(check(&c, ADDED, 299), Err(RejectReason::CityNotYetAdmitted { city: ADDED, admission_epoch: 300 }), "the epoch before");
        assert_eq!(check(&c, ADDED, 300), Ok(()), "the epoch of admission");
        assert_eq!(check(&c, ADDED, 5_000), Ok(()), "every epoch after");
        assert_eq!(check(&c, ADDED + 1, 5_000), Err(RejectReason::CityNotOnRoster { city: ADDED + 1 }), "the next id nobody added");
        assert_eq!(check(&c, phase1_math::CITY_ID_BOUND, 5_000), Err(RejectReason::CityOutOfRange { city: phase1_math::CITY_ID_BOUND }));
        assert_eq!(check(&c, 0, 0), Ok(()));
        assert_eq!(check(&c, ADDED - 1, 0), Ok(()), "the last genesis city, at epoch 0");
        // The credit path: refused before the epoch, by name, and nothing is written; accepted from it.
        c.begin_block(1).unwrap();
        assert!(matches!(c.credit_at(ADDED, 5, 299), Err(CityError::CityNotYetAdmitted { city, admission_epoch: 300, epoch: 299 }) if city == ADDED));
        assert!(matches!(c.credit_at(ADDED + 1, 5, 300), Err(CityError::CityNotInRoster { .. })));
        assert!(matches!(c.credit(ADDED, 5), Err(CityError::CityNotInRoster { .. })), "the genesis-only credit never reaches an added city");
        assert_eq!(c.demurrage_in(ADDED).unwrap(), 0);
        c.credit_at(ADDED, 5, 300).unwrap();
        assert_eq!(c.demurrage_in(ADDED).unwrap(), 5);
        // An epoch opens for it from its admission epoch only, and the whole live roster is audited.
        c.open_epoch_all(300).unwrap();
        c.commit_block().unwrap();
        assert_eq!(check_entitlement(&c, 305).unwrap(), None);
        // The audit's total counts the added city, and city 0 at its lowered rate from the boundary: summed city by city from the model.
        let lowered = TermSchedule::new(vec![(1, u128::from(genesis_rate(0) - 10))]).unwrap();
        let mut expected = entitlement(0, &TermSchedule::added(vec![(1, 10)]).unwrap(), 312, 300).unwrap();
        expected += entitlement(own_rate(0), &lowered, 312, 0).unwrap();
        expected += (1..ADDED).map(|i| phase1_math::deposit_in(own_rate(i), 312, 0).unwrap()).sum::<u128>();
        assert_eq!(total_accrued(&c, 312).unwrap(), expected);
    }

    /// An added city's key verifies its signatures and nobody else's, through the same resolver as the counters; an id nobody added verifies nothing.
    #[test]
    fn story_10_4_an_added_cities_key_verifies_its_signature_and_no_other() {
        use crate::chain_storage::city_keys::{CityKeySet, CityKeys};
        let mut rig = Rig::new();
        let (seal, chunks) = adding(&rig, 300, 1, &[(ADDED, 10, 11), (ADDED + 1, 10, 12)]);
        land(&mut rig, 280, 281, &seal, &chunks);
        let c = counters_over(&rig);
        let mut keys = CityKeys::with_set_for_test(CityKeySet::frozen().unwrap());
        keys.set_term_source(c.term_source().expect("the counters' resolver"));
        assert_eq!(keys.key_of(ADDED).unwrap(), Some(key_of(11)));
        assert_eq!(keys.key_of(ADDED + 1).unwrap(), Some(key_of(12)));
        assert_eq!(keys.key_of(ADDED + 2).unwrap(), None);
        // Story 23.3: what a city signs is a 32-byte digest, and the signature is hybrid.
        let msg: &[u8; 32] = &Sha256::digest(b"an award digest").into();
        let sig_of = |n: u8| TestKey::from_bytes(&[n; 32]).sign(msg).to_bytes();
        assert!(keys.verify_city_sig(ADDED, msg, &sig_of(11)));
        assert!(!keys.verify_city_sig(ADDED, msg, &sig_of(12)), "another added city's key");
        assert!(!keys.verify_city_sig(ADDED + 1, msg, &sig_of(11)));
        assert!(!keys.verify_city_sig(ADDED + 2, msg, &sig_of(11)), "an id nobody added");
        assert!(!keys.verify_city_sig(ADDED, &Sha256::digest(b"another message"), &sig_of(11)));
        // A genesis city still verifies under its own row; the genesis table is untouched.
        assert!(!keys.verify_city_sig(5, msg, &sig_of(11)));
        assert_eq!(keys.set().unwrap().len(), phase1_math::CITY_COUNT);
    }

    /// ⭐ **Mechanism 4 is untouched: an added city has no seat and receives no spill** (D-211). The boundary's credits (the permutation's positions and
    /// the amounts) are the same list before and after a decision that adds cities, and every credited id is a genesis city.
    #[test]
    fn story_10_4_the_foundations_walk_is_unchanged_by_an_addition() {
        let mut rig = Rig::new();
        let before = rig.account.boundary_credits(BLOCKS_PER_EPOCH).unwrap();
        assert_eq!(before.len(), 300, "FOUNDATION_SPILL_CITIES, mechanisms.md §2");
        let (seal, chunks) = adding(&rig, 300, 1, &[(ADDED, 10, 11), (ADDED + 1, 10, 12)]);
        let start = rig.account.balance().unwrap();
        land(&mut rig, 280, 281, &seal, &chunks);
        let fee = start - rig.account.balance().unwrap();
        let after = rig.account.boundary_credits(BLOCKS_PER_EPOCH).unwrap();
        // The seal and chunks are paid for from the Foundation's balance (894 a byte, Story 14.8), which shrinks what the same walk credits by the fee's part
        // of one share, fee x 5/1000 / 300 (Story 23.4: about 120 atomic units, the seal carrying a 7,924 B hybrid signature); the walk's
        // POSITIONS (the permutation's ids) are exactly what they were, and every seat still gets one equal share.
        assert_eq!(before.iter().map(|c| c.0).collect::<Vec<_>>(), after.iter().map(|c| c.0).collect::<Vec<_>>(), "the walk's positions are exactly what they were");
        let lost = fee / 60_000;
        assert!(
            lost > 0 && after.iter().all(|c| c.1 == after[0].1 && c.1 <= before[0].1 && (before[0].1 - c.1).abs_diff(lost) <= 1),
            "one equal share, under the old one by the fee's part: {} against {}, fee {fee}",
            before[0].1,
            after[0].1
        );
        assert!(after.iter().all(|(city, _)| *city < ADDED), "no seat for an added city");
    }

    // ==================================================================================================================================
    // Story 10.5 (D-208, D-211, D-215 item 3): a decision REMOVES a city, at the Foundation's discretion, with a public reason. ⛔ The chain
    // enforces timing, zero encumbrance and a present reason; it never checks that the reason is true (publicity is the control).
    // A removal is a permanent flag on the city's row, written by `CityCounters::apply_removals` at the end of the epoch before the boundary.
    //   cd node && cargo test --release -p tari_core --lib story_10_5 -- --test-threads=1
    // ==================================================================================================================================

    use crate::chain_storage::city_counters::{RemovalOutcome, SkipReason};

    /// A decision of removals alone for boundary 300 (`chunk_count` 0: complete as it lands), revision `rev`.
    fn removing(rig: &Rig, rev: u32, cities: &[u32]) -> TermDecisionSeal {
        decision(rig, 300, rev, &[], cities.iter().copied().map(removal).collect()).0
    }

    /// The counters of `rig`'s store with the removals of boundary 300 applied (`encumbered` says which cities have encumbrance), in block 1.
    fn removed_at_300(rig: &Rig, encumbered: &[u32]) -> (CityCounters, Vec<RemovalOutcome>) {
        let mut c = counters_over(rig);
        c.begin_block(1).unwrap();
        let done = c.apply_removals(300, |city| Ok(encumbered.contains(&city))).unwrap();
        c.commit_block().unwrap();
        (c, done)
    }

    /// ⭐ **Acceptance (I20): a removal is a flag from the boundary; the city accrues nothing after it and keeps what it had; its counters stay readable.**
    #[test]
    fn story_10_5_a_removed_city_is_a_permanent_flag_that_stops_accrual_and_keeps_its_counters() {
        let mut rig = Rig::new();
        let seal = removing(&rig, 1, &[3, 9]);
        land(&mut rig, 282, 282, &seal, &[]);
        let (mut c, done) = removed_at_300(&rig, &[]);
        assert_eq!(done, vec![RemovalOutcome::Removed { city: 3 }, RemovalOutcome::Removed { city: 9 }]);
        assert_eq!(c.removed_epoch(3).unwrap(), Some(300));
        assert_eq!(c.removed_epoch(4).unwrap(), None);
        // What it had accrued before the boundary is untouched; nothing accrues from it, for ever.
        let had = phase1_math::deposit_in(own_rate(3), 300, 0).unwrap();
        assert_eq!(c.available(3, 299).unwrap(), phase1_math::deposit_in(own_rate(3), 299, 0).unwrap());
        for e in [300u32, 301, 600, 5_000] {
            assert_eq!(c.available(3, e).unwrap(), had, "epoch {e}");
        }
        assert_eq!(c.available(4, 600).unwrap(), phase1_math::deposit_in(own_rate(4), 600, 0).unwrap(), "a city nobody removed is untouched");
        // Counters stay readable and a spill-style credit still lands (Mechanism 4's seat is kept, its share abandoned into the inert counter).
        c.begin_block(2).unwrap();
        c.credit(3, 50).unwrap();
        c.open_epoch(3, 301).expect("the epoch still opens: bookkeeping, not an accepted item");
        c.commit_block().unwrap();
        assert_eq!(c.demurrage_in(3).unwrap(), 50);
        assert_eq!(c.state(3).unwrap().removed_epoch, Some(300), "the flag survives later writes of the row");
        // The audits walk the live roster and agree: the entitlement walk, and the total, which stops at the removal epoch.
        assert_eq!(check_entitlement(&c, 700).unwrap(), None);
        let mut expected: u128 = (0..phase1_math::CITY_COUNT as u32).map(|i| phase1_math::deposit_in(own_rate(i), 700, 0).unwrap()).sum();
        expected -= [3u32, 9].iter().map(|i| phase1_math::deposit_in(own_rate(*i), 700, 0).unwrap() - phase1_math::deposit_in(own_rate(*i), 300, 0).unwrap()).sum::<u128>();
        assert_eq!(total_accrued(&c, 700).unwrap(), expected);
        // It is still on the roster (a membership test passes) but no longer a destination from the removal epoch.
        assert!(c.member_at(3, 600).is_ok());
        assert!(c.check_not_removed(3, 299).is_ok(), "the epoch before the removal epoch");
        assert!(matches!(c.check_not_removed(3, 300), Err(CityError::CityRemoved { city: 3, removed_epoch: 300, epoch: 300 })));
        assert!(matches!(c.check_not_removed(3, 9_000), Err(CityError::CityRemoved { .. })), "for ever");
        assert!(c.check_not_removed(4, 300).is_ok());
    }

    /// ⭐ **I20: a removed city accepts no claim, sync, release or cancellation (nor the fee of one)**, from its removal epoch; a city nobody removed
    /// accepts the same call. The refusal is a rule (the block's fault) and writes nothing.
    #[test]
    fn story_10_5_a_removed_city_takes_no_claim_release_cancel_or_fee() {
        use phase1_math::Award;
        let mut rig = Rig::new();
        let seal = removing(&rig, 1, &[3]);
        land(&mut rig, 282, 282, &seal, &[]);
        let (mut c, _) = removed_at_300(&rig, &[]);
        c.begin_block(2).unwrap();
        c.open_epoch(3, 300).unwrap();
        c.open_epoch(4, 300).unwrap();
        let refused = |r: Result<_, CityError>| matches!(r, Err(CityError::Rule(why)) if why.contains("removed by the Foundation"));
        let mut a = Award::new(COIN, 303);
        assert!(refused(c.claim(3, &mut a, 300)), "claim");
        assert!(refused(c.claim_paying(3, &mut a, 5, 300).map(|_| ())), "claim and fee");
        assert!(refused(c.release_tranche(3, &mut a, 2500, 300).map(|_| ())), "release");
        assert!(refused(c.release_paying(3, &mut a, 2500, 5, 300).map(|_| ())), "release and fee");
        assert!(refused(c.cancel(3, &mut a).map(|_| ())), "cancel");
        assert!(refused(c.cancel_paying(3, &mut a, 5, 300).map(|_| ())), "cancel and fee");
        assert!(refused(c.charge_fee(3, 5, 300).map(|_| ())), "a sync's fee");
        assert!(refused(c.charge_fee_uncapped(3, 5, 300).map(|_| ())), "a sync's uncapped fee");
        let untouched = Award::new(COIN, 303);
        assert_eq!((a.encumbered, a.released, a.progress_bps, a.settled), (untouched.encumbered, untouched.released, untouched.progress_bps, untouched.settled), "a refused call leaves the award untouched");
        assert_eq!(c.state(3).unwrap().encumbered_total, 0, "and the row");
        // The same claim on a city nobody removed is accepted: the refusal is the flag and nothing else.
        let mut b = Award::new(COIN, 303);
        c.claim(4, &mut b, 300).expect("a city that was not removed claims");
        assert_eq!(c.state(4).unwrap().encumbered_total, COIN);
        // The lazy settlement of an award that expired is bookkeeping, not an accepted item: it still runs on a removed city's row.
        let mut old = Award::new(COIN, 100);
        old.encumbered = COIN;
        c.tamper_state(3, |row| row.encumbered_total = COIN); // (an award that was claimed before the removal and never pruned)
        c.expire(3, &mut old, 300).expect("expiry is bookkeeping");
        assert_eq!(c.state(3).unwrap().disencumbered_total, COIN);
        assert_eq!(c.state(3).unwrap().removed_epoch, Some(300));
    }

    /// ⭐ **I19: a removal that is not applicable (encumbrance at the boundary) is SKIPPED, never a reason to refuse the decision**: the rest applies.
    /// One inapplicable removal among several valid ones; a city off the live roster and one already removed are skipped too.
    #[test]
    fn story_10_5_one_inapplicable_removal_among_valid_ones_is_skipped_and_the_rest_applies() {
        let mut rig = Rig::new();
        // City 40_000 is on no roster (never added): its removal is skipped, not refused.
        let seal = removing(&rig, 1, &[3, 9, 12, 40_000]);
        land(&mut rig, 282, 282, &seal, &[]);
        let (c, done) = removed_at_300(&rig, &[9]);
        assert_eq!(
            done,
            vec![
                RemovalOutcome::Removed { city: 3 },
                RemovalOutcome::Skipped { city: 9, why: SkipReason::Encumbered },
                RemovalOutcome::Removed { city: 12 },
                RemovalOutcome::Skipped { city: 40_000, why: SkipReason::NotOnTheRoster },
            ]
        );
        assert_eq!(c.removed_epoch(3).unwrap(), Some(300));
        assert_eq!(c.removed_epoch(9).unwrap(), None, "the city with work in flight carries on");
        assert_eq!(c.removed_epoch(12).unwrap(), Some(300));
        assert_eq!(c.available(9, 600).unwrap(), phase1_math::deposit_in(own_rate(9), 600, 0).unwrap(), "and keeps accruing at its genesis rate");
        // Removing it again later (a second decision naming it) is skipped as already removed.
        let mut c = c;
        c.begin_block(2).unwrap();
        let again = c.apply_removals(300, |_| Ok(false)).unwrap();
        assert_eq!(again[0], RemovalOutcome::Skipped { city: 3, why: SkipReason::AlreadyRemoved });
        assert_eq!(again[1], RemovalOutcome::Removed { city: 9 }, "once its work is done it is removable");
    }

    /// A removal is judged against the COMPLETE decision for the boundary: with no seal, or a replacement seal that is not complete, nothing is removed.
    #[test]
    fn story_10_5_no_complete_decision_removes_nothing() {
        let mut rig = Rig::new();
        let (c, done) = removed_at_300(&rig, &[]);
        assert!(done.is_empty(), "no seal");
        assert_eq!(c.removed_epoch(3).unwrap(), None);
        // A seal with a chunk still to land is no decision yet (the chunk's entries are for cities 0..3, and city 3 is the one removed).
        let (seal, _chunks) = decision(&rig, 300, 1, &rate_entries(3), vec![removal(3)]);
        rig.apply(282, &[seal_item(&seal)]).unwrap();
        let (c, done) = removed_at_300(&rig, &[]);
        assert!(done.is_empty(), "a seal whose chunks have not landed gives the genesis schedule: nothing is removed");
        assert_eq!(c.removed_epoch(3).unwrap(), None);
    }

    /// ⭐ **I23: nothing is final until the cutoff; a replaced seal withdraws its removals.** Sealed at the window's first epoch (276), withdrawn at
    /// the cutoff (288): the griefing the room asked to see. The freeze (I18) follows the latest seal.
    #[test]
    fn story_10_5_a_replacement_seal_withdraws_its_removals_and_lifts_the_freeze() {
        let mut rig = Rig::new();
        let c0 = counters_over(&rig);
        assert!(!c0.named_for_removal(3, 276).unwrap(), "no seal: no freeze");
        let one = removing(&rig, 1, &[3, 9]);
        rig.apply(276, &[seal_item(&one)]).expect("the window's first epoch");
        let c = counters_over(&rig);
        assert!(c.named_for_removal(3, 276).unwrap() && c.named_for_removal(9, 281).unwrap(), "from the seal's block");
        assert!(!c.named_for_removal(4, 276).unwrap(), "a city the seal does not name is free");
        // Withdrawn at the cutoff by a revision that names only city 4.
        let two = removing(&rig, 2, &[4]);
        rig.apply(288, &[seal_item(&two)]).expect("the notice cutoff itself is the last epoch to seal");
        let c = counters_over(&rig);
        assert!(!c.named_for_removal(3, 288).unwrap() && !c.named_for_removal(9, 288).unwrap(), "withdrawn: the freeze is lifted");
        assert!(c.named_for_removal(4, 288).unwrap());
        let (c, done) = removed_at_300(&rig, &[]);
        assert_eq!(done, vec![RemovalOutcome::Removed { city: 4 }]);
        assert_eq!(c.removed_epoch(3).unwrap(), None, "the withdrawn removal never happened");
        // A seal sent after the cutoff, or for a boundary already reached, freezes nothing: the boundary the epoch belongs to has no seal.
        assert!(!c.named_for_removal(4, 300).unwrap(), "at the boundary the NEXT boundary is 600 and nothing is sealed for it");
    }

    /// The window and the cutoff (D-211), through the store: a removal sealed one epoch before the window opens is refused, at the first epoch of it
    /// accepted; one sealed after the notice cutoff is refused (the cutoff is checked first); a seal WITHOUT a removal is not held to the window.
    #[test]
    fn story_10_5_a_removal_is_accepted_only_inside_its_window() {
        let mut rig = Rig::new();
        let with = |rig: &Rig, rev| removing(rig, rev, &[3]);
        let early = with(&rig, 1);
        assert!(matches!(rig.refusal(275, &[seal_item(&early)]), TermError::RemovalOutsideWindow { boundary: 300, epoch: 275 }));
        rig.apply(276, &[seal_item(&early)]).expect("the first epoch of the window");
        rig.apply(288, &[seal_item(&with(&rig, 2))]).expect("the cutoff");
        assert!(matches!(rig.refusal(289, &[seal_item(&with(&rig, 3))]), TermError::SealAfterCutoff { boundary: 300, epoch: 289 }));
        // A decision with no removal may be sealed as early as the cutoff allows.
        let mut rig = Rig::new();
        let plain = decision(&rig, 300, 1, &rate_entries(2), vec![]).0;
        rig.apply(100, &[seal_item(&plain)]).expect("no removal, no window");
    }

    /// The reason is recorded on chain and readable (code and text), and it is never judged: any non-blank text is kept as it was sealed. ⛔ The chain
    /// does not check that it is true.
    #[test]
    fn story_10_5_the_reason_is_recorded_and_readable_and_never_judged() {
        let mut rig = Rig::new();
        let reasons = vec![
            TermRemoval { city: 3, reason_code: 7, reason_text: b"no outflow during the whole term".to_vec() },
            TermRemoval { city: 9, reason_code: 65_535, reason_text: "a reason that is not true: the chain cannot know".as_bytes().to_vec() },
        ];
        let (seal, _) = decision(&rig, 300, 1, &[], reasons.clone());
        land(&mut rig, 282, 282, &seal, &[]);
        let c = counters_over(&rig);
        let tables = c.term_tables().unwrap();
        assert_eq!(tables.removals_at(300), Some(reasons.as_slice()), "the seal's own list, reasons included");
        assert_eq!(tables.removals_at(600), None);
        assert_eq!(rig.account.term_seal(300).unwrap().unwrap().seal.removals, reasons, "and the seal row keeps them for anyone replaying blocks");
        // A missing reason is refused by name; a reason over the bound too (the form checks, Story 10.2).
        let mut blank = removing(&rig, 2, &[4]);
        blank.removals[0].reason_text = b"   ".to_vec();
        assert!(matches!(blank.check_form(), Err(TermError::RemovalReasonMissing { city: 4 })));
        blank.removals[0].reason_text = vec![b'x'; phase1_math::REMOVAL_REASON_MAX_BYTES + 1];
        assert!(matches!(blank.check_form(), Err(TermError::RemovalReasonTooLong { city: 4, .. })));
    }

    /// ⭐ **(iii) / DW-433: the ceiling is judged counting every removed city at its DEFAULT rate**, so a decision that removes a city and raises another
    /// by the same amount is over the ceiling and refused (a skipped removal could otherwise push the real accrual past it); the same decision with the
    /// raise paid for elsewhere is accepted, and when its removal is SKIPPED the real term accrual is still within `CITY_ACCRUAL_CEILING`.
    #[test]
    fn story_10_5_the_ceiling_counts_a_removed_city_at_its_default_rate() {
        let mut rig = Rig::new();
        let raise = TermEntry::Rate { city: 0, amount: genesis_rate(0) + genesis_rate(7) };
        // Remove city 7 and give its rate to city 0: the seal's total is CEILING + rate(7), over the ceiling: refused by name at the seal.
        let (over, _) = decision(&rig, 300, 1, &[raise], vec![removal(7)]);
        assert_eq!(u128::from(over.total), CITY_ACCRUAL_CEILING + genesis_rate(7) as u128);
        assert!(matches!(rig.refusal(282, &[seal_item(&over)]), TermError::CeilingExceeded { .. }));
        // A seal that HIDES the raise behind a total of the ceiling (as if the removal freed the room) is refused when its last chunk lands.
        let (mut hiding, chunks) = decision(&rig, 300, 1, &[raise], vec![removal(7)]);
        hiding.total = u64::try_from(CITY_ACCRUAL_CEILING).unwrap();
        hiding.merkle_root = build_chunks(300, 1, &[raise]).unwrap().1;
        rig.sign(&mut hiding);
        rig.apply(282, &[seal_item(&hiding)]).unwrap();
        assert!(matches!(rig.refusal(283, &[chunk_item(&chunks[0])]), TermError::SumExceedsTotal { .. } | TermError::TotalMismatch { .. }));
        // The fitting decision: city 0 is raised by what city 1 gives up, and city 7 is removed. Accepted; its total is the ceiling.
        let mut rig = Rig::new();
        let entries = vec![
            TermEntry::Rate { city: 0, amount: genesis_rate(0) + 40 },
            TermEntry::Rate { city: 1, amount: genesis_rate(1) - 40 },
        ];
        let (seal, chunks) = decision(&rig, 300, 1, &entries, vec![removal(7)]);
        assert_eq!(u128::from(seal.total), CITY_ACCRUAL_CEILING);
        land(&mut rig, 282, 283, &seal, &chunks);
        // The removal is SKIPPED (city 7 has work in flight at the boundary): it keeps accruing at its genesis rate, and the term's real yearly accrual
        // (city 7 at its default, the redistribution at its decided rates) is exactly the ceiling, never past it.
        let (c, done) = removed_at_300(&rig, &[7]);
        assert_eq!(done, vec![RemovalOutcome::Skipped { city: 7, why: SkipReason::Encumbered }]);
        let year = |c: &CityCounters| total_accrued(c, 312).unwrap() - total_accrued(c, 300).unwrap();
        let ceiling_per_epoch_numerator: u128 = CITY_ACCRUAL_CEILING;
        // Twelve epochs of the term accrue `12 x annual / 12`: within a base unit per city of rounding, never above the ceiling.
        assert!(year(&c) <= ceiling_per_epoch_numerator, "{} against the ceiling {}", year(&c), ceiling_per_epoch_numerator);
        assert!(year(&c) + phase1_math::CITY_COUNT as u128 >= ceiling_per_epoch_numerator, "and it is not far below it");
    }

    /// ⭐ **A reorg restores a removed city**: the flag is part of the row, so the counters' journal takes it back with the block that set it, byte for byte.
    #[test]
    fn story_10_5_a_rewind_restores_a_removed_city() {
        let mut rig = Rig::new();
        let seal = removing(&rig, 1, &[3, 9]);
        land(&mut rig, 282, 282, &seal, &[]);
        let mut c = counters_over(&rig);
        let pristine = (c.state(3).unwrap(), c.state(9).unwrap());
        c.begin_block(1).unwrap();
        c.apply_removals(300, |_| Ok(false)).unwrap();
        c.commit_block().unwrap();
        assert_eq!(c.removed_epoch(3).unwrap(), Some(300));
        // A later block touches the removed city (a spill-style credit): its before-image carries the flag, so rewinding THAT block keeps it.
        c.begin_block(2).unwrap();
        c.credit(3, 50).unwrap();
        c.commit_block().unwrap();
        c.rollback_to(1).unwrap();
        assert_eq!(c.removed_epoch(3).unwrap(), Some(300), "the flag survives the rewind of a block that only touched the row");
        assert_eq!(c.demurrage_in(3).unwrap(), 0);
        c.rollback_to(0).unwrap();
        assert_eq!((c.state(3).unwrap(), c.state(9).unwrap()), pristine);
        assert_eq!(c.removed_epoch(3).unwrap(), None);
        assert_eq!(c.available(3, 600).unwrap(), phase1_math::deposit_in(own_rate(3), 600, 0).unwrap(), "and it accrues again");
        // The row is back to its absent default (the table is byte for byte what it was).
        assert_eq!(c.state(3).unwrap(), crate::chain_storage::city_counters::CityState::default());
    }

    /// ⭐ **Mechanism 4 (I22): a removed city's SEAT in the walk is kept and its share abandoned.** The boundary's credits are the same list whether or not
    /// seats were removed (the permutation is frozen and the amounts are the Foundation's), every one of the 300 receives exactly the same share, and
    /// the removed seat's share lands in its own inert counter, so the sums hold. Seats are removed at the first, a middle and the last position of the
    /// epoch's window.
    #[test]
    fn story_10_5_a_removed_seat_keeps_its_place_and_its_share_is_abandoned() {
        let rig = Rig::new();
        let height = BLOCKS_PER_EPOCH;
        let credits = rig.account.boundary_credits(height).unwrap();
        assert_eq!(credits.len(), 300);
        let seats = [credits[0].0, credits[150].0, credits[299].0];
        let amount = credits[0].1;
        assert!(amount > 0 && credits.iter().all(|(_, a)| *a == amount), "every seat receives the same floor(owed / 300)");
        // Remove the three seats; the list the walk yields does not change (the removal is a flag on the city, not on the permutation).
        let mut removed: Vec<u32> = seats.to_vec();
        removed.sort_unstable();
        let seal = removing(&rig, 1, &removed);
        let mut rig2 = Rig::new();
        land(&mut rig2, 282, 282, &seal, &[]);
        let (mut c, done) = removed_at_300(&rig2, &[]);
        assert_eq!(done.len(), 3);
        let credits2 = rig2.account.boundary_credits(height).unwrap();
        // The seal's fee comes out of the Foundation's balance (a seat's share falls by fee x 5/1000 / 300); the positions are untouched by the removal.
        assert_eq!(credits2.iter().map(|c| c.0).collect::<Vec<_>>(), credits.iter().map(|c| c.0).collect::<Vec<_>>(), "the walk is unchanged by a removal");
        let fee = rig.account.balance().unwrap() - rig2.account.balance().unwrap();
        let lost = fee / 60_000;
        assert!(lost > 0 && credits2.iter().all(|c| c.1 == credits2[0].1 && c.1 <= amount && (amount - c.1).abs_diff(lost) <= 1), "{amount} against {}, fee {fee}", credits2[0].1);
        c.begin_block(2).unwrap();
        for (city, a) in &credits {
            c.credit(*city, *a).expect("a removed seat is credited like any other: its share is abandoned into a counter nobody can use");
        }
        c.commit_block().unwrap();
        let sum: u128 = credits.iter().map(|(city, _)| c.demurrage_in(*city).unwrap()).sum();
        assert_eq!(sum, credits.iter().map(|(_, a)| *a).sum::<u128>(), "the totals sum to the epoch's amount");
        for seat in seats {
            assert_eq!(c.demurrage_in(seat).unwrap(), amount, "the removed seat's counter holds its share");
            assert_eq!(c.removed_epoch(seat).unwrap(), Some(300));
        }
        let others = credits.iter().filter(|(city, _)| !seats.contains(city)).count();
        assert_eq!(others, 297, "the other cities of the month are exactly the rest of the window");
    }

    // ---- the freeze and the encumbrance test, through a real award store --------------------------------------------------------------

    /// An award store and a key table where cities 3, 4 and 9 hold throwaway keys, over `rig`'s decision store.
    struct AwardRig {
        awards: crate::chain_storage::awards::AwardStore,
        cities: CityCounters,
        keys: crate::chain_storage::city_keys::CityKeys,
        signers: BTreeMap<u32, TestKey>,
    }

    impl AwardRig {
        fn new(rig: &Rig) -> Self {
            use crate::chain_storage::city_keys::{CityKeySet, CityKeys};
            let signers: BTreeMap<u32, TestKey> = [3u32, 4, 9].iter().map(|c| (*c, TestKey::from_bytes(&[0x50 + *c as u8; 32]))).collect();
            let mut set = CityKeySet::frozen().unwrap();
            for (city, sk) in &signers {
                set = Arc::new(set.repointed_for_test(*city, sk.verifying_key().to_bytes()));
            }
            let mut cities = counters_over(rig);
            let mut awards = crate::chain_storage::awards::AwardStore::in_memory();
            awards.begin_block(0).unwrap();
            awards.commit_block().unwrap();
            cities.begin_block(1).unwrap();
            awards.begin_block(1).unwrap();
            AwardRig { awards, cities, keys: CityKeys::with_set_for_test(set), signers }
        }

        /// Registers a 1 AGC award for `city` at `epoch` (opening the city's epoch first), expiring `ttl` epochs later, under commitment `[c; 32]`.
        fn register(&mut self, city: u32, epoch: u32, ttl: u32, c: u8) -> Result<(), crate::chain_storage::awards::AwardError> {
            use crate::chain_storage::awards::{AwardDigest, SignedAward};
            if self.cities.state(city).unwrap().cap_epoch.map_or(true, |e| e < epoch) {
                self.cities.open_epoch(city, epoch).unwrap();
            }
            let terms = phase1_math::AwardTerms {
                code: [0x0C; 32],
                city,
                total: COIN,
                schedule: vec![2500, 5000, 7500, 10_000],
                commitment: [c; 32],
                expiry_epoch: epoch + ttl,
            };
            let signature = self.signers[&city].sign(&terms.digest(&[0u8; 32])).to_bytes();
            self.awards.register(&SignedAward { terms, signature }, &self.keys, &mut self.cities, epoch)
        }
    }

    fn is_frozen_refusal(r: &Result<(), crate::chain_storage::awards::AwardError>) -> bool {
        matches!(r, Err(crate::chain_storage::awards::AwardError::Rule(m)) if m.contains("named for removal"))
    }

    /// ⭐ **I18, the new-award freeze**: awards register freely until the block that carries the seal, a city the seal names registers none from it
    /// (refused by a named rule that writes nothing), a city it does not name is unaffected, and a replacement seal lifts the freeze (I23). The
    /// seal's own block: term items are the block's LAST effect, so an award in the same block, before the seal, registered.
    #[test]
    fn story_10_5_a_city_named_for_removal_registers_no_new_award_until_a_replacement_seal_lifts_it() {
        let mut rig = Rig::new();
        let mut a = AwardRig::new(&rig);
        // One epoch before the seal (and the seal's own block, before the seal is recorded): registers.
        a.register(3, 279, 3, 1).expect("before the seal");
        a.register(3, 280, 3, 2).expect("in the seal's own block, ahead of its term items");
        rig.apply(280, &[seal_item(&removing(&rig, 1, &[3]))]).unwrap();
        // From the seal: city 3 is frozen; city 4 (not named) registers.
        let before = a.cities.state(3).unwrap();
        let refused = a.register(3, 281, 3, 3);
        assert!(is_frozen_refusal(&refused), "{refused:?}");
        assert_eq!(a.cities.state(3).unwrap().encumbered_total, before.encumbered_total, "a refused award encumbers nothing");
        assert!(a.awards.get(&[3; 32]).unwrap().is_none());
        a.register(4, 281, 3, 4).expect("a city the seal does not name");
        // Still frozen at the last epoch before the boundary (the cutoff has passed, nothing can lift it).
        let mut late = Rig::new();
        late.apply(288, &[seal_item(&removing(&late, 1, &[3]))]).unwrap();
        let mut b = AwardRig::new(&late);
        let r = b.register(3, 295, 3, 5);
        assert!(is_frozen_refusal(&r), "{r:?}");
        // A replacement seal that no longer names city 3 lifts the freeze at once, and names city 9 instead.
        rig.apply(282, &[seal_item(&removing(&rig, 2, &[9]))]).unwrap();
        a.register(3, 283, 3, 6).expect("the replacement seal lifted the freeze");
        let r = a.register(9, 283, 3, 7);
        assert!(is_frozen_refusal(&r), "the new seal freezes city 9: {r:?}");
        // Once the boundary is reached the seal freezes nothing: the removal was applied or skipped and the city carries on.
        let r = a.register(9, 300, 3, 8);
        assert!(r.is_ok(), "at the boundary the next boundary is 600 and nothing is sealed for it: {r:?}");
    }

    /// ⭐ **D-215 item 3 (ii), the encumbrance test through the real award store.** An award that has EXPIRED but is not pruned counts as zero (the city
    /// is removed); one that is live and unexpired at the boundary (here: registered before the seal, which the freeze would forbid on a real chain)
    /// keeps the city, SKIPPED, with the rest of the decision applying; a fully released or settled award is not encumbrance either.
    #[test]
    fn story_10_5_an_expired_but_unpruned_award_counts_as_zero_and_a_live_one_skips_the_removal() {
        let mut rig = Rig::new();
        let mut a = AwardRig::new(&rig);
        // City 3: an award that expires at 283 and is never pruned (nothing touches the city). Its counters still show encumbrance.
        a.register(3, 280, 3, 1).unwrap();
        assert_eq!(a.cities.state(3).unwrap().encumbered_total, COIN);
        assert!(!a.awards.encumbered_at(3, 300).unwrap(), "expired at 283: zero encumbrance at the boundary");
        assert!(a.awards.encumbered_at(3, 283).unwrap(), "still live AT its expiry epoch (it expires when the epoch passes it)");
        assert!(!a.awards.encumbered_at(3, 284).unwrap());
        // City 9: an award registered late, expiring at 301, past the boundary.
        a.register(9, 295, 6, 2).unwrap();
        assert!(a.awards.encumbered_at(9, 300).unwrap(), "live at the boundary");
        assert!(a.awards.encumbered_at(9, 301).unwrap(), "it expires when the epoch passes 301");
        assert!(!a.awards.encumbered_at(9, 302).unwrap());
        assert!(!a.awards.encumbered_at(4, 300).unwrap(), "a city with no award");
        // The decision names 3, 4 and 9; it lands, and the removals are applied with the award store's own test.
        rig.apply(282, &[seal_item(&removing(&rig, 1, &[3, 4, 9]))]).unwrap();
        let AwardRig { awards, mut cities, .. } = a;
        let done = cities
            .apply_removals(300, |city| awards.encumbered_at(city, 300).map_err(|e| CityError::Terms(e.to_string())))
            .unwrap();
        assert_eq!(
            done,
            vec![
                RemovalOutcome::Removed { city: 3 },
                RemovalOutcome::Removed { city: 4 },
                RemovalOutcome::Skipped { city: 9, why: SkipReason::Encumbered },
            ],
            "the unpruned expired award did not hold city 3; the live one held city 9; the decision was not refused"
        );
        assert_eq!(cities.removed_epoch(9).unwrap(), None);
        assert_eq!(cities.removed_epoch(3).unwrap(), Some(300));
    }

    /// **Dormancy is not a gate (D-211):** the chain does not require a city to have been dormant. A city with outflow, minted coins and collected
    /// demurrage (an ACTIVE city) is removed exactly like a dormant one when it has no encumbrance; the public outflow counter is what a Foundation
    /// citing dormancy points at, and the chain never checks it.
    #[test]
    fn story_10_5_dormancy_is_not_a_gate_an_active_city_is_removed_too() {
        let mut rig = Rig::new();
        let seal = removing(&rig, 1, &[3, 9]);
        land(&mut rig, 282, 282, &seal, &[]);
        let mut c = counters_over(&rig);
        // City 3 is dormant (never any outflow). City 9 is active: it paid out, minted some of it, and collected demurrage.
        c.begin_block(1).unwrap();
        c.tamper_state(9, |row| {
            row.demurrage_in = 4 * COIN;
            row.outflow = 6 * COIN;
            row.minted = 2 * COIN;
            row.encumbered_total = 6 * COIN;
            row.disencumbered_total = 6 * COIN;
        });
        c.commit_block().unwrap();
        c.begin_block(2).unwrap();
        let done = c.apply_removals(300, |_| Ok(false)).unwrap();
        c.commit_block().unwrap();
        assert_eq!(done, vec![RemovalOutcome::Removed { city: 3 }, RemovalOutcome::Removed { city: 9 }]);
        assert_eq!(c.removed_epoch(9).unwrap(), Some(300));
        let row = c.state(9).unwrap();
        assert_eq!((row.outflow, row.minted, row.demurrage_in), (6 * COIN, 2 * COIN, 4 * COIN), "its public counters are untouched and readable");
        assert_eq!(check_entitlement(&c, 700).unwrap(), None, "the mint invariant still holds for the removed, active city");
    }

    /// ⭐ **An ADDED city (id past the genesis roster) can be removed by a later decision** (Story 10.4's rig): the flag is written, `check_not_removed`
    /// refuses it from the removal epoch, a payment naming it is refused as `CityRemoved` by the state's own check, and its accrual stops.
    #[test]
    fn story_10_5_an_added_city_can_be_removed_by_a_later_decision() {
        use crate::chain_storage::agc_state::payment_city_reject;
        use crate::validation::payment::RejectReason;
        let mut rig = Rig::new();
        let (seal, chunks) = adding(&rig, 300, 1, &[(ADDED, 1_200, 11)]);
        land(&mut rig, 280, 281, &seal, &chunks);
        // The decision for boundary 600 removes it (sealed inside that boundary's window).
        let (second, _) = decision(&rig, 600, 1, &[], vec![removal(ADDED)]);
        rig.apply(580, &[seal_item(&second)]).unwrap();
        let mut c = counters_over(&rig);
        c.begin_block(1).unwrap();
        let done = c.apply_removals(600, |_| Ok(false)).unwrap();
        c.commit_block().unwrap();
        assert_eq!(done, vec![RemovalOutcome::Removed { city: ADDED }]);
        assert_eq!(c.removed_epoch(ADDED).unwrap(), Some(600));
        assert!(c.check_not_removed(ADDED, 599).is_ok());
        assert!(matches!(c.check_not_removed(ADDED, 600), Err(CityError::CityRemoved { city, removed_epoch: 600, .. }) if city == ADDED));
        assert_eq!(payment_city_reject(&c, None, ADDED, 599), Ok(()));
        assert_eq!(payment_city_reject(&c, None, ADDED, 600), Err(RejectReason::CityRemoved { city: ADDED }));
        assert_eq!(payment_city_reject(&c, None, ADDED + 1, 600), Err(RejectReason::CityNotOnRoster { city: ADDED + 1 }), "an id nobody added is still a roster miss");
        assert_eq!(c.available(ADDED, 900).unwrap(), c.available(ADDED, 600).unwrap(), "it accrues nothing after the removal epoch");
        assert_eq!(c.available(ADDED, 600).unwrap(), 30_000, "the whole decided term: 300 epochs of 1,200 a year");
    }

    // ⭐ DW-440 (Heiko M-1, Story 10.5 review): the resolver's cache stamp covers the seal's removal list and total. The repro is
    // an internal security record (not published); both tests FAILED before `TermDecisionStamp::seal_content`.
    fn cities_of(t: &crate::chain_storage::term_resolver::Tables) -> Vec<u32> {
        t.removals_at(300).expect("a complete decision for 300").iter().map(|r| r.city).collect()
    }

    /// Two seals, one boundary, one revision, one (empty) chunk set, different removals: only the removal list differs.
    #[test]
    fn story_10_5_dw440_the_resolver_cache_serves_a_stale_removal_list_after_a_rewind() {
        let mut rig = Rig::new();
        let long_lived = counters_over(&rig); // the running node's engine: its resolver cache lives across a reorg
        let a = removing(&rig, 1, &[3]);
        rig.apply(282, &[seal_item(&a)]).unwrap();
        let h_a = rig.last_height;
        assert_eq!(cities_of(&long_lived.term_tables().unwrap()), vec![3], "fork A, cached under (1, root, 0)");
        // The reorg: fork A's block is undone, fork B carries the Foundation's other seal with the SAME revision.
        assert!(rig.account.rollback_term_at(h_a).unwrap());
        rig.applied = 0;
        let b = removing(&rig, 1, &[4]);
        assert_ne!(a.digest(&rig.genesis()), b.digest(&rig.genesis()), "two different signed seals");
        rig.apply(282, &[seal_item(&b)]).unwrap();
        let fresh = counters_over(&rig); // a node that restarted, or that never saw fork A
        assert_eq!(cities_of(&fresh.term_tables().unwrap()), vec![4]);
        assert_eq!(cities_of(&long_lived.term_tables().unwrap()), vec![4], "the long-lived engine must read fork B's removals, not fork A's");
    }

    /// The consequence, at the point the flag is written: the two engines remove DIFFERENT cities at the boundary.
    #[test]
    fn story_10_5_dw440_two_engines_on_one_chain_remove_different_cities_at_the_boundary() {
        let mut rig = Rig::new();
        let mut long_lived = counters_over(&rig);
        let a = removing(&rig, 1, &[3]);
        rig.apply(282, &[seal_item(&a)]).unwrap();
        let h_a = rig.last_height;
        let _ = long_lived.term_tables().unwrap();
        assert!(rig.account.rollback_term_at(h_a).unwrap());
        rig.applied = 0;
        let b = removing(&rig, 1, &[4]);
        rig.apply(282, &[seal_item(&b)]).unwrap();
        let mut fresh = counters_over(&rig);
        long_lived.begin_block(1).unwrap();
        let x = long_lived.apply_removals(300, |_| Ok(false)).unwrap();
        fresh.begin_block(1).unwrap();
        let y = fresh.apply_removals(300, |_| Ok(false)).unwrap();
        assert_eq!(x, y, "one chain, one store: both engines must remove the same cities");
    }
}

/// Story 23.4 (D-844): a term seal's signature needs both halves; and a second valid signature over the same seal (hybrid signing is hedged,
/// so any number exist) never applies it, or charges for it, a second time.
#[test]
fn story_23_4_a_term_seal_needs_both_halves_of_each_signature() {
    let mut rig = Rig::new();
    let (seal, _) = decision(&rig, 300, 1, &rate_entries(3), vec![]);
    assert_eq!(seal.signatures[0].1.len(), 7_920);
    // The wire: a third signature is not read.
    let mut three = seal.clone();
    three.signatures = vec![seal.signatures[0]; 3];
    let wire = seal_item(&three).to_wire();
    let mut input: &[u8] = &wire;
    assert!(crate::chain_storage::foundation::term::TermItem::read_wire(&mut input).is_err());
    for at in [3, 100, phase1_math::HYBRID_SIGNATURE_BYTES - 1] {
        let mut bad = seal.clone();
        bad.signatures[0].1[at] ^= 1;
        let before = rig.store.rows();
        let e = rig.refusal(5, &[seal_item(&bad)]);
        assert!(matches!(e, TermError::Signature(FoundationPaymentError::BadSignature { index: 0 })), "byte {at}: {e:?}");
        assert_eq!(rig.store.rows(), before);
    }
    let mut again = seal.clone();
    again.signatures[0].1 =
        crate::chain_storage::authority_sig::hybrid_sign(&rig.key.0.ed_seed, &rig.key.0.slh_seed_material, &seal.digest(&rig.genesis()));
    assert_ne!(again.signatures, seal.signatures, "a second signature over the same bytes");
    again.verify_signatures(&rig.account.signer_set().unwrap().clone(), &rig.genesis()).expect("and a valid one");
    let fee = rig.apply(5, &[seal_item(&seal)]).unwrap();
    assert!(fee > 0);
    let after = rig.store.rows();
    let e = rig.refusal(5, &[seal_item(&again)]);
    assert!(matches!(e, TermError::RevisionNotNext { latest: 1, got: 1 }), "{e:?}");
    assert_eq!(rig.store.rows(), after, "nothing is applied or charged a second time");
}
