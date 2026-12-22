// Copyright 2026. The AggoraCoin Project
//
// Story 19.17a: the forge's tests. The honest proof is `mine_pow`'s over the canned Monero template; each kind is checked field by field against it,
// and the node's OWN merge-mining verifier (`monero_rx::verify_header`, through a test header that carries only what it reads) judges each one. No
// refusal text is compared with an expected one: a verdict is accepted or not, and the text is the node's.
use tari_common_types::types::FixedHash;
use tari_core::{blocks::HeaderFields, proof_of_work::monero_rx::verify_header};
use tari_transaction_components::tari_proof_of_work::{PowAlgorithm, PowData, ProofOfWork};
use tari_utilities::epoch_time::EpochTime;

use super::*;
use crate::mutate::*;

const NET: Network = Network::LocalNet;
const HEIGHT: u64 = 1;

fn rules() -> BaseNodeConsensusManager {
    BaseNodeConsensusManager::builder(NET).build().unwrap()
}

fn chain_id_of(network: Network) -> [u8; 32] {
    let r = BaseNodeConsensusManager::builder(network).build().unwrap();
    <[u8; 32]>::try_from(aux_chain_id(&r.get_genesis_block()).as_slice()).unwrap()
}

/// The honest proof for merge-mining hash `mm`, as agc_miner makes it at difficulty 1.
fn honest_for(mm: [u8; 32]) -> (MoneroPowData, Vec<u8>) {
    let r = rules();
    let bytes = mine_pow(&r, HEIGHT, mm, MoneroTemplate::canned().unwrap(), Work::NoHashing).unwrap().pow_data;
    (decode(&r, HEIGHT, &bytes).unwrap(), bytes)
}

/// Only what `verify_header` reads: the height, the merge-mining hash and the proof of work.
struct TestHeader {
    mm: FixedHash,
    pow: ProofOfWork,
}

impl TestHeader {
    fn new(mm: [u8; 32], pow_data: Vec<u8>) -> Self {
        let mut pow = ProofOfWork::new(PowAlgorithm::RandomXM);
        pow.pow_data = PowData::try_from(pow_data).unwrap();
        TestHeader { mm: FixedHash::from(mm), pow }
    }
}

impl HeaderFields for TestHeader {
    fn version(&self) -> u16 {
        0
    }

    fn height(&self) -> u64 {
        HEIGHT
    }

    fn prev_hash(&self) -> FixedHash {
        FixedHash::zero()
    }

    fn timestamp(&self) -> EpochTime {
        EpochTime::from(0)
    }

    fn pow(&self) -> &ProofOfWork {
        &self.pow
    }

    fn nonce(&self) -> u64 {
        0
    }

    fn merge_mining_hash(&self) -> FixedHash {
        self.mm
    }

    fn header_hash(&self) -> FixedHash {
        FixedHash::zero()
    }
}

/// The node's verdict on `pow_data` for a header committing to `mm`, under the chain id `chain`.
fn node_takes(mm: [u8; 32], pow_data: Vec<u8>, chain: [u8; 32]) -> bool {
    verify_header(&TestHeader::new(mm, pow_data), &FixedHash::from(chain), &rules()).is_ok()
}

fn bytes_of(f: Forged) -> Vec<u8> {
    match f {
        Forged::Bytes(b) => b,
        Forged::Data { data, .. } => encode_pow_data(&data).unwrap(),
    }
}

