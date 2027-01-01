//! Story 3.3a (flipped by Story 14.8): build and prove a payment, locally, into a file.
//!
//! ⛔ **This module cannot pay anyone, and must never be described as if it could.** It selects a note, computes `owed`
//! and the fee, and delegates the build to [`crate::pair_pay`], which proves on this device with the pinned `agc_prover`
//! (`circuits/plonk/cmd/agc_prover`, Story 14.6) and serializes the finished payment to the published wire format
//! (Story 24.7a: **751 B**, or **1,551 B** for a first payment to a recipient, which carries the 800 B handshake). The bytes end up in a file. There is no transport in this crate
//! (`tests/no_transport_dependency.rs` keeps it so). Submission is Story 3.3b's.
//!
//! * Keys and secrets never leave the device. The witness crosses to the prover over a pipe, in a zeroed-on-drop buffer,
//!   and nowhere else (`plonk_prover.rs`); the old `nargo`/`bb` scratch directories are gone with the old prover.
//! * `owed` is `phase1_math::owed` against the frozen k-table (NFR4): integer-only, never re-derived.
//! * Fee = wire size x `FEE_PRICE_PER_BYTE` (894 per byte: the floor of the payment's own length, so a first payment pays 800 B more than a repeat), paid from the spent note.
//! * The proof is the 512 B PLONK proof the Story 14.5 verifier accepts. The pinned prover verifies it under the pinned key before it
//!   returns it (`PinnedProver::prove`); the builder then checks that its public inputs are the statement built, in order. A `PlonkProve`
//!   seam other than `PinnedProver` (a test's) is trusted for the first check, never for the second.
//!
//! ## Note selection policy (recorded as Story 3.3a asks): SINGLE NOTE, SMALLEST COVERING, AGE 0 LAST (the default)
//! The one-input circuit spends exactly one note, so a payment is covered by one note or not at all. Among notes that
//! cover `amount + owed(note) + fee`, a note of age >= 1 is always preferred to a note of age 0, and the smallest
//! covering note of the preferred class is taken (the least change, and the large notes stay whole). Age 0 stays
//! spendable (D-33 item 6). ⭐ **Story 22.8: what the default costs, said truthfully.** Since Story 24.7a the age is a private witness: a spend publishes `(city, owed)` per input
//! and nothing of its age. `owed` is 0 exactly when the note was received this epoch, so a spend of such a note publishes the same `owed 0` as every other one (and a city
//! drawn at random, [`draw_live_city`]); a spend of an older note publishes an `owed` above 0 that depends on the note's amount and its age, and so narrows the amount.
//! The default prefers the second; `--prefer-age-zero` ([`SelectPolicy::AgeZeroFirst`]) takes the first. The two leaks are unmeasured against each other
//! (`docs/wallet/wallet-ux.md`, D-911). ⭐ **Story 14.8a (D-234 section 3, DW-133): when NO single note covers, the default
//! send ([`build_payment_excluding`]) falls back to the TWO-input payment (793 / 1,593 B, the node's sixth list)** through
//! `pair_pay::build_payment_plonk`: two distinct notes that together cover the cost, never a padded input, never an award note (W-1), the
//! pair's nullifiers in their ONE order (strictly ascending; the wallet swaps the inputs to meet it, D-813). Only when no pair covers either is it
//! `SendError::Insufficient` (naming the closest single note's shortfall). A payment that needs three or more notes takes more than one
//! transaction. [`build_payment`] remains the ONE-input build alone (751 / 1,551 B), for a caller that needs exactly that shape.
//!
//! ## The city of a spend that owes nothing (Story 22.8, D-836)
//! A tuple whose `owed` is 0 credits no city, so its city is free: the wallet draws it uniformly from the roster cities live at the payment's epoch, never one the node's answer lists as removed
//! ([`SpendSettings::removed`]), each such tuple of a two-input payment on its own, unless the user passes `--publish-my-city`. A tuple that owes publishes the chosen city.
//!
//! Story 9.13 (D-141, W-2): a RELEASE note (one paid to a per-award key) is never selected here. `select_note_excluding` /
//! `build_payment_excluding` take the wallet's award keys and skip those notes; they are spent only by `build_sweep`,
//! alone, at the age the table gives (0 in the release epoch), to the wallet's own address, with a city drawn at random from the live cities.
use crate::hash::{Field, Hasher};
use crate::keys::{Address, Keys};
use crate::pair::PairAddress;
use crate::pair_state::Payer;
use crate::note::Note;
use crate::view::k_table;
use phase1_math::{owed, FEE_PRICE_PER_BYTE};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

