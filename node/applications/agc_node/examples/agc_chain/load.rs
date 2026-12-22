// Copyright 2026. The AggoraCoin Project
//
// Story 4.8 (T3): **the load generator's logic**, kept in a module (not in `agc_load.rs`) so the `#[ignore]`d in-process test of `agc_payment_e2e.rs` includes the same
// code the example runs. Test tooling, never shipped; localnet only; every payment is a REAL pair-key PLONK payment (751 B, or 1,551 B for a first payment to a recipient; Story 24.7a) built by the wallet through the pinned prover (no stand-in).
//
// ONE scan of the chain gives every note and its path (`candidates`); `build_stock` then builds N payments from N DISTINCT notes (a payment spends one note and pays two
// outputs, to the generating wallet itself, so each mined payment nets one more note for the next generation).
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Mutex,
    },
    time::Instant,
};

use serde::{Deserialize, Serialize};
use wallet::{
    hash::Hasher,
    keys::Keys,
    pair::PairAddress,
    pair_state::Payer,
    note::Note,
    plonk::prover::PinnedProver,
    send::{build_payment, Membership},
    store::{SentRecord, Store},
    submit,
};

use super::{hex, Mirror};
use wallet::hash::Field;

/// A note with the path that proves it is in the tree the stock is built against.
pub struct Prepared {
    pub note: Note,
    pub membership: Membership,
}

/// **The distinct unspent, mature notes the wallet holds**, each with its path. Sources: the wallet's own store (what its scan of a live node found: payments' outputs
/// and coinbases alike, each with a leaf index) and, when `mirror` is given, the coinbases of the kept chain; a note whose nullifier the store records as spent, or that a
/// payment of the kept chain spent, is left out; a release note (a wallet's award key) is never offered (the wallet's own rule). Paths come from the mirror's tree when given
/// (checked against every block's `note_root` by `read_chain`), else from the store's own tree (`Store::membership`, checked against the node's root by the scan).
pub fn candidates(h: &mut Hasher, keys: &Keys, store: &Store, mirror: Option<&Mirror>, epoch_len: u64, maturity: u64, tip_height: u64) -> Result<Vec<Prepared>, String> {
    let exclude = store.award_pks().map_err(|e| e.to_string())?;
    let mut notes: Vec<Note> = store.notes().map_err(|e| e.to_string())?.into_iter().filter(|n| n.leaf_index.is_some()).collect();
    if let Some(m) = mirror {
        notes.extend(super::spendable_notes(h, m, keys.address().pk, tip_height, epoch_len, maturity)?);
    }
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for n in notes {
        if exclude.contains(&n.pk) || !seen.insert(n.commitment) {
            continue;
        }
        let nf = n.nullifier(h, keys.spend_key()).map_err(|e| e.to_string())?;
        if store.spent_nullifiers().contains(&hex(&nf)) || mirror.is_some_and(|m| m.spent.contains(&nf)) {
            continue;
        }
        let index = n.leaf_index.ok_or("a note without a leaf index")?;
        let membership = match mirror {
            Some(m) => m.tree.membership(index)?,
            None => store.membership(h, index).map_err(|e| format!("note at leaf {index}: {e} (scan the node first: `agc_load scan`)"))?,
        };
        out.push(Prepared { note: n, membership });
    }
    Ok(out)
}

/// What a chain source says of one nullifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnChain {
    Unseen,
    /// In the node's pool: a second payment of it would conflict, so it is not offered either.
    Pending,
    /// Spent in a block.
    Spent,
}

/// **DW-1034: where the chain says a nullifier is.** `agc_load` implements it over the node's payment-status route (the wallet's own scan cannot see spends) and a set
/// of nullifiers read from the kept blocks implements it too.
pub trait ChainNullifiers {
    fn nullifier(&self, nf: &Field) -> Result<OnChain, String>;
}

impl ChainNullifiers for std::collections::HashSet<Field> {
    fn nullifier(&self, nf: &Field) -> Result<OnChain, String> {
        Ok(if self.contains(nf) { OnChain::Spent } else { OnChain::Unseen })
    }
}

