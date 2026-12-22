// Copyright 2026. The AggoraCoin Project
//
// Story 16.24 (D-812, D-814): **a city key is replaced by a re-key two keys sign, through the live chain state.** The account-level tests
// (`foundation::rekey::tests`) prove the batch, the digests, the two signature halves and every refusal; the model's (`reference/phase1-math/tests/rekey.rs`)
// prove the record and the void arithmetic. These prove the WIRING, on LocalNet's 10-block epochs: the key in force at an epoch, the freeze from the block AFTER
// the seal (an item in the seal's own block stands), the void at the switch (released stages stand, the remainder returns, `C` is never re-used), payments
// still crediting a frozen city, a reorg across the seal and across the switch (every table byte for byte), the same key refused to a second city, the
// pre-rewind signature rule, and the roster-wide scale (1,000 cities, a batch a block).
//   cd node && cargo test --release -p tari_core --lib story_16_24_ -- --test-threads=1
//   cd node && cargo test --release -p tari_core --lib --features localnet-foundation-signer,localnet-checkpoint-signer -- --test-threads=1 story_16_24_localnet
use crate::chain_storage::authority_sig::{localnet_city_secret, test_keys::TestKey};
use phase1_math::{CancelTerms, COIN};
use sha2::{Digest, Sha256};

use super::{
    awards::{chained_award, relax_first_release},
    foundation_payment::{install, keys},
    *,
};
use crate::{
    blocks::agc_block::{signed_sync, StageAction},
    chain_storage::{
        awards::{AwardDigest, CancelDigest, SignedCancel},
        chain_binding::test_genesis,
        foundation::{
            rekey::{CityRekeyBatch, RekeyEntry},
            term::{build_chunks, TermDecisionChunk, TermDecisionSeal, TermEntry, TermItem},
        },
    },
    consensus::checkpoints::TestFounderSetGuard,
};

const CITY: u32 = 5;

/// The published secrets of LocalNet's city `city` (`Resources/build_localnet_city_keys.py`, Story 23.3: both halves).
fn old_key(city: u32) -> TestKey {
    TestKey(localnet_city_secret(city))
}

fn fresh(n: u8) -> TestKey {
    TestKey::from_bytes(&[n; 32])
}

/// A LocalNet state with the two test keys installed (the Foundation's and the founder's, 1-of-1 each) and the first-release wait off.
struct World {
    s: AgcChainState<ModelCheck>,
    fk: TestKey,
    ck: TestKey,
    seed: u64,
    chain: Vec<AgcBlock>,
    _g: Option<(crate::chain_storage::foundation::TestSignerSetGuard, TestFounderSetGuard)>,
}

fn world() -> World {
    let fk = keys(1).remove(0);
    // Stories 23.4 and 23.5: both keys are hybrid.
    let ck = TestKey::random();
    let g = (install(std::slice::from_ref(&fk), 1), TestFounderSetGuard::install(vec![ck.verifying_key().to_bytes()], 1));
    let mut s = started(ModelCheck::default());
    relax_first_release(&mut s);
    World { s, fk, ck, seed: 10_000, chain: Vec::new(), _g: Some(g) }
}

fn epoch_of(s: &AgcChainState<ModelCheck>, height: u64) -> u32 {
    phase1_math::epoch_at_height_in(height, s.blocks_per_epoch())
}

fn body_block(s: &mut AgcChainState<ModelCheck>, mut body: AgcBlockBody, seed: u64) -> Result<AgcBlock, AgcStateError> {
    body.coinbase = Some(CoinbaseOutput::new(small(seed), tag(seed)).expect("canonical pk"));
    let preview = s.preview_body(&body, 1_000)?;
    let mut header = header_for(s, preview.note_root, preview.body_root);
    mine(&mut header, false);
    Ok(AgcBlock { header, body })
}

impl World {
    fn next_epoch(&self) -> u32 {
        epoch_of(&self.s, self.s.tip_height().unwrap().unwrap() + 1)
    }

    fn next_seed(&mut self) -> u64 {
        self.seed += 1;
        self.seed
    }

    /// Applies `body` as the next block (judged by the preview first), and remembers it.
    fn apply(&mut self, body: AgcBlockBody) -> AgcBlock {
        let seed = self.next_seed();
        let b = body_block(&mut self.s, body, seed).expect("the block previews");
        self.s.apply_block(&b).expect("the block applies");
        self.chain.push(b.clone());
        b
    }

    /// What the state says of `body` as the next block, with the state checked unchanged.
    fn refused(&mut self, body: AgcBlockBody) -> AgcStateError {
        let before = fingerprint(&self.s);
        let seed = self.next_seed();
        let e = body_block(&mut self.s, body, seed).expect_err("the block is refused");
        assert_eq!(fingerprint(&self.s), before, "a refused block changes nothing");
        e
    }

    fn to_epoch(&mut self, epoch: u32) {
        while self.next_epoch() < epoch {
            self.apply(AgcBlockBody::default());
        }
    }

    /// A batch re-keying `entries` (city, new key, revision), signed by both halves under their own tags.
    fn batch(&self, entries: &[(u32, &TestKey, u32)], not_after: u32) -> CityRekeyBatch {
        let mut b = CityRekeyBatch {
            not_after_epoch: not_after,
            reason_code: 1,
            reason_text: b"the city lost its key".to_vec(),
            entries: entries.iter().map(|(city, k, revision)| RekeyEntry { city: *city, new_key: k.verifying_key().to_bytes(), revision: *revision }).collect(),
            foundation_signatures: Vec::new(),
            founder_signatures: Vec::new(),
        };
        b.sign_foundation_as(&test_genesis(), 0, &self.fk.0);
        b.sign_founder_as(&test_genesis(), 0, &self.ck.0);
        b
    }

    fn status(&self, city: u32, epoch: u32) -> crate::chain_storage::city_counters::KeyStatus {
        self.s.cities().unwrap().key_status(city, epoch).unwrap()
    }

    fn award(&self, c: &[u8; 32]) -> crate::chain_storage::awards::StoredAward {
        self.s.awards().unwrap().get(c).unwrap().expect("a live row")
    }
}

fn body_with(awards: Vec<crate::chain_storage::awards::SignedAward>, stage: Vec<StageAction>, cancels: Vec<SignedCancel>, term: Vec<TermItem>) -> AgcBlockBody {
    AgcBlockBody { awards, stage_actions: stage, cancels, term_items: term, ..Default::default() }
}

fn cancel_of(award: &crate::chain_storage::awards::SignedAward, key: &TestKey) -> SignedCancel {
    let t = CancelTerms { code: award.terms.code, city: award.terms.city, commitment: award.terms.commitment };
    SignedCancel { signature: key.sign(&t.digest(&test_genesis())).to_bytes(), terms: t }
}

fn names(e: &AgcStateError, kind: &str, needle: &str) -> bool {
    matches!(e, AgcStateError::Item { kind: k, reason, .. } if *k == kind && reason.contains(needle)) && e.is_the_blocks_fault()
}