/// The note tree's depth (D-227; it was 32): every membership proof is exactly this many siblings.
pub const TREE_DEPTH: usize = 40;

/// ⭐ Story 24.7a: the oldest a spent note can be: the circuit looks the note's age up in a depth-13 tree (8,192 leaves, `circuits/plonk/REGISTRY.md` section 8). The age is a
/// PRIVATE witness now and not a wire field, so the old 16-bit wire bound is gone and this is the bound. (The frozen table ends at 7,910 entries; past it `k` is 0.)
pub const MAX_AGE: u32 = 8_191;

/// The LIVE roster size (D-808, D-19): a city is valid only below it. NOT the circuit's bound (65,536, D-211): the node
/// enforces membership, the circuit proves the wider range.
pub const ROSTER_SIZE: u32 = phase1_math::CITY_COUNT as u32;

#[derive(Debug, thiserror::Error)]
pub enum SendError {
    #[error("{0}")]
    Hash(#[from] crate::hash::HashError),
    #[error("this note's spend key is not in this wallet")]
    NotMyNote,
    #[error("there is nothing to send: the amount is zero")]
    ZeroAmount,
    #[error("city {0} is not on the roster (it must be below {ROSTER_SIZE})")]
    CityNotOnRoster(u32),
    #[error("the recipient's address is not usable (its key-exchange key is not a Grumpkin point)")]
    BadRecipient,
    #[error("this wallet's own address is not usable (its key-exchange key is not a Grumpkin point), so no change note can be made")]
    BadOwnAddress,
    #[error("no single note covers this payment. Short by {shortfall} atomic units (the closest note covers {closest_covers} of the {needed} it needs: amount + its demurrage owed + fee {fee})")]
    Insufficient { shortfall: u128, needed: u128, closest_covers: u128, fee: u64 },
    #[error("the note is from epoch {stamp}, after today's epoch {epoch}")]
    NoteFromTheFuture { stamp: u32, epoch: u32 },
    #[error("the note is {0} epochs old, more than the circuit's k tree holds (at most {MAX_AGE})")]
    TooOld(u32),
    #[error("the membership proof does not lead from this note to its root (or is not {TREE_DEPTH} deep)")]
    BadMembership,
    /// Story 22.8: every roster city is on the node's removed list, so a spend that owes nothing has no live city to draw. (A node's claim, never the user's.)
    #[error("every city on the roster is on the removed list the node gave, so no city can be drawn for a payment that owes nothing. Nothing was spent; for a send, --publish-my-city publishes your own city instead (a sweep has no such flag)")]
    NoLiveCity,
    #[error("the proof the prover made does not verify, or does not carry the statement built: {0}")]
    SelfCheck(String),
    #[error("the payment's size moved while it was being built (fee was computed for {assumed} B, the payment is {actual} B) and the rebuild did not settle; refusing rather than underpay")]
    SizeMoved { assumed: usize, actual: usize },
    #[error("{0}")]
    Io(String),
    /// The user was shown the payment and did not type yes ([`crate::plonk_prover::PlonkProve::approve`]).
    #[error("you did not type `yes`, so nothing was proved, offered or recorded as sent. Your coins are as they were")]
    NotConfirmed,
    /// Story 9.13.
    /// Story 9.13; ⭐ Story 22.12: the words say "one-time note" (a release, a coinbase or a Foundation payment). The variant keeps its name.
    #[error("this wallet holds no note paid to a one-time key (an award's release, a block it mined or a Foundation payment) to sweep")]
    NoAwardNote,
    // The pinned PLONK prover's refusals, each BY NAME and none a generic failure (`plonk_prover.rs`).
    #[error("agc_prover is missing: {0}")]
    ProverMissing(String),
    #[error("agc_prover is not the pinned binary: {0}")]
    ProverHashMismatch(String),
    /// Story 16.10 (DW-817, DW-823): the assets directory or the prover file is one another user can write or own.
    #[error("the PLONK assets are not safe to run from: {0}")]
    AssetsDirUnsafe(String),
    /// Story 16.10: the sealed in-memory copy of the verified prover could not be made; the wallet never falls back to running the path.
    #[error("the sealed copy of agc_prover could not be made, and the wallet does not run a prover by path instead: {0}")]
    SealedCopyFailed(String),
    #[error("the PLONK {which} key is missing: {path}")]
    KeyMissing { which: &'static str, path: String },
    #[error("the PLONK {which} key is not the pinned one: {detail}")]
    KeyHashMismatch { which: &'static str, detail: String },
    #[error("the PLONK key is not the payment circuit's: {0}")]
    KeyWrongCircuit(String),
    #[error("agc_prover failed: {name} (exit status {code})")]
    ProverExit { name: String, code: i32 },
    #[error("agc_prover did not finish within {secs} s and was killed")]
    ProverTimeout { secs: u64 },
    #[error("agc_prover returned a proof of {got} bytes, not 512")]
    ProofWrongLength { got: usize },
    #[error("agc_prover's reply is not a framed proof and its public inputs: {0}")]
    ProverReplyMalformed(String),
    #[error("the PLONK verifier refuses the proof the prover made: {0}")]
    ProofRefused(String),
}

/// Where a spent note sits in the note tree. Supplied by the chain source (Story 3.3b); this module takes it as given
/// and checks it leads to its own root before any proving work.
#[derive(Clone, Debug)]
pub struct Membership {
    pub root: Field,
    pub index: u64,
    /// Siblings, bottom level first (`circuits/plonk/README.md`: the Merkle path's convention).
    pub path: Vec<Field>,
}

#[derive(Clone, Debug)]
pub struct PaymentRequest {
    /// ⭐ The recipient's address in the pair-key format (D-848): its two public keys and its ML-KEM-512 encapsulation key, which a handshake needs.
    pub recipient: PairAddress,
    pub amount: u64,
    /// Where the demurrage this spend owes goes (the holder's choice).
    pub city: u32,
    /// Today's epoch.
    pub epoch: u32,
}

/// The chosen note and what spending it costs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    /// Index into the slice handed to [`select_note`].
    pub index: usize,
    pub age: u32,
    pub owed: u64,
    pub fee: u64,
    /// Set when the only covering note was received this epoch (age 0).
    pub warning: Option<String>,
}

/// Story 22.8 (D-836, D-911; DW-2138): what a spend of a note received this epoch publishes, and what waiting would publish instead. It keeps `publishes owed 0` (the
/// tests pin it) and says nothing of the note's age or holding time being public: since Story 24.7a they are not.
pub const AGE_ZERO_WARNING: &str = "The only note that covers this payment was received this epoch, so the payment owes nothing and publishes owed 0. Every spend of a note received this epoch publishes the same owed 0, and that tells anyone the note was received this epoch. A city drawn at random is published with it (your own city only if you pass --publish-my-city). Waiting until next epoch would make the payment publish an owed above 0, a figure that depends on the note's amount and so narrows it.";

/// Story 22.8: which covering note a send prefers. `AgeOneFirst` is the default and has been since Story 3.3a (D-33 item 6); `AgeZeroFirst` is `--prefer-age-zero`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SelectPolicy {
    /// A covering note of age 1 or more before a covering note of age 0; then the smallest covering note of the class.
    #[default]
    AgeOneFirst,
    /// A covering note of age 0 before a covering note of age 1 or more; then the smallest covering note of the class.
    AgeZeroFirst,
}

/// Story 22.8 (D-836): what the user may set about one spend. Two command flags and the node's removed list, never a stored setting (the wallet file's format is not touched).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpendSettings {
    /// `--prefer-age-zero`.
    pub prefer_age_zero: bool,
    /// `--publish-my-city`: a tuple that owes nothing publishes the chosen city, as it did before Story 22.8.
    pub publish_own_city: bool,
    /// The cities the node's term answer lists as removed (`term::removed_cities`): never drawn. Empty when the node could not be asked.
    pub removed: Vec<u32>,
}