/// What [`drop_spent_on_chain`] left out.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Dropped {
    /// The nullifiers the chain holds spent (the caller records them in the wallet: it has learned them).
    pub spent: Vec<Field>,
    pub pending: usize,
}

/// **DW-1034: never offer a note the chain has already spent** (or holds pending). Asks `chain` about the nullifier of each candidate and drops the spent and pending ones,
/// so a stock built straight after another is mined cannot re-pick the previous stock's inputs, whether or not `agc_pay confirm` ran.
pub fn drop_spent_on_chain(h: &mut Hasher, keys: &Keys, cands: Vec<Prepared>, chain: &dyn ChainNullifiers) -> Result<(Vec<Prepared>, Dropped), String> {
    let mut kept = Vec::with_capacity(cands.len());
    let mut dropped = Dropped::default();
    for c in cands {
        let nf = c.note.nullifier(h, keys.spend_key()).map_err(|e| e.to_string())?;
        match chain.nullifier(&nf)? {
            OnChain::Unseen => kept.push(c),
            OnChain::Pending => dropped.pending += 1,
            OnChain::Spent => dropped.spent.push(nf),
        }
    }
    Ok((kept, dropped))
}

/// DW-1035: the smallest payment a stock output is worth making, in atoms (0.001 AGC). A note that cannot fund even this is dust to the next stock.
pub const MIN_RESPEND_PAYMENT: u64 = 1_000_000;

/// **DW-1035: what a note must hold to be spent for `amount`**, by the wallet's own rule (`send::select_inner`): `amount + owed(note, age) + fee`, with `owed` from the
/// frozen k-table (`phase1_math::owed`, integer, flooring) and `fee = send::fee_for_size(pair_pay::WIRE_LEN_FIRST)` (1,551 B at `FEE_PRICE_PER_BYTE`: this tool makes only FIRST payments, a fresh payer for each, Story 24.7a). `owed` grows with the
/// note, so the least note is found by iterating `v = amount + fee` up until `v - owed(v) >= amount + fee`.
pub fn min_note_to_spend(table: &phase1_math::KTable, amount: u64, age: u32) -> u128 {
    let fee = u128::from(wallet::send::fee_for_size(wallet::pair_pay::WIRE_LEN_FIRST));
    let need = u128::from(amount) + fee;
    let mut v = need;
    loop {
        let short = need.saturating_sub(v - phase1_math::owed(v, table.k(age)));
        if short == 0 {
            return v;
        }
        v += short;
    }
}

/// **DW-1035: can `note` be spent in `epoch` as this stock's payment, and do the outputs it leaves stay re-spendable?** `Err` names the numbers. A payment of
/// `amount` leaves `amount` to the recipient (the wallet) and `note - amount - owed - fee` as change; each must be at least [`min_note_to_spend`]`(MIN_RESPEND_PAYMENT, 1)`
/// (a note one epoch old), or the next stock cannot be built from this one's outputs (the 10,000,000-atom outputs of Story 4.8's first points could not).
pub fn check_note_for_amount(table: &phase1_math::KTable, note: &Note, epoch: u32, amount: u64) -> Result<(), String> {
    let age = epoch.checked_sub(note.stamp).ok_or_else(|| format!("a note stamped {} is from after epoch {epoch}", note.stamp))?;
    if age > wallet::send::MAX_AGE {
        return Err(format!("a note of age {age} is too old to spend"));
    }
    let fee = u128::from(wallet::send::fee_for_size(wallet::pair_pay::WIRE_LEN_FIRST));
    let owed = phase1_math::owed(u128::from(note.amount), table.k(age));
    let need = u128::from(amount) + owed + fee;
    if u128::from(note.amount) < need {
        return Err(format!(
            "a note of {} atoms cannot pay {amount} (it needs {need} = amount + owed {owed} at age {age} + fee {fee}; at age 1 the least note is {} atoms)",
            note.amount,
            min_note_to_spend(table, amount, 1)
        ));
    }
    let floor = min_note_to_spend(table, MIN_RESPEND_PAYMENT, 1);
    let change = u128::from(note.amount) - need;
    for (what, out) in [("the payment's own output", u128::from(amount)), ("its change", change)] {
        if out < floor {
            return Err(format!(
                "{what} would be {out} atoms, below the {floor} a later stock needs to re-spend it ({MIN_RESPEND_PAYMENT} + owed at age 1 + fee {fee}); \
                 pay at least {} from a note of at least {} atoms",
                floor,
                u128::from(floor) + u128::from(floor) + owed + fee
            ));
        }
    }
    Ok(())
}