/// ⭐ **The whole life of a re-key through the live chain.** An award A the old key signed is registered, synced and half released; the batch is sealed in
/// epoch 2 beside a release of A in the SAME block (which stands); from the next block everything under the city is frozen, the old key still verifying
/// (the freeze, not the signature, refuses) and the new key not yet; payments still credit; at epoch 5 the new key verifies and the old does not, and the
/// first touch voids A: its released stages stand, the remainder returns, `C` is a tombstone, and the city's new key registers B.
#[test]
fn story_16_24_a_re_key_freezes_from_the_next_block_switches_three_epochs_on_and_voids_the_old_keys_awards() {
    let mut w = world();
    let (old, new) = (old_key(CITY), fresh(0x42));
    w.to_epoch(2);
    let (award_a, k, c_a) = chained_award(&mut w.s, 11, COIN, &old, 8);
    w.apply(body_with(vec![award_a.clone()], vec![], vec![], vec![]));
    w.apply(body_with(vec![], vec![signed_sync(&test_genesis(), c_a, &k[1], [9; 32])], vec![], vec![]));
    // Before the seal nothing is pending, and the genesis key is the key in force.
    assert_eq!(w.status(CITY, 2), crate::chain_storage::city_counters::KeyStatus { revision: 0, pending: false });
    assert_eq!(w.s.city_keys.key_at(CITY, 2).unwrap(), Some(old.verifying_key().to_bytes()));

    // The seal's own block: the release of A, in the same block, is judged against the parent's state and stands (D-814 §1 (c)).
    let batch = w.batch(&[(CITY, &new, 1)], 2);
    let seal_block = w.apply(body_with(
        vec![],
        vec![StageAction::Release { c: c_a, k_i: k[2], bps: 2500 }],
        vec![],
        vec![TermItem::Rekey(batch)],
    ));
    assert_eq!(w.award(&c_a).award.released, COIN * 2500 / 10_000, "an item in the seal's own block stands");
    assert_eq!(w.status(CITY, 2), crate::chain_storage::city_counters::KeyStatus { revision: 0, pending: true }, "pending from the next block");
    assert_eq!(w.s.city_keys.key_at(CITY, 4).unwrap(), Some(old.verifying_key().to_bytes()), "the old key is in force until the switch");
    assert_eq!(w.s.city_keys.key_at(CITY, 5).unwrap(), Some(new.verifying_key().to_bytes()), "and the new key from epoch 2 + 3");
    let rec = w.s.foundation().unwrap().rekey_record(CITY).unwrap().unwrap();
    assert_eq!((rec.record.latest.switch_epoch, rec.seal_height), (5, seal_block.header.height), "a public record of when it was sealed");

    // Story 18.19: what `GetAgcCityKey` serves after the seal's block: the old key in force, the re-key pending with the epoch of its switch.
    let read = crate::chain_storage::agc_selector::read_city_key(&w.s, CITY).unwrap();
    assert_eq!((read.tip_height, read.tip_epoch, read.city, read.revision_in_force), (seal_block.header.height, 2, CITY, 0));
    assert_eq!(read.key_in_force, old.verifying_key().to_bytes());
    let latest = read.latest.expect("a sealed re-key");
    assert_eq!((latest.revision, latest.new_key, latest.seal_height, latest.switch_epoch, latest.pending), (1, new.verifying_key().to_bytes(), seal_block.header.height, 5, true));
    let never = crate::chain_storage::agc_selector::read_city_key(&w.s, CITY + 1).unwrap();
    assert_eq!((never.revision_in_force, never.key_in_force, never.latest), (0, old_key(CITY + 1).verifying_key().to_bytes(), None));
    let e = crate::chain_storage::agc_selector::read_city_key(&w.s, 4_000_000).unwrap_err();
    assert!(matches!(e, AgcStateError::Cities(crate::chain_storage::city_counters::CityError::CityNotInRoster { city: 4_000_000, .. })), "{e:?}");

    // The freeze: each item refused by name, the old key's signature NOT the reason (it verifies until the switch).
    let (fresh_award, _, _) = chained_award(&mut w.s, 12, COIN, &old, 8);
    let e = w.refused(body_with(vec![fresh_award.clone()], vec![], vec![], vec![]));
    assert!(names(&e, "award", "CityKeyBeingReplaced"), "{e:?}");
    let e = w.refused(body_with(vec![], vec![StageAction::Release { c: c_a, k_i: k[3], bps: 5000 }], vec![], vec![]));
    assert!(names(&e, "stage action", "CityKeyBeingReplaced"), "{e:?}");
    let e = w.refused(body_with(vec![], vec![signed_sync(&test_genesis(), c_a, &k[1], [8; 32])], vec![], vec![]));
    assert!(names(&e, "stage action", "CityKeyBeingReplaced"), "a sync too: {e:?}");
    let e = w.refused(body_with(vec![], vec![], vec![cancel_of(&award_a, &old)], vec![]));
    assert!(names(&e, "cancellation", "CityKeyBeingReplaced"), "{e:?}");
    // The new key does not verify before the switch.
    let (by_new, _, _) = chained_award(&mut w.s, 13, COIN, &new, 8);
    let e = w.refused(body_with(vec![by_new], vec![], vec![], vec![]));
    assert!(names(&e, "award", "signature"), "{e:?}");
    // A payment naming the frozen city still credits it (a re-key touches no Mechanism 2 credit).
    let before = w.s.cities().unwrap().state(CITY).unwrap().demurrage_in;
    let root = root_now(&w.s);
    let seed = w.next_seed();
    let pay = build(&mut w.s, Build::new(vec![owing(1, root, CITY, (5 * COIN) as u64)], seed));
    w.s.apply_block(&pay).unwrap();
    w.chain.push(pay);
    assert_eq!(w.s.cities().unwrap().state(CITY).unwrap().demurrage_in, before + 5 * COIN, "the frozen city is credited");
    // Another city is untouched by it.
    let other = chained_award_for(&mut w.s, 21, 6);
    w.apply(body_with(vec![other], vec![], vec![], vec![]));

    // Epoch 4 (still two epochs short of 5): frozen, and the replacement key still not valid.
    w.to_epoch(4);
    let e = w.refused(body_with(vec![], vec![StageAction::Release { c: c_a, k_i: k[3], bps: 5000 }], vec![], vec![]));
    assert!(names(&e, "stage action", "CityKeyBeingReplaced"), "{e:?}");

    // Epoch 5, the switch: the old key signs nothing new; the new key does.
    w.to_epoch(5);
    assert_eq!(w.status(CITY, 5), crate::chain_storage::city_counters::KeyStatus { revision: 1, pending: false });
    // Story 18.19: `GetAgcCityKey` answers at the TIP's epoch. On the last block before the switch (the next block is epoch 5's first) it still shows the
    // old key and a pending re-key, as `docs/operations/incident-runbook.md` section 3.1 warns.
    let read = crate::chain_storage::agc_selector::read_city_key(&w.s, CITY).unwrap();
    assert_eq!((read.tip_epoch, read.revision_in_force, read.key_in_force), (4, 0, old.verifying_key().to_bytes()));
    assert!(read.latest.expect("the re-key's record").pending);
    let (by_old, _, _) = chained_award(&mut w.s, 14, COIN, &old, 11);
    let e = w.refused(body_with(vec![by_old], vec![], vec![], vec![]));
    assert!(names(&e, "award", "signature"), "the old key no longer authorises this city: {e:?}");
    // A's stage actions are refused: the touch prunes the void award first, so it is "pruned"; the block that touches the city otherwise is what prunes it for real.
    let e = w.refused(body_with(vec![], vec![StageAction::Release { c: c_a, k_i: k[3], bps: 5000 }], vec![], vec![]));
    assert!(names(&e, "stage action", "pruned"), "{e:?}");
    let e = w.refused(body_with(vec![], vec![], vec![cancel_of(&award_a, &old)], vec![]));
    assert!(matches!(e, AgcStateError::Item { .. }), "an old-key cancellation of a void award: {e:?}");
    let city_before = w.s.cities().unwrap().state(CITY).unwrap();
    let remainder = award_a.terms.total - w.award(&c_a).award.released;
    assert_eq!(remainder, COIN * 7500 / 10_000);
    // The new key's award B registers, and registering it touches the city: A is voided and pruned FIRST (the cap is regained before B is judged).
    let (award_b, _, c_b) = chained_award(&mut w.s, 15, COIN, &new, 11);
    w.apply(body_with(vec![award_b.clone()], vec![], vec![], vec![]));
    // Story 18.19: with a block of epoch 5 as the tip, the same read shows the new key in force at its revision, nothing pending.
    let read = crate::chain_storage::agc_selector::read_city_key(&w.s, CITY).unwrap();
    assert_eq!((read.tip_epoch, read.revision_in_force, read.key_in_force), (5, 1, new.verifying_key().to_bytes()));
    let latest = read.latest.expect("the re-key's record");
    assert_eq!((latest.revision, latest.new_key, latest.switch_epoch, latest.pending), (1, new.verifying_key().to_bytes(), 5, false));
    assert!(w.s.awards().unwrap().is_pruned(&c_a).unwrap(), "A is a tombstone: its C is never registered again");
    let city_after = w.s.cities().unwrap().state(CITY).unwrap();
    assert_eq!(
        city_after.disencumbered_total - city_before.disencumbered_total,
        remainder,
        "the remainder returned to available and nothing else did (stages already released stand, no coin was burned)"
    );
    assert_eq!(city_after.encumbered_total - city_after.disencumbered_total, COIN, "only B still encumbers");
    assert_eq!(city_after.outflow - city_before.outflow, crate::blocks::agc_block::item_fee(&award_b), "a void pays nobody: the only outflow is B's own fee");
    assert_eq!(w.award(&c_b).key_revision, 1, "B is registered under the revision in force");
    // A voided C is never re-used: the same award cannot register again while its tombstone lives.
    let resigned = crate::chain_storage::awards::SignedAward {
        signature: new.sign(&AwardDigest::digest(&award_a.terms, &test_genesis())).to_bytes(),
        terms: award_a.terms.clone(),
    };
    let e = w.refused(body_with(vec![resigned], vec![], vec![], vec![]));
    assert!(names(&e, "award", "duplicate"), "{e:?}");
    // The new key cancels B; the old key's cancellation of B is refused as a bad signature.
    let e = w.refused(body_with(vec![], vec![], vec![cancel_of(&award_b, &old)], vec![]));
    assert!(names(&e, "cancellation", "signature"), "{e:?}");
    w.apply(body_with(vec![], vec![], vec![cancel_of(&award_b, &new)], vec![]));
    assert!(w.award(&c_b).award.settled);
}

/// An award for another city, signed by its own published key (cheap: one extra award that must stay untouched by CITY's re-key).
fn chained_award_for(s: &mut AgcChainState<ModelCheck>, seed: u64, city: u32) -> crate::chain_storage::awards::SignedAward {
    let (mut a, _, _) = chained_award(s, seed, COIN, &old_key(city), 8);
    a.terms.city = city;
    a.signature = old_key(city).sign(&AwardDigest::digest(&a.terms, &test_genesis())).to_bytes();
    a
}

