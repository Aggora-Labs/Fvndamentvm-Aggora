// Copyright 2026. The AggoraCoin Project
//
// Story 10.6 (D-208, D-211; I22): **the term decision can be READ, long before it bites.** `agc_selector::read_term` is what `GetAgcTerm` serves;
// these tests drive it through the live chain state at, before and after a boundary: the seal and its chunk progress, the cities named for
// removal with their public reasons, the removed list, one city's rate in the tip's term, and a read that changes no byte of the state.
//   cd node && cargo test --release -p tari_core --lib story_10_6 -- --test-threads=1
use crate::chain_storage::authority_sig::test_keys::TestKey;

use super::{super::foundation_payment::{install, keys}, *};
use crate::chain_storage::{
    agc_selector::read_term,
    chain_model_driver::DrivenRateSource,
    foundation::term::{build_chunks, TermDecisionChunk, TermDecisionSeal, TermEntry, TermItem, TermRemoval},
};

const BOUNDARY: u32 = 300;
const LOWERED: u32 = 0;
const REMOVED: u32 = 5;
const CUT: u64 = 1_000;

fn genesis_rate(city: u32) -> u64 {
    let roster = crate::chain_storage::city_counters::Roster::frozen().expect("the frozen roster");
    u64::try_from(roster.get(city).expect("a roster city").genesis_rate()).unwrap()
}

/// A signed decision for the next boundary: city `LOWERED` re-rated `CUT` lower, city `REMOVED` named for removal with a public reason.
fn decision(k: &TestKey) -> (TermDecisionSeal, Vec<TermDecisionChunk>) {
    let es = vec![TermEntry::Rate { city: LOWERED, amount: genesis_rate(LOWERED) - CUT }];
    let (chunks, root) = build_chunks(BOUNDARY, 1, &es).unwrap();
    let mut seal = TermDecisionSeal {
        boundary_epoch: BOUNDARY,
        revision: 1,
        chunk_count: u32::try_from(chunks.len()).unwrap(),
        merkle_root: root,
        total: u64::try_from(phase1_math::CITY_ACCRUAL_CEILING).unwrap() - CUT,
        removals: vec![TermRemoval { city: REMOVED, reason_code: 3, reason_text: b"dormant for the whole term".to_vec() }],
        signatures: Vec::new(),
    };
    let digest = seal.digest(&crate::chain_storage::chain_binding::test_genesis());
    seal.signatures = vec![(0, k.sign(&digest).to_bytes())];
    (seal, chunks)
}

fn term_block<V: PaymentCheck>(s: &mut AgcChainState<V>, term: Vec<TermItem>, seed: u64) -> AgcBlock {
    let cb = CoinbaseOutput::new(small(seed), tag(seed)).expect("canonical pk");
    let body = AgcBlockBody { coinbase: Some(cb), term_items: term, ..Default::default() };
    let preview = s.preview_body(&body, 1_000).expect("preview");
    let mut header = header_for(s, preview.note_root, preview.body_root);
    mine(&mut header, false);
    AgcBlock { header, body }
}

fn plain<V: PaymentCheck>(s: &mut AgcChainState<V>, seed: u64) {
    let b = build(s, Build::new(Vec::new(), seed));
    s.apply_block(&b).unwrap();
}

/// Plain blocks until the NEXT block's epoch is `epoch`.
fn run_to<V: PaymentCheck>(s: &mut AgcChainState<V>, epoch: u32, mut seed: u64) -> u64 {
    let bpe = s.blocks_per_epoch();
    while phase1_math::epoch_at_height_in(s.tip_height().unwrap().unwrap() + 1, bpe) < epoch {
        plain(s, seed);
        seed += 1;
    }
    seed
}

