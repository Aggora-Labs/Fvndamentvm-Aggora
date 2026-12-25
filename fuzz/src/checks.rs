//! The `check_*` functions (T2, T4, T5). See the crate comment for the three properties; the table in [`crate::registry`] names each decoder, its entry point, its largest input
//! (`-max_len`) and the checks' names.
use crate::alloc_guard::{check, check_with_limit, roundtrip};
use agc_node::{
    authority_sign::parse_city_key_file,
    checkpoint_tool::{describe_wire, parse_key_file},
    key_store,
    keygen::parse_public_file,
};
use borsh::{BorshDeserialize, BorshSerialize};
use monero::{
    blockdata::transaction::{ExtraField, RawExtraField, SubField},
    consensus::Encodable,
    Hash as MoneroHash,
};
use prost::Message;
use std::sync::OnceLock;
use tari_common::configuration::Network;
use tari_core::{
    blocks::agc_block::{
        decode_lists,
        decode_lists_prefix,
        decode_message_items,
        encode_lists,
        encode_message_items,
        pruned::{prune_block_bytes, PrunedBlock},
        AgcBlock,
        StageAction,
        WireItem,
    },
    chain_storage::{awards::{SignedAward, SignedCancel}, foundation::{term::TermItem, FoundationPayment}},
    consensus::checkpoints::Checkpoint,
    proto::{core as proto_core, types as proto_types},
    validation::payment::{PaymentTransaction, TwoInputPayment, PAIR_STATEMENT_LEN, PAIR_TWO_INPUT_STATEMENT_LEN},
};
use tari_core::agc_service::relay::{AgcCompactBlock, FetchByShortIds};
use tari_core::{
    blocks::{
        agc_block::{AgcBlockHeader, AgcHeaderView},
        genesis_block::agc_genesis_id,
    },
    consensus::BaseNodeConsensusManager,
    proof_of_work::monero_rx::{
        construct_monero_data,
        deserialize_monero_block_from_hex,
        fuzz_entry::{try_parse_extra_bounded, MerkleProof},
        insert_aux_chain_mr_and_info_into_block,
        verify_header,
        CoinbasePrefixMode,
        FixedByteArray,
        MoneroBlock,
        MoneroPowData,
    },
    AuxChainHashes,
};

// ---- T2: the consensus decoders ---------------------------------------------------------------------------------------------------------------------------------------------

/// Code Map 1: the payment wire (751 B, or 1,551 B with the handshake trailer; Story 24.7a). Identity through `to_wire_bytes`.
pub fn check_payment_wire(data: &[u8]) {
    check(data.len(), "payment wire", || {
        roundtrip("payment wire", data, PaymentTransaction::from_wire_bytes, |tx| tx.to_wire_bytes());
    });
}

/// Code Map 2: the statement form (239 B, or 1,039 B with the trailer). `from_statement_bytes` takes a slice whose exact length is the shape, so the raw input goes in, and
/// (so the fixed-size path is reached by short inputs too) the first 239 bytes, zero-padded when short; identity through `to_statement_bytes` (infallible since Story 24.7a).
pub fn check_payment_statement(data: &[u8]) {
    check(data.len(), "payment statement", || {
        roundtrip("payment statement", data, PaymentTransaction::from_statement_bytes, |tx| Ok::<_, ()>(tx.to_statement_bytes()));
        let mut fixed = [0u8; PAIR_STATEMENT_LEN];
        let n = data.len().min(PAIR_STATEMENT_LEN);
        fixed[..n].copy_from_slice(&data[..n]);
        roundtrip("payment statement", &fixed, PaymentTransaction::from_statement_bytes, |tx| Ok::<_, ()>(tx.to_statement_bytes()));
    });
}

/// Story 14.8a's second payment shape: the two-input wire (793 B, or 1,593 B with the trailer; the Code Map of the spec predates it; recorded in the Spec Change Log).
pub fn check_two_input_wire(data: &[u8]) {
    check(data.len(), "two-input payment wire", || {
        roundtrip("two-input payment wire", data, TwoInputPayment::from_wire_bytes, |tx| tx.to_wire_bytes());
    });
}

/// The two-input statement form (281 B, or 1,081 B with the trailer), as [`check_payment_statement`].
pub fn check_two_input_statement(data: &[u8]) {
    check(data.len(), "two-input payment statement", || {
        roundtrip("two-input payment statement", data, TwoInputPayment::from_statement_bytes, |tx| Ok::<_, ()>(tx.to_statement_bytes()));
        let mut fixed = [0u8; PAIR_TWO_INPUT_STATEMENT_LEN];
        let n = data.len().min(PAIR_TWO_INPUT_STATEMENT_LEN);
        fixed[..n].copy_from_slice(&data[..n]);
        roundtrip("two-input payment statement", &fixed, TwoInputPayment::from_statement_bytes, |tx| Ok::<_, ()>(tx.to_statement_bytes()));
    });
}

/// Code Map 3: the whole block. `from_bytes` then `to_bytes` is the identity; `decode_header` then `decode_body` (what the node does, authenticating the header in between) agrees with
/// `from_bytes` in every verdict; `encoded_len` (the weight arithmetic) equals the encoding's length.
pub fn check_block(data: &[u8]) {
    check(data.len(), "block", || {
        let whole = AgcBlock::from_bytes(data);
        let two_step = AgcBlock::decode_header(data).and_then(|(header, rest)| AgcBlock::decode_body(header, rest));
        match (&whole, &two_step) {
            (Ok(a), Ok(b)) => assert!(a.to_bytes() == b.to_bytes(), "block: from_bytes and decode_header+decode_body decoded two different blocks"),
            (Err(a), Err(b)) => assert_eq!(a, b, "block: from_bytes and decode_header+decode_body refuse for different reasons"),
            _ => panic!("block: from_bytes and decode_header+decode_body disagree on whether the bytes are a block"),
        }
        if let Ok(block) = &whole {
            let again = block.to_bytes().expect("block: decoded, then the encoder refused its own value");
            assert!(again == data, "block: decode-then-encode is not the identity");
            assert_eq!(block.encoded_len().expect("block: encoded_len"), again.len(), "block: encoded_len differs from the encoding's length");
        }
    });
}

/// Code Map 4: the five lists (and the prefix form the sixth list follows). Identity through `encode_lists`.
pub fn check_items_lists(data: &[u8]) {
    check(data.len(), "item lists", || {
        roundtrip("item lists", data, decode_lists, |(a, s, c, f, t)| encode_lists(a, s, c, f, t));
        if let Ok(((a, s, c, f, t), rest)) = decode_lists_prefix(data) {
            let head = &data[..data.len() - rest.len()];
            let again = encode_lists(&a, &s, &c, &f, &t).expect("item lists prefix: decoded, then the encoder refused its own value");
            assert!(again == head, "item lists prefix: decode-then-encode is not the identity");
        }
    });
}

/// One item, through `decode_message_items` (what a message item goes through), then back through `encode_message_items`.
fn check_item<T: WireItem>(data: &[u8], what: &str) {
    check(data.len(), what, || {
        let raw = vec![data.to_vec()];
        if let Ok(items) = decode_message_items::<T>(&raw) {
            let again = encode_message_items(&items).unwrap_or_else(|e| panic!("{what}: decoded, then the encoder refused its own value: {e:?}"));
            assert!(again == raw, "{what}: decode-then-encode is not the identity");
            // The wire length the fee is charged on is the length of the encoding.
            assert_eq!(items[0].wire_len(), data.len(), "{what}: wire_len differs from the encoding's length");
        }
    });
}