/// ⭐ **A reorg across the seal and across the switch restores every table byte for byte.** Rewinding the seal's block lifts the freeze and the record; a
/// branch carrying a release at that height applies it; replaying the seal restores the record. Rewinding below the first block of epoch 5 puts the old key
/// back in force with no write, and un-prunes the void award; replaying voids it again, identically.
#[test]
fn story_16_24_a_reorg_across_the_seal_and_across_the_switch_restores_the_foundation_and_award_tables_exactly() {
    let mut w = world();
    let (old, new) = (old_key(CITY), fresh(0x42));
    w.to_epoch(2);
    let (award_a, k, c_a) = chained_award(&mut w.s, 11, COIN, &old, 8);
    w.apply(body_with(vec![award_a.clone()], vec![], vec![], vec![]));
    w.apply(body_with(vec![], vec![signed_sync(&test_genesis(), c_a, &k[1], [9; 32])], vec![], vec![]));
    let fork = w.s.tip_height().unwrap().unwrap();
    let before_seal = fingerprint(&w.s);
    let batch = w.batch(&[(CITY, &new, 1)], 2);
    // The two siblings at height fork + 1: the seal, and a release of A.
    let seal = body_block(&mut w.s, body_with(vec![], vec![], vec![], vec![TermItem::Rekey(batch)]), 900).unwrap();
    let release = body_block(&mut w.s, body_with(vec![], vec![StageAction::Release { c: c_a, k_i: k[2], bps: 2500 }], vec![], vec![]), 901).unwrap();
    w.s.apply_block(&seal).unwrap();
    let with_seal = fingerprint(&w.s);
    assert_ne!(with_seal, before_seal);
    assert!(w.s.foundation().unwrap().rekey_record(CITY).unwrap().is_some());
    // Rewinding the seal's block: the freeze lifts, the record is gone, every row is as it was.
    w.s.rewind_to(fork).unwrap();
    assert_eq!(fingerprint(&w.s), before_seal, "byte for byte");
    assert!(w.s.foundation().unwrap().rekey_record(CITY).unwrap().is_none());
    assert!(!w.status(CITY, 2).pending);
    // The branch that carries a release for the city at that height applies it.
    w.s.apply_block(&release).unwrap();
    assert_eq!(w.award(&c_a).award.released, COIN * 2500 / 10_000);
    w.s.rewind_to(fork).unwrap();
    // Re-applying the seal restores the record, identically.
    w.s.apply_block(&seal).unwrap();
    assert_eq!(fingerprint(&w.s), with_seal);
    // A reorg (not a rewind) from the seal onto the release branch: the two nodes agree.
    reorg_in_tests(&mut w.s, fork, std::slice::from_ref(&release)).expect("the sibling branch");
    assert!(w.s.foundation().unwrap().rekey_record(CITY).unwrap().is_none(), "a branch with no seal has no record");
    assert_eq!(w.award(&c_a).award.released, COIN * 2500 / 10_000);
    w.s.rewind_to(fork).unwrap();
    w.s.apply_block(&seal).unwrap();

    // Across the switch: up to the first block of epoch 5, then the block that touches the city and voids A.
    w.to_epoch(5);
    let (award_b, _, c_b) = chained_award(&mut w.s, 15, COIN, &new, 11);
    let before_void = fingerprint(&w.s);
    let height_before = w.s.tip_height().unwrap().unwrap();
    let touch = body_block(&mut w.s, body_with(vec![award_b], vec![], vec![], vec![]), 902).unwrap();
    w.s.apply_block(&touch).unwrap();
    let after_void = fingerprint(&w.s);
    assert!(w.s.awards().unwrap().is_pruned(&c_a).unwrap());
    w.s.rewind_to(height_before).unwrap();
    assert_eq!(fingerprint(&w.s), before_void, "byte for byte: A is a live row again");
    assert_eq!(w.award(&c_a).key_revision, 0);
    assert_eq!(w.s.city_keys.key_at(CITY, 5).unwrap(), Some(new.verifying_key().to_bytes()), "the switch is epoch-derived: no write undid it");
    w.s.apply_block(&touch).unwrap();
    assert_eq!(fingerprint(&w.s), after_void, "replaying voids it again, identically");
    assert!(w.award(&c_b).key_revision == 1);
    // Rewinding below the first block of epoch 5 puts the old key back in force.
    let epoch5_first = u64::from(5u32) * w.s.blocks_per_epoch();
    w.s.rewind_to(epoch5_first - 1).unwrap();
    assert_eq!(w.s.city_keys.key_at(CITY, 4).unwrap(), Some(old.verifying_key().to_bytes()));
}

/// A key the re-key named is another city's no more: the state refuses it for a second city, and a replacement before the switch restarts the clock while
/// the replaced key stays reserved for ever.
#[test]
fn story_16_24_a_replacement_restarts_the_clock_and_a_named_key_is_given_to_no_second_city() {
    let mut w = world();
    let (k1, k2, k3) = (fresh(0x51), fresh(0x52), fresh(0x53));
    w.to_epoch(2);
    w.apply(body_with(vec![], vec![], vec![], vec![TermItem::Rekey(w.batch(&[(CITY, &k1, 1)], 2))]));
    assert!(w.status(CITY, 4).pending);
    // A second city asking for k1: refused by name (nothing written).
    let batch = w.batch(&[(6, &k1, 1)], 2);
    let e = w.refused(body_with(vec![], vec![], vec![], vec![TermItem::Rekey(batch)]));
    assert!(matches!(&e, AgcStateError::Foundation(FoundationStoreError::Term(crate::chain_storage::foundation::term::TermError::RekeyKeyNotDistinct { city: 6 }))), "{e:?}");
    // Replaced at epoch 4: the switch moves from 5 to 7, the city stays frozen through 6, and k1 is never in force.
    w.to_epoch(4);
    w.apply(body_with(vec![], vec![], vec![], vec![TermItem::Rekey(w.batch(&[(CITY, &k2, 2)], 4))]));
    for epoch in 4..=6 {
        assert!(w.status(CITY, epoch).pending, "frozen through epoch {epoch}");
        assert_eq!(w.s.city_keys.key_at(CITY, epoch).unwrap(), Some(old_key(CITY).verifying_key().to_bytes()), "k1 is never in force");
    }
    assert_eq!(w.status(CITY, 7), crate::chain_storage::city_counters::KeyStatus { revision: 2, pending: false });
    assert_eq!(w.s.city_keys.key_at(CITY, 7).unwrap(), Some(k2.verifying_key().to_bytes()));
    // A third batch with revision 2 (equal) or 1 (older) is refused for ever; the retired k1 may not return to its own city either.
    let e = w.refused(body_with(vec![], vec![], vec![], vec![TermItem::Rekey(w.batch(&[(CITY, &k3, 2)], 4))]));
    assert!(format!("{e:?}").contains("RekeyRevisionNotNext"), "{e:?}");
    let e = w.refused(body_with(vec![], vec![], vec![], vec![TermItem::Rekey(w.batch(&[(CITY, &k1, 3)], 4))]));
    assert!(format!("{e:?}").contains("RekeyKeyNotDistinct"), "{e:?}");
}

/// The pre-rewind signature rule: a forged award on a city nobody re-keyed is still refused before the rewind; one on a city a batch of the branch re-keys is
/// deferred to the exact check (the key in force on a branch the node has not followed is not knowable from the store), and a valid branch that re-keys a
/// city and then awards under the NEW key is accepted by a reorg.
#[test]
fn story_16_24_the_pre_rewind_check_defers_only_what_a_branch_could_make_valid_and_a_re_keying_branch_reorgs_in() {
    let mut w = world();
    let (old, new) = (old_key(CITY), fresh(0x42));
    w.to_epoch(2);
    let fork = w.s.tip_height().unwrap().unwrap();
    // The branch: the seal in epoch 2, then plain blocks to epoch 5, then an award signed by the NEW key.
    let mut twin = world_replaying(&w);
    let batch = w.batch(&[(CITY, &new, 1)], 2);
    let mut branch = vec![body_block(&mut twin.s, body_with(vec![], vec![], vec![], vec![TermItem::Rekey(batch)]), 800).unwrap()];
    twin.s.apply_block(&branch[0]).unwrap();
    while twin.next_epoch() < 5 {
        let seed = twin.next_seed();
        let b = body_block(&mut twin.s, AgcBlockBody::default(), seed).unwrap();
        twin.s.apply_block(&b).unwrap();
        branch.push(b);
    }
    let (by_new, _, _) = chained_award(&mut twin.s, 31, COIN, &new, 11);
    let last = body_block(&mut twin.s, body_with(vec![by_new.clone()], vec![], vec![], vec![]), 801).unwrap();
    branch.push(last);
    // A forged award (a stranger's key) on a city NOT re-keyed, in a branch block of ANOTHER chain: refused before any rewind.
    let stranger = fresh(0x99);
    let (forged, _, _) = chained_award_other(&mut w.s, 41, &stranger, 8);
    let before = fingerprint(&w.s);
    let sibling = body_block_unchecked(&mut w.s, body_with(vec![forged], vec![], vec![], vec![]), 802);
    let e = w.s.choose_fork(fork, std::slice::from_ref(&sibling)).expect_err("forged");
    assert!(matches!(e, AgcStateError::Item { kind: "award", .. }), "{e:?}");
    assert_eq!(fingerprint(&w.s), before, "refused before anything is rewound");
    // The re-keying branch is accepted (its award is judged under the new key, after the rewind), though the node's own store knows no record.
    reorg_in_tests(&mut w.s, fork, &branch).expect("a branch that re-keys a city and then awards under the new key");
    assert_eq!(w.s.city_keys.key_at(CITY, 5).unwrap(), Some(new.verifying_key().to_bytes()));
    assert!(w.s.awards().unwrap().get(&by_new.terms.commitment).unwrap().is_some());
    let _ = old;
}

