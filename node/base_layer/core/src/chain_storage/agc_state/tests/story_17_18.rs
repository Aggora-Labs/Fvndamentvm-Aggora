// Copyright 2026. The AggoraCoin Project
//
// Story 17.18 (D-829 A4, DR-3): **the header leaves the fee weight.** A block's fee weight is its encoded length minus its header's (`pow_data`
// included). The width penalty, both median windows, the 2x-median limit, the template and the supply audit read it; the 2^25 B ceiling stays on
// the whole encoding, and every check made from RECEIVED bytes before a decode allows the largest header on top.
//   cd node && cargo test --release -p tari_core --lib -- --test-threads=1 \
//     empty_block_under_a_44052_header width_penalty_within_fees_at_fee_weight story_17_18
use async_trait::async_trait;
use tari_comms::protocol::rpc::mock::RpcRequestMock;
use tari_transaction_components::consensus::consensus_constants::MAX_MONERO_COINBASE_PREFIX_SIZE;

use super::*;
use crate::{
    agc_service::{
        build_template,
        item_relay::{PUSH_ADDED, PUSH_NEEDS_PAYMENTS, PUSH_REFUSED},
        AgcMempool,
        PreparedPush,
    },
    base_node::sync::agc_sync::{
        chunk_piece,
        start_piece,
        AgcSyncError,
        AgcSyncPeer,
        AgcSyncRpcService,
        AgcSyncService,
        AgcSynchronizer,
        BlockAsk,
        BlockReassembly,
        PieceReservations,
        ReassemblyLimits,
        Step,
    },
    blocks::genesis_block::get_agc_genesis_block,
    chain_storage::{
        chain_model_driver::{
            ChainModelDriver,
            DrivenBlock,
            DrivenForkChoice,
            DrivenPooled,
            DrivenReorg,
            DrivenTemplate,
            DrivenTip,
            DriverError,
            DriverHealth,
        },
        foundation::foundation_note_opening,
    },
    proof_of_work::monero_rx::CoinbaseTxPrefix,
    proto,
    proto::base_node::{AgcPushBlockRequest, AgcPushCompactRequest},
    test_helpers::{create_peer_manager, merge_mining::monero_pow_with_coinbase_prefix},
};

/// The bytes a header takes when its Monero coinbase prefix is `prefix` bytes (the length does not depend on what is mined).
fn header_len_with_prefix<V: PaymentCheck>(s: &AgcChainState<V>, prefix: usize) -> usize {
    let mut header = header_for(s, [0; 32], FixedHash::zero());
    header.pow = monero_pow_with_coinbase_prefix(&rules(), header.height, FixedHash::zero(), &seed_for_height(1), prefix);
    borsh::to_vec(&header).unwrap().len()
}

/// A real merge-mined header over these roots whose coinbase prefix is `prefix` bytes.
fn mined_under_prefix<V: PaymentCheck>(s: &AgcChainState<V>, note_root: Field, body_root: FixedHash, prefix: usize) -> AgcBlockHeader {
    let mut header = header_for(s, note_root, body_root);
    let hash = header.merge_mining_hash_for_network(NET);
    header.pow = monero_pow_with_coinbase_prefix(&rules(), header.height, hash, &seed_for_height(1), prefix);
    header
}

/// A block of `payments` (judged by the preview) under a header whose coinbase prefix is `prefix` bytes.
fn block_under_prefix<V: PaymentCheck>(
    s: &mut AgcChainState<V>,
    payments: Vec<PaymentTransaction>,
    seed: u64,
    prefix: usize,
) -> Result<AgcBlock, AgcStateError> {
    let body = AgcBlockBody { coinbase: Some(CoinbaseOutput::new(small(seed), tag(seed)).unwrap()), payments, ..Default::default() };
    let header_len = header_len_with_prefix(s, prefix);
    let preview = s.preview_body(&body, header_len)?;
    let header = mined_under_prefix(s, preview.note_root, preview.body_root, prefix);
    assert_eq!(borsh::to_vec(&header).unwrap().len(), header_len, "the declared header is the mined one");
    Ok(AgcBlock { header, body })
}

/// `n` payments, each paying exactly what the fee rule demands (`FEE_PRICE_PER_BYTE` x its wire size).
fn floor_fee_payments(n: u64, root: Field, base: u64) -> Vec<PaymentTransaction> {
    (0..n)
        .map(|i| {
            let mut p = payment(base + i, root);
            p.fee = u64::try_from(phase1_math::FEE_PRICE_PER_BYTE).unwrap() * u64::from(p.wire_size());
            p
        })
        .collect()
}