pub fn check_item_award(data: &[u8]) {
    check_item::<SignedAward>(data, "award item");
}
pub fn check_item_stage_action(data: &[u8]) {
    check_item::<StageAction>(data, "stage-action item");
}
pub fn check_item_cancel(data: &[u8]) {
    check_item::<SignedCancel>(data, "cancel item");
}
pub fn check_item_foundation(data: &[u8]) {
    check_item::<FoundationPayment>(data, "Foundation payment item");
}
pub fn check_item_term(data: &[u8]) {
    check_item::<TermItem>(data, "term item");
}

/// Code Map 5: the pruned record. It has no encoder from its decoded form (the record is made from a FULL block's bytes by `prune_block_bytes`), so identity is N/A for the decode;
/// what is checked is: no panic through the decode and every reader a consumer calls on it, and, for the encoder that exists, that whatever `prune_block_bytes` writes for bytes it
/// accepts decodes again.
pub fn check_pruned_block(data: &[u8]) {
    check(data.len(), "pruned block", || {
        let network = Network::LocalNet;
        let _ = PrunedBlock::decode_header(data);
        if let Ok(pruned) = PrunedBlock::from_bytes(data) {
            let _ = pruned.body_root(network);
            let _ = pruned.check_body_root(network);
            let _ = pruned.statements();
            let _ = pruned.two_input_statements();
        }
        if let Ok(record) = prune_block_bytes(network, data) {
            PrunedBlock::from_bytes(&record).expect("pruned block: prune_block_bytes wrote a record its own decoder refuses");
        }
    });
}

/// Code Map 6: the announcement (bincode). Identity through `to_bytes`.
pub fn check_relay_announce(data: &[u8]) {
    check(data.len(), "relay announcement", || {
        roundtrip("relay announcement", data, AgcCompactBlock::from_bytes, |m| m.to_bytes());
    });
}

/// Code Map 6: the fetch request (bincode). Identity through `to_bytes`.
pub fn check_relay_fetch(data: &[u8]) {
    check(data.len(), "relay fetch request", || {
        roundtrip("relay fetch request", data, FetchByShortIds::from_bytes, |m| m.to_bytes());
    });
}

// ---- T4: proto and gRPC conversions, the proof codec, the checkpoint, the key parser ------------------------------------------------------------------------------------------

/// One macro for the two message sets (the node's p2p protos and the gRPC mirror): they are the same shape, so the check is the same. **Conversion idempotence replaces byte
/// identity** (a proto3 message is not a canonical encoding: the file comment of `proto/agc_block.rs`): decode the message, convert in; if that is accepted, convert out, convert in
/// again, and the two values must have one wire encoding.
macro_rules! conversion_checks {
    ($payment:ident, $coinbase:ident, $header:ident, $block:ident, $pay_ty:ty, $cb_ty:ty, $hdr_ty:ty, $blk_ty:ty, $name:literal) => {
        pub fn $payment(data: &[u8]) {
            check(data.len(), concat!($name, " payment"), || {
                let Ok(msg) = <$pay_ty>::decode(data) else { return };
                let Ok(tx) = PaymentTransaction::try_from(msg) else { return };
                let out = <$pay_ty>::try_from(&tx).expect(concat!($name, " payment: converted in, then refused to convert out"));
                let tx2 = PaymentTransaction::try_from(out).expect(concat!($name, " payment: converted out, then refused to convert back in"));
                assert!(tx.to_wire_bytes() == tx2.to_wire_bytes(), concat!($name, " payment: conversion is not idempotent"));
            });
        }

        pub fn $coinbase(data: &[u8]) {
            check(data.len(), concat!($name, " coinbase"), || {
                let Ok(msg) = <$cb_ty>::decode(data) else { return };
                let Ok(cb) = tari_core::blocks::agc_block::CoinbaseOutput::try_from(msg) else { return };
                let out = <$cb_ty>::try_from(&cb).expect(concat!($name, " coinbase: converted in, then refused to convert out"));
                let cb2 = tari_core::blocks::agc_block::CoinbaseOutput::try_from(out).expect(concat!($name, " coinbase: converted out, then refused to convert back in"));
                assert_eq!(cb, cb2, concat!($name, " coinbase: conversion is not idempotent"));
            });
        }

        pub fn $header(data: &[u8]) {
            check(data.len(), concat!($name, " header"), || {
                let Ok(msg) = <$hdr_ty>::decode(data) else { return };
                let Ok(h) = tari_core::blocks::agc_block::AgcBlockHeader::try_from(msg) else { return };
                let out = <$hdr_ty>::from(&h);
                let h2 = tari_core::blocks::agc_block::AgcBlockHeader::try_from(out).expect(concat!($name, " header: converted out, then refused to convert back in"));
                assert_eq!(h, h2, concat!($name, " header: conversion is not idempotent"));
            });
        }

        pub fn $block(data: &[u8]) {
            check(data.len(), concat!($name, " block"), || {
                let Ok(msg) = <$blk_ty>::decode(data) else { return };
                let Ok(block) = AgcBlock::try_from(msg) else { return };
                let out = <$blk_ty>::try_from(&block).expect(concat!($name, " block: converted in, then refused to convert out"));
                let block2 = AgcBlock::try_from(out).expect(concat!($name, " block: converted out, then refused to convert back in"));
                let (a, b) = (block.to_bytes(), block2.to_bytes());
                assert!(a.is_ok() && a == b, concat!($name, " block: conversion is not idempotent"));
            });
        }
    };
}

conversion_checks!(
    check_proto_payment,
    check_proto_coinbase,
    check_proto_header,
    check_proto_block,
    proto_types::AgcPaymentTransaction,
    proto_types::AgcCoinbaseOutput,
    proto_core::AgcBlockHeader,
    proto_core::AgcBlock,
    "proto"
);

conversion_checks!(
    check_grpc_payment,
    check_grpc_coinbase,
    check_grpc_header,
    check_grpc_block,
    minotari_app_grpc::tari_rpc::AgcPaymentTransaction,
    minotari_app_grpc::tari_rpc::AgcCoinbaseOutput,
    minotari_app_grpc::tari_rpc::AgcBlockHeader,
    minotari_app_grpc::tari_rpc::AgcBlock,
    "grpc"
);

/// Code Map 8: the 512 B proof. A parse that succeeds re-encodes to the same 512 B (the crate says so).
pub fn check_proof(data: &[u8]) {
    check(data.len(), "proof", || {
        roundtrip("proof", data, agc_plonk_verifier::Proof::from_bytes, |p| Ok::<_, ()>(p.to_bytes().to_vec()));
    });
}

/// Code Map 8: the public inputs: the input cut into 32 byte words (at most 24, the last short one dropped) must parse or be refused, never panic. No encoder (N/A).
pub fn check_public_inputs(data: &[u8]) {
    check(data.len(), "public inputs", || {
        let words: Vec<[u8; 32]> = data.chunks_exact(32).take(24).map(|c| c.try_into().expect("32 bytes")).collect();
        let _ = agc_plonk_verifier::parse_public_inputs(&words);
    });
}

/// Code Map 8: the verifying key, for both shapes and the default entry. No encoder (N/A). The key is compiled in, so it is not peer-reachable; the codec is shared.
/// Its limit is its own constant ([`VK_ALLOC_LIMIT`]) and not the global one, because the global limit grows with the input and a 34 KB key would otherwise be allowed 1.3 MB.
pub fn check_vk(data: &[u8]) {
    check_with_limit(VK_ALLOC_LIMIT, "verifying key", || {
        use agc_plonk_verifier::{Shape, VerifyingKey};
        let _ = VerifyingKey::from_bytes(data);
        let _ = VerifyingKey::from_bytes_for(Shape::OneInput, data);
        let _ = VerifyingKey::from_bytes_for(Shape::TwoInput, data);
    });
}

