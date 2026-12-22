// Copyright 2026. The AggoraCoin Project
//
// Story 12.7 (D-213): **negative proof-of-work tests on the live path.** A rule that was never exercised is a rule we do not know we have.
// Names carry `below_target`, `pow_refusal` and `two_chain` so the story's `cargo test` filters find them (the zero-chains refusal is
// tested in `proof_of_work/monero_rx/helpers.rs`, where `check_aux_chains` is visible). Tests, plus ONE production-file change: the
// `pub(crate) use helpers::aux_hash_position;` re-export in `proof_of_work/monero_rx/mod.rs` lost its `#[cfg(test)]`, because `test_helpers` is
// compiled into every build (`lib.rs`). It is `pub(crate)`: behaviour, the wire and the verify time are unchanged. Story 12.19 (DW-580) adds
// the `retarget_*` tests below: WHICH target the live compare uses, and the boundary of the compare.
//
// Real RandomX throughout, through `AgcChainState` (`apply_block`), over blocks that carry a genuine merge-mined proof of work.
use borsh::BorshSerialize;
use tari_node_components::blocks::BlockHeaderValidationError;
use tari_transaction_components::tari_proof_of_work::{PowData, PowError};
use tari_utilities::ByteArray;

use super::*;
use crate::{
    proof_of_work::monero_rx::{CoinbasePrefixMode, MergeMineError},
    test_helpers::merge_mining::{monero_pow_for_two_chains, TwoChainTag},
};

/// The difficulty the below-target tests run at. Chosen in the START GATE note (any value in 16..=256): the expected grind is about `D`
/// RandomX hashes (~1.4 s at 32) plus one cache build. TestNet's own minimum (60,000) would need about 43 minutes.
const D: u64 = 32;
/// The most nonces a grind may try before the test gives up (P(no success in 4,000 at D = 32) is below 1e-50).
const GRIND_LIMIT: u32 = 4_000;

/// Rules whose proof-of-work target is exactly `d`, forever (`min == max`, so the retarget cannot move it).
fn rules_at(d: u64) -> BaseNodeConsensusManager {
    rules_with(|b| {
        b.clear_proof_of_work().add_proof_of_work(ALGO, PowAlgorithmConstants {
            min_difficulty: Difficulty::from_u64(d).unwrap(),
            max_difficulty: Difficulty::from_u64(d).unwrap(),
            target_time: 120,
        })
    })
}

fn state_with(rules: BaseNodeConsensusManager) -> AgcChainState<ModelCheck> {
    let mut s = AgcChainState::open_with(NET, rules, Box::new(MemAtomicStore::new()), ModelCheck::default(), randomx()).expect("open");
    s.apply_genesis().expect("genesis");
    s
}

/// `block`'s proof of work, re-made with Monero's own nonce set to `nonce` (the header's merge mining hash, and so its body, are unchanged).
fn with_monero_nonce(rules: &BaseNodeConsensusManager, mut block: AgcBlock, nonce: u32) -> AgcBlock {
    let hash = block.header.merge_mining_hash_for_network(NET);
    block.header.pow = monero_pow_for(rules, block.header.height, hash, &seed_for_height(1), Some(nonce));
    block
}

/// The difficulty `block`'s header achieves, measured by the same function the live path calls.
fn achieved_by(s: &AgcChainState<ModelCheck>, rules: &BaseNodeConsensusManager, block: &AgcBlock) -> u64 {
    let view = AgcHeaderView::new(&block.header, NET);
    monero_randomx_difficulty(&view, &randomx(), &s.aux_chain_id(), rules).expect("a well formed proof of work").as_u64()
}

// ---- Task 1: a RandomX hash above target is refused, by name -------------------------------------------------------------------

