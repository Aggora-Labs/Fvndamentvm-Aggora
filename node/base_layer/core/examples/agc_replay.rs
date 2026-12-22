// Copyright 2026. The AggoraCoin Project
//
// Story 2.8a: the replay driver behind `node/scripts/replay.sh`. It MEASURES NOTHING (no timing, no throughput).
//
// It reads a `plan.bin` (written by `testnet/sim --plan`; format in that file's `write_plan`), refuses a truncated or
// corrupt one with a NAMED reason before replaying a single credit, then replays the plan through the node's own Story 2.7
// engine (`CityCounters`: begin_block, credit, commit_block) one block per epoch, and checks the node against the model
// (`phase1_math::add_demurrage`, which WINS: NFR4) after EVERY block. The first block where they differ is named.
//
// Scope, stated plainly: this exercises the node's city-counter state machine (`demurrage_in`), not payment proofs.
// A plan carries each spend's `(city, owed)` credit, which is exactly what an accepted payment adds (`design.md` §5.2);
// proof verification is the validator's concern and the throughput gate's (Story 2.8), not this harness's.
//
// Exit codes: 0 agreed | 1 node/model (or node/sim) disagreement | 2 plan refused | 3 harness error (the simulator's dump
// or the state file, never the plan or the node) | 64 usage.
use std::{collections::BTreeSet, process::exit};

use phase1_math::add_demurrage;
use sha2::{Digest, Sha256};
use tari_core::chain_storage::{
    city_counters::{CityCounters, ROSTER_LEN},
    kv::MemKvStore,
};

const MAGIC: &[u8; 8] = b"AGCPLAN1";
const HEADER: usize = 8 + 8 + 4 + 4 + 8 + 4;
/// The first line of `testnet/sim --dump`.
const SIM_DUMP_HEADER: &str = "city,name,zone,country,population,users,city_in_units"; // D-807: `country` (ISO2) replaced `continent`