/// Story 18.21 (criterion 9): the whole call. The input is two bytes big-endian (the proof length, taken mod 1,025, so 0..=1,024 and gnark's 520 B form are
/// reachable), the proof, then 32 B words (a short last word dropped), at most the shape's count plus two, so a short and a long input list are reachable.
/// [`verify_frame`] cuts it; [`verify_key`] is the COMMITTED key of the shape (compiled in from `circuits/plonk/vk/`, parsed once). The verdict is not asserted
/// (a fuzz input is never a real proof), only that the call returns: no panic, no arithmetic overflow (the profile's `overflow-checks`), no allocation that
/// grows with the input. `tests/story_18_21.rs` holds the framing and the keys to the honest seeds (each must be ACCEPTED).
pub fn verify_frame(data: &[u8], n_inputs: usize) -> (&[u8], Vec<[u8; 32]>) {
    if data.len() < 2 {
        return (data, vec![]);
    }
    let len = (usize::from(u16::from_be_bytes([data[0], data[1]])) % 1025).min(data.len() - 2);
    let (proof, rest) = data[2..].split_at(len);
    let words = rest.chunks_exact(32).take(n_inputs + 2).filter_map(|c| <[u8; 32]>::try_from(c).ok()).collect();
    (proof, words)
}

/// The committed key of `shape`, parsed once; `None` if it does not parse (the codec's own tests fail by name on that).
pub fn verify_key(shape: agc_plonk_verifier::Shape) -> Option<&'static agc_plonk_verifier::VerifyingKey> {
    static ONE: OnceLock<Option<agc_plonk_verifier::VerifyingKey>> = OnceLock::new();
    static TWO: OnceLock<Option<agc_plonk_verifier::VerifyingKey>> = OnceLock::new();
    let (cell, bytes): (&OnceLock<Option<agc_plonk_verifier::VerifyingKey>>, &[u8]) = match shape {
        agc_plonk_verifier::Shape::OneInput => (&ONE, include_bytes!("../../circuits/plonk/vk/agc_payment.vk")),
        agc_plonk_verifier::Shape::TwoInput => (&TWO, include_bytes!("../../circuits/plonk/vk/agc_payment2.vk")),
    };
    cell.get_or_init(|| agc_plonk_verifier::VerifyingKey::from_bytes_for(shape, bytes).ok()).as_ref()
}

fn verify_call(shape: agc_plonk_verifier::Shape, n: usize, data: &[u8], what: &str) {
    // a key that does not parse is a broken build, never an input to skip: a fuzz run that returned here would test nothing and report green
    let vk = verify_key(shape).unwrap_or_else(|| panic!("{what}: the committed key does not parse inside the fuzz crate"));
    check(data.len(), what, || {
        let (proof, words) = verify_frame(data, n);
        let _ = agc_plonk_verifier::verify(vk, proof, &words);
    });
}

/// Story 18.21: [`verify_call`] under the committed one-input key (10 public inputs).
pub fn check_verify_one(data: &[u8]) {
    verify_call(agc_plonk_verifier::Shape::OneInput, 10, data, "verify (one input)");
}

/// Story 18.21: [`verify_call`] under the committed two-input key (13 public inputs).
pub fn check_verify_two(data: &[u8]) {
    verify_call(agc_plonk_verifier::Shape::TwoInput, 13, data, "verify (two input)");
}

/// The verifying-key decoder's own limit: a flat 1 MiB. The written reason: a key names a power-of-two domain (up to 2^28) and a decoder that sized a table by it would be an
/// allocation sized by the input's own field; the measured fact is that the decoder's largest single request on the two committed keys is 24,576 B
/// (`tests/replay.rs`, `the_verifying_key_decoder_makes_no_allocation_near_its_limit`, which fails if it comes within a factor 4 of this limit).
pub const VK_ALLOC_LIMIT: usize = 1 << 20;

/// Code Map 9: the checkpoint (8,025 B for one signer, 31,977 B for the four it may carry: Story 23.5). Identity through `to_wire`; the operator's `describe_wire` reads it too and must not panic.
pub fn check_checkpoint(data: &[u8]) {
    // `describe_wire` asks for the network's genesis id (the founder policy binds it). The first derivation in a process builds the whole genesis manifest
    // (one 4.5 MiB request on LocalNet, whatever the input): it happens here, OUTSIDE the guard's measurement, as `mm_context` does.
    static GENESIS: OnceLock<()> = OnceLock::new();
    GENESIS.get_or_init(|| {
        agc_genesis_id(Network::LocalNet);
        agc_genesis_id(Network::MainNet);
    });
    check(data.len(), "checkpoint", || {
        roundtrip("checkpoint", data, Checkpoint::from_wire, |c| c.to_wire());
        let _ = describe_wire(Network::LocalNet, data);
        let _ = describe_wire(Network::MainNet, data);
    });
}

/// Code Map 10: the key parsers (an OPERATOR's file, hostile-input-shaped). No panic. The secret seed is never printed and the VALUE is never asserted on (a fuzz input is never a
/// real key); a clear key has no encoder (N/A). Story 23.6: the sealed store's header (every check made before the passphrase; argon2id is not run) and the hybrid public file,
/// whose accepted bytes are exactly its line, with or without the one newline.
pub fn check_key_file(data: &[u8]) {
    check(data.len(), "key file", || {
        let _ = parse_key_file(data).is_ok();
        let _ = parse_city_key_file(data).is_ok();
        if let Ok(version) = key_store::judge_header(data) {
            let length = if version == key_store::HYBRID_FORMAT_VERSION { key_store::HYBRID_STORE_BYTES } else { key_store::STORE_BYTES };
            assert_eq!(data.len(), length, "key file: a store of another length was judged good");
        }
        if let Ok(public) = parse_public_file(data) {
            let line = public.line();
            assert_eq!(data.strip_suffix(b"\n").unwrap_or(data), line.as_bytes(), "key file: decode then encode is not the identity");
        }
    });
}

// ---- T5: the wallet's readers of node replies ---------------------------------------------------------------------------------------------------------------------------------

fn le_u64(data: &[u8], at: usize) -> u64 {
    let mut b = [0u8; 8];
    for (i, slot) in b.iter_mut().enumerate() {
        *slot = data.get(at + i).copied().unwrap_or(0);
    }
    u64::from_le_bytes(b)
}

/// The reply bytes follow `skip` bytes of parameters (what the wallet knew when it asked).
fn tail(data: &[u8], skip: usize) -> &[u8] {
    data.get(skip..).unwrap_or(&[])
}

pub fn check_wallet_status(data: &[u8]) {
    check(data.len(), "wallet status reply", || {
        let _ = wallet::grpc::fuzz_entry::status(data);
    });
}

pub fn check_wallet_term(data: &[u8]) {
    check(data.len(), "wallet term reply", || {
        // 5 parameter bytes: a flag (a city was asked) and the city.
        let asked = (data.first().copied().unwrap_or(0) & 1 == 1).then(|| le_u64(data, 1) as u32);
        let _ = wallet::grpc::decode_term_bytes(asked, tail(data, 5));
    });
}

pub fn check_wallet_public_notes(data: &[u8]) {
    check(data.len(), "wallet public-notes reply", || {
        let _ = wallet::grpc::fuzz_entry::public_notes(le_u64(data, 0), le_u64(data, 8), tail(data, 16));
    });
}

pub fn check_wallet_encrypted_outputs(data: &[u8]) {
    check(data.len(), "wallet encrypted-outputs reply", || {
        let _ = wallet::grpc::fuzz_entry::encrypted_outputs(le_u64(data, 0), le_u64(data, 8), tail(data, 16));
    });
}