/// ⭐ (The room's test (b).) The twin of the forged-award test for a RE-KEYED city: the pre-rewind check does not refuse it early (the key on the branch is not
/// knowable from our store), the apply does, and the failed reorg leaves the state byte for byte as it was.
#[test]
fn story_16_24_a_forged_award_on_a_re_keyed_city_is_not_refused_early_but_by_the_apply_and_a_failed_reorg_changes_nothing() {
    let mut w = world();
    w.to_epoch(2);
    w.apply(AgcBlockBody::default());
    let fork = w.s.tip_height().unwrap().unwrap();
    let stranger = fresh(0x99);
    let (forged, _, _) = chained_award_other(&mut w.s, 51, &stranger, 8);
    let sibling = body_block_unchecked(&mut w.s, body_with(vec![forged], vec![], vec![], vec![]), 803);
    let batch = w.batch(&[(CITY, &fresh(0x42), 1)], 2);
    let seal_block = w.apply(body_with(vec![], vec![], vec![], vec![TermItem::Rekey(batch)]));
    let before = fingerprint(&w.s);
    // Pre-rewind: the city has a record, so the signature is DEFERRED: whatever refuses the branch here, it is not the early signature rule.
    match w.s.choose_fork(fork, std::slice::from_ref(&sibling)) {
        Err(AgcStateError::Item { kind: "award", reason, .. }) if reason.contains("signature") => panic!("refused early: {reason}"),
        _ => {},
    }
    assert_eq!(fingerprint(&w.s), before, "choosing a fork writes nothing");
    // The apply refuses it, after the rewind, and the reorg caller (DW-114) puts the old branch back: the state is what it was, byte for byte.
    w.s.hooks.skip_fork_choice = true;
    let outcome = w.s.reorg_or_restore(fork, std::slice::from_ref(&sibling), std::slice::from_ref(&seal_block)).expect("an outcome");
    w.s.hooks.skip_fork_choice = false;
    match outcome {
        ReorgOutcome::Refused { cause, restored } => {
            assert!(restored, "the chain had been rewound and the old branch was put back");
            assert!(names(&cause, "award", "signature"), "refused by the apply: {cause:?}");
        },
        ReorgOutcome::Switched(_) => panic!("a forged award switched the chain"),
    }
    assert_eq!(fingerprint(&w.s), before, "byte for byte");
    assert!(w.s.foundation().unwrap().rekey_record(CITY).unwrap().is_some(), "the seal's block is still the node's");
}

fn chained_award_other(s: &mut AgcChainState<ModelCheck>, seed: u64, key: &TestKey, expiry: u32) -> (crate::chain_storage::awards::SignedAward, Vec<crate::chain_storage::poseidon2::Field>, [u8; 32]) {
    chained_award(s, seed, COIN, key, expiry)
}

/// A block over the tip carrying `body`, built WITHOUT the preview's judgement (how a test makes a block the state must refuse).
fn body_block_unchecked(s: &mut AgcChainState<ModelCheck>, body: AgcBlockBody, seed: u64) -> AgcBlock {
    let mut b = Build::unchecked(Vec::new(), seed);
    b.awards = body.awards.clone();
    build(s, b)
}

/// A second node holding exactly the blocks `w` applied so far.
fn world_replaying(w: &World) -> World {
    // The same two keys stay installed (by `w`'s guards): a second node over the same chain, with no guards of its own.
    let mut s = started(ModelCheck::default());
    relax_first_release(&mut s);
    let mut x = World { s, fk: w.fk.clone(), ck: w.ck.clone(), seed: w.seed, chain: Vec::new(), _g: None };
    for b in &w.chain {
        x.s.apply_block(b).expect("the same chain applies");
        x.chain.push(b.clone());
    }
    x
}

/// ⭐ **The scale row: 1,000 cities re-keyed in nine blocks of one batch each (eight batches of 119 entries and one of 48).** Story 23.4 (D-844): a batch carries the
/// Foundation's 7,924 B hybrid signature, so one full batch (16,594 B) fits the 32,768 B floor budget and a second does not (D-846: one a block at the floor; before
/// this story three fitted). All nine are sealed inside epoch 2, so every city switches together three epochs on.
#[test]
fn story_16_24_a_thousand_cities_are_re_keyed_a_batch_a_block_and_switch_together() {
    let mut w = world();
    w.to_epoch(2);
    let keyed: Vec<TestKey> = (0..1_000u32).map(|i| TestKey::from_bytes(&Sha256::digest(format!("16.24 scale {i}").as_bytes()).into())).collect();
    let entries: Vec<(u32, &TestKey, u32)> = (0..1_000u32).map(|i| (100 + i, &keyed[i as usize], 1)).collect();
    let mut sizes = Vec::new();
    let batches: Vec<&[(u32, &TestKey, u32)]> = entries.chunks(phase1_math::REKEY_BATCH_MAX_ENTRIES).collect();
    assert_eq!(batches.len(), 9);
    for block in batches.chunks(1) {
        let items: Vec<TermItem> = block
            .iter()
            .map(|chunk| {
                let b = w.batch(chunk, 2);
                sizes.push(TermItem::Rekey(b.clone()).wire_len());
                TermItem::Rekey(b)
            })
            .collect();
        w.apply(body_with(vec![], vec![], vec![], items));
        // The cities of this block's batches, and none beyond, are frozen from now.
        for chunk in block {
            for (city, _, _) in chunk.iter().step_by(37) {
                assert!(w.status(*city, 2).pending, "city {city} is frozen from its own batch's block");
            }
        }
    }
    // A batch is 15,882 B and 72 B an entry (an entry is 4 + the 64-byte hybrid key + 4; Story 23.4: 8,026 B once the Foundation's signature was hybrid, 170 B
    // before; Story 23.5: the founder's signature is hybrid, 7,856 B more).
    let full = 15_882 + 72 * phase1_math::REKEY_BATCH_MAX_ENTRIES;
    assert_eq!(sizes, [vec![full; 8], vec![15_882 + 72 * 48]].concat(), "wire sizes: 15,882 + 72 B an entry");
    assert!(full <= phase1_math::M3_BLOCK_FLOOR_BYTES as usize && 2 * full > phase1_math::M3_BLOCK_FLOOR_BYTES as usize, "one full batch fits the floor budget and a second does not");
    assert_eq!(epoch_of(&w.s, w.s.tip_height().unwrap().unwrap()), 2, "all nine were sealed in epoch 2");
    for i in 0..1_000u32 {
        let city = 100 + i;
        let (before, after) = (w.s.city_keys.key_at(city, 4).unwrap().unwrap(), w.s.city_keys.key_at(city, 5).unwrap().unwrap());
        assert_eq!(after, keyed[i as usize].verifying_key().to_bytes(), "city {city} switches at epoch 5");
        assert_eq!(before, old_key(city).verifying_key().to_bytes(), "and not before");
        assert!(w.status(city, 4).pending && !w.status(city, 5).pending);
    }
    assert!(!w.status(99, 2).pending && !w.status(1_100, 2).pending, "the neighbours are untouched");
    // A single block cannot carry two batches that name one city, and a block may carry at most four batches.
    let again = w.batch(&[(100, &fresh(0x77), 2)], 2);
    let e = w.refused(body_with(vec![], vec![], vec![], vec![TermItem::Rekey(again.clone()), TermItem::Rekey(again)]));
    assert!(format!("{e:?}").contains("RekeyCityTwiceInBlock"), "{e:?}");
}

/// The Foundation's balance pays the batch's fee, and the fee is the block's (joins the coinbase), as every term item's.
#[test]
fn story_16_24_the_foundation_pays_the_batch_fee_and_the_block_carries_it() {
    let mut w = world();
    w.to_epoch(2);
    w.apply(AgcBlockBody::default()); // past epoch 2's boundary block (which settles, decays and spills the Foundation's balance)
    let before = w.s.foundation().unwrap().balance().unwrap();
    let b = w.batch(&[(CITY, &fresh(0x42), 1)], 2);
    let fee = phase1_math::FEE_PRICE_PER_BYTE * TermItem::Rekey(b.clone()).wire_len() as u128;
    let seed = w.next_seed();
    let block = body_block(&mut w.s, body_with(vec![], vec![], vec![], vec![TermItem::Rekey(b)]), seed).unwrap();
    let applied = w.s.apply_block(&block).unwrap();
    assert_eq!(w.s.foundation().unwrap().balance().unwrap(), before - fee);
    let reward = phase1_math::block_reward(w.s.record(applied.height - 1).unwrap().unwrap().generated_after);
    assert_eq!(applied.coinbase_amount, u128::from(reward) + fee, "the fee joins the block's fees");
}

/// With both LocalNet signer features a LocalNet re-key signed by the two PUBLISHED, worthless seeds is accepted, and a feature build refuses to run on any
/// other network (the same guards the seal and the checkpoint have).
#[cfg(all(feature = "localnet-foundation-signer", feature = "localnet-checkpoint-signer", not(feature = "localnet-foundation-multisig")))]
#[test]
fn story_16_24_localnet_published_seeds_re_key_on_localnet_and_the_feature_build_refuses_every_other_network() {
    use crate::{
        chain_storage::foundation::{check_signer_feature_network, localnet_signer},
        consensus::{checkpoints::check_checkpoint_feature_network, localnet_checkpoint_signer},
    };
    use tari_common::configuration::Network;
    let mut s = started(ModelCheck::default());
    while epoch_of(&s, s.tip_height().unwrap().unwrap() + 1) < 2 {
        let height = s.tip_height().unwrap().unwrap();
        let b = build(&mut s, Build::new(Vec::new(), 7_000 + height));
        s.apply_block(&b).unwrap();
    }
    let new = fresh(0x42);
    let mut b = CityRekeyBatch {
        not_after_epoch: 2,
        reason_code: 1,
        reason_text: b"published test keys".to_vec(),
        entries: vec![RekeyEntry { city: CITY, new_key: new.verifying_key().to_bytes(), revision: 1 }],
        foundation_signatures: Vec::new(),
        founder_signatures: Vec::new(),
    };
    b.sign_foundation_as(&test_genesis(), 0, &localnet_signer::secret());
    b.sign_founder_as(&test_genesis(), 0, &localnet_checkpoint_signer::secret());
    let block = body_block(&mut s, body_with(vec![], vec![], vec![], vec![TermItem::Rekey(b)]), 8_000).expect("the two published seeds re-key on LocalNet");
    s.apply_block(&block).unwrap();
    assert!(s.foundation().unwrap().rekey_record(CITY).unwrap().is_some());
    for network in [Network::TestNet, Network::MainNet] {
        assert!(check_signer_feature_network(network).is_err(), "{network:?}");
        assert!(check_checkpoint_feature_network(network).is_err(), "{network:?}");
    }
}

