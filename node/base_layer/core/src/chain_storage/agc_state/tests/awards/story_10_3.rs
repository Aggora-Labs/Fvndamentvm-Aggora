// Copyright 2026. The AggoraCoin Project
//
// Story 10.3 (D-208, D-211, D-214): **a sealed decision becomes the city's entitlement, through the live chain state.** The account-level tests
// (`foundation::term::tests::story_10_3`) prove the arithmetic and the store; these prove the WIRING: the state's city counters read the
// decision the blocks carried, the judging pass reads the same one as the commit, and a reorg that drops a seal drops its effect.
//   cd node && cargo test --release -p tari_core --lib story_10_3 -- --test-threads=1
use crate::chain_storage::authority_sig::test_keys::TestKey;

use super::{super::foundation_payment::{install, keys}, *};
use crate::chain_storage::foundation::term::{build_chunks, empty_root, TermDecisionChunk, TermDecisionSeal, TermEntry, TermItem};

const BOUNDARY: u32 = 300;

fn cb(seed: u64) -> CoinbaseOutput {
    CoinbaseOutput::new(small(seed), tag(seed)).expect("canonical pk")
}

fn rate(city: u32) -> u64 {
    let roster = crate::chain_storage::city_counters::Roster::frozen().expect("the frozen roster");
    u64::try_from(roster.get(city).expect("a roster city").genesis_rate()).unwrap()
}

/// A signed seal for the next boundary lowering city `0` by `delta`, and its one chunk.
fn decision(k: &TestKey, revision: u32, delta: u64) -> (TermDecisionSeal, Vec<TermDecisionChunk>) {
    let es = vec![TermEntry::Rate { city: 0, amount: rate(0) - delta }];
    let (chunks, root) = build_chunks(BOUNDARY, revision, &es).unwrap();
    let mut seal = TermDecisionSeal {
        boundary_epoch: BOUNDARY,
        revision,
        chunk_count: u32::try_from(chunks.len()).unwrap(),
        merkle_root: if chunks.is_empty() { empty_root() } else { root },
        total: u64::try_from(phase1_math::CITY_ACCRUAL_CEILING).unwrap() - delta,
        removals: Vec::new(),
        signatures: Vec::new(),
    };
    let digest = seal.digest(&crate::chain_storage::chain_binding::test_genesis());
    seal.signatures = vec![(0, k.sign(&digest).to_bytes())];
    (seal, chunks)
}

fn term_block<V: PaymentCheck>(s: &mut AgcChainState<V>, term: Vec<TermItem>, seed: u64) -> AgcBlock {
    let body = AgcBlockBody { coinbase: Some(cb(seed)), term_items: term, ..Default::default() };
    let preview = s.preview_body(&body, 1_000).expect("preview");
    let mut header = header_for(s, preview.note_root, preview.body_root);
    mine(&mut header, false);
    AgcBlock { header, body }
}

fn available<V: PaymentCheck>(s: &AgcChainState<V>, city: u32, epoch: u32) -> u128 {
    s.cities().unwrap().available(city, epoch).unwrap()
}

