// Copyright 2026. The AggoraCoin Project
//
// Story 17.21 (D-828, D-829 A6; EA-11): **a test-only seventh list activates at a height H on LocalNet.** Story 17.20 built the hook (a block's list set is a function of
// `header.version`) and used it zero times beyond version 0. These tests use it once, for real: a two-entry LocalNet schedule (version 0 below H, version 1 from H), version 1's
// set (version 0's six lists plus `ListId::TestSeventh`), the header's version, `body_root`, the codec, the template's reserve, the state's checks and a reorg across H.
//
// Every test here needs `--features test-list7` (the list and the field do not exist without it):
//   cd node && cargo test --release -p tari_core --features test-list7 --lib -- --test-threads=1 story_17_21
#![cfg(feature = "test-list7")]
use tari_transaction_components::consensus::ConsensusConstants;

use super::*;
use crate::{
    agc_service::{build_template, AgcMempool, TEMPLATE_HEADER_MARGIN_BYTES},
    blocks::agc_block::{lists, AgcBlockError, TestSeventhItem, TEST_LIST_MAX_ITEMS},
    validation::ValidationError,
};

/// The activation height every test here uses unless it says otherwise.
const H: u64 = 4;

/// LocalNet's schedule with the seventh list from `height` (two constants entries: version 0 from 0, version 1 from `height`).
fn rules_list7(height: u64) -> BaseNodeConsensusManager {
    let mut b = BaseNodeConsensusManager::builder(NET);
    for c in ConsensusConstants::localnet_with_test_list7(height) {
        b = b.add_consensus_constants(c);
    }
    b.build().expect("a two-entry LocalNet schedule builds")
}

fn state_with(rules: BaseNodeConsensusManager) -> AgcChainState<ModelCheck> {
    let mut s = AgcChainState::open_with(NET, rules, Box::new(MemAtomicStore::new()), ModelCheck::default(), randomx()).expect("open");
    s.apply_genesis().expect("genesis");
    s
}

fn item(tag: u64) -> TestSeventhItem {
    TestSeventhItem { tag, data: [tag as u8; 32] }
}

/// The next block on `s`'s tip, at the version the schedule names for its height, carrying `items` in its seventh list (only a version-1 block may).
/// Its roots come from `preview_body`, the very judgement an apply makes; the header is mined (a real merge-mined proof).
fn block_on(s: &mut AgcChainState<ModelCheck>, seed: u64, items: Vec<TestSeventhItem>) -> AgcBlock {
    let cb = CoinbaseOutput::new(small(seed), tag(seed)).expect("canonical pk");
    let body = AgcBlockBody { coinbase: Some(cb), test_seventh: items, ..Default::default() };
    let preview = s.preview_body(&body, 1_000).expect("preview");
    let mut header = header_for(s, preview.note_root, preview.body_root);
    header.version = s.scheduled_version(header.height);
    mine(&mut header, false);
    AgcBlock { header, body }
}

/// Builds and applies `n` blocks (each carrying `items_for(height)`), returning them.
fn grow(s: &mut AgcChainState<ModelCheck>, n: u64, seed: u64, items_for: impl Fn(u64) -> Vec<TestSeventhItem>) -> Vec<AgcBlock> {
    (0..n)
        .map(|i| {
            let h = s.tip_height().unwrap().unwrap() + 1;
            let b = block_on(s, seed + i, items_for(h));
            s.apply_block(&b).unwrap_or_else(|e| panic!("height {h}: {e:?}"));
            b
        })
        .collect()
}

fn items_from_h(h: u64) -> Vec<TestSeventhItem> {
    if h >= H { vec![item(h), item(h + 100)] } else { Vec::new() }
}