/// ⭐ AC 1 and the 12.2 guard: at a difficulty above one, a block whose RandomX hash does NOT reach the target is refused
/// `AchievedDifficultyTooLow { achieved < target == D }` through `AgcChainState`, the four engines untouched, and refused again when it
/// is offered again (a refused header is not remembered, so the verified-header cache cannot let it past a later look). A block of the same
/// body whose hash DOES reach the target is accepted: the control that makes the refusal mean something. (Renamed by Story 12.19: the good block
/// only REACHES the target, at any margin; the exact boundary is pinned by the `retarget_*` tests.)
#[test]
fn below_target_a_hash_that_misses_the_target_is_refused_by_name_and_one_that_reaches_it_is_accepted() {
    let rules = rules_at(D);
    let mut s = state_with(rules.clone());
    let base = build(&mut s, Build::new(Vec::new(), 10));

    // Grind Monero's own nonce: deterministic for the fixed fixture, so neither block flakes.
    let (mut good, mut bad) = (None, None);
    for nonce in 0..GRIND_LIMIT {
        let candidate = with_monero_nonce(&rules, base.clone(), nonce);
        let achieved = achieved_by(&s, &rules, &candidate);
        if achieved >= D && good.is_none() {
            good = Some((candidate, achieved));
        } else if achieved < D && bad.is_none() {
            bad = Some((candidate, achieved));
        }
        if good.is_some() && bad.is_some() {
            break;
        }
    }
    let (good, good_achieved) = good.expect("a nonce reaching the target within the grind limit");
    let (bad, bad_achieved) = bad.expect("a nonce missing the target");
    assert!(good_achieved >= D && bad_achieved < D);

    for attempt in ["first offer", "second offer"] {
        let before = fingerprint(&s);
        let e = s.apply_block(&bad).expect_err(attempt);
        match &e {
            AgcStateError::Header(ValidationError::BlockHeaderError(BlockHeaderValidationError::ProofOfWorkError(
                PowError::AchievedDifficultyTooLow { achieved, target },
            ))) => {
                assert_eq!(achieved.as_u64(), bad_achieved, "{attempt}: the achieved difficulty is the one measured");
                assert_eq!(target.as_u64(), D, "{attempt}: the target is the clamped difficulty");
                assert!(achieved < target);
            },
            other => panic!("{attempt}: the wrong reason: {other:?}"),
        }
        assert_eq!(fingerprint(&s), before, "{attempt}: a refused block changes nothing");
        assert_eq!(s.verified_header_count(), 0, "{attempt}: a header that missed its target is not remembered");
    }

    // The control: the same body, a hash that reaches the target.
    s.apply_block(&good).expect("a block whose hash reaches the target is accepted");
    assert_eq!(s.tip().unwrap().unwrap().height, 1);
    assert_eq!(s.verified_header_count(), 1);
}

// ---- Story 12.19 (DW-580, V12.7-2 and V12.7-3): WHICH target the live compare uses, and the boundary ----------------------------

/// A chain with `min != max` whose next block is judged against a RETARGETED difficulty well above the floor. The floor is 1 and
/// `target_time` is 80 s while blocks are 10 s apart, so after one floor-difficulty block the LWMA asks for about 8. Story 19.3 (D-857 (a)):
/// the 1.010 rise cap lets a target under 100 rise by one a block, so the fixture now climbs, one block at a time, to a target of 4.
fn retarget_rules() -> BaseNodeConsensusManager {
    rules_with(|b| {
        b.clear_proof_of_work().add_proof_of_work(ALGO, PowAlgorithmConstants {
            min_difficulty: Difficulty::min(),
            max_difficulty: Difficulty::from_u64(1 << 40).unwrap(),
            target_time: 80,
        })
    })
}

/// The height the retargeted fixture's template is for: one block at the floor, then two blocks ground to their own retargeted targets
/// (2 and 3: the rise cap's one step a block under 100, Story 19.3), so the template's target is 4.
const RETARGET_TEMPLATE_HEIGHT: u64 = 4;

/// The state at height `RETARGET_TEMPLATE_HEIGHT - 1` (one real merge-mined block applied at the floor, then blocks ground to their
/// retargeted targets), a template for the next height, and the retargeted target for it.
fn retargeted() -> (AgcChainState<ModelCheck>, BaseNodeConsensusManager, AgcBlock, u64) {
    let rules = retarget_rules();
    let mut s = state_with(rules.clone());
    let first = build(&mut s, Build::new(Vec::new(), 10));
    s.apply_block(&first).expect("a block at the floor difficulty");
    // Story 19.3: climb to a target of 4, each block ground to reach its own retargeted target.
    for key in 12..(12 + RETARGET_TEMPLATE_HEIGHT - 2) {
        let tip = s.tip().unwrap().unwrap();
        let t = s.target_for(tip.height, tip.height, &[]).unwrap().adjusted.as_u64();
        let template = build(&mut s, Build::new(Vec::new(), key));
        let block = (0..GRIND_LIMIT)
            .map(|nonce| with_monero_nonce(&rules, template.clone(), nonce))
            .find(|b| achieved_by(&s, &rules, b) >= t)
            .expect("a nonce reaching the climbing target");
        s.apply_block(&block).expect("a block at its retargeted target");
    }
    let tip = s.tip().unwrap().unwrap();
    assert_eq!(tip.height, RETARGET_TEMPLATE_HEIGHT - 1);
    let target = s.target_for(tip.height, tip.height, &[]).unwrap();
    let floor = rules.consensus_constants(tip.height + 1).min_pow_difficulty(ALGO).as_u64();
    assert_eq!(target.base, target.adjusted, "AGC refuses a backoff, so base == adjusted");
    assert!(target.adjusted.as_u64() >= 4 && target.adjusted.as_u64() > floor, "the fixture retargets above the floor: {target:?}");
    let t = target.adjusted.as_u64();
    let template = build(&mut s, Build::new(Vec::new(), 11));
    (s, rules, template, t)
}