fn mix64(x: u64) -> u64 {
    let mut z = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn checksum(bytes: &[u8]) -> u64 {
    let mut h = bytes.len() as u64;
    for c in bytes.chunks(8) {
        let mut w = [0u8; 8];
        w[..c.len()].copy_from_slice(c);
        h = mix64(h ^ u64::from_le_bytes(w));
    }
    h
}

struct Plan {
    wallets: u64,
    epochs: u32,
    blocks: Vec<Vec<(u32, u64)>>,
}

fn u32le(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}
fn u64le(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

/// Every refusal is a named reason; nothing is returned (so nothing can be partially replayed) unless the whole file is sound.
fn parse(b: &[u8]) -> Result<Plan, String> {
    if b.len() < 8 || &b[..8] != MAGIC {
        return Err("bad magic: not an AGC replay plan (expected AGCPLAN1)".into());
    }
    if b.len() < HEADER + 8 {
        return Err(format!("truncated: {} bytes is shorter than the {}-byte header and checksum", b.len(), HEADER + 8));
    }
    // The checksum first, so a damaged file is named as damaged, never as whatever structural check its flipped byte
    // happens to trip next.
    let want = u64le(b, b.len() - 8);
    let got = checksum(&b[..b.len() - 8]);
    if want != got {
        // A cut-off file loses its checksum with its tail, so it fails here too; say which it looks like, from the
        // lengths its own blocks declare (a diagnosis only: either way nothing is replayed).
        let why = match declared_len(b) {
            Some(need) if need > b.len() => {
                format!("truncated: the blocks it declares need {need} bytes, the file has {}; ", b.len())
            },
            _ => String::new(),
        };
        return Err(format!("{why}corrupt: checksum mismatch (file says 0x{want:016x}, contents hash to 0x{got:016x})"));
    }
    let (wallets, epochs, cities, nblocks) = (u64le(b, 8), u32le(b, 16), u32le(b, 20), u32le(b, 32));
    if cities as usize != ROSTER_LEN {
        return Err(format!(
            "wrong roster: the plan was made over {cities} cities, the node's frozen roster has {ROSTER_LEN} (re-make it with --roster Resources/city-zone-roster.csv)"
        ));
    }
    if nblocks != epochs {
        return Err(format!("corrupt header: {nblocks} blocks for {epochs} epochs"));
    }
    let body = &b[..b.len() - 8];
    let mut at = HEADER;
    let mut blocks = Vec::new();
    for i in 0..nblocks {
        if at + 4 > body.len() {
            return Err(format!("truncated: the file ends before block {} of {nblocks}", i + 1));
        }
        let n = u32le(body, at) as usize;
        at += 4;
        let need = n.checked_mul(12).ok_or("corrupt: block length overflows")?;
        if at.checked_add(need).map_or(true, |end| end > body.len()) {
            return Err(format!("truncated: block {} claims {n} credits but the file ends first", i + 1));
        }
        let mut blk = Vec::with_capacity(n);
        for j in 0..n {
            let (c, o) = (u32le(body, at + j * 12), u64le(body, at + j * 12 + 4));
            if c as usize >= ROSTER_LEN {
                return Err(format!("corrupt: block {} credit {j} names city {c}, off the {ROSTER_LEN}-city roster", i + 1));
            }
            blk.push((c, o));
        }
        at += need;
        blocks.push(blk);
    }
    if blocks.is_empty() {
        return Err("empty: the plan holds zero blocks, nothing to replay".into());
    }
    if at != body.len() {
        return Err(format!("corrupt: {} unexplained bytes after the last block", body.len() - at));
    }
    Ok(Plan { wallets, epochs, blocks })
}

/// The file length the header and block counts declare (header, every block, checksum), or `None` if a count overflows.
fn declared_len(b: &[u8]) -> Option<usize> {
    let mut at = HEADER;
    for _ in 0..u32le(b, 32) {
        if at + 4 > b.len() {
            return Some(at + 4 + 8);
        }
        at = at.checked_add(4)?.checked_add((u32le(b, at) as usize).checked_mul(12)?)?;
    }
    at.checked_add(8)
}

fn refuse(msg: String) -> ! {
    eprintln!("REFUSED: {msg}");
    exit(2)
}

/// The harness's own inputs or outputs failed (the simulator's dump, the state file): says nothing about the plan or the node.
fn harness_error(msg: String) -> ! {
    eprintln!("HARNESS ERROR: {msg}");
    exit(3)
}

/// A node-side failure is a divergence from the model, named by height; never a panic.
fn fail_at(height: u64, what: String) -> ! {
    eprintln!("DIVERGENCE at height {height}: {what}");
    eprintln!("the model (reference/phase1-math) is treated as correct: this is a node defect until proven otherwise");
    exit(1)
}

fn usage() -> ! {
    eprintln!(
        "usage: agc_replay <plan.bin> [--header] [--state-out FILE] [--expect-csv SIM_DUMP.csv] [--inject-node-skew HEIGHT]\n  \
         --header            validate the plan and print `wallets=N epochs=E`, then stop\n  \
         --state-out FILE    write the final state: {ROSTER_LEN} x u128 big-endian, city order\n  \
         --expect-csv FILE   also compare the final state with the simulator's --dump (the simulator wins)\n  \
         --inject-node-skew  HARNESS SELF-TEST ONLY: add 1 unit to city 0 in the NODE (not the model) at HEIGHT,\n                      \
         to prove the divergence detector fires"
    );
    exit(64)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 || args[1].starts_with('-') {
        usage();
    }
    let (mut header, mut state_out, mut expect_csv, mut skew): (bool, Option<String>, Option<String>, Option<u64>) =
        (false, None, None, None);
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--header" => header = true,
            "--state-out" | "--expect-csv" | "--inject-node-skew" => {
                let Some(v) = args.get(i + 1) else { usage() };
                match args[i].as_str() {
                    "--state-out" => state_out = Some(v.clone()),
                    "--expect-csv" => expect_csv = Some(v.clone()),
                    _ => skew = Some(v.parse().unwrap_or_else(|_| usage())),
                }
                i += 1;
            },
            _ => usage(),
        }
        i += 1;
    }
    let bytes = std::fs::read(&args[1]).unwrap_or_else(|e| refuse(format!("cannot read {}: {e}", args[1])));
    let plan = parse(&bytes).unwrap_or_else(|e| refuse(e));
    if header {
        println!("wallets={} epochs={}", plan.wallets, plan.epochs);
        return;
    }
    if let Some(h) = skew {
        if h == 0 || h > plan.blocks.len() as u64 {
            eprintln!("usage error: --inject-node-skew {h} is outside 1..={} (the self-test would pass vacuously)", plan.blocks.len());
            exit(64)
        }
    }

    let mut node = CityCounters::from_stores(
        Box::new(MemKvStore::new()),
        Box::new(MemKvStore::new()),
        Box::new(MemKvStore::new()),
    )
    .unwrap_or_else(|e| fail_at(0, format!("opening the node's city state: {e}")));
    node.write_genesis_roster().unwrap_or_else(|e| fail_at(0, format!("genesis roster: {e}")));
    node.begin_block(0).unwrap_or_else(|e| fail_at(0, format!("genesis block: {e}")));
    node.commit_block().unwrap_or_else(|e| fail_at(0, format!("genesis commit: {e}")));

    let mut model = vec![0u128; ROSTER_LEN];
    let mut credits = 0u64;
    for (i, blk) in plan.blocks.iter().enumerate() {
        let height = i as u64 + 1;
        node.begin_block(height).unwrap_or_else(|e| fail_at(height, format!("the node refused to open the block: {e}")));
        for &(c, o) in blk {
            node.credit(c, o as u128)
                .unwrap_or_else(|e| fail_at(height, format!("the node refused credit (city {c}, owed {o}): {e}")));
            model[c as usize] = add_demurrage(model[c as usize], o as u128)
                .unwrap_or_else(|| fail_at(height, format!("the model's counter for city {c} would pass 2^128")));
            credits += 1;
        }
        if skew == Some(height) {
            node.credit(0, 1).unwrap_or_else(|e| fail_at(height, format!("skew credit refused: {e}")));
        }
        node.commit_block().unwrap_or_else(|e| fail_at(height, format!("the node refused to commit the block: {e}")));
        // EVERY city, not only the ones this block credited: a node that disturbs an untouched counter must be caught
        // at the height it did it, not only in the final state.
        for c in 0..ROSTER_LEN as u32 {
            let got = node.demurrage_in(c).unwrap_or_else(|e| fail_at(height, format!("cannot read city {c}: {e}")));
            if got != model[c as usize] {
                eprintln!(
                    "DIVERGENCE at height {height}: city {c}: node={got} model={} (difference {})",
                    model[c as usize],
                    got.abs_diff(model[c as usize])
                );
                eprintln!("the model (reference/phase1-math) is treated as correct: this is a node defect until proven otherwise");
                exit(1)
            }
        }
    }

    let mut state = Vec::with_capacity(ROSTER_LEN * 16);
    for c in 0..ROSTER_LEN as u32 {
        let v = node.demurrage_in(c).unwrap_or_else(|e| fail_at(plan.blocks.len() as u64, format!("cannot read city {c}: {e}")));
        if v != model[c as usize] {
            eprintln!("DIVERGENCE at the final state: city {c}: node={v} model={}", model[c as usize]);
            exit(1)
        }
        state.extend_from_slice(&v.to_be_bytes());
    }
    let digest: String = Sha256::digest(&state).iter().map(|b| format!("{b:02x}")).collect();

    if let Some(p) = expect_csv {
        let text = std::fs::read_to_string(&p).unwrap_or_else(|e| harness_error(format!("cannot read {p}: {e}")));
        if text.lines().next() != Some(SIM_DUMP_HEADER) {
            harness_error(format!("{p} does not start with the simulator's dump header `{SIM_DUMP_HEADER}`"));
        }
        let mut seen = BTreeSet::new();
        for (n, line) in text.lines().enumerate().skip(1) {
            let row = line.split_once(',').zip(line.rsplit_once(','));
            let parsed = row.and_then(|((city, _), (_, units))| Some((city.parse::<usize>().ok()?, units.parse::<u128>().ok()?)));
            let Some((city, units)) = parsed else { harness_error(format!("{p} line {}: malformed simulator row", n + 1)) };
            if city >= ROSTER_LEN {
                harness_error(format!("{p} line {}: city {city} is off the {ROSTER_LEN}-city roster", n + 1));
            }
            if !seen.insert(city) {
                harness_error(format!("{p} line {}: city {city} appears twice", n + 1));
            }
            let got = u128::from_be_bytes(state[city * 16..city * 16 + 16].try_into().unwrap());
            if got != units {
                eprintln!(
                    "DIVERGENCE from the simulator: city {city}: node={got} simulator={units} (difference {}); first differing city",
                    got.abs_diff(units)
                );
                eprintln!("the model (reference/phase1-math, via the simulator) is treated as correct: this is a node defect until proven otherwise");
                exit(1)
            }
        }
        if seen.len() != ROSTER_LEN {
            harness_error(format!("the simulator dump {p} has {} city rows, expected {ROSTER_LEN}", seen.len()));
        }
        println!("simulator: all {ROSTER_LEN} city counters identical to the unit");
    }
    // Written only once every comparison has passed: a divergent run leaves no state file that looks valid.
    if let Some(p) = state_out {
        std::fs::write(&p, &state).unwrap_or_else(|e| harness_error(format!("cannot write {p}: {e}")));
    }
    println!("replayed {} blocks, {credits} credits; node == model at every height", plan.blocks.len());
    println!("state_sha256={digest}");
}

