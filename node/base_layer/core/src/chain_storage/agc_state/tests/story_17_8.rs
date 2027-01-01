// Copyright 2026. The AggoraCoin Project
//
// Story 17.8 (D-827 R5, D-828; AGC-05, AGC-21): **the node judges the treasury fuzzer's scripts.** Story 17.7's generator writes a SCRIPT (300 blocks of events from honest cities,
// two workers, the Foundation and a thief who holds ONE city's key and reads every published value). 17.7 ran it through the reference model only. This file replays the SAME
// scripts (the same seeds, the same generator) through the node's chain state (`AgcChainState`) and through the model, and compares them after every block, every refusal and every rollback.
//
// ⛔ Tests only. No consensus file and no `phase1_math` rule is touched; a difference is a FINDING, filed with its shrunk script (never fixed here).
//
// **The route (how the scripts reach the node).** `reference/phase1-math/tests/treasury_fuzz/script.rs` holds the generator (`Script`, `Ev`, `gen_script`, the seed range). It is pure std and
// is included here by `#[path]`, so there is ONE generator, ONE seed corpus and no copy that could drift; `treasury_fuzz.rs` declares the same file as a module. No new crate dependency.
//
// **What is the model here.** The reference model of Story 16.5's differential (`story_16_5::Model`, built only from `phase1_math`'s `Treasury`, `Award`, `AwardTerms`, `next_checkpoint` and the
// Foundation's arithmetic, in the node's order and with the node's laziness: a city is pruned when a block touches it) is the oracle for ACCEPT or REFUSE, and for every counter. The scripts' events
// are RESOLVED against it the way 17.7's `World` resolves them (same selectors, same candidate lists), then the accepted items are built as one node block. 17.7's own `World` is not the oracle for
// the node: it skips a refused event and goes on, the node refuses the whole block, it charges no item fee (the node charges every item's fee from its city) and it prunes every city every block (the node,
// the touched ones).
//
// **What the node replay does NOT carry (recorded, and not papered over).**
// * `Ev::Rekey` and `Ev::Seal`: the node's re-key is a two-signature batch under a delay (Story 16.24) and its seal a signed, chunked decision; the model's `World` calls `CityKeyRecord::apply` directly.
//   They are dropped from the node replay (the script is otherwise the same), and DR-12's switch-block cases, which need a re-key, are not exercised here.
// * `ThiefFill` takes the largest award the cap leaves AFTER the award's own fee (the node charges it under the cap); 17.7's `World` fills the cap exactly (it charges no fee).
// * `MAX_AWARDS_PER_CITY_PER_BLOCK` and `MAX_AWARDS_PER_BLOCK` (`mechanisms.md` section 2): constants `phase1_math` carries, applied by the node and not by 17.7's `World`; the driver states them, and the item over
//   the limit is a refused probe the node must refuse.
// * A first release before its sync is `DEPTH` blocks deep is added to the oracle by the driver (the model's `check_release` states the rule; 16.5's `Model` does not).
// * A `C` registered before is never registered again (a live row or a tombstone refuses it, a dropped tombstone is refused by the expiry window: `C` binds the expiry); 16.5's `Model` keeps live rows
//   only, so the driver states it.
//
// Run: `cd node && cargo test --release -p tari_core --lib --no-default-features -- --test-threads=1 story_17_8_`
//  one seed: `AGC_PROP_SEED=<seed> AGC_PROP_CASES=1 ...`; the long run: `AGC_PROP_CASES=<n> ... story_17_8_treasury_script_replay_long -- --ignored`.
use std::collections::{BTreeMap, BTreeSet};

use phase1_math::{AwardTerms, MIN_AWARD_TOTAL};

use super::{
    super::foundation_payment::{install, keys},
    story_16_5::{arm_all, max_award_total, sign_award, sign_cancel, state_digest, Ev as MEv, Model, CITIES as NODE_CITY_POOL},
    *,
};
use crate::chain_storage::{
    agc_state::audit::{audit_city_counters, audit_note_pool, AuditError},
    city_keys::ed25519_public_of,
    poseidon2::{from_u64, Field},
};

#[path = "../../../../../../../reference/phase1-math/tests/treasury_fuzz/script.rs"]
mod script;
use script::{
    describe, flatten, gen_script, rebuild, seed_range, Block, Ev, Script, BLOCKS_PER_EPOCH_H, CITIES, DEFAULT_CASES, DEPTH, E0, SCHEDULES, STOLEN, THIEF,
};

const COIN_U: u128 = phase1_math::COIN;
/// The node cities the script's cities 0, 1, 2 are (each holds a throwaway key in `story_16_5::armed_keys`); city 2 is the thief's.
const NODE_CITIES: [u32; CITIES as usize] = [NODE_CITY_POOL[0], NODE_CITY_POOL[1], NODE_CITY_POOL[2]];
/// The model's block `h` is the node's height `h + OFFSET`: the node's epoch of height `H` is `H / 10`, and the script's is `E0 + h / 10`.
const OFFSET: u64 = E0 as u64 * BLOCKS_PER_EPOCH_H;
/// How many refused-item probes a run takes the whole way (`apply_block` and a fingerprint of the state before and after) rather than only judging: each costs a mined block.
const FULL_REFUSAL_PROBES: usize = 3;
/// A script's maximum number of whole replays the shrinker may spend (`AGC_NODE_SHRINK_RUNS`).
const SHRINK_RUNS: u64 = 40;

fn node_city(model_city: u32) -> u32 {
    NODE_CITIES[(model_city % u32::from(CITIES)) as usize]
}

/// A difference between the node and the model (or the audit). `kind` is the class the shrinker keeps; `block` is the script's block index (`None`: the prefix before the script).
#[derive(Clone, Debug)]
struct Diff {
    kind: &'static str,
    block: Option<usize>,
    height: u64,
    what: String,
}

macro_rules! ensure {
    ($r:expr, $kind:expr, $cond:expr, $($arg:tt)+) => {
        if !$cond {
            return Err($r.diff($kind, format!($($arg)+)));
        }
    };
}

/// One award the harness made, with everything a later item needs.
#[derive(Clone)]
struct Rec {
    c: [u8; 32],
    model_city: u32,
    award: SignedAward,
    code: Field,
    /// `k[1..=n+1]` (`k[0]` unused); empty for a squat (the thief has no chain behind a `C` it copied).
    ks: Vec<Field>,
    schedule: Vec<u16>,
    expiry: u32,
    next_idx: usize,
    /// The worker the city approved it for (or `THIEF`): the only payee `mechanisms.md` lets it pay.
    intended: u8,
    thief_made: bool,
    sync_height: Option<u64>,
}

/// The harness's own state at one height: the oracle and what the next items are built from. A rewind restores one.
#[derive(Clone)]
struct Ds {
    model: Model,
    recs: Vec<Rec>,
    /// Every `(city, C)` ever registered on this branch (Story 17.12: the identity is the pair), with the expiry the registration DECLARED (its row, then its tombstone, live until that epoch has passed: `drop_tombstones`, `epoch > expiry`).
    ever: BTreeMap<(u32, [u8; 32]), u32>,
    /// `(code, k1)` the thief has read from a first release.
    leaked: Vec<(Field, Field)>,
    counter: u32,
}