/// ⭐ **The live state reads the decision the blocks carried; a node that never saw one reads the genesis schedule; a reorg that drops the seal
/// drops its effect, and the reorged node equals one that only ever saw the branch.**
#[test]
fn story_10_3_the_state_resolves_a_carried_decision_and_a_reorg_drops_it() {
    let k = keys(1);
    let _g = install(&k, 1);
    let (mut s, mut alt) = (started(ModelCheck::default()), started(ModelCheck::default()));
    let tip0 = s.tip_height().unwrap().unwrap();
    let genesis_450 = phase1_math::deposit_in(crate::chain_storage::city_counters::Roster::frozen().unwrap().get(0).unwrap().genesis_rate(), 450, 0).unwrap();
    assert_eq!(available(&s, 0, 450), genesis_450, "no decision: the genesis schedule");
    let pre = fingerprint(&s);

    let (seal, chunks) = decision(&k[0], 1, 1_000);
    let a = term_block(&mut s, vec![TermItem::Seal(seal.clone()), TermItem::Chunk(chunks[0].clone())], 90);
    s.apply_block(&a).unwrap();
    assert_eq!(available(&s, 0, 450), genesis_450 - 1_000 * 150 / 12, "300 to 450 is 150 epochs at 1,000 a year less, one floor");
    assert_eq!(available(&s, 0, 300), available(&alt, 0, 300), "nothing before the boundary moved");
    assert_eq!(available(&s, 1, 450), available(&alt, 1, 450), "another city is untouched");
    crate::chain_storage::agc_state::audit::audit_entitlement(&s).expect("the full walk agrees under the decision");
    assert_ne!(fingerprint(&s), pre);

    let branch: Vec<AgcBlock> = (0..2u64)
        .map(|i| {
            let blk = build(&mut alt, Build::new(Vec::new(), 300 + i));
            alt.apply_block(&blk).unwrap();
            blk
        })
        .collect();
    reorg_in_tests(&mut s, tip0, &branch).expect("the reorg");
    assert_eq!(available(&s, 0, 450), genesis_450, "the decision sealed in the losing branch is gone");
    assert_eq!(available(&s, 0, 450), available(&alt, 0, 450));
    assert_eq!(fingerprint(&s), fingerprint(&alt));
}

/// A signed seal lowering `city` to `amount` for the next boundary, and its one chunk.
fn decision_for_city(k: &TestKey, city: u32, amount: u64) -> (TermDecisionSeal, Vec<TermDecisionChunk>) {
    let es = vec![TermEntry::Rate { city, amount }];
    let (chunks, root) = build_chunks(BOUNDARY, 1, &es).unwrap();
    let mut seal = TermDecisionSeal {
        boundary_epoch: BOUNDARY,
        revision: 1,
        chunk_count: u32::try_from(chunks.len()).unwrap(),
        merkle_root: root,
        total: u64::try_from(phase1_math::CITY_ACCRUAL_CEILING).unwrap() - rate(city) + amount,
        removals: Vec::new(),
        signatures: Vec::new(),
    };
    let digest = seal.digest(&crate::chain_storage::chain_binding::test_genesis());
    seal.signatures = vec![(0, k.sign(&digest).to_bytes())];
    (seal, chunks)
}