/// Every structural refusal behind a VALID checksum. `test_replay.sh` reaches only the ones a damaged file trips (a
/// damaged file fails the checksum first), so these are built here, re-signed, and run with
/// `cargo test --release -p tari_core --example agc_replay`.
#[cfg(test)]
mod tests {
    use super::*;

    /// A plan in the simulator's format, checksum included.
    fn plan(epochs: u32, cities: u32, nblocks: u32, blocks: &[Vec<(u32, u64)>], trailing: &[u8]) -> Vec<u8> {
        let mut b = MAGIC.to_vec();
        b.extend_from_slice(&2000u64.to_le_bytes());
        b.extend_from_slice(&epochs.to_le_bytes());
        b.extend_from_slice(&cities.to_le_bytes());
        b.extend_from_slice(&7u64.to_le_bytes());
        b.extend_from_slice(&nblocks.to_le_bytes());
        for blk in blocks {
            b.extend_from_slice(&(blk.len() as u32).to_le_bytes());
            for &(c, o) in blk {
                b.extend_from_slice(&c.to_le_bytes());
                b.extend_from_slice(&o.to_le_bytes());
            }
        }
        b.extend_from_slice(trailing);
        let ck = checksum(&b);
        b.extend_from_slice(&ck.to_le_bytes());
        b
    }
    const R: u32 = ROSTER_LEN as u32;