/// W1 (and W2): an empty block under a header carrying a 44,052 B coinbase prefix, at the floor median, is valid: no fee, no penalty.
#[test]
fn empty_block_under_a_44052_header_is_valid_at_the_floor_median() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let floor = phase1_math::MEDIAN_FLOOR_BYTES;
    assert_eq!(s.widths().unwrap().effective_median().unwrap(), floor);
    assert_eq!(floor, 27_230);
    assert_eq!(MAX_MONERO_COINBASE_PREFIX_SIZE, 44_052);

    // The node's own coinbase-only template, for a miner that declares that header.
    let header_len = header_len_with_prefix(&s, MAX_MONERO_COINBASE_PREFIX_SIZE);
    assert!(header_len > MAX_MONERO_COINBASE_PREFIX_SIZE && header_len as u128 > floor);
    let cb = CoinbaseOutput::new(small(700), tag(700)).unwrap();
    let pool = AgcMempool::new(ModelCheck::default());
    let template = build_template(&pool, &mut s, &cb, header_len).expect("a coinbase-only template under a full header");
    assert!(template.payments.is_empty() && template.two_input_payments.is_empty() && template.degraded_after.is_none());
    assert_eq!(template.preview.width_penalty, 0);

    let header = mined_under_prefix(&s, template.preview.note_root, template.preview.body_root, MAX_MONERO_COINBASE_PREFIX_SIZE);
    assert!(header.pow.pow_data.len() > MAX_MONERO_COINBASE_PREFIX_SIZE);
    let block = AgcBlock { header, body: AgcBlockBody { coinbase: Some(cb), ..Default::default() } };
    let whole = block.encoded_len().unwrap() as u128;

    // W2: the same block under the old weight (the whole encoding) owes a penalty it has no fee to pay, so it was invalid.
    let reward = phase1_math::block_reward(s.record(3).unwrap().unwrap().generated_after);
    assert!(phase1_math::width_penalty(whole, floor) > 0, "{whole} B is above the floor");
    assert_eq!(phase1_math::coinbase_with_width_penalty(reward, 0, whole, floor), None);

    let applied = s.apply_block_bytes(&block.to_bytes().unwrap()).expect("valid");
    assert_eq!((applied.width_penalty, applied.coinbase_amount), (0, reward), "zero fees, zero penalty, the whole reward");
    assert_eq!(s.widths().unwrap().raw_width_at(4).unwrap(), whole - header_len as u128, "the window holds the fee weight");
}

/// W3, W4: with the fees the fee rule demands, the penalty is at most the fees at and above the median, whatever the header's length.
#[test]
fn width_penalty_within_fees_at_fee_weight() {
    let floor = phase1_math::MEDIAN_FLOOR_BYTES;
    // 12 payments: a fee weight below the median. 37: just above it (36 x 751 B + 92 B is 27,128, under the floor of 27,230). 72: the most a block at the floor holds
    // ((54,460 - 92) / 751). Story 24.7a: the payment is 751 B, where it was 778 B (35 and 69).
    for (count, prefix) in [(12u64, Some(MAX_MONERO_COINBASE_PREFIX_SIZE)), (37, None), (37, Some(MAX_MONERO_COINBASE_PREFIX_SIZE)), (72, None), (72, Some(MAX_MONERO_COINBASE_PREFIX_SIZE))] {
        let mut s = started(ModelCheck::default());
        extend(&mut s, 3, 10);
        let root = root_now(&s);
        let payments = floor_fee_payments(count, root, 100);
        let fees: u128 = payments.iter().map(|p| u128::from(p.fee)).sum();
        let block = match prefix {
            Some(len) => block_under_prefix(&mut s, payments, 20, len).unwrap_or_else(|e| panic!("{count} payments under a {len} B prefix: {e:?}")),
            None => build(&mut s, Build::new(payments, 20)),
        };
        let header_len = borsh::to_vec(&block.header).unwrap().len() as u128;
        let fee_weight = block.encoded_len().unwrap() as u128 - header_len;
        let applied = s.apply_block(&block).unwrap_or_else(|e| panic!("{count} payments: {e:?}"));
        assert_eq!(applied.width_penalty, phase1_math::width_penalty(fee_weight, floor), "{count} payments: the penalty is the fee weight's");
        assert!(applied.width_penalty <= fees, "{count} payments: {} > {fees}", applied.width_penalty);
        if fee_weight >= floor {
            assert!(count >= 37 && applied.width_penalty > 0);
            assert!(applied.width_penalty <= phase1_math::WIDTH_PENALTY_C1 * (fee_weight - floor), "at most the fee price on the bytes above");
            assert!(phase1_math::width_penalty_within_fees_above_median(fee_weight, floor));
        } else {
            assert_eq!((count, applied.width_penalty), (12, 0));
            // under the old weight (the whole encoding) these fees do not cover the penalty
            assert!(phase1_math::width_penalty(fee_weight + header_len, floor) > fees);
        }
    }
}

// ---- the one helper -------------------------------------------------------------------------------------------------------------------

/// The fee weight is the encoded length minus the header's, from one helper, whatever the header and the body.
#[test]
fn fee_weight_is_encoded_len_minus_header_len() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let root = root_now(&s);
    let plain = build(&mut s, Build::new(floor_fee_payments(3, root, 100), 20).with_two_input(vec![two_input(1, root)]));
    let large = block_under_prefix(&mut s, floor_fee_payments(3, root, 100), 20, MAX_MONERO_COINBASE_PREFIX_SIZE).unwrap();
    let genesis = get_agc_genesis_block(NET);
    for block in [&plain, &large, &genesis] {
        let header_len = borsh::to_vec(&block.header).unwrap().len();
        let wire = block.to_bytes().unwrap().len();
        assert_eq!(block.encoded_len().unwrap(), wire);
        assert_eq!(block.fee_weight().unwrap(), block.encoded_len().unwrap() - header_len);
        assert_eq!(block.fee_weight().unwrap(), block.body.encoded_len(block.header.version).unwrap());
    }
    assert!(borsh::to_vec(&large.header).unwrap().len() > 44_052);
    assert_eq!(plain.fee_weight().unwrap(), large.fee_weight().unwrap() + crate::validation::payment::PAIR_TWO_INPUT_WIRE_LEN, "the header changes no weight: only the extra two-input payment does");
}

