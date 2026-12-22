// Copyright 2026. The AggoraCoin Project
//
// Story 8.7b: INDEPENDENT `AgcChainState` engines (default THREE, `AGC_ENGINES=<n>`; ten is not a requirement of the claim) driven from
// ONE plan must hold BYTE-IDENTICAL state after EVERY block.
//
// WHAT THIS PROVES: that N engines, each on its own in-memory store, given the same blocks in the same order, hold the same bytes
// (`AgcChainState::snapshot()`, every committed row of every table) after every block, across a year boundary
// (`docs/mechanisms.md` section 6.2), the epoch spills (6.4), a LAP wrap of the Foundation's permutation walk (6.4.1, D-74) and a
// reorg across an epoch boundary (6.5.2). The first block, engine and row that differ are NAMED. The Foundation's balance and every
// city counter are also checked against `phase1_math::foundation`, the MODEL, which WINS (NFR4).
//
// WHAT THIS DOES NOT PROVE, and must never be written up as proving (D-90 section 2): Mechanism 4 on the private network. It did
// not run there. These three rows are Story 8.7's, behind Story 2.6e, because a harness cannot have them:
//   1. a partition and heal (no p2p, so no partition);
//   2. a restart mid-epoch (dropping an engine and re-opening the same store tests the STORE, not the PROCESS);
//   3. a forced reorg (here the HARNESS chooses the reorg; on a network the reorg chooses you).
// It asserts AGREEMENT ONLY and never a demurrage RATE: a ten-block epoch runs demurrage ~2,160x faster in wall clock (D-89 section 3).
// Every constant it needs is quoted from `docs/mechanisms.md` section 2 (300 cities per spill, 28,414 cities, 3,000,000 AGC a year, 12
// epochs a year); none is defined here. It writes nothing into `docs/operations/private-testnet.md`.
//
// WHERE IT LIVES: an in-crate test module, so `cfg(test)` satisfies `snapshot()` and NO feature flag is needed; D-55's
// `compile_error!` in `atomic.rs` is never touched. It sits under `agc_state/`, which `agc_state_is_reachable_from_no_live_path`
// already allows by directory, so it is allowlisted by location and opens no live path.
//
// MEMORY: every `MemKvStore` holds every row (28,414 city counters plus notes and nullifiers), ~940 MB an engine in the first attempt
// (engine and live snapshot together; it died at 9.4 GB with ten of each held at once). Engines here live on the test thread,
// `assert_agree` holds TWO snapshots at a time (never N), and one extra engine is the reorg's never-rewound reference.
// MEASURED PEAK (release, default 3 engines + the reference, 1,137-block plan on the 34,100-city roster): 3.1 GB resident, 19-28 minutes (28 on a loaded
// machine, 2026-10-10; the 28,414-city plan is 947 blocks; 957 at 28,536). Do NOT run it beside a loop run; raise AGC_ENGINES only knowing it grows with N.
//
// The plan is Story 2.8a's `AGCPLAN1` format (`examples/agc_replay.rs`), refused with a NAMED reason before one block is applied if
// truncated or corrupt (a cargo test cannot return 2.8a's exit code 2: a refusal is a `REFUSED: <reason>` panic before any engine
// exists). `AGC_PLAN=<file>` replaces the built-in plan. The BYTES are 2.8a's, the MEANING is not: 2.8a replays one plan block per
// epoch, here plan block `i` is the chain block at height `i + 1` (ten-block epochs), so a plan written for `agc_replay` is not a
// plan for this harness. The scenario needs the lap-wrap boundary and stops short of the next one, so an `AGC_PLAN` must hold
// 940..=949 blocks on D-808's 28,414-city roster (lap epoch 94; it was 950..=959 at 28,536 and 1,130..=1,139 at 34,100) or it is refused by name. A relative path resolves against `cargo test`'s working directory, the crate
// (`node/base_layer/core`), not `node/`.
//   cd node && cargo test --release -p tari_core --lib story_8_7b -- --test-threads=1
use std::collections::BTreeSet;

use phase1_math::{
    add_demurrage,
    foundation::{cumulative_issuance, FoundationState},
    permutation::{cities_for_epoch, permutation_from_le_bytes, positions_for_epoch},
    COIN,
};
use sha2::{Digest, Sha256};

use super::*;
use crate::chain_storage::{atomic::Row, city_counters::ROSTER_LEN, foundation::PERMUTATION_SHA256};

