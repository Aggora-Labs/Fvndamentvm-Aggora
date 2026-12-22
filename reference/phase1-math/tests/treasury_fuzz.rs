//! Story 17.7 (D-827 R5, D-828): a stateful treasury fuzzer on the reference model, with a thief among the actors.
//!
//! **What it is.** A seeded generator writes a SCRIPT: 300 blocks (a 30-epoch term at a 10-block epoch) of events from several actors
//! (honest cities, two workers, the Foundation, and a thief who holds ONE city's key and reads every published value). One block step
//! applies a block's batch in the chain's order (awards, stage actions, cancels, then the rest) by calling the model's own functions
//! (`Treasury`, `AwardRegistry`, `rekey::CityKeyRecord`). Invariants are checked after every block. A red invariant is a property that
//! finds a counterexample; it is committed `#[ignore]`d with its finding and the story that fixes it, and the SHRUNK case is printed
//! (and written under `AGC_PROP_RECORD` when set). **No model rule is changed here** (Story 17.7's boundary): where the model lacks a
//! rule an invariant needs, the harness states what it mirrors, and says so below.
//!
//! **What the model cannot express (recorded, not papered over).**
//! * DR-12 (void at the switch, Story 17.13): the model has no registry-level void; the node's rule (`awards.rs` `prune_touched`: every
//!   voided award first, found by its revision index, then every expired one, `(expiry, city, C)` order, `MAX_PRUNE_PER_BLOCK` a block) is
//!   mirrored in `World::sweep`, and a void is `AwardRegistry::cancel`, whose arithmetic is `Treasury::void`'s (`settle_remainder`).
//! * EA-6 (a seal's revision, Story 17.19): the rule lives in the model as `seal_revision_accepted` (exactly `latest + 1`, at most 8), and the node's
//!   `term.rs` calls the same function; `seal_accepts` here is that call.
//! * DR-4's cancel fee and DR-5's `(city, C)` keying: the model's `Treasury::charge_fee` (the capped charge that `mechanisms.md` gives a
//!   cancellation, DW-344) is composed with `AwardRegistry::cancel` here, atomically, as the node's `agc_state` does; the registry keys by
//!   `C` alone as it stands.
//!
//! **Evidence level.** `[CANDIDATE]`. The model is the spec's twin, not the node (Story 17.8 runs the node). A green run is evidence about
//! the generated cases, not proof (I-9). The hash is the crate tests' stand-in sponge (D-60); the signatures are real Ed25519.
//!
//! **Generator.** `proptest` is NOT in the offline cargo cache of the server, and `phase1-math` takes no new dependency for a test it can
//! write itself (D-60), so this is a seeded xorshift generator with a delta-debugging shrinker, like the crate's other deterministic
//! generators. A failing case prints its seed and replays: `AGC_PROP_SEED=<seed> AGC_PROP_CASES=1`.
//!
//! Run: `cargo test --release --test treasury_fuzz -- --test-threads=1` (default, about a second or two);
//! the red rows: `... -- --ignored --test-threads=1`; a long run: `AGC_PROP_CASES=20000 ... long_treasury_fuzz_live -- --ignored`.
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use phase1_math::rekey::{self, CityKeyRecord};
use phase1_math::*;
use std::collections::HashMap;

#[path = "treasury_fuzz/script.rs"]
mod script;
use script::*;

const CANCEL_BYTES: u128 = 250;
const G: [u8; 32] = [0x11; 32];
/// The model's refusal texts the detectors match. `the_detectors_match_the_models_own_refusals` pins both against the model, so a reword
/// fails loudly instead of turning a red row silently green.
const ERR_DUPLICATE_C: &str = "award: duplicate C";
const ERR_CAP_WORD: &str = "commitment cap";

// ───────────────────────────── the stand-ins: hash and signatures ─────────────────────────────
fn toy(inputs: &[[u8; 32]]) -> Result<[u8; 32], ()> {
    let mut out = [0u8; 32];
    for (lane, o) in out.iter_mut().enumerate() {
        let mut h: u64 = 0xcbf29ce484222325 ^ lane as u64;
        for i in inputs.iter().flatten() {
            h = (h ^ *i as u64).wrapping_mul(0x100000001b3);
        }
        *o = (h >> 40) as u8;
    }
    out[0] &= 0x1f;
    Ok(out)
}
struct Ed;
impl SignatureScheme<[u8; 32]> for Ed {
    fn verify(public_key: &[u8; 32], msg: &[u8], signature: &[u8]) -> bool {
        let Ok(key) = VerifyingKey::from_bytes(public_key) else { return false };
        let Ok(sig) = Signature::from_slice(signature) else { return false };
        key.verify_strict(msg, &sig).is_ok()
    }
}
fn public_of(seed: &[u8; 32]) -> [u8; 32] {
    SigningKey::from_bytes(seed).verifying_key().to_bytes()
}
fn sign_sync(seed: &[u8; 32], c: &[u8; 32], payee: &[u8; 32]) -> Vec<u8> {
    SigningKey::from_bytes(seed).sign(&sync_message(&G, c, payee)).to_bytes().to_vec()
}
fn link(code: &[u8; 32], expiry: u32, city: u32, k: &[u8; 32]) -> [u8; 32] {
    progress_link(toy, code, expiry, city, &G, k).unwrap()
}
fn commit(code: &[u8; 32], k1: &[u8; 32], expiry: u32, city: u32) -> [u8; 32] {
    award_commitment(toy, code, &public_of(k1), expiry, city).unwrap()
}
/// `k[1..=n+1]` for `code`: `k[n+1]` is the seed, `k[i-1] = link(k[i])`. `k[0]` is padding so indices read as the spec's.
fn chain(code: [u8; 32], n: usize, seed: [u8; 32], expiry: u32, city: u32) -> Vec<[u8; 32]> {
    let mut k = vec![[0u8; 32]; n + 2];
    k[n + 1] = seed;
    for i in (1..=n).rev() {
        k[i] = link(&code, expiry, city, &k[i + 1]);
    }
    k
}
fn key_bytes(city: u32, revision: u32) -> CityPublicKey {
    let mut k = [0u8; HYBRID_KEY_BYTES];
    k[0] = city as u8;
    k[1..5].copy_from_slice(&revision.to_be_bytes());
    k[31] = 1;
    k[32] = 2; // the SLH-DSA half: any marker, so the two halves differ (Story 23.3)
    k
}
/// The thief holds exactly one key: the stolen city's genesis key. A re-key hands the city a key it does not hold.
fn thief_holds(key: &CityPublicKey) -> bool {
    *key == key_bytes(STOLEN, 0)
}

