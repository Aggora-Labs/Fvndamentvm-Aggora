// Copyright 2026. The AggoraCoin Project
//
// Story 19.12 (D-834, F10; package C-2 of the AGC-07 report), deliverable C: **the GENERATOR of the committed floor fixture.** [CANDIDATE]; nothing here
// clears I-9. It is NOT a test of the node: it is a one-off tool in test clothing (`#[ignore]`, like Story 14.9's `write_the_story_14_9_fixture`), because the
// node's own template call (`grpc::agc_blocks::template`) is private to this crate. `testnet/scripts/make_floor_fixture.sh` runs it and nothing else does.
//
// What it does, in order, at TestNet's constants (the floor, 60,000):
//   1. opens an in-process node on TestNet (the real chain-model host, LMDB, real RandomX) and asks it for the template of block 1 (the node's own target,
//      merge-mining hash and chain id);
//   2. runs P2Pool's OWN merge-mining code (`testnet/tools/p2pool_mm_driver`, built from the source `toolchain/pins.env` pins) for the tag and the aux proof,
//      over that chain id and merge-mining hash;
//   3. puts the tag into the coinbase of a REAL `monerod` regtest template (several transactions: the mempool of the real daemon) and CHECKS that the
//      coinbase bytes carry P2Pool's tag byte for byte;
//   4. solves with Story 19.11's solver (`miner_solve::Solver`), light mode, to the template's target; then makes sure that the SAME proof with ONE BIT
//      of the Monero nonce flipped (bit 0) does NOT reach the target (it asks for another solution if it does: 1 in 60,000);
//   5. submits the block to the in-process node (it must accept it) and writes the fixture: the block bytes, the Monero template, P2Pool's answer, a manifest
//      naming the genesis id it was made under, and SHA256SUMS.
// Environment: AGC_FLOOR_TEMPLATE (the monerod `get_block_template` JSON and the mempool, written by the script), AGC_FLOOR_DRIVER (the driver binary),
// AGC_FLOOR_OUT (the fixture directory), AGC_FLOOR_THREADS (solver threads, default 6), AGC_FLOOR_COMMAND (the command line, for the manifest).
// Story 19.21 (D-834, D-919 item 8) adds three OPTIONAL variables for `testnet/scripts/monero_release_check.py`, which runs this generator on a SCRATCH copy of the
// fixture directory against a stagenet or testnet template (the committed fixture is never its target); with none of them set the generator behaves as before:
// AGC_FLOOR_MIN_TXS (the fewest transactions the template must carry, default 3; a quiet stagenet may carry none), AGC_FLOOR_NEGATIVE_CONTROLS=1 (before the
// accept, submit two copies of the solved block with the aux proof damaged, each of which the node must refuse, and write the refusals into the manifest),
// AGC_FLOOR_REAL_BLOCKS (a JSON file of `[{"height": h, "blob": "<hex>"}]`: real blocks of the daemon, each decoded by the `monero` crate's block decoder (`deserialize_monero_block_from_hex`; AGC's own coinbase output
// decoder is private to the node crate and is not called here: DW-2331), the results written into the manifest).
//   cd node && AGC_FLOOR_TEMPLATE=... AGC_FLOOR_DRIVER=... AGC_FLOOR_OUT=... cargo test --release --no-default-features -p agc_node --lib write_the_story_19_12_floor_fixture -- --ignored --nocapture --test-threads=1
use std::{path::PathBuf, process::Command, sync::Arc, time::Instant};

use monero::consensus::Encodable;
use sha2::{Digest, Sha256};
use tari_common::configuration::Network;
use tari_core::{
    chain_storage::{agc_selector::ChainModelHost, chain_model_driver::ChainModelDriver},
    consensus::BaseNodeConsensusManager,
    proof_of_work::monero_rx::{
        self,
        deserialize_monero_block_from_hex,
        CoinbasePrefix,
        CoinbasePrefixMode,
        FixedByteArray,
        MoneroPowData,
    },
};
use tari_storage::lmdb_store::LMDBConfig;
use tari_transaction_components::tari_proof_of_work::Difficulty;
use tari_utilities::hex::Hex;

