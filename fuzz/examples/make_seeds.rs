//! Story 16.13 (T2, T4): the seeds that need the node's own types, built through their PUBLIC constructors and written under `fuzz/seeds/<target>/rs-*`.
//! Deterministic: the same repository gives byte-identical seeds (fixed keys and ids, no clock, no randomness). The seeds that need only bytes (the payments,
//! statements, proofs, keys, edge lengths) are `seed_corpus.py`'s.
//!
//! `cargo run --release --example make_seeds` writes them; `-- --check` fails if a file differs or is missing (`seed_corpus.py --check --rust` calls it).
//! What could NOT be built, and why, is printed at the end (a missing corpus file, a constructor that refused).
use std::{collections::BTreeMap, path::PathBuf};

use agc_fuzz_targets::checks::{mm_accepts, mm_hash, mm_pow_data, mm_template_block};
use monero::Hash as MoneroHash;
use prost::Message;
use tari_common::configuration::Network;
use tari_core::{
    proof_of_work::monero_rx::{create_merkle_proof, insert_aux_chain_mr_and_info_into_block, tree_hash},
    agc_service::relay::{AgcCompactBlock, FetchByShortIds},
    blocks::{
        agc_block::{encode_lists, pruned::prune_block_bytes, AgcBlock, AgcBlockBody, CoinbaseOutput, StageAction},
        genesis_block::get_agc_genesis_block,
    },
    chain_storage::{
        awards::{SignedAward, SignedCancel},
        foundation::{
            term::{TermDecisionChunk, TermDecisionSeal, TermEntry, TermItem, TermRemoval},
            FoundationPayment,
        },
    },
    chain_storage::authority_sig::{HybridSecret, HYBRID_SIGNATURE_BYTES},
    consensus::checkpoints::{Checkpoint, CheckpointSignature},
    proto::{core as proto_core, types as proto_types},
    validation::payment::{PaymentTransaction, TwoInputPayment},
};

type Seeds = BTreeMap<(&'static str, String), Vec<u8>>;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn corpus_wires(file: &str, prefix: &str) -> Vec<(String, Vec<u8>)> {
    let path = root().join("..").join("plonk-verifier").join("corpus").join(file);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    text.lines()
        .filter(|l| l.starts_with(prefix))
        .map(|l| {
            let mut f = l.split_whitespace();
            f.next();
            let name = f.next().expect("name").to_string();
            let hex_wire = f.next().expect("wire hex").split(':').next().expect("wire").to_string();
            (name, hex::decode(hex_wire).expect("hex"))
        })
        .collect()
}