impl SpendSettings {
    /// The selection policy these settings ask for.
    pub fn policy(&self) -> SelectPolicy {
        if self.prefer_age_zero {
            SelectPolicy::AgeZeroFirst
        } else {
            SelectPolicy::AgeOneFirst
        }
    }
}

/// `owed` for `note` at `epoch`, from the frozen table.
pub(crate) fn owed_for(table: &phase1_math::KTable, note: &Note, epoch: u32) -> Result<(u32, u64), SendError> {
    let age = epoch.checked_sub(note.stamp).ok_or(SendError::NoteFromTheFuture { stamp: note.stamp, epoch })?;
    if age > MAX_AGE {
        return Err(SendError::TooOld(age));
    }
    let o = owed(u128::from(note.amount), table.k(age));
    Ok((age, u64::try_from(o).expect("owed <= amount < 2^64")))
}

/// The selection policy documented at the top of this module. ⛔ Refuses, with the shortfall named, BEFORE any proving.
pub fn select_note(notes: &[Note], epoch: u32, amount: u64, fee: u64) -> Result<Selection, SendError> {
    select_note_excluding(notes, epoch, amount, fee, &[])
}

/// Story 9.13 (D-141 2.4, Jean's condition): [`select_note`] over the notes whose `pk` is NOT in `exclude`, the wallet's award keys. An
/// ordinary payment must never pick a release note: spending it at age >= 1 publishes an `owed` above 0 that depends on its amount and its age, which identifies it (P-3). The returned
/// `index` is into `notes`, not into the filtered list.
pub fn select_note_excluding(notes: &[Note], epoch: u32, amount: u64, fee: u64, exclude: &[Field]) -> Result<Selection, SendError> {
    select_note_with(notes, epoch, amount, fee, exclude, SelectPolicy::AgeOneFirst)
}