/// ⭐ **Before, during and after a boundary.** Before any seal the read says so (and the notice is the epochs to the boundary); a seal alone is
/// "sealed, 0 of 1 chunks, not complete"; its chunk completes it; the city it names is named, with the public reason as written, and the lowered
/// city still reads its genesis rate (the decision has not begun); from the boundary the lowered city reads the decided rate, the named city is
/// removed and listed, and the next boundary has no seal. The read changes no byte of the state.
#[test]
fn story_10_6_the_term_read_before_during_and_after_a_boundary() {
    let k = keys(1);
    let _g = install(&k, 1);
    let mut s = started(ModelCheck::default());
    let mut seed = run_to(&mut s, 281, 1_000);
    let before = fingerprint(&s);

    // BEFORE any seal.
    let t = read_term(&s, Some(LOWERED)).unwrap();
    assert_eq!(fingerprint(&s), before, "a read changes nothing (I22)");
    assert_eq!((t.term, t.next_boundary), (0, u64::from(BOUNDARY)));
    assert_eq!(t.epochs_to_boundary, u64::from(BOUNDARY - t.tip_epoch));
    assert!(t.seal.is_none() && t.named_for_removal.is_empty() && t.removed.is_empty());
    let c = t.city.unwrap();
    assert_eq!((c.annual_rate, c.source, c.removed_epoch, c.named_for_removal), (u128::from(genesis_rate(LOWERED)), DrivenRateSource::Genesis, None, false));
    assert!(read_term(&s, None).unwrap().city.is_none(), "no city asked, none answered");

    // The seal alone: sealed, nothing final, the chunk has not landed.
    let (seal, chunks) = decision(&k[0]);
    let a = term_block(&mut s, vec![TermItem::Seal(seal.clone())], seed);
    s.apply_block(&a).unwrap();
    seed += 1;
    let t = read_term(&s, Some(REMOVED)).unwrap();
    let sealed = t.seal.clone().expect("a seal is recorded");
    assert_eq!((sealed.revision, sealed.chunk_count, sealed.chunks_received, sealed.complete), (1, 1, 0, false));
    assert_eq!((sealed.total, sealed.merkle_root, sealed.seal_height), (seal.total, seal.merkle_root, a.header.height));
    assert_eq!(t.named_for_removal.len(), 1, "the freeze and the notice begin at the seal, before its chunks");
    assert_eq!((t.named_for_removal[0].city, t.named_for_removal[0].reason_code), (REMOVED, 3));
    assert_eq!(t.named_for_removal[0].reason_text, b"dormant for the whole term".to_vec(), "the public reason, as written");
    let c = t.city.unwrap();
    assert!(c.named_for_removal && c.removed_epoch.is_none());
    assert_eq!(c.annual_rate, u128::from(genesis_rate(REMOVED)), "named is not removed: it still accrues");
    assert!(t.removed.is_empty());

    // The chunk lands: complete. The rate of the lowered city is still the genesis one: the decision binds the NEXT term.
    let b = term_block(&mut s, vec![TermItem::Chunk(chunks[0].clone())], seed);
    s.apply_block(&b).unwrap();
    seed += 1;
    let t = read_term(&s, Some(LOWERED)).unwrap();
    assert!(t.seal.as_ref().unwrap().complete && t.seal.as_ref().unwrap().chunks_received == 1);
    assert_eq!(t.city.unwrap().annual_rate, u128::from(genesis_rate(LOWERED)));

    // The last block of epoch 299 writes the flag: the city reads as removed from 300 while the tip is still in term 0.
    let bpe = s.blocks_per_epoch();
    let last = u64::from(BOUNDARY) * bpe - 1;
    while s.tip_height().unwrap().unwrap() + 1 < last {
        plain(&mut s, seed);
        seed += 1;
    }
    plain(&mut s, seed);
    seed += 1;
    let t = read_term(&s, Some(REMOVED)).unwrap();
    assert_eq!((t.term, t.tip_epoch), (0, BOUNDARY - 1));
    assert_eq!(t.epochs_to_boundary, 1);
    assert_eq!(t.city.unwrap().removed_epoch, Some(BOUNDARY), "flagged: a spend naming it is refused from epoch 300");
    assert_eq!(t.removed, vec![(REMOVED, BOUNDARY)]);

    // AFTER the boundary: term 1.
    seed = run_to(&mut s, BOUNDARY + 1, seed);
    let _ = seed;
    let t = read_term(&s, Some(LOWERED)).unwrap();
    assert_eq!((t.term, t.next_boundary), (1, u64::from(2 * BOUNDARY)));
    assert!(t.seal.is_none() && t.named_for_removal.is_empty(), "the next boundary has no seal");
    let c = t.city.unwrap();
    assert_eq!((c.annual_rate, c.source), (u128::from(genesis_rate(LOWERED) - CUT), DrivenRateSource::Decision));
    let gone = read_term(&s, Some(REMOVED)).unwrap();
    let c = gone.city.unwrap();
    assert_eq!((c.annual_rate, c.removed_epoch, c.named_for_removal), (0, Some(BOUNDARY), false));
    assert_eq!(gone.removed, vec![(REMOVED, BOUNDARY)]);
    let other = read_term(&s, Some(7)).unwrap().city.unwrap();
    assert_eq!((other.annual_rate, other.source), (u128::from(genesis_rate(7)), DrivenRateSource::Genesis), "a city the decision does not name");
}