/// Grinds Monero's nonce until `wanted` has produced a header for every achieved difficulty it names; returns them in order.
fn grind_for(
    s: &AgcChainState<ModelCheck>,
    rules: &BaseNodeConsensusManager,
    template: &AgcBlock,
    wanted: &[u64],
) -> Vec<(AgcBlock, u64)> {
    let mut found: Vec<Option<AgcBlock>> = vec![None; wanted.len()];
    for nonce in 0..GRIND_LIMIT * 4 {
        let candidate = with_monero_nonce(rules, template.clone(), nonce);
        let achieved = achieved_by(s, rules, &candidate);
        if let Some(i) = wanted.iter().position(|w| *w == achieved) {
            found[i].get_or_insert(candidate);
        }
        if found.iter().all(Option::is_some) {
            break;
        }
    }
    found.into_iter().zip(wanted).map(|(b, w)| (b.unwrap_or_else(|| panic!("no nonce achieved exactly {w}")), *w)).collect()
}

fn assert_too_low(s: &mut AgcChainState<ModelCheck>, block: &AgcBlock, achieved_want: u64, target_want: u64, what: &str) {
    let before = fingerprint(s);
    match s.apply_block(block).expect_err(what) {
        AgcStateError::Header(ValidationError::BlockHeaderError(BlockHeaderValidationError::ProofOfWorkError(
            PowError::AchievedDifficultyTooLow { achieved, target },
        ))) => {
            assert_eq!(achieved.as_u64(), achieved_want, "{what}: achieved");
            assert_eq!(target.as_u64(), target_want, "{what}: the target is target_for, not the floor");
        },
        other => panic!("{what}: the wrong reason: {other:?}"),
    }
    assert_eq!(fingerprint(s), before, "{what}: a refused block changes nothing");
}

/// ⭐ Kills M13 (judge against `min_pow_difficulty` instead of `target_for`): with `min != max`, a header that achieves at least the FLOOR but
/// less than the retargeted target is refused `AchievedDifficultyTooLow { target == target_for }`, through `apply_block`.
#[test]
fn retarget_a_header_above_the_floor_and_below_target_for_is_refused_with_target_for() {
    let (mut s, rules, template, t) = retargeted();
    let floor = rules.consensus_constants(RETARGET_TEMPLATE_HEIGHT).min_pow_difficulty(ALGO).as_u64();
    assert!(t > floor);
    // Any achieved difficulty in floor..t: the middle of the range when one exists, else the floor.
    let want = floor.max(t / 2);
    let (block, achieved) = grind_for(&s, &rules, &template, &[want]).remove(0);
    assert!(achieved >= floor && achieved < t);
    assert_too_low(&mut s, &block, achieved, t, "above the floor, below target_for");
    assert_eq!(s.verified_header_count(), RETARGET_TEMPLATE_HEIGHT as usize - 1, "only the applied blocks' headers are remembered");
}

/// ⭐ Kills M2 (`<=`: refuses == target) and M3 (accepts target - 1) by design: a header at exactly `target_for - 1` is refused, a header at
/// exactly `target_for` is accepted.
#[test]
fn retarget_a_block_at_exactly_the_target_is_accepted_and_one_below_it_is_refused() {
    let (mut s, rules, template, t) = retargeted();
    let mut got = grind_for(&s, &rules, &template, &[t - 1, t]);
    let (at, at_achieved) = got.pop().unwrap();
    let (one_below, below_achieved) = got.pop().unwrap();
    assert_eq!((at_achieved, below_achieved), (t, t - 1));
    assert_too_low(&mut s, &one_below, t - 1, t, "one below the target");
    s.apply_block(&at).expect("a block at exactly the target is accepted");
    assert_eq!(s.tip().unwrap().unwrap().height, RETARGET_TEMPLATE_HEIGHT);
}