/// EA-6 (Story 17.19): a seal's revision is accepted when it is exactly `latest + 1` and at most `TERM_SEAL_MAX_REVISIONS`: the model's ONE function,
/// which the node's `term.rs` calls too.
fn seal_accepts(latest: u32, revision: u32) -> bool {
    seal_revision_accepted(latest, revision)
}

/// Story 17.19: the one function's edges, with hand-written answers. The fuzzer judges a seal WITH this function and flags only a skip, and the node's
/// `check_form` refuses a 0 and a ninth before it reaches the function, so only this pins its own cap and its overflow.
#[test]
fn seal_revision_accepted_edges() {
    for (latest, revision, accepted) in [
        (0, 1, true),
        (0, 0, false),
        (0, 2, false),
        (3, 3, false),
        (3, 2, false),
        (3, 5, false),
        (7, 8, true),
        (8, 9, false),
        (u32::MAX, 0, false),
        (u32::MAX, u32::MAX, false),
    ] {
        assert_eq!(seal_revision_accepted(latest, revision), accepted, "latest {latest}, revision {revision}");
    }
}

// ───────────────────────────── invariants, findings, violations ─────────────────────────────
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Inv {
    I1,
    I2,
    I3,
    I4,
    I5Rekey,
    I5Seal,
    I6,
    I7,
    I8,
}
impl Inv {
    fn bit(self) -> u16 {
        1 << (self as u16)
    }
    /// (finding, the story that fixes it, one line)
    fn finding(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Inv::I1 => ("DR-1", "17.12", "a stranger who read the first release binds as payee of a re-approved (code, K1) award"),
            Inv::I2 => ("DR-5", "17.12", "another city's key squats a victim's C, so the genuine award is a duplicate"),
            Inv::I4 => ("DR-4", "17.14", "a rightful holder's cancel of a live award is refused by anything but R-14 (the old bug: the fee counted against the epoch cap)"),
            Inv::I5Seal => ("EA-6", "17.19", "a term seal's revision may jump above latest + 1 (up to 8), so it is never replaceable"),
            Inv::I6 => ("DR-12", "17.13", "a voided award hidden behind a newer, earlier-expiring one frees nothing at the re-key switch"),
            _ => ("live", "-", "a live invariant"),
        }
    }
}
const LIVE: u16 = (1 << Inv::I3 as u16) | (1 << Inv::I5Rekey as u16) | (1 << Inv::I7 as u16) | (1 << Inv::I8 as u16);

#[derive(Debug)]
struct Violation {
    inv: Inv,
    block: usize,
    detail: String,
}

// ───────────────────────────── the world ─────────────────────────────
#[derive(Clone)]
struct Rec {
    c: [u8; 32],
    city: u32,
    /// The key revision in force when it was registered (the void's input).
    reg_rev: u32,
    /// Who the city approved it for (a worker id, or `THIEF`): the only payee `mechanisms.md` lets it pay.
    intended: u8,
    thief_made: bool,
    code: [u8; 32],
    /// Empty for a squat (the thief has no chain behind a C it copied).
    ks: Vec<[u8; 32]>,
    schedule: Vec<u16>,
    expiry: u32,
    next_idx: usize,
    paid: u128,
}

struct World {
    h: u64,
    t: Vec<Treasury>,
    keys: Vec<Option<CityKeyRecord>>,
    reg: AwardRegistry,
    recs: Vec<Rec>,
    owner_of: HashMap<[u8; 32], u32>,
    fees: Vec<u128>,
    /// `(code, k1)` the thief has read from a first release.
    leaked: Vec<([u8; 32], [u8; 32])>,
    seal_latest: u32,
    counter: u32,
    mask: u16,
}

