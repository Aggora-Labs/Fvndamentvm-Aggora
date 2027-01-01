//! Story 24.7 (D-848 item 2, D-901 item 4): the payer's and the payee's state of the pair-key format, pure, over a trait of chain reads.
//! `docs/note-encryption.md`, "The pair-key format (D-848)", states the rules this file keeps.
//!
//! Story 24.7a switched the running wallet to this format; ⭐ **Story 24.7b (D-848, D-901 items 3 and 4) persists the state** in the encrypted wallet file
//! ([`PayerSnapshot`], [`PayeeSnapshot`]: store version 4) and runs it on the real chain: the scan feeds the payer ([`Payer::process_block`]) and the payee
//! ([`Payee::process_block_looking_back`], which runs the look-back inside the scan over the blocks the scan itself read, a [`History`]).
//!
//! `[CANDIDATE]`; nothing is audited (I-9). Two live copies of one state link their payments (the same pair key and counters give equal tags). A pair key is a secret:
//! no type here that holds one derives `Debug`; the `key` text of a snapshot record is zeroized when that record is dropped. That is the whole guarantee: copies made by `clone`, by the JSON serialisation buffer and by the encryption of the file are NOT wiped.
use crate::hash::{Field, HashError, Hasher};
use crate::note::Note;
use crate::pair::{
    change_tag, handshake, open_change, open_recipient, recipient_tag, seal_recipient, PairAddress, PairError, PairKey, PairKeys, PairOutput, Plain,
    RECIPIENT_TAG_LEN, TRAILER_LEN,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use zeroize::Zeroize;

/// `W`: the payee watches this many tags past the highest counter it has matched, and the payer is never more than `W - 1` past the last confirmed one.
pub const WINDOW: u64 = 32;
/// The most payments a payer makes under one pair, and how far below the highest matched counter the payee still watches. A payer that keeps to it has every
/// counter it ever used watched; one that pays on past it is watched over this many counters, so what one pair costs the payee stops growing.
pub const PAIR_REACH: u64 = 1 << 24;
/// A highest counter no scan can reach (each `W` counters take a payment in a block): a wallet file that names one is malformed. ⛔ Never a bound a payer can
/// reach by paying, on one pair or on their total: the wallet would save a file it then refuses to read.
const ABSURD_COUNTER: u64 = 1 << 40;
/// A pair key is used for a repeat payment only once its handshake is this deep (the tip's own block counts as 1).
pub const CONFIRM_DEPTH: u64 = 10;
/// A new pair is also looked for this many blocks before its handshake: a reorganisation can mine a repeat first. A day at the 60 s target.
pub const LOOKBACK: u64 = 1_440;
/// How many idle pairs (nothing found past the handshake's own payment) the payee keeps.
pub const MAX_IDLE_PAIRS: usize = 10_000;
/// The largest bound `rescan --max-payers` takes. An idle pair is 33 watched tags, about 4 KB of memory, and all pairs are written into the file's state again after
/// each block that changes one, a few microseconds each. At this bound that is under 1 GB of memory and about a second a block [ESTIMATE].
pub const MAX_IDLE_PAIRS_LIMIT: usize = 200_000;

/// A transaction as the chain holds it, for this format.
#[derive(Clone, Debug)]
pub struct PairTx {
    /// The epoch it was mined in (a note's stamp).
    pub epoch: u32,
    /// The handshake trailer of a first payment, as raw bytes: a bad one is skipped, never trusted.
    pub trailer: Option<Vec<u8>>,
    pub outputs: Vec<PairOutput>,
}

/// The reads the state machine needs. Heights run from 1 to the tip; a block's transactions are in block order.
pub trait PairChain {
    type Error: std::fmt::Display;
    fn tip(&mut self) -> Result<u64, Self::Error>;
    fn block(&mut self, height: u64) -> Result<Vec<PairTx>, Self::Error>;
}

#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error("the chain could not be read: {0}")]
    Chain(String),
    #[error("{0}")]
    Hash(#[from] HashError),
}

fn chain_error<E: std::fmt::Display>(e: E) -> SyncError {
    SyncError::Chain(e.to_string())
}

// ---- the payer ---------------------------------------------------------------------------------------------------------------------------------------

/// One pair as the payer holds it.
#[derive(Clone)]
struct Sending {
    /// [`address_id`] of the payee: a pair is found by its payee's address, and the 800 B encapsulation key is not kept.
    to: [u8; 32],
    key: PairKey,
    /// The commitment of each payment made under this key, by counter (index 0 is the handshake's own payment).
    sent: Vec<Field>,
    /// ⭐ DW-1855: the digest of the trailer sent with counter 0. A handshake counts as confirmed only where the chain holds THIS trailer beside the commitment.
    trailer: [u8; 32],
}

/// What a payment puts on the chain for its recipient.
#[derive(Clone, Debug)]
pub struct Outgoing {
    /// `Some` for a first payment.
    pub trailer: Option<[u8; TRAILER_LEN]>,
    pub output: PairOutput,
    /// The counter this payment used; 0 for a first payment.
    pub counter: u64,
}

/// The payer's pair keys and counters.
#[derive(Clone, Default)]
pub struct Payer {
    pairs: Vec<Sending>,
    /// The commitments this payer sent, and the height each was seen at.
    seen: HashMap<Field, Option<u64>>,
    tip: u64,
    next_height: u64,
    /// Changed since [`Payer::clear_dirty`]: the scan stages a snapshot into the store when it is.
    dirty: bool,
    /// The commitments of first payments the chain showed WITHOUT the trailer this payer sent (DW-1855): not confirmed. A set, so a block read again (after a
    /// rewind or a restart of the scan) counts its payment once; the height is where it was seen, so a rewind takes back what was above it.
    mismatched: HashMap<Field, u64>,
}

impl Payer {
    /// A payer with no pairs: also what a restore from the seed, or a new device, starts with.
    pub fn new() -> Payer {
        Payer::default()
    }

    /// **D-901 item 3: after ANY restore** (an old backup of this state included) the payer discards every pair key and counter, so that the next payment to
    /// each payee makes a new handshake. No counter is resynchronised from the chain.
    pub fn discard_pairs(&mut self) {
        *self = Payer::default();
        self.dirty = true;
    }

    /// How many pair keys are held.
    pub fn pair_count(&self) -> usize {
        self.pairs.len()
    }

    /// Whether no pair key is held.
    pub fn is_empty(&self) -> bool {
        self.pairs.is_empty()
    }

    /// Whether the next payment to `to` is a first payment (carries a handshake trailer: 1,551 B and not 751 B), by the same rule [`Payer::pay`] uses. Read only, so a
    /// wallet can price a payment (its fee is a function of its length) before it commits a counter.
    pub fn will_handshake(&self, to: &PairAddress) -> bool {
        let (tip, seen, id) = (self.tip, &self.seen, address_id(to));
        !self.pairs.iter().any(|p| p.to == id && repeat_allowed(p, seen, tip))
    }

    /// The output (and, for a first payment, the trailer) that pays `value` to `to`. A repeat is made only under a pair whose handshake is confirmed and whose
    /// next counter is at most `W - 1` past its highest confirmed one; otherwise this is a new first payment. `rseed` is 32 fresh random bytes.
    pub fn pay(&mut self, h: &mut Hasher, to: &PairAddress, value: u64, rseed: &[u8; 32], epoch: u32) -> Result<Outgoing, PairError> {
        let (tip, seen, id) = (self.tip, &self.seen, address_id(to));
        let usable = self.pairs.iter().rposition(|p| p.to == id && repeat_allowed(p, seen, tip));
        if let Some(i) = usable {
            let p = &mut self.pairs[i];
            let counter = p.sent.len() as u64;
            let output = seal_recipient(h, &p.key, counter, &to.pk, value, rseed, epoch)?;
            p.sent.push(output.commitment);
            self.seen.entry(output.commitment).or_insert(None);
            self.dirty = true;
            return Ok(Outgoing { trailer: None, output, counter });
        }
        let hs = handshake(to)?;
        let output = seal_recipient(h, &hs.pair_key, 0, &to.pk, value, rseed, epoch)?;
        self.pairs.push(Sending { to: id, key: hs.pair_key, sent: vec![output.commitment], trailer: trailer_digest(&hs.trailer) });
        self.seen.entry(output.commitment).or_insert(None);
        self.dirty = true;
        Ok(Outgoing { trailer: Some(hs.trailer), output, counter: 0 })
    }

    /// Reads the new blocks and notes which of this payer's payments they hold.
    pub fn sync<C: PairChain>(&mut self, chain: &mut C) -> Result<(), SyncError> {
        let tip = chain.tip().map_err(chain_error)?;
        for height in self.next_height.max(1)..=tip {
            let txs = chain.block(height).map_err(chain_error)?;
            self.process_block(height, &txs);
        }
        self.tip = tip;
        Ok(())
    }

    /// ⭐ Story 24.7b: one block as the wallet's scan reads it (it may hold no transaction of this wallet's: `txs` is empty for a block without encrypted outputs).
    /// A payment of this payer is seen at `height` when its commitment is there; **a first payment only when the chain holds the trailer this payer sent with it**
    /// (DW-1855: a stripped or replaced trailer leaves repeats the payee can never find, so that handshake is not confirmed and the payer makes a new one).
    pub fn process_block(&mut self, height: u64, txs: &[PairTx]) {
        for tx in txs {
            for out in &tx.outputs {
                if !matches!(self.seen.get(&out.commitment), Some(None)) {
                    continue;
                }
                if let Some(p) = self.pairs.iter().find(|p| p.sent.first() == Some(&out.commitment)) {
                    if tx.trailer.as_deref().map(trailer_digest) != Some(p.trailer) {
                        self.mismatched.insert(out.commitment, height);
                        continue;
                    }
                }
                if let Some(at) = self.seen.get_mut(&out.commitment) {
                    *at = Some(height);
                    self.dirty = true;
                    self.mismatched.remove(&out.commitment);
                }
            }
        }
        self.tip = self.tip.max(height);
        self.next_height = height + 1;
    }

    /// The chain was reorganised above `height`: what was seen above it is no longer confirmed.
    pub fn rewind(&mut self, height: u64) {
        self.mismatched.retain(|_, at| *at <= height);
        for at in self.seen.values_mut() {
            if at.is_some_and(|a| a > height) {
                *at = None;
                self.dirty = true;
            }
        }
        self.tip = self.tip.min(height);
        self.next_height = self.next_height.min(height.saturating_add(1));
    }

    /// The height the payer counts confirmations to: the wallet's last scanned block, which the store knows and a stale snapshot may not.
    pub fn set_tip(&mut self, tip: u64) {
        self.tip = tip;
        self.next_height = tip + 1;
    }

    /// How many first payments the chain showed without their trailer (DW-1855).
    pub fn trailer_mismatches(&self) -> u64 {
        self.mismatched.len() as u64
    }

    /// Whether the state changed since [`Payer::clear_dirty`].
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn clear_dirty(&mut self) {
        self.dirty = false;
    }

    /// What the encrypted wallet file keeps of this payer (store version 4).
    pub fn snapshot(&self) -> PayerSnapshot {
        PayerSnapshot {
            pairs: self
                .pairs
                .iter()
                .map(|p| SendingRec { to: hex(&p.to), key: hex(&p.key[..]), trailer: hex(&p.trailer), sent: p.sent.iter().map(|c| hex(c)).collect() })
                .collect(),
            seen: self.seen.iter().map(|(c, at)| (hex(c), *at)).collect(),
        }
    }

    /// The payer a wallet file kept. A snapshot that does not read is an error, never a payer with fewer pairs: a pair dropped in silence is a counter forgotten.
    pub fn from_snapshot(s: &PayerSnapshot) -> Result<Payer, SnapshotError> {
        let mut pairs = Vec::with_capacity(s.pairs.len());
        for r in &s.pairs {
            // A pair is made with its first payment, so one with none recorded, or with more than any honest use, is a file that does not read.
            if r.sent.is_empty() || r.sent.len() as u64 > PAIR_REACH {
                return Err(SnapshotError);
            }
            pairs.push(Sending {
                to: unhex32(&r.to)?,
                key: zeroize::Zeroizing::new(unhex32(&r.key)?),
                sent: r.sent.iter().map(|c| unhex32(c)).collect::<Result<_, _>>()?,
                trailer: unhex32(&r.trailer)?,
            });
        }
        let mut seen = HashMap::with_capacity(s.seen.len());
        for (c, at) in &s.seen {
            seen.insert(unhex32(c)?, *at);
        }
        Ok(Payer { pairs, seen, tip: 0, next_height: 1, dirty: false, mismatched: Default::default() })
    }
}

/// A pair's payee, as a short name: the hash of the whole address.
fn address_id(a: &PairAddress) -> [u8; 32] {
    let mut st = blake2b_simd::Params::new().hash_length(32).personal(b"AGC_pair_to").to_state();
    st.update(&a.pk);
    st.update(&a.pk_d);
    st.update(&a.ek);
    st.finalize().as_bytes().try_into().expect("32 bytes")
}

fn trailer_digest(t: &[u8]) -> [u8; 32] {
    blake2b_simd::Params::new().hash_length(32).personal(b"AGC_pair_trl").hash(t).as_bytes().try_into().expect("32 bytes")
}

fn confirmed(seen: &HashMap<Field, Option<u64>>, cm: &Field, tip: u64) -> bool {
    matches!(seen.get(cm), Some(Some(at)) if *at <= tip && tip - *at + 1 >= CONFIRM_DEPTH)
}

fn repeat_allowed(p: &Sending, seen: &HashMap<Field, Option<u64>>, tip: u64) -> bool {
    // The payee's reach ends there, and so does what `Payer::from_snapshot` reads: the next payment starts a new pair.
    if p.sent.len() as u64 >= PAIR_REACH {
        return false;
    }
    if !p.sent.first().is_some_and(|cm| confirmed(seen, cm, tip)) {
        return false;
    }
    let last_confirmed = p.sent.iter().rposition(|cm| confirmed(seen, cm, tip)).unwrap_or(0) as u64;
    p.sent.len() as u64 - last_confirmed <= WINDOW - 1
}

fn key_id(key: &[u8; 32]) -> [u8; 32] {
    blake2b_simd::Params::new().hash_length(32).personal(b"AGC_pair_id").hash(key).as_bytes().try_into().expect("32 bytes")
}

// ---- what the wallet file keeps ------------------------------------------------------------------------------------------------------------------------

/// A snapshot that cannot be read back. The store turns it into an unreadable file: never a state with a pair missing.
#[derive(Debug, thiserror::Error)]
#[error("the wallet file's payment-key state is malformed")]
pub struct SnapshotError;

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex32(s: &str) -> Result<[u8; 32], SnapshotError> {
    // Only hex digits: `from_str_radix` alone also takes a leading `+`, so a non-canonical record would read.
    if s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(SnapshotError);
    }
    let mut out = [0u8; 32];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).map_err(|_| SnapshotError)?;
    }
    Ok(out)
}

