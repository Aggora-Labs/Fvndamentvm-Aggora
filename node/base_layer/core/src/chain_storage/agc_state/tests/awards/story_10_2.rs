// Copyright 2026. The AggoraCoin Project
//
// Story 10.2 (D-208, D-211, D-214, D-215, the founder): **the Foundation's term decision is carried in a block: a seal, then chunks.** The fifth body
// list, the order it joins (the LAST effect of a block), the Foundation's balance paying the fee, the pool's kinds 6 and 7, the template's prefix
// and a reorg across a seal and its chunks.
//   cd node && cargo test --release -p tari_core --lib story_10_2 -- --test-threads=1
use crate::chain_storage::authority_sig::test_keys::TestKey;

use super::{super::foundation_payment::{balance, install, keys}, *};
use crate::{
    agc_service::{build_template, AgcMempool, AgcMempoolError, ItemLane},
    chain_storage::foundation::{
        term::{
            build_chunks, empty_root, TermDecisionChunk, TermDecisionSeal, TermEntry, TermError, TermItem,
        },
        FoundationStoreError,
    },
};

const BOUNDARY: u32 = 300;

fn lane_pool() -> AgcMempool<ModelCheck> {
    AgcMempool::new(ModelCheck::default())
}

fn cb(seed: u64) -> CoinbaseOutput {
    CoinbaseOutput::new(small(seed), tag(seed)).expect("canonical pk")
}

/// The genesis annual rate of a roster city.
fn rate(city: u32) -> u128 {
    let roster = crate::chain_storage::city_counters::Roster::frozen().expect("the frozen roster");
    roster.get(city).expect("a roster city").genesis_rate()
}

/// `n` rate entries for cities `0..n`, each one base unit below its genesis rate.
fn entries(n: u32) -> Vec<TermEntry> {
    (0..n).map(|city| TermEntry::Rate { city, amount: u64::try_from(rate(city)).unwrap() - 1 }).collect()
}

/// A signed seal for the next boundary over `n` entries and its chunks, signed for THIS chain by the director's key.
fn decision(k: &TestKey, revision: u32, n: u32) -> (TermDecisionSeal, Vec<TermDecisionChunk>) {
    let es = entries(n);
    let (chunks, root) = build_chunks(BOUNDARY, revision, &es).unwrap();
    let mut seal = TermDecisionSeal {
        boundary_epoch: BOUNDARY,
        revision,
        chunk_count: u32::try_from(chunks.len()).unwrap(),
        merkle_root: if chunks.is_empty() { empty_root() } else { root },
        total: u64::try_from(phase1_math::CITY_ACCRUAL_CEILING).unwrap() - u64::from(n),
        removals: Vec::new(),
        signatures: Vec::new(),
    };
    let digest = seal.digest(&crate::chain_storage::chain_binding::test_genesis());
    seal.signatures = vec![(0, k.sign(&digest).to_bytes())];
    (seal, chunks)
}

fn seal_item(s: &TermDecisionSeal) -> TermItem {
    TermItem::Seal(s.clone())
}

fn chunk_item(c: &TermDecisionChunk) -> TermItem {
    TermItem::Chunk(c.clone())
}

/// A block over `s`'s tip carrying `term` as its fifth list (judged by the preview), mined.
fn term_block<V: PaymentCheck>(s: &mut AgcChainState<V>, term: Vec<TermItem>, seed: u64) -> AgcBlock {
    let body = AgcBlockBody { coinbase: Some(cb(seed)), term_items: term, ..Default::default() };
    let preview = s.preview_body(&body, 1_000).expect("preview");
    let mut header = header_for(s, preview.note_root, preview.body_root);
    mine(&mut header, false);
    AgcBlock { header, body }
}

/// A block whose roots are whatever the caller says (a refusal that comes before the roots are compared needs none that are true), mined.
fn mined<V: PaymentCheck>(s: &AgcChainState<V>, body: AgcBlockBody) -> AgcBlock {
    let mut header = header_for(s, [0; 32], body.body_root_for_network(NET, 0).expect("a body with a root"));
    mine(&mut header, false);
    AgcBlock { header, body }
}

fn term_reason(e: &AgcStateError) -> &TermError {
    match e {
        AgcStateError::Foundation(FoundationStoreError::Term(r)) => r,
        other => panic!("not a term decision refusal: {other:?}"),
    }
}

/// The Foundation's rows alone, for the equality the rewind must restore.
fn foundation_rows<V: PaymentCheck>(s: &AgcChainState<V>) -> Vec<(AgcTable, Vec<u8>, Vec<u8>)> {
    s.snapshot().unwrap().into_iter().filter(|r| r.0 == AgcTable::Foundation).collect()
}