/// [`select_note_excluding`] under a named [`SelectPolicy`] (Story 22.8). Every refusal, shortfall and exclusion rule is the same under both.
pub fn select_note_with(notes: &[Note], epoch: u32, amount: u64, fee: u64, exclude: &[Field], policy: SelectPolicy) -> Result<Selection, SendError> {
    if exclude.is_empty() {
        return select_inner(notes, epoch, amount, fee, policy);
    }
    let keep: Vec<usize> = (0..notes.len()).filter(|&i| !exclude.contains(&notes[i].pk)).collect();
    let view: Vec<Note> = keep.iter().map(|&i| notes[i].clone()).collect();
    let mut sel = select_inner(&view, epoch, amount, fee, policy)?;
    sel.index = keep[sel.index];
    Ok(sel)
}

fn select_inner(notes: &[Note], epoch: u32, amount: u64, fee: u64, policy: SelectPolicy) -> Result<Selection, SendError> {
    let table = k_table().map_err(SendError::Io)?;
    let mut best: [Option<(usize, u32, u64)>; 2] = [None, None]; // [the preferred class, the other]: age >= 1 then age 0, or age 0 then age >= 1 (`policy`)
    // The note with the smallest shortfall, (note amount, needed for it). Not the largest note: `owed` depends on age, so
    // an old large note can fall further short than a young smaller one.
    let mut closest: Option<(u128, u128)> = None;
    let mut first_err: Option<SendError> = None;
    for (i, n) in notes.iter().enumerate() {
        // A note that cannot be spent today (too old, or stamped after today) must not block the others.
        let (age, o) = match owed_for(&table, n, epoch) {
            Ok(x) => x,
            Err(e) => {
                first_err.get_or_insert(e);
                continue;
            }
        };
        let needed = u128::from(amount) + u128::from(o) + u128::from(fee);
        if closest.map_or(true, |(a, nd)| needed.saturating_sub(u128::from(n.amount)) < nd.saturating_sub(a)) {
            closest = Some((u128::from(n.amount), needed));
        }
        if u128::from(n.amount) >= needed {
            let class = match policy {
                SelectPolicy::AgeOneFirst => usize::from(age == 0),
                SelectPolicy::AgeZeroFirst => usize::from(age != 0),
            };
            if best[class].map_or(true, |(j, _, _)| n.amount < notes[j].amount) {
                best[class] = Some((i, age, o));
            }
        }
    }
    if let Some((index, age, o)) = best[0].or(best[1]) {
        // Under `--prefer-age-zero` the user asked for this note: the warning is for the one who was not asked (the only covering note).
        let warning = (age == 0 && policy == SelectPolicy::AgeOneFirst).then(|| AGE_ZERO_WARNING.to_string());
        return Ok(Selection { index, age, owed: o, fee, warning });
    }
    if closest.is_none() {
        if let Some(e) = first_err {
            return Err(e);
        }
    }
    let (closest_covers, needed) = closest.unwrap_or((0, u128::from(amount) + u128::from(fee)));
    Err(SendError::Insufficient { shortfall: needed - closest_covers, needed, closest_covers, fee })
}

/// Where the nullifier sits in a ONE-input payment's wire bytes: `root | nullifier | out0 | out1 | ...` (the layout
/// `pair_pay` writes, one 32-byte field element each). DW-231: ONE definition, read by `submit` and by
/// the transport, and pinned against a REAL payment by `tests/send.rs`, so a reorder of the wire fails a test instead of
/// recording the wrong nullifier as spent.
pub const WIRE_NULLIFIER: std::ops::Range<usize> = 32..64;