impl World {
    fn new(mask: u16) -> Self {
        World {
            h: 0,
            t: (0..CITIES).map(|_| Treasury::new(ANNUAL_DEPOSIT[0], 0)).collect(),
            keys: vec![None; CITIES as usize],
            reg: AwardRegistry::new(),
            recs: vec![],
            owner_of: HashMap::new(),
            fees: vec![0; CITIES as usize],
            leaked: vec![],
            seal_latest: 0,
            counter: 0,
            mask,
        }
    }
    fn epoch(&self) -> u32 {
        E0 + (self.h / BLOCKS_PER_EPOCH_H) as u32
    }
    fn flag(&self, inv: Inv, detail: String) -> Result<(), Violation> {
        if self.mask & inv.bit() != 0 {
            Err(Violation { inv, block: self.h as usize, detail })
        } else {
            Ok(())
        }
    }
    fn key_in_force(&self, city: u32, e: u32) -> CityPublicKey {
        let base = key_bytes(city, 0);
        self.keys[city as usize].as_ref().map_or(base, |r| r.key_at(e, &base))
    }
    fn revision(&self, city: u32, e: u32) -> u32 {
        rekey::revision_at(self.keys[city as usize].as_ref(), e)
    }
    fn fresh(&mut self) -> ([u8; 32], [u8; 32]) {
        self.counter += 1;
        let mut code = [0x5C; 32];
        code[..4].copy_from_slice(&self.counter.to_be_bytes());
        let mut seed = [0x07; 32];
        seed[..4].copy_from_slice(&self.counter.wrapping_mul(2654435761).to_be_bytes());
        (code, seed)
    }
    fn remaining_cap(&self, city: u32) -> u128 {
        let t = &self.t[city as usize];
        t.epoch_cap.saturating_sub(t.claimed_in_epoch)
    }
    fn live(&self, e: u32) -> Vec<usize> {
        (0..self.recs.len())
            .filter(|&i| self.reg.get(self.recs[i].city, &self.recs[i].c).is_some_and(|a| !a.settled && e <= a.expiry_epoch))
            .collect()
    }

