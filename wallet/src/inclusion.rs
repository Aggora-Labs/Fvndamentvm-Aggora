//! **Story 21.9 (D-835): a payment's inclusion is a fact of the chain the wallet scanned.** The wallet knows its payment's two output commitments (they are in
//! the payment's own bytes) and its scan receives every leaf of every block. So the scan matches each block's leaves against the outputs of the wallet's own
//! payments, and records what it saw with the block, in the block's atomic save. A rollback below the block undoes the record.
//!
//! Two facts can be recorded, and **no record is never a third one** (it does not say "not included"):
//!
//! * [`Fact::Included`]: the payment's two output commitments are ADJACENT leaves of the block, in either order (D-836);
//! * [`Fact::Superseded`]: the block lists a nullifier of the payment and holds NEITHER output: another payment spent that coin, so this one can never be
//!   mined on this chain.
//!
//! The match is made during the scan because the wallet's tree keeps no leaf it does not track (`tree.rs`): afterwards there is nothing to look in. It reads
//! only payment files that are beside the wallet WHEN the block is read: [`PaymentWatch::load`] takes `outbox/`, `outbox/refused/`, `outbox/abandoned/` and
//! `archive/` beside the wallet file (a test tool that keeps a payment elsewhere names it, `scan::sync_watching`).
//!
//! **Cost:** one hash-map lookup a leaf, whatever the number of payments kept; the files are read once a scan.
//!
//! ⚠️ What a record does not show: the wallet checks no proof of work (D-803), and the note root is the node's own. A node that invents a whole chain,
//! consistent with itself, with the payment's outputs in it, passes. `[CANDIDATE]`; nothing clears I-9.
use crate::hash::Field;
use crate::pair_pay::{shape_of_len, Shape, OFF2_NULLIFIER_A, OFF2_NULLIFIER_B, OFF2_OUT0, OFF2_OUT1, OFF_NULLIFIER, OFF_OUT0, OFF_OUT1};
use crate::route::{archive_dir, outbox_dir, OUTBOX_EXTENSION};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// What names a payment to the record: its two output commitments, sorted, so the key says nothing of which slot is which (D-836).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PaymentKey([Field; 2]);

impl PaymentKey {
    pub(crate) fn of_outputs(a: Field, b: Field) -> PaymentKey {
        PaymentKey(if a <= b { [a, b] } else { [b, a] })
    }

    /// The key of a payment's wire bytes (751, 1,551, 793 or 1,593 B); any other length is no payment.
    pub fn of(wire: &[u8]) -> Option<PaymentKey> {
        parse(wire).map(|p| p.key)
    }

    pub(crate) fn to_text(self) -> String {
        self.0.iter().flatten().map(|b| format!("{b:02x}")).collect()
    }
}

struct Parsed {
    key: PaymentKey,
    nullifiers: Vec<Field>,
}

fn parse(wire: &[u8]) -> Option<Parsed> {
    let at = |from: usize| -> Field { wire[from..from + 32].try_into().expect("32 bytes") };
    match shape_of_len(wire.len())?.0 {
        Shape::One => Some(Parsed { key: PaymentKey::of_outputs(at(OFF_OUT0), at(OFF_OUT1)), nullifiers: vec![at(OFF_NULLIFIER)] }),
        Shape::Two => Some(Parsed { key: PaymentKey::of_outputs(at(OFF2_OUT0), at(OFF2_OUT1)), nullifiers: vec![at(OFF2_NULLIFIER_A), at(OFF2_NULLIFIER_B)] }),
    }
}

/// What a scanned block showed of one payment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fact {
    /// The two outputs are adjacent leaves; `first_leaf` is the tree index of the earlier one.
    Included { first_leaf: u64 },
    /// The block lists a nullifier of the payment and holds neither output.
    Superseded,
}

/// One match a block made, with the nullifiers the payment publishes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    pub key: PaymentKey,
    pub fact: Fact,
    pub nullifiers: Vec<Field>,
}

