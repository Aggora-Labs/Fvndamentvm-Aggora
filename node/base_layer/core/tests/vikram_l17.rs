// Vikram, 2026-10-29, Story 12.24 task 0 (L-17, Coinspect TARI-028): hostile Monero coinbase / extra-field bytes against
// the peer-facing parse of `MoneroPowData`, on `monero 0.21.0`. A panic is caught and counted, never hidden.
//
// Story 12.24: this file is the committed regression test (the original sitting copy is kept in
// an internal security record (not published) as a dated record; this one is canonical). Run:
//   cd node && OPENSSL_DIR=... OPENSSL_STATIC=1 LIBRARY_PATH=/usr/lib/x86_64-linux-gnu \
//     cargo test --release --no-default-features -p tari_core --test vikram_l17 -- --nocapture --test-threads=1
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

use borsh::BorshSerialize;
use tari_common::configuration::Network;
use tari_common_types::types::FixedHash;
use tari_core::{
    blocks::agc_block::{AgcBlockHeader, AgcHeaderView},
    consensus::BaseNodeConsensusManager,
    proof_of_work::monero_rx::{
        CoinbasePrefixMode,
        MerkleTreeParameters,
        MoneroPowData,
        deserialize_monero_block_from_hex,
        verify_header_at_rules_height,
    },
    test_helpers::merge_mining::{monero_pow_for, seed_for_height},
};
use tari_transaction_components::tari_proof_of_work::{PowAlgorithm, ProofOfWork};
use tari_utilities::epoch_time::EpochTime;

const NET: Network = Network::LocalNet;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

fn rules() -> BaseNodeConsensusManager {
    BaseNodeConsensusManager::builder(NET).build().expect("localnet rules")
}

fn header_with(pow_data: &[u8]) -> Option<AgcBlockHeader> {
    let mut pow = ProofOfWork::new(PowAlgorithm::RandomXM);
    pow.pow_data = pow_data.to_vec().try_into().ok()?;
    Some(AgcBlockHeader {
        version: 0,
        height: 1,
        prev_hash: FixedHash::zero(),
        timestamp: EpochTime::from(1),
        note_root: Default::default(),
        body_root: FixedHash::zero(),
        pow,
        nonce: 0,
    })
}

#[derive(Debug, PartialEq)]
enum Outcome {
    Accepted,
    Refused,
    TooBigForThePowDataCap,
    Panic(String),
}

/// The peer path: `verify_header_at_rules_height` (which calls `from_header_at_rules_height`, the borsh parse,
/// `check_prefix_is_well_formed`, `ExtraField::try_parse`, the merge-mining tag and Merkle checks).
fn probe(pow_data: &[u8]) -> Outcome {
    let Some(h) = header_with(pow_data) else { return Outcome::TooBigForThePowDataCap };
    let rules = rules();
    let r = catch_unwind(AssertUnwindSafe(|| {
        let view = AgcHeaderView::new(&h, NET);
        verify_header_at_rules_height(&view, &FixedHash::zero(), &rules, 1)
    }));
    match r {
        Ok(Ok(_)) => Outcome::Accepted,
        Ok(Err(_)) => Outcome::Refused,
        Err(p) => Outcome::Panic(
            p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default(),
        ),
    }
}

fn valid_pow_data() -> Vec<u8> {
    let rules = rules();
    let mm = FixedHash::from([3u8; 32]);
    monero_pow_for(&rules, 1, mm, &seed_for_height(1), None).pow_data.to_vec()
}

fn parsed(rules: &BaseNodeConsensusManager, bytes: &[u8]) -> MoneroPowData {
    let mode = CoinbasePrefixMode::for_height(rules, 1);
    MoneroPowData::deserialize_with_mode(&mut &bytes[..], mode).expect("the control parses")
}

/// Process-global count of panics the hook saw. The hook is quiet but counting: every test asserts it stayed 0 (a panic
/// caught by `catch_unwind` still runs the hook, so nothing can hide).
static PANICS_SEEN: AtomicUsize = AtomicUsize::new(0);