    /// Registers `terms` as `city`'s award; records it on success.
    #[allow(clippy::too_many_arguments)]
    fn register(
        &mut self,
        city: u32,
        code: [u8; 32],
        ks: Vec<[u8; 32]>,
        schedule: Vec<u16>,
        total: u128,
        expiry: u32,
        c: [u8; 32],
        intended: u8,
        thief_made: bool,
        signature_ok: bool,
    ) -> Result<(), &'static str> {
        let e = self.epoch();
        let terms = AwardTerms { code, city, total, schedule: schedule.clone(), commitment: c, expiry_epoch: expiry };
        self.reg.register(&mut self.t[city as usize], &terms, signature_ok, e)?;
        self.owner_of.insert(c, city);
        let reg_rev = self.revision(city, e);
        self.recs.push(Rec { c, city, reg_rev, intended, thief_made, code, ks, schedule, expiry, next_idx: 2, paid: 0 });
        Ok(())
    }

    fn apply_block(&mut self, evs: &[Ev]) -> Result<(), Violation> {
        let e = self.epoch();
        if self.h % BLOCKS_PER_EPOCH_H == 0 {
            for t in &mut self.t {
                t.open_epoch(e).expect("an epoch boundary opens in order");
            }
        }
        let mut ordered: Vec<&Ev> = evs.iter().collect();
        ordered.sort_by_key(|ev| ev.rank()); // stable: the block's order within a kind
        for ev in ordered {
            self.apply(ev)?;
        }
        self.sweep(e);
        self.check(e)?;
        self.h += 1;
        Ok(())
    }

    fn apply(&mut self, ev: &Ev) -> Result<(), Violation> {
        let e = self.epoch();
        match ev {
            Ev::Approve { city, worker, pct, sched, delta, reuse, squat } => {
                let city = u32::from(*city % CITIES);
                let honest: Vec<usize> =
                    (0..self.recs.len()).filter(|&i| !self.recs[i].thief_made && self.recs[i].city == city && !self.recs[i].ks.is_empty()).collect();
                let reused = reuse.and_then(|s| (!honest.is_empty()).then(|| honest[s as usize % honest.len()]));
                let (code, ks, schedule, expiry, intended) = match reused {
                    Some(i) => {
                        // A re-approval of the same work: the social layer re-uses the old tail seed (the MAY that Story 17.12 struck), so the
                        // chain is rebuilt from it under the NEW expiry: every link differs (the hash names the expiry and the city).
                        let o = &self.recs[i];
                        let expiry = o.expiry + 1 + u32::from(*delta % 3);
                        let tail = *o.ks.last().expect("an honest record has a chain");
                        (o.code, chain(o.code, o.schedule.len(), tail, expiry, city), o.schedule.clone(), expiry, o.intended)
                    },
                    None => {
                        let schedule = SCHEDULES[*sched as usize % 3].to_vec();
                        let (code, seed) = self.fresh();
                        (code, chain(code, schedule.len(), seed, e + u32::from(*delta % 7), city), schedule, e + u32::from(*delta % 7), 0xA0 + (*worker % 2))
                    },
                };
                let c = commit(&code, &ks[1], expiry, city);
                let total = (self.remaining_cap(city) * u128::from(*pct) / 100).max(MIN_AWARD_TOTAL);
                if *squat && city != STOLEN {
                    // The thief signs a one-AGC award of its own city that carries the victim's C, and gets it in first (DR-5).
                    let key = self.key_in_force(STOLEN, e);
                    let _ = self.register(STOLEN, [0xEE; 32], vec![], vec![10_000], MIN_AWARD_TOTAL, e + 1, c, THIEF, true, thief_holds(&key));
                }
                match self.register(city, code, ks, schedule, total, expiry, c, intended, false, true) {
                    Err(ERR_DUPLICATE_C) if self.owner_of.get(&c).is_some_and(|&o| o != city) => self.flag(
                        Inv::I2,
                        format!(
                            "city {city}'s genuine award (C={}) is refused as a duplicate: city {} registered that C first",
                            hex4(&c),
                            self.owner_of[&c]
                        ),
                    )?,
                    _ => {},
                }
            },
            Ev::ThiefAward { pct } => {
                let total = (self.remaining_cap(STOLEN) * u128::from(*pct) / 100).max(MIN_AWARD_TOTAL);
                self.thief_award(total, e);
            },
            Ev::ThiefFill => {
                let total = self.remaining_cap(STOLEN);
                if total >= MIN_AWARD_TOTAL {
                    self.thief_award(total, e);
                }
            },
            Ev::Sync { sel, stranger } => self.sync(*sel, *stranger, e)?,
            Ev::Release { sel } => self.release(*sel, e)?,
            Ev::Cancel { sel, newest_thief } => {
                let live = self.live(e);
                let pick = if *newest_thief { live.iter().rev().copied().find(|&i| self.recs[i].thief_made && !self.recs[i].ks.is_empty()) } else { None }
                    .or_else(|| (!live.is_empty()).then(|| live[*sel as usize % live.len()]));
                if let Some(i) = pick {
                    self.cancel(i, e)?;
                }
            },
            Ev::Credit { city, agc } => self.t[usize::from(*city % CITIES)].credit_demurrage(u128::from(*agc) * COIN),
            Ev::Rekey { city, skip } => {
                let city = u32::from(*city % CITIES);
                let latest = self.keys[city as usize].map_or(0, |r| r.latest.revision);
                let rev = match skip % 4 {
                    0 => latest + 1,
                    1 => latest,
                    2 => latest + 2,
                    _ => 0,
                };
                let res = CityKeyRecord::apply(self.keys[city as usize].as_ref(), e, rev, key_bytes(city, rev));
                match res {
                    Ok(n) => {
                        if rev != latest + 1 || n.latest.revision != rev {
                            self.flag(Inv::I5Rekey, format!("re-key of city {city} accepted at revision {rev} with latest {latest}"))?;
                        }
                        self.keys[city as usize] = Some(n);
                    },
                    Err(_) => {
                        if rev == latest + 1 {
                            self.flag(Inv::I5Rekey, format!("re-key of city {city} at the next revision {rev} was refused"))?;
                        }
                    },
                }
            },
            Ev::Seal { rev } => {
                let rev = u32::from(*rev);
                if seal_accepts(self.seal_latest, rev) {
                    if rev != self.seal_latest + 1 {
                        self.flag(
                            Inv::I5Seal,
                            format!("a term seal at revision {rev} is accepted with latest {} (it must be exactly {})", self.seal_latest, self.seal_latest + 1),
                        )?;
                    }
                    self.seal_latest = rev;
                }
            },
        }
        Ok(())
    }

    fn thief_award(&mut self, total: u128, e: u32) {
        let (code, seed) = self.fresh();
        let ks = chain(code, 1, seed, e + 3, STOLEN);
        let c = commit(&code, &ks[1], e + 3, STOLEN);
        let key = self.key_in_force(STOLEN, e);
        let _ = self.register(STOLEN, code, ks, vec![10_000], total, e + 3, c, THIEF, true, thief_holds(&key));
    }

    fn sync(&mut self, sel: u16, stranger: bool, e: u32) -> Result<(), Violation> {
        let unsynced: Vec<usize> = (0..self.recs.len())
            .filter(|&i| {
                let r = &self.recs[i];
                !r.ks.is_empty()
                    && self.reg.get(r.city, &r.c).is_some_and(|a| !a.settled)
                    && self.reg.chain_state(r.city, &r.c).is_some_and(|s| s.payee.is_none())
                    && (!stranger || !r.thief_made)
            })
            .collect();
        if unsynced.is_empty() {
            return Ok(());
        }
        // A worker syncs the award its event picks. The thief tries every unsynced award from the picked one on, and binds the first it
        // holds a `k1` for (it signs only a sync that the commitment check passes, so a miss costs a hash).
        let start = sel as usize % unsynced.len();
        for step in 0..if stranger { unsynced.len() } else { 1 } {
            let i = unsynced[(start + step) % unsynced.len()];
            let (c, code, expiry, intended, city) = {
                let r = &self.recs[i];
                (r.c, r.code, r.expiry, r.intended, r.city)
            };
            let (k1, payee) = if stranger {
                let Some(&(_, k1)) = self.leaked.iter().rev().find(|(lc, k1)| *lc == code && commit(&code, k1, expiry, city) == c) else { continue };
                (k1, [THIEF; 32])
            } else {
                (self.recs[i].ks[1], [intended; 32])
            };
            let sig = sign_sync(&k1, &c, &payee);
            if self.reg.sync::<(), Ed>(toy, city, &c, &public_of(&k1), payee, &sig, e, self.h, &G).is_ok() {
                if payee[0] != intended {
                    self.flag(
                        Inv::I1,
                        format!("the thief bound itself as payee of award C={} (approved for {intended:#x}) with a k1 it read from an earlier first release", hex4(&c)),
                    )?;
                }
                break;
            }
        }
        Ok(())
    }

    fn release(&mut self, sel: u16, e: u32) -> Result<(), Violation> {
        let ready: Vec<usize> = (0..self.recs.len())
            .filter(|&i| {
                let r = &self.recs[i];
                !r.ks.is_empty()
                    && r.next_idx <= r.schedule.len() + 1
                    && self.reg.get(r.city, &r.c).is_some_and(|a| !a.settled)
                    && self.reg.chain_state(r.city, &r.c).is_some_and(|s| s.payee.is_some())
            })
            .collect();
        if ready.is_empty() {
            return Ok(());
        }
        let i = ready[sel as usize % ready.len()];
        let (c, city, code, k, bps, intended, first, rexp) = {
            let r = &self.recs[i];
            (r.c, r.city, r.code, r.ks[r.next_idx], r.schedule[r.next_idx - 2], r.intended, r.next_idx == 2, r.expiry)
        };
        let due_before = self.t[city as usize].encumbered_live();
        let Ok((payee, due)) = self.reg.release(toy, public_of, &mut self.t[city as usize], city, &c, &k, bps, e, self.h, DEPTH, &G) else { return Ok(()) };
        if due > due_before {
            self.flag(Inv::I3, format!("a release paid {due}, more than the {due_before} the city had set aside"))?;
        }
        let r = &mut self.recs[i];
        r.next_idx += 1;
        r.paid += due;
        if first {
            // The first release publishes `k2`, and `k1 = H(code, k2)`: every reader of the chain has it now.
            self.leaked.push((code, link(&code, rexp, city, &k)));
        }
        if payee[0] != intended {
            self.flag(Inv::I1, format!("award C={} (approved for {intended:#x}) paid {due} to {:#x}", hex4(&c), payee[0]))?;
        }
        Ok(())
    }

    /// The rightful holder's cancel: the award is cancelled FIRST (its remainder returns to `available`), then the fee is charged OUTSIDE the epoch
    /// cap (`charge_fee_uncapped`, D-829, Story 17.14; R-14 still bounds it), as the node's `cancel_paying` does; atomic. Story 17.13 (DW-1216): any
    /// refusal of a rightful cancel (a live, unexpired award the key in force signed) other than R-14 is a finding (I4), not only the cap's old text.
    fn cancel(&mut self, i: usize, e: u32) -> Result<(), Violation> {
        let (c, city, code, reg_rev) = {
            let r = &self.recs[i];
            (r.c, r.city, r.code, r.reg_rev)
        };
        let fee = FEE_PRICE_PER_BYTE * CANCEL_BYTES;
        let in_force = self.revision(city, e);
        // The holder of the key in force signs it; an award a re-key voided is the old key's, so that key is not the rightful holder of it.
        let (expiry, settled) = self.reg.get(city, &c).map_or((0, true), |a| (a.expiry_epoch, a.settled));
        let rightful = !(in_force > 0 && rekey::voided(reg_rev, in_force)) && e <= expiry && !settled;
        let mut t2 = self.t[city as usize].clone();
        let res = self.reg.cancel(&mut t2, &CancelTerms { code, city, commitment: c }, true, e).and_then(|_| t2.charge_fee_uncapped(fee, e));
        match res {
            Ok(_) => {
                self.t[city as usize] = t2;
                self.fees[city as usize] += fee;
            },
            Err(msg) if rightful && !msg.contains("R-14") => self.flag(
                Inv::I4,
                format!(
                    "the rightful holder of city {city} cannot cancel live award C={}: {msg} (cap {}, claimed {}); only R-14 may refuse a cancel",
                    hex4(&c),
                    self.t[city as usize].epoch_cap,
                    self.t[city as usize].claimed_in_epoch
                ),
            )?,
            Err(_) => {},
        }
        Ok(())
    }

    /// The node's lazy prune (`awards.rs` `prune_touched`, Story 17.13), mirrored for every city each block: first every award a re-key in force
    /// VOIDS (found through the node's revision index, so whatever its place in the stream), then every expired award, each group in
    /// `(expiry, city, C)` order, at most `MAX_PRUNE_PER_BLOCK` in all. A voided award that has not expired is a void (`cancel`, `Treasury::void`'s
    /// arithmetic); an expired one, voided or not, is a `prune` (`expire`), as the node does.
    fn sweep(&mut self, e: u32) {
        let mut voided: Vec<(u32, u32, [u8; 32])> = vec![];
        let mut expired: Vec<(u32, u32, [u8; 32])> = vec![];
        for r in &self.recs {
            if !self.reg.get(r.city, &r.c).is_some_and(|a| !a.settled) {
                continue;
            }
            let in_force = self.revision(r.city, e);
            if in_force > 0 && rekey::voided(r.reg_rev, in_force) {
                voided.push((r.expiry, r.city, r.c));
            } else if e > r.expiry {
                expired.push((r.expiry, r.city, r.c));
            }
        }
        voided.sort();
        expired.sort();
        for (expiry, city, c) in voided.into_iter().chain(expired).take(MAX_PRUNE_PER_BLOCK) {
            let code = self.recs.iter().find(|r| r.city == city && r.c == c).expect("a swept award has a record").code;
            let done = if e > expiry {
                self.reg.prune(&mut self.t[city as usize], city, &c, e).is_ok()
            } else {
                self.reg.cancel(&mut self.t[city as usize], &CancelTerms { code, city, commitment: c }, true, e).is_ok()
            };
            assert!(done, "sweep: the model refused to remove city {city}'s award C={}", hex4(&c));
        }
    }

    fn check(&self, e: u32) -> Result<(), Violation> {
        for city in 0..u32::from(CITIES) {
            let t = &self.t[city as usize];
            // I3: R-14 and the epoch cap.
            if t.try_available(e).is_err() {
                self.flag(Inv::I3, format!("city {city}: outflow + encumbered exceeds inflow (R-14)"))?;
            }
            if t.claimed_in_epoch > t.epoch_cap {
                self.flag(Inv::I3, format!("city {city}: claimed {} exceeds the epoch cap {}", t.claimed_in_epoch, t.epoch_cap))?;
            }
            if let Some(why) = t.entitlement_violation(e) {
                self.flag(Inv::I3, format!("city {city}: {why}"))?;
            }
            // I7: the counters equal the sum over live awards, and every coin out is a release or a fee.
            let mine = self.recs.iter().filter(|r| r.city == city);
            let live: u128 = mine.clone().filter_map(|r| self.reg.get(r.city, &r.c)).filter(|a| !a.settled).map(|a| a.encumbered.checked_sub(a.released).expect("released exceeds encumbered: the award is broken")).sum();
            if t.encumbered_live() != live {
                self.flag(Inv::I7, format!("city {city}: encumbered_live {} != the live awards' remainders {live}", t.encumbered_live()))?;
            }
            let paid: u128 = mine.map(|r| r.paid).sum::<u128>() + self.fees[city as usize];
            if t.outflow != paid {
                self.flag(Inv::I7, format!("city {city}: outflow {} != releases and fees {paid}", t.outflow))?;
            }
        }
        // I6: no award a re-key voided is still holding its remainder once the sweep of this block has run.
        for r in &self.recs {
            let Some(a) = self.reg.get(r.city, &r.c) else { continue };
            let in_force = self.revision(r.city, e);
            if !a.settled && rekey::voided(r.reg_rev, in_force) {
                self.flag(
                    Inv::I6,
                    format!(
                        "city {}: award C={} (registered under revision {}, expiry {}) is voided by revision {in_force} but still holds {}",
                        r.city,
                        hex4(&r.c),
                        r.reg_rev,
                        r.expiry,
                        a.encumbered.checked_sub(a.released).expect("released exceeds encumbered: the award is broken")
                    ),
                )?;
            }
        }
        Ok(())
    }

    fn fingerprint(&self) -> String {
        let mut s = String::new();
        for (i, t) in self.t.iter().enumerate() {
            s += &format!(
                "T{i}{:?}\n",
                (t.outflow, t.minted, t.encumbered_total, t.disencumbered_total, t.claimed_in_epoch, t.epoch_cap, t.cap_epoch, t.demurrage_in)
            );
        }
        for r in &self.recs {
            s += &format!(
                "R{:?}{:?}{:?}{}\n",
                r.c,
                self.reg.get(r.city, &r.c).map(|a| (a.released, a.progress_bps, a.settled, a.encumbered)),
                self.reg.chain_state(r.city, &r.c).map(|c| (c.payee, c.linked, c.sync_height)),
                r.next_idx
            );
        }
        s + &format!("{} {:?} {:?} {}", self.reg.tombstone_count(), self.fees, self.keys, self.seal_latest)
    }
}