/// The nullifier of a finished payment's wire bytes, or `None` if they are too short to hold one.
pub fn wire_nullifier(wire: &[u8]) -> Option<Field> {
    wire.get(WIRE_NULLIFIER)?.try_into().ok()
}

/// The size of the SMALLEST payment on the wire: a repeat payment with one input, 751 B (D-904). The line the dust test and the preview's floor are drawn at: a
/// first payment carries 800 B more (`pair_pay::WIRE_LEN_FIRST`) and a payment's own fee is the floor of its own length.
pub fn wire_size() -> usize {
    crate::pair_pay::WIRE_LEN
}

/// The fee floor of a payment of `size` bytes (D-25): `bytes * FEE_PRICE_PER_BYTE`, a fixed constant, never a market.
pub fn fee_for_size(size: usize) -> u64 {
    u64::try_from(size as u128 * FEE_PRICE_PER_BYTE).expect("a fee fits in u64")
}

/// The root a membership proof leads to from `leaf`, hashing bottom level first (the tree's own convention, so a
/// proof that does not lead to its root is refused before any proving).
pub fn root_through(h: &mut Hasher, leaf: &Field, m: &Membership) -> Result<Field, crate::hash::HashError> {
    let mut cur = *leaf;
    for (level, sib) in m.path.iter().enumerate() {
        cur = if (m.index >> level) & 1 == 1 {
            h.sponge(&[crate::hash::tag("AGC/v1/node"), *sib, cur])?
        } else {
            h.sponge(&[crate::hash::tag("AGC/v1/node"), cur, *sib])?
        };
    }
    Ok(cur)
}

pub(crate) fn fresh_rseed() -> [u8; 32] {
    use rand::RngCore;
    let mut s = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut s);
    s
}

/// **Story 21.26a (DW-863): the recipient's output as only its sender knows it**: whom it pays (its two public keys: the sent record keeps no ML-KEM key), how much, and the
/// opening of its commitment, `commitment = note(recipient.pk, amount, enc::note_r(&rseed), stamp)`. The wire carries none of this in the clear. The wallet keeps it in its encrypted
/// store (`Store::record_sent`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paid {
    pub recipient: Address,
    pub amount: u64,
    pub rseed: [u8; 32],
    /// The epoch the output was created in.
    pub stamp: u32,
}

/// A finished payment. `wire` is the published wire format (751 or 1,551 B, Story 24.7a); nothing here has been sent anywhere.
#[derive(Clone, Debug)]
pub struct BuiltPayment {
    pub wire: Vec<u8>,
    /// The ten-word statement the proof verifies under (the wallet's own build of it).
    pub statement: crate::pair_pay::PairStatement,
    pub selection: Selection,
    pub nullifier: Field,
    /// The change note, for the wallet to keep once the chain has it (its position in the tree is not known yet).
    pub change_note: Note,
    /// The commitment randomness of each output (U-3: fresh for every output, never the spent note's).
    pub recipient_r: Field,
    pub change_r: Field,
    /// The commitments of the two outputs by ROLE, whichever slot each is in (the statement's are slots).
    pub recipient_commitment: Field,
    pub change_commitment: Field,
    pub warnings: Vec<String>,
    /// Story 21.26a: what the sender's store records of the recipient's output.
    pub paid: Paid,
}

static WRITTEN: AtomicU64 = AtomicU64::new(0);

/// Writes `wire` to `path` atomically (a 0600 sibling, fsynced, renamed, the directory fsynced). Story 3.7: the one writer of a payment file, for the
/// one-input and two-input payment alike.
pub fn write_wire(wire: &[u8], path: &Path) -> Result<(), SendError> {
    write_bytes(wire, path)
}

/// ⭐ Story 22.14: [`write_wire`] for a payment SEALED under the wallet's key (`seal::LocalKey`): the file holds the sealed bytes, written the same crash-safe way.
/// The outbox's writer; `write_wire` stays for a plain file (the tests, and files from before).
pub fn write_sealed(key: &crate::seal::LocalKey, wire: &[u8], path: &Path) -> Result<(), SendError> {
    write_bytes(&key.seal(wire), path)
}