/// V1, V5, V11 (the state half): below H a block carries version 0 and keeps Story 17.20's roots and wire; from H it carries version 1, seven counts and seven roots; the
/// chain applies across H, and the stored header chain reads back.
#[test]
fn story_17_21_blocks_below_h_keep_their_roots_and_from_h_carry_version_one() {
    let mut x = state_with(rules_list7(H));
    let mut plain = state_with(rules());
    let a = grow(&mut x, 6, 10, |h| if h >= H && h % 2 == 0 { items_from_h(h) } else { Vec::new() });
    let p = grow(&mut plain, 3, 10, |_| Vec::new());
    for (i, b) in a.iter().enumerate() {
        let height = i as u64 + 1;
        assert_eq!(b.header.height, height);
        let wire = b.to_bytes().unwrap();
        assert_eq!(AgcBlock::from_bytes(&wire).unwrap().to_bytes().unwrap(), wire, "height {height}: one encoding");
        b.check_body_root_for_network(NET).expect("commits");
        if height < H {
            assert_eq!(b.header.version, 0, "height {height}");
            // Below H the block IS the block of a node that never heard of the seventh list: same header hash, same root, same wire.
            assert_eq!(b.header.body_root, p[i].header.body_root, "height {height}: its root is Story 17.20's");
            assert_eq!(wire, p[i].to_bytes().unwrap(), "height {height}: and its wire");
            assert_eq!(b.hash_for_network(NET), p[i].hash_for_network(NET));
        } else {
            assert_eq!(b.header.version, 1, "height {height}");
            assert_eq!(b.encoded_len().unwrap(), wire.len());
            assert_eq!(wire.len(), p[0].to_bytes().unwrap().len() + 4 + 40 * b.body.test_seventh.len(), "height {height}: seven counts, plus 40 B an item");
            assert_ne!(b.header.body_root, b.body.body_root_for_network(NET, 0).unwrap_or_default(), "height {height}: seven roots are folded");
        }
    }
    assert_eq!(x.tip_height().unwrap(), Some(6));
}

/// V3 and V4 (the header check, first): a version-1 header below H, a version-0 header at or above H and version 2 anywhere are each refused by the header check BEFORE the
/// body, the root or the proof of work is looked at (the roots and proof here are garbage), and a refused block changes nothing.
#[test]
fn story_17_21_a_header_whose_version_is_not_the_heights_scheduled_one_is_refused_first() {
    let mut x = state_with(rules_list7(H));
    grow(&mut x, 2, 10, |_| Vec::new()); // tip 2: the next block is at height 3, below H = 4
    let is_version_error = |e: &AgcStateError| matches!(e, AgcStateError::Header(ValidationError::InvalidBlockchainVersion { .. }));
    let garbage = |template: &AgcBlock, version: u16, height: u64| {
        let mut b = template.clone();
        b.header.version = version;
        b.header.height = height;
        b.header.body_root = FixedHash::from([0xEE; 32]); // not the root: the header check must speak first
        b.header.nonce = 1; // not mined
        b
    };
    // Height 3 (below H): version 1 and version 2 refused.
    let template = block_on(&mut x, 77, Vec::new());
    for v in [1u16, 2] {
        let b = garbage(&template, v, 3);
        assert_rejected_and_unchanged(&mut x, &b, "a header version the schedule does not name for height 3", is_version_error);
    }
    // Height 4 (= H): version 0 and version 2 refused.
    grow(&mut x, 1, 20, |_| Vec::new()); // height 3 applied; the next block is at H
    let template = block_on(&mut x, 78, Vec::new());
    for v in [0u16, 2, 1000] {
        let b = garbage(&template, v, 4);
        assert_rejected_and_unchanged(&mut x, &b, "a header version the schedule does not name for height H", is_version_error);
    }
    // V4: a node whose schedule never names version 1 (the feature on, nothing scheduling it) refuses a version-1 header at every height.
    let mut never = state_with(rules());
    grow(&mut never, 2, 10, |_| Vec::new());
    let template = block_on(&mut never, 5, Vec::new());
    for height in [3u64, H, 50] {
        let b = garbage(&template, 1, height);
        assert_rejected_and_unchanged(&mut never, &b, "version 1 with no height scheduling it", is_version_error);
    }
    assert_eq!(lists::resolve(1).map(|s| s.len()), Ok(7), "the row exists (feature on); only the schedule keeps it out");
}

/// V2 (the state half): a block below H whose body carries a test item (and, if it were version 1, the right root) is refused by name: the list is not in version 0's set.
#[test]
fn story_17_21_a_block_below_h_carrying_a_test_item_is_refused_by_name() {
    let mut x = state_with(rules_list7(H));
    grow(&mut x, 1, 10, |_| Vec::new());
    let cb = CoinbaseOutput::new(small(50), tag(50)).unwrap();
    let body = AgcBlockBody { coinbase: Some(cb), test_seventh: vec![item(1)], ..Default::default() };
    // The state will not even preview it (no root is computed for a list outside the set).
    let e = x.preview_body(&body, 1_000).expect_err("a version-0 template with a test item");
    assert!(format!("{e:?}").contains("ListNotInSet"), "{e:?}");
    // A block built with version 0 and a root computed WITHOUT the item (as a cheater would) is refused too, by the shape check, by name.
    let mut cheat = block_on(&mut x, 50, Vec::new());
    cheat.body.test_seventh = vec![item(1)];
    assert_rejected_and_unchanged(&mut x, &cheat, "a test item below H", |e| format!("{e:?}").contains("ListNotInSet"));
    // (A refused block's hash is bad-listed, and the honest block here shares it: a fresh honest block applies.)
    let honest = block_on(&mut x, 51, Vec::new());
    x.apply_block(&honest).expect("an honest block applies");
}