/// One of the payer's pairs, as the file keeps it. ⛔ `key` is a secret: no `Debug`; only this `key` field is zeroized on drop (not a `clone`, nor the serialisation buffer).
#[derive(Clone, Serialize, Deserialize)]
struct SendingRec {
    to: String,
    key: String,
    trailer: String,
    sent: Vec<String>,
}

impl Drop for SendingRec {
    fn drop(&mut self) {
        self.key.zeroize();
    }
}

/// The payer in the wallet file: its pairs and which of its commitments the chain showed, and at which height.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct PayerSnapshot {
    #[serde(default)]
    pairs: Vec<SendingRec>,
    #[serde(default)]
    seen: Vec<(String, Option<u64>)>,
}

impl PayerSnapshot {
    /// How many pairs the snapshot holds.
    pub fn pair_count(&self) -> usize {
        self.pairs.len()
    }
}

/// One of the payee's pairs, as the file keeps it. ⛔ `key` is a secret: no `Debug`; only this `key` field is zeroized on drop (not a `clone`, nor the serialisation buffer).
#[derive(Clone, Serialize, Deserialize)]
struct ReceivingRec {
    pair: u64,
    key: String,
    highest: u64,
    since: u64,
    first_value: u64,
}

impl Drop for ReceivingRec {
    fn drop(&mut self) {
        self.key.zeroize();
    }
}