/// ⭐ **Acceptance: a seal and then its chunks ride in blocks, the fifth list is bound by `body_root`, the Foundation's balance pays the per-byte
/// fee, the fee joins the block's fees, and the decision is readable only when every chunk has landed.**
#[test]
fn story_10_2_a_seal_and_its_chunks_ride_in_blocks_and_the_decision_is_complete_only_when_the_last_chunk_lands() {
    let k = keys(1);
    let _g = install(&k, 1);
    let mut s = started(ModelCheck::default());
    let (seal, chunks) = decision(&k[0], 1, 700);
    assert!(chunks.len() >= 3, "{} chunks", chunks.len());
    let b0 = balance(&s);

    let a = term_block(&mut s, vec![seal_item(&seal)], 10);
    assert_eq!(a.body.term_items, vec![seal_item(&seal)], "the seal rides in the body");
    assert_eq!(a.check_body_root_for_network(NET), Ok(()));
    let mut stripped = a.clone();
    stripped.body.term_items.clear();
    assert!(format!("{:?}", s.apply_block(&stripped).unwrap_err()).contains("BodyRootMismatch"), "body_root commits to the list");
    assert_eq!(balance(&s), b0, "a refused block wrote nothing");
    let applied = s.apply_block(&a).expect("the seal lands");
    let mut chain = vec![a.clone()];
    let fee = phase1_math::FEE_PRICE_PER_BYTE * seal_item(&seal).wire_len() as u128;
    assert_eq!(balance(&s), b0 - fee, "the Foundation pays the per-byte fee");
    assert_eq!(applied.coinbase_amount + applied.width_penalty, phase1_math::block_reward(0) + fee, "and it joins the block's fees: the miner has it");
    assert_eq!(applied.leaves_appended, 0, "a term item creates no note");
    assert_eq!(s.foundation().unwrap().decision_for(BOUNDARY).unwrap(), None, "a seal alone decides nothing");
    // The bytes round trip, and the hash is the same whichever way the block arrived.
    let back = AgcBlock::from_bytes(&a.to_bytes().unwrap()).unwrap();
    assert_eq!(back.hash_for_network(NET), a.hash_for_network(NET));
    assert_eq!(back.body.term_items, a.body.term_items);

    // Two chunks a block; the last one completes it.
    let mut seed = 11;
    for pair in chunks.chunks(phase1_math::TERM_CHUNKS_PER_BLOCK) {
        let before = s.foundation().unwrap().decision_for(BOUNDARY).unwrap();
        assert_eq!(before, None);
        let blk = term_block(&mut s, pair.iter().map(chunk_item).collect(), seed);
        s.apply_block(&blk).expect("the chunks land");
        chain.push(blk);
        seed += 1;
    }
    let complete = s.foundation().unwrap().decision_for(BOUNDARY).unwrap().expect("every chunk has landed");
    assert_eq!((complete.seal.clone(), complete.chunks.clone()), (seal, chunks));
    assert_eq!(s.foundation().unwrap().paid(), 0, "the term items paid nobody");
    // ⭐ The public audit still holds: the Foundation's balance is replayed from its boundaries, its payments AND the fees it paid for the term
    // decision (a public record per block that carried items), and equals the recorded balance. Without the record it would be off by exactly the fees.
    let records = s.foundation().unwrap().term_fee_records().unwrap();
    assert_eq!(records.len(), chain.len(), "one record per block that carried term items");
    assert_eq!(records.iter().map(|r| r.1).sum::<u128>(), b0 - balance(&s), "and they sum to what the balance fell by");
    crate::chain_storage::agc_state::audit::audit_city_counters(&s, chain.iter()).expect("the audit replays the balance with the term fees");
}

/// ⭐ **`body_root` changes if any byte of any chunk changes** (and of the seal): the header binds the fifth list, so a variant is a different
/// block that needs fresh proof of work (D-86 style).
#[test]
fn story_10_2_body_root_changes_if_any_byte_of_any_chunk_changes() {
    let k = keys(1);
    let _g = install(&k, 1);
    let (seal, chunks) = decision(&k[0], 1, 700);
    let body = AgcBlockBody {
        coinbase: Some(cb(10)),
        term_items: vec![seal_item(&seal), chunk_item(&chunks[0]), chunk_item(&chunks[1])],
        ..Default::default()
    };
    let root = body.body_root_for_network(NET, 0).unwrap();
    // Every byte of every item, flipped one at a time and read back through the one decode (an item that no longer decodes is a different block
    // too, by another name).
    let mut checked = 0usize;
    for at in 0..body.term_items.len() {
        let wire = body.term_items[at].to_wire();
        for byte in 0..wire.len() {
            let mut flipped = wire.clone();
            flipped[byte] ^= 1;
            let mut input: &[u8] = &flipped;
            let Ok(item) = TermItem::read_wire(&mut input) else { continue };
            if !input.is_empty() {
                continue;
            }
            let mut other = body.clone();
            other.term_items[at] = item;
            assert_ne!(other.body_root_for_network(NET, 0).unwrap(), root, "item {at} byte {byte}");
            checked += 1;
        }
    }
    assert!(checked > 1_000, "{checked} single-byte variants decoded and all differ");
    // And the list is a term of the root through its own: dropping it or swapping two items moves it.
    let mut dropped = body.clone();
    dropped.term_items.pop();
    assert_ne!(dropped.body_root_for_network(NET, 0).unwrap(), root);
    let mut swapped = body.clone();
    swapped.term_items.swap(1, 2);
    assert_ne!(swapped.body_root_for_network(NET, 0).unwrap(), root);
}

