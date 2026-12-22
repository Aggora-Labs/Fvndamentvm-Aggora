// Copyright 2026. The AggoraCoin Project
//
// Story 9.2 (D-131, option a): the public notes a wallet reads (`AgcChainState::public_notes_range`, `ChainModelDriver::public_notes`).
// The state serves, for a range of blocks, each block's hash, parent hash, epoch and leaf span, and the openings of the public notes its
// leaves carry. The release and Foundation forms are tested beside the code that builds those blocks (`tests.rs`, modules `awards` and
// `foundation_payment`); this file holds the coinbase, the leaf spans, the I-10 cap and the rewind.
//   cd node && cargo test --release -p tari_core --lib story_9_2 -- --test-threads=1
use super::*;
use crate::chain_storage::{
    agc_selector::ChainModelHost,
    chain_model_driver::{ChainModelDriver, DriverError},
    poseidon2::{from_u64, tag as tag_of, TAG_NOTE_ASCII},
};

const M: u64 = 2; // LocalNet's AGC_COINBASE_MATURITY

/// A started state with `n` coinbase-only blocks (keys `key_base..`).
fn chain(n: u64, key_base: u64) -> (AgcChainState<ModelCheck>, Vec<AgcBlock>) {
    let mut s = started(ModelCheck::default());
    let blocks = extend(&mut s, n, key_base);
    (s, blocks)
}

/// ⭐ Story 3.7: the read carries the note tree's root at the tip, and it IS the tip block's header `note_root`, after every block of a chain
/// of a growing chain: a wallet that keeps its own tree compares against it. An empty range serves it too (the tip read).
#[test]
fn the_read_serves_the_tip_blocks_header_note_root_at_every_height() {
    let mut s = started(ModelCheck::default());
    for key_base in [100u64, 200, 300, 400, 500] {
        let blocks = extend(&mut s, 1, key_base);
        let want = blocks.last().unwrap().header.note_root;
        for (start, end) in [(0, 0), (0, 100), (s.tip().unwrap().unwrap().height, s.tip().unwrap().unwrap().height + 1)] {
            let read = s.public_notes_range(start, end).unwrap();
            assert_eq!(read.tip_note_root, want, "the range {start}..{end}");
            assert_eq!(read.tip_hash, s.tip().unwrap().unwrap().hash.as_slice());
        }
        assert_eq!(read_root_matches_tree(&s), true);
    }
}

fn read_root_matches_tree(s: &AgcChainState<ModelCheck>) -> bool {
    s.public_notes_range(0, 0).unwrap().tip_note_root == s.note_root().unwrap()
}

/// The public-note read is the chain index's own: each block's hash and parent, the leaf spans are contiguous from 0, and the matured
/// coinbase of block `h - M` is the block's first leaf, served with an opening that HASHES to the leaf the tree holds (checked here with
/// the note hash spelled out, not the node's helper), whose `r` is the coinbase's height and whose amount is the node-derived one.
#[test]
fn public_notes_serve_the_matured_coinbase_with_an_opening_that_hashes_to_the_tree_leaf() {
    let (mut s, blocks) = chain(8, 100);
    let read = s.public_notes_range(0, 100).unwrap();
    assert_eq!(read.tip_height, 8);
    assert_eq!(read.tip_hash, s.tip().unwrap().unwrap().hash.as_slice());
    assert_eq!(read.blocks.len(), 9, "heights 0..=8: the range is clamped to the tip");

    let mut next_index = 0u64;
    let mut coinbases_found = 0u64;
    for b in &read.blocks {
        let rec = s.record(b.height).unwrap().unwrap();
        assert_eq!(b.hash, rec.hash);
        assert_eq!(b.prev_hash, if b.height == 0 { [0u8; 32] } else { s.record(b.height - 1).unwrap().unwrap().hash });
        assert_eq!(b.epoch, phase1_math::epoch_at_height_in(b.height, s.blocks_per_epoch()));
        assert_eq!(b.first_index, next_index, "block {}: leaf spans are contiguous from 0", b.height);
        // Story 16.38: the genesis lists no leaf but holds the network's first leaf (index 0), so block 1 starts at leaf 1.
        next_index += u64::from(b.output_count) + u64::from(b.height == 0);
        // Coinbase-only blocks: exactly one leaf from height M + 1 on (the matured coinbase of h - M), none before.
        assert_eq!(u64::from(b.output_count), u64::from(b.height > M), "block {}", b.height);
        assert_eq!(b.notes.len() as u32, b.output_count, "and it is a public note");
        for n in &b.notes {
            coinbases_found += 1;
            let born = b.height - M;
            let cb = s.record(born).unwrap().unwrap().coinbase.unwrap();
            assert_eq!(n.leaf_index, b.first_index, "the matured coinbase is the block's first leaf");
            let o = &n.opening;
            assert_eq!((o.pk, o.amount, o.tag_field), (cb.pk, cb.amount, cb.tag_field));
            assert_eq!(o.r, from_u64(born), "r is the coinbase's height");
            assert_eq!(o.stamp, phase1_math::epoch_at_height_in(born, s.blocks_per_epoch()));
            // The node-derived amount: the emission schedule's reward at `born` (no fees in these blocks, no width penalty).
            let generated_before = s.record(born - 1).unwrap().unwrap().generated_after;
            assert_eq!(u128::from(o.amount), phase1_math::block_reward(generated_before));
            // The opening hashes to the commitment served AND to the leaf the tree holds at that index.
            let want = s
                .hasher
                .sponge(&[tag_of(TAG_NOTE_ASCII), o.pk, from_u64(o.amount), o.r, from_u64(u64::from(o.stamp))])
                .unwrap();
            assert_eq!(o.commitment, want);
            assert_eq!(s.notes().unwrap().commitment(n.leaf_index).unwrap(), Some(want));
            assert_eq!(s.notes().unwrap().tag_field(n.leaf_index).unwrap(), Some(o.tag_field));
        }
    }
    assert_eq!(next_index, s.notes().unwrap().next_index(), "the spans add up to the tree's size");
    assert_eq!(coinbases_found, 8 - M);
    // The pk the miner chose is in the block the node kept: block 1's coinbase output is `small(100 + 0)`.
    assert_eq!(read.blocks[(1 + M) as usize].notes[0].opening.pk, blocks[0].body.coinbase.unwrap().pk);
}