/// What the wallet's store records of a payment ([`crate::store::Store::payment_record`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentRecord {
    pub fact: Fact,
    pub height: u64,
    pub block_hash: Field,
    /// `host:port` of the node that served the block to the scan (empty for a source with no address).
    pub served_by: String,
    /// The block is at or below the last one whose note root a scan checked. Only a checked record decides anything.
    pub checked: bool,
}

/// A record that was counted before a scan (or a rescan) and is not the same after it: the user is told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Undone {
    /// Where the payment's file is, when one is still beside the wallet.
    pub path: Option<PathBuf>,
    pub was: PaymentRecord,
    /// What is counted now, if the blocks read again showed the payment elsewhere.
    pub now: Option<PaymentRecord>,
}

struct Watched {
    key: PaymentKey,
    nullifiers: Vec<Field>,
    path: PathBuf,
}

/// The wallet's own payments, indexed for the scan.
#[derive(Default)]
pub struct PaymentWatch {
    payments: Vec<Watched>,
    keys: HashMap<PaymentKey, usize>,
    by_output: HashMap<Field, Vec<usize>>,
    by_nullifier: HashMap<Field, Vec<usize>>,
}

impl PaymentWatch {
    /// Adds the payment with these bytes, kept at `path`. The same payment twice (a copy in two directories) is watched once, under the first path.
    /// `false`: the bytes are no payment.
    pub fn add(&mut self, wire: &[u8], path: &Path) -> bool {
        let Some(p) = parse(wire) else { return false };
        if self.keys.contains_key(&p.key) {
            return true;
        }
        let at = self.payments.len();
        self.keys.insert(p.key, at);
        let [a, b] = p.key.0;
        self.by_output.entry(a).or_default().push(at);
        if b != a {
            self.by_output.entry(b).or_default().push(at);
        }
        for nf in &p.nullifiers {
            self.by_nullifier.entry(*nf).or_default().push(at);
        }
        self.payments.push(Watched { key: p.key, nullifiers: p.nullifiers, path: path.to_path_buf() });
        true
    }

    /// Adds one file. A file that is not the length of a payment holds no output to match and is passed over; so is one that has gone since it was listed.
    /// Any other failure to read is an error: a block read without a payment's outputs is never read again by a plain scan.
    fn add_file(&mut self, path: &Path, key: Option<&crate::seal::LocalKey>) -> Result<(), String> {
        // ⭐ Story 22.14: sealed or plain, through the one reader. A sealed file with no key is an error that says so, never a file passed over as a non-payment.
        match crate::seal::read_payment_file(path, key) {
            Ok(crate::seal::Opened::Payment(wire)) => {
                self.add(&wire, path);
                Ok(())
            },
            Ok(crate::seal::Opened::NotAPayment(_)) => Ok(()),
            Err(crate::seal::ReadError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.words(path)),
        }
    }

    /// Every payment in `outbox/`, `outbox/refused/`, `outbox/abandoned/` and `archive/` beside `wallet_file`, and the files named in `extra`.
    pub fn load(wallet_file: &Path, extra: &[PathBuf], key: Option<&crate::seal::LocalKey>) -> Result<PaymentWatch, String> {
        let outbox = outbox_dir(wallet_file);
        let mut watch = PaymentWatch::default();
        for dir in [outbox.clone(), outbox.join("refused"), outbox.join("abandoned"), archive_dir(wallet_file)] {
            let entries = match std::fs::read_dir(&dir) {
                Ok(e) => e,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(format!("{}: {e}", dir.display())),
            };
            let mut files = Vec::new();
            for entry in entries {
                let path = entry.map_err(|e| format!("{}: {e}", dir.display()))?.path();
                if path.extension().is_some_and(|x| x == OUTBOX_EXTENSION) {
                    files.push(path);
                }
            }
            files.sort();
            for f in files {
                watch.add_file(&f, key)?;
            }
        }
        for f in extra {
            watch.add_file(f, key)?;
        }
        Ok(watch)
    }