/// A city that is on no roster is the caller's question, not an empty answer.
#[test]
fn story_10_6_a_city_off_the_roster_is_refused_by_name() {
    let k = keys(1);
    let _g = install(&k, 1);
    let s = started(ModelCheck::default());
    let e = read_term(&s, Some(4_000_000)).unwrap_err();
    assert!(matches!(e, AgcStateError::Cities(crate::chain_storage::city_counters::CityError::CityNotInRoster { .. })), "{e:?}");
    assert!(read_term(&s, Some(0)).is_ok());
}

/// A replacement seal that names nobody lifts the notice at once (I23): the read shows the LATEST seal, not the first.
#[test]
fn story_10_6_a_replacement_seal_replaces_what_the_read_shows() {
    let k = keys(1);
    let _g = install(&k, 1);
    let mut s = started(ModelCheck::default());
    let seed = run_to(&mut s, 281, 1_000);
    let (seal, _) = decision(&k[0]);
    let a = term_block(&mut s, vec![TermItem::Seal(seal)], seed);
    s.apply_block(&a).unwrap();
    assert_eq!(read_term(&s, Some(REMOVED)).unwrap().named_for_removal.len(), 1);
    let mut second = TermDecisionSeal {
        boundary_epoch: BOUNDARY,
        revision: 2,
        chunk_count: 0,
        merkle_root: crate::chain_storage::foundation::term::empty_root(),
        total: u64::try_from(phase1_math::CITY_ACCRUAL_CEILING).unwrap(),
        removals: Vec::new(),
        signatures: Vec::new(),
    };
    let digest = second.digest(&crate::chain_storage::chain_binding::test_genesis());
    second.signatures = vec![(0, k[0].sign(&digest).to_bytes())];
    let b = term_block(&mut s, vec![TermItem::Seal(second)], seed + 1);
    s.apply_block(&b).unwrap();
    let t = read_term(&s, Some(REMOVED)).unwrap();
    assert!(t.named_for_removal.is_empty() && !t.city.unwrap().named_for_removal);
    let sealed = t.seal.unwrap();
    assert_eq!((sealed.revision, sealed.chunk_count, sealed.complete), (2, 0, true));
}

/// ⭐ **An added city in a term no decision rates accrues ZERO** (D-215 item 2) and the read says so: rate 0, source `AddedUndecided`. A decision that adds
/// city 28,414 for term 1 is carried in term 0; term 0 has no entry for it, so the read at the tip reads `AddedUndecided` (the city is on the live roster
/// from the decision's block, admitted at the boundary), and the genesis city beside it reads `Genesis`.
#[test]
fn story_10_6_an_added_city_in_an_undecided_term_reads_zero_and_added_undecided() {
    let k = keys(1);
    let _g = install(&k, 1);
    let mut s = started(ModelCheck::default());
    let added = phase1_math::CITY_COUNT as u32;
    let key = TestKey::from_bytes(&[0x42; 32]).verifying_key().to_bytes();
    let es = vec![
        TermEntry::Rate { city: LOWERED, amount: genesis_rate(LOWERED) - 1_000 },
        TermEntry::Add { city: added, zone: 2, amount: 1_000, key },
    ];
    let (chunks, root) = build_chunks(BOUNDARY, 1, &es).unwrap();
    let mut seal = TermDecisionSeal {
        boundary_epoch: BOUNDARY,
        revision: 1,
        chunk_count: u32::try_from(chunks.len()).unwrap(),
        merkle_root: root,
        total: u64::try_from(phase1_math::CITY_ACCRUAL_CEILING).unwrap(),
        removals: Vec::new(),
        signatures: Vec::new(),
    };
    let digest = seal.digest(&crate::chain_storage::chain_binding::test_genesis());
    seal.signatures = vec![(0, k[0].sign(&digest).to_bytes())];
    let b = term_block(&mut s, vec![TermItem::Seal(seal), TermItem::Chunk(chunks[0].clone())], 90);
    s.apply_block(&b).unwrap();
    let c = read_term(&s, Some(added)).unwrap().city.unwrap();
    assert_eq!((c.annual_rate, c.source, c.removed_epoch, c.named_for_removal), (0, DrivenRateSource::AddedUndecided, None, false));
    let g = read_term(&s, Some(LOWERED)).unwrap().city.unwrap();
    assert_eq!((g.annual_rate, g.source), (u128::from(genesis_rate(LOWERED)), DrivenRateSource::Genesis), "term 0 is the genesis schedule for a roster city");
}