/// A sub-range is the same answer as the whole, block for block: a block's data does not depend on what was asked beside it, and a
/// range that starts mid-chain still names its parent's hash.
#[test]
fn a_sub_range_is_the_same_blocks_as_the_whole_range() {
    let (s, _) = chain(10, 200);
    let all = s.public_notes_range(0, 11).unwrap();
    let part = s.public_notes_range(4, 8).unwrap();
    assert_eq!(part.blocks, all.blocks[4..8].to_vec());
    assert_eq!(part.blocks[0].prev_hash, all.blocks[3].hash);
    let empty = s.public_notes_range(5, 5).unwrap();
    assert!(empty.blocks.is_empty() && empty.tip_height == 10, "an empty range is the tip read");
    assert!(s.public_notes_range(50, 60).unwrap().blocks.is_empty(), "above the tip nothing is served, and it is not an error");
}

/// ⛔ I-10: exactly `MAX_PUBLIC_NOTE_RANGE` blocks are served; one more is refused with its own error, checked BEFORE the range is clamped
/// to the chain (a far-above-the-tip range is refused the same way) and before the chain is looked at (a state with no genesis refuses
/// the wide range as too wide, not as uninitialised).
#[test]
fn the_cap_is_served_and_the_cap_plus_one_is_refused_before_the_range_is_clamped() {
    let fresh = mem_state(ModelCheck::default());
    for (start, end) in [(0, MAX_PUBLIC_NOTE_RANGE + 1), (0, u64::MAX), (7, 7 + MAX_PUBLIC_NOTE_RANGE + 1), (u64::MAX - 300, u64::MAX)] {
        match fresh.public_notes_range(start, end) {
            Err(AgcStateError::PublicNotesRange { requested, max }) => {
                assert_eq!((requested, max), (end - start, MAX_PUBLIC_NOTE_RANGE), "({start}, {end})")
            },
            other => panic!("({start}, {end}): expected the range refusal, got {other:?}"),
        }
    }
    assert!(matches!(fresh.public_notes_range(0, MAX_PUBLIC_NOTE_RANGE), Err(AgcStateError::NotInitialised)), "at the cap it is the chain that is asked");

    let (s, _) = chain(3, 300);
    let at_cap = s.public_notes_range(0, MAX_PUBLIC_NOTE_RANGE).unwrap();
    assert_eq!(at_cap.blocks.len(), 4, "exactly the cap is served (clamped to the tip)");
    assert!(s.public_notes_range(1_000, 1_000 + MAX_PUBLIC_NOTE_RANGE).unwrap().blocks.is_empty());
    assert!(matches!(
        s.public_notes_range(1_000, 1_000 + MAX_PUBLIC_NOTE_RANGE + 1),
        Err(AgcStateError::PublicNotesRange { .. })
    ), "a range far above the tip is refused for its width, not served empty");
}