pub fn check_wallet_ciphertexts(data: &[u8]) {
    check(data.len(), "wallet ciphertexts reply", || {
        // 8 B height, 1 B count of positions (at most 16), then that many u32 positions, then the reply.
        let n = usize::from(data.get(8).copied().unwrap_or(0) % 17);
        let positions: Vec<u32> = (0..n).map(|i| le_u64(data, 9 + 4 * i) as u32).collect();
        let _ = wallet::grpc::fuzz_entry::ciphertexts(le_u64(data, 0), &positions, tail(data, 9 + 4 * n));
    });
}

/// `decode_epk`: 32 compressed bytes, a flag and an optional served `y`. No encoder (N/A), so identity is not asserted: only no-panic and the allocation bound are (a re-compression check is not made here).
pub fn check_wallet_epk(data: &[u8]) {
    check(data.len(), "wallet epk", || {
        let mut x = [0u8; 32];
        let mut y = [0u8; 32];
        for i in 0..32 {
            x[i] = data.get(1 + i).copied().unwrap_or(0);
            y[i] = data.get(33 + i).copied().unwrap_or(0);
        }
        let served = (data.first().copied().unwrap_or(0) & 1 == 1).then_some(&y);
        let _ = wallet::enc::decode_epk(&x, served);
    });
}

/// Story 24.7 (D-848): the two parsers of the pair-key format that read a stranger's bytes: the pair address (a person pastes it) and the 800 B handshake trailer
/// (anyone can put one on the chain). No panic and the allocation bound; an address that parses re-encodes to the same text. A trailer has no encoder, so identity
/// is not asserted for it.
pub fn check_wallet_handshake(data: &[u8]) {
    // One fixed wallet, made outside the guard: its keys are the fuzzer's, worthless and public.
    static KEYS: OnceLock<wallet::pair::PairKeys> = OnceLock::new();
    let keys = KEYS.get_or_init(|| {
        let mut h = wallet::hash::Hasher::new().expect("the hasher");
        let mainnet = wallet::keys::network_of_version(1).expect("MainNet's address version");
        wallet::pair::PairKeys::from_entropy(&[7u8; 32], mainnet, &mut h).expect("fixed keys")
    });
    check(data.len(), "wallet handshake", || {
        if let Ok(text) = std::str::from_utf8(data) {
            if let Ok((address, network)) = wallet::pair::PairAddress::from_text(text) {
                assert_eq!(address.to_text(network), text.trim(), "an accepted pair address re-encodes to itself");
            }
        }
        if let Ok(key) = keys.accept(data) {
            assert_eq!(data.len(), wallet::pair::TRAILER_LEN, "only an exact trailer is read");
            assert_eq!(*key, *keys.accept(data).expect("it was just read"), "one trailer, one key");
        }
    });
}

/// **Story 21.16: the paged city counters** (`GetAgcCityCounters`, Story 16.9), read through `every_city_counter` as the wallet reads them: successive replies,
/// the cross-page checks and the retries. The input is a list of replies, each behind its length (u16, little-endian); when they run out the node is silent.
/// No panic, the global allocation bound (the target's `max_len` of 16,384 keeps inside it; DW-1950 is the reply above it that does not), and the same
/// replies give the same answer. The wallet has no encoder for a counter reply: decode-then-encode identity is N/A.
pub fn check_wallet_city_counters(data: &[u8]) {
    use std::sync::Mutex;
    use wallet::{grpc::GrpcTransport, submit::TransportError};
    // The pages still to serve. One transport (it owns a runtime), made outside the guard.
    static PAGES: Mutex<(Vec<Vec<u8>>, usize)> = Mutex::new((Vec::new(), 0));
    static TRANSPORT: OnceLock<Mutex<GrpcTransport>> = OnceLock::new();
    let transport = TRANSPORT.get_or_init(|| {
        Mutex::new(GrpcTransport::scripted(Box::new(|_, _| {
            let mut pages = PAGES.lock().unwrap_or_else(|e| e.into_inner());
            let at = pages.1;
            pages.1 += 1;
            pages.0.get(at).cloned().ok_or_else(|| TransportError::Unreachable("no more pages".into()))
        })))
    });
    // One caller at a time: the replay runs tests on several threads.
    let transport = transport.lock().unwrap_or_else(|e| e.into_inner());
    let mut pages = Vec::new();
    let mut rest = data;
    while rest.len() >= 2 {
        let n = usize::from(u16::from_le_bytes([rest[0], rest[1]])).min(rest.len() - 2);
        pages.push(rest[2..2 + n].to_vec());
        rest = &rest[2 + n..];
    }
    let serve = |pages: Vec<Vec<u8>>| *PAGES.lock().unwrap_or_else(|e| e.into_inner()) = (pages, 0);
    serve(pages.clone());
    let first = check(data.len(), "wallet city-counter pages", || transport.every_city_counter());
    serve(pages);
    let again = transport.every_city_counter();
    assert_eq!(format!("{first:?}"), format!("{again:?}"), "the same pages, two answers");
    if let Ok(all) = first {
        assert!(!all.is_empty() && all.len() <= 1 << 20, "a roster of {} cities was believed", all.len());
    }
}

/// The largest single allocation of one whole script of [`check_wallet_state`]: a flat figure, because one input byte can mine, scan and save a wallet. The
/// wallet file stays under `wallet_state::store_bound` (about 1.5 MiB at the longest chain); 16 MiB leaves room for its serialisation and encryption.
pub const WALLET_STATE_ALLOC_LIMIT: usize = 16 << 20;

/// **Story 21.16: the payment state machine** under a script of node answers; the four invariants are asserted after every step (`wallet_state`).
pub fn check_wallet_state(data: &[u8]) {
    check_with_limit(WALLET_STATE_ALLOC_LIMIT, "wallet state script", || {
        let _ = crate::wallet_state::run_script(data);
    });
}

// ---- Story 19.8 (D-834): the merge-mining data, the one thing a stranger makes the node parse before any proof of work ----------------------------------------------------------

/// The network the merge-mining targets run under. LocalNet, TestNet and MainNet hold the same four merge-mining constants (strict tag decoding, aux-chain depth binding, derived
/// coinbase hash, `max_extra_field_size`), which `tests/replay.rs` checks for every constants entry.
pub const MM_NETWORK: Network = Network::LocalNet;

/// What `verify_header` needs besides the bytes. The header is FIXED (the merge mining hash does not cover `pow`), so a seed built for it is accepted and a mutation of that seed
/// reaches the checks behind the tag.
pub struct MmContext {
    pub rules: BaseNodeConsensusManager,
    /// The id AGC's leaf position is derived from: the genesis id, as `chain_storage::agc_state` passes it.
    pub aux_chain_id: tari_common_types::types::FixedHash,
    pub header: AgcBlockHeader,
}

/// Built once, and always OUTSIDE the guard's measurement (the genesis it builds is not part of any decoder).
pub fn mm_context() -> &'static MmContext {
    static CONTEXT: OnceLock<MmContext> = OnceLock::new();
    CONTEXT.get_or_init(|| MmContext {
        rules: BaseNodeConsensusManager::builder(MM_NETWORK).build().expect("localnet rules"),
        aux_chain_id: agc_genesis_id(MM_NETWORK).into(),
        header: AgcBlockHeader {
            version: 0,
            height: 1,
            prev_hash: [15u8; 32].into(),
            timestamp: 1_700_000_000u64.into(),
            note_root: [4u8; 32],
            body_root: [5u8; 32].into(),
            pow: Default::default(),
            nonce: 0,
        },
    })
}

/// The fixed header carrying `pow_data`, or `None` when the bytes are longer than the field can hold (the wire decoder's own bound).
pub fn mm_header_with(pow_data: &[u8]) -> Option<AgcBlockHeader> {
    let mut header = mm_context().header.clone();
    header.pow.pow_data = pow_data.to_vec().try_into().ok()?;
    Some(header)
}