use crate::{
    grpc::agc_blocks::{submit, template, ProtoCoinbase},
    miner_pow::encode_pow_data,
    miner_solve::{SolveMode, Solver},
};

const NET: Network = Network::TestNet;

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set: run testnet/scripts/make_floor_fixture.sh"))
}

fn leb128(mut v: u64) -> Vec<u8> {
    let mut out = Vec::new();
    while v >= 0x80 {
        out.push((v & 0x7f) as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
    out
}

/// What P2Pool's own code answered: `key=value` lines, `proof` repeated.
struct Answer {
    nonce: u32,
    n_chains: u8,
    path: u32,
    root: Vec<u8>,
    tag: String,
    proof: Vec<Vec<u8>>,
    raw: String,
}

fn ask_p2pool(driver: &str, consensus_id: &str, sidechain_id: &str, chain_id: &[u8], mm_hash: &[u8]) -> Answer {
    let out = Command::new(driver)
        .args([consensus_id, sidechain_id, &hex::encode(chain_id), &hex::encode(mm_hash)])
        .output()
        .expect("the p2pool_mm_driver runs");
    assert!(out.status.success(), "the driver failed: {}", String::from_utf8_lossy(&out.stderr));
    let raw = String::from_utf8(out.stdout).unwrap();
    let get = |k: &str| raw.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).unwrap_or_else(|| panic!("the driver printed no {k}")).to_string();
    Answer {
        nonce: get("nonce").parse().unwrap(),
        n_chains: get("n_chains").parse().unwrap(),
        path: get("path").parse().unwrap(),
        root: hex::decode(get("root")).unwrap(),
        tag: get("tag"),
        proof: raw.lines().filter_map(|l| l.strip_prefix("proof=")).map(|h| hex::decode(h).unwrap()).collect(),
        raw,
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "the generator of the Story 19.12 floor fixture: needs a monerod template, the P2Pool driver and minutes of RandomX; run by testnet/scripts/make_floor_fixture.sh"]
async fn write_the_story_19_12_floor_fixture() {
    let out_dir = PathBuf::from(env("AGC_FLOOR_OUT"));
    let driver_bin = env("AGC_FLOOR_DRIVER");
    let threads: usize = std::env::var("AGC_FLOOR_THREADS").ok().and_then(|t| t.parse().ok()).unwrap_or(6);
    // The vectors of deliverable A share the fixture directory and its SHA256SUMS: refuse before minutes of solving, not after.
    assert!(out_dir.join("randomx_vectors.tsv").is_file(), "{} has no randomx_vectors.tsv: AGC_FLOOR_OUT must be the committed fixture directory", out_dir.display());
    let tmpl: serde_json::Value = serde_json::from_slice(&std::fs::read(env("AGC_FLOOR_TEMPLATE")).unwrap()).unwrap();
    let result = &tmpl["template"]["result"];
    let blob = result["blocktemplate_blob"].as_str().expect("blocktemplate_blob");
    let seed_hex = result["seed_hash"].as_str().expect("seed_hash");
    let mempool = tmpl["mempool"]["tx_hashes"].as_array().expect("mempool tx_hashes").len();

    // 1. the node, at TestNet's constants, and its template for block 1
    let rules = BaseNodeConsensusManager::builder(NET).build().expect("TestNet rules");
    let dir = tempfile::tempdir().unwrap();
    let host = ChainModelHost::start(NET, rules.clone(), dir.path(), LMDBConfig::default(), tari_core::proof_of_work::randomx_factory::RandomXFactory::default()).unwrap();
    ChainModelDriver::apply_genesis(&host).unwrap();
    let driver: Arc<dyn ChainModelDriver> = Arc::new(host);
    let answer = template(Some(driver.clone()), ProtoCoinbase { pk: { let mut p = vec![0u8; 32]; p[31] = 19; p }, tag_field: vec![12; 32] }).await.expect("template");
    let block = answer.block.expect("block");
    let height = block.header.as_ref().unwrap().height;
    let block_timestamp = block.header.as_ref().unwrap().timestamp;
    assert_eq!(height, 1);
    let target = answer.target_difficulty;
    assert_eq!(target, 60_000, "TestNet's floor");
    let mm_hash = answer.merge_mining_hash.clone();
    let chain_id = answer.chain_id.clone();
    let genesis_id = driver.hash_at(0).unwrap().expect("genesis");

    // 2. P2Pool's own merge-mining code. The side chain's consensus id and its block id are stand-ins (no P2Pool side chain runs here): they are the
    //    SECOND leaf of the aux tree, which AGC's verifier never reads.
    let consensus_id = hex::encode(Sha256::digest(b"agc story 19.12: a stand-in P2Pool consensus id"));
    let sidechain_id = hex::encode(Sha256::digest(b"agc story 19.12: a stand-in P2Pool side chain block id"));
    let p2pool = ask_p2pool(&driver_bin, &consensus_id, &sidechain_id, &chain_id, &mm_hash);
    assert_eq!(p2pool.proof.len(), 1, "two chains: a proof of one sibling");

    // 3. the real Monero template, the tag in its coinbase, and the check that the bytes are P2Pool's
    let mut mblock = deserialize_monero_block_from_hex(blob).expect("the monerod template");
    let txs = mblock.tx_hashes.len();
    let min_txs: usize = std::env::var("AGC_FLOOR_MIN_TXS").ok().map(|t| t.parse().expect("AGC_FLOOR_MIN_TXS is a number")).unwrap_or(3);
    assert!(txs >= min_txs, "a template with at least {min_txs} transactions, not {txs}");
    monero_rx::insert_aux_chain_mr_and_info_into_block(&mut mblock, &p2pool.root, p2pool.n_chains, p2pool.nonce).expect("the tag goes in");
    let mut coinbase_bytes = Vec::new();
    mblock.miner_tx.consensus_encode(&mut coinbase_bytes).unwrap();
    let tag_bytes = hex::decode(&p2pool.tag).expect("the driver's tag is hex");
    assert!(
        coinbase_bytes.windows(tag_bytes.len()).any(|w| w == tag_bytes.as_slice()),
        "the coinbase does not carry P2Pool's tag {} byte for byte: AGC's encoding and P2Pool's differ",
        p2pool.tag
    );
    let hashes = monero_rx::create_ordered_transaction_hashes_from_block(&mblock);
    assert_eq!(hashes.len(), txs + 1);
    let merkle_root = monero_rx::tree_hash(&hashes).expect("tree hash");
    let coinbase_merkle_proof = monero_rx::create_merkle_proof(&hashes, &hashes[0]).expect("coinbase proof");
    // The aux proof is P2Pool's, not AGC's `create_merkle_proof`: the wire form of the proof is `varint(len) || hashes || varint(path)`.
    let mut proof_bytes = leb128(p2pool.proof.len() as u64);
    for h in &p2pool.proof {
        proof_bytes.extend_from_slice(h);
    }
    proof_bytes.extend(leb128(u64::from(p2pool.path)));
    let aux_chain_merkle_proof = borsh::BorshDeserialize::try_from_slice(&proof_bytes).expect("P2Pool's proof decodes");
    let coinbase = mblock.miner_tx.clone();
    let mut prefix = Vec::new();
    coinbase.prefix.version.consensus_encode(&mut prefix).unwrap();
    coinbase.prefix.unlock_time.consensus_encode(&mut prefix).unwrap();
    coinbase.prefix.inputs.consensus_encode(&mut prefix).unwrap();
    coinbase.prefix.outputs.consensus_encode(&mut prefix).unwrap();
    let coinbase_prefix = match CoinbasePrefixMode::for_height(&rules, height) {
        CoinbasePrefixMode::Derived => CoinbasePrefix::Prefix(prefix.try_into().expect("coinbase prefix length")),
    };
    let mut data = MoneroPowData {
        header: mblock.header.clone(),
        randomx_key: FixedByteArray::from_hex(seed_hex).expect("seed"),
        transaction_count: u16::try_from(hashes.len()).unwrap(),
        merkle_root,
        coinbase_merkle_proof,
        coinbase_tx_extra: coinbase.prefix.extra,
        coinbase_prefix,
        aux_chain_merkle_proof,
    };

    // 3b. Story 19.21: real blocks of the daemon, each through the `monero` crate's block decoder (not AGC's coinbase output decoder: private, DW-2331); a refusal is RECORDED (the script's judge reds it), never a panic
    let mut real_blocks = Vec::new();
    if let Ok(path) = std::env::var("AGC_FLOOR_REAL_BLOCKS") {
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("AGC_FLOOR_REAL_BLOCKS ({path}) cannot be read: {e}"));
        let list: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or_else(|e| panic!("AGC_FLOOR_REAL_BLOCKS ({path}) is not JSON: {e}"));
        for b in list.as_array().expect("AGC_FLOOR_REAL_BLOCKS is a JSON array") {
            let (h, blob) = (b["height"].as_u64().expect("height"), b["blob"].as_str().expect("blob"));
            match deserialize_monero_block_from_hex(blob) {
                Ok(m) => real_blocks.push(serde_json::json!({"height": h, "decoded": true, "major_version": m.header.major_version.0, "transactions": m.tx_hashes.len()})),
                Err(e) => real_blocks.push(serde_json::json!({"height": h, "decoded": false, "error": e.to_string()})),
            }
        }
        eprintln!("decoded {} real blocks, {} refused", real_blocks.len(), real_blocks.iter().filter(|b| b["decoded"] == false).count());
    }

    // 4. solve to the floor; the SAME proof with bit 0 of the nonce flipped must miss it
    let mut solver = Solver::new(SolveMode::Light, threads).unwrap();
    let began = Instant::now();
    let mut start = 0u32;
    let (nonce, achieved, hashes_total, flipped_achieved) = loop {
        let solution = solver.solve(&mut data, target, start).expect("a solution");
        let mut other = data.clone();
        other.header.nonce = solution.nonce ^ 1;
        let h = solver.hash_of(&other).unwrap();
        let flipped = Difficulty::little_endian_difficulty(&h).unwrap().as_u64();
        if flipped < target {
            break (solution.nonce, solution.achieved, solution.hashes, flipped);
        }
        start = solution.nonce.checked_add(1).expect("the solved nonce is u32::MAX: no nonce left to try, ask for a new template");
        eprintln!("the bit-0 neighbour of nonce {} also reaches the target ({flipped}); solving again from {start}", solution.nonce);
    };
    let seconds = began.elapsed().as_secs_f64();
    data.header.nonce = nonce;
    eprintln!("solved: nonce {nonce}, difficulty {achieved} (target {target}), {hashes_total} hashes in the last search, {seconds:.1} s in all; the flipped nonce achieves {flipped_achieved}");

    // 4b. Story 19.21: two damaged copies of the SOLVED block. The aux proof is not part of the RandomX input, so the work still stands: what the node refuses is the proof.
    let mut controls = Vec::new();
    if std::env::var("AGC_FLOOR_NEGATIVE_CONTROLS").as_deref() == Ok("1") {
        let proof_for = |siblings: &[Vec<u8>], path: u32| -> Vec<u8> {
            let mut b = leb128(siblings.len() as u64);
            for h in siblings {
                b.extend_from_slice(h);
            }
            b.extend(leb128(u64::from(path)));
            b
        };
        assert!(
            p2pool.proof.first().is_some_and(|sibling| !sibling.is_empty()),
            "AGC_FLOOR_NEGATIVE_CONTROLS needs an aux proof with at least one non-empty sibling to damage, and P2Pool's answer has none"
        );
        assert!(
            p2pool.n_chains >= 2,
            "AGC_FLOOR_NEGATIVE_CONTROLS needs p2pool.n_chains >= 2 (a one-chain tree has no sibling to damage and no other slot), got {}",
            p2pool.n_chains
        );
        let mut flipped = p2pool.proof.clone();
        flipped[0][0] ^= 1;
        let cases: Vec<(&str, Vec<u8>)> = vec![
            ("aux proof: one bit of the sibling hash flipped", proof_for(&flipped, p2pool.path)),
            ("aux proof: the other chain's slot (path bit 0 flipped)", proof_for(&p2pool.proof, p2pool.path ^ 1)),
        ];
        for (name, bytes) in cases {
            let mut other = data.clone();
            other.aux_chain_merkle_proof = borsh::BorshDeserialize::try_from_slice(&bytes).expect("the damaged proof still decodes");
            let damaged = crate::with_pow_data(block.clone(), encode_pow_data(&other).unwrap()).expect("with pow");
            match submit(Some(driver.clone()), damaged).await {
                Ok(_) => panic!("the node ACCEPTED a block with a damaged aux proof ({name}): the check would accept anything"),
                Err(status) => {
                    eprintln!("negative control refused: {name}: {status}");
                    controls.push(serde_json::json!({"control": name, "accepted": false, "refused_with": status.to_string()}));
                },
            }
        }
    }

    // 5. the node must take it
    let mined = crate::with_pow_data(block, encode_pow_data(&data).unwrap()).expect("with pow");
    let ok = submit(Some(driver.clone()), mined).await.expect("the in-process TestNet node accepts the floor block");
    assert_eq!(ok.height, 1);
    let block_bytes = driver.block_bytes_at(1).unwrap().expect("the node kept the block");

    std::fs::create_dir_all(&out_dir).unwrap();
    let mut monero_template = serde_json::to_vec_pretty(&tmpl).unwrap();
    monero_template.push(b'\n');
    let files: Vec<(&str, Vec<u8>)> = vec![
        ("floor_block.bin", block_bytes.clone()),
        ("monero_template.json", monero_template),
        ("p2pool_driver_output.txt", format!("args: {consensus_id} {sidechain_id} {} {}\n{}", hex::encode(&chain_id), hex::encode(&mm_hash), p2pool.raw).into_bytes()),
    ];
    let mut manifest = serde_json::json!({
        "story": "19.12 (D-834): the TestNet floor fixture. [CANDIDATE]; nothing here clears I-9",
        "network": "TestNet",
        "genesis_id": hex::encode(genesis_id.as_slice()),
        "chain_id": hex::encode(&chain_id),
        "height": 1,
        "target_difficulty": target,
        "achieved_difficulty": achieved,
        "monero_nonce": nonce,
        "flipped_nonce_bit0_achieved_difficulty": flipped_achieved,
        "randomx_seed": seed_hex,
        "monero_transactions_in_block": hashes.len(),
        "monero_mempool_transactions": mempool,
        "merge_mining_hash": hex::encode(&mm_hash),
        "p2pool_tag": p2pool.tag,
        "p2pool_root": hex::encode(&p2pool.root),
        "p2pool_aux_nonce": p2pool.nonce,
        "p2pool_chains": p2pool.n_chains,
        "p2pool_path": p2pool.path,
        "block_timestamp": block_timestamp,
        "solver": format!("agc_node::miner_solve::Solver light mode, {threads} threads; {seconds:.1} s wall clock"),
        "command": std::env::var("AGC_FLOOR_COMMAND").unwrap_or_default(),
    });
    if !controls.is_empty() {
        manifest["negative_controls"] = serde_json::json!(controls);
    }
    if std::env::var("AGC_FLOOR_REAL_BLOCKS").is_ok() {
        manifest["real_blocks"] = serde_json::json!(real_blocks);
    }
    let mut files = files;
    files.push(("manifest.json", { let mut m = serde_json::to_vec_pretty(&manifest).unwrap(); m.push(b'\n'); m }));
    let mut sums = String::new();
    for (name, bytes) in &files {
        std::fs::write(out_dir.join(name), bytes).unwrap();
        sums.push_str(&format!("{}  {name}\n", hex::encode(Sha256::digest(bytes))));
    }
    // the vectors of deliverable A share this directory and this sums file
    let vectors = std::fs::read(out_dir.join("randomx_vectors.tsv")).expect("randomx_vectors.tsv is committed beside the fixture");
    sums.push_str(&format!("{}  randomx_vectors.tsv\n", hex::encode(Sha256::digest(&vectors))));
    std::fs::write(out_dir.join("SHA256SUMS"), sums).unwrap();
    eprintln!("wrote {}", out_dir.display());
}