// ---- Task 2: the three aux-PoW refusals that have a wire shape ----------------------------------------------------------------

/// An honest block on a fresh LocalNet state, the state, and the borsh bytes of its proof of work.
fn honest_block_state() -> (AgcChainState<ModelCheck>, AgcBlock) {
    let mut s = started(ModelCheck::default());
    let b = build(&mut s, Build::new(Vec::new(), 10));
    (s, b)
}

/// Offers `block` with its `pow_data` rewritten by `rewrite`; asserts the refusal changed nothing and returns the reason.
fn refused_after_rewriting_pow_data(rewrite: impl FnOnce(&mut Vec<u8>)) -> MergeMineError {
    let (mut s, mut block) = honest_block_state();
    let mut bytes = block.header.pow.pow_data.to_vec();
    rewrite(&mut bytes);
    block.header.pow.pow_data = PowData::try_from(bytes).expect("within the pow data bound");
    let before = fingerprint(&s);
    let e = s.apply_block(&block).expect_err("a malformed proof of work");
    assert_eq!(fingerprint(&s), before, "the four engines are untouched");
    match e {
        AgcStateError::Header(ValidationError::MergeMineError(m)) => m,
        other => panic!("the wrong reason: {other:?}"),
    }
}

/// The honest block's proof of work, decoded.
fn decoded(block: &AgcBlock) -> MoneroPowData {
    let mode = CoinbasePrefixMode::for_height(&rules(), block.header.height);
    MoneroPowData::deserialize_with_mode(&mut block.header.pow.pow_data.as_bytes(), mode).expect("the honest proof decodes")
}

/// `coinbase_tx_extra` over `max_extra_field_size`: refused `DeserializeError("Extra size(..) is larger than allowed ..")`, and the boundary
/// is exact (the cap itself is not refused for its size).
#[test]
fn pow_refusal_an_extra_field_over_the_cap_is_refused_and_the_cap_itself_is_not() {
    let cap = rules().consensus_constants(1).max_extra_field_size();
    let (s, block) = honest_block_state();
    let honest = decoded(&block);
    let with_extra_len = |len: usize| {
        let mut p = honest.clone();
        p.coinbase_tx_extra.0.resize(len, 0);
        let mut bytes = Vec::new();
        BorshSerialize::serialize(&p, &mut bytes).unwrap();
        let mut b = block.clone();
        b.header.pow.pow_data = PowData::try_from(bytes).unwrap();
        b
    };
    let view_of = |b: &AgcBlock| MoneroPowData::from_header(&AgcHeaderView::new(&b.header, NET), &rules());

    // At the cap the size rule passes (the later rules judge the changed coinbase on their own terms).
    assert!(view_of(&with_extra_len(cap)).is_ok(), "an extra field of exactly the cap is within the size rule");
    match view_of(&with_extra_len(cap + 1)) {
        Err(MergeMineError::DeserializeError(m)) => assert!(m.contains("larger than allowed"), "{m}"),
        other => panic!("one over the cap: {other:?}"),
    }

    // The same refusal through the chain state, engines untouched.
    drop(s);
    let m = refused_after_rewriting_pow_data(|bytes| {
        let mut p = decoded(&honest_block_state().1);
        p.coinbase_tx_extra.0.resize(cap + 1, 0);
        bytes.clear();
        BorshSerialize::serialize(&p, bytes).unwrap();
    });
    assert!(matches!(&m, MergeMineError::DeserializeError(t) if t.contains("larger than allowed")), "{m:?}");
}

/// Bytes after a complete `pow_data`: refused `DeserializeError("N bytes leftover after deserialize")`.
#[test]
fn pow_refusal_bytes_left_over_after_the_pow_data_are_refused() {
    for extra in [1usize, 7] {
        let m = refused_after_rewriting_pow_data(|bytes| bytes.extend(std::iter::repeat(0u8).take(extra)));
        match &m {
            MergeMineError::DeserializeError(t) => assert!(t.contains(&format!("{extra} bytes leftover after deserialize")), "{t}"),
            other => panic!("{other:?}"),
        }
    }
}