/// The amount a payment of this note pays under `amount`.
pub fn amount_for(note: &Note, amount: Amount) -> u64 {
    match amount {
        Amount::Fixed(a) => a,
        Amount::HalfOfNote => note.amount / 2,
    }
}

/// How much each payment pays its recipient (the wallet itself).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Amount {
    Fixed(u64),
    /// Half of the note spent (the fan-out: two outputs of about equal value).
    HalfOfNote,
}

#[derive(Clone, Debug)]
pub struct StockSpec {
    pub payments: usize,
    pub amount: Amount,
    pub city: u32,
    pub epoch: u32,
    pub threads: usize,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct StockEntry {
    pub file: PathBuf,
    pub nullifier: String,
    pub wire_bytes: usize,
    pub prove_ms: u64,
    pub note_amount: u64,
    /// Story 21.26a: what the generating wallet's store records of this payment (`agc_load` saves it before it writes the index). It holds the output's
    /// opening, so it is never serialised into the index, which is a plain file; an index read back holds none.
    #[serde(skip)]
    pub sent: Option<SentRecord>,
}

/// The facts of a built stock: what it needs of the chain to be offered, and the proving figures.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct StockIndex {
    /// The tip the payments were built against (the root they cite is this tip's).
    pub tip_height: u64,
    pub tip_hash: String,
    /// The epoch every payment claims (a payment must claim the epoch of the block that mines it).
    pub epoch: u32,
    pub epoch_len: u64,
    /// `ROOT_WINDOW_LEN`, read from the node's constant when built.
    pub root_window_len: u64,
    pub threads: usize,
    pub wall_ms: u64,
    pub payments: Vec<StockEntry>,
}

impl StockIndex {
    /// The last tip height at which the cited root is still in the node's window (conservative by none: the root of height `h` is in the window while the tip is at most
    /// `h + ROOT_WINDOW_LEN - 1`).
    pub fn last_valid_tip(&self) -> u64 {
        self.tip_height + self.root_window_len - 1
    }

    /// The first and last height a block carrying these payments may have (the claimed epoch's blocks, and the root window).
    pub fn valid_block_heights(&self) -> (u64, u64) {
        let (first_of_epoch, last_of_epoch) = (u64::from(self.epoch) * self.epoch_len, (u64::from(self.epoch) + 1) * self.epoch_len - 1);
        (first_of_epoch.max(self.tip_height + 1), last_of_epoch.min(self.last_valid_tip() + 1))
    }
}

/// **A stock past its window is refused BEFORE it is offered, by name** (a node would refuse each payment one by one, and a harness must not read that as a finding about the
/// node): the next block (`current_tip + 1`) must be in the claimed epoch and the cited root must still be in the root window.
pub fn check_fresh(index: &StockIndex, current_tip: u64) -> Result<(), String> {
    let next = current_tip + 1;
    let (first, last) = index.valid_block_heights();
    if current_tip > index.last_valid_tip() {
        return Err(format!(
            "stale stock: built at tip {} ({} blocks of root window), the tip is now {current_tip}; its root left the window at tip {} (rebuild it)",
            index.tip_height,
            index.root_window_len,
            index.last_valid_tip() + 1
        ));
    }
    if next < first || next > last {
        return Err(format!(
            "stale stock: it claims epoch {} (blocks {}..={}), the next block is {next}, past what these payments can be mined in (rebuild it for the epoch)",
            index.epoch,
            u64::from(index.epoch) * index.epoch_len,
            (u64::from(index.epoch) + 1) * index.epoch_len - 1
        ));
    }
    Ok(())
}