#[derive(Clone, Copy)]
enum Item<'a> {
    Award(&'a SignedAward),
    Stage(&'a StageAction),
    Cancel(&'a SignedCancel),
}

/// Would `item` take the block's items over their byte budget (`mechanisms.md` section 2, `M3_BLOCK_FLOOR_BYTES`)? The model carries the number and
/// 17.7's `World` never applies it, so the driver states it, with its own count of the bytes. The flat floor governs every block here: a script's
/// blocks are far below the median width from which the share is more.
fn over_the_byte_budget(body: &AgcBlockBody, item: &Item) -> bool {
    fn len<T: crate::blocks::agc_block::WireItem>(x: &T) -> u128 {
        let mut wire = Vec::new();
        x.write_wire(&mut wire);
        wire.len() as u128
    }
    let held: u128 = body.awards.iter().map(len).sum::<u128>() + body.stage_actions.iter().map(len).sum::<u128>() + body.cancels.iter().map(len).sum::<u128>();
    let more = match item {
        Item::Award(a) => len(*a),
        Item::Stage(x) => len(*x),
        Item::Cancel(x) => len(*x),
    };
    held + more > phase1_math::M3_BLOCK_FLOOR_BYTES
}
const OVER_BUDGET: &str = "the block's items would take more than M3_BLOCK_FLOOR_BYTES (the driver states the limit; the model's World has no byte budget)";

#[derive(Default, Clone, Debug)]
struct Tally {
    blocks: usize,
    awards: usize,
    syncs: usize,
    stranger_syncs: usize,
    releases: usize,
    cancels: usize,
    payments: usize,
    refused_probes: usize,
    refused_kinds: BTreeMap<String, usize>,
    full_refusals: usize,
    rollbacks: usize,
    forks: usize,
    audits: usize,
    full_walks: usize,
    /// Scripts whose chain contains EA-8's re-registration (the fold refuses it; Story 18.14).
    ea8_in_scripts: usize,
}

impl Tally {
    fn add(&mut self, o: &Tally) {
        self.blocks += o.blocks;
        self.awards += o.awards;
        self.syncs += o.syncs;
        self.stranger_syncs += o.stranger_syncs;
        self.releases += o.releases;
        self.cancels += o.cancels;
        self.payments += o.payments;
        self.refused_probes += o.refused_probes;
        for (k, v) in &o.refused_kinds {
            *self.refused_kinds.entry(k.clone()).or_default() += v;
        }
        self.full_refusals += o.full_refusals;
        self.rollbacks += o.rollbacks;
        self.forks += o.forks;
        self.audits += o.audits;
        self.full_walks += o.full_walks;
        self.ea8_in_scripts += o.ea8_in_scripts;
    }
}

struct Run {
    s: AgcChainState<ModelCheck>,
    d: Ds,
    seed: u64,
    /// The blocks of the node's current branch, heights `1..=tip` (what the audits read).
    blocks: Vec<AgcBlock>,
    /// The harness's state at every height of the current branch (index = height).
    hist: Vec<Ds>,
    /// Table digests recorded at the heights a script reorg will rewind to or return to (the dearest step of a block, so only where needed).
    digests: BTreeMap<u64, (usize, String)>,
    needed: BTreeSet<u64>,
    /// The script block being played (`None` in the prefix) and the branch generation (0: the script's own; 1+: a fork).
    at: Option<usize>,
    generation: u64,
    tally: Tally,
}

/// The script block of a refused attempt's class, for the tally: the node's error variant and the first words of its reason.
fn error_class(e: &AgcStateError) -> String {
    let t = format!("{e:?}");
    let cut = t.char_indices().nth(90).map_or(t.len(), |(i, _)| i);
    t[..cut].to_string()
}

impl Run {
    fn new(seed: u64, needed: BTreeSet<u64>) -> Self {
        let mut s = started(ModelCheck::default());
        arm_all(&mut s);
        s.awards.set_first_release_depth(DEPTH);
        let mut model = Model::new(s.blocks_per_epoch());
        model.begin_block(0).unwrap();
        // The genesis settles epoch 0 and mints no block reward (16.5's setup).
        model.generated = 0;
        let d = Ds { model, recs: Vec::new(), ever: BTreeMap::new(), leaked: Vec::new(), counter: 0 };
        let mut r = Run { s, d: d.clone(), seed, blocks: Vec::new(), hist: vec![d], digests: BTreeMap::new(), needed, at: None, generation: 0, tally: Tally::default() };
        r.note_digest(0);
        r
    }

    fn tip(&self) -> u64 {
        self.s.tip_height().unwrap().unwrap()
    }

    fn diff(&self, kind: &'static str, what: String) -> Diff {
        Diff { kind, block: self.at, height: self.d.model.height, what }
    }

    fn note_digest(&mut self, h: u64) {
        if self.needed.contains(&h) && self.generation == 0 {
            let d = state_digest(&self.s);
            self.digests.entry(h).or_insert(d);
        }
    }

    // ------------------------------------------------------------------------------------------------------------------------------
    // building items
    // ------------------------------------------------------------------------------------------------------------------------------

    fn link(&mut self, code: &Field, expiry: u32, city: u32, k: &Field) -> Field {
        self.s.hasher.progress_link(code, expiry, city, &crate::chain_storage::chain_binding::test_genesis(), k).unwrap()
    }

    fn commitment(&mut self, code: &Field, k1: &Field, expiry: u32, city: u32) -> [u8; 32] {
        self.s.hasher.award_commitment(code, &ed25519_public_of(k1), expiry, city).unwrap()
    }

    /// `k[1..=n+1]`: `k[n+1]` is the seed, `k[i-1] = link(k[i])`.
    fn chain(&mut self, code: Field, n: usize, seed: Field, expiry: u32, city: u32) -> Vec<Field> {
        let mut k = vec![[0u8; 32]; n + 2];
        k[n + 1] = seed;
        for i in (1..=n).rev() {
            k[i] = self.link(&code, expiry, city, &k[i + 1]);
        }
        k
    }

    fn fresh(d: &mut Ds) -> (Field, Field) {
        d.counter += 1;
        (from_u64(0x5C00_0000 + u64::from(d.counter)), from_u64(0x0700_0000 + u64::from(d.counter).wrapping_mul(2_654_435_761)))
    }

    fn rec(&self, model_city: u32, code: Field, ks: Vec<Field>, schedule: Vec<u16>, total: u128, expiry: u32, c: [u8; 32], intended: u8, thief_made: bool) -> Rec {
        let terms = AwardTerms { code, city: node_city(model_city), total, schedule: schedule.clone(), commitment: c, expiry_epoch: expiry };
        Rec { c, model_city, award: sign_award(terms), code, ks, schedule, expiry, next_idx: 2, intended, thief_made, sync_height: None }
    }

    /// What the oracle would let `model_city` claim at most (its epoch cap less what it claimed), after a block touches it.
    fn remaining_cap(d: &Ds, model_city: u32, epoch: u32) -> u128 {
        let mut m = d.model.clone();
        m.touch(node_city(model_city), epoch).ok();
        m.fetch(node_city(model_city)).map_or(0, |t| t.epoch_cap.saturating_sub(t.claimed_in_epoch))
    }

    /// A refused attempt: the node must refuse the block that carries it after the items accepted so far. Judged by `preview_body` always, and the whole way for the first few.
    fn probe(&mut self, body: &AgcBlockBody, item: Item, why: &str) -> Result<(), Diff> {
        let mut b = body.clone();
        match item {
            Item::Award(a) => b.awards.push(a.clone()),
            Item::Stage(x) => b.stage_actions.push(*x),
            Item::Cancel(x) => b.cancels.push(x.clone()),
        }
        let h = self.tip() + 1;
        let verdict = self.s.preview_body(&b, 1_000);
        let Err(e1) = verdict else {
            return Err(self.diff("a refused item the node's template accepts", format!("the model refuses ({why}) but the node's template passes it, at node height {h}")));
        };
        self.tally.refused_probes += 1;
        *self.tally.refused_kinds.entry(error_class(&e1)).or_default() += 1;
        if self.tally.full_refusals < FULL_REFUSAL_PROBES {
            self.tally.full_refusals += 1;
            let before = fingerprint(&self.s);
            // A coinbase of its own, so the block's hash is its own: the state remembers a refused block by hash (`BadBlock`), and a replayed height would meet its earlier probe.
            let n = 8_000_000_000 + self.seed * 1_000 + self.tally.full_refusals as u64;
            b.coinbase = Some(CoinbaseOutput::new(small(n), tag(n)).expect("canonical pk"));
            let body_root = b.body_root_for_network(NET, 0).expect("a body root");
            let mut header = header_for(&self.s, [0u8; 32], body_root);
            mine(&mut header, false);
            let e2 = match self.s.apply_block(&AgcBlock { header, body: b }) {
                Err(e) => e,
                Ok(_) => return Err(self.diff("a refused item the node's block accepts", format!("preview refused ({e1:?}) but apply_block accepted the block, node height {h}"))),
            };
            ensure!(self, "preview and apply refuse differently", format!("{e1:?}") == format!("{e2:?}"), "preview: {e1:?}; apply: {e2:?}");
            ensure!(self, "a refusal of an item is the block's fault", e2.is_the_blocks_fault(), "{e2:?}");
            ensure!(self, "a refused block changed the state", fingerprint(&self.s) == before, "the model refuses ({why}); the node refused ({e2:?}) and its state changed");
        }
        Ok(())
    }

    /// Resolves one script block's events (in the node's order: credits, awards, stage actions, cancels) against the oracle, building the node block of what the oracle accepts.
    /// `reverse`: a fork's order (the events of the block reversed, 17.7's fork).
    fn step(&mut self, events: &[Ev], reverse: bool) -> Result<(), Diff> {
        let h = self.tip() + 1;
        let epoch = self.d.model.epoch(h);
        let mut d = self.d.clone();
        d.model.begin_block(h).map_err(|e| self.diff("the model cannot open the block", e))?;
        let root = root_now(&self.s);
        let seedc = self.seed * 10_000 + h + 5_000 * self.generation;
        let cb = CoinbaseOutput::new(small(seedc), tag(seedc)).expect("canonical pk");
        let mut body = AgcBlockBody { coinbase: Some(cb), ..Default::default() };
        let evs: Vec<&Ev> = if reverse { events.iter().rev().collect() } else { events.iter().collect() };
        let genesis = crate::chain_storage::chain_binding::test_genesis();
        let mut counts = Tally::default();

        // 0. Credits first: the node credits a block's payments before it touches a city for an item.
        let mut pay_n = 0u64;
        for ev in &evs {
            if let Ev::Credit { city, agc } = ev {
                let (mc, owed) = (u32::from(*city % CITIES), u64::from(*agc) * COIN_U as u64);
                pay_n += 1;
                let n = self.seed * 1_000_000 + self.generation * 100_000 + h * 10 + pay_n;
                body.payments.push(owing(n, root, node_city(mc), owed));
                d.model.apply(&MEv::Pay { city: node_city(mc), owed }).map_err(|e| self.diff("the model refuses a credit", e))?;
                counts.payments += 1;
            }
        }

        // 1. Awards (and the squats that come before an honest award).
        for ev in &evs {
            let mut subs: Vec<Rec> = Vec::new();
            match ev {
                Ev::Approve { city, worker, pct, sched, delta, reuse, squat } => {
                    let mc = u32::from(*city % CITIES);
                    let honest: Vec<usize> = (0..d.recs.len()).filter(|&i| !d.recs[i].thief_made && d.recs[i].model_city == mc && !d.recs[i].ks.is_empty()).collect();
                    let reused = reuse.and_then(|s| (!honest.is_empty()).then(|| honest[s as usize % honest.len()]));
                    let (code, ks, schedule, expiry, intended) = match reused {
                        Some(i) => {
                            // A re-approval re-uses the old tail seed (the MAY Story 17.12 struck): the chain is rebuilt under the NEW expiry.
                            let o = (d.recs[i].code, d.recs[i].ks.clone(), d.recs[i].schedule.clone(), d.recs[i].expiry, d.recs[i].intended);
                            let expiry = o.3 + 1 + u32::from(*delta % 3);
                            let ks = self.chain(o.0, o.2.len(), *o.1.last().expect("an honest record has a chain"), expiry, node_city(mc));
                            (o.0, ks, o.2, expiry, o.4)
                        },
                        None => {
                            let schedule = SCHEDULES[*sched as usize % 3].to_vec();
                            let (code, seed) = Self::fresh(&mut d);
                            let ks = self.chain(code, schedule.len(), seed, epoch + u32::from(*delta % 7), node_city(mc));
                            (code, ks, schedule, epoch + u32::from(*delta % 7), 0xA0 + (*worker % 2))
                        },
                    };
                    let c = self.commitment(&code, &ks[1], expiry, node_city(mc));
                    let total = (Self::remaining_cap(&d, mc, epoch) * u128::from(*pct) / 100).max(MIN_AWARD_TOTAL);
                    if *squat && mc != STOLEN {
                        // The thief signs a one-AGC award of its own city that carries the victim's C, and gets it in first (DR-5).
                        subs.push(self.rec(STOLEN, from_u64(0xEE), Vec::new(), vec![10_000], MIN_AWARD_TOTAL, epoch + 1, c, THIEF, true));
                    }
                    subs.push(self.rec(mc, code, ks, schedule, total, expiry, c, intended, false));
                },
                Ev::ThiefAward { pct } => {
                    let (code, seed) = Self::fresh(&mut d);
                    let ks = self.chain(code, 1, seed, epoch + 3, node_city(STOLEN));
                    let c = self.commitment(&code, &ks[1], epoch + 3, node_city(STOLEN));
                    let total = (Self::remaining_cap(&d, STOLEN, epoch) * u128::from(*pct) / 100).max(MIN_AWARD_TOTAL);
                    subs.push(self.rec(STOLEN, code, ks, vec![10_000], total, epoch + 3, c, THIEF, true));
                },
                Ev::ThiefFill => {
                    let (code, seed) = Self::fresh(&mut d);
                    let ks = self.chain(code, 1, seed, epoch + 3, node_city(STOLEN));
                    let c = self.commitment(&code, &ks[1], epoch + 3, node_city(STOLEN));
                    let fee = item_fee(&self.rec(STOLEN, code, ks.clone(), vec![10_000], COIN_U, epoch + 3, c, THIEF, true).award);
                    // The largest award the cap leaves once the award's own fee (charged under the cap too) is paid: the node's reading of "exactly the cap that is left".
                    let total = max_award_total(&d.model, node_city(STOLEN), fee);
                    if total >= MIN_AWARD_TOTAL {
                        subs.push(self.rec(STOLEN, code, ks, vec![10_000], total, epoch + 3, c, THIEF, true));
                    }
                },
                _ => {},
            }
            for rec in subs {
                let fee = item_fee(&rec.award);
                let t = &rec.award.terms;
                let mev = MEv::Award { c: rec.c, city: t.city, total: t.total, expiry: t.expiry_epoch, schedule: t.schedule.clone(), fee };
                // A `C` is a duplicate while its row lives (the oracle knows) or its tombstone does: the tombstone is dropped, before a block's items, once `epoch > expiry` it declared.
                // After that the node (and the model's registry) register the SAME `C` again under another declared expiry (EA-8: the audit fold's refusal of it is the finding, below).
                let per_city = body.awards.iter().filter(|a| a.terms.city == t.city).count();
                let verdict = if per_city >= phase1_math::MAX_AWARDS_PER_CITY_PER_BLOCK || body.awards.len() >= phase1_math::MAX_AWARDS_PER_BLOCK {
                    // `mechanisms.md` section 2's per-block award limits (D-816): constants the model carries and 17.7's `World` never applies; the driver states them.
                    Err("award: MAX_AWARDS_PER_CITY_PER_BLOCK / MAX_AWARDS_PER_BLOCK (the driver states the limit; the model's World has no per-block count)".to_string())
                } else if over_the_byte_budget(&body, &Item::Award(&rec.award)) {
                    Err(OVER_BUDGET.to_string())
                } else if d.ever.get(&(node_city(rec.model_city), rec.c)).is_some_and(|x| epoch <= *x) {
                    Err("award: duplicate C (its tombstone has not been dropped: epoch <= the expiry it declared)".to_string())
                } else {
                    let mut m2 = d.model.clone();
                    m2.apply(&mev).map(|_| m2)
                };
                match verdict {
                    Ok(m2) => {
                        d.model = m2;
                        d.ever.insert((node_city(rec.model_city), rec.c), rec.expiry);
                        body.awards.push(rec.award.clone());
                        // The identifier's row is this registration's now: the earlier one (pruned, its tombstone dropped) has no row for a later item to name.
                        d.recs.retain(|r| !(r.c == rec.c && r.model_city == rec.model_city));
                        d.recs.push(rec);
                        counts.awards += 1;
                    },
                    Err(why) => self.probe(&body, Item::Award(&rec.award), &why)?,
                }
            }
        }

        // 2. Stage actions: first syncs and releases.
        for ev in &evs {
            match ev {
                Ev::Sync { sel, stranger } => {
                    let unsynced: Vec<usize> = (0..d.recs.len())
                        .filter(|&i| {
                            let r = &d.recs[i];
                            !r.ks.is_empty() && d.model.awards.get(&(node_city(r.model_city), r.c)).is_some_and(|a| !a.award.settled && !a.synced) && (!*stranger || !r.thief_made)
                        })
                        .collect();
                    if unsynced.is_empty() {
                        continue;
                    }
                    let start = *sel as usize % unsynced.len();
                    for step in 0..if *stranger { unsynced.len() } else { 1 } {
                        let i = unsynced[(start + step) % unsynced.len()];
                        let (c, code, expiry, intended, rcity) = {
                            let r = &d.recs[i];
                            (r.c, r.code, r.expiry, r.intended, node_city(r.model_city))
                        };
                        let (k1, payee) = if *stranger {
                            let Some(&(_, k1)) = d.leaked.iter().rev().find(|(lc, k1)| *lc == code && self.commitment(&code, k1, expiry, rcity) == c) else { continue };
                            (k1, from_u64(u64::from(THIEF)))
                        } else {
                            (d.recs[i].ks[1], from_u64(u64::from(intended)))
                        };
                        let action = signed_sync(&genesis, c, &k1, payee);
                        let mev = MEv::Sync { c, city: rcity, fee: item_fee(&action) };
                        let mut m2 = d.model.clone();
                        let verdict = if over_the_byte_budget(&body, &Item::Stage(&action)) { Err(OVER_BUDGET.to_string()) } else { m2.apply(&mev) };
                        match verdict {
                            Ok(()) => {
                                d.model = m2;
                                d.recs[i].sync_height = Some(h);
                                body.stage_actions.push(action);
                                counts.syncs += 1;
                                if *stranger {
                                    counts.stranger_syncs += 1;
                                }
                                break;
                            },
                            Err(why) => self.probe(&body, Item::Stage(&action), &why)?,
                        }
                    }
                },
                Ev::Release { sel } => {
                    let ready: Vec<usize> = (0..d.recs.len())
                        .filter(|&i| {
                            let r = &d.recs[i];
                            !r.ks.is_empty() && r.next_idx <= r.schedule.len() + 1 && d.model.awards.get(&(node_city(r.model_city), r.c)).is_some_and(|a| !a.award.settled && a.synced)
                        })
                        .collect();
                    if ready.is_empty() {
                        continue;
                    }
                    let i = ready[*sel as usize % ready.len()];
                    let (c, code, k, bps, first, sync_height, rcity, rexpiry) = {
                        let r = &d.recs[i];
                        (r.c, r.code, r.ks[r.next_idx], r.schedule[r.next_idx - 2], r.next_idx == 2, r.sync_height, node_city(r.model_city), r.expiry)
                    };
                    let action = StageAction::Release { c, k_i: k, bps };
                    // The first release waits until its sync is `DEPTH` blocks deep (`check_release`): a rule the model states and 16.5's `Model` does not, so the driver does.
                    let too_early = first && h.saturating_sub(1).saturating_sub(sync_height.unwrap_or(0)) < DEPTH;
                    let verdict = if too_early {
                        Err("release: the first release waits until its sync is DEPTH blocks deep".to_string())
                    } else if over_the_byte_budget(&body, &Item::Stage(&action)) {
                        Err(OVER_BUDGET.to_string())
                    } else {
                        let mut m2 = d.model.clone();
                        m2.apply(&MEv::Release { c, city: rcity, bps, fee: item_fee(&action) }).map(|_| m2)
                    };
                    match verdict {
                        Ok(m2) => {
                            d.model = m2;
                            body.stage_actions.push(action);
                            let r = &mut d.recs[i];
                            r.next_idx += 1;
                            counts.releases += 1;
                            if first {
                                // The first release publishes `k2`, and `k1 = H(code, k2)`: every reader of the chain has it now.
                                let k1 = self.link(&code, rexpiry, rcity, &k);
                                d.leaked.push((code, k1));
                            }
                        },
                        Err(why) => self.probe(&body, Item::Stage(&action), &why)?,
                    }
                },
                _ => {},
            }
        }

        // 3. The rightful holder's cancel: the newest thief-made award when asked, else the one the event picks.
        for ev in &evs {
            if let Ev::Cancel { sel, newest_thief } = ev {
                let live: Vec<usize> = (0..d.recs.len()).filter(|&i| d.model.awards.get(&(node_city(d.recs[i].model_city), d.recs[i].c)).is_some_and(|a| !a.award.settled && epoch <= a.expiry)).collect();
                let pick = if *newest_thief { live.iter().rev().copied().find(|&i| d.recs[i].thief_made && !d.recs[i].ks.is_empty()) } else { None }
                    .or_else(|| (!live.is_empty()).then(|| live[*sel as usize % live.len()]));
                let Some(i) = pick else { continue };
                let cancel = sign_cancel(&d.recs[i].award);
                let c = d.recs[i].c;
                let mut m2 = d.model.clone();
                let verdict = if over_the_byte_budget(&body, &Item::Cancel(&cancel)) {
                    Err(OVER_BUDGET.to_string())
                } else {
                    m2.apply(&MEv::Cancel { c, city: node_city(d.recs[i].model_city), fee: item_fee(&cancel) })
                };
                match verdict {
                    Ok(()) => {
                        d.model = m2;
                        body.cancels.push(cancel);
                        counts.cancels += 1;
                    },
                    Err(why) => self.probe(&body, Item::Cancel(&cancel), &why)?,
                }
            }
        }

        // The block: the node must accept what the oracle accepted.
        let preview = match self.s.preview_body(&body, 1_000) {
            Ok(p) => p,
            Err(e) => return Err(self.diff("the node refuses the template the model accepts", format!("{e:?}; items: {} payments, {} awards, {} stage actions, {} cancels", body.payments.len(), body.awards.len(), body.stage_actions.len(), body.cancels.len()))),
        };
        let mut header = header_for(&self.s, preview.note_root, preview.body_root);
        mine(&mut header, false);
        let block = AgcBlock { header, body };
        if let Err(e) = self.s.apply_block(&block) {
            return Err(self.diff("the node refuses the block the model accepts", format!("{e:?}")));
        }
        self.blocks.push(block);
        self.d = d;
        self.hist.truncate(h as usize);
        self.hist.push(self.d.clone());
        self.tally.add(&Tally { blocks: 1, ..counts });
        self.note_digest(h);
        let boundary = h % self.s.blocks_per_epoch() == 0;
        self.compare(boundary)
    }

    /// The node against the model: the tip, the Foundation, every city the model touched (and the script's three), every award's row; at a boundary, every one of the 28,414 rows and the total supply.
    fn compare(&mut self, full: bool) -> Result<(), Diff> {
        let h = self.d.model.height;
        ensure!(self, "tip", self.tip() == h, "the node's tip {} is not the model's {h}", self.tip());
        let rec = self.s.record(h).unwrap().unwrap();
        ensure!(self, "generated", rec.generated_after == self.d.model.generated, "generated_after: node {} model {}", rec.generated_after, self.d.model.generated);
        let fb = self.s.foundation().unwrap().balance().unwrap();
        ensure!(self, "foundation", fb == self.d.model.found.balance, "the Foundation's balance: node {fb} model {}", self.d.model.found.balance);
        ensure!(self, "foundation", self.s.foundation().unwrap().paid() == self.d.model.paid, "the Foundation's paid count");
        let mut ids: BTreeSet<u32> = self.d.model.cities.keys().copied().collect();
        ids.extend(NODE_CITIES);
        if full {
            ids.extend(0..phase1_math::CITY_COUNT as u32);
            self.tally.full_walks += 1;
        }
        let (mut node_minted, mut model_minted) = (0u128, 0u128);
        for c in ids {
            let (got, want) = (self.s.cities().unwrap().state(c).unwrap(), self.d.model.expected_row(c));
            ensure!(self, "city row", got == want, "city {c}'s row: node {got:?} / model {want:?}");
            node_minted += got.minted;
            model_minted += want.minted;
        }
        ensure!(self, "minted", node_minted == model_minted, "Sigma minted over the compared cities: node {node_minted} model {model_minted}");
        if full {
            let settled = self.d.model.settled.expect("settled at genesis");
            let issued = self.s.foundation_cumulative_issuance().unwrap().unwrap();
            let supply_node = rec.generated_after + node_minted + issued;
            let supply_model = self.d.model.generated + model_minted + phase1_math::foundation::cumulative_issuance(settled);
            ensure!(self, "total supply", supply_node == supply_model, "the total supply: node {supply_node} model {supply_model}");
        }
        for r in &self.d.recs {
            let stored = self.s.awards().unwrap().get_for(node_city(r.model_city), &r.c).unwrap();
            match (self.d.model.awards.get(&(node_city(r.model_city), r.c)), stored) {
                (Some(m), Some(n)) => {
                    let (a, b) = (&m.award, &n.award);
                    ensure!(
                        self,
                        "award row",
                        (a.total, a.progress_bps, a.released, a.expiry_epoch, a.encumbered, a.settled) == (b.total, b.progress_bps, b.released, b.expiry_epoch, b.encumbered, b.settled),
                        "the award C={:02x}{:02x} of city {}: node {b:?} / model {a:?}",
                        r.c[0],
                        r.c[1],
                        r.model_city
                    );
                    ensure!(self, "sync flag", m.synced == n.chain.payee.is_some(), "the sync flag of award C={:02x}{:02x}", r.c[0], r.c[1]);
                },
                (None, None) => {},
                (m, n) => {
                    return Err(self.diff("award presence", format!("award C={:02x}{:02x} of city {}: model has it {} / node has it {}", r.c[0], r.c[1], r.model_city, m.is_some(), n.is_some())))
                },
            }
        }
        Ok(())
    }

    /// Rewinds the node to `target`, checks every table is what it was there and restores the harness state.
    fn rewind(&mut self, target: u64) -> Result<(), Diff> {
        self.s.rewind_to(target).map_err(|e| self.diff("rewind", format!("rewind_to({target}): {e:?}")))?;
        arm_all(&mut self.s);
        self.s.awards.set_first_release_depth(DEPTH);
        self.d = self.hist[target as usize].clone();
        self.hist.truncate(target as usize + 1);
        self.blocks.truncate(target as usize);
        self.tally.rollbacks += 1;
        let want = self.digests.get(&target).cloned();
        ensure!(self, "rewind digest", want.is_some(), "no digest was recorded for height {target}");
        ensure!(self, "rewind digest", Some(state_digest(&self.s)) == want, "rewinding to {target} did not restore every table the way they stood there");
        self.compare(true)
    }

    /// A reorg of `d` script blocks after script block `i`: rewind; the same blocks on a fork with the events reversed; rewind again; the original blocks again, which must reproduce the very tables.
    fn reorg(&mut self, script: &Script, i: usize, d: usize) -> Result<(), Diff> {
        let d = d.min(i + 1);
        let base = i + 1 - d;
        let target = base as u64 + OFFSET - 1;
        let tip_before = self.tip();
        self.rewind(target)?;
        self.generation = 1;
        self.tally.forks += 1;
        for (j, b) in script.blocks.iter().enumerate().take(i + 1).skip(base) {
            self.at = Some(j);
            self.step(&b.evs, true)?;
        }
        self.rewind(target)?;
        self.generation = 0;
        for (j, b) in script.blocks.iter().enumerate().take(i + 1).skip(base) {
            self.at = Some(j);
            self.step(&b.evs, false)?;
        }
        self.at = Some(i);
        ensure!(self, "reorg replay", self.tip() == tip_before, "the replay ends at {} not {tip_before}", self.tip());
        ensure!(
            self,
            "reorg replay digest",
            Some(state_digest(&self.s)) == self.digests.get(&tip_before).cloned(),
            "a reorg of {d} blocks and a replay of the same blocks gave different tables"
        );
        Ok(())
    }

    /// The audit fold and the counter re-addition on the chain the node accepted.
    fn audit(&mut self) -> Result<(), Diff> {
        self.at = None;
        let pool = audit_note_pool(&self.s, self.blocks.iter());
        match &pool {
            Ok(_) => {},
            // EA-8 (Story 18.14), reached by the script itself: an identifier registered again after its tombstone was dropped. Counted, not failed: it is the finding the ignored test
            // `story_17_8_ea8_...` carries. Any OTHER refusal of a chain the node accepted is a difference.
            Err(AuditError::NotTheChain(why)) if why.contains("already registered") => self.tally.ea8_in_scripts += 1,
            Err(e) => return Err(self.diff("audit: the note pool", format!("the note-pool audit refuses a chain the node accepted: {e:?}"))),
        }
        let counters = audit_city_counters(&self.s, self.blocks.iter());
        ensure!(self, "audit: the counters", counters.is_ok(), "the counter audit refuses a chain the node accepted: {:?}", counters.err());
        self.tally.audits += 1;
        Ok(())
    }
}

/// The heights a script's reorgs rewind to and return to (the digests to record on the way).
fn needed_digests(script: &Script) -> BTreeSet<u64> {
    let mut n = BTreeSet::new();
    for (i, b) in script.blocks.iter().enumerate() {
        if b.reorg > 0 {
            let d = (b.reorg as usize).min(i + 1);
            n.insert((i + 1 - d) as u64 + OFFSET - 1);
            n.insert(i as u64 + OFFSET);
        }
    }
    n
}

/// Plays `script` through the node and the model. `Ok` carries what it exercised.
fn replay(seed: u64, script: &Script, reorgs: bool) -> Result<Tally, Diff> {
    let k = keys(1);
    let _g = install(&k, 1);
    let mut script = script.clone();
    if !reorgs {
        script.blocks.iter_mut().for_each(|b| b.reorg = 0);
    }
    let mut r = Run::new(seed, needed_digests(&script));
    // The prefix: blocks 1..OFFSET are empty, so the script's first block opens epoch `E0` (the node's epoch of height H is H / 10).
    for _ in 1..OFFSET {
        r.step(&[], false)?;
    }
    for (i, b) in script.blocks.iter().enumerate() {
        r.at = Some(i);
        r.step(&b.evs, false)?;
        if b.reorg > 0 {
            r.reorg(&script, i, b.reorg as usize)?;
        }
    }
    r.at = Some(script.blocks.len().saturating_sub(1));
    r.compare(true)?;
    r.audit()?;
    Ok(r.tally)
}

/// A bounded delta-debugging shrink (each probe is a whole replay through the node, so the budget is small): the script cut after the block where the two part, then events dropped in chunks while
/// the SAME class of difference remains.
fn shrink(seed: u64, script: &Script, first: &Diff, budget: u64) -> (Script, Diff, u64) {
    let runs = std::cell::Cell::new(0u64);
    let kind = first.kind;
    let bad = |s: &Script| -> Option<Diff> {
        if runs.get() >= budget {
            return None;
        }
        runs.set(runs.get() + 1);
        replay(seed, s, true).err().filter(|d| d.kind == kind)
    };
    // A difference at the prefix or in the final audit has no script block: keep the whole script, never cut it to nothing.
    let len = first.block.map_or(script.blocks.len(), |b| b + 1);
    let reorgs: Vec<u8> = script.blocks.iter().map(|b| b.reorg).collect();
    let mut flat: Vec<(usize, Ev)> = flatten(script).into_iter().filter(|(i, _)| *i < len).collect();
    let mut best = first.clone();
    let mut chunk = flat.len().next_power_of_two() / 2;
    while chunk >= 1 && runs.get() < budget {
        let mut i = 0;
        while i < flat.len() && runs.get() < budget {
            let end = (i + chunk).min(flat.len());
            let mut cand = flat.clone();
            cand.drain(i..end);
            let s = rebuild(len, &reorgs, &cand);
            match bad(&s) {
                Some(d) => {
                    flat = cand;
                    best = d;
                },
                None => i += chunk,
            }
        }
        chunk /= 2;
    }
    let out = rebuild(len, &reorgs, &flat);
    let end = best.block.map_or(len, |b| (b + 1).min(len));
    (Script { blocks: out.blocks.into_iter().take(end).collect::<Vec<Block>>() }, best, runs.get())
}

fn report(seed: u64, script: &Script, d: &Diff, budget: u64) -> String {
    let (small, best, runs) = shrink(seed, script, d, budget);
    format!(
        "node and model part ({}): {}\nseed {seed} (replay: AGC_PROP_SEED={seed} AGC_PROP_CASES=1); first block where they part: script block {:?}, node height {}.\nshrunk ({} events, {runs} replays spent; the shrunk difference is: {}):\n{}",
        d.kind,
        d.what,
        d.block,
        d.height,
        flatten(&small).len(),
        best.what,
        describe(&small)
    )
}

fn run_seeds(range: std::ops::Range<u64>) {
    let (seed0, cases) = (range.start, range.end - range.start);
    let started_at = std::time::Instant::now();
    let mut total = Tally::default();
    for seed in range {
        let script = gen_script(seed);
        let t0 = std::time::Instant::now();
        match replay(seed, &script, true) {
            Ok(t) => {
                eprintln!(
                    "story_17_8 seed {seed}: {} blocks, {} awards, {} syncs ({} by a stranger), {} releases, {} cancels, {} payments, {} refused probes, {} rollbacks ({} forks), {} audits ({} with EA-8's re-registration), {} full walks, {:?}",
                    t.blocks, t.awards, t.syncs, t.stranger_syncs, t.releases, t.cancels, t.payments, t.refused_probes, t.rollbacks, t.forks, t.audits, t.ea8_in_scripts, t.full_walks, t0.elapsed()
                );
                total.add(&t);
            },
            Err(d) => panic!("{}", report(seed, &script, &d, std::env::var("AGC_NODE_SHRINK_RUNS").ok().and_then(|v| v.parse().ok()).unwrap_or(SHRINK_RUNS))),
        }
    }
    eprintln!("story_17_8: {cases} seeds from {seed0:#x}: {total:?} in {:?}", started_at.elapsed());
    for (name, n) in [
        ("awards", total.awards),
        ("first syncs", total.syncs),
        ("releases", total.releases),
        ("cancels", total.cancels),
        ("payments", total.payments),
        ("refused items", total.refused_probes),
        ("rollbacks", total.rollbacks),
        ("audits", total.audits),
    ] {
        assert!(n > 0, "a replay that never produced {name} proves nothing about it: {total:?}");
    }
}

/// ⭐ **The replay.** 17.7's scripts, the same seeds (`AGC_PROP_SEED` / `AGC_PROP_CASES`, default `SEED0 .. SEED0 + 40`), through the node's chain state and the model: every table, city row, award row and the total
/// agree after every block, every refused item and every rollback, and the audit accepts the chain.
/// The seeds are independent, so the default run is `PARTS` tests of equal length, which the shards of `toolchain/test_shards.py` spread: as one test it was 35 of the longest machine's 45 minutes.
const PARTS: u64 = 8;
const _: () = assert!(DEFAULT_CASES % PARTS == 0, "every seed of the default run belongs to a part");

fn replay_part(part: u64) {
    if std::env::var_os("AGC_PROP_SEED").is_some() || std::env::var_os("AGC_PROP_CASES").is_some() {
        // The caller names the seeds: the first part plays them all, once.
        if part == 1 {
            run_seeds(seed_range(DEFAULT_CASES));
        }
        return;
    }
    let each = DEFAULT_CASES / PARTS;
    let first = script::SEED0 + (part - 1) * each;
    run_seeds(first..first + each);
}

#[test]
fn story_17_8_treasury_script_replay_1_of_8() {
    replay_part(1);
}

#[test]
fn story_17_8_treasury_script_replay_2_of_8() {
    replay_part(2);
}

#[test]
fn story_17_8_treasury_script_replay_3_of_8() {
    replay_part(3);
}

#[test]
fn story_17_8_treasury_script_replay_4_of_8() {
    replay_part(4);
}

#[test]
fn story_17_8_treasury_script_replay_5_of_8() {
    replay_part(5);
}

#[test]
fn story_17_8_treasury_script_replay_6_of_8() {
    replay_part(6);
}

#[test]
fn story_17_8_treasury_script_replay_7_of_8() {
    replay_part(7);
}

#[test]
fn story_17_8_treasury_script_replay_8_of_8() {
    replay_part(8);
}

/// Seed 5949 puts five awards in one block. Four fit the items' byte budget (8,041 bytes each, 32,768 in all), so the fifth is refused by both sides.
#[test]
fn a_script_with_more_awards_than_the_byte_budget_holds_is_refused_by_node_and_model() {
    run_seeds(5949..5950);
}

/// The night tier's run (Story 16.34): `AGC_PROP_CASES` seeds from `AGC_PROP_SEED`.
#[test]
#[ignore = "long run for the night tier: AGC_PROP_CASES / AGC_PROP_SEED"]
fn story_17_8_treasury_script_replay_long() {
    run_seeds(seed_range(2_000));
}

/// The generator's scripts are the node replay's: the same seed gives the same script as the model's fuzzer (the include is one file), and the prefix lines the node's epoch up with the script's.
#[test]
fn story_17_8_the_script_is_17_7s_and_the_offset_lines_up_the_epochs() {
    let s = gen_script(script::SEED0);
    assert_eq!(s.blocks.len(), script::BLOCKS);
    assert_eq!(OFFSET / BLOCKS_PER_EPOCH_H, u64::from(E0));
    let node = started(ModelCheck::default());
    assert_eq!(node.blocks_per_epoch(), BLOCKS_PER_EPOCH_H, "the node's LocalNet epoch is the script's 10 blocks");
    assert!(NODE_CITIES.iter().all(|c| NODE_CITY_POOL.contains(c)));
    assert_eq!(node_city(STOLEN), NODE_CITIES[2]);
}

/// The comparison is not vacuous: a one-unit corruption of the model's counter (and of its award row) is seen at once, and a difference is reported with the script and the first block where the two part.
#[test]
fn story_17_8_the_comparison_has_teeth_and_a_difference_is_reported_with_its_script() {
    let script = gen_script(script::SEED0);
    let k = keys(1);
    let _g = install(&k, 1);
    let mut r = Run::new(script::SEED0, BTreeSet::new());
    for _ in 1..OFFSET {
        r.step(&[], false).unwrap();
    }
    for (i, b) in script.blocks.iter().take(20).enumerate() {
        r.at = Some(i);
        r.step(&b.evs, false).unwrap();
    }
    assert!(!r.d.recs.is_empty(), "the first 20 blocks of the seed register awards");
    r.compare(true).expect("before the corruption they agree");
    let c = NODE_CITIES[0];
    r.d.model.fetch(c).unwrap().demurrage_in += 1;
    let d = r.compare(false).expect_err("a city counter one unit off is a difference");
    assert_eq!(d.kind, "city row", "{d:?}");
    r.d.model.fetch(c).unwrap().demurrage_in -= 1;
    let c = r.d.recs[0].c;
    r.d.model.awards.get_mut(&(node_city(r.d.recs[0].model_city), c)).unwrap().award.released += 1;
    let d = r.compare(false).expect_err("an award row one unit off is a difference");
    assert_eq!(d.kind, "award row", "{d:?}");
    let text = report(script::SEED0, &script, &d, 0);
    assert!(text.contains("first block where they part: script block Some(19)") && text.contains("replay: AGC_PROP_SEED=") && text.contains("shrunk ("), "{text}");
}

// ================================================================================================================================
// EA-8 (the audit fold against the node's rule)
// ================================================================================================================================

/// Applies a block of `body` on `s` and returns it (the template route a real block takes).
fn push(s: &mut AgcChainState<ModelCheck>, body: AgcBlockBody) -> AgcBlock {
    let preview = s.preview_body(&body, 1_000).expect("the template is accepted");
    let mut header = header_for(s, preview.note_root, preview.body_root);
    mine(&mut header, false);
    let block = AgcBlock { header, body };
    s.apply_block(&block).expect("the block is accepted");
    block
}

/// Register an award, let it expire, drop its tombstone, register THE SAME identifier again (the city's own key, a later expiry). The node accepts it (the first sync of that row can never succeed, because `C`
/// binds the expiry: Story 9.7), and the supply audit's fold refuses the chain as "not the chain".
fn ea8_chain() -> (AgcChainState<ModelCheck>, Vec<AgcBlock>) {
    let mut s = started(ModelCheck::default());
    arm_all(&mut s);
    let mut blocks: Vec<AgcBlock> = Vec::new();
    let root = |s: &AgcChainState<ModelCheck>| root_now(s);
    let city = NODE_CITIES[0];
    let mut counter = 0u64;
    let mut empty = |s: &mut AgcChainState<ModelCheck>, blocks: &mut Vec<AgcBlock>, pays: Vec<PaymentTransaction>| {
        counter += 1;
        let cb = CoinbaseOutput::new(small(900_000 + counter), tag(900_000 + counter)).expect("canonical pk");
        blocks.push(push(s, AgcBlockBody { coinbase: Some(cb), payments: pays, ..Default::default() }));
    };
    // Up to the block before epoch 1 opens (height 10): the award needs an opened epoch.
    while s.tip_height().unwrap().unwrap() < 10 {
        empty(&mut s, &mut blocks, Vec::new());
    }
    // Epoch 1: a payment funds the city, then the award expires in epoch 1.
    let (code, seed) = (from_u64(0xEA8), from_u64(0xEA8_5EED));
    let (k2, expiry) = (seed, 1u32);
    let k1 = s.hasher.progress_link(&code, expiry, city, &crate::chain_storage::chain_binding::test_genesis(), &k2).unwrap();
    let c = s.hasher.award_commitment(&code, &ed25519_public_of(&k1), expiry, city).unwrap();
    let terms = AwardTerms { code, city, total: COIN_U, schedule: vec![10_000], commitment: c, expiry_epoch: expiry };
    let first = sign_award(terms.clone());
    let r = root(&s);
    let cb = CoinbaseOutput::new(small(901_000), tag(901_000)).expect("canonical pk");
    blocks.push(push(&mut s, AgcBlockBody { coinbase: Some(cb), payments: vec![owing(9_000_001, r, city, 5 * COIN_U as u64)], awards: vec![first], ..Default::default() }));
    // Epoch 3 (height 30): a block that touches the city prunes the expired award to a tombstone and drops it (epoch > expiry), in one block.
    while s.tip_height().unwrap().unwrap() < 29 {
        empty(&mut s, &mut blocks, Vec::new());
    }
    let r = root(&s);
    empty(&mut s, &mut blocks, vec![owing(9_000_002, r, city, COIN_U as u64)]);
    assert!(s.awards().unwrap().get(&c).unwrap().is_none(), "the pruned row is gone from the live table");
    // The same `C` again, under a later expiry (the window: epoch 3, expiry 3), signed by the city's own key.
    let again = sign_award(AwardTerms { expiry_epoch: 3, ..terms });
    let r = root(&s);
    let cb = CoinbaseOutput::new(small(902_000), tag(902_000)).expect("canonical pk");
    blocks.push(push(&mut s, AgcBlockBody { coinbase: Some(cb), payments: vec![owing(9_000_003, r, city, COIN_U as u64)], awards: vec![again], ..Default::default() }));
    (s, blocks)
}

/// ⭐ **EA-8 (medium, FIXED by Story 18.14, D-828): the node accepts an award identifier registered again once its tombstone is dropped, and the supply audit's fold now follows it.** It used to call that
/// "not the chain", so any city key holder could make the pool audit, the pool-total tool and the weekly digest fail on a chain every node accepts.
#[test]
fn story_17_8_ea8_the_audit_accepts_an_award_identifier_registered_again_after_its_tombstone_is_dropped() {
    let (s, blocks) = ea8_chain();
    let pool = audit_note_pool(&s, blocks.iter());
    assert!(pool.is_ok(), "EA-8: the node accepted the chain (tip {}), the note-pool audit refuses it: {:?}", s.tip_height().unwrap().unwrap(), pool.err());
}

/// The chain is not vacuous: the NODE accepts it (the same `C` is in the live table again), the fold accepts it too, and the fold's totals are the node's (S1).
#[test]
fn story_17_8_the_ea8_chain_is_accepted_by_the_node_and_by_the_fold_with_the_nodes_totals() {
    let (s, blocks) = ea8_chain();
    let last = blocks.last().unwrap().body.awards[0].terms.commitment;
    assert!(s.awards().unwrap().get(&last).unwrap().is_some(), "the node holds the re-registered identifier as a live row");
    let totals = audit_note_pool(&s, blocks.iter()).expect("the fold follows the node's rule");
    audit_city_counters(&s, blocks.iter()).expect("the city counters re-add to the node's");
    let tip = s.tip_height().unwrap().unwrap();
    assert_eq!(totals.len() as u64, tip);
    assert_eq!(totals.last().unwrap().generated, s.record(tip).unwrap().unwrap().generated_after, "the fold's minted total is the node's");
}

/// S2, S3 (Story 18.14, DW-1087's weight): a squat on `(other city, C)` and the genuine award sit on ONE chain, both keyed by city, and fold in; the same pair registered again while it is
/// LIVE is refused, naming the height.
#[test]
fn story_17_8_the_audit_keys_awards_by_city_and_c_as_the_node_does() {
    let mut s = started(ModelCheck::default());
    arm_all(&mut s);
    let mut blocks: Vec<AgcBlock> = Vec::new();
    let (genuine_city, squat_city) = (NODE_CITIES[0], NODE_CITIES[1]);
    let mut counter = 0u64;
    let mut empty = |s: &mut AgcChainState<ModelCheck>, blocks: &mut Vec<AgcBlock>| {
        counter += 1;
        let cb = CoinbaseOutput::new(small(910_000 + counter), tag(910_000 + counter)).expect("canonical pk");
        blocks.push(push(s, AgcBlockBody { coinbase: Some(cb), ..Default::default() }));
    };
    while s.tip_height().unwrap().unwrap() < 10 {
        empty(&mut s, &mut blocks);
    }
    let (code, seed) = (from_u64(0x5A7), from_u64(0x5A7_5EED));
    let expiry = 4u32;
    let k1 = s.hasher.progress_link(&code, expiry, genuine_city, &crate::chain_storage::chain_binding::test_genesis(), &seed).unwrap();
    let c = s.hasher.award_commitment(&code, &ed25519_public_of(&k1), expiry, genuine_city).unwrap();
    let terms = AwardTerms { code, city: genuine_city, total: COIN_U, schedule: vec![10_000], commitment: c, expiry_epoch: expiry };
    let squat = sign_award(AwardTerms { city: squat_city, ..terms.clone() });
    let genuine = sign_award(terms);
    let r = root_now(&s);
    let cb = CoinbaseOutput::new(small(911_000), tag(911_000)).expect("canonical pk");
    let pays = vec![owing(9_100_001, r, genuine_city, 5 * COIN_U as u64), owing(9_100_002, r, squat_city, 5 * COIN_U as u64)];
    blocks.push(push(&mut s, AgcBlockBody { coinbase: Some(cb), payments: pays, awards: vec![squat, genuine.clone()], ..Default::default() }));
    assert!(s.awards().unwrap().get_for(genuine_city, &c).unwrap().is_some() && s.awards().unwrap().get_for(squat_city, &c).unwrap().is_some(), "the node holds both rows");
    audit_note_pool(&s, blocks.iter()).expect("S2: both fold in, keyed by city");
    audit_city_counters(&s, blocks.iter()).expect("S2: the counters re-add");

    // S3: the genuine pair again in the next block, while it is live: the fold refuses it, by height.
    let mut again = blocks.last().unwrap().clone();
    again.header.height += 1;
    again.body.payments.clear();
    again.body.awards = vec![genuine];
    let mut fold = crate::chain_storage::agc_state::audit::fold_for_network(s.network());
    for b in &blocks {
        fold.step(b).expect("the chain folds");
    }
    let err = fold.step(&again).expect_err("S3: a live (city, C) registered twice").to_string();
    assert!(err.contains("already registered") && err.contains(&format!("block {}", again.header.height)), "{err}");
}

/// Story 18.14 review (b): a `C` held by TWO cities (a squat on the LOWER city id, the genuine award on the higher), a sync from the genuine `k1` and a release. The fold's totals are the
/// node's (the audit compares the minted total, every coinbase and every release note's `due` with the node's records), and the release advances the genuine (bound) row, never the lowest city's.
#[test]
fn story_17_8_a_c_held_by_two_cities_syncs_and_releases_on_the_genuine_row() {
    let mut s = started(ModelCheck::default());
    arm_all(&mut s);
    s.awards.set_first_release_depth(DEPTH);
    let mut pool = [NODE_CITIES[0], NODE_CITIES[1], NODE_CITIES[2]];
    pool.sort_unstable();
    let (squat_city, genuine_city) = (pool[0], pool[1]);
    let genesis = crate::chain_storage::chain_binding::test_genesis();
    let mut blocks: Vec<AgcBlock> = Vec::new();
    let mut counter = 0u64;
    let mut empty = |s: &mut AgcChainState<ModelCheck>, blocks: &mut Vec<AgcBlock>, stage: Vec<StageAction>| {
        counter += 1;
        let cb = CoinbaseOutput::new(small(920_000 + counter), tag(920_000 + counter)).expect("canonical pk");
        blocks.push(push(s, AgcBlockBody { coinbase: Some(cb), stage_actions: stage, ..Default::default() }));
    };
    while s.tip_height().unwrap().unwrap() < 10 {
        empty(&mut s, &mut blocks, Vec::new());
    }
    let (code, seed) = (from_u64(0x7E1), from_u64(0x7E1_5EED));
    let expiry = 5u32;
    let k2 = seed; // a one-stage schedule: k[2] is the seed, k[1] = link(k[2])
    let k1 = s.hasher.progress_link(&code, expiry, genuine_city, &genesis, &k2).unwrap();
    let c = s.hasher.award_commitment(&code, &ed25519_public_of(&k1), expiry, genuine_city).unwrap();
    let terms = AwardTerms { code, city: genuine_city, total: 2 * COIN_U, schedule: vec![10_000], commitment: c, expiry_epoch: expiry };
    let squat = sign_award(AwardTerms { city: squat_city, total: COIN_U, ..terms.clone() });
    let genuine = sign_award(terms);
    let r = root_now(&s);
    let cb = CoinbaseOutput::new(small(921_000), tag(921_000)).expect("canonical pk");
    let pays = vec![owing(9_200_001, r, genuine_city, 9 * COIN_U as u64), owing(9_200_002, r, squat_city, 9 * COIN_U as u64)];
    blocks.push(push(&mut s, AgcBlockBody { coinbase: Some(cb), payments: pays, awards: vec![squat, genuine], ..Default::default() }));
    // The sync (the genuine `k1`, the intended payee), then the first release once the sync is `DEPTH` blocks deep.
    let sync = crate::blocks::agc_block::signed_sync(&genesis, c, &k1, from_u64(0xA0));
    empty(&mut s, &mut blocks, vec![sync]);
    for _ in 0..=DEPTH {
        empty(&mut s, &mut blocks, Vec::new());
    }
    empty(&mut s, &mut blocks, vec![StageAction::Release { c, k_i: k2, bps: 10_000 }]);
    assert!(blocks.last().unwrap().body.stage_actions.len() == 1, "the node accepted the release");

    let totals = audit_note_pool(&s, blocks.iter()).expect("the fold's minted total, coinbases and release note equal the node's");
    let tip = s.tip_height().unwrap().unwrap();
    assert_eq!(totals.last().unwrap().generated, s.record(tip).unwrap().unwrap().generated_after);
    assert!(!s.record(tip).unwrap().unwrap().public_notes.is_empty(), "the release minted a note");
    let mut fold = crate::chain_storage::agc_state::audit::fold_for_network(s.network());
    for b in &blocks {
        fold.step(b).unwrap();
    }
    let rows = fold.snapshot().awards;
    let row = |city: u32| rows.iter().find(|r| r.c == c && r.city == city).expect("both rows are in the fold");
    assert!(row(genuine_city).bound && !row(squat_city).bound, "the sync bound the genuine row only");
    assert!(row(genuine_city).released > 0, "the release advanced the genuine row");
    assert_eq!(row(squat_city).released, 0, "and never the lowest city's squat");
}

/// Story 18.14 review (a): the expiry boundary. The EA-8 chain registers a `C` with expiry epoch 1 at height 11 (LocalNet epochs are 10 blocks). The same `(city, C)` again at an
/// epoch EQUAL to the expiry is refused; at expiry + 1 it is accepted, matching `drop_tombstones`' `epoch > expiry`.
#[test]
fn story_17_8_the_fold_refuses_a_live_pair_at_its_expiry_epoch_and_accepts_it_one_epoch_later() {
    let (s, blocks) = ea8_chain();
    let bpe = s.blocks_per_epoch();
    let registered = &blocks[10]; // height 11, epoch 1: the first registration, expiry epoch 1
    assert_eq!((registered.header.height, registered.body.awards[0].terms.expiry_epoch), (11, 1));
    let again = |height: u64| {
        let mut b = registered.clone();
        b.header.height = height;
        b.body.payments.clear();
        b
    };
    let fold_to = |through: usize| {
        let mut f = crate::chain_storage::agc_state::audit::fold_for_network(s.network());
        for b in &blocks[..through] {
            f.step(b).unwrap();
        }
        f
    };
    // Height 12 is epoch 1 (== the expiry): refused.
    assert_eq!(phase1_math::epoch_at_height_in(12, bpe), 1);
    let err = fold_to(11).step(&again(12)).expect_err("epoch == expiry: the row is still there").to_string();
    assert!(err.contains("already registered"), "{err}");
    // Height 19 is the last block of epoch 1: still refused. Height 20 is epoch 2 (expiry + 1): accepted.
    assert_eq!(phase1_math::epoch_at_height_in(19, bpe), 1);
    assert!(fold_to(18).step(&again(19)).is_err(), "the last block of the expiry epoch");
    assert_eq!(phase1_math::epoch_at_height_in(20, bpe), 2);
    fold_to(19).step(&again(20)).expect("epoch == expiry + 1: the tombstone is dropped, the pair registers again");
}