fn write_bytes(wire: &[u8], path: &Path) -> Result<(), SendError> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let io = |e: std::io::Error| SendError::Io(format!("{}: {e}", path.display()));
    let name = path.file_name().ok_or_else(|| SendError::Io(format!("{}: not a file path", path.display())))?;
    let dir = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => Path::new("."),
    };
    let tmp = dir.join(format!(".{}.{}.{}.tmp", name.to_string_lossy(), std::process::id(), WRITTEN.fetch_add(1, Ordering::SeqCst)));
    let res = (|| {
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
        f.write_all(wire)?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)?;
        // The rename is durable only once the directory entry is.
        std::fs::File::open(dir)?.sync_all()
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res.map_err(io)
}

impl BuiltPayment {
    /// Story 21.26a: the record of this payment, built for `network`, as the sender's store keeps it (`Store::record_sent`).
    pub fn sent_record(&self, network: agc_constants::Network) -> crate::store::SentRecord {
        crate::store::SentRecord::new(&self.paid, self.recipient_commitment, self.change_commitment, &self.wire, network)
    }

    /// Write the finished payment to a file. ⛔ This writes; it does not submit (the wallet's route offers a payment it has written: `route.rs`).
    pub fn write_to(&self, path: &Path) -> Result<(), SendError> {
        write_wire(&self.wire, path)
    }
}

/// Build, prove and serialize one ONE-input payment (751 B, or 1,551 B for a first payment to a recipient): the one-input build alone; the default send with its two-input
/// fallback is [`build_payment_excluding`]. `notes` are the notes this wallet holds; `membership` says where one sits in the note tree. Refuses before proving: zero
/// amount, a city off the roster, a note that does not cover the cost (the shortfall is named), a membership proof that does not lead to its root. A prover fault is
/// surfaced and never retried around. Story 3.7 (DW-393): `exclude`, the wallet's award keys (`Store::award_pks`), is a PARAMETER, so no caller can reach this builder
/// without stating it.
#[allow(clippy::too_many_arguments)]
pub fn build_payment(
    h: &mut Hasher,
    keys: &Keys,
    payer: &mut Payer,
    notes: &[Note],
    exclude: &[Field],
    membership: &dyn Fn(&Note) -> Option<Membership>,
    req: &PaymentRequest,
    prover: &dyn crate::plonk_prover::PlonkProve,
) -> Result<BuiltPayment, SendError> {
    crate::pair_pay::build_payment_one(h, keys, payer, notes, exclude, membership, req, prover)
}

/// [`build_payment`] with the main output's slot named, 0 or 1 (Story 22.3): the seam for a test that needs an order. [`build_payment`] draws the slot at random
/// ([`crate::pair_pay::choose_slot`]); no production path calls this.
#[allow(clippy::too_many_arguments)]
pub fn build_payment_in_slot(
    h: &mut Hasher,
    keys: &Keys,
    payer: &mut Payer,
    notes: &[Note],
    exclude: &[Field],
    membership: &dyn Fn(&Note) -> Option<Membership>,
    req: &PaymentRequest,
    prover: &dyn crate::plonk_prover::PlonkProve,
    slot: usize,
) -> Result<BuiltPayment, SendError> {
    crate::pair_pay::build_payment_one_in_slot(h, keys, payer, notes, exclude, membership, req, prover, slot)
}

/// ⭐ **The wallet's default send**: never selects a note paid to one of `exclude` (the wallet's award keys: Story 9.13, W-1), and builds the ONE-input payment when one note
/// covers the cost, else the TWO-input payment when two do (each proved by its own pinned prover), else `Insufficient`. `payer` is the wallet's pair state: a recipient it
/// holds no confirmed pair with gets a first payment, with its handshake. Routed through `pair_pay::build_payment_plonk`, the one selection rule.
#[allow(clippy::too_many_arguments)]
pub fn build_payment_excluding(
    h: &mut Hasher,
    keys: &Keys,
    payer: &mut Payer,
    notes: &[Note],
    exclude: &[Field],
    membership: &dyn Fn(&Note) -> Option<Membership>,
    req: &PaymentRequest,
    one: &dyn crate::plonk_prover::PlonkProve,
    two: &dyn crate::plonk_prover::PlonkProve,
) -> Result<crate::pair_pay::BuiltPlonk, SendError> {
    crate::pair_pay::build_payment_plonk(h, keys, payer, notes, exclude, membership, req, one, two)
}