/// The payee in the wallet file: its pairs (each with the highest counter found and where its handshake was) and the figures a report needs. The tags it watches
/// are derived from the keys again on load; the notes it found are the store's own.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct PayeeSnapshot {
    #[serde(default)]
    pairs: Vec<ReceivingRec>,
    #[serde(default)]
    next_pair: u64,
    #[serde(default)]
    forgotten: u64,
    /// ⭐ Story 22.15: the openings of payments the sender handed over out of band ([`ImportRec`]); a file without the field has none.
    #[serde(default)]
    imports: Vec<ImportRec>,
}

impl PayeeSnapshot {
    pub fn pair_count(&self) -> usize {
        self.pairs.len()
    }

    /// How many openings are recorded.
    pub fn import_count(&self) -> usize {
        self.imports.len()
    }

    /// For a scan that reads the whole chain again: it counts afresh what it forgets.
    pub fn clear_forgotten(&mut self) {
        self.forgotten = 0;
    }

    /// Whether an opening for `commitment` is recorded.
    pub fn has_import(&self, commitment: &Field) -> bool {
        let want = hex(commitment);
        self.imports.iter().any(|r| r.commitment == want)
    }

    /// The commitments of the recorded openings.
    pub fn import_commitments(&self) -> Vec<Field> {
        self.imports.iter().filter_map(|r| unhex32(&r.commitment).ok()).collect()
    }

    /// Records an opening (no check against the keys: [`Payee::add_import`] is the checked way). Returns false if one for the commitment is already recorded.
    pub fn add_import(&mut self, rec: ImportRec) -> bool {
        if self.imports.iter().any(|r| r.commitment == rec.commitment) {
            return false;
        }
        self.imports.push(rec);
        true
    }
}

/// ⭐ Story 22.15: an opening a sender printed (`sent`), kept so the scan can match it against a block's output commitments. There is no key: the opening's `pk` is
/// always this wallet's own address key. `rseed` is a secret of the note, so no `Debug`.
#[derive(Clone, Serialize, Deserialize)]
pub struct ImportRec {
    /// 64 hex digits.
    pub commitment: String,
    pub value: u64,
    /// 64 hex digits.
    pub rseed: String,
    pub stamp: u32,
}