fn hex4(c: &[u8; 32]) -> String {
    c.iter().take(4).map(|b| format!("{b:02x}")).collect()
}

// ───────────────────────────── running a script ─────────────────────────────
fn replay(s: &Script, upto: usize, mask: u16) -> Result<World, Violation> {
    let mut w = World::new(mask);
    for b in &s.blocks[..upto] {
        w.apply_block(&b.evs)?;
    }
    Ok(w)
}

fn run(s: &Script, mask: u16) -> Result<(), Violation> {
    let mut w = World::new(mask);
    for (i, b) in s.blocks.iter().enumerate() {
        w.apply_block(&b.evs)?;
        if b.reorg > 0 && mask & Inv::I8.bit() != 0 {
            let d = (b.reorg as usize).min(i + 1);
            let base = i + 1 - d;
            // The fork: the same prefix, then the rewound blocks with their events in the other order. Every invariant runs on it too.
            let mut fork = replay(s, base, mask)?;
            for blk in &s.blocks[base..=i] {
                let rev: Vec<Ev> = blk.evs.iter().rev().cloned().collect();
                fork.apply_block(&rev)?;
            }
            // The reorg back: the prefix and the same blocks again must give the very state the node already held.
            let mut again = replay(s, base, mask)?;
            for blk in &s.blocks[base..=i] {
                again.apply_block(&blk.evs)?;
            }
            if again.fingerprint() != w.fingerprint() {
                return Err(Violation { inv: Inv::I8, block: i, detail: format!("a reorg of {d} blocks and a replay of the same blocks gave a different state") });
            }
        }
    }
    Ok(())
}