/// Builds `spec.payments` payments from that many DISTINCT notes of `cands`, `threads` at a time, each thread with its own Hasher, keys and pinned prover. It refuses
/// `payments` above the notes held, by name, before any prover starts.
pub fn build_stock(entropy: &[u8], recipient: PairAddress, cands: &[Prepared], spec: &StockSpec, tip_height: u64, tip_hash: &str, epoch_len: u64, out_dir: &Path) -> Result<StockIndex, String> {
    if spec.payments > cands.len() {
        return Err(format!(
            "refusing --payments {}: the wallet holds only {} distinct unspent, mature notes (a payment spends one note; fan out first, or scan the node)",
            spec.payments,
            cands.len()
        ));
    }
    if spec.payments == 0 {
        return Err("--payments must be at least 1".into());
    }
    // DW-1035: only notes that can pay AND leave re-spendable outputs are used; if there are too few, refuse with the number a note must hold.
    let table = wallet::view::k_table()?;
    let mut why_not = None;
    let eligible: Vec<&Prepared> = cands
        .iter()
        .filter(|c| match check_note_for_amount(&table, &c.note, spec.epoch, amount_for(&c.note, spec.amount)) {
            Ok(()) => true,
            Err(e) => {
                why_not.get_or_insert(e);
                false
            },
        })
        .collect();
    if spec.payments > eligible.len() {
        return Err(format!(
            "refusing --payments {}: the wallet holds only {} distinct unspent, mature notes that can fund it and leave re-spendable outputs (of {} held); first refusal: {}",
            spec.payments,
            eligible.len(),
            cands.len(),
            why_not.unwrap_or_default()
        ));
    }
    std::fs::create_dir_all(out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<StockEntry>>> = Mutex::new(vec![None; spec.payments]);
    let failure: Mutex<Option<String>> = Mutex::new(None);
    let started = Instant::now();
    let threads = spec.threads.clamp(1, spec.payments);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                let run = || -> Result<(), String> {
                    let mut h = Hasher::new().map_err(|e| e.to_string())?;
                    let keys = Keys::from_entropy(entropy, agc_constants::Network::LocalNet, &mut h).map_err(|e| e.to_string())?;
                    let prover = PinnedProver::pinned().map_err(|e| format!("the pinned PLONK prover: {e}"))?;
                    loop {
                        let i = next.fetch_add(1, Ordering::SeqCst);
                        if i >= spec.payments || failure.lock().unwrap().is_some() {
                            return Ok(());
                        }
                        let c = eligible[i];
                        let amount = amount_for(&c.note, spec.amount);
                        let plan = submit::plan_spend(Some(spec.city), None, recipient.clone(), amount, spec.epoch).map_err(|e| e.to_string())?;
                        let one = std::slice::from_ref(&c.note);
                        let look = |_: &Note| Some(c.membership.clone());
                        let t0 = Instant::now();
                        let p = build_payment(&mut h, &keys, &mut Payer::new(), one, &[], &look, &plan.request, &prover).map_err(|e| format!("payment {i} (note of {} atoms): {e}", c.note.amount))?;
                        let prove_ms = t0.elapsed().as_millis() as u64;
                        let file = out_dir.join(format!("payment-{i:06}.agcpay"));
                        p.write_to(&file).map_err(|e| e.to_string())?;
                        let sent = Some(p.sent_record(agc_constants::Network::LocalNet));
                        results.lock().unwrap()[i] =
                            Some(StockEntry { file, nullifier: hex(&p.nullifier), wire_bytes: p.wire.len(), prove_ms, note_amount: c.note.amount, sent });
                    }
                };
                if let Err(e) = run() {
                    failure.lock().unwrap().get_or_insert(e);
                }
            });
        }
    });
    if let Some(e) = failure.into_inner().unwrap() {
        return Err(e);
    }
    let payments: Vec<StockEntry> = results.into_inner().unwrap().into_iter().map(|e| e.ok_or("a payment was not built")).collect::<Result<_, _>>()?;
    let epoch = spec.epoch;
    Ok(StockIndex {
        tip_height,
        tip_hash: tip_hash.to_lowercase(),
        epoch,
        epoch_len,
        root_window_len: tari_core::chain_storage::roots::ROOT_WINDOW_LEN,
        threads,
        wall_ms: started.elapsed().as_millis() as u64,
        payments,
    })
}