#[test]
fn story_19_17_each_kind_changes_exactly_one_named_part_of_the_honest_block() {
    let mm = [7u8; 32];
    let (honest, honest_bytes) = honest_for(mm);
    let (_, previous) = honest_for([8u8; 32]);
    let template = MoneroTemplate::canned().unwrap();
    let (own, other) = (chain_id_of(NET), chain_id_of(Network::TestNet));
    assert_ne!(own, other, "two networks, two chain ids (both read, never typed)");
    let inputs = Inputs {
        honest: &honest,
        honest_bytes: &honest_bytes,
        template: &template,
        mm_hash: mm,
        own_chain_id: Some(own),
        other_chain_id: Some(other),
        previous_pow: Some(&previous),
    };
    // The control: the node's own verifier takes the honest proof.
    assert!(node_takes(mm, honest_bytes.clone(), own), "the honest control");

    // The kinds that keep the honest proof and change named fields of it.
    for kind in [Kind::WrongTag, Kind::ForgedMerklePath, Kind::OtherChainId] {
        let Forged::Data { data, resolve } = forge_pow(kind, &inputs).unwrap() else { panic!("{}: a decodable proof", kind.name()) };
        assert_eq!(changed_fields(&honest, &data).unwrap(), kind.parts().to_vec(), "{}: exactly its named parts change", kind.name());
        assert_eq!(encode_pow_data(&restore(&data, &honest, kind.parts())).unwrap(), honest_bytes, "{}: nothing else changed", kind.name());
        assert_eq!(resolve, kind.parts().contains(&MERKLE_ROOT), "{}: solved again exactly when the hashed blob changed", kind.name());
        assert!(!node_takes(mm, encode_pow_data(&data).unwrap(), own), "{}: the node's verifier refuses it", kind.name());
    }
    // other-chain-id is a well-formed tag FOR THE OTHER CHAIN: the node's verifier takes it under TestNet's id. This also checks the forge's copy of the
    // leaf derivation against the node's.
    let other_bytes = bytes_of(forge_pow(Kind::OtherChainId, &inputs).unwrap());
    assert!(node_takes(mm, other_bytes, other), "the other chain's node would take the other-chain-id tag");
    let (nonce, _) = other_chain_tag(mm, &other, &own).unwrap();
    assert_eq!((aux_position(&other, nonce, 2), aux_position(&own, nonce, 2)), (0, 1));
    assert!(other_chain_tag(mm, &own, &own).is_err());

    // below-target: only the Monero nonce.
    let lower = with_nonce(&honest, honest.header.nonce.wrapping_add(1));
    assert_eq!(changed_fields(&honest, &lower).unwrap(), Kind::BelowTarget.parts().to_vec());
    assert!(forge_pow(Kind::BelowTarget, &inputs).is_err(), "built with the solver, not here");

    // bad-pow: the honest bytes less one, which the node cannot decode.
    let bad = bytes_of(forge_pow(Kind::BadPow, &inputs).unwrap());
    assert_eq!(bad.as_slice(), &honest_bytes[..honest_bytes.len() - 1]);
    assert!(decode(&rules(), HEIGHT, &bad).is_err());
    assert!(!node_takes(mm, bad, own));

    // replayed-monero-work: the previous block's proof, whole; valid for its own block, refused for this one.
    let replay = bytes_of(forge_pow(Kind::ReplayedMoneroWork, &inputs).unwrap());
    assert_eq!(replay, previous);
    assert_ne!(replay, honest_bytes);
    assert!(node_takes([8u8; 32], replay.clone(), own) && !node_takes(mm, replay, own));

    // honest and the stamp kinds attach the honest proof of their own header unchanged (a stamp kind's header is what differs).
    for kind in [Kind::Honest, Kind::StampAtMedian, Kind::StampOverLimit] {
        assert_eq!(bytes_of(forge_pow(kind, &inputs).unwrap()), honest_bytes, "{}", kind.name());
    }
    let parents = [100u64, 160, 220, 280];
    assert_eq!(forged_stamp(Kind::StampAtMedian, &parents, 11, 10_000, 540, STAMP_OVER_LIMIT_S).unwrap(), agc_node::miner_stamp::median_stamp(&parents).unwrap());
    assert_eq!(forged_stamp(Kind::StampAtMedian, &parents, 11, 10_000, 540, STAMP_OVER_LIMIT_S).unwrap(), 190, "the node's median of an even count");
    assert_eq!(forged_stamp(Kind::StampOverLimit, &parents, 11, 10_000, 540, STAMP_OVER_LIMIT_S).unwrap(), 10_000 + 540 + STAMP_OVER_LIMIT_S);
    // `--over-limit-s` moves it (a leg whose solve is slow); zero is never "over"
    assert_eq!(forged_stamp(Kind::StampOverLimit, &parents, 11, 10_000, 540, 120).unwrap(), 10_000 + 540 + 120);
    assert_eq!(forged_stamp(Kind::StampOverLimit, &parents, 11, 10_000, 540, 0).unwrap(), 10_000 + 540 + 1);
    assert!(forged_stamp(Kind::WrongTag, &parents, 11, 10_000, 540, STAMP_OVER_LIMIT_S).is_err());
    // every kind has a name the option takes, and the parts it names
    for kind in <Kind as clap::ValueEnum>::value_variants().iter().copied() {
        assert_eq!(<Kind as clap::ValueEnum>::from_str(kind.name(), false).unwrap(), kind);
        assert_eq!(kind.parts().is_empty(), kind == Kind::Honest, "{}", kind.name());
    }

    // (The cut of the previous block's proof from the node's own bytes is tested where the chain-model host is reachable: miner_stamp.rs,
    // `story_19_17_the_previous_blocks_proof_is_cut_from_the_nodes_own_bytes_and_checked_against_its_stripped_header`.)
}