/// A `pow_data` that decodes but is not the canonical encoding of what it decodes to (the aux proof's path bitmap, `0`, spelled `80 00`):
/// refused `SerializedPowDataDoesNotMatch`. Without the check one RandomX solution would back two header hashes.
#[test]
fn pow_refusal_a_non_canonical_reserialization_is_refused() {
    let m = refused_after_rewriting_pow_data(|bytes| {
        // The honest one-chain aux proof ends `00 00` (no branch, bitmap 0). Respell the bitmap's 0 in two varint groups.
        assert_eq!(&bytes[bytes.len() - 2..], &[0, 0], "the honest aux proof is an empty branch and a zero bitmap");
        bytes.pop();
        bytes.extend_from_slice(&[0x80, 0x00]);
    });
    assert!(matches!(m, MergeMineError::SerializedPowDataDoesNotMatch(_)), "{m:?}");
}

// ---- Task 3: a two-chain tag on AGC's real aux id -------------------------------------------------------------------------------

/// ⭐ AC 2: a tag declaring TWO chains, with the slot derived from `AgcChainState::aux_chain_id()`, verifies through `AgcChainState` when
/// AGC's leaf is where the nonce says (both leaf orders), and a proof built for the OTHER chain's slot is refused by name with the engines
/// untouched. (Every live miner today writes one-chain tags; a real pool will not.)
#[test]
fn two_chain_tag_on_the_real_aux_id_verifies_in_both_leaf_orders_and_the_other_slot_does_not() {
    for our_leaf in [0u8, 1u8] {
        let rules = rules();
        let tag_for = |s: &AgcChainState<ModelCheck>, declared_leaf: u8| TwoChainTag { aux_chain_id: s.aux_chain_id(), our_leaf, declared_leaf };
        let remine = |s: &AgcChainState<ModelCheck>, mut b: AgcBlock, declared_leaf: u8| {
            let hash = b.header.merge_mining_hash_for_network(NET);
            b.header.pow = monero_pow_for_two_chains(&rules, b.header.height, hash, &seed_for_height(1), None, tag_for(s, declared_leaf));
            b
        };

        let mut s = started(ModelCheck::default());
        let base = build(&mut s, Build::new(Vec::new(), 10));

        // The proof built for the other chain's slot: the tree is right, the nonce says AGC is elsewhere.
        let wrong = remine(&s, base.clone(), 1 - our_leaf);
        assert_eq!(decoded(&wrong).aux_chain_merkle_proof.branch().len(), 1, "a real two-leaf proof, not the one-chain shortcut");
        let before = fingerprint(&s);
        let e = s.apply_block(&wrong).expect_err("AGC's hash is not at the leaf the nonce assigns");
        match &e {
            AgcStateError::Header(ValidationError::MergeMineError(MergeMineError::ValidationError(m))) => {
                assert!(m.contains("is assigned position"), "leaf {our_leaf}: {m}")
            },
            other => panic!("leaf {our_leaf}: the wrong reason: {other:?}"),
        }
        assert_eq!(fingerprint(&s), before, "leaf {our_leaf}: engines untouched");

        // The honest slot verifies, on the real id.
        let honest = remine(&s, base, our_leaf);
        s.apply_block(&honest).unwrap_or_else(|e| panic!("leaf {our_leaf}: the honest two-chain tag is refused: {e:?}"));
        assert_eq!(s.tip().unwrap().unwrap().height, 1);
    }
}

// ---- Story 12.18 (V12.2-2): the push door -----------------------------------------------------------------------------------------

/// A below-target block and the state that refuses it, ground the way the tests above grind.
fn below_target_push() -> (AgcChainState<ModelCheck>, Vec<u8>) {
    let rules = rules_at(D);
    let mut s = state_with(rules.clone());
    let base = build(&mut s, Build::new(Vec::new(), 10));
    let bad = (0..GRIND_LIMIT)
        .map(|n| with_monero_nonce(&rules, base.clone(), n))
        .find(|b| achieved_by(&s, &rules, b) < D)
        .expect("a nonce missing the target");
    let bytes = bad.to_bytes().expect("bytes");
    (s, bytes)
}

/// Vikram's R2 (V12.2-2): what the host does for a pushed block (the gate, then `apply_after_gate`) costs ONE RandomX hash when the header
/// misses its target, and one again on a resend (a failed verdict is never cached). It cost two.
#[test]
fn vikram_12_2_a_below_target_push_costs_one_hash_across_the_gate_and_the_engine() {
    use crate::agc_service::header_gate::{apply_after_gate, block_header_gate, BlockGate};
    let (mut s, bytes) = below_target_push();
    for offer in ["first", "resend"] {
        let before = s.hooks.pow_verifications.get();
        let gate = block_header_gate(&s, 0, &bytes);
        assert!(matches!(gate, BlockGate::PowRefused(_)), "{offer}: {gate:?}");
        assert!(apply_after_gate(&mut s, gate, &bytes).is_err());
        assert_eq!(s.hooks.pow_verifications.get() - before, 1, "{offer}: one refused header, one RandomX hash");
    }
}