/// A rewind removes what it rewinds: the blocks above the new tip are not served, the leaf spans below are unchanged, and a branch
/// applied after it is served as the NEW blocks (the record is rewritten, not stale).
#[test]
fn a_rewind_unserves_the_rewound_blocks_and_a_new_branch_is_served_as_itself() {
    let (mut s, _) = chain(8, 400);
    let before = s.public_notes_range(0, 100).unwrap();
    s.rewind_to(4).unwrap();
    let after = s.public_notes_range(0, 100).unwrap();
    assert_eq!((after.tip_height, after.blocks.len()), (4, 5));
    assert_eq!(after.blocks, before.blocks[..5].to_vec(), "the blocks below the fork are exactly as they were");
    // A different branch from height 4: different coinbase keys, so different openings at the same leaf indices.
    extend(&mut s, 4, 900);
    let fork = s.public_notes_range(0, 100).unwrap();
    assert_eq!(fork.tip_height, 8);
    assert_eq!(fork.blocks[..5].to_vec(), before.blocks[..5].to_vec());
    assert_ne!(fork.blocks[6].hash, before.blocks[6].hash);
    let (old, new) = (&before.blocks[6].notes[0], &fork.blocks[6].notes[0]);
    assert_eq!(old.leaf_index, new.leaf_index, "the same position in the tree");
    assert_eq!(s.notes().unwrap().commitment(new.leaf_index).unwrap(), Some(new.opening.commitment), "and the leaf is the new branch's");
}

/// The driver's read is the state's, and its own cap check fires before the host thread is asked.
#[test]
fn the_driver_serves_the_same_read_and_refuses_the_cap_plus_one_with_its_own_reason() {
    let blocks = {
        let mut twin = started(ModelCheck::default());
        extend(&mut twin, 6, 500).iter().map(|b| b.to_bytes().unwrap()).collect::<Vec<_>>()
    };
    let dir = tempfile::tempdir().unwrap();
    let h = ChainModelHost::start(NET, rules(), dir.path(), LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).expect("start");
    assert!(matches!(h.public_notes(0, 1), Err(DriverError::Unavailable(_))), "no genesis yet: retryable, not a fault");
    h.apply_genesis().unwrap();
    for b in &blocks {
        h.apply_block_bytes(b.clone()).unwrap();
    }
    let r = h.public_notes(0, MAX_PUBLIC_NOTE_RANGE).unwrap();
    assert_eq!((r.tip_height, r.blocks.len()), (6, 7));
    let coinbase_blocks: Vec<_> = r.blocks.iter().filter(|b| !b.notes.is_empty()).map(|b| b.height).collect();
    assert_eq!(coinbase_blocks, vec![3, 4, 5, 6]);
    let n = &r.blocks[3].notes[0];
    assert_eq!((n.leaf_index, n.stamp), (1, 0), "leaf 0 is the network's first leaf (Story 16.38)");
    match h.public_notes(0, MAX_PUBLIC_NOTE_RANGE + 1) {
        Err(DriverError::Model(why)) => assert!(why.to_string().contains(&MAX_PUBLIC_NOTE_RANGE.to_string()), "{why}"),
        other => panic!("expected the range refusal, got {other:?}"),
    }
}