/// [`build_payment_excluding`] under the user's [`SpendSettings`] (Story 22.8): the selection policy, whether a tuple that owes nothing publishes the chosen city or a drawn one,
/// and the cities never drawn. [`build_payment_excluding`] is this with `SpendSettings::default()`.
#[allow(clippy::too_many_arguments)]
pub fn build_payment_excluding_with(
    h: &mut Hasher,
    keys: &Keys,
    payer: &mut Payer,
    notes: &[Note],
    exclude: &[Field],
    membership: &dyn Fn(&Note) -> Option<Membership>,
    req: &PaymentRequest,
    one: &dyn crate::plonk_prover::PlonkProve,
    two: &dyn crate::plonk_prover::PlonkProve,
    settings: &SpendSettings,
) -> Result<crate::pair_pay::BuiltPlonk, SendError> {
    crate::pair_pay::build_payment_plonk_with(h, keys, payer, notes, exclude, membership, req, one, two, settings)
}

/// Story 9.13 (D-141 2.4, W-2): spends ONE award (release) note, alone, entirely to this wallet's own address, publishing `city`, `owed` as the table gives and the
/// per-byte fee. `sk` is the award key `sk_C` (`Keys::award_secret`); it must open `note`. ⭐ No handshake (DW-1833) and a zero change that is a wallet rule (DW-2101).
/// Nothing here picks `city`: [`random_roster_city`] does, and a caller must not substitute the wallet's default.
#[allow(clippy::too_many_arguments)]
pub fn build_sweep(
    h: &mut Hasher,
    keys: &Keys,
    note: &Note,
    sk: &Field,
    epoch: u32,
    city: u32,
    membership: &dyn Fn(&Note) -> Option<Membership>,
    prover: &dyn crate::plonk_prover::PlonkProve,
) -> Result<BuiltPayment, SendError> {
    crate::pair_pay::build_sweep_one(h, keys, note, sk, epoch, city, membership, prover)
}

/// ⭐ **Story 22.12 (D-836, T4): the ONE predicate for a note an ordinary payment never picks.** A note paid to any key but the wallet's address key is a one-time note (an award's
/// release, a coinbase, a Foundation payment): its secret is not `sk`, so no ordinary payment can spend it, and it is swept alone. (Design (c) of D-913: if Story 22.13 ever lets
/// such a note be spent in a real payment, this predicate is the one place the exclusion is lifted.)
///
/// **Why `pk != address` does not catch an ordinary note.** Every ordinary note the wallet stores carries the address key: an encrypted find is recorded under it (`scan.rs`), `import-note`
/// builds its opening with it (`import.rs`), and the change of an ordinary payment keeps the spent note's key (`pair_pay.rs`: `Note { pk: note.pk, .. }`), which is the address key. The only
/// other change is a sweep's, worth 0 and sealed to a key nobody holds, so it is never found. **Maturity needs no check here either:** a coinbase's leaf is appended only at height
/// `h + AGC_COINBASE_MATURITY` (`blocks/agc_block/notes.rs`), so the wallet is never served a coinbase note the node would refuse as immature.
pub fn is_one_time(note: &Note, address_pk: &Field) -> bool {
    note.pk != *address_pk
}

/// ⭐ Story 22.12: the `exclude` list of every ordinary selection: the wallet's bound award keys, then the key of every held note that is a one-time note
/// ([`is_one_time`]), each once. The award keys come first and keep their order.
pub fn exclusions(notes: &[Note], address_pk: &Field, award_pks: &[Field]) -> Vec<Field> {
    let mut out: Vec<Field> = award_pks.to_vec();
    let mut seen: std::collections::HashSet<Field> = out.iter().copied().collect();
    for n in notes {
        if is_one_time(n, address_pk) && seen.insert(n.pk) {
            out.push(n.pk);
        }
    }
    out
}

/// ⭐ **Story 22.8 (D-836): a city drawn uniformly from the roster cities that are live, never one of `removed`.** `removed` entries at or above [`ROSTER_SIZE`] name no roster city
/// and are ignored. `gen_range` rejects, so there is no modulo bias. `Err(NoLiveCity)` if every roster city is removed.
pub fn draw_live_city_from<R: rand::Rng + ?Sized>(rng: &mut R, removed: &[u32]) -> Result<u32, SendError> {
    let mut gone = vec![false; ROSTER_SIZE as usize];
    let mut live = ROSTER_SIZE as usize;
    for &c in removed {
        if let Some(slot) = gone.get_mut(c as usize) {
            if !*slot {
                *slot = true;
                live -= 1;
            }
        }
    }
    if live == 0 {
        return Err(SendError::NoLiveCity);
    }
    if live == ROSTER_SIZE as usize {
        return Ok(rng.gen_range(0..ROSTER_SIZE));
    }
    let nth = rng.gen_range(0..live);
    Ok((0..ROSTER_SIZE).filter(|c| !gone[*c as usize]).nth(nth).expect("nth < the count of live cities"))
}