/// W8: the worst case of every part of a header, serialized by the real encoders, is exactly the bound the compile-time assert uses; the
/// coinbase prefix, the RandomX key and a merkle proof's hash count are each shown to refuse one more (the extra field's bound is a consensus
/// constant, asserted equal here and not exercised); and that header with an empty body is under the ceiling.
#[test]
fn largest_header_plus_empty_body_fits_the_ceiling() {
    use borsh::{BorshDeserialize, BorshSerialize};
    use monero::{consensus::Encodable, VarInt};
    use tari_transaction_components::{consensus::NetworkConsensus, tari_proof_of_work::PowData};

    use crate::{
        blocks::agc_block::{AGC_HEADER_FIXED_BYTES, AGC_MAX_COINBASE_EXTRA_BYTES, EMPTY_BODY_BYTES, MAX_AGC_HEADER_BYTES, MAX_AGC_POW_DATA_BYTES, MAX_BLOCK_BYTES},
        proof_of_work::monero_rx::{CoinbasePrefixMode, FixedByteArray, MoneroPowData},
    };

    for network in [Network::MainNet, Network::TestNet, Network::LocalNet] {
        for constants in NetworkConsensus::from(network).create_consensus_constants() {
            assert_eq!(constants.max_extra_field_size(), AGC_MAX_COINBASE_EXTRA_BYTES, "{network}: the extra field's bound");
            assert!(constants.derive_monero_coinbase_hasher(), "{network}: the prefix travels as bytes");
        }
    }
    assert!(CoinbaseTxPrefix::try_from(vec![0u8; MAX_MONERO_COINBASE_PREFIX_SIZE + 1]).is_err());
    let mut long_key = vec![61u8];
    long_key.extend_from_slice(&[1; 61]);
    assert!(FixedByteArray::try_from_slice(&long_key).is_err(), "a 61 B RandomX key is refused");

    // The worst case of every part, in `pow_data`'s own order, each written by its real encoder where it has a public one. A merkle proof is
    // its hash count, the hashes, and the path bitmap at its widest `u32` VarInt.
    let worst = |hashes: u8| {
        let mut proof = vec![hashes];
        proof.extend(std::iter::repeat(0u8).take(usize::from(hashes) * 32));
        proof.extend_from_slice(&[0xff, 0xff, 0xff, 0xff, 0x0f]);
        let mut out = Vec::new();
        monero::BlockHeader {
            major_version: VarInt(u64::MAX),
            minor_version: VarInt(u64::MAX),
            timestamp: VarInt(u64::MAX),
            prev_id: monero::Hash::from_slice(&[0xff; 32]),
            nonce: u32::MAX,
        }
        .consensus_encode(&mut out)
        .unwrap();
        out.push(60);
        out.extend_from_slice(&[1; 60]);
        BorshSerialize::serialize(&u16::MAX, &mut out).unwrap();
        out.extend_from_slice(&[0xff; 32]);
        out.extend_from_slice(&proof);
        BorshSerialize::serialize(&vec![7u8; MAX_MONERO_COINBASE_PREFIX_SIZE], &mut out).unwrap();
        BorshSerialize::serialize(&vec![1u8; AGC_MAX_COINBASE_EXTRA_BYTES], &mut out).unwrap();
        out.extend_from_slice(&proof);
        out
    };
    let decode = |bytes: &[u8]| {
        let mut reader = bytes;
        MoneroPowData::deserialize_with_mode(&mut reader, CoinbasePrefixMode::Derived).map(|d| (d, reader.len()))
    };
    assert!(decode(&worst(32)).is_err(), "32 hashes in a merkle proof are refused");
    let pow_data = worst(31);
    let (decoded, left) = decode(&pow_data).expect("the verifier's decoder takes the worst case");
    assert_eq!(left, 0);
    let mut again = Vec::new();
    BorshSerialize::serialize(&decoded, &mut again).unwrap();
    assert_eq!(again, pow_data, "it is canonical: the re-encoding the verifier demands is these bytes");
    assert_eq!(pow_data.len(), MAX_AGC_POW_DATA_BYTES);

    let s = started(ModelCheck::default());
    let mut header = header_for(&s, [0xff; 32], FixedHash::from([0xff; 32]));
    assert_eq!(borsh::to_vec(&header).unwrap().len(), AGC_HEADER_FIXED_BYTES, "a header with no pow_data");
    header.pow.pow_data = PowData::try_from(pow_data).expect("PowData holds it");
    assert_eq!(borsh::to_vec(&header).unwrap().len(), MAX_AGC_HEADER_BYTES);
    assert_eq!(MAX_AGC_HEADER_BYTES, 46_544);
    let body = AgcBlockBody { coinbase: Some(CoinbaseOutput::new(small(700), tag(700)).unwrap()), ..Default::default() };
    assert_eq!(body.encoded_len(0).unwrap(), EMPTY_BODY_BYTES);
    let block = AgcBlock { header, body };
    assert_eq!(block.encoded_len().unwrap(), MAX_AGC_HEADER_BYTES + EMPTY_BODY_BYTES);
    assert!(block.to_bytes().unwrap().len() <= MAX_BLOCK_BYTES);
    // The PowData TYPE is wider than any valid header's: a decoder takes up to 65,535 B, the proof-of-work check does not (DW-1236).
    assert_eq!(PowData::default().max_size(), 65_535);
    assert!(PowData::default().max_size() > MAX_AGC_POW_DATA_BYTES);
}

// ---- the ceiling and the pre-decode bound -----------------------------------------------------------------------------------------------