/// ⭐ **A refused term item is a verdict on the BLOCK** (the Story 2.18 and 8.7d precedent), at plan time, at apply and in `authenticate_branch`
/// (before a reorg's rewind), each by name; the account's own failures stay the machine's.
#[test]
fn story_10_2_a_refused_term_item_is_the_blocks_fault_at_plan_time_at_apply_and_before_a_reorgs_rewind() {
    let k = keys(1);
    let _g = install(&k, 1);
    let mut s = started(ModelCheck::default());
    let (seal, chunks) = decision(&k[0], 1, 700);
    // Plan time and apply: a chunk with no seal behind it.
    let e = s.preview_body(&AgcBlockBody { coinbase: Some(cb(10)), term_items: vec![chunk_item(&chunks[0])], ..Default::default() }, 1_000).unwrap_err();
    assert!(matches!(term_reason(&e), TermError::NoSealForChunk { boundary: BOUNDARY }), "{e:?}");
    assert!(e.is_the_blocks_fault() && !e.is_this_nodes_fault());
    let bad = mined(&s, AgcBlockBody { coinbase: Some(cb(11)), term_items: vec![chunk_item(&chunks[0])], ..Default::default() });
    let before = fingerprint(&s);
    let e = s.apply_block(&bad).unwrap_err();
    assert!(matches!(term_reason(&e), TermError::NoSealForChunk { .. }), "{e:?}");
    assert!(e.is_the_blocks_fault());
    assert_eq!(fingerprint(&s), before, "nothing was written");
    // Three chunks: over the per-block quota, at plan time.
    let first = term_block(&mut s, vec![seal_item(&seal)], 12);
    s.apply_block(&first).unwrap();
    let three: Vec<TermItem> = chunks[..3].iter().map(chunk_item).collect();
    let e = s.preview_body(&AgcBlockBody { coinbase: Some(cb(13)), term_items: three.clone(), ..Default::default() }, 1_000).unwrap_err();
    assert!(matches!(term_reason(&e), TermError::TooManyChunks { count: 3, max: 2 }), "{e:?}");
    // The account's own failures are the machine's.
    for machine in [TermError::Overflow, TermError::Malformed("x".into())] {
        let e = AgcStateError::Foundation(FoundationStoreError::Term(machine));
        assert_eq!(e.disposition(), Disposition::MachineFault);
        assert!(!e.is_the_blocks_fault() && e.is_this_nodes_fault());
    }
    // `authenticate_branch`: a branch block carrying three chunks is refused before any rewind. The fork is at height 1 of a longer chain.
    let mut s = started(ModelCheck::default());
    extend(&mut s, 4, 20);
    let mut fork = started(ModelCheck::default());
    extend(&mut fork, 1, 20);
    let over = mined(&fork, AgcBlockBody { coinbase: Some(cb(77)), term_items: three, ..Default::default() });
    let before = fingerprint(&s);
    let e = s.choose_fork(1, std::slice::from_ref(&over)).map(|_| ()).unwrap_err();
    assert!(matches!(term_reason(&e), TermError::TooManyChunks { count: 3, .. }), "{e:?}");
    assert_eq!(fingerprint(&s), before, "refused before the rewind: the chain is untouched");
    // Two seals, and a seal after a chunk: each refused by name in `authenticate_branch`, before the rewind, not only by `check_block_form`.
    for (term, want) in [
        (vec![seal_item(&seal), seal_item(&seal)], TermError::TooManySeals { count: 2 }),
        (vec![chunk_item(&chunks[0]), seal_item(&seal)], TermError::SealNotFirst),
    ] {
        let bad = mined(&fork, AgcBlockBody { coinbase: Some(cb(78)), term_items: term, ..Default::default() });
        let e = s.choose_fork(1, std::slice::from_ref(&bad)).map(|_| ()).unwrap_err();
        assert_eq!(term_reason(&e), &want, "{e:?}");
        assert!(e.is_the_blocks_fault());
        assert_eq!(fingerprint(&s), before, "{want:?}: refused before the rewind");
    }
}