/// [`draw_live_city_from`] over the operating system's CSPRNG (W-2). If every city is removed (a node's claim; the chain would refuse the draw) it draws from the whole roster:
/// the caller that must not do that calls [`draw_live_city_from`].
pub fn draw_live_city(removed: &[u32]) -> u32 {
    use rand::Rng;
    draw_live_city_from(&mut rand::rngs::OsRng, removed).unwrap_or_else(|_| rand::rngs::OsRng.gen_range(0..ROSTER_SIZE))
}

/// A city drawn uniformly from the whole roster by the operating system's CSPRNG (W-2): [`draw_live_city`] with nothing removed.
pub fn random_roster_city() -> u32 {
    draw_live_city(&[])
}

/// ⭐ **Story 22.8: the one place that says which city a tuple publishes.** A tuple that owes something publishes the `chosen` city. A tuple that owes nothing credits no city, so
/// its city is free: it is drawn here, on its own, from the live cities, unless the user passed `--publish-my-city`.
pub struct CityDraw<'a> {
    pub settings: &'a SpendSettings,
    pub rng: &'a mut dyn rand::RngCore,
}

impl CityDraw<'_> {
    /// The city a tuple with this `owed` publishes.
    pub fn city_for(&mut self, owed: u64, chosen: u32) -> Result<u32, SendError> {
        if owed > 0 || self.settings.publish_own_city {
            Ok(chosen)
        } else {
            draw_live_city_from(&mut *self.rng, &self.settings.removed)
        }
    }
}

/// What `wallet sweep` will do, before any proving: which award note, the age and `owed` it will publish, and a plain message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SweepPlan {
    /// Index into the notes handed to [`plan_sweep`].
    pub note_index: usize,
    pub age: u32,
    pub owed: u64,
    pub fee: u64,
    /// What reaches the wallet's own address: amount - owed - fee.
    pub receives: u64,
    pub city: u32,
    pub message: String,
}

/// Picks the first note paid to one of `award_pks` that a sweep can still pay for, and a random city. Refuses with `NoAwardNote` if none.
pub fn plan_sweep(notes: &[Note], award_pks: &[Field], epoch: u32) -> Result<SweepPlan, SendError> {
    plan_sweep_with(notes, award_pks, epoch, &[])
}

/// [`plan_sweep`] drawing the city from the live cities, never one of `removed` (Story 22.8): the same draw as a payment's tuple that owes nothing, so a sweep's city and an
/// age-0 payment's city are drawn alike.
pub fn plan_sweep_with(notes: &[Note], award_pks: &[Field], epoch: u32, removed: &[u32]) -> Result<SweepPlan, SendError> {
    let table = k_table().map_err(SendError::Io)?;
    let fee = fee_for_size(wire_size());
    let mut first_err: Option<SendError> = None;
    let mut any = false;
    for (i, n) in notes.iter().enumerate().filter(|(_, n)| award_pks.contains(&n.pk)) {
        any = true;
        let (age, o) = match owed_for(&table, n, epoch) {
            Ok(x) => x,
            Err(e) => {
                first_err.get_or_insert(e);
                continue;
            }
        };
        let cost = u128::from(o) + u128::from(fee);
        if u128::from(n.amount) <= cost {
            first_err.get_or_insert(SendError::Insufficient {
                shortfall: cost + 1 - u128::from(n.amount),
                needed: cost + 1,
                closest_covers: u128::from(n.amount),
                fee,
            });
            continue;
        }
        let city = draw_live_city_from(&mut rand::rngs::OsRng, removed)?;
        let message = if age == 0 {
            format!("This sweep publishes owed 0 and city {city}, drawn at random from the cities live now. What looks alike across a sweep and every other spend of a note received this epoch is those two fields; the epoch the payment names and the root it proves against still show roughly when it was made.")
        } else {
            format!("This release is {age} epoch(s) old, so this sweep publishes owed {o} (the age itself is not published, but owed depends on the note's amount and its age, so it narrows the amount). Sweeping in the epoch of the release publishes owed 0. City {city}, drawn at random from the cities live now.")
        };
        return Ok(SweepPlan { note_index: i, age, owed: o, fee, receives: n.amount - o - fee, city, message });
    }
    if !any {
        return Err(SendError::NoAwardNote);
    }
    Err(first_err.expect("an award note was seen and not planned, so an error was kept"))
}