/// W5: the ceiling stays on the whole encoding. With a median at half the ceiling the cap on the fee weight IS the ceiling: a body at that cap
/// under any header is over the ceiling and refused, by the rule and from the bytes' length.
#[test]
fn story_17_18_a_body_at_the_cap_whose_whole_block_passes_the_ceiling_is_refused() {
    use crate::{blocks::agc_block::max_whole_block_bytes, chain_storage::block_width::BlockWidthWindows};
    let ceiling = phase1_math::BLOCK_CEILING_BYTES;
    let mut s = mem_state(ModelCheck::default());
    s.widths = BlockWidthWindows::in_memory_with_prefill(ceiling / 2);
    s.apply_genesis().expect("genesis");
    assert_eq!(s.max_block_bytes().unwrap(), ceiling, "2M is the ceiling");
    assert_eq!(s.max_whole_block_bytes().unwrap(), ceiling, "the header's allowance never passes the ceiling");
    s.check_byte_cap(ceiling - 127, ceiling).expect("a whole block exactly at the ceiling");
    for whole in [ceiling + 1, ceiling + 46_544] {
        assert!(matches!(
            s.check_byte_cap(ceiling, whole),
            Err(AgcStateError::OverTheByteCap { bytes, max }) if bytes == whole && max == ceiling
        ));
    }
    let bytes = vec![0u8; usize::try_from(ceiling).unwrap() + 1];
    assert!(matches!(s.apply_block_bytes(&bytes), Err(AgcStateError::OverTheByteCap { max, .. }) if max == ceiling));
    // The preview (the template's judge) has no received bytes to bound: it holds the DECLARED header plus the body against the ceiling.
    let root_before = root_now(&s);
    let body = AgcBlockBody { coinbase: Some(CoinbaseOutput::new(small(21), tag(21)).unwrap()), ..Default::default() };
    let over = ceiling as usize;
    assert!(matches!(
        s.preview_body(&body, over),
        Err(AgcStateError::OverTheByteCap { bytes, max }) if bytes == ceiling + empty_body_bytes() && max == ceiling
    ));
    s.preview_body(&body, over - empty_body_bytes() as usize).expect("a whole block exactly at the ceiling");
    assert_eq!(root_now(&s), root_before, "a preview changes nothing");
    // and the bound is the cap plus the largest header wherever that is under the ceiling
    assert_eq!(max_whole_block_bytes(54_460), 54_460 + 46_544);
    assert_eq!(max_whole_block_bytes(ceiling - 1), ceiling);
    assert_eq!(max_whole_block_bytes(u128::MAX), ceiling);
}

/// The encoded length of a coinbase-only body.
fn empty_body_bytes() -> u128 {
    crate::blocks::agc_block::EMPTY_BODY_BYTES as u128
}

/// The Foundation key the exact-limit fixtures pad with (hybrid since Story 23.4).
fn padding_key() -> crate::chain_storage::authority_sig::test_keys::TestKey {
    crate::chain_storage::authority_sig::test_keys::TestKey::from_bytes(&[17u8; 32])
}

/// A block whose fee weight is `2 x floor + over` under a header with a 44,052 B coinbase prefix: 52 one-input payments, 9 two-input ones and one
/// Foundation payment whose purpose pads to the byte (Story 23.4: its hybrid signature is 7,856 B longer than the Ed25519 one, so 8 and 2 fewer payments than before;
/// Story 24.7a: the payments are 751 B and 793 B, 27 and 29 B shorter, so 2 more one-input payments and 109 B more of purpose than 50 and 46). `unchecked` skips the preview's judgement (a block the state must refuse).
fn block_at_the_cap<V: PaymentCheck>(s: &mut AgcChainState<V>, over: usize, unchecked: bool) -> AgcBlock {
    block_at_the_cap_under(s, over, unchecked, MAX_MONERO_COINBASE_PREFIX_SIZE)
}

/// [`block_at_the_cap`] under a header whose coinbase prefix is `prefix` bytes.
fn block_at_the_cap_under<V: PaymentCheck>(s: &mut AgcChainState<V>, over: usize, unchecked: bool, prefix: usize) -> AgcBlock {
    let root = root_now(s);
    let body = AgcBlockBody {
        coinbase: Some(CoinbaseOutput::new(small(20), tag(20)).unwrap()),
        payments: (0..52).map(|i| payment(100 + i, root)).collect(),
        two_input_payments: (0..9).map(|i| two_input(i, root)).collect(),
        foundation_payments: vec![super::foundation_payment::pay(0, 1_000_000_000, &vec![b'a'; 155 + over], &[(0, &padding_key())])],
        ..Default::default()
    };
    assert_eq!(body.encoded_len(0).unwrap(), 54_460 + over);
    let (note_root, body_root) = if unchecked {
        let tip = s.tip().unwrap().expect("a tip");
        let matured = s.matured_coinbase(tip.height + 1).expect("matured");
        let mut leaves = body.note_leaves_for_network(NET, tip.height + 1, matured.as_ref()).expect("leaves");
        let opening = foundation_note_opening(&mut s.hasher, &body.foundation_payments[0], tip.height + 1, s.blocks_per_epoch).unwrap();
        leaves.push(opening.leaf());
        s.stage_roots(&tip, &body, &leaves, 0).expect("roots")
    } else {
        let header_len = header_len_with_prefix(s, prefix);
        let preview = s.preview_body(&body, header_len).expect("a body at the cap is within it");
        (preview.note_root, preview.body_root)
    };
    let header = mined_under_prefix(s, note_root, body_root, prefix);
    AgcBlock { header, body }
}

/// Installs the padding key as this thread's Foundation signer set, then gives a state at height 3.
fn state_that_can_pad() -> (AgcChainState<ModelCheck>, Vec<AgcBlock>, crate::chain_storage::foundation::TestSignerSetGuard) {
    let guard = super::foundation_payment::install(&[padding_key()], 1);
    let mut s = started(ModelCheck::default());
    let blocks = extend(&mut s, 3, 10);
    (s, blocks, guard)
}