    /// The keys of the watched payments, in the order their files were found.
    pub fn watched(&self) -> impl Iterator<Item = PaymentKey> + '_ {
        self.payments.iter().map(|p| p.key)
    }

    /// Where the payment named by `key` is kept, if it is watched.
    pub fn path_of(&self, key: &PaymentKey) -> Option<&Path> {
        self.keys.get(key).map(|i| self.payments[*i].path.as_path())
    }

    /// What block's `leaves` (the first at tree index `first_index`) and listed `nullifiers` show of the watched payments: one lookup a leaf and one a
    /// nullifier. A payment whose outputs are in the block but not side by side, or of which the block holds only one, gets NO match of either kind.
    pub fn match_block(&self, first_index: u64, leaves: &[Field], nullifiers: &[Field]) -> Vec<Match> {
        if self.payments.is_empty() {
            return Vec::new();
        }
        let mut included: BTreeMap<usize, u64> = BTreeMap::new();
        // Payments of which this block holds any output.
        let mut present: HashSet<usize> = HashSet::new();
        for (offset, leaf) in leaves.iter().enumerate() {
            let Some(ids) = self.by_output.get(leaf) else { continue };
            for &i in ids {
                present.insert(i);
                let [a, b] = self.payments[i].key.0;
                let other = if *leaf == a { b } else { a };
                if leaves.get(offset + 1) == Some(&other) {
                    included.entry(i).or_insert(first_index.saturating_add(offset as u64));
                }
            }
        }
        let mut superseded: BTreeMap<usize, ()> = BTreeMap::new();
        for nf in nullifiers {
            for &i in self.by_nullifier.get(nf).into_iter().flatten() {
                if !present.contains(&i) {
                    superseded.insert(i, ());
                }
            }
        }
        let made = |i: usize, fact| Match { key: self.payments[i].key, fact, nullifiers: self.payments[i].nullifiers.clone() };
        included
            .into_iter()
            .map(|(i, first_leaf)| made(i, Fact::Included { first_leaf }))
            .chain(superseded.into_keys().map(|i| made(i, Fact::Superseded)))
            .collect()
    }
}

/// The records of `before` that the store no longer counts as they were: gone, at another height, or of the other kind.
pub fn undone(before: &BTreeMap<String, (PaymentKey, PaymentRecord)>, store: &crate::store::Store, watch: &PaymentWatch) -> Vec<Undone> {
    before
        .values()
        .filter_map(|(key, was)| {
            let now = store.payment_record(key).filter(|r| r.checked);
            let same = now.as_ref().is_some_and(|n| n.height == was.height && std::mem::discriminant(&n.fact) == std::mem::discriminant(&was.fact));
            (!same).then(|| Undone { path: watch.path_of(key).map(Path::to_path_buf), was: was.clone(), now })
        })
        .collect()
}

/// **Story 21.10:** the payments kept in a `refused/` or `abandoned/` directory that the store now counts as included and `before` did not: where each file
/// is, and the block.
pub fn set_aside_mined(before: &BTreeMap<String, (PaymentKey, PaymentRecord)>, store: &crate::store::Store, watch: &PaymentWatch) -> Vec<(PathBuf, u64)> {
    let included = |r: &PaymentRecord| matches!(r.fact, Fact::Included { .. });
    counted(store, watch)
        .into_iter()
        .filter(|(text, (_, now))| included(now) && !before.get(text).is_some_and(|(_, was)| included(was)))
        .filter_map(|(_, (key, now))| {
            let path = watch.path_of(&key)?;
            crate::route::is_set_aside(path).then(|| (path.to_path_buf(), now.height))
        })
        .collect()
}

/// The checked records of the payments in `watch`, as [`undone`] compares them.
pub fn counted(store: &crate::store::Store, watch: &PaymentWatch) -> BTreeMap<String, (PaymentKey, PaymentRecord)> {
    watch
        .payments
        .iter()
        .filter_map(|p| store.payment_record(&p.key).filter(|r| r.checked).map(|r| (p.key.to_text(), (p.key, r))))
        .collect()
}