/// The hash the Monero coinbase tag of the fixed header must commit to.
pub fn mm_hash() -> MoneroHash {
    MoneroHash::from_slice(mm_context().header.merge_mining_hash_for_network(MM_NETWORK).as_slice())
}

/// Whether the node (`verify_header`, no RandomX) accepts `pow_data` on the fixed header: the honest control of the targets and their seeds.
pub fn mm_accepts(pow_data: &[u8]) -> bool {
    let context = mm_context();
    mm_header_with(pow_data)
        .is_some_and(|header| verify_header(&AgcHeaderView::new(&header, MM_NETWORK), &context.aux_chain_id, &context.rules).is_ok())
}

/// Whether `from_header` accepts `proof` as the aux-chain proof of an honest one-chain `pow_data` (the splice `check_monero_merkle_proof` uses).
pub fn mm_accepts_merkle_proof(proof: &[u8]) -> bool {
    let spliced = [merkle_splice_prefix(), proof].concat();
    mm_header_with(&spliced)
        .is_some_and(|header| MoneroPowData::from_header(&AgcHeaderView::new(&header, MM_NETWORK), &mm_context().rules).is_ok())
}

/// Whether the decoded `proof` passes the depth-bound walk in a tree of `leaves`.
pub fn mm_bound_walk_accepts(leaves: u8, proof: &[u8]) -> bool {
    MerkleProof::deserialize(&mut &proof[..]).is_ok_and(|p| p.calculate_root_with_pos(&mm_hash(), leaves).is_ok())
}

/// The parser the extra-field target checks, for the tests.
pub fn mm_parse_extra_field(raw: &RawExtraField) -> Result<ExtraField, ExtraField> {
    try_parse_extra_bounded(raw)
}

/// The number of merge-mining tags of an extra field that parses; `Err(())` when it does not.
pub fn mm_extra_field_tags(data: &[u8]) -> Result<usize, ()> {
    let fields = try_parse_extra_bounded(&RawExtraField(data.to_vec())).map_err(|_| ())?;
    Ok(fields.0.iter().filter(|f| matches!(f, SubField::MergeMining(..))).count())
}

/// The Monero block template of `tari_core`'s own merge-mining unit tests (`proof_of_work/monero_rx/helpers.rs`, `TEST_BLOCK_TEMPLATE_BLOB`).
pub const MM_TEMPLATE_BLOB: &str = "0c0c8cd6a0fa057fe21d764e7abf004e975396a2160773b93712bf6118c3b4959ddd8ee0f76aad0000000002e1ea2701ffa5ea2701d5a299e2abb002028eb3066ced1b2cc82ea046f3716a48e9ae37144057d5fb48a97f941225a1957b2b0106225b7ec0a6544d8da39abe68d8bd82619b4a7c5bdae89c3783b256a8fa47820208f63aa86d2e857f070000";
/// The same tests' RandomX key (`TEST_SEED_HASH`).
pub const MM_SEED_HASH: &str = "9f02e032f9b15d2aded991e0f68cc3c3427270b568b782e55fbd269ead0bad97";

pub fn mm_template_block() -> MoneroBlock {
    deserialize_monero_block_from_hex(MM_TEMPLATE_BLOB).expect("the unit fixture is a Monero block")
}

/// The `pow_data` an honest merge miner makes for the fixed header over `tx_hashes` (the coinbase is the template's) with these aux chain leaves, through the miner's own functions.
pub fn mm_pow_data(tx_hashes: Vec<MoneroHash>, aux_leaves: Vec<MoneroHash>, aux_root: MoneroHash, aux_nonce: u32) -> Vec<u8> {
    let mut block = mm_template_block();
    block.tx_hashes = tx_hashes;
    let count = u8::try_from(aux_leaves.len()).expect("a few chains");
    insert_aux_chain_mr_and_info_into_block(&mut block, aux_root.as_bytes(), count, aux_nonce).expect("the tag goes in");
    let mut key = vec![32u8];
    key.extend(hex::decode(MM_SEED_HASH).expect("hex"));
    let data = construct_monero_data(
        block,
        FixedByteArray::deserialize(&mut key.as_slice()).expect("the unit fixture's key"),
        AuxChainHashes::try_from(aux_leaves).expect("a few leaves"),
        mm_context().header.merge_mining_hash_for_network(MM_NETWORK),
        CoinbasePrefixMode::for_height(&mm_context().rules, mm_context().header.height),
    )
    .expect("the miner's pow data");
    borsh_bytes(&data)
}

fn borsh_bytes<T: BorshSerialize>(value: &T) -> Vec<u8> {
    let mut out = Vec::new();
    value.serialize(&mut out).expect("encoding into a Vec");
    out
}

/// Target 1, and Story 16.34's R16 merge-mining parser target (one target, not two): the whole proof-of-work field through `MoneroPowData::from_header` and `verify_header`
/// (no RandomX). Accepted by either implies the field is the canonical encoding of what it decoded to; accepted by `verify_header` implies accepted by `from_header`, one
/// merge-mining tag whose root is the aux-chain proof walked from THIS header's merge mining hash (the leaf POSITION is not re-derived here), the coinbase at position 0 under
/// the Monero root and an extra field inside the consensus bound.
pub fn check_monero_pow_data(data: &[u8]) {
    let context = mm_context();
    let leaf = mm_hash();
    check(data.len(), "monero pow data", || {
        let Some(header) = mm_header_with(data) else { return };
        let view = AgcHeaderView::new(&header, MM_NETWORK);
        let parsed = MoneroPowData::from_header(&view, &context.rules);
        match &parsed {
            Ok(p) => {
                assert!(borsh_bytes(p) == data, "monero pow data: from_header accepted bytes that are not the canonical encoding of its value");
                let _ = p.to_blockhashing_blob();
                let _ = p.randomx_key();
                let _ = p.is_coinbase_valid_merkle_root();
            },
            Err(e) => {
                let _ = e.get_ban_reason();
            },
        }
        match verify_header(&view, &context.aux_chain_id, &context.rules) {
            Ok(v) => {
                assert!(parsed.is_ok(), "monero pow data: verify_header accepted a field from_header refuses");
                assert!(borsh_bytes(&v) == data, "monero pow data: verify_header accepted bytes that are not the canonical encoding of its value");
                assert!(v.is_coinbase_valid_merkle_root(), "monero pow data: accepted with a coinbase proof that does not give the Monero root");
                assert!(v.coinbase_merkle_proof.check_coinbase_path(), "monero pow data: accepted with the coinbase away from position 0");
                let max = context.rules.consensus_constants(header.height).max_extra_field_size();
                assert!(v.coinbase_tx_extra.0.len() <= max, "monero pow data: accepted an extra field over the consensus bound");
                let fields = try_parse_extra_bounded(&v.coinbase_tx_extra).unwrap_or_else(|partial| partial);
                let roots: Vec<&MoneroHash> = fields.0.iter().filter_map(|f| if let SubField::MergeMining(_, root) = f { Some(root) } else { None }).collect();
                assert_eq!(roots.len(), 1, "monero pow data: accepted a coinbase that does not carry exactly one merge mining tag");
                assert!(*roots[0] == v.aux_chain_merkle_proof.calculate_root(&leaf), "monero pow data: accepted a merge mining tag that does not commit to this header");
            },
            Err(e) => {
                let _ = e.get_ban_reason();
            },
        }
    });
}