/// `docs/mechanisms.md` section 2 `FOUNDATION_SPILL_CITIES`, quoted, never defined here.
const SPILL: usize = 300;
/// `docs/mechanisms.md` section 2 `CITY_COUNT`.
const CITIES: u64 = 28_414;
/// `docs/mechanisms.md` section 2 `EPOCHS_PER_YEAR`.
const YEAR: u64 = 12;
/// `docs/mechanisms.md` section 2 `FOUNDATION_ANNUAL_MINT`, in whole AGC.
const ANNUAL_MINT_AGC: u128 = 3_000_000;
/// The epoch whose walk straddles position 28,413: 94 * 300 = 28,200 .. 28,499 (mod 28,414).
const LAP_EPOCH: u64 = CITIES / SPILL as u64;
const PERM_BYTES: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../reference/phase1-math/city_permutation.bin"));

// ---- the plan: Story 2.8a's AGCPLAN1 format, reused ----------------------------------------------------------------------

const MAGIC: &[u8; 8] = b"AGCPLAN1";
const HEADER: usize = 8 + 8 + 4 + 4 + 8 + 4;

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

fn u32le(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}
fn u64le(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

struct Plan {
    /// `blocks[i]` is the credits of the block at height `i + 1`.
    blocks: Vec<Vec<(u32, u64)>>,
}

/// `AGCPLAN1`'s header: magic, wallets (2,000, unused here), epochs, cities, seed (7, unused here), blocks. `parse` requires
/// `blocks == epochs` (2.8a's one-block-per-epoch rule), so the block count is written to both.
fn write_plan(blocks: &[Vec<(u32, u64)>]) -> Vec<u8> {
    let mut b = MAGIC.to_vec();
    b.extend_from_slice(&2000u64.to_le_bytes());
    b.extend_from_slice(&(blocks.len() as u32).to_le_bytes());
    b.extend_from_slice(&(ROSTER_LEN as u32).to_le_bytes());
    b.extend_from_slice(&7u64.to_le_bytes());
    b.extend_from_slice(&(blocks.len() as u32).to_le_bytes());
    for blk in blocks {
        b.extend_from_slice(&(blk.len() as u32).to_le_bytes());
        for &(c, o) in blk {
            b.extend_from_slice(&c.to_le_bytes());
            b.extend_from_slice(&o.to_le_bytes());
        }
    }
    let ck = checksum(&b);
    b.extend_from_slice(&ck.to_le_bytes());
    b
}

/// The length the header and block counts declare (header, every block, checksum), or `None` if a count overflows.
fn declared_len(b: &[u8]) -> Option<usize> {
    if b.len() < HEADER {
        return None;
    }
    let mut at = HEADER;
    for _ in 0..u32le(b, 32) {
        if at + 4 > b.len() {
            return Some(at + 4 + 8);
        }
        at = at.checked_add(4)?.checked_add((u32le(b, at) as usize).checked_mul(12)?)?;
    }
    at.checked_add(8)
}

/// Every refusal is a named reason; nothing is returned (so nothing can be partially applied) unless the whole file is sound.
fn parse(b: &[u8]) -> Result<Plan, String> {
    if b.len() < 8 || &b[..8] != MAGIC {
        return Err("bad magic: not an AGC replay plan (expected AGCPLAN1)".into());
    }
    if b.len() < HEADER + 8 {
        return Err(format!("truncated: {} bytes is shorter than the {}-byte header and checksum", b.len(), HEADER + 8));
    }
    let want = u64le(b, b.len() - 8);
    let got = checksum(&b[..b.len() - 8]);
    if want != got {
        let why = match declared_len(b) {
            Some(need) if need > b.len() => {
                format!("truncated: the blocks it declares need {need} bytes, the file has {}; ", b.len())
            },
            _ => String::new(),
        };
        return Err(format!("{why}corrupt: checksum mismatch (file says 0x{want:016x}, contents hash to 0x{got:016x})"));
    }
    let (epochs, cities, nblocks) = (u32le(b, 16), u32le(b, 20), u32le(b, 32));
    if cities as usize != ROSTER_LEN {
        return Err(format!("wrong roster: the plan was made over {cities} cities, the node's frozen roster has {ROSTER_LEN}"));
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
        return Err("empty: the plan holds zero blocks, nothing to apply".into());
    }
    if at != body.len() {
        return Err(format!("corrupt: {} unexplained bytes after the last block", body.len() - at));
    }
    Ok(Plan { blocks })
}

/// The built-in plan: blocks 1..=`blocks`, a couple of credits in every seventh block that is not an epoch boundary (so a
/// boundary block's counter movement is the Foundation's alone and can be read off as such).
fn builtin_plan(blocks: u64) -> Vec<u8> {
    let plan: Vec<Vec<(u32, u64)>> = (1..=blocks)
        .map(|h| {
            if h % 7 == 0 && h % EPOCH_LEN != 0 {
                (0..2u64)
                    .map(|j| ((mix64(h * 31 + j) % CITIES) as u32, 1 + mix64(h * 17 + j) % (500 * COIN as u64)))
                    .collect()
            } else {
                Vec::new()
            }
        })
        .collect();
    write_plan(&plan)
}

fn load_plan() -> Plan {
    let bytes = match std::env::var("AGC_PLAN") {
        Ok(p) => std::fs::read(&p).unwrap_or_else(|e| panic!("REFUSED: cannot read {p}: {e}")),
        // Past the lap-wrap epoch's boundary (height LAP_EPOCH * EPOCH_LEN), ending 3 blocks short of the next boundary, so the
        // reorg's old branch crosses that next boundary.
        Err(_) => builtin_plan((LAP_EPOCH + 1) * EPOCH_LEN - 3),
    };
    parse(&bytes).unwrap_or_else(|e| panic!("REFUSED: {e}"))
}

// ---- the comparison: bytes, and a failure that says where --------------------------------------------------------------------

fn hex16(b: &[u8]) -> String {
    let n = b.len().min(16);
    format!("{}{} ({} B)", hex::encode(&b[..n]), if b.len() > n { ".." } else { "" }, b.len())
}

/// `None` when the two snapshots are byte-identical; otherwise the first differing row (snapshots are sorted).
fn first_difference(a: &[Row], b: &[Row]) -> Option<String> {
    for (i, (l, r)) in a.iter().zip(b.iter()).enumerate() {
        if l != r {
            return Some(format!(
                "row {i}: table {} key {} | left value {} | right table {} key {} value {}",
                l.0.name(),
                hex::encode(&l.1),
                hex16(&l.2),
                r.0.name(),
                hex::encode(&r.1),
                hex16(&r.2)
            ));
        }
    }
    if a.len() != b.len() {
        let (longer, side) = if a.len() > b.len() { (a, "left") } else { (b, "right") };
        let extra = &longer[a.len().min(b.len())];
        return Some(format!(
            "row count: left {} vs right {}; first extra row is on the {side}: table {} key {}",
            a.len(),
            b.len(),
            extra.0.name(),
            hex::encode(&extra.1)
        ));
    }
    None
}

type Engine = AgcChainState<ModelCheck>;

fn engine() -> Engine {
    mem_state(ModelCheck::default())
}

/// The payments a plan block's credits become, proved against the builder's current root.
fn payments_for(s: &Engine, credits: &[(u32, u64)], nonce_base: u64) -> Vec<PaymentTransaction> {
    let tip = s.tip_height().unwrap().unwrap();
    let root = s.roots().unwrap().root_at(tip).unwrap().unwrap();
    credits.iter().enumerate().map(|(i, &(c, o))| owing(nonce_base + i as u64, root, c, o)).collect()
}

fn built(s: &mut Engine, payments: Vec<PaymentTransaction>, coinbase_seed: u64) -> AgcBlock {
    build(s, Build::new(payments, coinbase_seed))
}

/// Every engine against engine 0, byte for byte, holding only TWO snapshots at a time. A difference is a DEFECT, never a retry:
/// it names the height, the engine index and the row.
fn assert_agree(engines: &[Engine], height: u64, what: &str) {
    assert!(engines.len() >= 2, "assert_agree needs at least two engines to compare, got {}", engines.len());
    let first = engines[0].snapshot().expect("snapshot");
    for (k, e) in engines.iter().enumerate().skip(1) {
        let other = e.snapshot().expect("snapshot");
        if let Some(row) = first_difference(&first, &other) {
            panic!("DISAGREEMENT at height {height} ({what}): engine {k} differs from engine 0 at {row}");
        }
    }
}

fn engines_n() -> usize {
    match std::env::var("AGC_ENGINES") {
        Err(_) => 3,
        Ok(v) => match v.parse::<usize>() {
            Ok(n) if n >= 2 => n,
            _ => panic!("REFUSED: AGC_ENGINES={v:?} is not an integer of at least 2"),
        },
    }
}

/// Applies `block` on `engines`, asserting each returns the same hash, root and batch size.
fn apply_to_all(engines: &mut [Engine], block: &AgcBlock, height: u64) -> AppliedBlock {
    let mut first: Option<AppliedBlock> = None;
    for (k, e) in engines.iter_mut().enumerate() {
        let a = e.apply_block(block).unwrap_or_else(|err| panic!("engine {k} refused the block at height {height}: {err:?}"));
        match &first {
            None => first = Some(a),
            Some(f) => assert!(
                a.hash == f.hash && a.note_root == f.note_root && a.writes == f.writes && a.coinbase_amount == f.coinbase_amount,
                "DISAGREEMENT at height {height}: engine {k}'s applied block (hash/root/writes/coinbase) differs from engine 0's"
            ),
        }
    }
    first.expect("at least one engine")
}

fn assert_model(e: &Engine, m: &Model, height: u64, what: &str) {
    let (v, got) = (view(e), counters_of(e));
    assert_eq!(v.balance, Some(m.foundation.balance), "height {height} ({what}): Foundation balance, node vs MODEL (the model wins)");
    if let Some(c) = (0..got.len()).find(|&c| got[c] != m.counters[c]) {
        panic!("height {height} ({what}): city {c} counter node={} model={} (the model wins)", got[c], m.counters[c]);
    }
}

/// The cities whose counter rose between two readings, with the amount.
fn diff_set(now: &[u128], before: &[u128]) -> Vec<(u32, u128)> {
    (0..now.len()).filter(|&c| now[c] != before[c]).map(|c| (c as u32, now[c] - before[c])).collect()
}

// ---- the model, the referee (NFR4: it wins) --------------------------------------------------------------------------------

#[derive(Clone)]
struct Model {
    foundation: FoundationState,
    counters: Vec<u128>,
}

impl Model {
    fn new() -> Self {
        Model { foundation: FoundationState::new(), counters: vec![0u128; CITIES as usize] }
    }

    /// The effect of the block at `height`: the boundary (mint, decay, spill) if it is one, then the block's credits. Returns
    /// the `(city, each)` spill when it was a boundary.
    fn apply(&mut self, perm: &[u16], height: u64, credits: &[(u32, u64)]) -> Option<Vec<(u32, u128)>> {
        let mut spill = None;
        if height % EPOCH_LEN == 0 {
            let (_owed, credits) = self.foundation.settle_epoch(perm, height / EPOCH_LEN);
            let credits: Vec<(u32, u128)> = credits.iter().map(|&(c, a)| (u32::from(c), a)).collect();
            for &(c, a) in &credits {
                self.counters[c as usize] = add_demurrage(self.counters[c as usize], a).expect("no overflow");
            }
            spill = Some(credits);
        }
        for &(c, o) in credits {
            self.counters[c as usize] = add_demurrage(self.counters[c as usize], u128::from(o)).expect("no overflow");
        }
        spill
    }
}

fn counters_of(e: &Engine) -> Vec<u128> {
    (0..CITIES as u32).map(|c| e.cities().unwrap().demurrage_in(c).unwrap()).collect()
}

/// What the harness reads off an engine besides its bytes: the Foundation, the issuance and the tip.
#[derive(Clone, Debug, PartialEq, Eq)]
struct View {
    balance: Option<u128>,
    issuance: Option<u128>,
    tip: Option<u64>,
}

fn view(e: &Engine) -> View {
    View {
        balance: e.foundation().unwrap().balance(),
        issuance: e.foundation_cumulative_issuance().unwrap(),
        tip: e.tip_height().unwrap(),
    }
}

// ---- the scenario -----------------------------------------------------------------------------------------------------------

// ⛔ `#[ignore]` ON PURPOSE (DW-206, fixed 2026-10-10 before the next run): CI's lib step is
// `cargo test --locked --release --workspace --lib -- --test-threads=1` (`.github/workflows/ci.yml:129`) with NO NAME FILTER,
// so without this attribute every push would run a 19-28 minute, 3.1 GB scenario. ⭐ The four fast tests below stay in the
// default suite and are the ones that guard the detector and the refusals; this one is the SCENARIO and it is run on purpose:
//   cargo test --release -p tari_core --lib story_8_7b -- --include-ignored --test-threads=1
// ⛔ The spec's Verification block carries `--include-ignored` for exactly this reason, so the scenario is never SKIPPED
// SILENTLY -- the failure mode the first attempt at this fix was rejected for.
#[test]
#[ignore = "19-28 minutes and ~3.1 GB resident: the scenario, run deliberately with --include-ignored (DW-206)"]
fn story_8_7b_engines_hold_byte_identical_state_across_a_year_twelve_spills_a_lap_wrap_and_a_reorg() {
    let plan = load_plan();
    let planned = plan.blocks.len() as u64;
    // The quoted roster size must be the node's own, or every per-city index below reads the wrong thing.
    assert_eq!(CITIES, ROSTER_LEN as u64, "mechanisms.md section 2's CITY_COUNT disagrees with the node's frozen roster");
    // The other quotes against the model's own constants (NFR4: the model wins), so a stale quote fails as a stale quote and is
    // never misread as a node defect.
    assert_eq!(SPILL, phase1_math::permutation::FOUNDATION_SPILL_CITIES, "SPILL is not the model's FOUNDATION_SPILL_CITIES");
    assert_eq!(YEAR, phase1_math::foundation::EPOCHS_PER_YEAR, "YEAR is not the model's EPOCHS_PER_YEAR");
    assert_eq!(ANNUAL_MINT_AGC * COIN, phase1_math::foundation::FOUNDATION_MINT, "ANNUAL_MINT_AGC is not the model's FOUNDATION_MINT");
    assert!(
        planned >= LAP_EPOCH * EPOCH_LEN,
        "REFUSED: the plan holds {planned} blocks and cannot reach the lap-wrap epoch {LAP_EPOCH} (height {})",
        LAP_EPOCH * EPOCH_LEN
    );
    // The lap count below is exact only while the last boundary reached is the lap epoch's: one more spill credits a second lap's
    // cities and would read as a defect in the node. Such a plan is refused, not misreported.
    assert!(
        planned < (LAP_EPOCH + 1) * EPOCH_LEN,
        "REFUSED: the plan holds {planned} blocks and runs past the lap-wrap epoch {LAP_EPOCH} into the boundary at height {}",
        (LAP_EPOCH + 1) * EPOCH_LEN
    );

    // The model's permutation: the model's own embedded bytes, hash-pinned to the SAME digest the node pins. The harness never
    // calls the node's `frozen_permutation()`: a harness that re-derives what it checks checks nothing.
    let digest = hex::encode(Sha256::digest(PERM_BYTES));
    assert_eq!(digest, PERMUTATION_SHA256, "the model's permutation file is not the one the node pins");
    let perm = permutation_from_le_bytes(PERM_BYTES).expect("a permutation of the roster");

    // `n` engines are the claim. ONE MORE (index `n`) is the REFERENCE for the reorg: it applies every plan block with the rest, then
    // builds the new branch straight from the fork. It NEVER rewinds, so it shares no undo path with the `reorg` under test.
    let n = engines_n();
    let mut engines: Vec<Engine> = (0..=n).map(|_| engine()).collect();
    let mut model = Model::new();

    // Genesis is height 0, and the first epoch boundary (the first mint, BEFORE the first decay: mechanisms.md section 6.2).
    let g: Vec<_> = engines.iter_mut().map(|e| e.apply_genesis().expect("genesis")).collect();
    assert!(g.iter().all(|a| a.hash == g[0].hash && a.writes == g[0].writes), "genesis: the engines disagree on hash or batch size");
    model.apply(&perm, 0, &[]);
    assert_agree(&engines, 0, "genesis");
    assert_model(&engines[0], &model, 0, "genesis");
    assert_eq!(view(&engines[0]).issuance, Some(cumulative_issuance(0)), "genesis: the first year's mint, node vs MODEL");

    // How many times each city was credited by a Foundation spill, read off ENGINE 0's counters at each boundary (not derived).
    let mut times = vec![0u32; CITIES as usize];
    let mut last = counters_of(&engines[0]);
    let mut spills_checked = 0u64;
    let genesis_spill = diff_set(&last, &vec![0u128; CITIES as usize]);
    assert_eq!(genesis_spill.len(), SPILL, "genesis spill: not exactly {SPILL} cities");
    for c in &genesis_spill {
        times[c.0 as usize] += 1;
    }
    let mut nonce = 0u64;
    let started_at = std::time::Instant::now();
    let mut issuance_jumps = vec![0u64];
    let mut prev_issuance = view(&engines[0]).issuance;

    // ---- the plan, block by block ----
    for (i, credits) in plan.blocks.iter().enumerate() {
        let h = i as u64 + 1;
        let payments = payments_for(&engines[0], credits, nonce);
        nonce += credits.len() as u64;
        let block = built(&mut engines[0], payments, h);
        let applied = apply_to_all(&mut engines, &block, h);
        model.apply(&perm, h, credits);
        assert_agree(&engines, h, "plan block");
        if h % 50 == 0 {
            eprintln!("[8.7b] height {h}/{planned} agreed on {n} engines ({:?})", started_at.elapsed());
        }

        let views: Vec<View> = engines.iter().map(view).collect();
        assert!(views.iter().all(|v| *v == views[0]), "height {h}: the engines disagree on balance, issuance or tip: {views:?}");
        let after_issuance = views[0].issuance;
        if after_issuance != prev_issuance {
            // The year boundary: +3,000,000 AGC, on all of them, at this height, in this one batch (`applied` is the common batch).
            let delta = after_issuance.unwrap() - prev_issuance.unwrap();
            assert_eq!(delta, ANNUAL_MINT_AGC * COIN, "height {h}: the annual mint is not 3,000,000 AGC");
            assert_eq!(h % (YEAR * EPOCH_LEN), 0, "height {h}: a mint landed off a year boundary");
            assert!(applied.writes > SPILL, "height {h}: the year-boundary batch holds only {} writes", applied.writes);
            issuance_jumps.push(h);
        }
        prev_issuance = after_issuance;
        assert_eq!(after_issuance, Some(cumulative_issuance(h / EPOCH_LEN)), "height {h}: issuance, node vs MODEL");
        assert_eq!(views[0].balance, Some(model.foundation.balance), "height {h}: balance, node vs MODEL");
        for &(c, o) in credits {
            let g = engines[0].cities().unwrap().demurrage_in(c).unwrap();
            assert_eq!(g, model.counters[c as usize], "height {h}: city {c}, node vs MODEL");
            // The plan's own credits move the baseline, so a boundary's delta is the Foundation's spill and nothing else.
            last[c as usize] += u128::from(o);
        }

        if h % EPOCH_LEN == 0 {
            let epoch = h / EPOCH_LEN;
            let now = counters_of(&engines[0]);
            let credited = diff_set(&now, &last);
            // Exactly the model's 300 cities, DISTINCT, each credited the model's amount: never a short group.
            let want: BTreeSet<u32> = cities_for_epoch(&perm, epoch).iter().map(|&c| u32::from(c)).collect();
            assert_eq!(want.len(), SPILL, "the model's own group for epoch {epoch} is short");
            let got: BTreeSet<u32> = credited.iter().map(|c| c.0).collect();
            assert_eq!(credited.len(), SPILL, "epoch {epoch} (height {h}): {} cities credited, not exactly {SPILL}", credited.len());
            assert_eq!(got, want, "epoch {epoch} (height {h}): the credited cities are not the model's");
            let each = credited[0].1;
            assert!(each > 0 && credited.iter().all(|c| c.1 == each), "epoch {epoch}: the split is not equal");
            for c in &credited {
                times[c.0 as usize] += 1;
            }
            last = now;
            spills_checked += 1;
            if epoch == LAP_EPOCH {
                let pos = positions_for_epoch(epoch);
                assert!(pos.contains(&(CITIES as usize - 1)) && pos.contains(&0), "epoch {LAP_EPOCH} does not straddle position 28,413");
            }
        }
        // Every city against the model after EVERY block, so a node/model difference names its block, not the next boundary.
        assert_model(&engines[0], &model, h, "plan block");
    }
    // Every boundary after genesis up to the lap epoch, exactly: the plan is refused above unless it ends inside the lap epoch.
    assert_eq!(spills_checked, LAP_EPOCH, "not every epoch boundary's spill was checked");
    assert!(issuance_jumps.contains(&(YEAR * EPOCH_LEN)), "no year-boundary mint was seen at height {}", YEAR * EPOCH_LEN);

    // ---- the lap: epochs 0..=LAP_EPOCH cover positions 0..28,414 once and then 0..86 again ----
    // Every city credited exactly once across the lap (the first 28,414 positions), the positions the last group wrapped onto a
    // second time: a short group, or a skipped position, would leave a city at 0 or a different city at 2.
    let twice: BTreeSet<u32> = perm[..(LAP_EPOCH as usize + 1) * SPILL - CITIES as usize].iter().map(|&c| u32::from(c)).collect();
    for (c, &t) in times.iter().enumerate() {
        let want = if twice.contains(&(c as u32)) { 2 } else { 1 };
        assert_eq!(t, want, "after the lap wrap: city {c} was credited {t} times, expected {want}");
    }

    // ---- a reorg across a boundary ----
    let fork = planned;
    let boundary = (fork / EPOCH_LEN + 1) * EPOCH_LEN;
    let old_len = boundary + 2 - fork;
    assert!(old_len >= 2, "the old branch has {old_len} blocks; the reorg needs at least 2");
    assert!(fork < boundary && boundary <= fork + old_len, "the old branch (fork {fork}, {old_len} blocks) does not cross boundary {boundary}");
    let new_len = old_len + 1;
    let old_payment_height = fork + 2;
    let old_credit = |h: u64| -> Vec<(u32, u64)> {
        if h == old_payment_height {
            vec![(7u32, 123 * COIN as u64)]
        } else {
            Vec::new()
        }
    };

    // The reference leaves the compared set at the fork and builds the NEW branch forward from there: no rewind, ever.
    let mut builder = engines.pop().expect("the reference engine");
    let mut new_branch = Vec::new();
    for j in 1..=new_len {
        let b = built(&mut builder, Vec::new(), 6_000_000 + j);
        builder.apply_block(&b).expect("new branch builds");
        new_branch.push(b);
    }

    // The OLD branch, built on engine 0 (`build` only previews) and applied to every compared engine, block by block, crossing
    // the boundary.
    let mut model_old = model.clone();
    let mut old_branch = Vec::new();
    for j in 1..=old_len {
        let h = fork + j;
        let payments = payments_for(&engines[0], &old_credit(h), 9_000_000 + j);
        let b = built(&mut engines[0], payments, 5_000_000 + j);
        apply_to_all(&mut engines, &b, h);
        model_old.apply(&perm, h, &old_credit(h));
        assert_agree(&engines, h, "old branch");
        assert_model(&engines[0], &model_old, h, "old branch");
        old_branch.push(b);
    }

    // The NEW branch, strictly heavier, forks BELOW the boundary: the spill is undone and applied again.
    for (k, e) in engines.iter_mut().enumerate() {
        let choice = e.choose_fork(fork, &new_branch).unwrap_or_else(|err| panic!("engine {k}: choose_fork: {err:?}"));
        e.reorg(&new_branch, choice).unwrap_or_else(|err| panic!("engine {k}: reorg: {err:?}"));
    }
    let tip = fork + new_len;
    assert_agree(&engines, tip, "after the reorg");
    for v in engines.iter().map(view) {
        assert_eq!(v.tip, Some(tip), "an engine is not at the new tip");
    }
    let mut model_new = model.clone();
    for j in 1..=new_len {
        model_new.apply(&perm, fork + j, &[]);
    }
    // The boundary was credited exactly ONCE (no double credit), the abandoned branch's payment is gone, on every engine's bytes
    // (they agree with engine 0) and against the model on engine 0.
    assert_model(&engines[0], &model_new, tip, "after the reorg");
    // The reorged engines against the reference, which built the new branch directly from the fork and never rewound: the only
    // check that covers the note, nullifier and note-root rows once the abandoned branch's payment is removed, and the only one
    // independent of the rewind `reorg` performs.
    let reference = builder.snapshot().expect("snapshot");
    let reorged = engines[0].snapshot().expect("snapshot");
    if let Some(row) = first_difference(&reorged, &reference) {
        panic!("DISAGREEMENT at height {tip} (reorged engine 0 vs the engine that built the new branch directly): {row}");
    }
    assert_ne!(model_old.counters, model_new.counters, "the reorg changed nothing: the scenario is vacuous");
    eprintln!("[8.7b] {n} engines agreed at every height 0..={tip} ({:?})", started_at.elapsed());
}

// ---- the refusals and the detector's own test ------------------------------------------------------------------------------

#[test]
fn story_8_7b_a_corrupt_or_truncated_plan_is_refused_with_a_named_reason_before_any_engine_exists() {
    let whole = builtin_plan(30);
    assert!(parse(&whole).is_ok());
    let cut = parse(&whole[..whole.len() - 13]).err().expect("a truncated plan must be refused");
    assert!(cut.starts_with("truncated: the blocks it declares need"), "{cut}");
    let mut flipped = whole.clone();
    let at = flipped.len() - 1;
    flipped[at] ^= 0xFF;
    let bad = parse(&flipped).err().expect("a bad checksum must be refused");
    assert!(bad.starts_with("corrupt: checksum mismatch"), "{bad}");
    assert!(parse(b"nonsense").err().unwrap().starts_with("bad magic"));
    assert!(parse(&write_plan(&[])).err().unwrap().starts_with("empty"));
}

#[test]
fn story_8_7b_the_detector_names_the_first_differing_row_and_a_missing_one() {
    let a: Vec<Row> = vec![(AgcTable::Chain, vec![1], vec![1, 2, 3]), (AgcTable::Foundation, vec![2], vec![9])];
    assert!(first_difference(&a, &a.clone()).is_none());
    let mut b = a.clone();
    b[1].2 = vec![8];
    let d = first_difference(&a, &b).expect("a changed value is a difference");
    assert!(d.starts_with("row 1: table ") && d.contains(AgcTable::Foundation.name()), "{d}");
    let shorter = a[..1].to_vec();
    assert!(first_difference(&a, &shorter).unwrap().starts_with("row count: left 2 vs right 1"));
}

/// A plan with one header field rewritten, re-checksummed so that only the NAMED check can refuse it.
fn rechecksummed(mut b: Vec<u8>) -> Vec<u8> {
    let n = b.len() - 8;
    let ck = checksum(&b[..n]);
    b[n..].copy_from_slice(&ck.to_le_bytes());
    b
}

#[test]
fn story_8_7b_a_sound_checksum_does_not_save_a_plan_with_a_wrong_roster_header_city_or_trailing_bytes() {
    let good = write_plan(&[vec![(1, 5)], vec![]]);
    assert!(parse(&good).is_ok());

    let mut roster = good.clone();
    roster[20..24].copy_from_slice(&((ROSTER_LEN as u32) + 1).to_le_bytes());
    let e = parse(&rechecksummed(roster)).err().expect("wrong roster");
    assert!(e.starts_with("wrong roster:"), "{e}");

    let mut nb = good.clone();
    nb[16..20].copy_from_slice(&5u32.to_le_bytes());
    let e = parse(&rechecksummed(nb)).err().expect("nblocks != epochs");
    assert!(e.starts_with("corrupt header:"), "{e}");

    let e = parse(&write_plan(&[vec![(ROSTER_LEN as u32, 1)]])).err().expect("city off the roster");
    assert!(e.starts_with("corrupt: block 1 credit 0 names city"), "{e}");

    let mut trailing = good[..good.len() - 8].to_vec();
    trailing.extend_from_slice(&[0xAB; 3]);
    trailing.extend_from_slice(&[0u8; 8]);
    let e = parse(&rechecksummed(trailing)).err().expect("trailing bytes");
    assert!(e.starts_with("corrupt: 3 unexplained bytes"), "{e}");
}

#[test]
fn story_8_7b_short_inputs_are_refused_by_name_and_never_index_out_of_bounds() {
    let good = write_plan(&[vec![(1, 5)]]);
    for len in 0..good.len() {
        let e = parse(&good[..len]).err().unwrap_or_else(|| panic!("a {len}-byte prefix was accepted"));
        assert!(e.starts_with("bad magic") || e.starts_with("truncated") || e.starts_with("corrupt"), "{len} bytes: {e}");
    }
    assert!(declared_len(&good[..HEADER - 1]).is_none());
}

/// The negative control: if the comparison loop were mis-edited into a no-op, the scenario would pass vacuously. One engine is
/// diverged (one extra block) and `assert_agree` must say so.
#[test]
#[should_panic(expected = "DISAGREEMENT at height 1")]
fn story_8_7b_negative_control_a_diverged_engine_is_caught() {
    let mut engines: Vec<Engine> = (0..2).map(|_| engine()).collect();
    for e in engines.iter_mut() {
        e.apply_genesis().expect("genesis");
    }
    assert_agree(&engines, 0, "genesis");
    let b = built(&mut engines[1], Vec::new(), 1);
    engines[1].apply_block(&b).expect("the extra block");
    assert_agree(&engines, 1, "one engine diverged");
}

#[test]
#[should_panic(expected = "needs at least two engines")]
fn story_8_7b_a_comparison_of_one_engine_is_refused() {
    let engines = vec![engine()];
    assert_agree(&engines, 0, "alone");
}