/// ⭐ **One block with EVERYTHING**: the matured coinbase, two real payments (two output leaves each), a Foundation payment and a stage
/// release. Every served public note's `leaf_index` must be `first_index` plus the leaves before it in consensus order (matured coinbase,
/// then each payment's recipient and change, then the Foundation's in `seq` order, then the releases), and its opening's commitment must be
/// the tree's leaf at that index.
#[test]
fn a_block_with_payments_a_foundation_payment_and_a_release_serves_each_note_at_its_own_leaf() {
    use crate::blocks::agc_block::{signed_sync, StageAction};
    use phase1_math::COIN;
    let fkeys = super::foundation_payment::keys(1);
    let _guard = super::foundation_payment::install(&fkeys, 1);
    let dir = tempfile::tempdir().unwrap();
    let mut s = super::awards::awardable_epoch_1(dir.path(), COIN, 500 * COIN);
    let key = &super::awards::signer().0;
    let payee = from_u64(0x5151);
    let (award, k, c) = super::awards::chained_award(&mut s, 31, 10 * COIN, key, 6);
    let a = build(&mut s, Build::new(Vec::new(), 77).with_items(vec![award], vec![]));
    s.apply_block(&a).unwrap();
    let mut sync = Build::new(Vec::new(), 78);
    sync.stage_actions = vec![signed_sync(&crate::chain_storage::chain_binding::test_genesis(), c, &k[1], payee)];
    let sb = build(&mut s, sync);
    s.apply_block(&sb).unwrap();

    // The block: two payments, a release, a Foundation payment (one a block since Story 17.16).
    let root = root_now(&s);
    let payments = vec![payment(1, root), payment(2, root)];
    let fps = [
        super::foundation_payment::pay(0, 4_000 * COIN as u64, b"first purpose", &[(0, &fkeys[0])]),
    ];
    let body = AgcBlockBody { #[cfg(feature = "test-list7")] test_seventh: Vec::new(),
        coinbase: Some(CoinbaseOutput::new(small(79), tag(79)).unwrap()),
        payments,
        awards: Vec::new(),
        cancels: Vec::new(),
        stage_actions: vec![StageAction::Release { c, k_i: k[2], bps: 2500 }],
        foundation_payments: fps.to_vec(),
        term_items: Vec::new(),
        two_input_payments: Vec::new(),
    };
    let preview = s.preview_body(&body, 1_000).expect("preview");
    let mut header = header_for(&s, preview.note_root, preview.body_root);
    mine(&mut header, false);
    let block = AgcBlock { header, body };
    let first = s.notes().unwrap().next_index();
    let applied = s.apply_block(&block).expect("a valid block");
    // matured coinbase + 2 x 2 payment leaves + 1 Foundation note + 1 release.
    assert_eq!(applied.leaves_appended, 1 + 4 + 1 + 1);

    let read = s.public_notes_range(applied.height, applied.height + 1).unwrap();
    let b = read.blocks[0].clone();
    assert_eq!((b.first_index, b.output_count), (first, 7));
    // Story 8.7d (D-206): the Foundation's payments are the block's LAST effect, so their notes come after the release's.
    let expect = [(0u64, "coinbase"), (5, "release"), (6, "foundation 0")];
    assert_eq!(b.notes.len(), expect.len(), "the public notes, and not the payments' encrypted outputs");
    for (n, (offset, what)) in b.notes.iter().zip(expect) {
        assert_eq!(n.leaf_index, first + offset, "{what}: first_index plus the leaves before it");
        assert_eq!(s.notes().unwrap().commitment(n.leaf_index).unwrap(), Some(n.opening.commitment), "{what}: the tree's leaf");
    }
    assert_eq!((b.notes[2].opening.pk, b.notes[2].opening.amount), (fps[0].pk, fps[0].amount));
    assert_eq!((b.notes[1].opening.pk, u128::from(b.notes[1].opening.amount)), (payee, 10 * COIN * 2500 / 10_000));
    // The payments' own leaves sit between them and are NOT served as public.
    assert_eq!(s.notes().unwrap().commitment(first + 1).unwrap(), Some(block.body.payments[0].out0));
    assert_eq!(s.notes().unwrap().commitment(first + 4).unwrap(), Some(block.body.payments[1].out1));
}

/// ⭐ **A release note is born at age 0 (D-13, D-127 §1).** A city holds no coins, so the note a stage release creates carries no old
/// stamp: its `stamp` MUST be the epoch of the block that releases it, and that epoch is NOT 0 here (`awardable_epoch_1`), so a note
/// wrongly stamped 0 (or with the award's epoch) fails. Its commitment must also be the tree's leaf, rebuilt with that stamp.
#[test]
fn a_release_note_is_stamped_with_the_epoch_of_the_block_that_releases_it() {
    use crate::blocks::agc_block::{signed_sync, StageAction};
    use phase1_math::COIN;
    let dir = tempfile::tempdir().unwrap();
    let mut s = super::awards::awardable_epoch_1(dir.path(), COIN, 500 * COIN);
    let key = &super::awards::signer().0;
    let payee = from_u64(0x5152);
    let (award, k, c) = super::awards::chained_award(&mut s, 32, 10 * COIN, key, 6);
    let a = build(&mut s, Build::new(Vec::new(), 81).with_items(vec![award], vec![]));
    s.apply_block(&a).unwrap();
    let mut sync = Build::new(Vec::new(), 82);
    sync.stage_actions = vec![signed_sync(&crate::chain_storage::chain_binding::test_genesis(), c, &k[1], payee)];
    let sb = build(&mut s, sync);
    s.apply_block(&sb).unwrap();

    let mut rel = Build::new(Vec::new(), 83);
    rel.stage_actions = vec![StageAction::Release { c, k_i: k[2], bps: 2500 }];
    let block = build(&mut s, rel);
    let applied = s.apply_block(&block).expect("a valid release block");

    let expected_epoch = phase1_math::epoch_at_height_in(applied.height, s.blocks_per_epoch());
    assert!(expected_epoch > 0, "the test must run past epoch 0 or it proves nothing");
    let read = s.public_notes_range(applied.height, applied.height + 1).unwrap();
    let release = read.blocks[0]
        .notes
        .iter()
        .find(|n| n.opening.pk == payee)
        .expect("the release note is served");
    assert_eq!(release.opening.stamp, expected_epoch, "stamped with the releasing block's epoch: age 0 when born");
    let rebuilt = s
        .hasher
        .sponge(&[
            tag_of(TAG_NOTE_ASCII),
            release.opening.pk,
            from_u64(release.opening.amount),
            release.opening.r,
            from_u64(u64::from(expected_epoch)),
        ])
        .unwrap();
    assert_eq!(rebuilt, release.opening.commitment, "the commitment is built with that stamp");
}