/// Rule 1 / 3: skipping the engine drops no consequence. The answer is the ENGINE's own error for the same bytes (the same text), and it is
/// the class that bans the sender (`is_bad_proof_of_work`); nothing was applied or listed.
#[test]
fn a_gate_pow_refusal_still_penalises_the_sender() {
    use crate::agc_service::header_gate::{apply_after_gate, block_header_gate};
    let (mut s, bytes) = below_target_push();
    let gate = block_header_gate(&s, 0, &bytes);
    let skipped = apply_after_gate(&mut s, gate, &bytes).expect_err("refused");
    let engine = s.apply_block_bytes(&bytes).expect_err("the engine refuses the same bytes");
    assert_eq!(format!("{skipped:?}"), format!("{engine:?}"), "the same error the engine gives");
    assert!(skipped.is_bad_proof_of_work(), "it is the ban class");
    assert_eq!(s.tip().unwrap().unwrap().height, 0);
}

/// The control: a block whose header reaches its target passes the gate (`Pass`), and `apply_after_gate` hands it to the engine, which applies
/// it exactly as before (the staging path is unchanged).
#[test]
fn a_block_that_misses_nothing_at_the_gate_still_reaches_the_engine() {
    use crate::agc_service::header_gate::{apply_after_gate, block_header_gate, BlockGate};
    let rules = rules_at(D);
    let mut s = state_with(rules.clone());
    let base = build(&mut s, Build::new(Vec::new(), 10));
    let good = (0..GRIND_LIMIT)
        .map(|n| with_monero_nonce(&rules, base.clone(), n))
        .find(|b| achieved_by(&s, &rules, b) >= D)
        .expect("a nonce reaching the target");
    let bytes = good.to_bytes().expect("bytes");
    let gate = block_header_gate(&s, 0, &bytes);
    assert!(matches!(gate, BlockGate::Pass), "{gate:?}");
    apply_after_gate(&mut s, gate, &bytes).expect("applied exactly as before");
    assert_eq!(s.tip().unwrap().unwrap().height, 1);
}

/// Rule 6: a below-target block padded OVER the byte cap is not `PowRefused`: the engine asks the cap first and answers `OverTheByteCap`, which
/// is no ban, so the gate must leave it to the engine. RED if the size clause of `block_header_gate`
/// (`received_bytes_within_caps`) is dropped.
#[test]
fn a_gate_pow_refusal_is_not_answered_for_a_block_over_the_byte_cap() {
    use crate::agc_service::header_gate::{apply_after_gate, block_header_gate, BlockGate};
    let (mut s, mut bytes) = below_target_push();
    let max = s.max_block_bytes().expect("the cap");
    let max_whole = s.max_whole_block_bytes().expect("the bound before a decode");
    let header = crate::agc_service::header_gate::header_bytes_of(&bytes).expect("a header").len();
    // Story 17.18: over the cap in either way: one byte of fee weight (what follows the header) past `max_block_bytes`, and one byte past
    // the bound on the whole length.
    for len in [header + max as usize + 1, max_whole as usize + 1] {
        bytes.resize(len, 0);
        let gate = block_header_gate(&s, 0, &bytes);
        assert!(matches!(gate, BlockGate::Refused), "{len}: {gate:?}");
        let e = apply_after_gate(&mut s, gate, &bytes).expect_err("over the cap");
        assert!(matches!(e, AgcStateError::OverTheByteCap { .. }), "{len}: {e:?}");
        assert!(!e.is_bad_proof_of_work(), "an over-cap block is no ban");
    }
}

/// A poisoned state is the engine's to report (a machine fault is never a ban): the gate does not answer `PowRefused` for it.
#[test]
fn a_gate_pow_refusal_is_not_answered_by_a_poisoned_state() {
    use crate::agc_service::header_gate::{apply_after_gate, block_header_gate, BlockGate};
    let (mut s, bytes) = below_target_push();
    s.poison("a test poisoned this state".into());
    let gate = block_header_gate(&s, 0, &bytes);
    assert!(!matches!(gate, BlockGate::PowRefused(_)), "{gate:?}");
    let e = apply_after_gate(&mut s, gate, &bytes).expect_err("poisoned");
    assert!(matches!(e, AgcStateError::Poisoned(_)), "{e:?}");
    assert!(!e.is_bad_proof_of_work());
}