/// The moment (seconds after the start) payment `i` is due at `rate` a second: the schedule never drifts, whatever one submit costs.
pub fn due_offset_secs(i: usize, rate: f64) -> f64 {
    i as f64 / rate
}

/// What one offer came to, by the node's own words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Offer {
    Accepted,
    Refused(String),
    Unreachable(String),
}

/// A run's account: accepted, refused (counted by verbatim reason), unreachable, and the achieved rate each second.
#[derive(Serialize, Debug, Default, PartialEq)]
pub struct SubmitSummary {
    pub offered: usize,
    pub accepted: usize,
    pub refused: std::collections::BTreeMap<String, usize>,
    pub unreachable: usize,
    pub unreachable_detail: Option<String>,
    /// `per_second[s]` is how many offers STARTED in second `s` of the run.
    pub per_second: Vec<usize>,
}

impl SubmitSummary {
    pub fn record(&mut self, second: usize, offer: Offer) {
        self.offered += 1;
        if self.per_second.len() <= second {
            self.per_second.resize(second + 1, 0);
        }
        self.per_second[second] += 1;
        match offer {
            Offer::Accepted => self.accepted += 1,
            Offer::Refused(r) => *self.refused.entry(r).or_default() += 1,
            Offer::Unreachable(d) => {
                self.unreachable += 1;
                self.unreachable_detail.get_or_insert(d);
            },
        }
    }

    pub fn merge(&mut self, other: SubmitSummary) {
        self.offered += other.offered;
        self.accepted += other.accepted;
        for (k, v) in other.refused {
            *self.refused.entry(k).or_default() += v;
        }
        self.unreachable += other.unreachable;
        if self.unreachable_detail.is_none() {
            self.unreachable_detail = other.unreachable_detail;
        }
        if self.per_second.len() < other.per_second.len() {
            self.per_second.resize(other.per_second.len(), 0);
        }
        for (s, n) in other.per_second.into_iter().enumerate() {
            self.per_second[s] += n;
        }
    }
}

/// Offers a stock at `rate` a second, round-robin over `nodes` (a node's junk budget is kept per sender, so spreading the offers is the point), `workers` threads at a time,
/// each payment at its scheduled moment. Nothing is retried: a refusal is counted by its verbatim reason (a full pool is a finding, never hidden).
pub fn paced_submit(index: &StockIndex, nodes: &[String], rate: f64, workers: usize, limit: Option<usize>) -> Result<SubmitSummary, String> {
    if nodes.is_empty() || rate <= 0.0 {
        return Err("need at least one --node and a --rate above 0".into());
    }
    let n = limit.unwrap_or(index.payments.len()).min(index.payments.len());
    let workers = workers.clamp(1, n.max(1));
    let started = Instant::now();
    let total = Mutex::new(SubmitSummary::default());
    std::thread::scope(|scope| {
        for w in 0..workers {
            let total = &total;
            scope.spawn(move || {
                let transports: Vec<_> = nodes.iter().map(|a| wallet::grpc::GrpcTransport::new(a)).collect();
                let mut mine = SubmitSummary::default();
                let mut i = w;
                while i < n {
                    let due = std::time::Duration::from_secs_f64(due_offset_secs(i, rate));
                    if let Some(wait) = due.checked_sub(started.elapsed()) {
                        std::thread::sleep(wait);
                    }
                    let second = started.elapsed().as_secs() as usize;
                    let offer = match &transports[i % nodes.len()] {
                        Err(e) => Offer::Unreachable(format!("{e:?}")),
                        Ok(t) => match submit::submit(&index.payments[i].file, t, None) {
                            Ok(()) => Offer::Accepted,
                            Err(submit::SubmitError::Rejected(r)) => Offer::Refused(r),
                            Err(submit::SubmitError::Unreachable(d)) => Offer::Unreachable(d),
                            Err(e) => Offer::Refused(e.to_string()),
                        },
                    };
                    mine.record(second, offer);
                    i += workers;
                }
                total.lock().unwrap().merge(mine);
            });
        }
    });
    Ok(total.into_inner().unwrap())
}