/// W6, W12 (the apply and the gate): a block whose fee weight is exactly `2 x M` is accepted under a small and under the largest header; one byte
/// more of fee weight passes the length bound and is refused after the header is decoded; one byte past the length bound is refused from the
/// length; and a failed proof of work on a long, in-cap block is still the gate's `PowRefused`.
#[test]
fn story_17_18_the_fee_weight_cap_and_the_pre_decode_bound_to_the_byte() {
    use crate::agc_service::header_gate::{block_header_gate, BlockGate};
    let (mut s, _, _guard) = state_that_can_pad();
    let cap = s.max_block_bytes().unwrap();
    let whole_bound = s.max_whole_block_bytes().unwrap();
    assert_eq!((cap, whole_bound), (54_460, 54_460 + 46_544));

    let over = block_at_the_cap(&mut s, 1, true);
    let bytes = over.to_bytes().unwrap();
    assert!(bytes.len() as u128 <= whole_bound, "it passes the length bound");
    for refused in [s.apply_block_bytes(&bytes).unwrap_err(), s.apply_block(&over).unwrap_err()] {
        assert!(matches!(refused, AgcStateError::OverTheByteCap { bytes: 54_461, max: 54_460 }), "{refused:?}");
    }
    assert!(!s.received_bytes_within_caps(&bytes));
    let junk = vec![0u8; whole_bound as usize + 1];
    assert!(matches!(s.apply_block_bytes(&junk), Err(AgcStateError::OverTheByteCap { bytes, max }) if bytes == whole_bound + 1 && max == whole_bound));

    let block = block_at_the_cap(&mut s, 0, false);
    let bytes = block.to_bytes().unwrap();
    assert!(bytes.len() as u128 > cap + 44_052, "the whole block is far longer than 2M: {} B", bytes.len());
    // a proof of work for another header, on a long in-cap block: the gate says so (before this story's bound it only said Refused)
    let mut forged = block.clone();
    forged.header.pow = monero_pow_with_coinbase_prefix(&rules(), 4, FixedHash::from([7u8; 32]), &seed_for_height(1), MAX_MONERO_COINBASE_PREFIX_SIZE);
    let gate = block_header_gate(&s, 3, &forged.to_bytes().unwrap());
    assert!(matches!(gate, BlockGate::PowRefused(_)), "{gate:?}");
    assert!(matches!(block_header_gate(&s, 3, &bytes), BlockGate::Pass));
    assert!(!s.is_bad_block_bytes(&bytes));
    let applied = s.apply_block_bytes(&bytes).expect("accepted");
    assert_eq!(applied.width_penalty, phase1_math::width_penalty(54_460, 27_230));
    assert_eq!(applied.width_penalty, phase1_math::WIDTH_PENALTY_C1 * 27_230, "the most a block at the floor can owe");
    assert_eq!(s.widths().unwrap().raw_width_at(4).unwrap(), 54_460);
    assert_eq!(s.record(4).unwrap().unwrap().block_bytes, 54_460);
}

/// W6: the same block at exactly `2 x M` of fee weight under a SMALL header is accepted, as before the story.
#[test]
fn story_17_18_a_block_at_the_cap_under_a_small_header_is_accepted() {
    let (mut s, _, _guard) = state_that_can_pad();
    let block = block_at_the_cap_under(&mut s, 0, false, 500);
    let bytes = block.to_bytes().unwrap();
    assert_eq!(block.fee_weight().unwrap() as u128, s.max_block_bytes().unwrap());
    assert!(bytes.len() < 54_460 + 1_500, "a small header: {} B in all", bytes.len());
    let applied = s.apply_block_bytes(&bytes).expect("accepted");
    assert_eq!(applied.width_penalty, phase1_math::width_penalty(54_460, 27_230));
    assert_eq!(s.widths().unwrap().raw_width_at(4).unwrap(), 54_460);
}

/// Vikram's F1 (I-10, Story 2.15): the push door admits a block up to a header over the cap, so the gate itself must ask the size rules: a
/// block over the FEE-WEIGHT cap, with a real proof of work and a matching body, is never staged (the engine refuses it without listing it,
/// so a `Pass` would cost a write and two fsyncs on every resend).
#[test]
fn story_17_18_the_gate_stages_nothing_for_a_block_over_the_fee_weight_cap() {
    use crate::agc_service::header_gate::{block_header_gate, BlockGate};
    let (mut s, _, _guard) = state_that_can_pad();
    let over = block_at_the_cap_under(&mut s, 1, true, 500);
    let bytes = over.to_bytes().unwrap();
    assert!(bytes.len() as u128 <= s.max_whole_block_bytes().unwrap(), "the push door admits it");
    assert!(matches!(s.apply_block_bytes(&bytes), Err(AgcStateError::OverTheByteCap { .. })));
    assert!(!s.is_bad_block_bytes(&bytes), "never listed");
    let gate = block_header_gate(&s, 3, &bytes);
    assert!(matches!(gate, BlockGate::Refused), "the host would stage and fsync it on every resend: {gate:?}");

    // The size rules come first: the same over-cap block with a FAILING proof of work costs no header check at all, where an in-cap one does.
    let forged = |block: &AgcBlock| {
        let mut f = block.clone();
        f.header.pow = monero_pow_with_coinbase_prefix(&rules(), 4, FixedHash::from([7u8; 32]), &seed_for_height(1), 500);
        f.to_bytes().unwrap()
    };
    let before = header_authentications();
    let gate = block_header_gate(&s, 3, &forged(&over));
    assert!(matches!(gate, BlockGate::Refused), "{gate:?}");
    assert_eq!(header_authentications(), before, "an over-cap block is refused before its proof of work is measured");
    let in_cap = block_at_the_cap_under(&mut s, 0, false, 500);
    let gate = block_header_gate(&s, 3, &forged(&in_cap));
    assert!(matches!(gate, BlockGate::PowRefused(_)), "{gate:?}");
    assert_eq!(header_authentications(), before + 1, "the counter sees the check an in-cap block costs");
}