/// V6, T4: the template's reserve counts every list's count of the NEXT block's version: 28 B at H, 24 B below H, **to the byte**.
///
/// **Rewritten after Story 17.18 (DW-1302).** The old form filled the BYTE cap to the byte through the declared header; since 17.18 the header is outside the fee
/// weight, and at the byte cap the 4 B of the seventh count decide nothing (682 B stay free after the 69th payment). The reserve still decides at the WIDTH PENALTY,
/// which the template weighs over its reserve plus its payments, and one reserved byte moves the `N`-th payment's cost by about 51 base units. So each version is
/// held from both sides: when every payment offers exactly what the `N`-th costs over the expected reserve, the template takes `N` (it reserves no MORE); when each
/// offers one unit less, it takes `N - 1` (it reserves no LESS). A template that reserved 24 B at H would take `N` in the second run.
#[test]
fn story_17_21_the_template_reserve_counts_the_seventh_count_at_the_exact_cap() {
    const N: u128 = 60;
    let each = crate::validation::payment::PAIR_WIRE_LEN as u128;
    for (tip_blocks, counts) in [(H - 2, 24usize), (H - 1, 28usize)] {
        for (short_by, expected) in [(0u128, N), (1, N - 1)] {
            let mut x = state_with(rules_list7(H));
            grow(&mut x, tip_blocks, 10, |_| Vec::new());
            assert_eq!(x.next_block_counts_wire_bytes().unwrap(), counts, "the next block is at height {}", tip_blocks + 1);
            let m = x.widths().unwrap().effective_median().unwrap();
            // The body's fixed bytes: the coinbase 64, the payment count 4 and the version's list counts.
            let reserve = 64 + 4 + counts as u128;
            let marginal = |fixed: u128| phase1_math::width_penalty(fixed + N * each, m) - phase1_math::width_penalty(fixed + (N - 1) * each, m);
            assert!(
                marginal(reserve - 1) + 1 < marginal(reserve) && marginal(reserve) + 1 < marginal(reserve + 1),
                "one reserved byte must move the N-th payment's cost by more than one unit, or this test proves nothing"
            );
            assert!(reserve + N * each <= x.max_block_bytes().unwrap(), "the penalty, not the byte cap, ends the selection");
            let fee = u64::try_from(marginal(reserve) - short_by).unwrap();
            let root = root_now(&x);
            let mut pool = AgcMempool::new(ModelCheck::default());
            for i in 1..=120u64 {
                pool.submit(PaymentTransaction { fee, ..payment(i, root) }, &x).unwrap();
            }
            let cb = CoinbaseOutput::new(small(700), tag(700)).unwrap();
            let t = build_template(&pool, &mut x, &cb, 1_000).expect("a template at the penalty edge");
            assert_eq!(t.payments.len() as u128, expected, "{counts} B of counts, each fee short by {short_by}");
            // The node's own arithmetic over the built body: the coinbase, the payment count, this version's counts and the payments.
            assert_eq!(t.preview.fee_weight, reserve + expected * each, "the fee weight at {counts} B of counts");
        }
    }
}