impl Drop for ImportRec {
    fn drop(&mut self) {
        self.rseed.zeroize();
    }
}

/// The most openings a wallet file may keep.
pub const MAX_IMPORTS: usize = 1_024;

// ---- the blocks the scan already read ----------------------------------------------------------------------------------------------------------------------

/// How many bytes of blocks a scan keeps for the look-back. A chain whose blocks are larger than this leaves a shorter look-back, never a wrong one.
pub const HISTORY_BYTES: usize = 64 << 20;

/// ⭐ Story 24.7b (DW-1872): the last [`LOOKBACK`] blocks' transactions that THIS scan read, so the payee's look-back reads each block once and asks the node for
/// nothing more (an extra read after a find would tell the node which block held a handshake for this wallet). A block with no encrypted output is simply absent.
#[derive(Default)]
pub struct History {
    blocks: BTreeMap<u64, (usize, Vec<PairTx>)>,
    bytes: usize,
}

fn tx_bytes(t: &PairTx) -> usize {
    64 + t.trailer.as_ref().map_or(0, Vec::len) + t.outputs.len() * (32 + 40 + RECIPIENT_TAG_LEN + 24)
}

impl History {
    pub fn new() -> History {
        History::default()
    }

    /// Keeps block `height`'s transactions; forgets what is older than the look-back reaches, and the oldest while the byte bound is passed.
    pub fn push(&mut self, height: u64, txs: Vec<PairTx>) {
        if txs.is_empty() {
            return;
        }
        let size = txs.iter().map(tx_bytes).sum::<usize>();
        if let Some((old, _)) = self.blocks.insert(height, (size, txs)) {
            self.bytes -= old;
        }
        self.bytes += size;
        loop {
            let Some((oldest, size)) = self.blocks.first_key_value().map(|(h, (s, _))| (*h, *s)) else { break };
            if oldest + LOOKBACK >= height && self.bytes <= HISTORY_BYTES {
                break;
            }
            self.bytes -= size;
            self.blocks.remove(&oldest);
        }
    }

    /// The chain was reorganised above `height`: those blocks are not the chain's any more.
    pub fn truncate_above(&mut self, height: u64) {
        let gone = self.blocks.split_off(&height.saturating_add(1));
        self.bytes -= gone.values().map(|(s, _)| *s).sum::<usize>();
    }

    /// The blocks held in `from..to`, oldest first.
    fn range(&self, from: u64, to: u64) -> impl Iterator<Item = (u64, &[PairTx])> {
        let range = if from < to { self.blocks.range(from..to) } else { self.blocks.range(0..0) };
        range.map(|(h, (_, txs))| (*h, txs.as_slice()))
    }

    /// How many bytes are held.
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn len(&self) -> usize {
        self.blocks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }
}

// ---- the payee ---------------------------------------------------------------------------------------------------------------------------------------

/// How a note was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FoundBy {
    /// A payment under pair number `pair`, at `counter`.
    Pair { pair: u64, counter: u64 },
    /// This wallet's own change.
    Change,
    /// ⭐ Story 22.15: an opening the user imported, matched by its commitment (no tag and no ciphertext read).
    Import,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub note: Note,
    pub height: u64,
    pub by: FoundBy,
}

/// A pair as the payee holds it.
struct Receiving {
    key: PairKey,
    /// The highest counter a commitment matched.
    highest: u64,
    /// The height of its handshake and the value of that payment: what orders idle pairs when the bound is passed.
    since: u64,
    first_value: u64,
}

/// The counters watched for a pair whose highest matched one is `highest`.
fn watched(highest: u64) -> std::ops::RangeInclusive<u64> {
    highest.saturating_sub(PAIR_REACH)..=highest.saturating_add(WINDOW)
}

type Tags = HashMap<[u8; RECIPIENT_TAG_LEN], Vec<(u64, u64)>>;

fn watch(tags: &mut Tags, key: &PairKey, pair: u64, n: u64) {
    // Room for one: a tag nearly always has one pair, and a long pair has millions of tags.
    tags.entry(recipient_tag(key, n)).or_insert_with(|| Vec::with_capacity(1)).push((pair, n));
}

fn unwatch(tags: &mut Tags, key: &PairKey, pair: u64, n: u64) {
    let tag = recipient_tag(key, n);
    if let Some(v) = tags.get_mut(&tag) {
        v.retain(|at| *at != (pair, n));
        if v.is_empty() {
            tags.remove(&tag);
        }
    }
}

/// What a caller may read of a pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PairInfo {
    pub pair: u64,
    pub highest: u64,
    pub since: u64,
    pub idle: bool,
}

/// The payee: its pairs, the tags it watches and what it has found.
pub struct Payee {
    keys: PairKeys,
    max_idle: usize,
    pairs: BTreeMap<u64, Receiving>,
    /// A hash of each pair key -> its pair ([`key_id`]), so no map holds a copy of a key.
    by_key: HashMap<[u8; 32], u64>,
    /// tag -> every `(pair, counter)` that has it. One tag may belong to many pairs.
    tags: Tags,
    /// `(first_value, since, pair)` of the idle pairs: the first is the one forgotten.
    idle: BTreeSet<(u64, u64, u64)>,
    notes: BTreeMap<Field, Found>,
    next_pair: u64,
    next_height: u64,
    /// New pairs not yet looked for backwards (kept, so an interrupted scan still does it).
    look_back: Vec<u64>,
    bad_trailers: u64,
    /// The height of each trailer that could not be read, so a rewind takes back what it counted (DW-1866).
    bad_at: BTreeMap<u64, u64>,
    forgotten: u64,
    /// Changed since [`Payee::clear_dirty`]: the scan stages a snapshot into the store when it is.
    dirty: bool,
    /// Story 24.7a (DW-2100): the one-time keys of this wallet's award notes, besides the address key. Change is committed to the SPENT note's own key, so the
    /// change of a payment that spent an award-key note is under that key and is looked for under it too.
    extra_pks: Vec<Field>,
    /// The notes `record` took as new since the last [`Payee::process_block`] collected them.
    fresh: Vec<Found>,
    /// Counts of work, for the scan's report: trailers read, trailers accepted into a pair, tag candidates tried.
    work: PayeeWork,
    /// ⭐ Story 22.15: the openings imported, by commitment. They stay after a match (a rescan finds the note again).
    imports: HashMap<Field, (Plain, u32)>,
}