/// An honest one-transaction, one-chain `pow_data` without its last field, the aux-chain proof (which for one chain is the two bytes `00 00`): what any proof bytes can be spliced
/// after to ask the node whether it accepts them.
fn merkle_splice_prefix() -> &'static [u8] {
    static PREFIX: OnceLock<Vec<u8>> = OnceLock::new();
    PREFIX.get_or_init(|| {
        let mut data = mm_pow_data(vec![], vec![mm_hash()], mm_hash(), 0);
        assert!(data.ends_with(&[0, 0]), "a one-chain aux proof is an empty branch and a zero bitmap");
        data.truncate(data.len() - 2);
        data
    })
}

/// Target 2: the merkle proof (both proofs of `pow_data` are this type). Input: 1 B aux chain count, then the proof's bytes.
///
/// **Canonical re-encoding.** The type's own decoder reads non-minimal varints, so by itself it is NOT canonical; the node never accepts a proof by itself, but inside `pow_data`,
/// whose whole re-encoding `from_header` compares. So the invariant is asserted where the node accepts: the bytes spliced in as an honest `pow_data`'s last field are accepted by
/// `from_header` exactly when they decode, with nothing left over, to a value whose re-encoding is those bytes.
pub fn check_monero_merkle_proof(data: &[u8]) {
    let context = mm_context();
    let prefix = merkle_splice_prefix();
    let leaf = mm_hash();
    check(data.len(), "monero merkle proof", || {
        let count = data.first().copied().unwrap_or(0);
        let wire = tail(data, 1);
        let mut rest = wire;
        let decoded = MerkleProof::deserialize_reader(&mut rest);
        let mut canonical = false;
        if let Ok(proof) = &decoded {
            let consumed = wire.len() - rest.len();
            let again = borsh_bytes(proof);
            canonical = rest.is_empty() && again == wire;
            assert!(proof.branch().len() < 32, "merkle proof: a branch of 32 or more was accepted");
            assert!(again.len() <= consumed, "merkle proof: the re-encoding is longer than what was read");
            let second = MerkleProof::deserialize(&mut again.as_slice()).expect("merkle proof: the decoder refuses its own encoder's bytes");
            assert!(second.branch() == proof.branch() && second.path() == proof.path(), "merkle proof: the re-encoding decodes to another value");

            assert_eq!(proof.check_coinbase_path(), proof.path() == 0, "merkle proof: the coinbase path rule");
            // The root again, written independently of `calculate_root`: bit (len - 1 - level) says whether the sibling is on the left.
            let mut expected_root = leaf;
            for (level, sibling) in proof.branch().iter().enumerate() {
                let on_left = (proof.path() >> (proof.branch().len() - 1 - level)) & 1 == 1;
                let (l, r) = if on_left { (*sibling, expected_root) } else { (expected_root, *sibling) };
                expected_root = MoneroHash::new([l.to_bytes(), r.to_bytes()].concat());
            }
            assert!(proof.calculate_root(&leaf) == expected_root, "merkle proof: calculate_root");

            let position = proof.get_position_from_path(count);
            assert!(position < u32::from(count.max(1)), "merkle proof: a leaf position outside the tree");
            // The depth-bound walk accepts EXACTLY the honest shape for its position: the right branch length and no path bit that nothing reads.
            let leaves = u32::from(count.max(1));
            let depth = leaves.next_power_of_two().trailing_zeros();
            let promoted = leaves.next_power_of_two() - leaves;
            let length = if leaves == 1 { 0 } else if position < promoted { depth - 1 } else { depth };
            let shaped = proof.branch().len() == length as usize && u64::from(proof.path()) >> length == 0;
            let bound = proof.calculate_root_with_pos(&leaf, count);
            assert_eq!(bound.is_ok(), shaped, "merkle proof: the bound walk must accept exactly the right branch length with no unread path bit");
            if let Ok(bound) = bound {
                assert_eq!(bound, (expected_root, position), "merkle proof: the bound walk changed the root or the position");
            }
        }
        let spliced = [prefix, wire].concat();
        let Some(header) = mm_header_with(&spliced) else { return };
        let accepted = MoneroPowData::from_header(&AgcHeaderView::new(&header, MM_NETWORK), &context.rules).is_ok();
        assert_eq!(accepted, canonical, "merkle proof: from_header must accept a proof exactly when its bytes are the canonical encoding of what they decode to");
    });
}

/// Target 3: the bounded extra-field parser (`try_parse_extra_bounded`, Story 18.12), differential against the `monero` library's own `ExtraField::try_parse`.
///
/// **The one intended difference is what is RESERVED:** for a Nonce (0x02), AdditionalPublicKey (0x04) or MysteriousMinerGate (0xde) length the library reserves what the sender
/// claimed (up to 32 MiB) before reading; the bounded parser grows with the bytes present. So only the bounded parse runs under the guard allocator, and the RESULT (accepted or
/// refused, and every sub-field, partial results included) must be equal for every input. Any other difference fails.
///
/// **Canonical re-encoding** of an accepted field: byte for byte, EXCEPT the one-byte size after a merge-mining tag (0x03), which the library reads and ignores (finding F10 of the
/// AGC-07 report, DW-1386). That single byte is taken from the input; every other byte must match.
pub fn check_monero_extra_field(data: &[u8]) {
    let raw = RawExtraField(data.to_vec());
    let bounded = check(data.len(), "monero extra field", || try_parse_extra_bounded(&raw));
    let library = ExtraField::try_parse(&raw);
    assert_eq!(bounded, library, "monero extra field: the bounded parser and the library's disagree");
    check(data.len(), "monero extra field re-encoding", || {
        let Ok(fields) = &bounded else { return };
        let mut again = Vec::new();
        for field in &fields.0 {
            let at = again.len();
            field.consensus_encode(&mut again).expect("encoding into a Vec");
            if matches!(field, SubField::MergeMining(..)) {
                if let Some(size) = data.get(at + 1) {
                    again[at + 1] = *size;
                }
            }
        }
        assert!(again == data, "monero extra field: decode-then-encode is not the identity (beyond the ignored merge-mining size byte)");
    });
}

// ---- Story 20.20 (D-834, AGC-09, AGC-24): the sync gate, the sync wire messages and the gossip handlers a peer can reach ----------------------------------------------------------
//
// NEW targets of this story (the rest of the peer wire was covered before it): `sync_gate` (the gate as a state machine: `src/sync_gate.rs`), `sync_pieces` (the `t/agcsync/2`
// pieces stream through the real `BlockReassembly`), `sync_tip`, `sync_requests`, `sync_replies` (every other `agc_sync.proto` message of `t/agcsync/1` and `/2`; the
// announcement and the fetch of the relay, `relay_announce` and `relay_fetch`, were covered by Story 16.13), `sync_text` (the two exact-form refusal texts of a peer and the
// text that reaches a log), and, for the gossip handlers Story 20.17 keeps (DW-1136): `dht_envelope`, `dht_envelope_body`, `dht_peer_claim` (Join, Discovery and
// DiscoveryResponse), `domain_header` and `ping_pong`. The sync RPC messages are protobuf, which is NOT a canonical encoding (a field may repeat, an unknown field is
// dropped), so the third property is the FIXED POINT of Story 16.13's conversion checks: decode, encode, decode again gives the same value and a second encoding is the
// same bytes. The one exception is `decode_work`, which has an encoder (`encode_work`) and is held to byte identity.

/// The fixed point of a protobuf message: refused bytes are fine; accepted bytes give a value that survives one encode and one decode, and a second encode gives the same bytes.
fn proto_fixed_point<M: Message + Default + PartialEq + std::fmt::Debug>(data: &[u8], what: &str) -> Option<M> {
    let m = M::decode(data).ok()?;
    let once = m.encode_to_vec();
    let back = M::decode(once.as_slice()).unwrap_or_else(|e| panic!("{what}: decoded, encoded, then refused to decode its own encoding: {e}"));
    assert_eq!(m, back, "{what}: decode, encode, decode changed the value");
    assert!(back.encode_to_vec() == once, "{what}: a second encoding differs from the first");
    Some(m)
}