/// T4 (state level, non-zero version): `preview_body`, `template_header` and the header an apply checks agree at version 1; `template_header` carries version 1 from H.
#[test]
fn story_17_21_preview_body_and_template_header_are_shown_at_version_one() {
    let mut x = state_with(rules_list7(H));
    grow(&mut x, H - 1, 10, |_| Vec::new());
    let cb = CoinbaseOutput::new(small(300), tag(300)).unwrap();
    let body = AgcBlockBody { coinbase: Some(cb), test_seventh: vec![item(1), item(2)], ..Default::default() };
    let preview = x.preview_body(&body, 1_000).expect("preview at H");
    assert_eq!(preview.body_root, body.body_root_for_network(NET, 1).unwrap(), "the preview's root folds seven lists");
    assert_ne!(preview.body_root, body.body_root_for_network(NET, 0).unwrap_or_default());
    assert_eq!(preview.block_bytes, 1_000 + body.encoded_len(1).unwrap() as u128, "and weighs the version-1 encoding");
    let header = x.template_header(&preview, 1_000_000).unwrap();
    assert_eq!((header.version, header.height), (1, H));
    assert_eq!(header.body_root, preview.body_root);
    // Below H the same calls give version 0.
    let mut y = state_with(rules_list7(H));
    grow(&mut y, 1, 10, |_| Vec::new());
    let p0 = y.preview_body(&AgcBlockBody { coinbase: Some(cb), ..Default::default() }, 1_000).unwrap();
    assert_eq!(y.template_header(&p0, 1_000_000).unwrap().version, 0);
    // The header a miner mines from this template is accepted, with its two test items.
    let mut mined = header;
    mine(&mut mined, false);
    x.apply_block(&AgcBlock { header: mined, body }).expect("the version-1 block applies");
}

/// V9 (the state half): a pruned record of a version-1 block is refused by name by the node's own function, never a panic or a wrong root; version 0's still prunes.
#[test]
fn story_17_21_a_version_one_block_is_not_prunable_by_name() {
    let mut x = state_with(rules_list7(H));
    let blocks = grow(&mut x, H, 10, |h| items_from_h(h));
    let v0 = blocks[0].to_bytes().unwrap();
    x.prune_block_bytes(&v0).expect("a version-0 block prunes as before");
    let v1 = blocks[(H - 1) as usize].to_bytes().unwrap();
    assert_eq!(blocks[(H - 1) as usize].header.version, 1);
    let e = x.prune_block_bytes(&v1).expect_err("a version-1 block has no pruned layout yet");
    assert!(e.contains("no layout") || e.contains("pruned record"), "{e}");
    assert_eq!(lists::require_pruned_layout(1), Err(AgcBlockError::ListSetNotPrunable(1)));
}

/// More items than the cap are refused at the state too (the shape check is the apply's first).
#[test]
fn story_17_21_the_item_cap_is_refused_by_the_state() {
    let mut x = state_with(rules_list7(H));
    grow(&mut x, H - 1, 10, |_| Vec::new());
    let mut b = block_on(&mut x, 60, (0..TEST_LIST_MAX_ITEMS as u64).map(item).collect());
    x.apply_block(&b).expect("exactly the cap");
    b = block_on(&mut x, 61, (0..TEST_LIST_MAX_ITEMS as u64 + 1).map(item).collect());
    // `preview_body` is not the shape check: the apply refuses what the encoder would.
    assert_rejected_and_unchanged(&mut x, &b, "one test item over the cap", |e| format!("{e:?}").contains("TEST_LIST_MAX_ITEMS") || format!("{e:?}").contains("Item"));
}

// ---- V8: a reorg across H ----------------------------------------------------------------------------------------------------------------

/// Two nodes share a chain below H. One follows branch `win` only; the other follows `lose` first and then reorgs to `win`. Their whole stores are byte-identical.
fn reorg_matches_a_node_that_followed_only_the_winner(prefix: u64, lose_len: u64, win_len: u64, what: &str) {
    // The shared prefix, on one state, replayed on the others.
    let mut base = state_with(rules_list7(H));
    let shared = grow(&mut base, prefix, 10, items_from_h);
    let replay = |blocks: &[AgcBlock]| {
        let mut s = state_with(rules_list7(H));
        for b in blocks {
            s.apply_block(b).expect("the shared prefix applies");
        }
        s
    };
    // Branch `lose` on `x`, branch `win` on `z` (the node that follows only the winner). Distinct coinbase seeds make them different blocks.
    let mut x = replay(&shared);
    let lose = grow(&mut x, lose_len, 1_000, items_from_h);
    let mut z = replay(&shared);
    let win = grow(&mut z, win_len, 2_000, items_from_h);
    assert_ne!(lose.last().unwrap().hash_for_network(NET), win.last().unwrap().hash_for_network(NET));
    // Negative control: the oracle SEES the difference between the two branches (before the reorg `x` holds the loser's tables, `z` the winner's).
    assert_ne!(x.snapshot().unwrap(), z.snapshot().unwrap(), "{what}: the snapshot oracle tells the two branches apart");
    reorg_in_tests(&mut x, prefix, &win).unwrap_or_else(|e| panic!("{what}: the reorg applies: {e:?}"));
    assert_eq!(x.tip().unwrap(), z.tip().unwrap(), "{what}: the same tip");
    assert_same_rows(&x.snapshot().unwrap(), &z.snapshot().unwrap(), what);
    assert_eq!(fingerprint(&x), fingerprint(&z), "{what}: the roots, the counters and the engines equal");
    // And the reorged node goes on: its next block is at the version the schedule names for its height, and the other node accepts the same block.
    let next = block_on(&mut x, 3_000, Vec::new());
    assert_eq!(next.header.version, u16::from(next.header.height >= H), "{what}");
    z.apply_block(&next).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    x.apply_block(&next).unwrap_or_else(|e| panic!("{what}: {e:?}"));
}