/// What one scan's payee did: the figures `ScanStats` reports.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PayeeWork {
    /// Handshake trailers tried (one ECDH and one decapsulation each).
    pub trailers_tried: usize,
    /// Outputs whose tag matched a watched tag or this wallet's change tag, and so were tried against their commitment.
    pub tag_matches: usize,
    /// Of those, the ones whose plaintext did not reproduce the commitment (another wallet's output under a shared tag).
    pub dropped: usize,
}

impl Payee {
    /// A payee that has seen nothing: also a restore from the seed, which is this and a [`Payee::sync`].
    pub fn new(keys: PairKeys) -> Payee {
        Payee::with_idle_bound(keys, MAX_IDLE_PAIRS)
    }

    /// With another bound on idle pairs: a scan from the start with a larger one finds what a smaller one forgot.
    pub fn with_idle_bound(keys: PairKeys, max_idle: usize) -> Payee {
        Payee {
            keys,
            max_idle,
            pairs: BTreeMap::new(),
            by_key: HashMap::new(),
            tags: HashMap::new(),
            idle: BTreeSet::new(),
            notes: BTreeMap::new(),
            next_pair: 0,
            next_height: 1,
            look_back: Vec::new(),
            bad_trailers: 0,
            bad_at: BTreeMap::new(),
            forgotten: 0,
            dirty: false,
            extra_pks: Vec::new(),
            fresh: Vec::new(),
            work: PayeeWork::default(),
            imports: HashMap::new(),
        }
    }

    /// The same payee with another bound on idle pairs, for one a wallet file kept. Nothing is forgotten until the next block is read.
    pub fn with_max_idle(mut self, max_idle: usize) -> Payee {
        self.max_idle = max_idle;
        self
    }

    /// Also finds change committed to one of these keys (this wallet's award keys), not only to the address key (DW-2100).
    pub fn with_extra_pks(mut self, pks: impl IntoIterator<Item = Field>) -> Payee {
        self.extra_pks = pks.into_iter().collect();
        self
    }

    /// The work done so far.
    pub fn work(&self) -> PayeeWork {
        self.work
    }

    /// ⭐ Story 24.7a: one block, as a caller with no earlier blocks reads it (the pre-send self-check): the payee's three steps over each of `txs` (in block order),
    /// then the idle bound. Returns the notes that were new in this block. No look-back is run: the wallet's scan uses [`Payee::process_block_looking_back`]; a
    /// reorganisation is [`Payee::rewind`].
    pub fn process_block(&mut self, h: &mut Hasher, txs: &[PairTx], height: u64) -> Result<Vec<Found>, SyncError> {
        for tx in txs {
            self.read_handshake(h, tx, height)?;
            self.read_change(h, tx, height)?;
            self.read_pairs(h, tx, height, None)?;
            self.read_imports(h, tx, height)?;
        }
        self.keep_idle_bound();
        self.next_height = height + 1;
        Ok(std::mem::take(&mut self.fresh))
    }

    /// ⭐ Story 24.7b (D-901 item 4, DW-1854, DW-1872): [`Payee::process_block`], and then, for each pair this block made, the look-back over the blocks `history`
    /// holds (the ones this scan read before this one) and over this block itself, BEFORE the idle bound is applied (so a pair is not forgotten before it was looked
    /// for). It reads nothing from the node. A repeat found in an EARLIER block is returned with that block's height: the caller cannot store it with this block,
    /// so it takes the store back to it and reads the blocks again, and the pair (kept) finds it in order.
    pub fn process_block_looking_back(&mut self, h: &mut Hasher, txs: &[PairTx], height: u64, history: &History) -> Result<Vec<Found>, SyncError> {
        for tx in txs {
            self.read_handshake(h, tx, height)?;
            self.read_change(h, tx, height)?;
            self.read_pairs(h, tx, height, None)?;
            self.read_imports(h, tx, height)?;
        }
        let new: HashSet<u64> = std::mem::take(&mut self.look_back).into_iter().filter(|p| self.pairs.contains_key(p)).collect();
        if let Some(first) = new.iter().filter_map(|p| self.pairs.get(p).map(|r| r.since)).min() {
            let from = first.saturating_sub(LOOKBACK).max(1);
            // Until a pass finds nothing more: a window that moved may reach an output the pass before it passed over.
            loop {
                let before = self.notes.len();
                for (at, block) in history.range(from, height) {
                    for tx in block {
                        self.read_pairs(h, tx, at, Some(&new))?;
                    }
                }
                for tx in txs {
                    self.read_pairs(h, tx, height, Some(&new))?;
                }
                if self.notes.len() == before {
                    break;
                }
            }
        }
        self.keep_idle_bound();
        self.next_height = height + 1;
        Ok(std::mem::take(&mut self.fresh))
    }

    /// Every note found, in the order of the chain's heights.
    pub fn notes(&self) -> Vec<Found> {
        let mut v: Vec<Found> = self.notes.values().cloned().collect();
        v.sort_by_key(|f| (f.height, f.note.commitment));
        v
    }

    pub fn pairs(&self) -> Vec<PairInfo> {
        self.pairs
            .iter()
            .map(|(&pair, p)| PairInfo { pair, highest: p.highest, since: p.since, idle: p.highest == 0 })
            .collect()
    }

    /// Trailers that could not be read and were skipped.
    pub fn bad_trailers(&self) -> u64 {
        self.bad_trailers
    }

    /// Idle pairs forgotten because the bound was passed. Not zero means: scan from the start with a larger bound to be sure.
    pub fn forgotten_pairs(&self) -> u64 {
        self.forgotten
    }