fn quiet_hook() {
    std::panic::set_hook(Box::new(|_| {
        PANICS_SEEN.fetch_add(1, Ordering::SeqCst);
    }));
}

fn assert_hook_saw_no_panic() {
    assert_eq!(PANICS_SEEN.load(Ordering::SeqCst), 0, "the panic hook ran: a hostile coinbase panicked somewhere");
}

fn report(name: &str, n: usize, panics: &[(String, String)], t: Duration, slowest: Duration) {
    println!("L17 {name}: {n} inputs, {} panics, total {:?}, slowest {:?}", panics.len(), t, slowest);
    for (input, msg) in panics.iter().take(10) {
        println!("L17   PANIC input={input} msg={msg}");
    }
}

/// Control: the honest proof reaches the extra-field parse and the tag check (it is refused only because the genesis hash
/// we hand it is not the chain's; what matters here is that the parse itself accepts it).
#[test]
fn vikram_l17_control_parses() {
    let v = valid_pow_data();
    let rules = rules();
    let p = parsed(&rules, &v);
    println!("L17 control: pow_data {} bytes, extra {} bytes, prefix mode {:?}", v.len(), p.coinbase_tx_extra.0.len(), p.coinbase_prefix.mode());
    let h = header_with(&v).unwrap();
    let r = MoneroPowData::from_header_at_rules_height(&AgcHeaderView::new(&h, NET), &rules, 1);
    assert!(r.is_ok(), "control must pass the AGC parse: {:?}", r.err());
}

/// Crafted extra fields: every SubField tag with the sizes and varints a hostile miner would choose.
#[test]
fn vikram_l17_crafted_extra_fields() {
    quiet_hook();
    let rules = rules();
    let v = valid_pow_data();
    let base = parsed(&rules, &v);
    let max_extra = rules.consensus_constants(1).max_extra_field_size();
    let big = |tag: u8, varint: &[u8]| {
        let mut e = vec![tag];
        e.extend_from_slice(varint);
        e
    };
    // varint helpers
    let ten_ff: Vec<u8> = [vec![0xffu8; 9], vec![0x01]].concat(); // u64::MAX
    let eleven: Vec<u8> = [vec![0x80u8; 10], vec![0x01]].concat(); // 11-group varint
    let overflow10: Vec<u8> = [vec![0xffu8; 9], vec![0x7f]].concat(); // > u64
    let four_mib: Vec<u8> = vec![0x80, 0x80, 0x80, 0x10]; // 2^25 = 33_554_432 = 32 MiB
    let corpus: Vec<(&str, Vec<u8>)> = vec![
        ("empty", vec![]),
        ("padding-only-255", [vec![0u8], vec![0u8; 255]].concat()),
        ("padding-then-junk", vec![0, 0, 0, 7]),
        ("tag-only-1", vec![1]),
        ("tag-1-short-key", [vec![1u8], vec![9u8; 31]].concat()),
        ("tag-2-nonce-len-u64max", big(2, &ten_ff)),
        ("tag-2-nonce-len-11groups", big(2, &eleven)),
        ("tag-2-nonce-len-overflow", big(2, &overflow10)),
        ("tag-2-nonce-len-32MiB", big(2, &four_mib)),
        ("tag-2-nonce-len-32MiB-minus-1", big(2, &[0xff, 0xff, 0xff, 0x0f])),
        ("tag-3-no-size", vec![3]),
        ("tag-3-size-only", vec![3, 255]),
        ("tag-3-params-u64max", [vec![3u8, 255], ten_ff.clone(), vec![7u8; 32]].concat()),
        ("tag-3-params-11groups", [vec![3u8, 255], eleven.clone(), vec![7u8; 32]].concat()),
        ("tag-3-params-overflow", [vec![3u8, 255], overflow10.clone(), vec![7u8; 32]].concat()),
        ("tag-3-params-0", [vec![3u8, 33, 0], vec![7u8; 32]].concat()),
        ("tag-3-trunc-hash", [vec![3u8, 33, 1], vec![7u8; 10]].concat()),
        ("tag-4-count-u64max", big(4, &ten_ff)),
        ("tag-4-count-32MiB/32", big(4, &[0x80, 0x80, 0x80, 0x01])),
        ("tag-4-count-1M-short", big(4, &[0x80, 0x80, 0x40])),
        ("tag-de-len-u64max", big(0xde, &ten_ff)),
        ("tag-de-len-32MiB", big(0xde, &four_mib)),
        ("tag-ff-unknown", vec![0xff, 1, 2, 3]),
        ("many-3-fields", {
            let mut e = Vec::new();
            while e.len() + 35 < max_extra {
                e.extend_from_slice(&[3, 33, 1]);
                e.extend_from_slice(&[9u8; 32]);
            }
            e
        }),
        ("many-1-bad-tags", {
            let mut e = Vec::new();
            while e.len() < max_extra {
                e.push(0xaa);
            }
            e
        }),
        ("many-2-nonce-bombs", {
            let mut e = Vec::new();
            while e.len() + 5 <= max_extra {
                e.push(2);
                e.extend_from_slice(&four_mib);
            }
            e
        }),
        ("max-size-zero-padding", {
            let mut e = vec![0u8];
            e.extend(std::iter::repeat(0u8).take(max_extra.saturating_sub(1)));
            e
        }),
        ("max-size+1", vec![0u8; max_extra + 1]),
    ];
    let mut panics = Vec::new();
    let t0 = Instant::now();
    let mut slowest = Duration::ZERO;
    for (name, extra) in &corpus {
        let mut p = base.clone();
        p.coinbase_tx_extra = monero::blockdata::transaction::RawExtraField(extra.to_vec());
        let mut bytes = Vec::new();
        p.serialize(&mut bytes).unwrap();
        let t = Instant::now();
        let o = probe(&bytes);
        let dt = t.elapsed();
        slowest = slowest.max(dt);
        println!("L17 extra {name:34} len={:7} -> {:?} in {:?}", extra.len(), o, dt);
        if let Outcome::Panic(m) = o {
            panics.push((name.to_string(), m));
        }
    }
    report("crafted extra fields", corpus.len(), &panics, t0.elapsed(), slowest);
    assert!(panics.is_empty(), "a hostile extra field panicked: {panics:?}");
    assert_hook_saw_no_panic();
}

