// Copyright 2026. The AggoraCoin Project
//
// Story 16.4: **the legitimate note-pool total is audited at every height, across a reorg.** `audit::audit_note_pool` folds the blocks into the total
// `phase1_math::note_pool` defines and checks the state's records against it; `audit::note_pool_from_block_dir` reproduces the same totals from block files
// alone. ⛔ Offline: nothing on the block path calls either, so these tests run the audit AFTER each applied block, from outside.
//
// ⭐ **The reference is independent of the fold.** The `Ledger` below is built ONLY from `phase1_math` and the numbers each test put in the block it built (the
// fees, the `owed`, the amounts, the awards' totals and `bps`): never from `AppliedBlock`, a `ChainRecord` or the fold. The one thing it takes from the state's
// width windows is a PRECONDITION, asserted before every block: the effective median is still the 27,230 B floor (a handful of small blocks and one 39 kB one
// cannot move a median over a prefilled window), so the ledger's `M` is that literal.
//   cd node && cargo test --release -p tari_core --lib story_16_4 -- --test-threads=1
use std::collections::BTreeMap;

use super::{super::foundation_payment as fp, *};
use crate::{
    blocks::agc_block::{signed_sync, StageAction},
    chain_storage::{
        agc_block_store::KeptBlockStore,
        agc_state::audit::{audit_note_pool, note_pool_from_block_dir, re_add_note_pool, AuditError, PoolTotals, POOL_CSV_HEADER},
        foundation::{
            term::{build_chunks, empty_root, TermDecisionChunk, TermDecisionSeal, TermEntry, TermItem},
            FoundationPayment,
            TestSignerSetGuard,
        },
        kv::open_chain_state_env,
    },
    validation::payment::TwoInputPayment,
};

/// What a test put in one block, as numbers it chose itself.
#[derive(Clone, Default)]
struct Put {
    /// `Σ fee` and `Σ owed` over BOTH payment lists.
    payment_fees: u128,
    owed: u128,
    foundation_amount: u128,
    foundation_fee: u128,
    /// `(C, total)` of each award the block registers.
    awards: Vec<([u8; 32], u128)>,
    /// `(C, bps)` of each release.
    releases: Vec<([u8; 32], u16)>,
    /// The fees of the awards, syncs, cancellations and term items: they reach the coinbase and no note.
    item_fees: u128,
}

impl Put {
    fn payments(ps: &[PaymentTransaction], two: &[TwoInputPayment]) -> Put {
        Put {
            payment_fees: ps.iter().map(|p| u128::from(p.fee)).sum::<u128>() + two.iter().map(|p| u128::from(p.fee)).sum::<u128>(),
            owed: ps.iter().map(|p| u128::from(p.owed)).sum::<u128>()
                + two.iter().map(|p| u128::from(p.owed_a) + u128::from(p.owed_b)).sum::<u128>(),
            ..Put::default()
        }
    }
}

/// The reference: the note pool re-derived from `phase1_math` and `Put`s alone.
#[derive(Clone, Default)]
struct Ledger {
    generated: u128,
    pool: u128,
    coinbases: Vec<u128>,
    awards: BTreeMap<[u8; 32], phase1_math::Award>,
    totals: Vec<(u64, u128, u128, u128)>,
}

impl Ledger {
    fn push(&mut self, put: &Put, weight: u128) {
        let reward = phase1_math::block_reward(self.generated);
        let fees = put.payment_fees + put.item_fees + put.foundation_fee;
        let coinbase = phase1_math::coinbase_with_width_penalty(reward, fees, weight, phase1_math::MEDIAN_FLOOR_BYTES).expect("fees cover the penalty");
        for (c, total) in &put.awards {
            self.awards.insert(*c, phase1_math::Award::new(*total, u32::MAX));
        }
        let mut release_notes = 0u128;
        for (c, bps) in &put.releases {
            release_notes += self.awards.get_mut(c).expect("registered").advance(*bps, 0).expect("a legal release");
        }
        let flows = phase1_math::note_pool::BlockFlows {
            coinbase,
            foundation_notes: put.foundation_amount,
            release_notes,
            payment_fees: put.payment_fees,
            owed: put.owed,
        };
        self.pool = phase1_math::note_pool::pool_after(self.pool, &flows).expect("no underflow");
        self.generated += reward;
        self.coinbases.push(coinbase);
        let immature: u128 = self.coinbases.iter().rev().take(M as usize).sum();
        let in_tree = phase1_math::note_pool::in_tree(self.pool, immature).expect("in tree");
        self.totals.push((self.coinbases.len() as u64, self.generated, self.pool, in_tree));
    }

    fn csv(&self) -> String {
        let mut out = format!("{POOL_CSV_HEADER}\n");
        for (h, g, p, t) in &self.totals {
            out.push_str(&format!("{h},{g},{p},{t}\n"));
        }
        out
    }
}

fn assert_equals_ledger(what: &str, audited: &[PoolTotals], ledger: &Ledger) {
    let got: Vec<(u64, u128, u128, u128)> = audited.iter().map(|t| (t.height, t.generated, t.pool, t.in_tree)).collect();
    assert_eq!(got, ledger.totals, "{what}: the audited totals are the reference ledger's at every height");
}

/// The chain under test: a state, every block applied, the reference ledger and the Foundation's signing key.
struct Rig {
    s: AgcChainState<ModelCheck>,
    blocks: Vec<AgcBlock>,
    ledger: Ledger,
    keys: Vec<crate::chain_storage::authority_sig::test_keys::TestKey>,
    dir: tempfile::TempDir,
    _guard: TestSignerSetGuard,
    /// Run `audit_note_pool` after every applied block.
    audit_each: bool,
    fp_seq: u64,
}

impl Rig {
    /// Applies `block`, books what the test put in it, and (if asked) audits the whole chain so far against the ledger.
    fn apply(&mut self, block: AgcBlock, put: Put) {
        assert_eq!(
            self.s.widths().unwrap().effective_median().unwrap(),
            phase1_math::MEDIAN_FLOOR_BYTES,
            "the ledger's precondition: the effective median is still the floor"
        );
        self.s.apply_block(&block).expect("a valid block");
        self.ledger.push(&put, block.fee_weight().unwrap() as u128);
        self.blocks.push(block);
        if self.audit_each {
            let audited = audit_note_pool(&self.s, self.blocks.iter()).expect("the state agrees with the blocks");
            assert_equals_ledger(&format!("height {}", self.blocks.len()), &audited, &self.ledger);
        }
    }

    fn empty(&mut self, seed: u64) {
        let b = build(&mut self.s, Build::new(Vec::new(), seed));
        self.apply(b, Put::default());
    }

    fn pay_block(&mut self, seed: u64, ps: Vec<PaymentTransaction>, two: Vec<TwoInputPayment>) {
        let put = Put::payments(&ps, &two);
        let b = build(&mut self.s, Build::new(ps, seed).with_two_input(two));
        self.apply(b, put);
    }

    fn foundation_block(&mut self, seed: u64, amount: u64) {
        let p: FoundationPayment = fp::pay(self.fp_seq, amount, b"Lagos translation of the wallet guide", &fp::one(&self.keys[0]));
        self.fp_seq += 1;
        let put = Put { foundation_amount: u128::from(p.amount), foundation_fee: u128::from(p.fee), ..Put::default() };
        let b = fp::build_fp(&mut self.s, std::slice::from_ref(&p), seed);
        self.apply(b, put);
    }

    fn root(&self) -> crate::chain_storage::poseidon2::Field {
        root_now(&self.s)
    }
}

/// Term-decision helpers (the shapes of `story_10_2`'s, which are private to it): a seal over `n` rate entries for the first boundary, signed for THIS
/// chain by the Foundation's key, and its chunks.
const TERM_BOUNDARY: u32 = 300;