#[test]
fn story_19_17_the_honest_kind_is_the_miners_block_byte_for_byte() {
    let r = rules();
    let mm = [3u8; 32];
    // what agc_miner computes at difficulty 1 (`mine_pow`, the canned template) ...
    let miner = mine_pow(&r, HEIGHT, mm, MoneroTemplate::canned().unwrap(), Work::NoHashing).unwrap().pow_data;
    // ... and what the forge computes from its copy of the template, then attaches for `honest`
    let template = MoneroTemplate::canned().unwrap();
    let forge = mine_pow(&r, HEIGHT, mm, copy_template(&template), Work::NoHashing).unwrap().pow_data;
    assert_eq!(forge, miner);
    let honest = decode(&r, HEIGHT, &forge).unwrap();
    let inputs = Inputs { honest: &honest, honest_bytes: &forge, template: &template, mm_hash: mm, own_chain_id: None, other_chain_id: None, previous_pow: None };
    assert_eq!(bytes_of(forge_pow(Kind::Honest, &inputs).unwrap()), miner, "byte for byte");
    assert_eq!(encode_pow_data(&honest).unwrap(), miner, "the decode re-encodes to the same bytes");
    // the honest tag is the one `retag` builds for one chain: the mutations rebuild parts the way the miner built them
    let (extra, root) = retag(&template, mm, 1, 0).unwrap();
    assert_eq!((extra.0, root), (honest.coinbase_tx_extra.0.clone(), honest.merkle_root));
}

#[test]
fn story_19_17_below_target_names_a_nonce_under_the_target_and_refuses_target_one() {
    for t in [0u64, 1] {
        let e = nonce_under_target(t, |_| Ok(u64::MAX)).unwrap_err();
        assert!(e.contains("2 or more"), "{t}: {e}");
    }
    // the FIRST nonce under the target
    let seen = [10u64, 9, 3, 1];
    assert_eq!(nonce_under_target(5, |n| Ok(seen[n as usize])).unwrap(), (2, 3));
    // a hash error stops the search, and a run where every nonce meets the target ends by name
    assert!(nonce_under_target(5, |_| Err("no VM".to_string())).unwrap_err().contains("no VM"));
    assert!(nonce_under_target(5, |_| Ok(5)).unwrap_err().contains("no nonce under"));
    // with the real solver (light mode, one thread): the nonce's hash, recomputed, achieves less than the target, and only the nonce changed
    let (honest, _) = honest_for([5u8; 32]);
    let mut solver = Solver::new(SolveMode::Light, 1).unwrap();
    let target = 1_000u64;
    let mut achieved = |n: u32| -> Result<u64, String> {
        let h = solver.hash_of(&with_nonce(&honest, n))?;
        Difficulty::little_endian_difficulty(&h).map(|d| d.as_u64()).map_err(|e| e.to_string())
    };
    let (nonce, under) = nonce_under_target(target, &mut achieved).unwrap();
    assert!(under < target);
    assert_eq!(achieved(nonce).unwrap(), under, "the same hash, recomputed");
    let changed = changed_fields(&honest, &with_nonce(&honest, nonce)).unwrap();
    assert!(changed.iter().all(|f| *f == HEADER_NONCE), "only the nonce: {changed:?}");
}