/// Mutation sweep over the whole wire `pow_data`: single bytes at every offset, truncations, varint-bomb insertions.
#[test]
fn vikram_l17_mutation_sweep() {
    quiet_hook();
    let v = valid_pow_data();
    let mut panics = Vec::new();
    let mut n = 0usize;
    let mut slowest = Duration::ZERO;
    let t0 = Instant::now();
    let mut run = |label: String, bytes: Vec<u8>, panics: &mut Vec<(String, String)>| {
        let t = Instant::now();
        let o = probe(&bytes);
        slowest = slowest.max(t.elapsed());
        n += 1;
        if let Outcome::Panic(m) = o {
            panics.push((label, m));
        }
    };
    for i in 0..v.len() {
        for val in [0x00u8, 0x01, 0x7f, 0x80, 0xfe, 0xff] {
            let mut b = v.clone();
            b[i] = val;
            run(format!("set[{i}]={val:#04x}"), b, &mut panics);
        }
    }
    for l in 0..v.len() {
        run(format!("truncate[{l}]"), v[..l].to_vec(), &mut panics);
    }
    let bombs: [&[u8]; 6] = [
        &[0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01],
        &[0x80, 0x80, 0x80, 0x10],
        &[0x80; 11],
        &[0xff, 0xff, 0xff, 0x0f],
        &[0x80, 0x80, 0x80, 0x80, 0x10],
        &[0x00],
    ];
    for i in 0..v.len() {
        for (k, bomb) in bombs.iter().enumerate() {
            let mut b = v[..i].to_vec();
            b.extend_from_slice(bomb);
            b.extend_from_slice(&v[i..]);
            run(format!("insert[{i}] bomb{k}"), b.clone(), &mut panics);
            let mut c = v[..i].to_vec();
            c.extend_from_slice(bomb);
            c.extend_from_slice(&v[(i + bomb.len()).min(v.len())..]);
            run(format!("overwrite[{i}] bomb{k}"), c, &mut panics);
        }
    }
    let mut rng = Rng(0x1717_2026_1029);
    for k in 0..20_000 {
        let mut b = v.clone();
        for _ in 0..(1 + rng.next() % 4) {
            let i = (rng.next() as usize) % b.len();
            b[i] = rng.next() as u8;
        }
        if rng.next() % 5 == 0 {
            let l = (rng.next() as usize) % b.len();
            b.truncate(l);
        }
        run(format!("rand{k}"), b, &mut panics);
    }
    report("pow_data mutation sweep", n, &panics, t0.elapsed(), slowest);
    assert!(panics.is_empty(), "a mutated pow_data panicked: {panics:?}");
    assert_hook_saw_no_panic();
}