#[test]
fn story_17_21_a_reorg_across_h_leaves_the_tables_byte_identical_upward() {
    // The shared prefix is 2 blocks (below H = 4); the abandoned branch ends below H (heights 3), the winner crosses it (heights 3, 4, 5, 6).
    reorg_matches_a_node_that_followed_only_the_winner(2, 1, 4, "upward: from a branch below H to a branch past it");
}

#[test]
fn story_17_21_a_reorg_across_h_leaves_the_tables_byte_identical_downward() {
    // The abandoned branch is past H (heights 3, 4, 5); the winner ends below it (height 3).
    reorg_matches_a_node_that_followed_only_the_winner(2, 3, 1, "downward: from a branch past H to a branch ending below it");
}

#[test]
fn story_17_21_a_reorg_across_h_leaves_the_tables_byte_identical_when_both_branches_cross_it() {
    // Both branches cross H with different test items; the fork point itself is below H.
    reorg_matches_a_node_that_followed_only_the_winner(3, 3, 3, "both branches past H");
    // And a fork point AT H - 1 (the first block of each branch is the first version-1 block).
    reorg_matches_a_node_that_followed_only_the_winner(H - 1, 2, 3, "fork at H - 1");
}

/// V7 (the start gate, end to end): a node built with the feature refuses MainNet and TestNet before any database opens, naming the marker; LocalNet starts.
#[test]
fn story_17_21_a_feature_build_refuses_to_start_off_localnet() {
    use crate::chain_storage::agc_selector::{check_start_network, ChainModelError};
    for n in [Network::MainNet, Network::TestNet] {
        match check_start_network(n) {
            Err(ChainModelError::TestList7(m)) => assert!(m.contains(lists::TEST_LIST7_MARKER) && m.contains("LocalNet alone"), "{m}"),
            other => panic!("{n:?}: {other:?}"),
        }
    }
    check_start_network(Network::LocalNet).expect("LocalNet starts");
}

/// Restores `AGC_LOCALNET_LIST7_HEIGHT` on drop, even when an assertion fails.
struct EnvGuard(Option<String>);
const HEIGHT_ENV: &str = "AGC_LOCALNET_LIST7_HEIGHT";
impl EnvGuard {
    fn new() -> Self {
        EnvGuard(std::env::var(HEIGHT_ENV).ok())
    }
}
impl Drop for EnvGuard {
    fn drop(&mut self) {
        // SAFETY: the suite is single-threaded (`--test-threads=1`).
        unsafe {
            match &self.0 {
                Some(v) => std::env::set_var(HEIGHT_ENV, v),
                None => std::env::remove_var(HEIGHT_ENV),
            }
        }
    }
}

/// V7: an activation height that is not a `u64` of at least 1 is refused at start-up on LocalNet; a valid one starts.
#[test]
fn story_17_21_an_invalid_height_variable_is_refused_at_start_and_a_valid_one_starts() {
    use crate::chain_storage::agc_selector::{check_start_network, ChainModelError};
    let _guard = EnvGuard::new();
    for bad in ["0", "x"] {
        // SAFETY: single-threaded suite; restored by the guard.
        unsafe { std::env::set_var(HEIGHT_ENV, bad) };
        assert!(matches!(check_start_network(Network::LocalNet), Err(ChainModelError::TestList7(_))), "{bad:?}");
    }
    unsafe { std::env::set_var(HEIGHT_ENV, "5") };
    check_start_network(Network::LocalNet).expect("a valid height starts");
}