/// Without either feature a LocalNet re-key cannot verify: the founder set is empty, so the batch is refused by name and never accepted.
#[cfg(not(feature = "localnet-checkpoint-signer"))]
#[test]
fn story_16_24_localnet_without_the_checkpoint_feature_a_re_key_cannot_verify() {
    let fk = keys(1).remove(0);
    let _g = install(std::slice::from_ref(&fk), 1);
    let mut s = started(ModelCheck::default());
    while epoch_of(&s, s.tip_height().unwrap().unwrap() + 1) < 2 {
        let height = s.tip_height().unwrap().unwrap();
        let b = build(&mut s, Build::new(Vec::new(), 7_000 + height));
        s.apply_block(&b).unwrap();
    }
    let mut b = CityRekeyBatch {
        not_after_epoch: 2,
        reason_code: 1,
        reason_text: b"no founder key here".to_vec(),
        entries: vec![RekeyEntry { city: CITY, new_key: fresh(0x42).verifying_key().to_bytes(), revision: 1 }],
        foundation_signatures: Vec::new(),
        founder_signatures: Vec::new(),
    };
    b.sign_foundation_as(&test_genesis(), 0, &fk.0);
    b.sign_founder_as(&test_genesis(), 0, &fresh(0x43).0);
    let e = body_block(&mut s, body_with(vec![], vec![], vec![], vec![TermItem::Rekey(b)]), 8_000).expect_err("no founder key, no re-key");
    assert!(format!("{e:?}").contains("RekeyNoFounderKeys"), "{e:?}");
}

// ---- Heiko's F2 and F3 (a): the pre-rewind deferral for a branch with term items, and the re-key of an ADDED city -------------------

/// A signed seal (and its one chunk) for boundary 300 that LOWERS city 0 by 1,000 (no addition): any seal will do for the branch flag; a real one keeps
/// the branch honest.
fn lowering_decision(fk: &TestKey) -> (TermDecisionSeal, Vec<TermDecisionChunk>) {
    lowering_decision_of(fk, 1)
}

/// [`lowering_decision`] over the first `cities` cities, each lowered by 1,000 (one chunk while they fit it).
fn lowering_decision_of(fk: &TestKey, cities: u32) -> (TermDecisionSeal, Vec<TermDecisionChunk>) {
    let roster = crate::chain_storage::city_counters::Roster::frozen().expect("the frozen roster");
    let es: Vec<TermEntry> = (0..cities)
        .map(|city| TermEntry::Rate { city, amount: u64::try_from(roster.get(city).expect("a roster city").genesis_rate()).unwrap() - 1_000 })
        .collect();
    let (chunks, root) = build_chunks(300, 1, &es).unwrap();
    let mut seal = TermDecisionSeal {
        boundary_epoch: 300,
        revision: 1,
        chunk_count: u32::try_from(chunks.len()).unwrap(),
        merkle_root: root,
        total: u64::try_from(phase1_math::CITY_ACCRUAL_CEILING).unwrap() - 1_000 * u64::from(cities),
        removals: Vec::new(),
        signatures: Vec::new(),
    };
    seal.signatures = vec![(0, fk.sign(&seal.digest(&test_genesis())).to_bytes())];
    (seal, chunks)
}

/// ⭐ **F2 (Heiko): `authenticate_branch`'s `branch_has_term_items` at CHAIN level.** Two branches over the same fork carry the same forged award (a stranger's
/// key on a never-re-keyed genesis city) in their second block; the first block of one is a plain block, of the other a (valid, fee-paid) term SEAL. The
/// plain branch is refused BEFORE any rewind (the early signature rule); the branch with the seal is NOT (a seal or chunk can add a city, so the key an id
/// is read under cannot be known from our store: the check defers for every city), and neither choice writes anything. Pins the flag against a later
/// "optimisation".
#[test]
fn story_16_24_a_branch_with_a_term_seal_defers_the_early_signature_rule_where_a_bare_branch_is_refused() {
    let mut w = world();
    w.to_epoch(2);
    let fork = w.s.tip_height().unwrap().unwrap();
    let (mut bare_twin, mut seal_twin) = (world_replaying(&w), world_replaying(&w));
    let branch_over = |twin: &mut World, first: AgcBlockBody, seed: u64| -> Vec<AgcBlock> {
        let b1 = body_block(&mut twin.s, first, seed).expect("the first block previews");
        twin.s.apply_block(&b1).expect("and applies");
        let (forged, _, _) = chained_award_other(&mut twin.s, 61, &fresh(0x99), 8);
        let b2 = body_block_unchecked(&mut twin.s, body_with(vec![forged], vec![], vec![], vec![]), seed + 1);
        vec![b1, b2]
    };
    let bare = branch_over(&mut bare_twin, AgcBlockBody::default(), 3_000);
    let (seal, chunks) = lowering_decision(&w.fk);
    let sealed = branch_over(&mut seal_twin, body_with(vec![], vec![], vec![], vec![TermItem::Seal(seal), TermItem::Chunk(chunks[0].clone())]), 3_100);
    // The node's own chain goes on from the fork, so each branch is a sibling.
    w.apply(AgcBlockBody::default());
    let before = fingerprint(&w.s);
    let e = w.s.choose_fork(fork, &bare).expect_err("the bare branch carries a forged award");
    assert!(matches!(e, AgcStateError::Item { kind: "award", .. }), "refused early by the signature rule: {e:?}");
    assert_eq!(fingerprint(&w.s), before, "refused before anything is rewound");
    match w.s.choose_fork(fork, &sealed) {
        Err(AgcStateError::Item { kind: "award", reason, .. }) => panic!("a branch carrying a term item was refused early: {reason}"),
        _ => {},
    }
    assert_eq!(fingerprint(&w.s), before, "choosing a fork writes nothing");
}

/// An award for `city` (not CITY) signed by `key`, a copy of `chained_award_for` for a key that is not the city's published one.
fn award_for_city(s: &mut AgcChainState<ModelCheck>, seed: u64, city: u32, key: &TestKey, expiry: u32) -> crate::chain_storage::awards::SignedAward {
    let (mut a, _, _) = chained_award(s, seed, COIN, key, expiry);
    a.terms.city = city;
    a.signature = key.sign(&AwardDigest::digest(&a.terms, &test_genesis())).to_bytes();
    a
}

/// ⭐ **F3 (a) (Heiko): a city ADDED by a term decision is re-keyed through the live chain.** City `CITY_COUNT` is added by a decision with key K1; a re-key
/// to K2 for it is refused `CityNotYetAdmitted` the epoch before its admission; after admission it lands (a re-key naming K1, the decision's own Add key,
/// for another city is refused `RekeyKeyNotDistinct`: the decision is complete); the city freezes; from the switch an award signed by K1 is refused for its
/// signature and one signed by K2 registers under `key_revision` 1. (The key in force overlays the DECISION's key, not a genesis row.)
#[test]
fn story_16_24_an_added_city_is_re_keyed_over_the_decisions_key_and_the_overlay_follows_the_switch() {
    const ADDED: u32 = phase1_math::CITY_COUNT as u32;
    let mut w = world();
    let (k1, k2) = (fresh(0x42), fresh(0x77));
    let roster = crate::chain_storage::city_counters::Roster::frozen().expect("the frozen roster");
    let rate0 = u64::try_from(roster.get(0).expect("city 0").genesis_rate()).unwrap();
    let es = vec![
        TermEntry::Rate { city: 0, amount: rate0 - 1_000 },
        TermEntry::Add { city: ADDED, zone: 2, amount: 1_000, key: k1.verifying_key().to_bytes() },
    ];
    let (chunks, root) = build_chunks(300, 1, &es).unwrap();
    let mut seal = TermDecisionSeal {
        boundary_epoch: 300,
        revision: 1,
        chunk_count: u32::try_from(chunks.len()).unwrap(),
        merkle_root: root,
        total: u64::try_from(phase1_math::CITY_ACCRUAL_CEILING).unwrap(),
        removals: Vec::new(),
        signatures: Vec::new(),
    };
    seal.signatures = vec![(0, w.fk.sign(&seal.digest(&test_genesis())).to_bytes())];
    w.apply(body_with(vec![], vec![], vec![], vec![TermItem::Seal(seal), TermItem::Chunk(chunks[0].clone())]));

    // The epoch before its admission: the city is on no live roster yet.
    w.to_epoch(299);
    let early = w.batch(&[(ADDED, &k2, 1)], 299);
    let e = w.refused(body_with(vec![], vec![], vec![], vec![TermItem::Rekey(early)]));
    assert!(format!("{e:?}").contains("CityNotYetAdmitted") && e.is_the_blocks_fault(), "{e:?}");

    // Admission: 100 AGC of demurrage into the added city so that an award fits under its cap one epoch on.
    w.to_epoch(300);
    let root = root_now(&w.s);
    let seed = w.next_seed();
    let pay = build(&mut w.s, Build::new(vec![owing(1, root, ADDED, (100 * COIN) as u64)], seed));
    w.s.apply_block(&pay).unwrap();
    w.chain.push(pay);
    w.to_epoch(301);
    assert_eq!(w.s.city_keys.key_at(ADDED, 301).unwrap(), Some(k1.verifying_key().to_bytes()), "the decision's key is the key in force (revision 0)");

    // A re-key naming the decision's own Add key, for ANOTHER city, is refused: the decision is complete, and its keys are taken.
    let steal = w.batch(&[(CITY, &k1, 1)], 301);
    let e = w.refused(body_with(vec![], vec![], vec![], vec![TermItem::Rekey(steal)]));
    assert!(format!("{e:?}").contains("RekeyKeyNotDistinct") && e.is_the_blocks_fault(), "{e:?}");
    // The added city's own re-key lands, sealed in epoch 301: it takes effect at 304.
    let batch = w.batch(&[(ADDED, &k2, 1)], 301);
    w.apply(body_with(vec![], vec![], vec![], vec![TermItem::Rekey(batch)]));
    assert_eq!(w.status(ADDED, 301), crate::chain_storage::city_counters::KeyStatus { revision: 0, pending: true });
    assert_eq!(w.s.city_keys.key_at(ADDED, 303).unwrap(), Some(k1.verifying_key().to_bytes()), "K1 until the switch");
    assert_eq!(w.s.city_keys.key_at(ADDED, 304).unwrap(), Some(k2.verifying_key().to_bytes()), "K2 from epoch 301 + 3: the record overlays the decision's key");
    // Frozen from the next block.
    let frozen = award_for_city(&mut w.s, 71, ADDED, &k1, 306);
    let e = w.refused(body_with(vec![frozen], vec![], vec![], vec![]));
    assert!(names(&e, "award", "CityKeyBeingReplaced"), "{e:?}");

    // The switch: K1 no longer authorises the added city, K2 does, and the award records the revision.
    w.to_epoch(304);
    assert_eq!(w.status(ADDED, 304), crate::chain_storage::city_counters::KeyStatus { revision: 1, pending: false });
    let by_old = award_for_city(&mut w.s, 72, ADDED, &k1, 310);
    let e = w.refused(body_with(vec![by_old], vec![], vec![], vec![]));
    assert!(names(&e, "award", "signature"), "{e:?}");
    let by_new = award_for_city(&mut w.s, 73, ADDED, &k2, 310);
    let c = by_new.terms.commitment;
    w.apply(body_with(vec![by_new], vec![], vec![], vec![]));
    assert_eq!(w.award(&c).key_revision, 1, "registered under the revision in force");
}