/// The pool: kinds 6 and 7. A chunk before its seal is refused by name; the same bytes twice conflict; the quota is its own and full is `TermLaneFull`;
/// a term item never takes a slot from the city items or the Foundation's payments; a mined item leaves on revalidation.
#[test]
fn story_10_2_the_pool_takes_a_seal_then_chunks_refuses_a_chunk_before_its_seal_and_has_its_own_quota() {
    let k = keys(1);
    let _g = install(&k, 1);
    let mut s = started(ModelCheck::default());
    let (seal, chunks) = decision(&k[0], 1, 700);
    let mut pool = lane_pool();
    // A chunk before its seal.
    match pool.submit_term(chunk_item(&chunks[0]), &mut s).unwrap_err() {
        AgcMempoolError::ItemRefused(e) => assert!(matches!(term_reason(&e), TermError::NoSealForChunk { .. }), "{e:?}"),
        other => panic!("expected a verdict, got {other:?}"),
    }
    assert_eq!(pool.lane().term_len(), 0, "nothing invalid is stored");
    // A seal alone, then its chunks, in one run.
    pool.submit_term(seal_item(&seal), &mut s).expect("a signed seal");
    assert!(matches!(pool.submit_term(seal_item(&seal), &mut s), Err(AgcMempoolError::ItemPending)), "the same bytes twice conflict");
    for c in &chunks {
        pool.submit_term(chunk_item(c), &mut s).expect("a chunk of the pending seal");
    }
    assert_eq!(pool.lane().term_len(), 1 + chunks.len());
    // A tampered chunk and an unsigned seal never get in.
    let mut tampered = chunks[0].clone();
    if let TermEntry::Rate { amount, .. } = &mut tampered.entries[0] {
        *amount -= 1;
    }
    let mut dup_index = lane_pool();
    dup_index.submit_term(seal_item(&seal), &mut s).unwrap();
    assert!(matches!(dup_index.submit_term(chunk_item(&tampered), &mut s), Err(AgcMempoolError::ItemRefused(e)) if matches!(term_reason(&e), TermError::ChunkNotInSeal { .. })));
    let mut unsigned = seal.clone();
    unsigned.signatures.clear(); // revision 1 stays: the first seal's revision is judged before its signatures (Story 17.19)
    assert!(matches!(lane_pool().submit_term(seal_item(&unsigned), &mut s), Err(AgcMempoolError::ItemRefused(e)) if matches!(term_reason(&e), TermError::Signature(_))));

    // The quota is its own: a lane of 2 term items holds a seal and a chunk and refuses a third, by name, while the city items' lane is untouched.
    let mut small = lane_pool();
    small.set_lane_for_test(ItemLane::new().with_term_quota(2));
    small.submit_term(seal_item(&seal), &mut s).unwrap();
    small.submit_term(chunk_item(&chunks[0]), &mut s).unwrap();
    assert!(matches!(small.submit_term(chunk_item(&chunks[1]), &mut s), Err(AgcMempoolError::TermLaneFull)));
    assert_eq!((small.lane().len(), small.lane().foundation_len(), small.lane().term_len()), (0, 0, 2));

    // A block mines the seal and the first chunk; revalidation drops exactly those two, and keeps the rest of the run.
    let mine_now = term_block(&mut s, vec![seal_item(&seal), chunk_item(&chunks[0]), chunk_item(&chunks[1])], 30);
    s.apply_block(&mine_now).unwrap();
    assert_eq!(pool.revalidate_term(&mut s).unwrap(), 3, "the seal and the two chunks the block mined leave");
    assert_eq!(pool.lane().term_len(), chunks.len() - 2);
    // Young items stay: a few blocks later the rest of the run is still true to the tip.
    let held = pool.lane().term_len();
    extend(&mut s, 3, 40);
    assert_eq!(pool.revalidate_term(&mut s).unwrap(), 0);
    assert_eq!(pool.lane().term_len(), held);
}

/// **Story 23.4 (D-844 item 7):** the lane identifies a pending term item by its WIRE BYTES, so a second valid signature over a seal (hybrid signing is
/// hedged) passes that lookup. The run's own rules refuse it: it is never queued, applied or charged a second time.
#[test]
fn story_23_4_a_second_valid_signature_does_not_queue_a_seal_twice() {
    let k = keys(1);
    let _g = install(&k, 1);
    let mut s = started(ModelCheck::default());
    let (seal, _) = decision(&k[0], 1, 3);
    let mut again = seal.clone();
    again.signatures[0].1 = crate::chain_storage::authority_sig::hybrid_sign(
        &k[0].0.ed_seed,
        &k[0].0.slh_seed_material,
        &seal.digest(&crate::chain_storage::chain_binding::test_genesis()),
    );
    assert_ne!(again.signatures, seal.signatures, "the same seal under another signature");
    let replayed = |e: &AgcStateError| matches!(term_reason(e), TermError::RevisionNotNext { latest: 1, got: 1 });

    // Pending: other bytes, the same revision.
    let mut pool = lane_pool();
    pool.submit_term(seal_item(&seal), &mut s).expect("a signed seal");
    let e = pool.submit_term(seal_item(&again), &mut s).unwrap_err();
    assert!(matches!(&e, AgcMempoolError::ItemRefused(e) if replayed(e)), "{e:?}");
    assert_eq!(pool.lane().term_len(), 1);

    // Applied: the other copy is refused by the lane and in a block, and the Foundation pays no second fee.
    let block = term_block(&mut s, vec![seal_item(&seal)], 30);
    s.apply_block(&block).expect("the seal applies");
    let after = balance(&s);
    let e = lane_pool().submit_term(seal_item(&again), &mut s).unwrap_err();
    assert!(matches!(&e, AgcMempoolError::ItemRefused(e) if replayed(e)), "{e:?}");
    let body = AgcBlockBody { coinbase: Some(cb(31)), term_items: vec![seal_item(&again)], ..Default::default() };
    let e = s.apply_block(&mined(&s, body)).unwrap_err();
    assert!(replayed(&e), "{e:?}");
    assert_eq!(balance(&s), after);
}