    /// Scans the new blocks, then looks backwards for each pair that is new.
    pub fn sync<C: PairChain>(&mut self, h: &mut Hasher, chain: &mut C) -> Result<(), SyncError> {
        let tip = chain.tip().map_err(chain_error)?;
        for height in self.next_height..=tip {
            for tx in chain.block(height).map_err(chain_error)? {
                self.read_handshake(h, &tx, height)?;
                self.read_change(h, &tx, height)?;
                self.read_pairs(h, &tx, height, None)?;
            }
            // DW-1854: a pair about to be forgotten for the bound is first looked for backwards, so a repeat mined before its handshake is not lost to the bound.
            if self.idle.len() > self.max_idle && !self.look_back.is_empty() {
                self.look_backwards(h, chain, height)?;
            }
            self.keep_idle_bound();
            self.next_height = height + 1;
        }
        self.look_backwards(h, chain, tip)
    }

    /// The chain was reorganised above `height`: the notes above it are dropped and those blocks are scanned again, and so are the pairs whose handshake was above it
    /// (DW-1866: a handshake that is no longer in the chain leaves no pair behind; the block that brings it in again makes it, and the look-back runs again). Trailers
    /// that could not be read above it are taken back from the count, so they are not counted twice.
    pub fn rewind(&mut self, height: u64) {
        let gone: Vec<u64> = self.pairs.iter().filter(|(_, p)| p.since > height).map(|(id, _)| *id).collect();
        for pair in gone {
            self.remove_pair(pair);
            self.dirty = true;
        }
        self.look_back.retain(|p| self.pairs.contains_key(p));
        self.rewind_notes(height);
        let above = self.bad_at.split_off(&height.saturating_add(1));
        self.bad_trailers -= above.values().sum::<u64>();
    }

    /// [`Payee::rewind`] for the notes only: every pair is kept. The scan uses it when it takes the store back to read blocks again because a look-back found a note
    /// in them: the pair that found it must still be there to find it in order.
    pub fn rewind_notes(&mut self, height: u64) {
        self.notes.retain(|_, f| f.height <= height);
        self.next_height = self.next_height.min(height.saturating_add(1)).max(1);
    }

    /// Whether the state a wallet file keeps changed since [`Payee::clear_dirty`].
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn clear_dirty(&mut self) {
        self.dirty = false;
    }

    /// What the encrypted wallet file keeps of this payee (store version 4): the pairs, not the tags or the notes.
    pub fn snapshot(&self) -> PayeeSnapshot {
        PayeeSnapshot {
            pairs: self
                .pairs
                .iter()
                .map(|(&pair, p)| ReceivingRec { pair, key: hex(&p.key[..]), highest: p.highest, since: p.since, first_value: p.first_value })
                .collect(),
            next_pair: self.next_pair,
            forgotten: self.forgotten,
            imports: {
                let mut v: Vec<ImportRec> = self
                    .imports
                    .iter()
                    .map(|(c, (p, stamp))| ImportRec { commitment: hex(c), value: p.value, rseed: hex(&p.rseed), stamp: *stamp })
                    .collect();
                v.sort_by(|a, b| a.commitment.cmp(&b.commitment));
                v
            },
        }
    }

    /// The payee a wallet file kept, over `keys`. A snapshot that does not read is an error, never a payee with fewer pairs.
    pub fn from_snapshot(keys: PairKeys, s: &PayeeSnapshot) -> Result<Payee, SnapshotError> {
        let mut payee = Payee::new(keys);
        for r in &s.pairs {
            // A counter no chain can hold, or a pair id that cannot be followed by another, is a file that does not read.
            if r.highest >= ABSURD_COUNTER || r.pair == u64::MAX || payee.pairs.contains_key(&r.pair) {
                return Err(SnapshotError);
            }
            let key = zeroize::Zeroizing::new(unhex32(&r.key)?);
            // Two records for one key would leave `by_key` and the tag map naming the wrong pair.
            if payee.by_key.contains_key(&key_id(&key)) {
                return Err(SnapshotError);
            }
            payee.restore_pair(r.pair, key, r.highest, r.since, r.first_value);
        }
        // ⭐ Story 22.15: the imported openings, bounded; a malformed or doubled record is a file that does not read.
        if s.imports.len() > MAX_IMPORTS {
            return Err(SnapshotError);
        }
        for r in &s.imports {
            let (commitment, rseed) = (unhex32(&r.commitment)?, unhex32(&r.rseed)?);
            let plain = Plain { value: r.value, rseed, r: crate::enc::note_r(&rseed) };
            if payee.imports.insert(commitment, (plain, r.stamp)).is_some() {
                return Err(SnapshotError);
            }
        }
        payee.next_pair = payee.next_pair.max(s.next_pair);
        payee.forgotten = s.forgotten;
        payee.dirty = false;
        Ok(payee)
    }

    /// For the one-tag-many-pairs test: watch a chosen pair key, as an accepted handshake would. Under `test-esk` only.
    #[doc(hidden)]
    #[cfg(feature = "test-esk")]
    pub fn watch_pair_for_test(&mut self, key: [u8; 32], since: u64) -> u64 {
        self.add_pair(PairKey::new(key), since, 0)
    }

    fn add_pair(&mut self, key: PairKey, since: u64, first_value: u64) -> u64 {
        let pair = self.next_pair;
        self.next_pair += 1;
        for n in watched(0) {
            watch(&mut self.tags, &key, pair, n);
        }
        self.by_key.insert(key_id(&key), pair);
        self.idle.insert((first_value, since, pair));
        self.pairs.insert(pair, Receiving { key, highest: 0, since, first_value });
        self.dirty = true;
        pair
    }

    /// A pair as a wallet file kept it: the tags it watches follow from its highest counter, as [`Payee::add_pair`] and [`Payee::advance`] made them.
    fn restore_pair(&mut self, pair: u64, key: PairKey, highest: u64, since: u64, first_value: u64) {
        for n in watched(highest) {
            watch(&mut self.tags, &key, pair, n);
        }
        self.by_key.insert(key_id(&key), pair);
        if highest == 0 {
            self.idle.insert((first_value, since, pair));
        }
        self.pairs.insert(pair, Receiving { key, highest, since, first_value });
        self.next_pair = self.next_pair.max(pair.saturating_add(1));
    }