// ---- the windows and the audit ----------------------------------------------------------------------------------------------------------

/// W7, W9: after more than half a short window of blocks under 44 KB headers, both windows hold fee weights (the short median is an empty body's
/// 92 B, where whole lengths would have widened `M` above the floor), and the supply audit replaying those blocks, and one wide block under the
/// same header, derives the node's own weights, penalties and coinbases.
#[test]
fn story_17_18_large_headers_never_widen_a_median_and_the_audit_agrees() {
    let mut s = started(ModelCheck::default());
    let mut blocks = Vec::new();
    let empties = phase1_math::SHORT_WINDOW_BLOCKS / 2 + 5;
    for i in 0..empties {
        let block = block_under_prefix(&mut s, Vec::new(), 1_000 + i, MAX_MONERO_COINBASE_PREFIX_SIZE).unwrap();
        s.apply_block(&block).expect("an empty block under a large header");
        blocks.push(block);
    }
    let widths = s.widths().unwrap();
    assert_eq!(widths.short_median().unwrap(), 92, "the short window holds empty bodies");
    assert_eq!(widths.effective_median().unwrap(), phase1_math::MEDIAN_FLOOR_BYTES);
    assert_eq!(widths.long_term_median().unwrap(), phase1_math::MEDIAN_FLOOR_BYTES);
    for (i, block) in blocks.iter().enumerate() {
        let h = i as u64 + 1;
        assert!(block.encoded_len().unwrap() > 44_052);
        assert_eq!(s.widths().unwrap().raw_width_at(h).unwrap(), 92, "height {h}");
        assert_eq!(s.record(h).unwrap().unwrap().block_bytes, 92, "height {h}: the chain index names the same weight");
    }

    let root = root_now(&s);
    let wide = block_under_prefix(&mut s, floor_fee_payments(50, root, 100), 20, MAX_MONERO_COINBASE_PREFIX_SIZE).unwrap();
    let applied = s.apply_block(&wide).expect("a wide block under a large header");
    assert!(applied.width_penalty > 0);
    blocks.push(wide);

    let totals = crate::chain_storage::agc_state::audit::audit_note_pool(&s, &blocks).expect("the audit replays the node's chain");
    assert_eq!(totals.len(), blocks.len());
    let mut fold = crate::chain_storage::agc_state::audit::fold_for_network(NET);
    for block in &blocks {
        let (_, _, facts) = fold.step_facts(block).unwrap();
        assert_eq!(facts.weight, block.fee_weight().unwrap() as u128);
        assert_eq!(facts.encoded_bytes, block.encoded_len().unwrap() as u128);
        if facts.height == blocks.len() as u64 {
            assert_eq!((facts.penalty, facts.coinbase), (applied.width_penalty, applied.coinbase_amount));
        }
    }
}

// ---- the reorg path and the bad-block list ------------------------------------------------------------------------------------------------

/// W12 on the reorg path: a branch holding the block at `2 x M` of fee weight under the 44,052 B prefix (its whole length far over its
/// parent's `2 x M`) is switched to; and when that block is on the OLD branch and the new one is refused, it is restored.
#[test]
fn story_17_18_a_reorg_applies_and_restores_a_block_longer_than_the_cap() {
    let (mut builder, prefix, _guard) = state_that_can_pad();
    let cap_parent = builder.max_block_bytes().unwrap();
    let long = block_at_the_cap(&mut builder, 0, false);
    assert!(long.encoded_len().unwrap() as u128 > cap_parent + 44_052);
    builder.apply_block(&long).expect("the long block");
    let mut branch = vec![long.clone()];
    branch.extend(extend(&mut builder, 1, 300));

    // onto it
    let mut s = started(ModelCheck::default());
    for b in &prefix {
        s.apply_block(b).expect("the shared prefix");
    }
    let old = extend(&mut s, 1, 400);
    let choice = s.choose_fork(3, &branch).expect("the heavier branch is chosen");
    let applied = s.reorg(&branch, choice).expect("switched");
    assert_eq!(applied.len(), 2);
    assert_eq!(s.widths().unwrap().raw_width_at(4).unwrap(), 54_460);
    assert!(!s.is_bad_block_bytes(&long.to_bytes().unwrap()));
    assert_eq!(fingerprint(&s), fingerprint(&builder), "the reorg and the direct apply agree");
    drop(old);

    // and back from a refused branch: three blocks, the last with a wrong note root, against the two that hold the long block.
    let mut other = started(ModelCheck::default());
    for b in &prefix {
        other.apply_block(b).expect("the shared prefix");
    }
    let mut bad = extend(&mut other, 2, 500);
    let stale_root = root_now(&other);
    let mut last = block_under_prefix(&mut other, Vec::new(), 600, 500).unwrap();
    last.header = mined_under_prefix(&other, stale_root, last.header.body_root, 500);
    bad.push(last);
    let before = fingerprint(&s);
    match s.reorg_or_restore(3, &bad, &branch).expect("judged") {
        ReorgOutcome::Refused { restored: true, .. } => {},
        o => panic!("the bad branch is refused after the rewind and the old one restored: {o:?}"),
    }
    assert_eq!(fingerprint(&s), before, "the long block is back");
    assert_eq!(s.widths().unwrap().raw_width_at(4).unwrap(), 54_460);
}