/// ⭐ **The judging pass resolves entitlement exactly as the commit does (review finding 1).** A decision lowers a city's entitlement from epoch
/// 300; the chain runs to epoch 301 (LocalNet: 10 blocks an epoch); a release is then judged with the city's `minted` raised, on the judging
/// pass's scratch rows, to a value BETWEEN the decided entitlement and the genesis one. Under the decision the block is refused at plan time by
/// the entitlement clause, by name. If the judging copy dropped its term source (`terms: None` in `scratch_over`) the clause would pass and
/// the block would fail on a different clause (`minted exceeds outflow`), so this test fails with it.
/// (An award or a release cannot sit between the two by its own size: the cap is 10 % of `available` and stored, and R-14 bounds a payout by
/// `available`; the mint check is the judging pass's one reading of the entitlement itself.)
#[test]
fn story_10_3_the_judging_pass_reads_the_same_decision_as_the_commit() {
    use super::{arm, chained_award, relax_first_release, signer, stage_block, CITY};
    use crate::{
        blocks::agc_block::StageAction,
        chain_storage::foundation::term::TermItem as Item,
    };
    let k = keys(1);
    let _g = install(&k, 1);
    let key = &signer().0;
    let mut s = started(ModelCheck::default());
    let (seal, chunks) = decision_for_city(&k[0], CITY, 0);
    let a = term_block(&mut s, vec![Item::Seal(seal), Item::Chunk(chunks[0].clone())], 500);
    s.apply_block(&a).unwrap();
    // To epoch 301 (height 3010 opens it), by plain blocks.
    let bpe = s.blocks_per_epoch();
    let mut seed = 1_000;
    while phase1_math::epoch_at_height_in(s.tip_height().unwrap().unwrap() + 1, bpe) < 301 {
        let b = build(&mut s, Build::new(Vec::new(), seed));
        s.apply_block(&b).unwrap();
        seed += 1;
    }
    arm(&mut s);
    relax_first_release(&mut s);
    let rate = s.cities().unwrap().roster().unwrap().get(CITY).unwrap().genesis_rate();
    let decided = phase1_math::entitlement(rate, &phase1_math::TermSchedule::new(vec![(1, 0)]).unwrap(), 301, 0).unwrap();
    let genesis = phase1_math::deposit_in(rate, 301, 0).unwrap();
    assert!(decided < genesis, "the decision lowers the entitlement at epoch 301");
    assert_eq!(
        s.cities().unwrap().available(CITY, 301).unwrap(),
        decided + s.cities().unwrap().state(CITY).unwrap().demurrage_in,
        "the commit path reads the decision (available = the decided entitlement + the demurrage collected)"
    );

    let (award, links, c) = chained_award(&mut s, 23, 10 * COIN, key, 304);
    let ab = build(&mut s, Build::new(Vec::new(), seed).with_items(vec![award], vec![]));
    s.apply_block(&ab).unwrap();
    let sb = stage_block(&mut s, vec![crate::blocks::agc_block::signed_sync(&crate::chain_storage::chain_binding::test_genesis(), c, &links[1], [9; 32])], seed + 1, false);
    s.apply_block(&sb).unwrap();
    let rb = stage_block(&mut s, vec![StageAction::Release { c, k_i: links[2], bps: 2500 }], seed + 2, false);
    // Raise `minted` past the DECIDED entitlement but not the genesis one.
    let minted_now = s.cities().unwrap().state(CITY).unwrap().minted;
    s.hooks.break_entitlement_in_judge = Some((CITY, decided + 1 - minted_now));
    assert_rejected_and_unchanged(&mut s, &rb, "a mint between the decided and the genesis entitlement", |e| {
        matches!(e, AgcStateError::Item { kind: "items", reason, .. } if reason.contains("exceeds the accrued entitlement")) && e.is_the_blocks_fault()
    });
    s.hooks.break_entitlement_in_judge = Some((CITY, 0));
    let again = stage_block(&mut s, vec![StageAction::Release { c, k_i: links[2], bps: 2500 }], seed + 3, false);
    s.apply_block(&again).expect("with the rule intact the block lands under the decision");
    s.hooks.break_entitlement_in_judge = None;
    crate::chain_storage::agc_state::audit::audit_entitlement(&s).expect("the full walk agrees under the decision");
}

/// ⭐ **Known answer (D-214): a chain that never sees a decision is byte-for-byte what it was before this story.** The digest below was computed
/// on the baseline commit `f217c4c` (before any change of this story) by this same chain: genesis plus 12 plain blocks, hashed over every
/// committed row of every table. A node with no decision writes no new row and no new byte, so the digest must not move.
#[test]
fn story_10_3_a_chain_with_no_decision_has_its_pre_story_state_digest() {
    let mut s = started(ModelCheck::default());
    for i in 0..12u64 {
        let b = build(&mut s, Build::new(Vec::new(), 40 + i));
        s.apply_block(&b).unwrap();
    }
    let f = fingerprint(&s);
    let note_root = hex::encode(s.note_root().unwrap());
    assert_eq!((f.rows.0, f.rows.1.as_str(), note_root.as_str()), PRE_STORY);
}