    /// Takes a pair out of every map that names it. Its notes stay.
    fn remove_pair(&mut self, pair: u64) {
        let Some(p) = self.pairs.remove(&pair) else { return };
        self.by_key.remove(&key_id(&p.key));
        if p.highest == 0 {
            self.idle.remove(&(p.first_value, p.since, pair));
        }
        for n in watched(p.highest) {
            unwatch(&mut self.tags, &p.key, pair, n);
        }
    }

    /// A trailer: a new pair only if an output opens at counter 0 under its key. A known pair changes nothing here.
    fn read_handshake(&mut self, h: &mut Hasher, tx: &PairTx, height: u64) -> Result<(), SyncError> {
        let Some(trailer) = &tx.trailer else { return Ok(()) };
        self.work.trailers_tried += 1;
        let Ok(key) = self.keys.accept(trailer) else {
            self.bad_trailers += 1;
            *self.bad_at.entry(height).or_default() += 1;
            return Ok(());
        };
        if self.by_key.contains_key(&key_id(&key)) {
            return Ok(());
        }
        let tag = recipient_tag(&key, 0);
        let pk = self.keys.address().pk;
        for out in tx.outputs.iter().filter(|o| o.tag == tag) {
            self.work.tag_matches += 1;
            if let Some(plain) = open_recipient(h, &key, 0, &pk, out, tx.epoch)? {
                let pair = self.add_pair(key, height, plain.value);
                self.record(pk, out, &plain, tx.epoch, height, FoundBy::Pair { pair, counter: 0 });
                self.look_back.push(pair);
                break;
            }
            self.work.dropped += 1;
        }
        Ok(())
    }

    /// Every output against this wallet's own change tag, whatever its slot.
    fn read_change(&mut self, h: &mut Hasher, tx: &PairTx, height: u64) -> Result<(), SyncError> {
        let pk = self.keys.address().pk;
        for out in &tx.outputs {
            if change_tag(self.keys.change_secret(), &out.commitment) != out.tag {
                continue;
            }
            self.work.tag_matches += 1;
            // Under the address key, then under each award key: the change is under the key of the note that was spent (DW-2100).
            let mut opened = false;
            for key_pk in std::iter::once(pk).chain(self.extra_pks.clone()) {
                if let Some(plain) = open_change(h, self.keys.change_secret(), &key_pk, out, tx.epoch)? {
                    self.record(key_pk, out, &plain, tx.epoch, height, FoundBy::Change);
                    opened = true;
                    break;
                }
            }
            if !opened {
                self.work.dropped += 1;
            }
        }
        Ok(())
    }

    /// Every output against the watched tags (of all pairs, or of `only`). A counter advances on a commitment that opens, never on a tag.
    fn read_pairs(&mut self, h: &mut Hasher, tx: &PairTx, height: u64, only: Option<&HashSet<u64>>) -> Result<(), SyncError> {
        let pk = self.keys.address().pk;
        for out in &tx.outputs {
            let Some(candidates) = self.tags.get(&out.tag) else { continue };
            for (pair, counter) in candidates.clone() {
                if only.is_some_and(|set| !set.contains(&pair)) {
                    continue;
                }
                let Some(p) = self.pairs.get(&pair) else { continue };
                // A look-back's re-reads are not counted: the figure is the scan's own work, one read of each block.
                if only.is_none() {
                    self.work.tag_matches += 1;
                }
                if let Some(plain) = open_recipient(h, &p.key, counter, &pk, out, tx.epoch)? {
                    self.record(pk, out, &plain, tx.epoch, height, FoundBy::Pair { pair, counter });
                    self.advance(pair, counter);
                    break;
                }
            }
        }
        Ok(())
    }

    /// ⭐ Story 22.15: records an opening to be matched by commitment when a block holds it. No tag and no ciphertext of that output is ever read. Returns false
    /// if one for the commitment is already recorded. The caller has checked the opening against this wallet's key ([`Payee::opening_commitment`]).
    pub fn add_import(&mut self, commitment: Field, value: u64, rseed: [u8; 32], stamp: u32) -> bool {
        if self.imports.len() >= MAX_IMPORTS || self.imports.contains_key(&commitment) {
            return false;
        }
        let plain = Plain { value, rseed, r: crate::enc::note_r(&rseed) };
        self.imports.insert(commitment, (plain, stamp));
        self.dirty = true;
        true
    }

    /// Whether an opening for `commitment` is recorded.
    pub fn has_import(&self, commitment: &Field) -> bool {
        self.imports.contains_key(commitment)
    }

    /// Whether the opening for `commitment` is recorded and the note is not (yet) among the notes this payee found.
    pub fn is_pending(&self, commitment: &Field) -> bool {
        self.imports.contains_key(commitment) && !self.notes.contains_key(commitment)
    }

    /// The commitment the four values of an opening make under this wallet's own address key.
    pub fn opening_commitment(&self, h: &mut Hasher, value: u64, rseed: &[u8; 32], stamp: u32) -> Result<Field, HashError> {
        h.note(&self.keys.address().pk, value, &crate::enc::note_r(rseed), stamp)
    }

    /// ⭐ Story 22.15: every output whose commitment is an imported opening's, by the commitment alone. The opening is recomputed under this wallet's address key at this
    /// block's epoch: equal, the note is recorded; not equal, it is not recorded and counts as one that did not open. The imports stay after a match.
    fn read_imports(&mut self, h: &mut Hasher, tx: &PairTx, height: u64) -> Result<(), SyncError> {
        if self.imports.is_empty() {
            return Ok(());
        }
        let pk = self.keys.address().pk;
        for out in &tx.outputs {
            let Some((plain, _)) = self.imports.get(&out.commitment) else { continue };
            let plain = plain.clone();
            if h.note(&pk, plain.value, &plain.r, tx.epoch)? == out.commitment {
                self.record(pk, out, &plain, tx.epoch, height, FoundBy::Import);
            } else {
                self.work.dropped += 1;
            }
        }
        Ok(())
    }

    /// A commitment appears once in what is kept: an output read again changes nothing.
    fn record(&mut self, pk: Field, out: &PairOutput, plain: &Plain, epoch: u32, height: u64, by: FoundBy) {
        if self.notes.contains_key(&out.commitment) {
            return;
        }
        let found = Found {
            note: Note { pk, amount: plain.value, r: plain.r, stamp: epoch, commitment: out.commitment, leaf_index: None },
            height,
            by,
        };
        self.fresh.push(found.clone());
        self.notes.insert(out.commitment, found);
    }