// ───────────────────────────── shrinking ─────────────────────────────

fn shrink(s: &Script, inv: Inv) -> (Script, Violation) {
    let mask = inv.bit();
    let bad = |s: &Script| run(s, mask).err().filter(|v| v.inv == inv);
    let first = bad(s).expect("shrink is called on a failing script");
    let mut len = first.block + 1;
    let mut reorgs: Vec<u8> = s.blocks.iter().map(|b| b.reorg).collect();
    if inv != Inv::I8 {
        reorgs.iter_mut().for_each(|r| *r = 0);
    }
    let mut flat: Vec<(usize, Ev)> = flatten(s).into_iter().filter(|(i, _)| *i < len).collect();
    let mut chunk = flat.len().next_power_of_two() / 2;
    while chunk >= 1 {
        let mut i = 0;
        while i < flat.len() {
            let end = (i + chunk).min(flat.len());
            let mut cand = flat.clone();
            cand.drain(i..end);
            if bad(&rebuild(len, &reorgs, &cand)).is_some() {
                flat = cand;
            } else {
                i += chunk;
            }
        }
        chunk /= 2;
    }
    let out = rebuild(len, &reorgs, &flat);
    let v = bad(&out).expect("the shrunk script still fails");
    len = v.block + 1;
    (Script { blocks: out.blocks.into_iter().take(len).collect() }, v)
}