/// ⭐ **Story 17.13 (DR-12): a voided award hidden behind a newer, earlier-expiring award is pruned at the switch, and a reorg across the touch restores every table byte for
/// byte.** A (the old key's, expiry 8, a quarter released) is open when the re-key takes effect at epoch 5. A new-key award R (revision 1, expiry 6) sorts in FRONT of it in the
/// live index and is neither expired nor voided; the old front-only prune stopped at R and left A holding its remainder until epoch 9. The first block that touches the city
/// prunes A through the revision index: its released stage stands, only the remainder returns, R is untouched. (R is planted: the chain's own touch prunes BEFORE the items it
/// carries, so a new-key award cannot register ahead of an unpruned A except after a block that pruned its fill of `MAX_PRUNE_PER_BLOCK`.)
#[test]
fn story_17_13_voided_award_behind_a_newer_one_is_pruned_at_the_switch() {
    let mut w = world();
    let (old, new) = (old_key(CITY), fresh(0x42));
    w.to_epoch(2);
    let (award_a, k, c_a) = chained_award(&mut w.s, 11, COIN, &old, 8);
    w.apply(body_with(vec![award_a.clone()], vec![], vec![], vec![]));
    w.apply(body_with(vec![], vec![signed_sync(&test_genesis(), c_a, &k[1], [9; 32])], vec![], vec![]));
    let batch = w.batch(&[(CITY, &new, 1)], 2);
    w.apply(body_with(vec![], vec![StageAction::Release { c: c_a, k_i: k[2], bps: 2500 }], vec![], vec![TermItem::Rekey(batch)]));
    w.to_epoch(5);
    assert_eq!(w.status(CITY, 5), crate::chain_storage::city_counters::KeyStatus { revision: 1, pending: false });
    assert!(!w.s.awards().unwrap().is_pruned(&c_a).unwrap(), "no block has touched the city since the switch: A is still a live row");
    // R, the new key's earlier-expiring award, in front of A in the live index.
    let c_r = [0x77u8; 32];
    w.s.awards.plant_live_award_at_revision_for_test(CITY, 6, 0x77, 1).unwrap();
    w.s.commit_unaligned_for_fixture().unwrap();
    assert_eq!(w.s.awards().unwrap().live_and_rev_index_counts().unwrap(), (2, 2), "A and R, each in both indexes");

    let (award_b, _, c_b) = chained_award(&mut w.s, 15, COIN, &new, 11);
    let before = fingerprint(&w.s);
    let h0 = w.s.tip_height().unwrap().unwrap();
    let city_before = w.s.cities().unwrap().state(CITY).unwrap();
    let remainder = award_a.terms.total - w.award(&c_a).award.released;
    assert_eq!(remainder, COIN * 7500 / 10_000, "a quarter was released before the switch");
    let touch = body_block(&mut w.s, body_with(vec![award_b.clone()], vec![], vec![], vec![]), 902).unwrap();
    w.s.apply_block(&touch).unwrap();
    let after = fingerprint(&w.s);
    assert!(w.s.awards().unwrap().is_pruned(&c_a).unwrap(), "A is pruned in the block that touches the city, though R sits in front of it");
    assert!(w.s.awards().unwrap().get(&c_r).unwrap().is_some(), "R, neither expired nor voided, is untouched");
    assert!(w.s.awards().unwrap().get(&c_b).unwrap().is_some(), "and B registered");
    let city_after = w.s.cities().unwrap().state(CITY).unwrap();
    assert_eq!(city_after.disencumbered_total - city_before.disencumbered_total, remainder, "only the unreleased remainder returned (D2): the released stage stays paid");
    assert_eq!(city_after.outflow - city_before.outflow, crate::blocks::agc_block::item_fee(&award_b), "a void pays nobody: the only outflow is B's fee");
    assert_eq!(w.s.awards().unwrap().live_and_rev_index_counts().unwrap(), (2, 2), "R and B; A left both indexes");

    // A reorg across the touch: the table is byte for byte what it was, whether the branch is rewound or replaced by a sibling, and replaying gives the same bytes.
    w.s.rewind_to(h0).unwrap();
    assert_eq!(fingerprint(&w.s), before, "byte for byte: A is a live row again, in both indexes");
    let sibling = body_block(&mut w.s, AgcBlockBody::default(), 903).unwrap();
    w.s.apply_block(&sibling).unwrap();
    w.s.rewind_to(h0).unwrap();
    assert_eq!(fingerprint(&w.s), before);
    w.s.apply_block(&touch).unwrap();
    assert_eq!(fingerprint(&w.s), after, "the winning branch alone gives the same bytes");
}

/// **Story 17.13: the revision index mirrors the live index at every write** (register, settle by cancel, prune by expiry): the two counts are equal after every block,
/// and a settled or pruned award is in neither.
#[test]
fn story_17_13_the_revision_index_mirrors_the_live_index_at_every_write() {
    let mut w = world();
    let old = old_key(CITY);
    w.to_epoch(2);
    let counts = |w: &World| w.s.awards().unwrap().live_and_rev_index_counts().unwrap();
    assert_eq!(counts(&w), (0, 0));
    let (x, _, _) = chained_award(&mut w.s, 31, COIN, &old, 3);
    w.apply(body_with(vec![x.clone()], vec![], vec![], vec![]));
    assert_eq!(counts(&w), (1, 1), "a registration writes both");
    let (y, _, _) = chained_award(&mut w.s, 32, COIN, &old, 8);
    w.apply(body_with(vec![y.clone()], vec![], vec![], vec![]));
    assert_eq!(counts(&w), (2, 2));
    w.apply(body_with(vec![], vec![], vec![cancel_of(&y, &old)], vec![]));
    assert_eq!(counts(&w), (1, 1), "a cancellation moves the award to the settled index and out of both live ones");
    // X expires (expiry 3) and the next block that touches the city prunes it.
    w.to_epoch(5);
    let (z, _, _) = chained_award(&mut w.s, 33, COIN, &old, 9);
    w.apply(body_with(vec![z], vec![], vec![], vec![]));
    assert!(w.s.awards().unwrap().get(&x.terms.commitment).unwrap().is_none(), "X is gone (pruned, and its tombstone dropped in the same block, D-134)");
    assert_eq!(counts(&w), (1, 1), "the pruned award left both; Z is in both");
}

// ---- Story 17.16 (D-829 A3, DW-1043): the re-key reserve, a TEMPLATE rule -------------------------------------------------------------------------