fn term_decision(k: &crate::chain_storage::authority_sig::test_keys::TestKey, n: u32) -> (TermDecisionSeal, Vec<TermDecisionChunk>) {
    let roster = crate::chain_storage::city_counters::Roster::frozen().expect("the frozen roster");
    let es: Vec<TermEntry> = (0..n)
        .map(|city| TermEntry::Rate { city, amount: u64::try_from(roster.get(city).expect("a roster city").genesis_rate()).unwrap() - 1 })
        .collect();
    let (chunks, root) = build_chunks(TERM_BOUNDARY, 1, &es).unwrap();
    let mut seal = TermDecisionSeal {
        boundary_epoch: TERM_BOUNDARY,
        revision: 1,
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

/// A block over the tip carrying `term` as its fifth list (judged by the preview), mined.
fn term_block(s: &mut AgcChainState<ModelCheck>, term: Vec<TermItem>, seed: u64) -> AgcBlock {
    let body = AgcBlockBody { coinbase: Some(CoinbaseOutput::new(small(seed), tag(seed)).expect("canonical pk")), term_items: term, ..Default::default() };
    let preview = s.preview_body(&body, 1_000).expect("preview");
    let mut header = header_for(s, preview.note_root, preview.body_root);
    mine(&mut header, false);
    AgcBlock { header, body }
}

/// The chain every test here shares (heights 1 to 28 on LocalNet's 10-block epoch and maturity 2): twelve empty blocks (epoch 1 begins), then one-input
/// payments with `owed`, a block with a one-input AND a two-input payment (both `owed` non-zero), a wide block of 50 payments (`P > 0`), a Foundation
/// payment, an award, its sync and a release, the epoch boundary at height 20 across an empty block, a second release, then more payments and empty blocks.
fn canonical(audit_each: bool) -> Rig {
    let keys = fp::keys(1);
    let guard = fp::install(&keys, 1);
    let dir = tempfile::tempdir().unwrap();
    // `awardable_epoch_1`'s body, with its twelve blocks KEPT.
    let mut s = reopen(dir.path());
    s.apply_genesis().unwrap();
    let prefix = extend(&mut s, 12, 10);
    assert_eq!(phase1_math::epoch_at_height_in(12, s.blocks_per_epoch()), 1);
    drop(s);
    let mut s = edit_row(dir.path(), &[(0, COIN), (64, 500 * COIN), (80, 0)]);
    arm(&mut s);
    relax_first_release(&mut s);
    let mut ledger = Ledger::default();
    for b in &prefix {
        ledger.push(&Put::default(), b.fee_weight().unwrap() as u128);
    }
    let mut rig = Rig { s, blocks: prefix, ledger, keys, dir, _guard: guard, audit_each, fp_seq: 0 };
    if audit_each {
        let audited = audit_note_pool(&rig.s, rig.blocks.iter()).expect("twelve empty blocks");
        assert_equals_ledger("the empty prefix", &audited, &rig.ledger);
    }

    // 13: one-input payments owing to two cities.
    let root = rig.root();
    rig.pay_block(30, vec![owing(1, root, 3, 1_000), owing(2, root, 4, 2_500_000)], vec![]);
    // 14: a one-input and a two-input payment, BOTH tuples of the second non-zero.
    let root = rig.root();
    let two = TwoInputPayment { city_a: 0, owed_a: 11_000, city_b: 1, owed_b: 13_000, ..two_input(1, root) };
    rig.pay_block(31, vec![owing(3, root, 3, 77)], vec![two]);
    // 15: a wide block of 50 payments: above the median, so P > 0 burns from its fees and is in no total.
    let root = rig.root();
    let wide: Vec<_> = (0..50).map(|i| owing(100 + i, root, 3 + (i % 2) as u32, 10 + i)).collect();
    let b = build(&mut rig.s, Build::new(wide.clone(), 32));
    let w = b.fee_weight().unwrap() as u128;
    assert!(w > phase1_math::MEDIAN_FLOOR_BYTES, "the wide block is wider than the median ({w})");
    assert!(phase1_math::width_penalty(w, phase1_math::MEDIAN_FLOOR_BYTES) > 0, "P > 0");
    rig.apply(b, Put::payments(&wide, &[]));
    // 16: a Foundation payment.
    rig.foundation_block(33, 4_000 * COIN as u64);
    // 17 to 19: an award, its sync, a release (2,500 bps of a total that does not divide evenly).
    let total = 10 * COIN + 7;
    let (award, k, c) = chained_award(&mut rig.s, 21, total, &signer().0, 6);
    let award_fee = item_fee(&award);
    let award_for_cancel = award.clone();
    let b = build(&mut rig.s, Build::new(Vec::new(), 34).with_items(vec![award], vec![]));
    rig.apply(b, Put { awards: vec![(c, total)], item_fees: award_fee, ..Put::default() });
    let payee = crate::chain_storage::poseidon2::from_u64(0x9a9a);
    let sync = signed_sync(&crate::chain_storage::chain_binding::test_genesis(), c, &k[1], payee);
    let sync_fee = item_fee(&sync);
    let b = stage_block(&mut rig.s, vec![sync], 35, false);
    rig.apply(b, Put { item_fees: sync_fee, ..Put::default() });
    let release = StageAction::Release { c, k_i: k[2], bps: 2500 };
    let fee = item_fee(&release);
    let b = stage_block(&mut rig.s, vec![release], 36, false);
    rig.apply(b, Put { releases: vec![(c, 2500)], item_fees: fee, ..Put::default() });
    // 20: an empty block ON the epoch boundary: the Foundation's decay and spill move its balance and no pool total.
    let before = fp::balance(&rig.s);
    rig.empty(37);
    assert_eq!(rig.blocks.len(), 20);
    assert_ne!(fp::balance(&rig.s), before, "the boundary moved the Foundation's balance");
    let (&(_, _, p19, _), &(_, _, p20, _)) = (&rig.ledger.totals[18], &rig.ledger.totals[19]);
    assert_eq!(p20 - p19, rig.ledger.coinbases[19], "the boundary block's step is its own coinbase and nothing of the Foundation's");
    // 21: the second release (5,000 bps cumulative: `due` is from the total, minus what was released).
    let release = StageAction::Release { c, k_i: k[3], bps: 5000 };
    let fee = item_fee(&release);
    let b = stage_block(&mut rig.s, vec![release], 38, false);
    rig.apply(b, Put { releases: vec![(c, 5000)], item_fees: fee, ..Put::default() });
    rig.empty(39);
    let root = rig.root();
    rig.pay_block(40, vec![owing(200, root, 4, 123_456), owing(201, root, 3, 9)], vec![]);
    rig.empty(41);
    rig.empty(42);
    assert_eq!(rig.blocks.len(), 25);
    // 26: a CANCELLATION of the award (its remainder disencumbers; its fee reaches the coinbase and is in no note).
    let cancel = cancel_of(&award_for_cancel, &signer().0);
    let cancel_fee = item_fee(&cancel);
    let b = build(&mut rig.s, Build::new(Vec::new(), 43).with_items(vec![], vec![cancel]));
    rig.apply(b, Put { item_fees: cancel_fee, ..Put::default() });
    // 27 and 28: the Foundation's term decision: a seal, then two chunks (the Foundation's balance pays each item's per-byte fee; it reaches the
    // coinbase and creates no note).
    let (seal, chunks) = term_decision(&rig.keys[0], 700);
    assert!(chunks.len() >= 2, "{} chunks", chunks.len());
    let items = vec![TermItem::Seal(seal)];
    let fees: u128 = items.iter().map(item_fee).sum();
    let b = term_block(&mut rig.s, items, 44);
    rig.apply(b, Put { item_fees: fees, ..Put::default() });
    let items: Vec<TermItem> = chunks.iter().take(phase1_math::TERM_CHUNKS_PER_BLOCK).cloned().map(TermItem::Chunk).collect();
    let fees: u128 = items.iter().map(item_fee).sum();
    let b = term_block(&mut rig.s, items, 45);
    rig.apply(b, Put { item_fees: fees, ..Put::default() });
    assert_eq!(rig.blocks.len(), 28);
    rig
}

/// ⭐ **The audited totals equal the reference ledger at EVERY height** (after every applied block: one-input payments, a two-input payment's two `owed`, a
/// wide block, a Foundation payment, an award with a sync and two releases, an epoch boundary), **and across a reorg**: above the fork they are the new
/// branch's, at and below it they are unchanged.
#[test]
fn story_16_4_the_pool_total_equals_the_reference_at_every_height_across_an_epoch_boundary_and_a_reorg() {
    let mut rig = canonical(true);
    let main_totals = audit_note_pool(&rig.s, rig.blocks.iter()).unwrap();
    assert_equals_ledger("the canonical chain", &main_totals, &rig.ledger);
    let last = rig.ledger.totals.last().unwrap();
    println!("story 16.4: totals at the tip (height {}): generated {}, pool {}, in_tree {}", last.0, last.1, last.2, last.3);
    // Two payments, two Foundation notes and two releases were counted: the total is not the coinbases alone.
    let coinbases: u128 = rig.ledger.coinbases.iter().sum();
    assert_ne!(last.2, coinbases, "payments, notes and releases moved the total");
    assert!(last.3 < last.2, "two coinbases are not yet in the tree");

    // The files-and-expected-CSV hand-off for the tool's end-to-end diff (Verification), written only when asked.
    if let Ok(dir) = std::env::var("STORY_16_4_BLOCKS_DIR") {
        let mut store = KeptBlockStore::in_directory(&dir).unwrap();
        for b in &rig.blocks {
            store.put(b.header.height, &b.to_bytes().unwrap()).unwrap();
        }
        std::fs::write(std::path::Path::new(&dir).join("expected.csv"), rig.ledger.csv()).unwrap();
    }

    // ---- the reorg ---------------------------------------------------------------------------------------------------------
    let fork = rig.blocks.len() as u64;
    let prefix_ledger = rig.ledger.clone();
    // Branch A (applied, then rewound): a payment and a Foundation payment.
    let root = rig.root();
    rig.pay_block(60, vec![owing(300, root, 3, 4_000)], vec![]);
    rig.foundation_block(61, 7 * COIN as u64);
    let ledger_a = rig.ledger.clone();
    let branch_a: Vec<AgcBlock> = rig.blocks[fork as usize..].to_vec();
    let on_a = audit_note_pool(&rig.s, rig.blocks.iter()).unwrap();
    assert_equals_ledger("branch A", &on_a, &ledger_a);
    // Branch B, built on the same state at the fork: other payments, one two-input.
    rig.s.rewind_to(fork).unwrap();
    rig.blocks.truncate(fork as usize);
    rig.ledger = prefix_ledger.clone();
    let root = rig.root();
    let two = TwoInputPayment { city_a: 2, owed_a: 5, city_b: 6, owed_b: 6, ..two_input(2, root) };
    let b1 = build(&mut rig.s, Build::new(vec![owing(400, root, 4, 500), owing(401, root, 3, 600)], 70).with_two_input(vec![two.clone()]));
    let put1 = Put::payments(&[owing(400, root, 4, 500), owing(401, root, 3, 600)], &[two]);
    rig.s.apply_block(&b1).unwrap();
    let root = rig.root();
    let b2 = build(&mut rig.s, Build::new(vec![owing(402, root, 3, 1)], 71));
    let put2 = Put::payments(&[owing(402, root, 3, 1)], &[]);
    let (w1, w2) = (b1.fee_weight().unwrap() as u128, b2.fee_weight().unwrap() as u128);
    let mut ledger_b = prefix_ledger.clone();
    ledger_b.push(&put1, w1);
    ledger_b.push(&put2, w2);
    let branch_b = vec![b1, b2];
    // Back to the fork, re-apply A, then reorg A -> B.
    rig.s.rewind_to(fork).unwrap();
    for b in &branch_a {
        rig.s.apply_block(b).unwrap();
    }
    reorg_in_tests(&mut rig.s, fork, &branch_b).expect("the heavier-by-fiat branch B replaces A");
    let mut chain: Vec<AgcBlock> = rig.blocks[..fork as usize].to_vec();
    chain.extend(branch_b.iter().cloned());
    let on_b = audit_note_pool(&rig.s, chain.iter()).expect("the state agrees with branch B");
    assert_equals_ledger("branch B", &on_b, &ledger_b);
    assert_eq!(on_b[..fork as usize], main_totals[..], "the totals at or below the fork are unchanged");
    let tuples = |t: &[PoolTotals]| t.iter().map(|x| (x.height, x.generated, x.pool, x.in_tree)).collect::<Vec<_>>();
    assert_eq!(tuples(&on_b[fork as usize..]), ledger_b.totals[fork as usize..], "above the fork they are branch B's ledger's");
    assert_ne!(ledger_b.totals[fork as usize..], ledger_a.totals[fork as usize..], "and the two branches' ledgers differ there, so the check can tell them apart");
    assert_ne!(tuples(&on_b[fork as usize..]), tuples(&on_a[fork as usize..]), "branch A's totals are not the state's now");
    // The old branch is no longer the chain: the common prefix plus branch A is a list of FULL length whose last block is not the tip.
    let mut stale: Vec<AgcBlock> = rig.blocks[..fork as usize].to_vec();
    stale.extend(branch_a.iter().cloned());
    assert_eq!(stale.len(), chain.len(), "full length: only the last block can refuse it");
    assert!(
        matches!(audit_note_pool(&rig.s, stale.iter()), Err(AuditError::NotTheChain(m)) if m.contains("the last block is not the tip")),
        "branch A is no longer this state's chain"
    );
}

/// A forged amount in a stored `ChainRecord` is named at the height where the totals part, and the fold over the blocks does not move.
#[test]
fn story_16_4_a_forged_amount_in_the_state_is_named_at_the_height_where_the_totals_part() {
    let keys = fp::keys(1);
    let _guard = fp::install(&keys, 1);
    let dir = tempfile::tempdir().unwrap();
    let blocks = {
        let mut s = reopen(dir.path());
        s.apply_genesis().unwrap();
        let mut blocks = Vec::new();
        // Height 1: a Foundation payment. Heights 2 to 6: coinbases, so height 3's has matured (M = 2) by the tip.
        let p = fp::pay(0, 5 * COIN as u64, b"a purpose", &fp::one(&keys[0]));
        let b = fp::build_fp(&mut s, std::slice::from_ref(&p), 10);
        s.apply_block(&b).unwrap();
        blocks.push(b);
        blocks.extend(extend(&mut s, 5, 20));
        audit_note_pool(&s, blocks.iter()).expect("honest state, honest blocks");
        blocks
    };
    let genesis = get_agc_genesis_block(NET).hash_for_network(NET);
    let honest = re_add_note_pool(NET, genesis, M, blocks.iter()).unwrap();
    let (h1, h2) = (1u64, 3u64);
    let edit = |height: u64, f: &dyn Fn(&mut ChainRecord)| {
        let mut env = open_chain_state_env(dir.path(), LMDBConfig::default()).unwrap();
        let key = height.to_be_bytes();
        let mut rec: ChainRecord = bincode::deserialize(&env.chain.get(&key).unwrap().unwrap()).unwrap();
        f(&mut rec);
        env.chain.put(&key, &bincode::serialize(&rec).unwrap()).unwrap();
    };

    // The coinbase amount at h2, plus one.
    edit(h2, &|r| r.coinbase.as_mut().unwrap().amount += 1);
    let s = reopen(dir.path());
    match audit_note_pool(&s, blocks.iter()) {
        Err(AuditError::PoolTotalsPart { height, what, re_derived, recorded, .. }) => {
            assert_eq!((height, what), (h2, "coinbase"));
            assert_eq!(recorded, re_derived + 1);
        },
        other => panic!("expected the forged coinbase at height {h2}, got {other:?}"),
    }
    assert_eq!(re_add_note_pool(NET, genesis, M, blocks.iter()).unwrap(), honest, "the fold over the blocks is unchanged by the forgery");
    drop(s);

    // The Foundation note's amount at h1, plus one: the LOWEST forged height is now named, and it is a public note.
    edit(h1, &|r| r.public_notes[0].opening.amount += 1);
    let s = reopen(dir.path());
    match audit_note_pool(&s, blocks.iter()) {
        Err(AuditError::PoolTotalsPart { height, what, .. }) => assert_eq!((height, what), (h1, "public notes")),
        other => panic!("expected the forged public note at height {h1}, got {other:?}"),
    }
    assert_eq!(re_add_note_pool(NET, genesis, M, blocks.iter()).unwrap(), honest, "still unchanged");
    drop(s);

    // A forged running total (`generated_after`) at height 5 is named by "reward" (a state never forged below it).
    edit(h1, &|r| r.public_notes[0].opening.amount -= 1);
    edit(h2, &|r| r.coinbase.as_mut().unwrap().amount -= 1);
    edit(5, &|r| r.generated_after += 1);
    let s = reopen(dir.path());
    match audit_note_pool(&s, blocks.iter()) {
        Err(AuditError::PoolTotalsPart { height, what, .. }) => assert_eq!((height, what), (5, "reward")),
        other => panic!("expected the forged running total at height 5, got {other:?}"),
    }
    assert_eq!(re_add_note_pool(NET, genesis, M, blocks.iter()).unwrap(), honest, "still unchanged");
}

/// Blocks that are not the chain are refused, never totalled; an underflow is named, never saturated.
#[test]
fn story_16_4_blocks_that_are_not_the_chain_are_refused_not_totalled() {
    let rig = canonical(false);
    let genesis = get_agc_genesis_block(NET).hash_for_network(NET);
    let honest = re_add_note_pool(NET, genesis, M, rig.blocks.iter()).expect("the real chain");
    assert_eq!(honest.len(), 28);
    let refused = |blocks: &[AgcBlock], needle: &str| {
        for err in [
            re_add_note_pool(NET, genesis, M, blocks.iter()).expect_err("not the chain"),
            audit_note_pool(&rig.s, blocks.iter()).expect_err("not the chain"),
        ] {
            assert!(matches!(&err, AuditError::NotTheChain(m) if m.contains(needle)), "wanted '{needle}', got: {err}");
        }
    };
    // An edited `fee` under a genuine header: the body is not the one the header commits to.
    let mut edited = rig.blocks.clone();
    edited[12].body.payments[0].fee += 1;
    for err in [
        re_add_note_pool(NET, genesis, M, edited.iter()).expect_err("an edited fee"),
        audit_note_pool(&rig.s, edited.iter()).expect_err("an edited fee"),
    ] {
        assert!(matches!(&err, AuditError::NotTheChain(m) if m.contains("block 13's body")), "{err}");
    }
    // A broken link.
    let mut broken = rig.blocks.clone();
    broken[5].header.prev_hash = FixedHash::from([9u8; 32]);
    refused(&broken, "block 6 does not link");
    // A gap: one block missing in the middle.
    let mut gap = rig.blocks.clone();
    gap.remove(7);
    for err in [re_add_note_pool(NET, genesis, M, gap.iter()).expect_err("a gap")] {
        assert!(matches!(&err, AuditError::NotTheChain(m) if m.contains("the block given for height 8 is at height 9")), "{err}");
    }
    assert!(matches!(audit_note_pool(&rig.s, gap.iter()), Err(AuditError::NotTheChain(m)) if m.contains("the tip is at height")));
    // The last block is not the tip: the same heights, the tip block swapped for a block of another chain.
    let mut other = rig.blocks.clone();
    let mut last = other.pop().unwrap();
    last.header.nonce += 1;
    other.push(last);
    assert!(matches!(audit_note_pool(&rig.s, other.iter()), Err(AuditError::NotTheChain(m)) if m.contains("the last block is not the tip")));

    // An underflow, driven through the fold: a one-block chain whose payment owes more than the whole pool (the body root re-bound, so the
    // block IS the chain's, and only the arithmetic refuses it).
    let mut counterfeit = rig.blocks[0].clone();
    counterfeit.body.payments.push(owing(900, small(1), 3, u64::MAX / 2));
    counterfeit.header.body_root = counterfeit.body.body_root_for_network(NET, 0).unwrap();
    assert!(matches!(
        re_add_note_pool(NET, genesis, M, std::iter::once(&counterfeit)),
        Err(AuditError::PoolUnderflow { height: 1 })
    ));
    // The fold's own refusals (Story 16.4 review): each is a one-block chain with its body root re-bound, so only the fold's rule can refuse it. Deleting
    // any one of these guards (no coinbase, an unregistered C, a repeated C, a total over a u64, a release the model refuses) turns the matching assertion red.
    let one_block = |edit: &dyn Fn(&mut AgcBlock)| {
        let mut b = rig.blocks[0].clone();
        edit(&mut b);
        b.header.body_root = b.body.body_root_for_network(NET, 0).unwrap();
        re_add_note_pool(NET, genesis, M, std::iter::once(&b))
    };
    let refuses = |r: Result<Vec<PoolTotals>, AuditError>, needle: &str| {
        assert!(matches!(&r, Err(AuditError::NotTheChain(m)) if m.contains(needle)), "wanted '{needle}', got: {r:?}");
    };
    // A body with no coinbase: the state refuses it, and the amount is derived, so the fold must not count one.
    refuses(one_block(&|b| b.body.coinbase = None), "has no coinbase");
    // A release naming a C no award was registered under.
    let mut release = *rig
        .blocks
        .iter()
        .flat_map(|b| b.body.stage_actions.iter())
        .find(|a| matches!(a, StageAction::Release { .. }))
        .expect("the canonical chain releases");
    if let StageAction::Release { c, .. } = &mut release {
        *c = [7u8; 32];
    }
    refuses(one_block(&|b| b.body.stage_actions = vec![release]), "no award was registered");
    // The same award registered twice in one block: a repeated C.
    let award = rig.blocks.iter().flat_map(|b| b.body.awards.iter()).next().expect("the canonical chain awards").clone();
    refuses(one_block(&|b| b.body.awards = vec![award.clone(), award.clone()]), "already registered");
    // An award whose total does not fit a u64 (the model's `total` is a u64 amount).
    let mut huge = award.clone();
    huge.terms.total = u128::from(u64::MAX) + 1;
    refuses(one_block(&|b| b.body.awards = vec![huge.clone()]), "does not fit a u64");
    // A release the model refuses: a progress above 100% (10,001 basis points) on a registered award.
    let mut over = release;
    if let StageAction::Release { c, bps, .. } = &mut over {
        *c = award.terms.commitment;
        *bps = 10_001;
    }
    refuses(one_block(&|b| { b.body.awards = vec![award.clone()]; b.body.stage_actions = vec![over]; }), "refused by the model");
    // No blocks at all: nothing to total, and no totals are invented.
    assert_eq!(re_add_note_pool(NET, genesis, M, std::iter::empty()).expect("an empty chain"), Vec::<PoolTotals>::new());

    // And through the definition itself: never a saturating total.
    assert_eq!(
        phase1_math::note_pool::pool_after(5, &phase1_math::note_pool::BlockFlows { owed: 6, ..Default::default() }),
        None
    );
}

/// ⭐ **The block files alone reproduce the audit's totals** (no database, no state), and a height kept only as a pruned record, or a missing one, is refused
/// by name with its height.
#[test]
fn story_16_4_the_block_files_alone_reproduce_the_audits_totals() {
    let rig = canonical(false);
    let audited = audit_note_pool(&rig.s, rig.blocks.iter()).unwrap();
    assert_equals_ledger("the audit", &audited, &rig.ledger);
    let files = tempfile::tempdir().unwrap();
    let mut store = KeptBlockStore::in_directory(files.path()).unwrap();
    for b in &rig.blocks {
        store.put(b.header.height, &b.to_bytes().unwrap()).unwrap();
    }
    assert_eq!(note_pool_from_block_dir(files.path(), NET).unwrap(), audited, "the block files alone give the audit's totals");
    // The CSV the tool prints is the reference ledger's, byte for byte.
    let mut csv = format!("{POOL_CSV_HEADER}\n");
    for t in &audited {
        csv.push_str(&t.csv_line());
        csv.push('\n');
    }
    assert_eq!(csv, rig.ledger.csv(), "header plus every csv_line is the ledger's CSV");
    // Only the store's one spelling counts: a stray `5.agcblock` or `+5.agcblock` is no block file, so it changes nothing (and is not a "file above a gap").
    for stray in ["5.agcblock", "+5.agcblock", "00000000000000000005.agcblock.bak", "0000000000000000000x.agcpruned"] {
        std::fs::write(files.path().join(stray), b"x").unwrap();
    }
    assert_eq!(note_pool_from_block_dir(files.path(), NET).unwrap(), audited, "strays are ignored");
    for stray in ["5.agcblock", "+5.agcblock", "00000000000000000005.agcblock.bak", "0000000000000000000x.agcpruned"] {
        std::fs::remove_file(files.path().join(stray)).unwrap();
    }
    // A file that does not decode is not the chain (exit 1), never a pruned or missing height.
    let good = std::fs::read(files.path().join(format!("{:020}.agcblock", 4))).unwrap();
    std::fs::write(files.path().join(format!("{:020}.agcblock", 4)), b"not a block").unwrap();
    assert!(matches!(note_pool_from_block_dir(files.path(), NET), Err(AuditError::NotTheChain(m)) if m.contains("height 4")));
    std::fs::write(files.path().join(format!("{:020}.agcblock", 4)), good).unwrap();
    // No height 1: an empty directory, the wrong path, and a directory holding only a stale `.tmp` are each refused at height 1, never an empty success.
    let empty = tempfile::tempdir().unwrap();
    assert!(matches!(note_pool_from_block_dir(empty.path(), NET), Err(AuditError::BlockFile { height: 1, .. })));
    std::fs::write(empty.path().join("00000000000000000001.agcblock.tmp"), b"x").unwrap();
    assert!(matches!(note_pool_from_block_dir(empty.path(), NET), Err(AuditError::BlockFile { height: 1, .. })));
    assert!(matches!(
        note_pool_from_block_dir(&empty.path().join("no-such-dir"), NET),
        Err(AuditError::BlockFile { height: 1, .. })
    ));
    // A height with only a `.agcpruned` record (any bytes): refused by name.
    let name = |h: u64, ext: &str| files.path().join(format!("{h:020}.{ext}"));
    std::fs::rename(name(9, "agcblock"), name(9, "agcpruned")).unwrap();
    assert!(matches!(note_pool_from_block_dir(files.path(), NET), Err(AuditError::BlockFile { height: 9, .. })));
    // A missing height below the highest file.
    std::fs::remove_file(name(9, "agcpruned")).unwrap();
    assert!(matches!(note_pool_from_block_dir(files.path(), NET), Err(AuditError::BlockFile { height: 9, .. })));
    // The directory was only read: nothing was written or removed by the tool (a stale `.tmp` is still there).
    std::fs::write(files.path().join("junk.tmp"), b"x").unwrap();
    std::fs::write(name(9, "agcblock"), rig.blocks[8].to_bytes().unwrap()).unwrap();
    assert_eq!(note_pool_from_block_dir(files.path(), NET).unwrap(), audited);
    assert!(files.path().join("junk.tmp").exists(), "the reader never sweeps");
    drop(rig.dir);
}

/// ⭐ **Story 16.26: `PoolFold::step_facts` is `step` plus read-only facts, and a snapshot resumes the fold exactly.** `step`'s answers are unchanged (every test
/// above runs through it); the facts name the block's weight, the medians it was judged against, its penalty and every `(owed, age)` input in list order; and a
/// fold put back from a snapshot taken mid-chain (an award registered, one release made, coinbases still immature) and the weights alone ends on the same
/// totals and the same facts as the fold that never stopped.
#[test]
fn story_16_26_step_facts_adds_the_facts_and_a_snapshot_resumes_the_fold_exactly() {
    use crate::chain_storage::agc_state::audit::PoolFold;
    let rig = canonical(false);
    let maturity = rig.s.coinbase_maturity();
    let mut plain = PoolFold::new(maturity, rig.s.blocks_per_epoch());
    let mut with_facts = PoolFold::new(maturity, rig.s.blocks_per_epoch());
    let mut facts = Vec::new();
    for b in &rig.blocks {
        let a = plain.step(b).unwrap();
        let (totals, inflow, f) = with_facts.step_facts(b).unwrap();
        assert_eq!((a.0, a.1), (totals, inflow), "step is step_facts less the facts (height {})", b.header.height);
        assert_eq!(f.totals, totals);
        assert_eq!(f.weight, b.fee_weight().unwrap() as u128);
        assert_eq!(f.encoded_bytes, b.encoded_len().unwrap() as u128);
        assert_eq!(f.height, b.header.height);
        assert_eq!(f.coinbase, inflow.coinbase);
        facts.push(f);
    }
    // The medians are the floor on this short chain, the long one floored, and the penalty is `phase1_math`'s of the weight over M.
    for f in &facts {
        assert_eq!((f.effective_median, f.long_median), (phase1_math::MEDIAN_FLOOR_BYTES, phase1_math::MEDIAN_FLOOR_BYTES), "height {}", f.height);
        assert_eq!(f.penalty, phase1_math::width_penalty(f.weight, f.effective_median));
    }
    assert!(facts[14].penalty > 0 && facts[13].penalty == 0, "only the wide block 15 burns a penalty");
    // Block 13: two one-input payments; block 14: one one-input payment and a two-input payment's two tuples (slot a, then slot b), in list order.
    let owed = |h: usize| facts[h - 1].payments.iter().map(|p| p.0).collect::<Vec<_>>();
    assert_eq!(owed(13), vec![1_000, 2_500_000]);
    assert_eq!(owed(14), vec![77, 11_000, 13_000]);
    assert!(facts[13].payment_wire_bytes > 0 && facts[13].payment_fees > 0);
    assert!(facts[11].payments.is_empty(), "an empty block has no payments");

    // A snapshot after block 20 (an award is registered and one release made) and the 20 weights resume to the same end.
    let mut first = PoolFold::new(maturity, rig.s.blocks_per_epoch());
    for b in &rig.blocks[..20] {
        first.step(b).unwrap();
    }
    let snap = first.snapshot();
    assert_eq!(snap.next_height, 21);
    assert!(!snap.awards.is_empty() && snap.awards[0].progress_bps > 0, "the release's progress is in the snapshot");
    let weights: Vec<u128> = facts[..20].iter().map(|f| f.weight).collect();
    let mut resumed = PoolFold::restore(&snap, &weights).expect("the snapshot and its weights");
    assert_eq!(resumed.snapshot(), snap, "restoring and snapshotting again changes nothing");
    for (b, want) in rig.blocks[20..].iter().zip(&facts[20..]) {
        let (_, _, got) = resumed.step_facts(b).unwrap();
        assert_eq!(&got, want, "height {}", b.header.height);
    }
    // The weights must be exactly the blocks before `next_height`.
    assert!(PoolFold::restore(&snap, &weights[..19]).is_err());
    assert!(PoolFold::restore(&snap, &[weights.clone(), vec![1]].concat()).is_err());
}

// ================================================================================================================================
// Story 18.14 (D-828): the anchored supply audit (`SupplyAudit`, the library of `agc_supply_audit`)
// ================================================================================================================================

const COIN_SEED: u128 = 1_000_000_000;

fn write_blocks(dir: &std::path::Path, blocks: &[AgcBlock]) {
    for b in blocks {
        std::fs::write(dir.join(format!("{:020}.agcblock", b.header.height)), b.to_bytes().unwrap()).unwrap();
    }
}

/// S5, S6 (`the_anchored_tool_recomputes_the_totals_from_blocks_alone`): from genesis over a block directory, the pool total, EVERY city row and the Foundation's balance and
/// outflow equal the node's; from a snapshot at height H whose hash is named, the same; a wrong hash is refused before one block is folded.
#[test]
fn the_anchored_tool_recomputes_the_totals_from_blocks_alone() {
    use crate::chain_storage::agc_state::audit::{fold_block_dir, AnchorSnapshot, SupplyAudit};
    let rig = canonical(false);
    let audited = audit_note_pool(&rig.s, rig.blocks.iter()).unwrap();
    let files = tempfile::tempdir().unwrap();
    write_blocks(files.path(), &rig.blocks);

    let mut from_genesis = SupplyAudit::from_genesis(NET);
    assert_eq!(fold_block_dir(&mut from_genesis, files.path()).unwrap(), rig.blocks.len() as u64);
    let report = from_genesis.report().unwrap();
    assert_eq!(report.anchor, "genesis");
    assert_eq!(report.totals, *audited.last().unwrap(), "the pool total is the audit's");
    assert_eq!(report.tip_hash.as_slice(), rig.blocks.last().unwrap().header.hash_for_network(NET).as_slice());
    let cities = rig.s.cities().unwrap();
    assert!(report.cities.len() >= cities.live_len().unwrap());
    let mut credited = 0;
    for (city, re_added) in report.cities.iter().enumerate() {
        let recorded = if city < cities.live_len().unwrap() { cities.demurrage_in(city as u32).unwrap() } else { 0 };
        // The rig seeds city 5's counter directly (to fund its awards): `audit_city_counters` names the same single mismatch, so it is the rig's, not the tool's.
        if city == 5 {
            assert_eq!((*re_added, recorded), (0, COIN_SEED), "city 5 is the rig's own seed");
            continue;
        }
        assert_eq!(*re_added, recorded, "city {city}: the tool's row is the node's");
        credited += u32::from(recorded > 0);
    }
    assert!(credited > 0, "not vacuous: some city is credited");
    let foundation = rig.s.foundation().unwrap();
    assert_eq!(Some(report.foundation_balance), foundation.balance(), "the Foundation's balance is the node's");
    let mut outflow = 0u128;
    for seq in 0..foundation.paid() {
        let rec = foundation.payment_record(seq).unwrap().unwrap();
        outflow += u128::from(rec.amount) + u128::from(rec.fee);
    }
    outflow += foundation.term_fee_records().unwrap().iter().map(|(_, d)| *d).sum::<u128>();
    assert_eq!(report.foundation_outflow, outflow, "the Foundation's outflow is the node's records'");
    assert!(report.render().contains(&format!("pool {}", report.totals.pool)));

    // S6: a snapshot after block 12, named by its hash, gives the same figures; the blocks below it are not needed.
    let mut head = SupplyAudit::from_genesis(NET);
    for b in &rig.blocks[..12] {
        head.step(b).unwrap();
    }
    let text = head.anchor_snapshot().to_text();
    let sha = AnchorSnapshot::sha256_hex(&text);
    assert_eq!(AnchorSnapshot::parse_verified(&text, &sha, NET).unwrap(), head.anchor_snapshot(), "the text round-trips");
    let tail = tempfile::tempdir().unwrap();
    write_blocks(tail.path(), &rig.blocks[12..]);
    let mut resumed = SupplyAudit::from_anchor(&AnchorSnapshot::parse_verified(&text, &sha, NET).unwrap(), &sha).unwrap();
    assert_eq!(fold_block_dir(&mut resumed, tail.path()).unwrap(), (rig.blocks.len() - 12) as u64);
    let second = resumed.report().unwrap();
    assert!(second.anchor.starts_with("snapshot "), "{}", second.anchor);
    assert_eq!((second.totals.clone(), second.cities.clone(), second.foundation_balance, second.foundation_outflow, second.tip_hash),
               (report.totals.clone(), report.cities.clone(), report.foundation_balance, report.foundation_outflow, report.tip_hash));
    // The cut at 12 holds no payment, award or Foundation debit yet; resume from EVERY later cut too, so city sums, debits and award rows
    // (code, expiry, bound, released) must survive the text round trip for the report to equal the from-genesis one.
    for cut in 13..rig.blocks.len() {
        let mut head = SupplyAudit::from_genesis(NET);
        for b in &rig.blocks[..cut] {
            head.step(b).unwrap();
        }
        let text = head.anchor_snapshot().to_text();
        let sha = AnchorSnapshot::sha256_hex(&text);
        let parsed = AnchorSnapshot::parse_verified(&text, &sha, NET).unwrap();
        assert_eq!(parsed, head.anchor_snapshot(), "cut {cut}: the text round-trips");
        let tail = tempfile::tempdir().unwrap();
        write_blocks(tail.path(), &rig.blocks[cut..]);
        let mut resumed = SupplyAudit::from_anchor(&parsed, &sha).unwrap();
        assert_eq!(fold_block_dir(&mut resumed, tail.path()).unwrap(), (rig.blocks.len() - cut) as u64);
        let r = resumed.report().unwrap();
        assert_eq!((r.totals, r.cities, r.foundation_balance, r.foundation_outflow, r.tip_hash),
                   (report.totals.clone(), report.cities.clone(), report.foundation_balance, report.foundation_outflow, report.tip_hash),
                   "cut {cut}: resumed equals from-genesis");
    }
    // A wrong hash (and a flipped byte under the right one) is refused before a block is folded.
    let wrong = "0".repeat(64);
    assert!(matches!(AnchorSnapshot::parse_verified(&text, &wrong, NET), Err(AuditError::NotTheChain(m)) if m.contains("sha256")));
    let flipped = text.replacen("pool ", "pool 1", 1);
    assert!(matches!(AnchorSnapshot::parse_verified(&flipped, &sha, NET), Err(AuditError::NotTheChain(m)) if m.contains("sha256")));
    // Another network's snapshot is refused even under its own hash.
    assert!(AnchorSnapshot::parse_verified(&text, &sha, tari_common::configuration::Network::MainNet).is_err());
}

/// S7: a gap, a block that does not chain and an edited body are each a named error, never a total.
#[test]
fn the_anchored_tool_names_a_gap_and_a_block_that_does_not_chain() {
    use crate::chain_storage::agc_state::audit::{fold_block_dir, SupplyAudit};
    let rig = canonical(false);
    let files = tempfile::tempdir().unwrap();
    write_blocks(files.path(), &rig.blocks);
    let run = |dir: &std::path::Path| fold_block_dir(&mut SupplyAudit::from_genesis(NET), dir);
    assert!(run(files.path()).is_ok());
    // A gap: height 5 missing while 6.. exist.
    let five = format!("{:020}.agcblock", 5);
    let bytes = std::fs::read(files.path().join(&five)).unwrap();
    std::fs::remove_file(files.path().join(&five)).unwrap();
    assert!(matches!(run(files.path()), Err(AuditError::BlockFile { height: 5, .. })));
    // A block that does not chain: height 5's file holds height 4's block.
    let four = std::fs::read(files.path().join(format!("{:020}.agcblock", 4))).unwrap();
    std::fs::write(files.path().join(&five), four).unwrap();
    assert!(matches!(run(files.path()), Err(AuditError::NotTheChain(m)) if m.contains("height 4") || m.contains("block 4")));
    // An edited body under a genuine header is not the chain's block (the header commits to the body).
    let mut edited = rig.blocks[4].clone();
    edited.body.payments.get_mut(0).map(|p| p.owed += 1);
    if edited.body.payments.is_empty() {
        edited.body.coinbase = rig.blocks[5].body.coinbase.clone();
    }
    std::fs::write(files.path().join(&five), edited.to_bytes().unwrap()).unwrap();
    assert!(matches!(run(files.path()), Err(AuditError::NotTheChain(m)) if m.contains("body")), "an edited body is refused");
    std::fs::write(files.path().join(&five), bytes).unwrap();
    assert!(run(files.path()).is_ok());
    // A pruned record where a block should be is a named refusal at its height.
    std::fs::remove_file(files.path().join(&five)).unwrap();
    std::fs::write(files.path().join(format!("{:020}.agcpruned", 5)), b"x").unwrap();
    assert!(matches!(run(files.path()), Err(AuditError::BlockFile { height: 5, .. })));
}

/// Story 18.14 review: a snapshot that is not exactly one this tool wrote is refused by name (even under its own, matching hash), and a report will not allocate rows for an absurd credited city id.
#[test]
fn the_anchor_snapshot_refuses_what_the_tool_never_writes_and_the_report_bounds_its_rows() {
    use crate::chain_storage::agc_state::audit::{AnchorSnapshot, SupplyAudit};
    let net = NET;
    let rig = canonical(false);
    let mut audit = SupplyAudit::from_genesis(net);
    for b in &rig.blocks[..20] {
        audit.step(b).unwrap();
    }
    let good = audit.anchor_snapshot().to_text();
    let hashed = |text: &str| AnchorSnapshot::parse_verified(text, &AnchorSnapshot::sha256_hex(text), net);
    assert!(hashed(&good).is_ok(), "the unaltered file parses");
    assert!(good.contains("\naward "), "the snapshot holds awards, so the duplicate-award case is real");
    let line = |prefix: &str| good.lines().find(|l| l.starts_with(prefix)).unwrap().to_string();
    let refused = |what: &str, text: String, needle: &str| {
        let err = hashed(&text).expect_err(what).to_string();
        assert!(err.contains(needle), "{what}: {err}");
    };
    refused("a duplicate scalar key", format!("{good}pool 5\n"), "appears twice");
    refused("a duplicate award line", format!("{good}{}\n", line("award ")), "award lines");
    refused("a duplicate city line", format!("{good}city 7 1\ncity 7 2\n"), "listed twice");
    refused("debit heights that do not ascend", format!("{good}debit 9 1\ndebit 3 1\n"), "debit heights");
    refused("equal debit heights", format!("{good}debit 9 1\ndebit 9 1\n"), "debit heights");
    let many = vec!["1"; 100_000].join(",");
    refused("more recent coinbases than the maturity", good.replacen(&line("recent "), &format!("recent {many}"), 1), "more recent");
    refused("a maturity that is not the network's", good.replacen(&line("maturity "), "maturity 99999", 1), "own constants");
    refused("an epoch length that is not the network's", good.replacen(&line("blocks_per_epoch "), "blocks_per_epoch 77", 1), "own constants");
    // The report bound: a credited city id far past the roster is a named error, not a 4-billion-row vector.
    let huge = hashed(&format!("{good}city 4294967295 1\n")).expect("the file itself is well formed");
    let err = SupplyAudit::from_anchor(&huge, "x").unwrap().report().expect_err("absurd id").to_string();
    assert!(err.contains("beyond the roster"), "{err}");
}

/// Hash-linked blocks from the genesis that carry these payments, for the tool that reads blocks alone: it checks the links and the
/// body roots, and no proof, proof of work or note root.
fn blocks_spending(payments: Vec<(Vec<PaymentTransaction>, Vec<TwoInputPayment>)>) -> Vec<AgcBlock> {
    use crate::blocks::{
        agc_block::{AgcBlockBody, AgcBlockHeader, CoinbaseOutput},
        genesis_block::get_agc_genesis_block,
    };
    let mut prev = get_agc_genesis_block(NET).hash_for_network(NET);
    let mut out = Vec::new();
    for (height, (payments, two_input_payments)) in (1u64..).zip(payments) {
        let coinbase = Some(CoinbaseOutput::new(small(height), tag(height)).unwrap());
        let body = AgcBlockBody { coinbase, payments, two_input_payments, ..Default::default() };
        let header = AgcBlockHeader {
            version: 0,
            height,
            prev_hash: prev,
            timestamp: EpochTime::from(1_800_000_000 + height),
            note_root: [0; 32],
            body_root: body.body_root_for_network(NET, 0).unwrap(),
            pow: ProofOfWork::new(PowAlgorithm::RandomXM),
            nonce: 0,
        };
        let block = AgcBlock { header, body };
        prev = block.header.hash_for_network(NET);
        out.push(block);
    }
    out
}

/// One note spent twice changes no public total, so the tool has to look: in one block, in two, and in the two-input list.
#[test]
fn the_anchored_tool_refuses_a_nullifier_spent_twice() {
    use crate::chain_storage::agc_state::audit::{fold_block_dir, SupplyAudit};
    let one = |n: u64| payment(n, [0; 32]);
    let two = |n: u64| two_input(n, [0; 32]);
    // Nothing can be spent before a coinbase has matured: these many blocks carry no payment.
    let empty = ConsensusConstants::agc_coinbase_maturity(NET) + 1;
    let run = |payments: Vec<(Vec<PaymentTransaction>, Vec<TwoInputPayment>)>| {
        let files = tempfile::tempdir().unwrap();
        let chain = (0..empty).map(|_| (vec![], vec![])).chain(payments).collect();
        write_blocks(files.path(), &blocks_spending(chain));
        fold_block_dir(&mut SupplyAudit::from_genesis(NET), files.path())
    };
    let clean = vec![(vec![one(1), one(2)], vec![two(1)]), (vec![one(3)], vec![two(2)])];
    assert_eq!(run(clean).expect("no note is spent twice"), empty + 2);

    let again = |n: u64, spent: Field| PaymentTransaction { nullifier: spent, ..one(n) };
    let cases = [
        ("in one block", vec![(vec![one(1), again(2, one(1).nullifier)], vec![])], 1, 1),
        ("in two blocks", vec![(vec![one(1)], vec![]), (vec![], vec![]), (vec![again(2, one(1).nullifier)], vec![])], 1, 3),
        (
            "twice in the two-input list",
            vec![(vec![], vec![two(1)]), (vec![], vec![TwoInputPayment { nf_a: two(1).nf_b, ..two(2) }])],
            1,
            2,
        ),
        (
            "once in each list",
            vec![(vec![one(1)], vec![]), (vec![], vec![TwoInputPayment { nf_a: one(1).nullifier, ..two(1) }])],
            1,
            2,
        ),
    ];
    for (what, payments, first, second) in cases {
        let named = format!("a nullifier is spent twice, in block {} and in block {}", empty + first, empty + second);
        let got = run(payments);
        assert!(matches!(&got, Err(AuditError::NotTheChain(m)) if m.contains(&named)), "{what}: {got:?}");
    }
}

/// The repair re-adds the Foundation's balance from its payment and term-fee records: an honest chain that holds both, and awards and
/// releases, still repairs, at its tip and below the term items.
#[test]
fn a_chain_with_foundation_payments_term_fees_and_releases_still_repairs() {
    use crate::chain_storage::{agc_state::RepairConfirmation, atomic::LmdbAtomicStore};
    let Rig { s, dir, _guard, .. } = canonical(false);
    assert!(s.foundation().unwrap().paid() > 0 && !s.foundation().unwrap().term_fee_records().unwrap().is_empty());
    drop(s);
    for target in [28, 18] {
        let store = LmdbAtomicStore::open(dir.path(), tari_storage::lmdb_store::LMDBConfig::default()).unwrap();
        AgcChainState::<ModelCheck>::repair_rewind(NET, rules(), Box::new(store), ModelCheck::default(), randomx(), target, &RepairConfirmation::naming(target))
            .unwrap_or_else(|e| panic!("repair to {target}: {e}"));
    }
}

// ================================================================================================================================
// City mints from blocks alone (`SupplyAudit::check_city_mints`)
// ================================================================================================================================

use crate::chain_storage::agc_state::audit::SupplyAudit;

/// A node at height 12, in epoch 1, that holds the test key for `CITY`: its blocks so far, and the epoch's cap of `CITY` as they leave it.
fn capped_node(dir: &std::path::Path) -> (AgcChainState<ModelCheck>, Vec<AgcBlock>, u128) {
    let mut s = reopen(dir);
    s.apply_genesis().unwrap();
    let blocks = extend(&mut s, 12, 10);
    arm(&mut s);
    relax_first_release(&mut s);
    let cap = s.cities().unwrap().state(CITY).unwrap().epoch_cap;
    assert!(cap > 4 * award_fee(), "not vacuous: {cap}");
    (s, blocks, cap)
}

fn apply(s: &mut AgcChainState<ModelCheck>, blocks: &mut Vec<AgcBlock>, b: AgcBlock) {
    s.apply_block(&b).expect("a valid block");
    blocks.push(b);
}

/// The tool's audit from genesis with the mint check on, holding the same test key and release wait as the node that built the chain.
fn mint_audit() -> SupplyAudit {
    let mut audit = SupplyAudit::from_genesis(NET);
    audit.check_city_mints().expect("from the genesis");
    let replay = audit.mints.as_mut().unwrap();
    replay.engines.city_keys = CityKeys::with_set_for_test(signer().1.clone());
    replay.engines.awards.set_first_release_depth(0);
    audit
}

fn fold_all(audit: &mut SupplyAudit, blocks: &[AgcBlock]) -> Result<(), AuditError> {
    blocks.iter().try_for_each(|b| audit.step(b).map(|_| ()))
}

/// What `CITY` is entitled to in `epoch`, from its frozen rate.
fn entitled(epoch: u32) -> u128 {
    let rate = crate::chain_storage::city_counters::Roster::frozen().unwrap().get(CITY).unwrap().genesis_rate();
    phase1_math::entitlement(rate, &phase1_math::TermSchedule::empty(), epoch, 0).unwrap()
}

/// An honest chain (payments, a Foundation payment, an award, its sync, releases in two epochs, a cancellation and a term decision) passes,
/// and the replayed city rows are the node's to the unit. Nothing on the node is edited.
#[test]
fn the_audit_passes_an_honest_chain_and_holds_the_nodes_own_city_rows() {
    let keys = fp::keys(1);
    let _guard = fp::install(&keys, 1);
    let dir = tempfile::tempdir().unwrap();
    let (mut s, mut blocks, cap) = capped_node(dir.path());
    let root = root_now(&s);
    let b = build(&mut s, Build::new(vec![owing(1, root, CITY, 1_000), owing(2, root, 3, 2_000)], 30));
    apply(&mut s, &mut blocks, b);
    let p = fp::pay(0, 4_000 * COIN as u64, b"a guide", &fp::one(&keys[0]));
    let b = fp::build_fp(&mut s, std::slice::from_ref(&p), 31);
    apply(&mut s, &mut blocks, b);
    let (award, k, c) = chained_award(&mut s, 21, cap / 2, &signer().0, 6);
    let cancel = cancel_of(&award, &signer().0);
    let b = build(&mut s, Build::new(Vec::new(), 32).with_items(vec![award], vec![]));
    apply(&mut s, &mut blocks, b);
    let payee = crate::chain_storage::poseidon2::from_u64(0x9a9a);
    let sync = signed_sync(&crate::chain_storage::chain_binding::test_genesis(), c, &k[1], payee);
    let b = stage_block(&mut s, vec![sync], 33, false);
    apply(&mut s, &mut blocks, b);
    let b = stage_block(&mut s, vec![StageAction::Release { c, k_i: k[2], bps: 2500 }], 34, false);
    apply(&mut s, &mut blocks, b);
    for seed in 35..38 {
        let b = build(&mut s, Build::new(Vec::new(), seed));
        apply(&mut s, &mut blocks, b);
    }
    assert_eq!(phase1_math::epoch_at_height_in(blocks.len() as u64, s.blocks_per_epoch()), 2);
    let b = stage_block(&mut s, vec![StageAction::Release { c, k_i: k[3], bps: 5000 }], 38, false);
    apply(&mut s, &mut blocks, b);
    let b = build(&mut s, Build::new(Vec::new(), 39).with_items(vec![], vec![cancel]));
    apply(&mut s, &mut blocks, b);
    let (seal, chunks) = term_decision(&keys[0], 700);
    let b = term_block(&mut s, vec![TermItem::Seal(seal)], 40);
    apply(&mut s, &mut blocks, b);
    let items = chunks.into_iter().take(phase1_math::TERM_CHUNKS_PER_BLOCK).map(TermItem::Chunk).collect();
    let b = term_block(&mut s, items, 41);
    apply(&mut s, &mut blocks, b);

    let mut audit = mint_audit();
    fold_all(&mut audit, &blocks).expect("an honest chain");
    let replayed = &audit.mints.as_ref().unwrap().engines.cities;
    for city in [CITY, 3] {
        assert_eq!(replayed.state(city).unwrap(), s.cities().unwrap().state(city).unwrap(), "city {city}");
    }
    let row = replayed.state(CITY).unwrap();
    assert!(row.minted > 0 && row.outflow - row.minted == 1_000, "it minted, after drawing what it collected: {row:?}");
    let text = audit.report().unwrap().render();
    assert!(text.contains("\nchecked no city minted more than it was entitled to"), "{text}");
    assert!(!text.contains("\nnot_checked "), "{text}");

    // The network's own keys did not sign these items: the audit does not take them on trust.
    let mut frozen = SupplyAudit::from_genesis(NET);
    frozen.check_city_mints().unwrap();
    let err = fold_all(&mut frozen, &blocks).expect_err("a test key's award");
    assert!(matches!(err, AuditError::CityMint { height: 15, city: CITY, minted: 0, .. }), "{err}");

    // From a snapshot the city rows are not there, so the check cannot start and the report says so.
    let mut head = SupplyAudit::from_genesis(NET);
    fold_all(&mut head, &blocks[..16]).unwrap();
    let mut resumed = SupplyAudit::from_anchor(&head.anchor_snapshot(), "x").unwrap();
    assert!(resumed.check_city_mints().is_err());
    fold_all(&mut resumed, &blocks[16..]).unwrap();
    assert!(resumed.report().unwrap().render().contains("\nnot_checked whether a city's new coins stay within its entitlement\n"));
}

/// An award one unit over the cap, accepted by a node whose row was damaged, is refused at its block; one at the exact cap passes.
#[test]
fn the_audit_refuses_an_award_one_unit_over_what_the_blocks_allow() {
    for over in [0u128, 1] {
        let dir = tempfile::tempdir().unwrap();
        let (s, mut blocks, cap) = capped_node(dir.path());
        drop(s);
        let mut s = edit_row(dir.path(), &[(64, 500 * COIN)]);
        arm(&mut s);
        let (award, ..) = chained_award(&mut s, 21, cap - award_fee() + over, &signer().0, 6);
        let b = build(&mut s, Build::new(Vec::new(), 32).with_items(vec![award], vec![]));
        apply(&mut s, &mut blocks, b);
        let result = fold_all(&mut mint_audit(), &blocks);
        if over == 0 {
            result.expect("the exact cap");
        } else {
            let err = result.expect_err("one unit over the cap");
            let want = entitled(1);
            assert!(matches!(err, AuditError::CityMint { height: 13, city: CITY, minted: 0, entitled, .. } if entitled == want), "{err}");
        }
    }
}

/// The entitlement itself. The replayed city has already minted all but the last release and its fee: that release passes, and with one
/// unit more minted before it, it does not. A row that is over its entitlement is named even when its block only credits it.
#[test]
fn the_audit_lets_a_city_mint_its_entitlement_and_not_one_unit_more() {
    let dir = tempfile::tempdir().unwrap();
    let (mut s, mut blocks, cap) = capped_node(dir.path());
    let (award, k, c) = chained_award(&mut s, 21, cap / 2, &signer().0, 6);
    let b = build(&mut s, Build::new(Vec::new(), 32).with_items(vec![award], vec![]));
    apply(&mut s, &mut blocks, b);
    let sync = signed_sync(&crate::chain_storage::chain_binding::test_genesis(), c, &k[1], crate::chain_storage::poseidon2::from_u64(0x9a9a));
    let b = stage_block(&mut s, vec![sync], 33, false);
    apply(&mut s, &mut blocks, b);
    for (i, bps) in [2500u16, 5000, 7500, 10_000].into_iter().enumerate() {
        let b = stage_block(&mut s, vec![StageAction::Release { c, k_i: k[i + 2], bps }], 34 + i as u64, false);
        apply(&mut s, &mut blocks, b);
    }
    let last = blocks.pop().unwrap();
    let fee = item_fee(&last.body.stage_actions[0]);
    let due = cap / 2 - cap / 2 * 7500 / 10_000;
    let limit = entitled(1) - due - fee;
    for over in [0u128, 1] {
        let mut audit = mint_audit();
        fold_all(&mut audit, &blocks).unwrap();
        audit.mints.as_mut().unwrap().engines.cities.tamper_state(CITY, |row| {
            row.minted = limit + over;
            row.outflow = limit + over;
        });
        let result = audit.step(&last);
        if over == 0 {
            result.expect("exactly the entitlement");
            assert_eq!(audit.mints.as_ref().unwrap().engines.cities.state(CITY).unwrap().minted, entitled(1));
        } else {
            let err = result.expect_err("one unit over the entitlement");
            let want = (blocks.len() as u64 + 1, limit + 1, entitled(1));
            assert!(
                matches!(err, AuditError::CityMint { height, city: CITY, minted, entitled, .. } if (height, minted, entitled) == want),
                "{err}"
            );
        }
    }

    // The mint invariant itself, on a city the block only credits.
    blocks.push(last);
    let root = root_now(&s);
    let mut audit = mint_audit();
    fold_all(&mut audit, &blocks).unwrap();
    audit.mints.as_mut().unwrap().engines.cities.tamper_state(CITY, |row| {
        row.minted = entitled(1) + 1;
        row.outflow = entitled(1) + 1;
    });
    let pay = build(&mut s, Build::new(vec![owing(1, root, CITY, 1_000)], 40));
    let err = audit.step(&pay).expect_err("over the entitlement");
    assert!(
        matches!(&err, AuditError::CityMint { city: CITY, why, .. } if why.contains("minted exceeds the accrued entitlement")),
        "{err}"
    );
}