fn assert_no_counterexample(inv: Inv, default_cases: u64) {
    let (finding, story, line) = inv.finding();
    for seed in seed_range(default_cases) {
        let script = gen_script(seed);
        if run(&script, inv.bit()).is_err() {
            let (small, v) = shrink(&script, inv);
            let report = format!(
                "{finding} ({line}); fixed by Story {story}.\nseed {seed} (replay: AGC_PROP_SEED={seed} AGC_PROP_CASES=1); invariant {inv:?} fails at block {}.\n{}\nshrunk case ({} events):\n{}",
                v.block,
                v.detail,
                flatten(&small).len(),
                describe(&small)
            );
            match std::env::var("AGC_PROP_RECORD") {
                Ok(dir) => {
                    std::fs::create_dir_all(&dir).expect("AGC_PROP_RECORD: cannot create the directory");
                    std::fs::write(format!("{dir}/{finding}-shrunk.txt"), &report).expect("AGC_PROP_RECORD: cannot write the shrunk case");
                    panic!("{report}\n(shrunk case written to {dir}/{finding}-shrunk.txt)");
                },
                Err(_) => panic!("{report}\n(AGC_PROP_RECORD is unset: nothing was written; set it to a directory to record the shrunk case)"),
            }
        }
    }
}

/// I3, I7, I8 and the re-key half of I5, after every block, on the default corpus (the budget: a second or two of CPU).
#[test]
fn treasury_fuzz_live_invariants() {
    let range = seed_range(DEFAULT_CASES);
    let (seed0, cases) = (range.start, range.end - range.start);
    let started = std::time::Instant::now();
    let (mut events, mut thief_awards) = (0usize, 0usize);
    for seed in range {
        let script = gen_script(seed);
        events += flatten(&script).len();
        if let Err(v) = run(&script, LIVE) {
            let (small, v2) = shrink(&script, v.inv);
            panic!("live invariant {:?} broken: {}\nseed {seed}; shrunk (block {}):\n{}", v2.inv, v2.detail, v2.block, describe(&small));
        }
        thief_awards += flatten(&script).iter().filter(|(_, e)| matches!(e, Ev::ThiefAward { .. } | Ev::ThiefFill)).count();
    }
    eprintln!(
        "treasury_fuzz: {cases} seeds from {seed0:#x}, {BLOCKS} blocks each, {events} events ({thief_awards} thief awards), {:.2?}",
        started.elapsed()
    );
}

/// The night tier's run (Story 16.34): `AGC_PROP_CASES` seeds (this test's default is 5,000; the recorded runs set 2,000 and 20,000 explicitly)
/// from `AGC_PROP_SEED` (default `SEED0`).
#[test]
#[ignore = "long run for the night tier: AGC_PROP_CASES / AGC_PROP_SEED"]
fn long_treasury_fuzz_live() {
    for seed in seed_range(5_000) {
        let script = gen_script(seed);
        if let Err(v) = run(&script, LIVE) {
            let (small, v2) = shrink(&script, v.inv);
            panic!("live invariant {:?} broken: {}\nseed {seed}; shrunk (block {}):\n{}", v2.inv, v2.detail, v2.block, describe(&small));
        }
    }
}

#[test]
fn the_generator_is_deterministic_and_replays_a_seed() {
    let (a, b) = (gen_script(SEED0), gen_script(SEED0));
    assert_eq!(format!("{:?}", a.blocks), format!("{:?}", b.blocks));
    assert_eq!(a.blocks.len(), BLOCKS);
    assert!(run(&a, LIVE).is_ok());
}

/// The model's re-key rule (the live half of I5) refuses a skipped revision and accepts the next one; the harness's I5 check rests on it.
#[test]
fn the_re_key_half_of_i5_judges_a_skipped_revision() {
    assert!(rekey::CityKeyRecord::apply(None, 5, 2, key_bytes(0, 2)).is_err());
    assert!(rekey::CityKeyRecord::apply(None, 5, 1, key_bytes(0, 1)).is_ok());
}

#[test]
fn dr1_no_payee_but_the_one_bound_by_the_holder_of_k1() {
    assert_no_counterexample(Inv::I1, RED_CASES);
}

#[test]
fn dr5_an_award_identifier_is_not_takeable_by_another_citys_key() {
    assert_no_counterexample(Inv::I2, RED_CASES);
}

#[test]
fn dr4_a_rightful_holder_can_always_cancel() {
    assert_no_counterexample(Inv::I4, RED_CASES);
}

#[test]
fn ea6_a_seals_revision_is_exactly_the_next_one() {
    assert_no_counterexample(Inv::I5Seal, RED_CASES);
}