/// ⭐ **A queued re-key batch takes its Mechanism 3 bytes before awards and stage items (DW-1043).** A holder of stolen city keys fills the lane with the
/// most awards the floor budget carries (four since Story 23.3, D-846: an award is 8 KB; `MAX_AWARDS_PER_BLOCK` is 32, and `MAX_AWARDS_PER_CITY_PER_BLOCK` a city) and one
/// FULL re-key batch (8,738 B) waits, which does not fit beside them inside the budget. R1: the template carries the batch, and awards only get what is left; its block applies. R3: this is a template rule and no validity
/// rule, so a miner who leaves the batch out and takes every award makes a valid block. R2: a lane holding the batch alone still carries it.
#[test]
fn template_takes_a_rekey_batch_first() {
    use crate::agc_service::{build_template, AgcMempool, LaneItem};
    let mut w = world();
    w.to_epoch(2);
    // The stolen keys are those of the first cities the batch re-keys.
    let keyed: Vec<TestKey> = (0..phase1_math::REKEY_BATCH_MAX_ENTRIES as u32)
        .map(|i| TestKey::from_bytes(&Sha256::digest(format!("17.16 reserve {i}").as_bytes()).into()))
        .collect();
    let entries: Vec<(u32, &TestKey, u32)> = keyed.iter().enumerate().map(|(i, k)| (100 + i as u32, k, 1)).collect();
    let batch = TermItem::Rekey(w.batch(&entries, 2));
    let most_awards = 4usize;
    let cities = most_awards / phase1_math::MAX_AWARDS_PER_CITY_PER_BLOCK;
    let awards: Vec<_> = (0..most_awards as u32)
        .map(|i| {
            let city = 100 + i % cities as u32;
            award_for_city(&mut w.s, 1_716 + u64::from(i), city, &old_key(city), 8)
        })
        .collect();
    let award_bytes: usize = awards.iter().map(|a| crate::blocks::agc_block::WireItem::wire_len(a)).sum();
    let budget = usize::try_from(phase1_math::m3_block_budget(w.s.widths().unwrap().effective_median().unwrap())).unwrap();
    assert!(
        award_bytes <= budget && award_bytes + batch.wire_len() > budget,
        "the premise: the awards fit alone ({award_bytes} B) and the batch ({} B) does not fit beside them in {budget} B",
        batch.wire_len()
    );

    let mut lane = AgcMempool::new(ModelCheck::default());
    for a in &awards {
        lane.submit_item(LaneItem::Award(a.clone()), &mut w.s).expect("a thief's award is a valid item until the seal");
    }
    lane.submit_term(batch.clone(), &mut w.s).expect("the re-key batch");
    let cb = CoinbaseOutput::new(small(1_716), tag(1_716)).expect("canonical pk");
    let t = build_template(&lane, &mut w.s, &cb, 1_000).unwrap();
    assert!(t.degraded_after.is_none());
    assert_eq!(t.items.term_items, vec![batch.clone()], "R1: the template carries the re-key batch");
    assert!(t.items.mechanism3_bytes() + t.items.term_bytes() <= budget, "inside the same Mechanism 3 budget");
    assert!(
        !t.items.awards.is_empty() && t.items.awards.len() < awards.len(),
        "awards take what the batch left ({} of {})",
        t.items.awards.len(),
        awards.len()
    );

    // R3: a miner whose template omits the batch (here: every award instead) makes a VALID block.
    let mut omitting = world_replaying(&w);
    let without = body_block(&mut omitting.s, body_with(awards.clone(), vec![], vec![], vec![]), 1_800).expect("a block without the batch previews");
    omitting.s.apply_block(&without).expect("R3: and applies: the reserve is no validity rule");

    // R1 continued: the template's own block applies, and the batch is sealed.
    let mut header = header_for(&w.s, t.preview.note_root, t.preview.body_root);
    mine(&mut header, false);
    let body = AgcBlockBody { coinbase: Some(t.coinbase), awards: t.items.awards.clone(), term_items: t.items.term_items.clone(), ..Default::default() };
    // R2 is judged on the same tip BEFORE the seal: the batch alone, with an empty city lane.
    let mut alone = AgcMempool::new(ModelCheck::default());
    alone.submit_term(batch.clone(), &mut w.s).expect("the re-key batch alone");
    let t_alone = build_template(&alone, &mut w.s, &cb, 1_000).unwrap();
    assert_eq!(t_alone.items.term_items, vec![batch], "R2: a lane holding only the batch carries it");
    assert!(t_alone.items.awards.is_empty());
    w.s.apply_block(&AgcBlock { header, body }).expect("the template's block applies");
    assert!(w.status(100, 2).pending && w.status(100 + phase1_math::REKEY_BATCH_MAX_ENTRIES as u32 - 1, 2).pending, "the re-key is sealed");
}

/// Pending awards on chain (one block of them, `MAX_AWARDS_PER_CITY_PER_BLOCK` a city), and the cancellations of the first `count` of them (7,988 B each since Story 23.3,
/// D-846; 132 B before): four of them are 31,952 B and fill the 32,768 B floor budget to within 816 B. An award is 8 KB, so a block takes at most four.
fn pending_cancellations(w: &mut World, count: usize) -> Vec<SignedCancel> {
    let a_city_a_block = phase1_math::MAX_AWARDS_PER_CITY_PER_BLOCK as u32;
    assert!(count <= 4, "the floor budget holds four awards");
    let awards: Vec<_> = (0..count as u32)
        .map(|i| {
            let city = i / a_city_a_block;
            award_for_city(&mut w.s, 5_000 + u64::from(i), city, &old_key(city), 8)
        })
        .collect();
    let cancels = awards.iter().map(|a| cancel_of(a, &old_key(a.terms.city))).collect();
    w.apply(body_with(awards, vec![], vec![], vec![]));
    cancels
}

fn full_rekey_batch(w: &World) -> TermItem {
    let keyed: Vec<TestKey> = (0..phase1_math::REKEY_BATCH_MAX_ENTRIES as u32)
        .map(|i| TestKey::from_bytes(&Sha256::digest(format!("17.16 reserve {i}").as_bytes()).into()))
        .collect();
    let entries: Vec<(u32, &TestKey, u32)> = keyed.iter().enumerate().map(|(i, k)| (100 + i as u32, k, 1)).collect();
    TermItem::Rekey(w.batch(&entries, 2))
}

/// The block a template describes applies.
fn apply_template(w: &mut World, t: &crate::agc_service::AgcTemplate) {
    let mut header = header_for(&w.s, t.preview.note_root, t.preview.body_root);
    mine(&mut header, false);
    let body = AgcBlockBody {
        coinbase: Some(t.coinbase),
        payments: t.payments.clone(),
        two_input_payments: t.two_input_payments.clone(),
        awards: t.items.awards.clone(),
        stage_actions: t.items.stage_actions.clone(),
        cancels: t.items.cancels.clone(),
        foundation_payments: t.items.foundation_payments.clone(),
        term_items: t.items.term_items.clone(),
        ..Default::default()
    };
    w.s.apply_block(&AgcBlock { header, body }).expect("the template's block applies");
}

/// ⭐ **Story 17.16, the reserve's conditions, on templates.** With the Mechanism 3 share full of cancellations: (1) a term upload with NO re-key queued
/// waits behind them (Story 10.2's order); (2) a re-key batch queued BEHIND the upload, outside the next block's run, puts the upload first; (3) a
/// Foundation payment gets only what the reserve leaves; (4) ordinary payments filling the block leave the batch its room; (5) a payment that would
/// leave no balance for the re-key's fee is left out, not the batch; (6) a batch the state refuses gives its space back.
#[test]
fn story_17_16_the_re_key_reserve_on_templates() {
    use crate::agc_service::{build_template, AgcMempool, AgcTemplate, LaneItem};
    let mut w = world();
    w.to_epoch(2);
    let cancels = pending_cancellations(&mut w, 4);
    let root = root_now(&w.s);
    let cb = CoinbaseOutput::new(small(1_717), tag(1_717)).expect("canonical pk");
    let batch = full_rekey_batch(&w);
    // 700 cities: three chunks (a chunk holds about 290 rate entries), so a block's run is the seal and two chunks and the third chunk ends it: a batch queued behind them
    // waits for that third chunk (Story 23.3: the seal and a chunk and the full batch fit the 32,768 B floor budget together, so the run is cut by the chunks' count).
    let (seal, chunks) = lowering_decision_of(&w.fk, 700);
    assert_eq!(chunks.len(), 3);
    let upload: Vec<TermItem> = std::iter::once(TermItem::Seal(seal.clone())).chain(chunks.iter().cloned().map(TermItem::Chunk)).collect();
    let run = upload[..3].to_vec();
    let lane = |w: &mut World, term: &[TermItem]| {
        let mut m = AgcMempool::new(ModelCheck::default());
        for c in &cancels {
            m.submit_item(LaneItem::Cancel(c.clone()), &mut w.s).expect("a cancellation");
        }
        for t in term {
            m.submit_term(t.clone(), &mut w.s).expect("a term item");
        }
        m
    };
    let template = |w: &mut World, m: &AgcMempool<ModelCheck>| -> AgcTemplate {
        let t = build_template(m, &mut w.s, &cb, 1_000).unwrap();
        assert!(t.degraded_after.is_none());
        t
    };

    // (1) No re-key queued: the cancellations all go, and the upload (the very last list) gets only what they leave. Four leave 816 B, less than a seal (7,981 B
    // since Story 23.4, with its hybrid signature): nothing of the upload goes. Three leave 8,804 B: the seal goes, and its chunks wait.
    let m = lane(&mut w, &upload);
    let t = template(&mut w, &m);
    assert_eq!(t.items.cancels.len(), 4, "(1) an upload alone pushes nothing out");
    assert!(t.items.term_items.is_empty(), "(1) and what is left holds no seal");
    let mut three = AgcMempool::new(ModelCheck::default());
    for c in &cancels[..3] {
        three.submit_item(LaneItem::Cancel(c.clone()), &mut w.s).expect("a cancellation");
    }
    for t in &upload {
        three.submit_term(t.clone(), &mut w.s).expect("a term item");
    }
    let t = template(&mut w, &three);
    assert_eq!(t.items.cancels.len(), 3, "(1) an upload alone pushes nothing out");
    assert_eq!(TermItem::Seal(seal.clone()).wire_len(), 7_981);
    assert_eq!(t.items.term_items, vec![TermItem::Seal(seal)], "(1) and takes what is left: the seal, and its chunks wait");

    // (2) A batch behind the upload, which does not fit the next block's run with it: the reserve is on, the upload goes first.
    let behind: Vec<TermItem> = upload.iter().cloned().chain([batch.clone()]).collect();
    let m = lane(&mut w, &behind);
    assert!(!m.lane().select_term(usize::MAX).contains(&batch), "the premise: the batch is not in the next block's run");
    let t = template(&mut w, &m);
    assert_eq!(t.items.term_items, run, "(2) the run ahead of the batch is chosen first");
    assert!(!t.items.cancels.is_empty() && t.items.cancels.len() < 4, "(2) cancellations take what is left");

    // (3) A Foundation payment gets only what the reserve and the city items leave of the share.
    let mut m = lane(&mut w, std::slice::from_ref(&batch));
    let mut small_payment = super::foundation_payment::pay(0, COIN as u64, b"p", &[(0, &w.fk)]);
    small_payment.fee = 100 * COIN as u64;
    small_payment.signatures = vec![(0, w.fk.sign(&small_payment.digest(&test_genesis())).to_bytes())];
    m.submit_foundation(small_payment.clone(), &mut w.s).expect("a Foundation payment");
    let t = template(&mut w, &m);
    assert_eq!(t.items.term_items, vec![batch.clone()], "(3) the batch");
    assert!(!t.items.cancels.is_empty(), "(3) and the city items that fit beside it");
    assert!(t.items.foundation_payments.is_empty(), "(3) no room is left in the share for the payment");

    // (4) Ordinary payments filling the block.
    let mut m = AgcMempool::new(ModelCheck::default());
    for n in 0..120u64 {
        m.submit(payment(n, root), &w.s).expect("an ordinary payment");
    }
    m.submit_term(batch.clone(), &mut w.s).expect("the batch");
    let t = template(&mut w, &m);
    assert_eq!(t.items.term_items, vec![batch.clone()], "(4) the batch keeps its room");
    assert!(!t.payments.is_empty() && t.payments.len() < 120, "(4) the block is full ({})", t.payments.len());

    // (5) A payment that spends the balance the re-key's fee comes from: alone in the lane with the batch, so the share has room for neither reason.
    let b0 = super::foundation_payment::balance(&w.s);
    let small_batch = TermItem::Rekey(w.batch(&[(CITY + 200, &fresh(0x55), 1)], 2));
    let probe = super::foundation_payment::pay(0, COIN as u64, b"all", &[(0, &w.fk)]);
    let all = u64::try_from(b0 - u128::from(probe.fee)).unwrap();
    let mut drain = super::foundation_payment::pay(0, all, b"all", &[(0, &w.fk)]);
    drain.fee = probe.fee;
    let mut m = AgcMempool::new(ModelCheck::default());
    m.submit_foundation(drain, &mut w.s).expect("a payment of the whole balance");
    m.submit_term(small_batch.clone(), &mut w.s).expect("a one-entry batch");
    let t = template(&mut w, &m);
    assert_eq!(t.items.term_items, vec![small_batch], "(5) the batch stays");
    assert!(t.items.foundation_payments.is_empty(), "(5) the payment that would starve its fee does not");

    // (6) A batch the state now refuses (it was mined already, and the lane has not been revalidated): its space goes back to the cancellations.
    let m = lane(&mut w, std::slice::from_ref(&batch));
    w.apply(body_with(vec![], vec![], vec![], vec![batch.clone()]));
    let t = template(&mut w, &m);
    assert!(t.items.term_items.is_empty(), "(6) the refused batch is not carried");
    assert_eq!(t.items.cancels.len(), 4, "(6) and holds no space");
    apply_template(&mut w, &t);
}