#[test]
fn story_19_17_the_tool_reads_the_refusal_it_prints_and_types_none() {
    let parts = vec!["merkle_root".to_string()];
    let changed: &[&str] = &[MERKLE_ROOT, COINBASE_TX_EXTRA];
    let built = Built { kind: Kind::WrongTag, parts: &parts, changed_fields: Some(changed), height: 4, target: 9, stamp: 77 };
    let keys = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    // whatever the node says is what the line says, verbatim, with its code
    let mut shapes = Vec::new();
    for said in ["anything at all", "", "ünïcödé \"quoted\" {braces}", &"x".repeat(5_000)] {
        let refused = Err(tonic::Status::invalid_argument(said));
        let line = node_line(3, "http://127.0.0.1:1", &built, Outcome::Answered(&refused));
        assert_eq!(line["reason"], said);
        assert_eq!((line["accepted"].clone(), line["code"].clone(), line["kind"].clone(), line["order"].clone()), (json!(false), json!("InvalidArgument"), json!("wrong-tag"), json!(3)));
        assert!(line["error"].is_null());
        shapes.push(keys(&line));
    }
    let applied = Ok((4, vec![0xab; 32]));
    let ok = node_line(0, "n", &built, Outcome::Answered(&applied));
    assert_eq!((ok["accepted"].clone(), ok["reason"].clone(), ok["applied_height"].clone()), (json!(true), Value::Null, json!(4)));
    shapes.push(keys(&ok));
    // a node not reached, or not sent to, gives no verdict, and the tool's own text is never put in `reason`
    let gone = node_line(1, "n", &built, Outcome::NoVerdict("cannot reach n"));
    assert!(gone["accepted"].is_null() && gone["reason"].is_null() && gone["error"] == "cannot reach n");
    shapes.push(keys(&gone));
    assert!(shapes.windows(2).all(|w| w[0] == w[1]), "every line carries the same keys");
    assert_eq!(ok["changed_fields"], json!(["merkle_root", "coinbase_tx_extra"]));
    // the sources hold none of the node's refusal texts (the needles are split so this file does not hold them either)
    let sources = [include_str!("../agc_pow_forge.rs"), include_str!("mutate.rs")];
    let needles = [
        concat!("median ", "timestamp"),
        concat!("Future ", "Time Limit"),
        concat!("merge mining ", "tag"),
        concat!("AchievedDifficulty", "TooLow"),
        concat!("InvalidMerkle", "Root"),
        concat!("Aux chain merkle ", "proof rejected"),
        concat!("was not ", "found"),
        concat!("less or ", "equal"),
    ];
    for (i, src) in sources.iter().enumerate() {
        for n in needles {
            assert!(!src.contains(n), "source {i} types the node's text {n:?}");
        }
    }
}