/// ⛔ **The I-10 answer for kinds 6 and 7, as a test (review).** A peer that offers term items that do not pass spends its own budget: past
/// `ITEM_SENDER_BURST` the next is `ItemOverBudget` and NOT checked, another sender is not starved, and nothing invalid is stored.
#[test]
fn story_10_2_a_peer_flooding_junk_term_items_runs_out_of_budget_and_stores_nothing() {
    use crate::agc_service::{item_lane::ITEM_SENDER_BURST, Origin};
    let k = keys(1);
    let _g = install(&k, 1);
    let mut s = started(ModelCheck::default());
    let (_, chunks) = decision(&k[0], 1, 700);
    let mut pool = lane_pool();
    let flooder = Origin::Peer(b"flooder".to_vec());
    // Every one is a chunk with no seal behind it: refused on its merits, and each one spends the sender's budget.
    for _ in 0..ITEM_SENDER_BURST {
        match pool.submit_term_from(&flooder, chunk_item(&chunks[0]), &mut s, 0).unwrap_err() {
            AgcMempoolError::ItemRefused(e) => assert!(matches!(term_reason(&e), TermError::NoSealForChunk { .. }), "{e:?}"),
            other => panic!("expected a verdict, got {other:?}"),
        }
    }
    let e = pool.submit_term_from(&flooder, chunk_item(&chunks[0]), &mut s, 0).unwrap_err();
    assert!(matches!(e, AgcMempoolError::ItemOverBudget), "{e:?}");
    assert_eq!(pool.lane().term_len(), 0, "nothing invalid is ever stored");
    let other = Origin::Peer(b"honest".to_vec());
    let e = pool.submit_term_from(&other, chunk_item(&chunks[0]), &mut s, 0).unwrap_err();
    assert!(matches!(e, AgcMempoolError::ItemRefused(_)), "another sender is judged on the item, not starved: {e:?}");
}

/// ⭐ **The template carries the longest prefix of the run a block may carry** (one seal, first, then two chunks), ordinary payments first, and the
/// block it builds applies; the next template carries the next two chunks until the decision is complete.
#[test]
fn story_10_2_the_template_carries_a_seal_first_then_two_chunks_a_block_until_the_decision_is_complete() {
    let k = keys(1);
    let _g = install(&k, 1);
    let mut s = started(ModelCheck::default());
    let (seal, chunks) = decision(&k[0], 1, 700);
    let mut pool = lane_pool();
    pool.submit_term(seal_item(&seal), &mut s).unwrap();
    for c in &chunks {
        pool.submit_term(chunk_item(c), &mut s).unwrap();
    }
    let mut seed = 50;
    let mut landed: Vec<TermItem> = Vec::new();
    let mut blocks = 0;
    while landed.len() < 1 + chunks.len() {
        let t = build_template(&pool, &mut s, &cb(seed), 1_000).expect("a template");
        assert!(t.items.term_items.len() <= 1 + phase1_math::TERM_CHUNKS_PER_BLOCK);
        if blocks == 0 {
            assert_eq!(t.items.term_items, vec![seal_item(&seal), chunk_item(&chunks[0]), chunk_item(&chunks[1])], "a seal first, then two chunks");
        }
        assert!(!t.items.term_items.is_empty(), "the run moves");
        let body = AgcBlockBody { coinbase: Some(t.coinbase), payments: t.payments.clone(), term_items: t.items.term_items.clone(), ..Default::default() };
        let mut header = header_for(&s, t.preview.note_root, t.preview.body_root);
        mine(&mut header, false);
        s.apply_block(&AgcBlock { header, body }).expect("the template's block applies");
        landed.extend(t.items.term_items);
        pool.revalidate_term(&mut s).unwrap();
        seed += 1;
        blocks += 1;
        assert!(blocks <= 1 + chunks.len(), "no progress");
    }
    assert_eq!(pool.lane().term_len(), 0, "the lane is empty once the decision is mined");
    assert!(s.foundation().unwrap().decision_for(BOUNDARY).unwrap().is_some());
    assert_eq!(blocks, 1 + (chunks.len() - 2).div_ceil(2), "the first block carries the seal and two chunks, the rest two each");
}