/// The tip answer (`AgcTipResponse`) and the claimed work inside it. A claim that is accepted has ONE spelling: `encode_work(decode_work(b)) == b`.
pub fn check_sync_tip(data: &[u8]) {
    use tari_core::base_node::sync::agc_sync::{claim_from_tip_response, decode_work, encode_work};
    check(data.len(), "sync tip answer", || {
        // `decode_work` is handed the raw bytes too: its own accept set is small (at most 16 bytes, no leading zero) and it has an encoder.
        match decode_work(data) {
            Ok(Some(w)) => assert!(encode_work(w) == data, "claimed work: a second spelling of one number was accepted"),
            Ok(None) => assert!(data.is_empty(), "claimed work: bytes read as no claim"),
            Err(_) => {},
        }
        let Some(r) = proto_fixed_point::<tari_core::proto::base_node::AgcTipResponse>(data, "tip answer") else { return };
        match claim_from_tip_response(&r) {
            Ok(Some(c)) => {
                assert!(r.has_tip && r.hash.len() == 32 && c.height == r.height, "a claim from an answer that says no tip or a hash that is not 32 bytes");
                match c.work {
                    Some(w) => assert!(encode_work(w) == r.claimed_work, "tip answer: the accepted claim is not what was sent"),
                    None => assert!(r.claimed_work.is_empty(), "tip answer: a non-empty claimed work read as no claim"),
                }
                assert!(c.pruned_below.is_some() == (r.pruned_below > 0) && c.floor_advertised == r.floor_advertised);
            },
            Ok(None) => assert!(!r.has_tip, "an answer that has a tip read as none"),
            Err(_) => {},
        }
    });
}

/// The requests a peer sends a server on `t/agcsync/1` and `/2`: the first byte picks the message (find split request and answer, header range, block range, piece range,
/// fetch request), the rest is its protobuf.
pub fn check_sync_requests(data: &[u8]) {
    use tari_core::proto::base_node as p;
    check(data.len(), "sync request", || {
        let Some((&sel, rest)) = data.split_first() else { return };
        match sel % 6 {
            0 => drop(proto_fixed_point::<p::AgcFindChainSplitRequest>(rest, "find split request")),
            1 => drop(proto_fixed_point::<p::AgcFindChainSplitResponse>(rest, "find split answer")),
            2 => drop(proto_fixed_point::<p::AgcSyncHeadersRequest>(rest, "header range request")),
            3 => drop(proto_fixed_point::<p::AgcSyncBlocksRequest>(rest, "block range request")),
            4 => drop(proto_fixed_point::<p::AgcBlockPiecesRequest>(rest, "piece range request")),
            _ => drop(proto_fixed_point::<p::AgcFetchPaymentsRequest>(rest, "fetch payments request")),
        }
    });
}

/// The relay and push messages of `t/agcsync/1`: the first byte picks the message (fetch answer, relayed item and its answer, pushed block and its answer, pushed compact block
/// and its answer, announcement), the rest is its protobuf.
pub fn check_sync_replies(data: &[u8]) {
    use tari_core::proto::base_node as p;
    check(data.len(), "sync reply or push", || {
        let Some((&sel, rest)) = data.split_first() else { return };
        match sel % 8 {
            0 => drop(proto_fixed_point::<p::AgcFetchPaymentsResponse>(rest, "fetch payments answer")),
            1 => drop(proto_fixed_point::<p::AgcRelayItemRequest>(rest, "relayed item")),
            2 => drop(proto_fixed_point::<p::AgcRelayItemResponse>(rest, "relayed item answer")),
            3 => drop(proto_fixed_point::<p::AgcPushBlockRequest>(rest, "pushed block")),
            4 => drop(proto_fixed_point::<p::AgcPushBlockResponse>(rest, "pushed block answer")),
            5 => drop(proto_fixed_point::<p::AgcPushCompactRequest>(rest, "pushed compact block")),
            6 => drop(proto_fixed_point::<p::AgcPushCompactResponse>(rest, "pushed compact block answer")),
            _ => drop(proto_fixed_point::<p::AgcAnnouncementMessage>(rest, "announcement message")),
        }
    });
}

/// The smallest limits that still reach every refusal of the reassembly: a piece of 32 B, a block of at most 1,024 B, the idle and whole-block timeouts of the node
/// (30 s and 600 s), and a node-wide budget of 1,500 B, so two peers declaring a full block each meet `TryLater`.
pub const PIECE_LIMITS: tari_core::base_node::sync::agc_sync::ReassemblyLimits =
    tari_core::base_node::sync::agc_sync::ReassemblyLimits { piece_bytes: 32, ceiling: 1024, idle: std::time::Duration::from_secs(30), whole: std::time::Duration::from_secs(600) };
pub const PIECE_NODE_BUDGET: u64 = 1500;

/// **The pieces stream (`t/agcsync/2`) through the real `BlockReassembly`**, two peers at once over one reservation table, an injected clock. The script: three header bytes
/// (the first height asked for, how many blocks, this chain's own cap on the next block, 0 for none), then frames of `[who and seconds][length][an AgcBlockPiece]`: bit 0 of the
/// first byte picks the peer, the rest are the seconds that pass first. After every item: a fault closes the block and frees its reservation; a finished block is exactly the
/// declared length and the next height; what is reserved never exceeds the node budget, the ceiling for one peer, or what the open blocks declared.
pub fn check_sync_pieces(data: &[u8]) {
    use tari_core::base_node::sync::agc_sync::{BlockReassembly, PieceReservations, Step};
    use tari_core::proto::base_node::AgcBlockPiece;
    check(data.len(), "sync pieces", || {
        if data.len() < 3 {
            return;
        }
        let (start, count, cap) = (u64::from(data[0] % 200), 1 + u64::from(data[1] % 6), data[2]);
        let own_cap = (cap != 0).then(|| (start, u128::from(cap) * 8));
        let table = std::sync::Arc::new(PieceReservations::with_limits(PIECE_LIMITS.ceiling, PIECE_NODE_BUDGET));
        let mut r = [
            BlockReassembly::new(PIECE_LIMITS, table.clone(), b"peer-a", start, count, own_cap),
            BlockReassembly::new(PIECE_LIMITS, table.clone(), b"peer-b", start, count, own_cap),
        ];
        let mut declared: [Option<(u64, u64)>; 2] = [None, None];
        let mut now = std::time::Instant::now();
        let mut at = 3usize;
        let mut frames = 0usize;
        while at + 2 <= data.len() && frames < 256 {
            let (who, secs, len) = ((data[at] & 1) as usize, u64::from(data[at] >> 1), data[at + 1] as usize);
            let body = &data[at + 2..data.len().min(at + 2 + len)];
            at += 2 + len;
            frames += 1;
            now += std::time::Duration::from_secs(secs);
            let Some(item) = proto_fixed_point::<AgcBlockPiece>(body, "block piece") else { continue };
            let was_open = r[who].is_open();
            let start_total = match &item.kind {
                Some(tari_core::proto::base_node::agc_block_piece::Kind::Start(s)) => Some((s.height, s.total_len)),
                _ => None,
            };
            match r[who].push(item, now) {
                Ok(Step::More) => {
                    assert!(r[who].is_open(), "pieces: a block that is not complete is not open");
                    if let (false, Some(s)) = (was_open, start_total) {
                        declared[who] = Some(s);
                    }
                    let (_, total) = declared[who].expect("pieces: an open block with no start");
                    assert!(r[who].buffered() as u64 <= total && total <= PIECE_LIMITS.ceiling, "pieces: {} bytes buffered of {total} declared", r[who].buffered());
                },
                Ok(Step::Block { height, bytes }) => {
                    let (h, total) = declared[who].take().expect("pieces: a block finished that never started");
                    assert!(height == h && bytes.len() as u64 == total, "pieces: block {height} finished with {} bytes, {h} / {total} were declared", bytes.len());
                    assert!(!r[who].is_open(), "pieces: a finished block is still open");
                },
                Err(_) => {
                    assert!(!r[who].is_open(), "pieces: a fault left the block open");
                    declared[who] = None;
                },
            }
            for (i, one) in r.iter().enumerate() {
                assert!(one.is_open() == declared[i].is_some() && one.is_open() == one.time_left(now).is_some(), "pieces: open, declared and time_left disagree for peer {i}");
            }
            let open: u64 = declared.iter().flatten().map(|(_, t)| *t).sum();
            assert!(table.reserved() == open && open <= PIECE_NODE_BUDGET, "pieces: {} bytes reserved, the open blocks declared {open}, the node budget is {PIECE_NODE_BUDGET}", table.reserved());
        }
        for one in r.iter_mut() {
            let _ = one.finish();
        }
        drop(r);
        assert!(table.is_empty(), "pieces: a reservation outlived its reassembly");
    });
}