#[test]
fn story_19_17_a_non_loopback_address_is_refused_before_any_connection() {
    for good in ["http://127.0.0.1:28111", "http://10.1.2.3:18142", "http://172.16.0.1:1", "http://192.168.7.8:1", "https://127.0.0.1:1", "http://[::1]:1", "http://[::ffff:10.0.0.1]:1"] {
        assert!(check_url(good).is_ok(), "{good}");
    }
    for bad in [
        "http://8.8.8.8:1",
        "http://172.32.0.1:1",
        "http://169.254.1.1:1",
        "http://[2001:db8::1]:1",
        "http://[::ffff:8.8.8.8]:1",
        "http://localhost:28111",
        "http://example.com:1",
        "ftp://127.0.0.1:1",
        "127.0.0.1:28111",
        "not a url",
    ] {
        let e = check_url(bad).unwrap_err();
        assert!(e.starts_with("refused"), "{bad}: {e}");
    }
    // the run refuses before it connects: a refused address anywhere in the list stops it at once, the loopback one before it is never dialled
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    for (grpc, monerod) in [(vec!["http://8.8.8.8:1"], None), (vec!["http://127.0.0.1:9", "http://1.1.1.1:1"], None), (vec!["http://127.0.0.1:9"], Some("http://example.com:18081"))] {
        let mut argv = vec!["agc_pow_forge", "--kind", "honest"];
        for g in &grpc {
            argv.extend(["--grpc", g]);
        }
        if let Some(m) = monerod {
            argv.extend(["--monerod", m, "--xmr-addr", "x"]);
        }
        let started = std::time::Instant::now();
        let e = rt.block_on(run(Args::try_parse_from(argv).unwrap())).unwrap_err();
        assert!(e.starts_with("refused"), "{grpc:?}: {e}");
        assert!(started.elapsed() < std::time::Duration::from_secs(2), "no connection was tried");
    }
    // only LocalNet
    let e = rt.block_on(run(Args::try_parse_from(["agc_pow_forge", "--kind", "honest", "--grpc", "http://127.0.0.1:9", "--network", "testnet"]).unwrap())).unwrap_err();
    assert!(e.contains("LocalNet alone"), "{e}");
}

#[test]
fn story_19_17_an_over_limit_stamp_that_the_clock_has_reached_is_not_submitted() {
    let (ftl, set_at) = (540u64, 1_000u64);
    let stamp = set_at + ftl + STAMP_OVER_LIMIT_S;
    // more than the guard over the limit: submitted
    for now in [set_at, set_at + STAMP_OVER_LIMIT_S - OVER_LIMIT_SUBMIT_GUARD_S - 1] {
        assert_eq!(over_limit_expired(stamp, now, ftl, set_at), None, "{now}");
    }
    // within the guard of the limit (the second could turn before the node judges it), at it, or past it: not submitted, with the seconds since it was set
    for now in [set_at + STAMP_OVER_LIMIT_S - OVER_LIMIT_SUBMIT_GUARD_S, set_at + STAMP_OVER_LIMIT_S, set_at + 60] {
        let why = over_limit_expired(stamp, now, ftl, set_at).expect("expired");
        assert!(why.contains("expired before submission") && why.contains(&format!("{} s after", now - set_at)), "{why}");
    }
}

/// Re-solving a mutated proof whose hashed blob changed (`wrong-tag`, `other-chain-id`) at a small target above 1 with the light solver gives a
/// proof that meets the target and changes only the kind's parts and the Monero nonce.
#[test]
fn story_19_17_a_resolved_mutation_meets_the_target_and_changes_only_its_parts_and_the_nonce() {
    let mm = [9u8; 32];
    let (honest, honest_bytes) = honest_for(mm);
    let template = MoneroTemplate::canned().unwrap();
    let inputs = Inputs {
        honest: &honest,
        honest_bytes: &honest_bytes,
        template: &template,
        mm_hash: mm,
        own_chain_id: Some(chain_id_of(NET)),
        other_chain_id: Some(chain_id_of(Network::TestNet)),
        previous_pow: None,
    };
    let mut solver = Solver::new(SolveMode::Light, 1).unwrap();
    let target = 8u64;
    for kind in [Kind::WrongTag, Kind::OtherChainId] {
        let Forged::Data { mut data, resolve: true } = forge_pow(kind, &inputs).unwrap() else { panic!("{}: a proof to solve again", kind.name()) };
        let s = solver.solve(&mut data, target, 0).unwrap();
        assert!(s.achieved >= target, "{}: {s:?}", kind.name());
        let h = solver.hash_of(&data).unwrap();
        assert!(Difficulty::little_endian_difficulty(&h).unwrap().as_u64() >= target, "{}: the hash, recomputed, meets the target", kind.name());
        let changed = changed_fields(&honest, &data).unwrap();
        for part in kind.parts() {
            assert!(changed.contains(part), "{}: {part} changed", kind.name());
        }
        assert!(changed.iter().all(|f| kind.parts().contains(f) || *f == HEADER_NONCE), "{}: only its parts and the nonce: {changed:?}", kind.name());
    }
}