#[test]
fn dr12_a_re_key_switch_returns_every_voided_remainder_in_that_block() {
    assert_no_counterexample(Inv::I6, RED_CASES);
}



/// **DR-21 (Story 17.13, the room's choice (b)): the epoch's cap snapshot is taken BEFORE any lazy prune.** An award that has expired and nobody has
/// pruned still counts as encumbered when the next epoch opens, so it shrinks that epoch's cap; pruning it afterwards frees `available` but does NOT
/// recompute the frozen `epoch_cap`. (`mechanisms.md` §5 items 5 and 10 say so.) The node does the same: a touched city's epoch opens in `prepare`, ahead of the prune.
#[test]
fn dr21_the_cap_snapshot_is_taken_before_the_lazy_prune() {
    let mut t = Treasury::new(ANNUAL_DEPOSIT[0], 0);
    t.open_epoch(E0).unwrap();
    let mut reg = AwardRegistry::new();
    let total = t.epoch_cap;
    let terms = AwardTerms { code: [1; 32], city: 0, total, schedule: vec![10_000], commitment: [2; 32], expiry_epoch: E0 };
    reg.register(&mut t, &terms, true, E0).unwrap();
    let later = E0 + 2;
    let before_prune = t.try_available(later).unwrap();
    t.open_epoch(later).unwrap();
    assert_eq!(t.epoch_cap, before_prune / 10, "the snapshot counts the expired, unpruned award as still encumbered");
    reg.prune(&mut t, 0, &[2; 32], later).unwrap();
    let after_prune = t.try_available(later).unwrap();
    assert_eq!(after_prune, before_prune + total, "the prune frees the remainder");
    assert_eq!(t.epoch_cap, before_prune / 10, "the frozen cap is not recomputed by the prune");
    assert!(after_prune / 10 > t.epoch_cap, "so the snapshot is smaller than the cap a snapshot after the prune would give");
}

/// The live invariants are not vacuous: a corrupted counter is seen, and the default corpus drives every part of the machinery
/// (releases, settlements, prunes, cancels paying a fee, re-keys, a first release read by the thief).
#[test]
fn the_harness_has_teeth_and_the_corpus_exercises_the_machinery() {
    let (mut paid, mut settled, mut pruned, mut fees, mut rekeyed, mut leaked, mut cancelled) = (0u128, 0, 0, 0u128, 0, 0, 0);
    for seed in SEED0..SEED0 + DEFAULT_CASES {
        let s = gen_script(seed);
        let mut w = World::new(LIVE);
        for b in &s.blocks {
            w.apply_block(&b.evs).unwrap();
        }
        paid += w.recs.iter().map(|r| r.paid).sum::<u128>();
        settled += w.recs.iter().filter(|r| w.reg.get(r.city, &r.c).is_some_and(|a| a.settled)).count();
        pruned += w.reg.tombstone_count();
        fees += w.fees.iter().sum::<u128>();
        rekeyed += w.keys.iter().flatten().count();
        leaked += w.leaked.len();
        cancelled += w.recs.iter().filter(|r| w.reg.get(r.city, &r.c).is_some_and(|a| a.settled && a.released < a.total)).count();
        let e = w.epoch() - 1;
        // Corrupt each counter in turn: the invariants must see it.
        let mut bad = World::new(LIVE);
        for b in &s.blocks {
            bad.apply_block(&b.evs).unwrap();
        }
        bad.fees[0] += 1;
        assert!(matches!(bad.check(e), Err(Violation { inv: Inv::I7, .. })), "a miscounted fee must break I7");
        bad.fees[0] -= 1;
        bad.t[1].claimed_in_epoch = bad.t[1].epoch_cap + 1;
        assert!(matches!(bad.check(e), Err(Violation { inv: Inv::I3, .. })), "a claim past the cap must break I3");
    }
    assert!(paid > 0 && settled > 0 && pruned > 0 && fees > 0 && rekeyed > 0 && leaked > 0 && cancelled > 0, "{paid} {settled} {pruned} {fees} {rekeyed} {leaked} {cancelled}");
    eprintln!("exercised: paid {paid}, settled {settled}, tombstones {pruned}, cancel fees {fees}, re-keyed cities {rekeyed}, first releases read {leaked}, cancelled {cancelled}");
}

/// The detectors match the model's refusal TEXTS (DR-5's "duplicate C", DR-4's "commitment cap"). Produce each refusal from the model itself and
/// assert the text, so a reword fails here and not by turning a red row silently green.
#[test]
fn the_detectors_match_the_models_own_refusals() {
    let mut t = Treasury::new(ANNUAL_DEPOSIT[0], 0);
    t.open_epoch(E0).unwrap();
    let mut reg = AwardRegistry::new();
    let terms = AwardTerms { code: [1; 32], city: 0, total: MIN_AWARD_TOTAL, schedule: vec![10_000], commitment: [2; 32], expiry_epoch: E0 + 1 };
    reg.register(&mut t, &terms, true, E0).unwrap();
    assert_eq!(reg.register(&mut t, &terms, true, E0), Err(ERR_DUPLICATE_C));
    let cap = t.epoch_cap - t.claimed_in_epoch;
    t.encumber(cap, E0).unwrap();
    let msg = t.charge_fee(FEE_PRICE_PER_BYTE * CANCEL_BYTES, E0).unwrap_err();
    assert!(msg.contains(ERR_CAP_WORD), "the cap refusal now reads {msg:?}");
}