/// DW-309: a REFUSED block whose whole length is over `max_block_bytes(M)` (a long header) is listed, and the lookup the host's gate
/// asks says so, so a resend stages nothing.
#[test]
fn story_17_18_a_refused_block_longer_than_the_cap_is_still_found_on_the_bad_block_list() {
    use crate::agc_service::header_gate::{block_header_gate, BlockGate};
    let (mut s, _, _guard) = state_that_can_pad();
    let mut bad = block_at_the_cap(&mut s, 0, false);
    let stale_root = root_now(&s);
    bad.header = mined_under_prefix(&s, stale_root, bad.header.body_root, MAX_MONERO_COINBASE_PREFIX_SIZE);
    let bytes = bad.to_bytes().unwrap();
    assert!(bytes.len() as u128 > s.max_block_bytes().unwrap() + 44_052);
    assert!(!s.is_bad_block_bytes(&bytes), "not listed yet");
    s.apply_block_bytes(&bytes).expect_err("a wrong note root");
    assert!(s.is_bad_block_bytes(&bytes), "listed, and found by its bytes");
    let gate = block_header_gate(&s, 3, &bytes);
    assert!(matches!(gate, BlockGate::Refused), "{gate:?}");
}

// ---- the push and fetch paths ------------------------------------------------------------------------------------------------------------

type Job = Box<dyn FnOnce(&mut AgcChainState<ModelCheck>) + Send>;

/// A real engine on a thread of its own, behind the driver the push and sync paths use (the production host builds a real payment verifier, which
/// no test payment passes). It answers `max_block_bytes` from the engine and takes `max_whole_block_bytes` from the trait, as the host does.
struct EngineDriver {
    jobs: std::sync::Mutex<std::sync::mpsc::Sender<Job>>,
}

impl EngineDriver {
    /// A node at height 3 holding `blocks`, with the padding key as its Foundation signer.
    fn holding(blocks: Vec<AgcBlock>) -> std::sync::Arc<Self> {
        let (tx, rx) = std::sync::mpsc::channel::<Job>();
        std::thread::spawn(move || {
            let _guard = super::foundation_payment::install(&[padding_key()], 1);
            let mut s = started(ModelCheck::default());
            for b in &blocks {
                s.apply_block(b).expect("the shared prefix");
            }
            while let Ok(job) = rx.recv() {
                job(&mut s);
            }
        });
        std::sync::Arc::new(Self { jobs: std::sync::Mutex::new(tx) })
    }

    fn ask<T: Send + 'static>(&self, f: impl FnOnce(&mut AgcChainState<ModelCheck>) -> T + Send + 'static) -> T {
        let (tx, rx) = std::sync::mpsc::channel();
        self.jobs.lock().unwrap().send(Box::new(move |s| tx.send(f(s)).unwrap())).unwrap();
        rx.recv().expect("the engine thread answers")
    }
}

fn model<T>(r: Result<T, AgcStateError>) -> Result<T, DriverError> {
    r.map_err(|e| DriverError::Model(Box::new(e)))
}

impl ChainModelDriver for EngineDriver {
    fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
        model(self.ask(|s| s.tip().map(|t| t.map(|t| DrivenTip { height: t.height, hash: t.hash }))))
    }

    fn apply_genesis(&self) -> Result<DrivenBlock, DriverError> {
        Err(DriverError::Unavailable("not used".into()))
    }

    fn apply_block_bytes(&self, bytes: Vec<u8>) -> Result<DrivenBlock, DriverError> {
        model(self.ask(move |s| {
            s.apply_block_bytes(&bytes).map(|a| DrivenBlock {
                height: a.height,
                hash: a.hash,
                note_root: a.note_root,
                leaves_appended: a.leaves_appended,
                coinbase_amount: a.coinbase_amount,
                width_penalty: a.width_penalty,
                writes: a.writes,
            })
        }))
    }

    fn choose_fork_bytes(&self, _: u64, _: Vec<Vec<u8>>) -> Result<DrivenForkChoice, DriverError> {
        Err(DriverError::Unavailable("not used".into()))
    }

    fn reorg_or_restore_bytes(&self, _: u64, _: Vec<Vec<u8>>, _: Vec<Vec<u8>>) -> Result<DrivenReorg, DriverError> {
        Err(DriverError::Unavailable("not used".into()))
    }

    fn build_template(&self, _: Vec<u8>, _: usize) -> Result<DrivenTemplate, DriverError> {
        Err(DriverError::Unavailable("not used".into()))
    }

    fn health(&self) -> Result<DriverHealth, DriverError> {
        Err(DriverError::Unavailable("not used".into()))
    }

    fn max_block_bytes(&self) -> Result<u128, DriverError> {
        model(self.ask(|s| s.max_block_bytes()))
    }

    fn hash_at(&self, height: u64) -> Result<Option<FixedHash>, DriverError> {
        model(self.ask(move |s| s.record(height).map(|r| r.map(|r| FixedHash::from(r.hash)))))
    }

    fn check_headers_bytes_from(&self, fork: u64, headers: Vec<Vec<u8>>, _: Option<Vec<u8>>) -> Result<(), DriverError> {
        model(self.ask(move |s| s.check_headers_bytes(fork, &headers)))
    }

    fn pooled_by_short_ids(&self, _: Network, _: [u8; 32], _: u64, _: Vec<[u8; 8]>) -> Result<DrivenPooled, DriverError> {
        Ok(DrivenPooled { held: Default::default() })
    }
}

/// A peer that has one block above `fork_hash` and sends it in pieces, putting it together under the bound the synchronizer asked with.
struct OneBlockPeer {
    block: AgcBlock,
    bytes: Vec<u8>,
    asked_cap: std::sync::Mutex<Option<u128>>,
    /// What the peer declares the block's length to be, when not its real one.
    declared: Option<u64>,
}