/// `MerkleTreeParameters::from_varint` on every edge value.
#[test]
fn vikram_l17_merge_mining_params_edges() {
    quiet_hook();
    let mut panics = Vec::new();
    let mut vals: Vec<u64> = vec![0, 1, 2, 255, 256, 257, 0xffff, 0x1_0000, u32::MAX as u64, 1 << 32, (1 << 40) - 1, 1 << 63, u64::MAX, u64::MAX - 1];
    for s in 0..64 {
        vals.push(1u64 << s);
        vals.push((1u64 << s).wrapping_sub(1));
        vals.push((1u64 << s).wrapping_add(1));
    }
    let n = vals.len();
    for x in vals {
        let r = catch_unwind(|| {
            if let Ok(p) = MerkleTreeParameters::from_varint(monero::VarInt(x)) {
                let _ = p.to_varint();
                let _ = (p.number_of_chains(), p.aux_nonce());
            }
        });
        if r.is_err() {
            panics.push((format!("{x:#x}"), "panic".to_string()));
        }
    }
    report("merkle tree params", n, &panics, Duration::ZERO, Duration::ZERO);
    assert!(panics.is_empty(), "{panics:?}");
    assert_hook_saw_no_panic();
}

/// The real block template (the helper's own blob), read from the helper's source so the bytes are not copied here.
fn template_hex() -> String {
    let src = include_str!("../src/test_helpers/merge_mining.rs");
    let at = src.find("let blocktemplate_blob = \"").expect("the helper's blob") + "let blocktemplate_blob = \"".len();
    src[at..at + src[at..].find('"').unwrap()].to_string()
}

/// `ExtraField::try_parse` on `monero 0.21.0` itself, outside every AGC gate, on the same hostile corpus shapes.
#[test]
fn vikram_l17_monero_try_parse_direct() {
    quiet_hook();
    let mut rng = Rng(0x2026_1029_0017);
    let seeds: Vec<Vec<u8>> = vec![
        vec![2, 0x80, 0x80, 0x80, 0x10],
        vec![2, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01],
        vec![4, 0x80, 0x80, 0x80, 0x01],
        vec![3, 255, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01],
        vec![0xde, 0x80, 0x80, 0x80, 0x10],
        [vec![3u8, 33, 1], vec![1u8; 32]].concat(),
        vec![0; 300],
    ];
    let mut panics = Vec::new();
    let (mut ok, mut partial) = (0usize, 0usize);
    let t0 = Instant::now();
    let mut n = 0;
    for s in &seeds {
        for k in 0..4000 {
            let mut b = s.clone();
            for _ in 0..(rng.next() % 6) {
                let i = (rng.next() as usize) % (b.len() + 1);
                match rng.next() % 3 {
                    0 if i < b.len() => b[i] = rng.next() as u8,
                    1 => b.insert(i, [0x00, 0x01, 0x02, 0x03, 0x04, 0xde, 0x80, 0xff][(rng.next() % 8) as usize]),
                    _ if i < b.len() => {
                        b.remove(i);
                    },
                    _ => {},
                }
            }
            n += 1;
            let raw = monero::blockdata::transaction::RawExtraField(b.clone());
            match catch_unwind(AssertUnwindSafe(|| monero::blockdata::transaction::ExtraField::try_parse(&raw))) {
                Ok(Ok(_)) => ok += 1,
                Ok(Err(_)) => partial += 1,
                Err(_) => panics.push((format!("seed{} #{k}", seeds.iter().position(|x| x == s).unwrap()), hex::encode(&b))),
            }
        }
    }
    println!("L17 monero ExtraField::try_parse direct: {n} inputs, parsed whole {ok}, partial/err {partial}");
    report("monero ExtraField::try_parse", n, &panics, t0.elapsed(), Duration::ZERO);
    assert!(panics.is_empty(), "{panics:?}");
    assert_hook_saw_no_panic();
}