    fn refused(b: &[u8], reason: &str) {
        match parse(b) {
            Err(e) => assert!(e.starts_with(reason), "expected `{reason}...`, got `{e}`"),
            Ok(_) => panic!("expected a refusal starting `{reason}`, the plan parsed"),
        }
    }

    #[test]
    fn a_well_formed_plan_parses() {
        let p = parse(&plan(2, R, 2, &[vec![(0, 5), (R - 1, 6)], vec![]], &[])).unwrap();
        assert_eq!((p.wallets, p.epochs, p.blocks.len(), p.blocks[0].len()), (2000, 2, 2, 2));
    }

    #[test]
    fn every_structural_refusal_is_named() {
        refused(&plan(1, R - 1, 1, &[vec![]], &[]), "wrong roster");
        refused(&plan(2, R, 1, &[vec![]], &[]), "corrupt header");
        refused(&plan(1, R, 1, &[vec![(R, 1)]], &[]), "corrupt: block 1 credit 0 names city");
        refused(&plan(1, R, 1, &[vec![]], &[0u8; 3]), "corrupt: 3 unexplained bytes");
        refused(&plan(0, R, 0, &[], &[]), "empty");
        refused(&plan(2, R, 2, &[vec![(0, 1)]], &[]), "truncated: the file ends before block 2");
        // A count of more credits than the file holds, under a valid checksum.
        let mut b = plan(1, R, 1, &[vec![(0, 1)]], &[]);
        b.truncate(b.len() - 8);
        b[HEADER..HEADER + 4].copy_from_slice(&2u32.to_le_bytes());
        let ck = checksum(&b);
        b.extend_from_slice(&ck.to_le_bytes());
        refused(&b, "truncated: block 1 claims 2 credits");
    }

    #[test]
    fn a_cut_off_plan_is_named_truncated_and_a_flipped_byte_corrupt() {
        let whole = plan(2, R, 2, &[vec![(0, 5), (1, 6)], vec![(2, 7)]], &[]);
        refused(&whole[..whole.len() - 13], "truncated: the blocks it declares need");
        let mut flipped = whole.clone();
        flipped[HEADER + 6] ^= 0xFF;
        refused(&flipped, "corrupt: checksum mismatch");
    }
}