/// ⭐ **A reorg across a seal and its chunks restores the Foundation's rows and balance exactly, and offers the abandoned items back.** Two blocks carry
/// (the seal and a chunk) and (two more chunks); a branch of three empty blocks replaces them; every row is the branch's, the pool's run follows.
#[test]
fn story_10_2_a_reorg_across_a_seal_and_its_chunks_restores_the_foundations_rows_and_the_lane() {
    let k = keys(1);
    let _g = install(&k, 1);
    let (mut s, mut alt) = (started(ModelCheck::default()), started(ModelCheck::default()));
    let (pre, pre_rows, b0, tip0) = (fingerprint(&s), foundation_rows(&s), balance(&s), s.tip_height().unwrap().unwrap());
    let (seal, chunks) = decision(&k[0], 1, 700);
    let a = term_block(&mut s, vec![seal_item(&seal), chunk_item(&chunks[0])], 70);
    s.apply_block(&a).unwrap();
    let b = term_block(&mut s, vec![chunk_item(&chunks[1]), chunk_item(&chunks[2])], 71);
    s.apply_block(&b).unwrap();
    assert!(balance(&s) < b0);
    assert_eq!(s.foundation().unwrap().term_chunks_received(BOUNDARY).unwrap(), 3);
    assert_ne!(fingerprint(&s), pre);
    assert_ne!(foundation_rows(&s), pre_rows);

    let branch: Vec<AgcBlock> = (0..3u64)
        .map(|i| {
            let blk = build(&mut alt, Build::new(Vec::new(), 200 + i));
            alt.apply_block(&blk).unwrap();
            blk
        })
        .collect();
    reorg_in_tests(&mut s, tip0, &branch).expect("the reorg");
    assert_eq!(balance(&s), b0, "the balance is back");
    assert_eq!(s.foundation().unwrap().term_seal(BOUNDARY).unwrap(), None, "and so is the seal");
    assert_eq!(s.foundation().unwrap().term_chunks_received(BOUNDARY).unwrap(), 0);
    assert_eq!(foundation_rows(&s), foundation_rows(&alt), "the Foundation's rows are the branch's own");
    assert_eq!(foundation_rows(&s), pre_rows);
    assert_eq!(fingerprint(&s), fingerprint(&alt), "the reorged node equals a node that only ever saw the branch");

    // The pool: the abandoned blocks' items come back, in order, seal first, and the template mines them again.
    let mut pool = lane_pool();
    pool.revalidate_term(&mut s).unwrap();
    // Through the route the host takes after a reorg (`readd_items_bytes`, which offers the other items back too), not `readd_term` directly.
    let abandoned = vec![a.to_bytes().unwrap(), b.to_bytes().unwrap()];
    pool.readd_items_bytes(&mut s, &abandoned).unwrap();
    let expected: Vec<TermItem> = vec![seal_item(&seal), chunk_item(&chunks[0]), chunk_item(&chunks[1]), chunk_item(&chunks[2])];
    assert_eq!(pool.lane().term_items(), expected);
}

/// The pool's age rule for term items: one older than `LANE_MAX_AGE_BLOCKS` is dropped by `revalidate_term`, and exactly `LANE_MAX_AGE_BLOCKS` blocks
/// later it still stays (the Story 8.7d aging test's shape).
#[test]
fn story_10_2_revalidate_term_drops_an_item_older_than_the_age_bound_and_keeps_one_a_block_younger() {
    use crate::agc_service::item_lane::LANE_MAX_AGE_BLOCKS;
    let k = keys(1);
    let _g = install(&k, 1);
    let mut s = started(ModelCheck::default());
    let (seal, _) = decision(&k[0], 1, 3);
    let mut pool = lane_pool();
    pool.submit_term(seal_item(&seal), &mut s).unwrap();
    extend(&mut s, LANE_MAX_AGE_BLOCKS, 1_000);
    assert_eq!(pool.revalidate_term(&mut s).unwrap(), 0, "exactly the bound old: it stays");
    assert_eq!(pool.lane().term_len(), 1);
    extend(&mut s, 1, 5_000);
    assert_eq!(pool.revalidate_term(&mut s).unwrap(), 1, "one block older: it leaves");
    assert_eq!(pool.lane().term_len(), 0);
}

/// ⭐ **A term run the state refuses costs the template ONLY its term items.** The lane holds a chunk no seal stands behind (the lane keeps what it is
/// given here); the template's preview refuses it, the term list is cleared, and the ordinary payments are all still in the template. The run stays
/// in the lane for revalidation to judge.
#[test]
fn story_10_2_a_refused_term_run_clears_only_the_term_items_and_the_ordinary_payments_stay() {
    let k = keys(1);
    let _g = install(&k, 1);
    let mut s = started(ModelCheck::default());
    extend(&mut s, 2, 10);
    let root = root_now(&s);
    let (_, chunks) = decision(&k[0], 1, 700);
    let mut pool = lane_pool();
    for n in 0..3u64 {
        pool.submit(payment(n, root), &s).expect("an ordinary payment");
    }
    let mut lane = ItemLane::new();
    lane.insert_term(chunk_item(&chunks[0]), 0).unwrap();
    pool.set_lane_for_test(lane);
    let t = build_template(&pool, &mut s, &cb(60), 1_000).expect("the template degrades, it does not fail");
    assert!(t.items.term_items.is_empty(), "the refused run is cleared");
    assert_eq!(t.payments.len(), 3, "and every ordinary payment is still in the template");
    assert!(t.degraded_after.is_none(), "this is not the coinbase-only fallback");
    assert_eq!(pool.lane().term_len(), 1, "the lane keeps the run for its own revalidation");
}