/// The miner-side hex path (`deserialize_monero_block_from_hex`): mutations of the REAL block template, plus the nested-Vec
/// allocation shape the code comments describe (a `ToKey` coinbase input whose `key_offsets` count is exactly 2^22).
#[test]
fn vikram_l17_block_hex_mutations() {
    quiet_hook();
    let hex0 = template_hex();
    let base = hex::decode(&hex0).unwrap();
    assert!(deserialize_monero_block_from_hex(hex0.as_str()).is_ok(), "control: the template decodes");
    let mut panics = Vec::new();
    let mut n = 0usize;
    let mut rng = Rng(0xabcdef12345);
    let t0 = Instant::now();
    let mut slowest = Duration::ZERO;
    let mut accepted = 0usize;
    for k in 0..30_000 {
        let mut b = base.clone();
        for _ in 0..(1 + rng.next() % 4) {
            let i = (rng.next() as usize) % b.len();
            match rng.next() % 4 {
                0 => b[i] = rng.next() as u8,
                1 => b[i] = [0x00, 0x01, 0x7f, 0x80, 0xff][(rng.next() % 5) as usize],
                2 => b.insert(i, [0x80u8, 0xff, 0x00][(rng.next() % 3) as usize]),
                _ => b.truncate(i.max(1)),
            }
        }
        let hex = hex::encode(&b);
        let t = Instant::now();
        let r = catch_unwind(|| deserialize_monero_block_from_hex(hex.as_str()).is_ok());
        slowest = slowest.max(t.elapsed());
        n += 1;
        match r {
            Ok(true) => accepted += 1,
            Ok(false) => {},
            Err(_) => panics.push((format!("mut#{k}"), hex)),
        }
    }
    println!("L17 block mutations accepted as valid blocks: {accepted} of {n}");
    // The allocation-shape input: replace the coinbase's Gen input (01 ff <height>) by a ToKey input with 2^22 key offsets.
    let needle = hex::decode("01ffa5ea2701").unwrap();
    let at = base.windows(needle.len()).position(|w| w == needle).expect("the Gen input in the template");
    let mut bomb = base[..at].to_vec();
    bomb.extend_from_slice(&[0x01, 0x02, 0x00, 0x80, 0x80, 0x80, 0x02]);
    bomb.extend_from_slice(&base[at + needle.len()..]);
    let bhex = hex::encode(&bomb);
    let t = Instant::now();
    let r = catch_unwind(|| deserialize_monero_block_from_hex(bhex.as_str()).map(|_| ()).map_err(|e| e.to_string()));
    println!("L17 ToKey 2^22-offsets coinbase through deserialize_monero_block_from_hex: {:?} in {:?}", r.as_ref().map(|x| x.clone().map_err(|e| e.chars().take(80).collect::<String>())), t.elapsed());
    if r.is_err() {
        panics.push(("ToKey bomb".into(), bhex));
    }
    report("monero::Block from hex (mutated real template)", n, &panics, t0.elapsed(), slowest);
    assert!(panics.is_empty(), "{} block decodes panicked", panics.len());
    assert_hook_saw_no_panic();
}