/// **The refusal texts of a peer and what reaches a log.** A refusal is recognised only in its exact form (`pruned below <u64>`, `too large for one message <u64>`: no prefix, no suffix,
/// no sign, digits only, at most 20), and the text a log line carries is cut at 200 bytes plus a short marker with every control character escaped. Leading zeros are accepted by
/// the parser and read as the same number: a value, not a second encoding (the text is a peer's free words, not a message of ours), so the identity asserted is `parse(message(n)) = n`.
pub fn check_sync_text(data: &[u8]) {
    use tari_core::base_node::sync::agc_sync::{
        bounded_peer_text,
        parse_pruned_below,
        parse_too_large_for_one_message,
        pruned_below_message,
        too_large_for_one_message_message,
        MAX_LOGGED_PEER_TEXT,
    };
    check(data.len(), "sync text", || {
        let text = String::from_utf8_lossy(data);
        if let Some(n) = parse_pruned_below(&text) {
            assert!(text.starts_with("pruned below ") && text.len() <= 13 + 20, "a refusal of a form that is not exact was read: {text:?}");
            assert_eq!(parse_pruned_below(&pruned_below_message(n)), Some(n));
        }
        if let Some(n) = parse_too_large_for_one_message(&text) {
            assert!(text.starts_with("too large for one message ") && text.len() <= 26 + 20, "a refusal of a form that is not exact was read: {text:?}");
            assert_eq!(parse_too_large_for_one_message(&too_large_for_one_message_message(n)), Some(n));
        }
        let shown = bounded_peer_text(&text);
        // 200 bytes, then at most one more character escaped (`\u{10ffff}` is 10 bytes), then the marker (`...[` + a count of at most 20 digits + ` more bytes cut]`).
        assert!(shown.len() <= MAX_LOGGED_PEER_TEXT + 10 + 40, "a peer's text of {} bytes was logged as {} bytes", text.len(), shown.len());
        assert!(!shown.chars().any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}' | '\u{85}')), "a control character reached a log line: {shown:?}");
        // text that fits is changed only where it holds a control character
        if text.len() <= MAX_LOGGED_PEER_TEXT && !text.chars().any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}' | '\u{85}')) {
            assert_eq!(shown, text, "plain text that fits was changed");
        }
    });
}

/// `DeserializeLayer`: the envelope every message arrives in. Only the canonical encoding is accepted (a relay rebuilds the header, so what is kept is the signed bytes): an
/// accepted envelope re-encodes to a canonical one, and a canonical one is the input byte for byte. Its header conversion is deterministic.
pub fn check_dht_envelope(data: &[u8]) {
    use tari_comms_dht::fuzz_entry::envelope;
    check(data.len(), "dht envelope", || {
        let Some(d) = envelope(data) else { return };
        if d.canonical {
            assert!(d.reencoded == data, "dht envelope: judged canonical, and not the bytes its value encodes to");
        }
        let again = envelope(&d.reencoded).expect("dht envelope: decoded, encoded, then refused its own encoding");
        assert!(again.canonical && again.reencoded == d.reencoded && again.header_ok == d.header_ok, "dht envelope: the encoding this code writes is not a fixed point");
    });
}

/// `DecryptionLayer`: the envelope BODY (the decode budget, then at most 16 parts). What is accepted is a fixed point.
pub fn check_dht_envelope_body(data: &[u8]) {
    use tari_comms_dht::fuzz_entry::envelope_body;
    check(data.len(), "dht envelope body", || {
        let Some(re) = envelope_body(data) else { return };
        assert!(envelope_body(&re).as_ref() == Some(&re), "dht envelope body: the encoding this code writes is not accepted again as itself");
    });
}

/// The three messages the DHT handler decodes after the envelope, under one budget (`DHT_MESSAGE_MAX_DECODE_ITEMS`): the first byte picks Join, Discovery or
/// DiscoveryResponse, the rest is the message. An accepted message re-encodes to one the same function accepts, with the same conversion to a peer record.
pub fn check_dht_peer_claim(data: &[u8]) {
    use tari_comms_dht::fuzz_entry::{discovery, discovery_response, join, DecodedBody};
    check(data.len(), "dht peer claim", || {
        let Some((&sel, rest)) = data.split_first() else { return };
        let (f, name): (fn(&[u8]) -> Option<DecodedBody>, &str) = match sel % 3 {
            0 => (join, "join"),
            1 => (discovery, "discovery"),
            _ => (discovery_response, "discovery response"),
        };
        let Some(d) = f(rest) else { return };
        let again = f(&d.reencoded).unwrap_or_else(|| panic!("dht {name}: decoded, encoded, then refused its own encoding"));
        assert!(again.reencoded == d.reencoded && again.converted == d.converted, "dht {name}: the encoding this code writes is not a fixed point");
    });
}

/// The header of a domain message (`message_type`, `nonce`): decoded with NO budget (it holds no list), so it must be two scalars and no more.
pub fn check_domain_header(data: &[u8]) {
    use tari_comms::decode_budget::decode_with_max_items;
    use tari_comms_dht::domain_message::MessageHeader;
    check(data.len(), "domain message header", || {
        let Ok(m) = decode_with_max_items::<MessageHeader>(data, 0) else { return };
        let once = m.encode_to_vec();
        assert!(once.len() <= 22, "domain header: {} bytes for two scalars (two tags + two 10-byte varints)", once.len());
        assert!(decode_with_max_items::<MessageHeader>(&once, 0).ok().as_ref() == Some(&m), "domain header: decode, encode, decode changed the value");
    });
}

/// The liveness message, the only domain message anyone subscribes to: decoded under its budget (`PING_PONG_MAX_DECODE_ITEMS`, 64), whose bound is the metadata map.
pub fn check_ping_pong(data: &[u8]) {
    check(data.len(), "ping pong", || {
        let Some(d) = tari_p2p::fuzz_entry::ping_pong(data) else { return };
        assert!(d.metadata_len <= 64, "ping pong: {} metadata entries past the budget of 64", d.metadata_len);
        assert!(d.stable, "ping pong: decode, encode, decode changed the value");
    });
}

/// **Story 20.20: the sync gate as a state machine** (`sync_gate.rs`). The script is the input; the four invariants are asserted after every event.
pub fn check_sync_gate(data: &[u8]) {
    check_with_limit(crate::sync_gate::SYNC_GATE_ALLOC_LIMIT, "sync gate script", || {
        if let Err(why) = crate::sync_gate::run_script(data) {
            panic!("sync gate: {why}");
        }
    });
}