    fn advance(&mut self, pair: u64, counter: u64) {
        let Some(p) = self.pairs.get_mut(&pair) else { return };
        if counter <= p.highest {
            return;
        }
        if p.highest == 0 {
            self.idle.remove(&(p.first_value, p.since, pair));
        }
        self.dirty = true;
        let (was, now) = (watched(p.highest), watched(counter));
        p.highest = counter;
        for n in *was.start()..*now.start() {
            unwatch(&mut self.tags, &p.key, pair, n);
        }
        for n in was.end() + 1..=*now.end() {
            watch(&mut self.tags, &p.key, pair, n);
        }
    }

    /// Beyond the bound the idle pair whose handshake note is worth least, the oldest among equals, is forgotten. Its note stays.
    fn keep_idle_bound(&mut self) {
        while self.idle.len() > self.max_idle {
            let Some((_, _, pair)) = self.idle.pop_first() else { return };
            if !self.pairs.contains_key(&pair) {
                continue;
            }
            self.remove_pair(pair);
            self.forgotten += 1;
            self.dirty = true;
        }
    }

    /// Each new pair, over `[its handshake - LOOKBACK, tip]`, until a pass finds nothing more (a window that moved may reach an output passed over).
    fn look_backwards<C: PairChain>(&mut self, h: &mut Hasher, chain: &mut C, tip: u64) -> Result<(), SyncError> {
        let new: HashSet<u64> = self.look_back.iter().copied().filter(|p| self.pairs.contains_key(p)).collect();
        if let Some(first) = new.iter().filter_map(|p| self.pairs.get(p).map(|r| r.since)).min() {
            let from = first.saturating_sub(LOOKBACK).max(1);
            loop {
                let before = self.notes.len();
                for height in from..=tip {
                    for tx in chain.block(height).map_err(chain_error)? {
                        self.read_pairs(h, &tx, height, Some(&new))?;
                    }
                }
                if self.notes.len() == before {
                    break;
                }
            }
            // A pair that a repeat was found for is no longer idle; the rest are held to the bound.
            self.keep_idle_bound();
        }
        self.look_back.clear();
        Ok(())
    }
}

#[cfg(test)]
mod bound_tests {
    use super::*;
    use crate::keys::Keys;
    use agc_constants::Network;

    /// What a wallet saves it must read again, however far a payer went, and a counter that is no longer watched leaves nothing behind.
    /// ONE test, because each pair at this counter takes about 2 GB and the tests of a file run side by side.
    #[test]
    fn a_pair_paid_past_the_bound_saves_loads_and_goes_on() {
        const BOUND: u64 = 1 << 24;
        let mut h = Hasher::new().unwrap();
        let keys = Keys::generate(Network::LocalNet, &mut h).unwrap().1;
        let (pair_keys, pk, key) = (keys.pair_keys().clone(), keys.address().pk, [9u8; 32]);
        let mut paid = |n: u64| PairTx { epoch: 0, trailer: None, outputs: vec![seal_recipient(&mut h, &key, n, &pk, n, &[1; 32], 0).unwrap()] };
        let blocks: Vec<PairTx> = [BOUND + 20, BOUND + 20 + WINDOW, 19 + WINDOW, 20 + WINDOW].into_iter().map(&mut paid).collect();
        let file = |highest: u64| PayeeSnapshot {
            pairs: vec![ReceivingRec { pair: 0, key: hex(&key), highest, since: 1, first_value: 0 }],
            next_pair: 1,
            ..Default::default()
        };

        let mut payee = Payee::from_snapshot(pair_keys.clone(), &file(BOUND - 10)).unwrap();
        assert_eq!(payee.process_block(&mut h, &blocks[..1], 2).unwrap().len(), 1);
        let saved = payee.snapshot();
        assert_eq!(saved.pairs[0].highest, BOUND + 20);
        drop(payee);

        let mut payee = Payee::from_snapshot(pair_keys, &saved).expect("the wallet reads what it saved");
        assert_eq!(payee.process_block(&mut h, &blocks[1..2], 3).unwrap().len(), 1, "the next payment is found");
        // As far below the highest counter as a payer that keeps to the bound can go, and one further.
        assert_eq!(payee.process_block(&mut h, &blocks[2..3], 4).unwrap().len(), 0);
        assert_eq!(payee.process_block(&mut h, &blocks[3..], 5).unwrap().len(), 1);
        assert_eq!(payee.tags.values().map(Vec::len).sum::<usize>() as u64, BOUND + WINDOW + 1, "what is watched stops growing");
        payee.rewind(0);
        assert!(payee.tags.is_empty(), "a pair that goes takes every tag with it");
    }

    /// The payer's side: it stops where the payee's reach and the wallet file's bound do, and handshakes anew.
    #[test]
    fn a_payer_starts_a_new_pair_before_one_passes_the_bound() {
        const BOUND: usize = 1 << 24;
        let mut h = Hasher::new().unwrap();
        let to = Keys::generate(Network::LocalNet, &mut h).unwrap().1.pair_address().clone();
        // Zeroed, so these pages are never touched. Only the first and the last count.
        let mut sent = vec![[0u8; 32]; BOUND - 1];
        (sent[0], sent[BOUND - 2]) = ([1; 32], [2; 32]);
        let mut payer = Payer::new();
        payer.seen = HashMap::from([([1; 32], Some(1)), ([2; 32], Some(1))]);
        payer.pairs.push(Sending { to: address_id(&to), key: PairKey::new([3; 32]), sent, trailer: [0; 32] });
        payer.set_tip(CONFIRM_DEPTH);
        assert!(!payer.will_handshake(&to));
        let last = payer.pay(&mut h, &to, 1, &[4; 32], 0).unwrap();
        assert_eq!((last.counter, last.trailer.is_none()), (BOUND as u64 - 1, true), "the last one a file holds");
        assert!(payer.will_handshake(&to));
        let next = payer.pay(&mut h, &to, 1, &[5; 32], 0).unwrap();
        assert_eq!((next.counter, next.trailer.is_some()), (0, true), "a new pair, not a longer one");
    }
}