/// ⭐ **Story 23.7 (D-849 item 4, DW-1653): while payments wait, one city item goes first, then the payments, then more city items if room and the width
/// penalty allow.** At the floor median the Mechanism 3 budget (32,768 B) is above the median (27,230 B), so four waiting cancellations (31,952 B) used to
/// take their bytes before any payment. (1) With no payment waiting they are chosen as before; (2) with payments to spare exactly one goes, the oldest, and
/// the payments take the room; (3) with few payments the others follow them; (4) in between, the width penalty decides how many; (5) the re-key reserve stays.
/// (4b) holds a Foundation payment to the weight of every city item taken. (5)'s block is applied: this is a template rule and no validity rule.
#[test]
fn story_23_7_one_city_item_then_payments_then_the_rest() {
    use crate::agc_service::{build_template, AgcMempool, AgcTemplate, LaneItem};
    let mut w = world();
    w.to_epoch(2);
    let cancels = pending_cancellations(&mut w, 4);
    let cb = CoinbaseOutput::new(small(2_370), tag(2_370)).expect("canonical pk");
    let median = w.s.widths().unwrap().effective_median().unwrap();
    let cap = w.s.widths().unwrap().max_block_bytes().unwrap();
    assert_eq!(median, phase1_math::MEDIAN_FLOOR_BYTES, "the premise: the floor median");
    let cancel_bytes: u128 = cancels.iter().map(|c| crate::blocks::agc_block::WireItem::wire_len(c) as u128).sum();
    assert!(
        cancel_bytes > median && cancel_bytes <= phase1_math::m3_block_budget(median),
        "the premise: the waiting items ({cancel_bytes} B) are more than the median and still inside the item budget"
    );

    let lane = |w: &mut World, payments: u64| {
        let root = root_now(&w.s);
        let mut m = AgcMempool::new(ModelCheck::default());
        for c in &cancels {
            m.submit_item(LaneItem::Cancel(c.clone()), &mut w.s).expect("a cancellation");
        }
        for n in 0..payments {
            m.submit(payment(n, root), &w.s).expect("an ordinary payment");
        }
        m
    };
    let template = |w: &mut World, m: &AgcMempool<ModelCheck>| -> AgcTemplate {
        let t = build_template(m, &mut w.s, &cb, 1_000).unwrap();
        assert!(t.degraded_after.is_none());
        t
    };

    // (1) No payment waits: every item, as before.
    let m = lane(&mut w, 0);
    assert_eq!(template(&mut w, &m).items.cancels, cancels, "(1) with no payment waiting nothing changes");

    // (2) Payments to spare: one city item, the oldest, and the payments take the room the others held.
    let m = lane(&mut w, 120);
    let items_first = m.pool().select_for_block(cap, median, cancel_bytes).len();
    let t = template(&mut w, &m);
    assert_eq!(t.items.cancels, cancels[..1].to_vec(), "(2) exactly one city item, the first in arrival order");
    assert!(
        t.payments.len() > 2 * items_first,
        "(2) the payments take the room: {} now, about {items_first} had every item gone first",
        t.payments.len()
    );

    // (3) Few payments: all of them, and every other item behind them.
    let m = lane(&mut w, 3);
    let t = template(&mut w, &m);
    assert_eq!((t.payments.len(), t.items.cancels.clone()), (3, cancels.clone()), "(3) the room is there, so every item goes");

    // (4) In between: the further items stop where their fee no longer covers the width penalty they add.
    let m = lane(&mut w, 25);
    let t = template(&mut w, &m);
    assert_eq!(t.payments.len(), 25, "(4) every payment");
    assert_eq!(t.items.cancels, cancels[..3].to_vec(), "(4) one before the payments and two behind them; a fourth would cost the miner");

    // (4b) The Foundation's payment, chosen last, is weighed against EVERY city item taken, the two behind the payments included. It fits the share and,
    // at the same price a byte, costs the miner where the fourth cancellation did; weighed against the first item alone it would be taken.
    let mut m = lane(&mut w, 25);
    let foundation = super::foundation_payment::pay(0, COIN as u64, b"p", &[(0, &w.fk)]);
    let three_cancels: u128 = t.items.cancels.iter().map(|c| crate::blocks::agc_block::WireItem::wire_len(c) as u128).sum();
    assert!(
        foundation.wire_size() as u128 <= phase1_math::m3_block_budget(median) - three_cancels,
        "(4b) the premise: the share has room for the payment, so only the width penalty can leave it out"
    );
    m.submit_foundation(foundation, &mut w.s).expect("a Foundation payment");
    let t = template(&mut w, &m);
    assert_eq!((t.payments.len(), t.items.cancels.clone()), (25, cancels[..3].to_vec()), "(4b) the payments and city items are those of (4)");
    assert!(t.items.foundation_payments.is_empty(), "(4b) the payment would cost the miner beside all three city items");

    // (4c) The same for the term items, chosen after the Foundation's: a seal that fits the share is weighed against EVERY city item taken.
    let seal = TermItem::Seal(lowering_decision(&w.fk).0);
    assert!(
        seal.wire_len() as u128 <= phase1_math::m3_block_budget(median) - three_cancels,
        "(4c) the premise: the share has room for the seal, so only the width penalty can leave it out"
    );
    // The control: alone, the seal is taken, so what leaves it out below is not a refusal of the seal.
    let mut m = AgcMempool::new(ModelCheck::default());
    m.submit_term(seal.clone(), &mut w.s).expect("a seal");
    assert_eq!(template(&mut w, &m).items.term_items, vec![seal.clone()], "(4c) the control: the seal alone");
    let mut m = lane(&mut w, 25);
    m.submit_term(seal, &mut w.s).expect("a seal");
    let t = template(&mut w, &m);
    assert_eq!((t.payments.len(), t.items.cancels.clone()), (25, cancels[..3].to_vec()), "(4c) the payments and city items are those of (4)");
    assert!(t.items.term_items.is_empty(), "(4c) the seal would cost the miner beside all three city items");

    // (5) The re-key reserve stays: a waiting batch is chosen before the one city item and the payments.
    let batch = full_rekey_batch(&w);
    let mut m = lane(&mut w, 120);
    m.submit_term(batch.clone(), &mut w.s).expect("the batch");
    let t = template(&mut w, &m);
    assert_eq!(t.items.term_items, vec![batch], "(5) the batch keeps its room");
    assert_eq!(t.items.cancels, cancels[..1].to_vec(), "(5) and still one city item before the payments");
    assert!(!t.payments.is_empty(), "(5) with payments");
    apply_template(&mut w, &t);
}