#[async_trait]
impl AgcSyncPeer for OneBlockPeer {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        Ok(Some((self.block.header.height, self.block.hash_for_network(NET))))
    }

    async fn find_split(&self, points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        let below = self.block.header.height - 1;
        Ok(points.iter().find(|(h, hash)| *h == below && *hash == self.block.header.prev_hash).map(|(h, _)| *h))
    }

    async fn headers(&self, start_height: u64, _: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        assert_eq!(start_height, self.block.header.height);
        Ok(vec![proto::core::AgcBlock::try_from(&self.block).unwrap().header.unwrap()])
    }

    async fn blocks(&self, _: u64, _: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        panic!("the synchronizer asks for authenticated blocks")
    }

    async fn blocks_authenticated(&self, ask: &BlockAsk<'_>) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        *self.asked_cap.lock().unwrap() = ask.start_block_cap;
        let table = std::sync::Arc::new(PieceReservations::default());
        let own_cap = ask.start_block_cap.map(|cap| (ask.start, cap));
        let mut reassembly = BlockReassembly::new(ReassemblyLimits::default(), table, b"peer", ask.start, 1, own_cap);
        let total = self.declared.unwrap_or(self.bytes.len() as u64);
        reassembly.push(start_piece(ask.start, total), std::time::Instant::now())?;
        match reassembly.push(chunk_piece(0, self.bytes.clone()), std::time::Instant::now())? {
            Step::Block { bytes, .. } => {
                assert_eq!(bytes, self.bytes);
                Ok(vec![proto::core::AgcBlock::try_from(&AgcBlock::from_bytes(&bytes).unwrap()).unwrap()])
            },
            Step::More => panic!("one chunk is the whole block"),
        }
    }
}

/// W12: the block at `2 x M` of fee weight under the 44,052 B coinbase prefix, through the FULL push (method 8), the COMPACT push (method 9, whose
/// rebuild fetches every payment under the fetch budget) and the SYNC's fetch in pieces (the synchronizer's own bound for the next block): each
/// accepts and applies it. One byte past the length bound is refused by the push and by the fetch.
#[tokio::test(flavor = "multi_thread")]
async fn story_17_18_a_block_at_the_cap_under_a_full_header_passes_the_push_and_fetch_paths() {
    let (mut builder, prefix, _guard) = state_that_can_pad();
    let block = block_at_the_cap(&mut builder, 0, false);
    let bytes = block.to_bytes().unwrap();
    let whole_bound = builder.max_whole_block_bytes().unwrap();
    assert!(bytes.len() as u128 > builder.max_block_bytes().unwrap() && bytes.len() as u128 <= whole_bound);
    let mock = RpcRequestMock::new(create_peer_manager());
    let sender = |b: u8| super::story_16_25::node(b);
    let service = |d: &std::sync::Arc<EngineDriver>| AgcSyncRpcService::new(Some(d.clone() as std::sync::Arc<dyn ChainModelDriver>)).with_network(NET);

    // method 8
    let node = EngineDriver::holding(prefix.clone());
    let svc = service(&node);
    let too_long = vec![0u8; whole_bound as usize + 1];
    let r = svc.push_agc_block(mock.request_with_context(sender(1), AgcPushBlockRequest { block: too_long })).await.unwrap().into_message();
    assert_eq!(r.outcome, PUSH_REFUSED);
    assert!(r.reason.contains("plus the largest header") && r.reason.contains(&whole_bound.to_string()), "{}", r.reason);
    let r = svc.push_agc_block(mock.request_with_context(sender(2), AgcPushBlockRequest { block: bytes.clone() })).await.unwrap().into_message();
    assert_eq!(r.outcome, PUSH_ADDED, "{}", r.reason);
    assert_eq!(node.tip().unwrap().unwrap().height, 4);

    // method 9
    let node = EngineDriver::holding(prefix.clone());
    let svc = service(&node);
    let prepared = PreparedPush::new(&bytes, NET, 7).unwrap();
    let call = |payments: Vec<Vec<u8>>| {
        let request = AgcPushCompactRequest { announcement: prepared.announcement().to_vec(), payments };
        svc.push_agc_compact_block(mock.request_with_context(sender(3), request))
    };
    let r = call(Vec::new()).await.unwrap().into_message();
    // The fixture's 52 one-input and 9 two-input payments (Story 23.4: 58 and 11 before the hybrid Foundation signature took 7,856 B of the cap; Story 24.7a: 50 and 9,
    // then 52 and 9, with the 751 B and 793 B payments).
    assert_eq!((r.outcome, r.missing.len()), (PUSH_NEEDS_PAYMENTS, 61), "{}", r.reason);
    let r = call(prepared.payments_for(&r.missing).unwrap()).await.unwrap().into_message();
    assert_eq!(r.outcome, PUSH_ADDED, "{}", r.reason);
    assert_eq!(node.tip().unwrap().unwrap().height, 4);

    // the sync's fetch in pieces
    let node = EngineDriver::holding(prefix.clone());
    let peer = OneBlockPeer { block: block.clone(), bytes: bytes.clone(), asked_cap: Default::default(), declared: Some(whole_bound as u64 + 1) };
    let err = AgcSynchronizer::new(node.clone() as std::sync::Arc<dyn ChainModelDriver>).sync_with(&peer).await.expect_err("one byte past");
    assert!(matches!(err, AgcSyncError::OverOurCap(_)), "{err:?}");
    assert_eq!(node.tip().unwrap().unwrap().height, 3);
    let peer = OneBlockPeer { block, bytes, asked_cap: Default::default(), declared: None };
    let out = AgcSynchronizer::new(node.clone() as std::sync::Arc<dyn ChainModelDriver>).sync_with(&peer).await.expect("synced");
    assert_eq!(*peer.asked_cap.lock().unwrap(), Some(whole_bound), "the synchronizer asks with the whole-block bound");
    assert_eq!((out.blocks_applied, node.tip().unwrap().unwrap().height), (1, 4));
}