fn main() {
    let check = std::env::args().any(|a| a == "--check");
    let mut seeds: Seeds = BTreeMap::new();
    let mut not_built: Vec<String> = Vec::new();
    let mut put = |target: &'static str, name: &str, bytes: Vec<u8>| {
        seeds.insert((target, format!("rs-{name}")), bytes);
    };

    // ---- items (one of each kind, and the boundary shapes) ----
    let award = |schedule: Vec<u16>| SignedAward {
        terms: phase1_math::AwardTerms { code: [1; 32], city: 7, total: 1_000_000, schedule, commitment: [2; 32], expiry_epoch: 99 },
        // Story 23.3 (D-844): an award's and a cancellation's signature is the 7,920-byte hybrid one.
        signature: [3; tari_core::chain_storage::city_keys::CITY_SIGNATURE_BYTES],
    };
    let cancel = SignedCancel {
        terms: phase1_math::CancelTerms { code: [4; 32], city: 7, commitment: [2; 32] },
        signature: [5; tari_core::chain_storage::city_keys::CITY_SIGNATURE_BYTES],
    };
    // Story 23.4 (D-844): a Foundation signature (a payment's and a term seal's) is the 7,920-byte hybrid one.
    let foundation = |purpose: &[u8], signatures: Vec<(u32, tari_core::chain_storage::foundation::FoundationSignature)>| FoundationPayment {
        seq: 0,
        amount: 1_000_000_000,
        pk: [0u8; 32],
        tag_field: [6; 32],
        purpose: purpose.to_vec(),
        fee: 1,
        expiry_height: 1000,
        signatures,
    };
    let sync = StageAction::Sync { c: [2; 32], k1_public: [8; 32], payee: [0; 32], signature: [9; 64] };
    let release = StageAction::Release { c: [2; 32], k_i: [0; 32], bps: 2500 };
    let seal = TermItem::Seal(TermDecisionSeal {
        boundary_epoch: 300,
        revision: 1,
        chunk_count: 1,
        merkle_root: [10; 32],
        total: 1,
        removals: vec![TermRemoval { city: 3, reason_code: 1, reason_text: b"gone".to_vec() }],
        signatures: vec![(0, [11; tari_core::chain_storage::city_keys::CITY_SIGNATURE_BYTES])],
    });
    let chunk = TermItem::Chunk(TermDecisionChunk {
        boundary_epoch: 300,
        index: 0,
        entries: vec![TermEntry::Rate { city: 1, amount: 5 }, TermEntry::Add { city: 28_414, zone: 1, amount: 9, key: [12; 64] }],
        merkle_path: vec![[13; 32]],
    });
    let one = |v: &dyn Fn(&mut Vec<u8>)| {
        let mut o = Vec::new();
        v(&mut o);
        o
    };
    use tari_core::blocks::agc_block::WireItem;
    put("item_award", "award-no-schedule", one(&|o| award(vec![]).write_wire(o)));
    put("item_award", "award-schedule-4", one(&|o| award(vec![2500, 5000, 7500, 10000]).write_wire(o)));
    put("item_cancel", "cancel", one(&|o| cancel.write_wire(o)));
    put("item_foundation", "payment-no-signature", one(&|o| foundation(b"work", vec![]).write_wire(o)));
    put("item_foundation", "payment-one-signature", one(&|o| foundation(b"work", vec![(0, [14; tari_core::chain_storage::city_keys::CITY_SIGNATURE_BYTES])]).write_wire(o)));
    put("item_stage_action", "sync", one(&|o| sync.write_wire(o)));
    put("item_stage_action", "release", one(&|o| release.write_wire(o)));
    put("item_term", "seal", one(&|o| seal.write_wire(o)));
    put("item_term", "chunk", one(&|o| chunk.write_wire(o)));

    let lists_empty = encode_lists(&[], &[], &[], &[], &[]).expect("empty lists");
    let lists_full = encode_lists(&[award(vec![5000, 10000])], &[sync, release], &[cancel.clone()], &[foundation(b"work", vec![(0, [14; tari_core::chain_storage::city_keys::CITY_SIGNATURE_BYTES])])], &[seal.clone(), chunk.clone()])
        .expect("full lists");
    put("items_lists", "empty", lists_empty);
    put("items_lists", "one-of-each", lists_full);

    // ---- blocks: the three genesis blocks, a coinbase-only block, and a full one (payments of both shapes from the committed corpus) ----
    let one_input: Vec<PaymentTransaction> = corpus_wires("payments.txt", "payment ")
        .into_iter()
        .filter_map(|(n, w)| match PaymentTransaction::from_wire_bytes(&w) {
            Ok(t) => Some(t),
            Err(e) => {
                not_built.push(format!("payments.txt {n}: {e:?}"));
                None
            },
        })
        .collect();
    let two_input: Vec<TwoInputPayment> = corpus_wires("payments2.txt", "payment2 ")
        .into_iter()
        .filter_map(|(n, w)| match TwoInputPayment::from_wire_bytes(&w) {
            Ok(t) => Some(t),
            Err(e) => {
                not_built.push(format!("payments2.txt {n}: {e:?}"));
                None
            },
        })
        .collect();

    for (name, network) in [("mainnet", Network::MainNet), ("testnet", Network::TestNet), ("localnet", Network::LocalNet)] {
        let genesis = get_agc_genesis_block(network);
        match genesis.to_bytes() {
            Ok(b) => put("block", &format!("genesis-{name}"), b),
            Err(e) => not_built.push(format!("genesis {name}: {e:?}")),
        }
    }
    let network = Network::LocalNet;
    let genesis = get_agc_genesis_block(network);
    let coinbase = CoinbaseOutput::new([0u8; 32], [1u8; 32]).expect("canonical pk");
    let mut header = genesis.header.clone();
    header.height = 1;
    header.prev_hash = [15u8; 32].into();
    let mut make_block = |name: &'static str, body: AgcBlockBody| {
        let mut h = header.clone();
        // The body root the header carries is the body's own, so `prune_block_bytes` (which checks it) accepts the block.
        match body.body_root_for_network(network, h.version) {
            Ok(r) => h.body_root = r,
            Err(e) => not_built.push(format!("{name}: body_root: {e:?}")),
        }
        let block = AgcBlock::new(h, body);
        match block.to_bytes() {
            Ok(full) => {
                match prune_block_bytes(network, &full) {
                    Ok(pruned) => put("pruned_block", name, pruned),
                    Err(e) => not_built.push(format!("{name}: pruned: {e:?}")),
                }
                match AgcCompactBlock::from_block(&block, network, 0).and_then(|m| m.to_bytes()) {
                    Ok(m) => put("relay_announce", name, m),
                    Err(e) => not_built.push(format!("{name}: announcement: {e:?}")),
                }
                if let Ok(m) = proto_core::AgcBlock::try_from(&block) {
                    put("proto_block", name, m.encode_to_vec());
                }
                if let Ok(m) = minotari_app_grpc::tari_rpc::AgcBlock::try_from(&block) {
                    put("grpc_block", name, m.encode_to_vec());
                }
                put("block", name, full);
            },
            Err(e) => not_built.push(format!("{name}: block: {e:?}")),
        }
    };
    make_block("block-coinbase-only", AgcBlockBody { coinbase: Some(coinbase), ..Default::default() });
    make_block(
        "block-full",
        AgcBlockBody {
            coinbase: Some(coinbase),
            payments: one_input.iter().take(2).cloned().collect(),
            awards: vec![award(vec![10000])],
            stage_actions: vec![release],
            cancels: vec![cancel],
            foundation_payments: vec![foundation(b"work", vec![])],
            term_items: vec![seal.clone()],
            two_input_payments: two_input.iter().take(1).cloned().collect(),
        },
    );

    put("relay_fetch", "empty", FetchByShortIds { nonce: 0, short_ids: vec![] }.to_bytes().expect("fetch"));
    put("relay_fetch", "two-ids", FetchByShortIds { nonce: 7, short_ids: vec![[1; 8], [2; 8]] }.to_bytes().expect("fetch"));

    // ---- proto and gRPC messages of the pieces ----
    if let Some(tx) = one_input.first() {
        match proto_types::AgcPaymentTransaction::try_from(tx) {
            Ok(m) => put("proto_payment", "payment", m.encode_to_vec()),
            Err(e) => not_built.push(format!("proto payment: {e:?}")),
        }
        if let Ok(m) = minotari_app_grpc::tari_rpc::AgcPaymentTransaction::try_from(tx) {
            put("grpc_payment", "payment", m.encode_to_vec());
        }
    }
    if let Ok(m) = proto_types::AgcCoinbaseOutput::try_from(&coinbase) {
        put("proto_coinbase", "coinbase", m.encode_to_vec());
    }
    if let Ok(m) = minotari_app_grpc::tari_rpc::AgcCoinbaseOutput::try_from(&coinbase) {
        put("grpc_coinbase", "coinbase", m.encode_to_vec());
    }
    put("proto_header", "header", proto_core::AgcBlockHeader::from(&header).encode_to_vec());
    put("grpc_header", "header", minotari_app_grpc::tari_rpc::AgcBlockHeader::from(&header).encode_to_vec());

    // ---- the checkpoint (Story 23.5): ARBITRARY hybrid keys (never a real key). A hybrid signature is hedged (fresh randomness), so a real one cannot be a
    // reproducible seed: the signature bytes are fixed filler, which the wire form does not check and which no policy reaches (it knows none of these keys). ----
    let hash = [16u8; 32];
    let sig = |seed: u8| CheckpointSignature {
        key: HybridSecret { ed_seed: [seed; 32], slh_seed_material: [seed; 48] }.public(),
        signature: [seed; HYBRID_SIGNATURE_BYTES],
    };
    for (name, n) in [("no-signature", 0usize), ("one-signature", 1), ("three-signatures", 3), ("four-signatures", 4)] {
        let c = Checkpoint { height: 1000, block_hash: hash.into(), signatures: (0..n as u8).map(|i| sig(i + 1)).collect() };
        put("checkpoint", name, c.to_wire().expect("wire"));
    }

    // ---- Story 19.8: the merge-mining data, from `tari_core`'s unit fixtures, for the targets' fixed header ----
    // The 13 transaction hashes of Monero mainnet block 2375600 (`proof_of_work/monero_rx/merkle_tree.rs`, `check_tree_hash_against_mainnet_block`).
    let mainnet: Vec<MoneroHash> = [
        "d96756959949db23764592fea0bfe88c790e1fd131dabb676948b343aa9ecc24",
        "77d1a87df131c36da4832a7ec382db9b8fe947576a60ec82cc1c66a220f6ee42",
        "c723329b1036e4e05313c6ec3bdda3a2e1ab4db17661cad1a6a33512d9b86bcd",
        "5d863b3d275bacd46dbe8a5f3edce86f88cbc01232bd2788b6f44684076ef8a8",
        "16d945de6c96ea7f986b6c70ad373a9203a1ddd1c5d12effc3c69b8648826deb",
        "ccec8f06c5bab1b87bb9af1a3cba94304f87dc037e03b5d2a00406d399316ff7",
        "c8d52ed0712f0725531f8f72da029201b71e9e215884015f7050dde5f33269e7",
        "4360ba7fe3872fa8bbc9655486a02738ee000d0c48bda84a15d4730fea178519",
        "3c8c6b54dcffc75abff89d604ebf1e216bfcb2844b9720ab6040e8e49ae9743c",
        "6dc19de81e509fba200b652fbdde8fe2aeb99bb9b17e0af79d0c682dff194e08",
        "3ef031981bc4e2375eebd034ffda4e9e89936962ad2c94cfcc3e6d4cfa8a2e8c",
        "9e4b865ebe51dcc9cfb09a9b81e354b8f423c59c902d5a866919f053bfbc374e",
        "fa58575f7d1d377709f1621fac98c758860ca6dc5f2262be9ce5fd131c370d1a",
    ]
    .iter()
    .map(|h| MoneroHash::from_slice(&hex::decode(h).expect("hex")))
    .collect();
    let agc = mm_hash();
    for (name, txs) in [("honest-1-tx", 0usize), ("honest-2-tx", 1), ("honest-5-tx", 4), ("honest-14-tx", 13)] {
        put("monero_pow_data", name, mm_pow_data(mainnet[..txs].to_vec(), vec![agc], agc, 0));
    }
    // Two chains: AGC's leaf position is derived from the genesis id and the tag's nonce, so the order the node accepts is the one to keep.
    let other = mainnet[0];
    let two_chains = [vec![agc, other], vec![other, agc]].into_iter().find_map(|leaves| {
        let root = tree_hash(&leaves).expect("two leaves");
        let bytes = mm_pow_data(mainnet.clone(), leaves, root, 7);
        mm_accepts(&bytes).then_some(bytes)
    });
    match two_chains {
        Some(bytes) => put("monero_pow_data", "honest-two-chains", bytes),
        None => not_built.push("monero_pow_data: neither leaf order of two chains is accepted".to_string()),
    }
    // Refused by the tag: the same shape, committing to another hash.
    put("monero_pow_data", "tag-for-another-header", mm_pow_data(mainnet.clone(), vec![agc], other, 0));
    // The coinbase extra field of the template with AGC's tag in it, as it travels inside `pow_data`.
    let mut tagged = mm_template_block();
    insert_aux_chain_mr_and_info_into_block(&mut tagged, agc.as_bytes(), 1, 0).expect("the tag goes in");
    put("monero_extra_field", "template-coinbase-with-tag", tagged.miner_tx.prefix.extra.0.clone());
    put("monero_extra_field", "template-coinbase", mm_template_block().miner_tx.prefix.extra.0);
    // Merkle proofs the node's own `create_merkle_proof` makes, behind their chain count byte.
    for leaves in [1usize, 2, 3, 5, 13] {
        let set = &mainnet[..leaves];
        let proof = create_merkle_proof(set, &set[leaves - 1]).expect("the leaf is in the set");
        let mut bytes = vec![u8::try_from(leaves).expect("few")];
        borsh::BorshSerialize::serialize(&proof, &mut bytes).expect("encoding into a Vec");
        put("monero_merkle_proof", &format!("tree-of-{leaves}-last-leaf"), bytes);
    }

    // ---- write or check ----
    let dir = root().join("seeds");
    let mut bad = 0usize;
    for ((target, name), bytes) in &seeds {
        let path = dir.join(target).join(name);
        if check {
            if std::fs::read(&path).ok().as_deref() != Some(bytes.as_slice()) {
                eprintln!("DIFFERS or missing: {}", path.display());
                bad += 1;
            }
        } else {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, bytes).unwrap();
        }
    }
    if check {
        // A seed file this program no longer makes is stale.
        for target_dir in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let target = target_dir.file_name().to_string_lossy().to_string();
            for f in std::fs::read_dir(target_dir.path()).into_iter().flatten().flatten() {
                let name = f.file_name().to_string_lossy().to_string();
                if name.starts_with("rs-") && !seeds.keys().any(|(t, n)| *t == target && *n == name) {
                    eprintln!("STALE: seeds/{target}/{name}");
                    bad += 1;
                }
            }
        }
    }
    println!("{} seeds {}; not built: {}", seeds.len(), if check { "checked" } else { "written" }, if not_built.is_empty() { "none".to_string() } else { not_built.join("; ") });
    if bad > 0 {
        std::process::exit(1);
    }
}