/// (rows, digest of every row of every table, note root), measured on the baseline commit `f217c4c` with the probe above and again after this story. ⚠️ Story 14.8 (D-146):
/// the DIGEST was re-pinned because the genesis moved (the manifest it carries changed with the PLONK key, the note format and `M3_BLOCK_FLOOR_BYTES`, so every block hash
/// and the rows that name them differ); the row count and the note root did not move, which is what "a node with no decision writes no new row" claims.
/// Story 6.4 (D-224) bumped `FORMAT_VERSION` 11 -> 12, whose value is a row of the chain index: the row count and the note root are unchanged and the
/// digest is the one that moved (it was `d4dab32a76aba95b68d76ec585b3ee0f88c8a6c81969e78f006698dd30ca477d` at version 11).
/// Story 13.11 (D-227) deepened the note tree 32 -> 40: eight more cells in the path of the same leaves (34,324 -> 34,332 rows) and a
/// different digest and note root. No decision-related row moved; the pre-13.11 values were `34324`, `760e807d...b3d711`, `215ed816...a8dca`.
/// D-806 (2026-11-13) made the roster 28,536 cities: one city-counter row each, so 34,332 -> 28,768 rows (the same 232 non-city rows), and a
/// different digest (the roster, keys, permutation and genesis moved); the note root did not move. The pre-D-806 digest was `0f4bc2fd...927761`.
/// D-807 (the lean roster file: new bytes, so a new permutation and genesis) moved the digest again, from `b3c8cfd8...7a5d9`; rows and root unchanged.
/// Story 1.24 (D-808: 28,414 cities; D-809: per-city amounts in the roster record, `FORMAT_VERSION` 13): 28,768 -> 28,646 rows (the same 232
/// non-city rows) and a new digest (it was `332622f89e957fd332350731235f45c8b43644355755f26a95fac14ff6bc41aa`); the note root did not move.
/// Story 15.1 (DW-107: the header hash binds H(pow_data), so every block hash and the rows naming them moved): the digest was `3b12cd2f...5a7133`; rows and note root unchanged.
/// Story 14.8a (D-813: the genesis moved with the sixth list's empty root and the second key's manifest line; every `ChainRecord` gained
/// `two_input_spent`; `FORMAT_VERSION` 13 -> 14): the digest was `a5c860a4...84f170f5`; rows and note root unchanged.
/// Story 1.25 (D-805: the 60 s target): the genesis moved (the manifest's emission, epoch, depth and award-limit rows, and its two new section 2 rows) AND every
/// coinbase note now carries half the reward (shift 22: 4,398 AGC at block 1, 8,796 at 120 s), so BOTH the digest and the note root moved; the row count did not
/// (28,646), which is what "a node with no decision writes no new row" claims. The pre-Story-1.25 values were `a8eea20c...20fd` and `2785398c...954f`.
/// Story 16.24 (D-812): the genesis moved (the manifest gains the five `REKEY_*` rows of section 2), so every block hash and the rows naming them moved and the digest with them
/// (it was `218023cd...c9dd76`); the row count (28,646) and the note root did not move, which is what "a node with no decision, and no re-key, writes no new row" claims.
/// Story 16.38 (D-824 section 1, DW-1024): the genesis tree holds the network's first leaf at index 0, so every note is one index later: the genesis and every block hash, the
/// note tree's rows (28,646 -> 28,652: the new leaf's cells, tag rows and the path it shares) and the note root all moved; no decision-related row did. Read from this same chain
/// (the digest was `f61f7645...a452`, the note root `1760114a...1031`).
/// Story 17.12 (D-829 A1): `FORMAT_VERSION` 14 -> 15 (the award table is keyed `(city, C)`); the version is a row of the chain index, so the digest moved (it was `cc05309a...c168`);
/// the row count and the note root did not, and no genesis input moved (the genesis hash is not a function of the format version).
/// Story 17.19 (D-829 A5): the genesis moved again (a new section 2 row); the digest and note root moved, the row count did not (they were `85bb6907...ef`, `0f49df3e...bc9`).
/// Story 17.16 (D-829 A3): two section 2 values moved, so the genesis did; the digest and note root moved, the row count did not (they were `d646e428...5790`, `27922da2...5d1c`).
/// Story 17.23 (D-829 A7): the genesis moved (the manifest gains `launch.nonce`), so the digest and the note root (the first leaf derives from `G0`) moved; the row count did not (it was `8290f838...01fbe7`, `19b65d4a...21b4`).
/// Story 17.18 (D-829 A4): the width table and each chain record hold a block's FEE WEIGHT, not its length, so those rows moved and the digest with them
/// (it was `eeaffe08...17e0`); the row count and the note root did not, and no genesis input moved.
/// Story 17.24 (D-828, DW-897): the genesis moved (the manifest gains the `constant.*` lines); the digest and note root moved, the row count did not (they were `30d6acef...54fe`, `2bf4a10a...912f`).
/// ⚠️ Both are pinned from what the code makes (a digest over every row cannot be re-derived by hand); the independent check on the genesis half of it is
/// `kat_independent.py --check`, which agrees on the new localnet G.
// Story 1.26 (D-843): re-measured. The row count is unchanged (no new row: the property this pins); the digest and note root move with the new city
// rates and the new LocalNet genesis (its first leaf). It was ("c72722402e7913bc...b27694f3", "0594762ab19793de...7209ccfd135").
// Story 19.5 (DW-1134): every `ChainRecord` records its block's RandomX key (`seed`; `seed_first_seen` became a flag) and `FORMAT_VERSION` 15 -> 16, so the
// chain-index rows moved and the digest with them (it was `d78733ae...f2c816`); the row count and the note root did not, and no genesis input moved.
// Story 23.3 (D-844/D-846): re-measured again. The city key table is 64-byte rows and the manifest gained the hybrid rows and the moved M3/TERM/REKEY constants, so the genesis moved;
// the row count is unchanged (no new row). It was ("d78733ae...c816", "1c7d9460...2be2299").
// Story 23.4 (D-844): re-measured again. The Foundation signer's row holds a 64-byte hybrid key and the manifest gained it and two section 2 rows, so the
// genesis moved; the row count is unchanged (no new row). It was ("53c975e9...a144", "0c55b58e...ba9f").
// Story 23.5 (D-844): re-measured again. The founder checkpoint keys are 64-byte hybrid keys and the manifest gained one section 2 row, so the genesis
// moved; the row count is unchanged (no new row). It was ("5e31d709...5a92", "1179b145...d586").
// Story 23.7: re-measured again. The manifest names `k1`'s two widths and the one founder signature of a re-key, so the genesis moved; no value and no row
// count moved. It was ("001aacc1...632a", "27fe3861...3303").
// Story 24.7a (D-909, P6): the genesis moved once (the manifests carry the new key digests and the PAIR_* constants: G, the network leaves and the note roots moved), so the
// digest and the note root moved; the row count (28,652) did not, which is what the test pins. It was ("61855919...baace5", "0176e56e...f1ba"); re-pinned in P7b.
// Story 19.3 (D-857 (a)): the genesis moved once with Story 19.2c (the manifests gain the rise cap's constant and lose the RandomX v2 module constant for a
// per-height entry): G, the network leaves and the note roots moved, so the digest and the note root moved; the row count (28,652) did not. Read from the
// whole-suite run of 2026-12-10. It was ("69062056...df53", "0a4cd6cb...aa11").
/// Stories 26.1 to 26.10 (D-919): the genesis id covers what the rules do, so it moved, and the digest and note root with it (they were `053d506f...64c2`,
/// `0868eecb...3c11`); the row count did not. Checked: with the old manifest text put under the same code, this chain gives the old values.
/// AIP-0001 and AIP-0002 (the stamp rule and the age of a RandomX key): the genesis moved, and the digest and note root with it (they were `8d3002a3...e42d`,
/// `174d4302...de68`); the row count did not. Checked: with the old input digest put under the new code, this chain gives the old values.
const PRE_STORY: (usize, &str, &str) = (
    28652,
    "ae021d860bdc48e241272195943da75ba9d3d8b5b5bac455687d2b878c5a2eed",
    "07fbf53142f5fe1860b69e515d646c089e5bb0cdc4ea4fe724dae8a2a963c079",
    // Pinned from what the code makes. The two values are Story 19.3's (above); Story 19.5's FORMAT_VERSION 16 index rows are inside them.
);