/// The host's route: a chunk's bytes sent as kind 6 (a seal), and a seal's as kind 7 (a chunk), are refused as MALFORMED (the tag names what the
/// bytes are), by that reason and not by whichever rule the other kind would have applied.
#[test]
fn story_10_2_the_host_refuses_a_chunk_sent_as_a_seal_and_a_seal_sent_as_a_chunk() {
    use crate::chain_storage::{
        agc_selector::ChainModelHost,
        chain_model_driver::{ChainModelDriver, DrivenItemKind, PaymentSubmitError},
    };
    let dir = tempfile::tempdir().unwrap();
    let rules = BaseNodeConsensusManager::builder(NET)
        .add_consensus_constants(ConsensusConstantsBuilder::new(NET).build())
        .build()
        .expect("rules");
    let host = ChainModelHost::start(NET, rules, dir.path(), LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).expect("start");
    host.apply_genesis().expect("genesis");
    let k = TestKey::from_bytes(&[8; 32]);
    let (seal, chunks) = decision(&k, 1, 3);
    let (seal_wire, chunk_wire) = (seal_item(&seal).to_wire(), chunk_item(&chunks[0]).to_wire());
    for (kind, wire) in [(DrivenItemKind::TermSeal, chunk_wire.clone()), (DrivenItemKind::TermChunk, seal_wire.clone())] {
        match host.submit_item(kind, wire, b"peer".to_vec()) {
            Err(PaymentSubmitError::Refused(why)) => assert!(why.contains("does not match the kind"), "{kind:?}: {why}"),
            other => panic!("{kind:?}: expected a malformed refusal, got {other:?}"),
        }
    }
    // The right kinds reach the rules: the seal is judged (signed by a key that is not the genesis signer), the chunk has no seal.
    match host.submit_item(DrivenItemKind::TermSeal, seal_wire, b"peer".to_vec()) {
        Err(PaymentSubmitError::Refused(why)) => assert!(!why.contains("does not match the kind") && why.contains("signature"), "{why}"),
        other => panic!("{other:?}"),
    }
    match host.submit_item(DrivenItemKind::TermChunk, chunk_wire, b"peer".to_vec()) {
        Err(PaymentSubmitError::Refused(why)) => assert!(why.contains("seal"), "{why}"),
        other => panic!("{other:?}"),
    }
}

/// ⭐ **Story 1.24 (D-809 item 7), re-derived by Story 1.26 (D-843): the state's judge reads a CAPPED city's own frozen amount, not its zone's.** City 4019 (Lop, CN, Z3) receives
/// 6,922 AGC a year (D-843 Rule B; 9,448 under D-809); the ladder's Z3 is 20,000. A rate entry equal to 6,922 AGC is refused as equal to the genesis
/// rate, and a decision lowering it to 5,000 AGC lands with the seal total `CEILING − 6,922 AGC + 5,000 AGC` (judged by `genesis_rate_of` in
/// `agc_state/mod.rs`). A regression to the zone's amount would accept the first (20,000 ≠ 6,922) and refuse the second as `TotalMismatch`. The
/// term read (`agc_selector::read_term`) reports the same 6,922 AGC as the city's genesis rate. An unscored city at its ladder amount (28413, Taitung, TW, Z4: Taiwan has no World Bank figure) is kept as
/// the control (city 0, Lavasan, is adjusted to 7,232 by D-843).
#[test]
fn story_1_24_a_capped_city_is_judged_and_read_at_its_own_frozen_amount_not_its_zones() {
    const LOP: u32 = 4019;
    let r = crate::chain_storage::city_counters::Roster::frozen().unwrap();
    assert_eq!((r.get(LOP).unwrap().zone, r.get(LOP).unwrap().agc_per_year), (2, 6_922), "a capped Chinese Z3 city");
    assert_eq!((r.get(28413).unwrap().zone, r.get(28413).unwrap().agc_per_year), (3, 8_000), "an unscored Z4 city at its ladder amount");
    let own = 6_922 * phase1_math::COIN;
    assert_ne!(Some(own), phase1_math::zone_amount(2), "the zone's amount is not the city's");
    let k = keys(1);
    let _g = install(&k, 1);
    let ceiling = u64::try_from(phase1_math::CITY_ACCRUAL_CEILING).unwrap();
    let sealed = |entries: Vec<TermEntry>, total: u64, revision: u32| {
        let (chunks, root) = build_chunks(BOUNDARY, revision, &entries).unwrap();
        let mut seal = TermDecisionSeal {
            boundary_epoch: BOUNDARY,
            revision,
            chunk_count: u32::try_from(chunks.len()).unwrap(),
            merkle_root: root,
            total,
            removals: Vec::new(),
            signatures: Vec::new(),
        };
        let digest = seal.digest(&crate::chain_storage::chain_binding::test_genesis());
        seal.signatures = vec![(0, k[0].sign(&digest).to_bytes())];
        (seal, chunks)
    };

    // The term read at genesis: the capped city's genesis rate is its own amount; the uncapped control's is its ladder amount.
    let mut s = started(ModelCheck::default());
    let t = crate::chain_storage::agc_selector::read_term(&s, Some(LOP)).unwrap();
    let c = t.city.unwrap();
    assert_eq!((c.annual_rate, c.source), (own, crate::chain_storage::chain_model_driver::DrivenRateSource::Genesis));
    let t0 = crate::chain_storage::agc_selector::read_term(&s, Some(28413)).unwrap();
    assert_eq!(t0.city.unwrap().annual_rate, phase1_math::zone_amount(3).unwrap());

    // Equal to its own genesis rate: refused by name when the chunk lands.
    let (seal, chunks) = sealed(vec![TermEntry::Rate { city: LOP, amount: u64::try_from(own).unwrap() }], ceiling, 1);
    let a = term_block(&mut s, vec![seal_item(&seal)], 10);
    s.apply_block(&a).expect("the seal lands");
    let e = s.preview_body(&AgcBlockBody { coinbase: Some(cb(11)), term_items: vec![chunk_item(&chunks[0])], ..Default::default() }, 1_000).unwrap_err();
    assert_eq!(term_reason(&e), &TermError::RateEntryEqualsGenesis { city: LOP }, "{e:?}");

    // Lowered to 5,000 AGC: the total is CEILING − 6,922 AGC + 5,000 AGC, and the decision completes.
    let mut s = started(ModelCheck::default());
    let lowered = 5_000 * phase1_math::COIN;
    let total = ceiling - u64::try_from(own).unwrap() + u64::try_from(lowered).unwrap();
    let (seal, chunks) = sealed(vec![TermEntry::Rate { city: LOP, amount: u64::try_from(lowered).unwrap() }], total, 1);
    let a = term_block(&mut s, vec![seal_item(&seal)], 20);
    s.apply_block(&a).expect("the seal lands");
    let b = term_block(&mut s, chunks.iter().map(chunk_item).collect(), 21);
    s.apply_block(&b).expect("the chunk lands: the total matches the city's own rate");
    assert!(s.foundation().unwrap().decision_for(BOUNDARY).unwrap().is_some(), "complete");
    // The term resolver (which re-verifies the decision against each city's own rate) gives the city the decided rate from the boundary.
    let cities = s.cities().unwrap();
    let decided = phase1_math::entitlement(own, &phase1_math::TermSchedule::new(vec![(1, lowered)]).unwrap(), 301, 0).unwrap();
    assert_eq!(cities.available(LOP, 301).unwrap(), decided + cities.state(LOP).unwrap().demurrage_in);
    assert_eq!(cities.available(LOP, 300).unwrap(), phase1_math::deposit_in(own, 300, 0).unwrap() + cities.state(LOP).unwrap().demurrage_in);
}

/// A seal, and a re-key's Foundation half, draw the full budget only if their Ed25519 halves pass: a true one is charged in full whatever follows it.
#[test]
fn a_seal_or_a_re_key_with_a_wrong_ed25519_half_draws_only_a_cheap_check() {
    use crate::{
        agc_service::{
            item_lane::{ITEM_CHEAP_GLOBAL_BURST as CHEAP, ITEM_GLOBAL_BURST as FULL},
            Origin,
        },
        chain_storage::foundation::rekey::{CityRekeyBatch, RekeyEntry},
    };
    let k = keys(1);
    let _g = install(&k, 1);
    let mut s = started(ModelCheck::default());
    let genesis = crate::chain_storage::chain_binding::test_genesis();
    let (seal, _) = decision(&k[0], 0, 3);
    let mut batch = CityRekeyBatch {
        not_after_epoch: 100,
        reason_code: 1,
        reason_text: b"a lost key".to_vec(),
        entries: vec![RekeyEntry { city: 5, new_key: k[0].verifying_key().to_bytes(), revision: 1 }],
        foundation_signatures: Vec::new(),
        founder_signatures: Vec::new(),
    };
    batch.sign_foundation_as(&genesis, 0, &k[0].0);
    let mut seal_ed = seal.clone();
    seal_ed.signatures[0].1[3] ^= 1;
    let mut seal_slh = seal;
    seal_slh.signatures[0].1[100] ^= 1;
    let mut batch_ed = batch.clone();
    batch_ed.foundation_signatures[0].1[3] ^= 1;
    let mut batch_slh = batch;
    batch_slh.foundation_signatures[0].1[100] ^= 1;
    let mut pool = lane_pool();
    let from = Origin::Peer(b"stranger".to_vec());
    let (mut full, mut cheap) = (FULL, CHEAP);
    for (what, item, charged_full) in [
        ("a seal, wrong Ed25519 half", seal_item(&seal_ed), 0),
        ("a seal, junk SLH-DSA half", seal_item(&seal_slh), 1),
        ("a re-key, wrong Ed25519 half", TermItem::Rekey(batch_ed), 0),
        ("a re-key, junk SLH-DSA half", TermItem::Rekey(batch_slh), 1),
    ] {
        let e = pool.submit_term_from(&from, item, &mut s, 0).unwrap_err();
        assert!(matches!(e, AgcMempoolError::ItemRefused(_)), "{what}: {e:?}");
        (full, cheap) = (full - charged_full, cheap - 1);
        assert_eq!(pool.lane().budget().checks_left(), (full, cheap), "{what}");
    }
}
