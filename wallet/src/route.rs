//! Story 3.7: **the wallet's routes through a real node**, as library functions the CLI calls (`main.rs` is a thin shell) and the node's end-to-end test
//! calls: scan a node into the store (which keeps the wallet's own note tree, `tree.rs`), and send (and sweep) from what the store holds, with no test
//! source, mirror or data-directory read in the path.
//!
//! # Send, in order (nothing is offered to a node before the payment exists on disk)
//!
//! 1. **Scan** the node ([`scan_node`]): the store is brought to the node's tip and its note tree is checked against the node's note root. A node that
//!    serves no root, or whose root the wallet's tree does not reach, is refused here and nothing is built. After it the wallet lets go what is due
//!    ([`release_due`]), and `send` stops here where that scan is the first to show a refused or let-go payment mined, or where a refused payment is still
//!    held ([`refused_stop`]).
//! 2. **Select** from [`spendable`]: the held notes whose nullifier is not recorded as spent and not in the outbox or `outbox/refused/`, with the wallet's award keys
//!    excluded. ⭐ ONE selection rule: the preview ([`preview_send`], `value::preview`) and the builder (`send::build_payment_excluding`) both call
//!    `send::select_note_excluding` over this same list with this same exclusion, so they pick the same note, and neither ever picks an award note (DW-391,
//!    DW-393). A note whose payment is still in the outbox is not picked a second time.
//! 3. **Build** the payment from the wallet's OWN membership path (`Store::membership`): the one-input payment (751 B; 1,551 B when it carries a handshake), or the two-input payment (793 / 1,593 B) when no single
//!    note covers (`pair_pay::build_payment_plonk` is the rule; both notes are proved under the one root of the wallet's tree).
//! 4. **Record** whom it pays, how much and the opening of that output in the wallet's encrypted store (`Store::record_sent`, Story 21.26a); where that
//!    save fails, nothing is written or offered. Then **write** it to the outbox, a directory beside the wallet file (`docs/wallet/wallet-ux.md` section 6.4),
//!    before anything is offered. ⛔ This story never deletes from it; archiving and the status command are Story 16.6's.
//! 5. **Offer** it ([`offer`]): the node is asked where the payment is FIRST. A coin it says is pending or in a block is never offered again, so a retry
//!    after a timeout that left the payment in the node's pool is never a `NullifierConflict` (DW-268). What is said depends on WHOSE payment the node says
//!    that is (Story 21.3): these bytes, a different payment of the coin, or no word on which. Otherwise it is submitted, and the node's answer is the
//!    node's own words.
//!
//! # A refusal is one node's word (Story 21.10, D-835)
//!
//! A refused payment moves to `outbox/refused/` and **still holds its note**: the node, or whoever received the bytes, may still put them in a block. It, and a
//! payment no node answered, are let go by ONE rule ([`hold_of`], [`release_due`]), which reads the wallet's own scan and nothing a node says: its checked tip
//! is at least `moved_at + RELEASE_WAIT` (the root window and a margin of about an hour), where `moved_at` is the first block after the payment was built that added a leaf to the note tree
//! (`store::Anchor`). ⚠️ That is when no block ADDED to the scanned chain can take the bytes; a reorganisation of 62 blocks or more at the earliest release
//! still can (`docs/wallet/wallet-ux.md` section 6.9). The node counts its window from the LAST height at which the payment's root was current, which is the block before `moved_at`, so the
//! wallet lets go 62 blocks after the node's last acceptance at the earliest. Never where the anchor is missing or orphaned. The one other way is a payment
//! whose epoch the wallet can itself show has passed ([`epoch_has_passed`]), when a node refuses it on `send` or `sweep`. A released file moves to
//! `outbox/abandoned/`, never deleted, and the scan's watch goes on reading it there.
//!
//! No node's word about a window or a tip is read, but both releases rest on the chain the user's own node served and the wallet scanned: the wallet checks
//! no proof of work (D-803), so a node that serves an invented chain can bring a release early.
//!
//! ⭐ **`send` builds nothing while a refused payment is still held** ([`refused_stop`]), unless the wallet's scan records it as mined in a checked block.
//! Holding its coin alone would make the commonest retry take ANOTHER coin, and a node that relayed the "refused" bytes could then get both mined. `sweep`
//! is not stopped by it: a sweep pays only the wallet itself.
use crate::enc::ScanKey;
use crate::grpc::{GrpcChainSource, GrpcTransport, PaymentState, SpentBy};
use crate::hash::{Field, Hasher};
use crate::inclusion::{Fact, PaymentKey, PaymentRecord};
use crate::keys::Keys;
use crate::pair::PairAddress;
use crate::note::Note;
use crate::pair_pay::{shape_of_len, BuiltPlonk, Shape};
use crate::plonk_prover::{Circuit, PinnedProver, PlonkProve, Witness, PlonkProof};
use crate::scan::{self, ScanFailed, ScanReport};
use crate::send::{self, Membership, PaymentRequest, SendError, SpendSettings};
use crate::store::{Store, StoreError, ROLLBACK_CAP};
use crate::submit::{PendingIs, SubmitError, Transport, TransportError};
use crate::value::{self, Preview};
use crate::view::{epoch_of_height, ROOT_WINDOW_LEN};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// The file extension of a payment in the outbox.
pub const OUTBOX_EXTENSION: &str = "agcpay";

/// The outbox: a directory named `outbox` beside the wallet file.
pub fn outbox_dir(wallet_file: &Path) -> PathBuf {
    let dir = match wallet_file.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => Path::new("."),
    };
    dir.join("outbox")
}

/// The archive: a directory named `archive` beside the wallet file and the outbox (Story 16.6, D-803 2a). Payments the wallet's own scan decided move here (Story 21.9); nothing in
/// this crate deletes from it. (`submit::archive_dir_of` gives the same place for a file in the outbox.)
pub fn archive_dir(wallet_file: &Path) -> PathBuf {
    let dir = match wallet_file.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => Path::new("."),
    };
    dir.join("archive")
}

/// The name of a payment: the first 8 bytes of the sha256 of its wire bytes, in hex. ⭐ Story 22.14: this is the payment's id in the wallet's encrypted store
/// (`SentRecord::payment`) and the name of a PLAIN file (one written before the story); it is NOT the name the wallet gives a file now ([`sealed_outbox_file`]),
/// because anyone can compute it for every payment on the chain.
pub fn payment_name(wire: &[u8]) -> String {
    let digest = Sha256::digest(wire);
    digest[..8].iter().map(|b| format!("{b:02x}")).collect()
}

/// The name of a PLAIN outbox file: [`payment_name`]. Kept for the files written before Story 22.14 and for the tests; the wallet writes [`sealed_outbox_file`].
pub fn outbox_file(dir: &Path, wire: &[u8]) -> PathBuf {
    dir.join(format!("{}.{OUTBOX_EXTENSION}", payment_name(wire)))
}

/// ⭐ Story 22.14: the outbox file a payment is written to: named by [`crate::seal::keyed_name`] (a hash keyed by the wallet's key), so the same payment is the same
/// file for this wallet and no one else can match the name to a payment of the chain.
pub fn sealed_outbox_file(key: &crate::seal::LocalKey, dir: &Path, wire: &[u8]) -> PathBuf {
    dir.join(format!("{}.{OUTBOX_EXTENSION}", crate::seal::keyed_name(key, wire)))
}

/// The nullifiers a payment's wire bytes spend: one for a one-input payment (751 or 1,551 B), two for a two-input one (793 or 1,593 B) (`pair_pay`'s layouts). Any other length is `None`.
fn nullifiers_of(wire: &[u8]) -> Option<Vec<Field>> {
    let at = |from: usize| -> Field { wire[from..from + 32].try_into().expect("32 bytes") };
    match shape_of_len(wire.len())?.0 {
        Shape::One => Some(vec![at(crate::pair_pay::OFF_NULLIFIER)]),
        Shape::Two => Some(vec![at(crate::pair_pay::OFF2_NULLIFIER_A), at(crate::pair_pay::OFF2_NULLIFIER_B)]),
    }
}

/// The subdirectory of the outbox a refused payment is kept in. Its notes are held like the outbox's own (Story 21.10).
const REFUSED: &str = "refused";
/// The subdirectory of the outbox a payment that was let go is kept in, by `abandon` or by the release rule. Its notes are held no longer.
const ABANDONED: &str = "abandoned";

/// Whether the payment file at `path` was refused or let go (it sits in `refused/` or `abandoned/`).
pub fn is_set_aside(path: &Path) -> bool {
    path.parent().and_then(Path::file_name).is_some_and(|d| d == REFUSED || d == ABANDONED)
}

/// The `.agcpay` entries of `dir`, in name order. A missing directory has none.
fn payment_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("{}: {e}", dir.display())),
    };
    let mut out = Vec::new();
    for entry in entries {
        let path = entry.map_err(|e| format!("{}: {e}", dir.display()))?.path();
        if path.extension().is_some_and(|x| x == OUTBOX_EXTENSION) {
            out.push(path);
        }
    }
    out.sort();
    Ok(out)
}

/// The nullifiers of every payment in the outbox and in its `refused/` directory: the notes whose spend is on disk and may still be mined (Story 21.10: a
/// refusal is one node's word, so a refused payment holds its note until [`release_due`] or `abandon` moves it away). A missing directory holds none. A
/// `*.agcpay` file that is not a payment (a length that is none of the four payment lengths) is an ERROR naming the file, never skipped: a note it might pin would be offered
/// again.
///
/// ⭐ Story 22.14: a sealed file is opened with `key`; with `None` it is an error that says it is sealed, never "not a payment". A plain file reads as it is.
pub fn pending_nullifiers(dir: &Path, key: Option<&crate::seal::LocalKey>) -> Result<Vec<Field>, String> {
    let mut out = Vec::new();
    for path in payment_files(dir)?.into_iter().chain(payment_files(&dir.join(REFUSED))?) {
        match crate::seal::read_payment_file(&path, key).map_err(|e| e.words(&path))? {
            crate::seal::Opened::Payment(wire) => out.extend(nullifiers_of(&wire).ok_or_else(|| crate::words::not_a_payment(&path, wire.len()))?),
            crate::seal::Opened::NotAPayment(len) => return Err(crate::words::not_a_payment(&path, len)),
        }
    }
    Ok(out)
}

/// The epoch a payment's bytes claim.
fn payment_epoch(wire: &[u8]) -> Option<u32> {
    let at = match shape_of_len(wire.len())?.0 {
        Shape::One => crate::pair_pay::OFF_EPOCH,
        Shape::Two => crate::pair_pay::OFF2_EPOCH,
    };
    Some(u32::from_le_bytes(wire[at..at + 4].try_into().expect("4 bytes")))
}

/// **The margin past the root window (D-919 item 5, DW-1508), in blocks: about one hour.** Without it a payment is let go one block after the last one that could
/// hold it, so a reorganisation two blocks deep could still mine it, after its coin had paid again. A wallet's rule, not consensus.
pub const RELEASE_MARGIN: u64 = 60;
/// How many blocks past `moved_at` the wallet's checked tip must be before a payment is let go.
pub const RELEASE_WAIT: u64 = ROOT_WINDOW_LEN + RELEASE_MARGIN;

/// **What the release rule says of a refused or unanswered payment** ([`hold_of`]). Every variant but [`Hold::Due`] holds its note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    /// The wallet's checked tip has passed the window: the payment is let go by the next [`release_due`].
    Due,
    /// The root has moved on; this many more blocks must pass the wallet's checked tip.
    Waiting { blocks: u64 },
    /// No block the wallet scanned since it built the payment has added a leaf: the payment's root is still current, however many blocks have passed.
    RootCurrent,
    /// The scan was rolled back below the block the payment was built at. Never let go by the window.
    Orphaned,
    /// No record of where the payment was built (an older version, another wallet file, a restore). Never let go by the window.
    NoAnchor,
    /// The wallet's own scan records the payment in the block at this height, at or below the last one whose note root a scan checked: it was mined.
    Mined { height: u64 },
    /// The scan records the payment in the block at this height, above the last block whose note root a scan checked: not counted as mined yet, and never
    /// let go on it.
    MinedUnchecked { height: u64 },
}

/// **Story 21.10 (D-835): THE one release rule**, for a refused payment and an unanswered one alike. It reads `store` (the wallet's own scan: its checked tip,
/// what it recorded of the payment, the payment's anchor) and the payment's bytes. ⛔ No node's word about a tip, a window or the payment is an input. The
/// wait is [`RELEASE_WAIT`], compiled in. The tip is the last block whose note root a scan checked: never above the scanned tip, so never earlier.
/// What the store holds is the chain the user's own node served: no proof of work is checked (D-803).
pub fn hold_of(store: &Store, wire: &[u8]) -> Hold {
    if let Some(record) = record_of(store, wire) {
        if matches!(record.fact, Fact::Included { .. }) {
            let height = record.height;
            return if record.checked { Hold::Mined { height } } else { Hold::MinedUnchecked { height } };
        }
    }
    let Some(anchor) = store.anchor_of(&payment_name(wire)) else { return Hold::NoAnchor };
    if anchor.orphaned {
        return Hold::Orphaned;
    }
    let Some(moved_at) = anchor.moved_at else { return Hold::RootCurrent };
    let tip = store.tree_verified_height().unwrap_or(0);
    match moved_at.saturating_add(RELEASE_WAIT).saturating_sub(tip) {
        0 => Hold::Due,
        blocks => Hold::Waiting { blocks },
    }
}

/// What the wallet's own scan records of the payment with these bytes.
fn record_of(store: &Store, wire: &[u8]) -> Option<PaymentRecord> {
    PaymentKey::of(wire).and_then(|k| store.payment_record(&k))
}

/// [`record_of`] for the payment file at `path`. `None` too for a file that is not the size of a payment.
pub fn record_of_file(store: &Store, path: &Path) -> Result<Option<PaymentRecord>, String> {
    let key = store.local_key().map_err(|e| e.to_string())?;
    Ok(read_payment(path, Some(&key))?.and_then(|wire| record_of(store, &wire)))
}

/// The bytes of the payment file at `path` (sealed or plain, Story 22.14), or `None` for a file that is not a payment once opened (its size is checked before it
/// is read, so a huge file or a device is never pulled into memory).
fn read_payment(path: &Path, key: Option<&crate::seal::LocalKey>) -> Result<Option<Vec<u8>>, String> {
    match crate::seal::read_payment_file(path, key).map_err(|e| e.words(path))? {
        crate::seal::Opened::Payment(wire) => Ok(Some(wire)),
        crate::seal::Opened::NotAPayment(_) => Ok(None),
    }
}

/// Every payment the release rule speaks of, with what it says: each one in `refused/`, and each one in the outbox whose offer is not settled.
pub fn held(store: &Store, outbox: &Path) -> Result<Vec<(PathBuf, Hold)>, String> {
    let key = store.local_key().map_err(|e| e.to_string())?;
    let unanswered = payment_files(outbox)?.into_iter().filter(|p| is_unanswered(p));
    let mut out = Vec::new();
    for path in unanswered.chain(payment_files(&outbox.join(REFUSED))?) {
        if let Some(wire) = read_payment(&path, Some(&key))? {
            let hold = hold_of(store, &wire);
            out.push((path, hold));
        }
    }
    Ok(out)
}

/// **`send`'s stop for a refused payment (Story 21.10):** the first payment in `outbox/refused/` that the wallet's scan does not record as mined in a checked
/// block, and how many more there are. `None`: no refused payment stops a `send`. Every file in `refused/` holds its coin, whatever else is true of it, so
/// one with no anchor, an orphaned one and one that could not be moved away all stop it. `abandoned/` stops nothing.
pub fn refused_stop(store: &Store, outbox: &Path) -> Result<Option<SendStop>, String> {
    let dir = outbox.join(REFUSED);
    let mut stopping = held(store, outbox)?.into_iter().filter(|(path, hold)| path.parent() == Some(dir.as_path()) && !matches!(hold, Hold::Mined { .. }));
    Ok(stopping.next().map(|(kept, hold)| SendStop::RefusedHeld { kept, hold, more: stopping.count(), undone: Vec::new() }))
}

/// A payment [`release_due`] let go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Released {
    /// Where the file was.
    pub was: PathBuf,
    /// Where it is kept now, in `outbox/abandoned/`.
    pub kept: PathBuf,
    /// It was in the outbox with an offer no node's answer had settled (otherwise it was in `refused/`).
    pub unanswered: bool,
    /// The block the wallet's scan records as spending a coin of this payment without holding it: that coin is not free.
    pub spent_elsewhere: Option<u64>,
}

/// A payment file that was to move and could not. It stays where it was, holds its coin, and keeps its unanswered marker if it had one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotMoved {
    pub file: PathBuf,
    /// The directory it was to move to.
    pub to: PathBuf,
    pub why: String,
    /// It is in the outbox with an offer that is not settled, so nothing else is built.
    pub unanswered: bool,
}

/// What [`release_due`] did: what it let go, and what it was to let go and could not move.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Releases {
    pub released: Vec<Released>,
    pub not_moved: Vec<NotMoved>,
}

/// **Lets go every payment [`hold_of`] says is due**: the file moves (never deleted) to `outbox/abandoned/`, its unanswered marker goes, and its notes are
/// held no longer. Call it after a scan, on the wallet's own store, never on a second node's copy of it. A file that cannot be moved stays, holds, and is
/// returned with the reason.
pub fn release_due(store: &Store, outbox: &Path) -> Result<Releases, String> {
    let mut out = Releases::default();
    let key = store.local_key().map_err(|e| e.to_string())?;
    for (was, hold) in held(store, outbox)? {
        if hold != Hold::Due {
            continue;
        }
        let unanswered = is_unanswered(&was);
        // A file that cannot be read now is reported like one that cannot be moved: returning here would drop what this call has already let go.
        let wire = match read_payment(&was, Some(&key)) {
            Ok(wire) => wire,
            Err(why) => {
                out.not_moved.push(NotMoved { file: was, to: outbox.join(ABANDONED), why, unanswered });
                continue;
            },
        };
        let spent_elsewhere = match wire.and_then(|wire| record_of(store, &wire)) {
            Some(r) if r.fact == Fact::Superseded => Some(r.height),
            _ => None,
        };
        match move_aside(outbox, &was, ABANDONED) {
            Ok(kept) => {
                clear_unanswered(&was);
                out.released.push(Released { was, kept, unanswered, spent_elsewhere });
            },
            Err(why) => out.not_moved.push(NotMoved { file: was, to: outbox.join(ABANDONED), why, unanswered }),
        }
    }
    Ok(out)
}

/// Where a payment file stands, as THIS wallet's directories say it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Directly in this wallet's outbox, where its coin is held.
    Outbox { unanswered: bool },
    /// In this wallet's `outbox/refused/`, where its coin is held.
    Refused,
    /// In this wallet's `outbox/abandoned/`, where it holds no coin.
    Abandoned,
    /// Anywhere else: nothing is known of its coin from where it is.
    Elsewhere,
}

/// [`Place`] of `payment` for the wallet whose outbox is `outbox`. A directory of the same name that is not this wallet's is [`Place::Elsewhere`].
pub fn place_of(payment: &Path, outbox: &Path) -> Place {
    let parent = parent_of(payment);
    if same_dir(parent, outbox) {
        Place::Outbox { unanswered: is_unanswered(payment) }
    } else if same_dir(parent, &outbox.join(REFUSED)) {
        Place::Refused
    } else if same_dir(parent, &outbox.join(ABANDONED)) {
        Place::Abandoned
    } else {
        Place::Elsewhere
    }
}

fn parent_of(payment: &Path) -> &Path {
    payment.parent().map(|p| if p.as_os_str().is_empty() { Path::new(".") } else { p }).unwrap_or(Path::new("."))
}

fn same_dir(a: &Path, b: &Path) -> bool {
    matches!((std::fs::canonicalize(a), std::fs::canonicalize(b)), (Ok(a), Ok(b)) if a == b)
}

/// **Whether no block that can still be appended to the chain can take a payment of `epoch`**, for a wallet whose checked tip is `checked_tip`. The node's
/// rule (`validation/payment/mod.rs`, step 4): a payment enters only a block whose own epoch, `epoch_at_height_in(height, blocks_per_epoch)`, is the
/// payment's. `view::epoch_of_height` is that function over the same constant. A reorganisation reaches at most [`ROLLBACK_CAP`] blocks (the node's rewind
/// cap) below the tip, so the lowest height a block can still be appended at is `checked_tip - ROLLBACK_CAP + 1`; epochs only rise with height.
pub fn epoch_has_passed(network: agc_constants::Network, checked_tip: u64, epoch: u32) -> bool {
    epoch_of_height(network, checked_tip.saturating_sub(ROLLBACK_CAP).saturating_add(1)) > epoch
}

#[derive(Debug, thiserror::Error)]
pub enum RouteError {
    #[error("{0}")]
    Scan(#[from] ScanFailed),
    #[error("{0}")]
    Node(String),
    #[error("{0}")]
    Store(#[from] StoreError),
    #[error("{0}")]
    Send(#[from] SendError),
    #[error("{0}")]
    Io(String),
}

/// Scans `node` into `store`: the notes found, and the wallet's own note tree checked against the node's root. The scan key is the wallet's address
/// key and every award key it has bound (Story 9.13).
pub fn scan_node(node: &str, network: agc_constants::Network, store: &mut Store, keys: &Keys, h: &mut Hasher) -> Result<ScanReport, RouteError> {
    scan_node_with(node, false, network, store, keys, h, 0)
}

/// [`scan_node`] where `allow_plaintext` is the user's explicit `--allow-plaintext` (Story 16.6, D-803 2b): without it a node that is not loopback is refused
/// before any connection.
///
/// **Story 16.38 (DW-1024): `network` is the wallet's OWN network**, which fixes the first leaf of the note tree the scan builds (compiled in, never the node's word).
///
/// ⭐ **Story 22.9 (L12): `bucket` is the user's `--scan-bucket`** (0: none, the 16-block bucket of the pass-1 window): the scan starts from the start of the bucket that holds
/// its resume height and reads the blocks below it again, so the node learns where this wallet stopped only to within a bucket.
pub fn scan_node_with(
    node: &str,
    allow_plaintext: bool,
    network: agc_constants::Network,
    store: &mut Store,
    keys: &Keys,
    h: &mut Hasher,
    bucket: u64,
) -> Result<ScanReport, RouteError> {
    scan_node_founder(node, allow_plaintext, network, store, keys, h, bucket, false)
}

/// ⭐ **Story 21.31 (D-835, D-915): [`scan_node_with`], holding the chain to the founder checkpoint recorded beside the wallet file** (`founder.rs`). With `ask` (a
/// `scan` or `rescan`), the node's `GetAgcFounderCheckpoint` is asked ONCE first (an empty request, the same for every wallet), what it serves is checked against the
/// key compiled into this wallet and offered to the record, and the report carries what the checkpoint says of the chain scanned. Without it (a `send`, a `sweep`)
/// no route is asked and nothing is said: a held binding checkpoint is still enforced. A wallet file with no record beside it scans as before. The second node's
/// copy is scanned by [`scan_node_copy`], held to the ORIGINAL wallet's record.
#[allow(clippy::too_many_arguments)]
pub fn scan_node_founder(
    node: &str,
    allow_plaintext: bool,
    network: agc_constants::Network,
    store: &mut Store,
    keys: &Keys,
    h: &mut Hasher,
    bucket: u64,
    ask: bool,
) -> Result<ScanReport, RouteError> {
    let own = store.path().to_path_buf();
    scan_node_held(node, allow_plaintext, network, store, keys, h, bucket, ask, &own, true)
}

/// ⭐ **Story 21.31: `scan --second-node`'s scan of a COPY of the wallet file** (at another path, so no record lies beside it): held to the founder checkpoint recorded
/// beside the ORIGINAL wallet file `wallet`, which this scan never writes. No route is asked: a binding checkpoint binds the second node's chain as it binds the first's.
#[allow(clippy::too_many_arguments)]
pub fn scan_node_copy(
    node: &str,
    allow_plaintext: bool,
    network: agc_constants::Network,
    store: &mut Store,
    keys: &Keys,
    h: &mut Hasher,
    bucket: u64,
    wallet: &Path,
) -> Result<ScanReport, RouteError> {
    scan_node_held(node, allow_plaintext, network, store, keys, h, bucket, false, wallet, false)
}

/// The scan of [`scan_node_founder`] and [`scan_node_copy`]: `record` is the wallet file beside which the founder record lies, `write` whether a changed record is written.
#[allow(clippy::too_many_arguments)]
fn scan_node_held(
    node: &str,
    allow_plaintext: bool,
    network: agc_constants::Network,
    store: &mut Store,
    keys: &Keys,
    h: &mut Hasher,
    bucket: u64,
    ask: bool,
    record: &Path,
    write: bool,
) -> Result<ScanReport, RouteError> {
    let key = ScanKey::from_keys(keys)
        .ok_or_else(|| RouteError::Node("this wallet's own key-exchange key is not a Grumpkin point, so it cannot scan".into()))?
        .with_award_pks(store.award_pks()?)
        .with_foundation_next(store.foundation_next());
    let mut source = GrpcChainSource::new_with(node, allow_plaintext).map_err(|e| RouteError::Node(format!("{e:?}")))?.with_network(network).with_scan_bucket(bucket);
    // Story 21.22: a spend recorded since the last command frees its path BEFORE the blocks are read, so a note in them can have it.
    drop_spent_paths(store, h, keys)?;
    // ⭐ Story 21.21 (T5): the node these blocks came from is written down, so `list` (which asks no node) can name the word its total rests on. A scan that
    // stopped after it committed a block names the node too: those blocks are that node's.
    let before = store.last_scanned_height();
    // Story 21.31: the founder checkpoint this wallet holds (`founder::Pass`, where the logic is: this file only names it). With `ask`, the node's route is asked once.
    let ask_node = || match GrpcTransport::new_with(node, allow_plaintext) {
        Ok(t) => t.with_network(network).founder_checkpoint(),
        Err(crate::submit::TransportError::Rejected(m) | crate::submit::TransportError::Unreachable(m) | crate::submit::TransportError::Malformed(m) | crate::submit::TransportError::Protocol(m)) => {
            crate::founder::Served::Failed(m)
        },
    };
    let pass = crate::founder::Pass::with_record(
        store,
        network,
        ask.then_some(&ask_node as &dyn Fn() -> crate::founder::Served),
        &crate::words::your_node(node),
        record,
        write,
    );
    let pin = pass.pin();
    let scanned = scan::sync_pinned(store, &key, &mut source, h, pin);
    let result = pass.after_scan(scanned, store);
    if result.is_ok() {
        // ⭐ Story 22.12: a Foundation payee a scan found beyond the counter raises it, so `foundation-pk` never hands out a key that was already paid. Only a scan that
        // succeeded raises it, and a failed save is an error, not a silent loss.
        store.raise_foundation_next(key.foundation_next())?;
        store.set_scanned_from(node)?;
    } else if store.last_scanned_height() != before {
        // A scan that stopped after it committed blocks may have committed a Foundation payment in them, and the next scan resumes PAST those blocks, so it would never
        // raise the counter for it: raise it here too. Raising is always safe (a skipped index is a gap, never a reused key); the scan's own error is the one reported.
        let _ = store.raise_foundation_next(key.foundation_next());
        let _ = store.set_scanned_from(node);
    }
    Ok(result?)
}

/// What an ordinary payment may be built from, and what it must never pick.
#[derive(Clone, Debug)]
pub struct Spendable {
    /// The held notes whose spend is neither recorded nor in the outbox. Award (release) notes are IN this list, by `pk`, and are kept out of every
    /// selection by `award_pks`, so a caller cannot forget the exclusion by building from a filtered list.
    pub notes: Vec<Note>,
    /// The wallet's bound award keys (`Store::award_pks`) and, since Story 22.12, the key of every held one-time note ([`send::exclusions`]): the `exclude` of every ordinary selection.
    pub award_pks: Vec<Field>,
    /// ⭐ **Story 21.21 (D-835, T5): the commitments of the notes in `notes` that are ARRIVING**: found in a block fewer than [`crate::words::RECEIVE_DEPTH`] blocks (1,440, the
    /// node's rewind cap, `docs/mechanisms.md` section 2, quoted here and defined there) below the last block this wallet scanned. An arriving note stays spendable
    /// (a change note arrives in the same block as its payment); [`prefer_settled`] only tries the others first.
    pub arriving: Vec<Field>,
}

impl Spendable {
    /// `notes` less the arriving ones.
    pub fn settled_notes(&self) -> Vec<Note> {
        self.notes.iter().filter(|n| !self.arriving.contains(&n.commitment)).cloned().collect()
    }
}

/// ⭐ **Story 21.21: the one selection preference. Settled notes first, arriving notes only if they must pay.** `f` is a selection (or a build, which selects before it
/// proves) over a note list; it is called on the settled notes, and ONLY when that is refused as `Insufficient` (the settled ones cannot cover the payment, alone or as a
/// pair) over all of them. Prefer, never exclude: a payer whose change just arrived is not frozen. A payment built on an arriving note that a reorganisation removes
/// is released by Story 21.10's window (`release_due`), not here.
pub fn prefer_settled<T>(view: &Spendable, mut f: impl FnMut(&[Note]) -> Result<T, SendError>) -> Result<T, SendError> {
    if view.arriving.is_empty() {
        return f(&view.notes);
    }
    match f(&view.settled_notes()) {
        Err(SendError::Insufficient { .. }) => f(&view.notes),
        other => other,
    }
}

/// The one list [`preview_send`] and the builder both read. A note is dropped when its nullifier (under the spend key) is recorded as spent, or is the
/// nullifier of a payment still in the outbox.
pub fn spendable(store: &Store, h: &mut Hasher, keys: &Keys, outbox: &Path) -> Result<Spendable, RouteError> {
    let pending = pending_nullifiers(outbox, Some(&store.local_key()?)).map_err(RouteError::Io)?;
    let mut notes = Vec::new();
    for n in store.unspent_notes(h, keys.spend_key())? {
        let nf = n.nullifier(h, keys.spend_key()).map_err(SendError::from)?;
        if !pending.contains(&nf) {
            notes.push(n);
        }
    }
    let tip = store.last_scanned_height();
    let arriving = notes.iter().filter(|n| store.note_height(&n.commitment).is_some_and(|ht| crate::view::is_arriving(ht, tip))).map(|n| n.commitment).collect();
    // ⭐ Story 22.12 (T4): a note under a one-time key (a coinbase, a Foundation payment) is kept out of every selection beside the award notes: its key is in `award_pks`.
    let exclude = send::exclusions(&notes, &keys.address().pk, &store.award_pks()?);
    Ok(Spendable { notes, award_pks: exclude, arriving })
}

/// "You own X; this routes Y to city C": the preview of an ordinary send, from [`spendable`] through the one selection rule (the 751 B fee; when no single
/// note covers, the builder falls back to the two-input payment and this says `Insufficient` for one note, which the caller reads as "two notes").
pub fn preview_send(view: &Spendable, epoch: u32, amount: u64, city: u32) -> Result<Preview, SendError> {
    preview_send_with(view, epoch, amount, city, &SpendSettings::default())
}

/// [`preview_send`] under the user's [`SpendSettings`] (Story 22.8): the builder's own selection policy, so the preview names the note the builder will spend.
pub fn preview_send_with(view: &Spendable, epoch: u32, amount: u64, city: u32, settings: &SpendSettings) -> Result<Preview, SendError> {
    let fee = send::fee_for_size(send::wire_size());
    let all = value::preview_with(&view.notes, epoch, amount, fee, city, &view.award_pks, settings)?;
    if view.arriving.is_empty() {
        return Ok(all);
    }
    // Story 21.21: the note named is a settled one where a settled one covers; the total is still every note's.
    let settled = view.settled_notes();
    match value::preview_with(&settled, epoch, amount, fee, city, &view.award_pks, settings) {
        Ok(mut p) => {
            let picked = settled[p.note_index].commitment;
            p.note_index = view.notes.iter().position(|n| n.commitment == picked).unwrap_or(all.note_index);
            p.you_own = all.you_own;
            Ok(p)
        },
        Err(SendError::Insufficient { .. }) => Ok(all),
        Err(e) => Err(e),
    }
}

/// The shipped prover, found only when a payment is actually proved: the pinned `agc_prover` in the default assets directory, for `circuit`. A node that cannot
/// be reached is therefore reported as that, not as missing assets.
#[derive(Clone, Copy, Debug)]
pub struct DefaultProver(pub Circuit);

impl PlonkProve for DefaultProver {
    fn prove(&self, witness: &Witness) -> Result<PlonkProof, SendError> {
        PinnedProver::pinned()?.for_circuit(self.0).prove(witness)
    }
}

/// What an [`offer`] came to when the node did not refuse it. Every variant but [`Offered::Accepted`] means nothing was submitted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offered {
    /// The node took the payment into its pool.
    Accepted,
    /// The node says its pool already holds THIS payment.
    AlreadyPending,
    /// The node says its pool holds a DIFFERENT payment of this coin.
    PendingOther,
    /// The node says a payment of this coin is pending and does not say which.
    PendingUnattributed,
    /// The node says THIS payment is in the block at this height.
    AlreadyIncluded { height: u64 },
    /// The node says a DIFFERENT payment spent this payment's note, in the block at this height.
    SpentByOther { height: u64 },
    /// The node says this payment's note was spent in the block at this height and does not say by which payment (not asked, or it does not know).
    IncludedUnattributed { height: u64 },
}

impl Offered {
    /// Whether the answer settles THIS payment's unanswered offer (Story 18.3): only the node taking these bytes, or saying it already has these bytes. Any
    /// other answer leaves the payment unresolved, because on a node's word alone these bytes may still be in the network.
    pub fn settles(&self) -> bool {
        match self {
            Offered::Accepted | Offered::AlreadyPending | Offered::AlreadyIncluded { .. } => true,
            Offered::PendingOther | Offered::PendingUnattributed | Offered::SpentByOther { .. } | Offered::IncludedUnattributed { .. } => false,
        }
    }
}

fn submit_error(e: TransportError) -> SubmitError {
    match e {
        TransportError::Rejected(r) => SubmitError::Rejected(r),
        TransportError::Unreachable(r) => SubmitError::Unreachable(r),
        TransportError::Malformed(r) => SubmitError::Io(r),
        TransportError::Protocol(r) => SubmitError::Unreachable(format!("the node broke the protocol: {r}")),
    }
}

/// **Offers `wire` to a node, asking where it is first (DW-268).** Pending or in a block: reported, never offered again, and said by whose payment the node
/// says it is (`pending_is`, `spent_by`: Story 21.3, the rule `status` follows). Unknown: submitted. A refusal is the
/// node's reason verbatim ([`SubmitError::Rejected`]); a node that cannot be reached, or whose answer is no verdict, is [`SubmitError::Unreachable`]: the
/// payment is still on disk and can be offered again.
pub fn offer(wire: &[u8], transport: &GrpcTransport) -> Result<Offered, SubmitError> {
    let status = transport.status(wire).map_err(submit_error)?;
    // ⭐ Story 21.20 (D-835, T15): a node that says it is not synced (or whose tip is stale) cannot settle an offer by saying it already holds the payment or
    // that a block does: those answers are said but never settle (`Offered::settles`). Its "unknown" still lets the bytes be offered, which is safe: the
    // node verifies them and the payment stays in the outbox either way.
    if !status.sync.decisive() {
        match status.state {
            PaymentState::Pending => return Ok(Offered::PendingUnattributed),
            PaymentState::Included { height } => return Ok(Offered::IncludedUnattributed { height }),
            PaymentState::Unknown => {},
        }
    }
    match status.state {
        // As in `status`, a node that says another payment spent the note is believed on that side, whatever else it says.
        PaymentState::Pending => Ok(match (status.pending_is, status.spent_by) {
            (PendingIs::Other, _) | (_, SpentBy::Other) => Offered::PendingOther,
            (PendingIs::This, _) => Offered::AlreadyPending,
            (PendingIs::NotAsked, _) => Offered::PendingUnattributed,
        }),
        PaymentState::Included { height } => Ok(match status.spent_by {
            SpentBy::This => Offered::AlreadyIncluded { height },
            SpentBy::Other => Offered::SpentByOther { height },
            SpentBy::NotAsked | SpentBy::Unknown => Offered::IncludedUnattributed { height },
        }),
        PaymentState::Unknown => {
            transport.submit(wire).map_err(submit_error)?;
            Ok(Offered::Accepted)
        },
    }
}

/// [`offer`] for a payment file (the retry: `agc-wallet submit FILE`). The file is read, never touched.
pub fn offer_file(path: &Path, transport: &GrpcTransport, key: Option<&crate::seal::LocalKey>) -> Result<Offered, SubmitError> {
    // The size is checked BEFORE the read, so a huge file or a device is never pulled into memory. ⭐ Story 22.14: a sealed file is opened with `key` and the
    // size gate is applied to its opened length.
    match crate::seal::read_payment_file(path, key) {
        Ok(crate::seal::Opened::Payment(wire)) => offer(&wire, transport),
        Ok(crate::seal::Opened::NotAPayment(len)) => Err(SubmitError::NotAPayment(path.display().to_string(), len, crate::pair_pay::WIRE_LEN)),
        Err(e) => Err(SubmitError::Io(e.words(path))),
    }
}

/// What the caller asks of a send. The payment's epoch is the epoch of the block it will land in: the one after the tip the scan reaches, on `network`'s
/// epoch length (`view::epoch_of_height`, the function the node reads), unless `epoch` overrides it.
#[derive(Clone, Debug)]
pub struct SendRequest {
    /// The recipient's pair-key address (D-848): its two public keys and its ML-KEM encapsulation key.
    pub recipient: PairAddress,
    pub amount: u64,
    /// The city the user chose: published by every tuple that owes something (and by every tuple with `--publish-my-city`).
    pub city: u32,
    pub network: agc_constants::Network,
    pub epoch: Option<u32>,
    /// ⭐ Story 22.8 (D-836): the two command flags and the node's removed list. `SpendSettings::default()` is the default send.
    pub settings: SpendSettings,
}

/// The epoch a payment built now lands in: the override, else the epoch of the block after the store's last scanned one.
pub fn landing_epoch(store: &Store, network: agc_constants::Network, epoch: Option<u32>) -> u32 {
    epoch.unwrap_or_else(|| crate::view::epoch_of_height(network, store.last_scanned_height() + 1))
}

/// A payment that was written to the outbox and not refused. [`Offered::settles`] says whether the node's answer settled it.
#[derive(Clone, Debug)]
pub struct SentPayment {
    pub path: PathBuf,
    pub offered: Offered,
    /// Spent two notes (793 or 1,593 B), not one (751 or 1,551 B).
    pub two_input: bool,
    pub wire_len: usize,
    pub fee: u64,
    pub owed: u64,
    /// ⭐ Story 22.8: the `(city, owed)` of each tuple the payment publishes, in the wire's order (one for a one-input payment, two for a two-input one), read from the
    /// statement the wallet built.
    pub published: Vec<(u32, u64)>,
    pub warnings: Vec<String>,
    /// The preview, when one note covers the payment (`None` for a two-input payment: no single note is what is spent).
    pub preview: Option<Preview>,
    pub scan: ScanReport,
}

/// Why a send did not end in an accepted or already-held payment. Every variant says what is true of the user's funds.
#[derive(Clone, Debug)]
pub enum SendStop {
    /// Before anything was written or offered: the scan, the selection, the build. Nothing was spent and nothing was sent.
    Before(String),
    /// The node `node` refused the payment. The reason is the node's, verbatim, and the refusal is that node's word: the file is kept in `outbox/refused/`
    /// and holds its note (Story 21.10). `passed_epoch`: the payment's epoch, where the wallet's own data showed it has passed, so the note was let go at
    /// once and the file is in `outbox/abandoned/`. `not_moved`: the move out of the outbox, or out of `refused/`, failed, and `kept` is where the file
    /// stayed. `undone`: what the command's own scan undid, found mined, let go or could not move (Stories 21.9, 21.10), already as sentences.
    Refused { node: String, reason: String, kept: PathBuf, passed_epoch: Option<u32>, not_moved: Option<NotMoved>, undone: Vec<String> },
    /// A refused payment is still held, so `send` builds nothing (Story 21.10). `kept` is the first such file, `more` how many others there are.
    RefusedHeld { kept: PathBuf, hold: Hold, more: usize, undone: Vec<String> },
    /// No node answered (or its answer was no verdict). The file is kept and can be offered again. `undone` as for `Refused`.
    Unreachable { why: String, kept: PathBuf, undone: Vec<String> },
    /// An earlier payment's offer is unresolved (Story 18.3, DR-7: no answer; Story 21.3: or none that names its bytes): no second payment is built while
    /// it is. The file is named.
    Unresolved { kept: PathBuf },
    /// The caller's check of the city a sweep drew stopped it, before anything was built (Story 21.5). The words are the caller's, shown exactly: they
    /// begin with whose claim it is. `scan` is what the sweep's own scan found before the stop: it has already changed the wallet file, so the
    /// caller says it.
    City { words: String, scan: Box<ScanReport> },
}

impl std::fmt::Display for SendStop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SendStop::Before(m) => write!(f, "Nothing was sent: {m}"),
            SendStop::Refused { node, reason, kept, passed_epoch, not_moved, undone } => {
                write!(f, "{}{}", said_first(undone), crate::words::refused_on_send(node, reason, kept, *passed_epoch, not_moved.as_ref()))
            },
            SendStop::RefusedHeld { kept, hold, more, undone } => write!(f, "{}{}", said_first(undone), crate::words::refused_still_held(kept, *hold, *more)),
            SendStop::Unreachable { why, kept, undone } => write!(f, "{}{}", said_first(undone), crate::words::no_answer(why, kept)),
            SendStop::Unresolved { kept } => f.write_str(&crate::words::unresolved(kept)),
            SendStop::City { words, .. } => f.write_str(words),
        }
    }
}

impl std::error::Error for SendStop {}

/// The stop for a scan that did not reach the node's tip. What it undid before it stopped is said too (Story 21.9): the next scan does not say it again.
fn scan_stopped(e: RouteError) -> SendStop {
    let said = match &e {
        RouteError::Scan(f) => undone_by(&f.partial),
        _ => Vec::new(),
    };
    // After a sentence about a payment (one may be mined), only what THIS command did is said.
    let nothing = crate::words::nothing_after_scan(said.is_empty());
    SendStop::Before(format!("{}the node could not be scanned ({e}). {nothing}", said_first(&said)))
}

/// What a command's scan has to say of the wallet's payments, as sentences: what it undid (Story 21.9), what it found mined though refused or let go, and
/// what was let go after it, or could not be moved (Story 21.10).
fn undone_by(report: &ScanReport) -> Vec<String> {
    let undone = report.undone.iter().map(crate::words::record_undone);
    let mined = report.mined_set_aside.iter().map(|(file, height)| crate::words::set_aside_mined(file, *height));
    let moves = report.released.iter().map(crate::words::released).chain(report.not_moved.iter().map(crate::words::release_not_moved));
    undone.chain(mined).chain(moves).collect()
}

/// [`release_due`] after a command's own scan, kept in its report so that it is said with the rest.
fn release_after_scan(store: &Store, outbox: &Path, report: &mut ScanReport) -> Result<(), SendStop> {
    let done = release_due(store, outbox).map_err(|e| SendStop::Before(said_after(report, &e)))?;
    (report.released, report.not_moved) = (done.released, done.not_moved);
    Ok(())
}

/// [`undone_by`]'s sentences before another one.
fn said_first(undone: &[String]) -> String {
    undone.iter().map(|u| format!("{u} ")).collect()
}

/// [`undone_by`]'s sentences, then why the command stopped.
fn said_after(report: &ScanReport, e: &dyn std::fmt::Display) -> String {
    format!("{}{e}", said_first(&undone_by(report)))
}

/// Scans `node`, then sends `req` from what the store holds. See the module doc for the order. `one` and `two` are the provers of the one-input and the two-input
/// circuits (the pinned `agc_prover`, or a test's seam). The payment is on disk before the node hears of it.
#[allow(clippy::too_many_arguments)]
pub fn send_through_node(
    store: &mut Store,
    h: &mut Hasher,
    keys: &Keys,
    node: &str,
    transport: &GrpcTransport,
    req: &SendRequest,
    outbox: &Path,
    one: &dyn PlonkProve,
    two: &dyn PlonkProve,
) -> Result<SentPayment, SendStop> {
    if let Some(kept) = unresolved_payment(outbox) {
        return Err(SendStop::Unresolved { kept });
    }
    let mut report = scan_node_with(node, transport.plaintext_allowed(), req.network, store, keys, h, transport.scan_bucket()).map_err(scan_stopped)?;
    release_after_scan(store, outbox, &mut report)?;
    // Story 21.9: a stop after the scan still says what the scan undid: the report would be lost with the error.
    let after_scan = |e: &dyn std::fmt::Display| SendStop::Before(said_after(&report, e));
    // Story 21.10 (T9): this command's own scan is the first to show that a refused or let-go payment was mined. The user asked for this send without knowing
    // that, and it may be the same payment made again (from its change, say), so nothing is built: the user is told, and runs it again if they mean it.
    if !report.mined_set_aside.is_empty() {
        return Err(after_scan(&crate::words::NOT_BUILT_ONE_WAS_MINED));
    }
    // Story 21.10: judged after this command's own scan and release, so a payment that was due blocks nothing.
    if let Some(mut stop) = refused_stop(store, outbox).map_err(|e| after_scan(&e))? {
        if let SendStop::RefusedHeld { undone, .. } = &mut stop {
            *undone = undone_by(&report);
        }
        return Err(stop);
    }
    drop_spent_paths(store, h, keys).map_err(|e| after_scan(&e))?;
    let view = spendable(store, h, keys, outbox).map_err(|e| after_scan(&e))?;
    let epoch = landing_epoch(store, req.network, req.epoch);
    let preview = preview_send_with(&view, epoch, req.amount, req.city, &req.settings).ok();
    let request = PaymentRequest { recipient: req.recipient.clone(), amount: req.amount, city: req.city, epoch };
    // ⭐ Story 24.7b (D-848, D-901 items 3 and 4): the wallet's pair state is the wallet file's. A recipient this wallet holds a CONFIRMED pair with gets a repeat
    // payment (751 B); anyone else gets a first payment with its handshake (1,551 B). The scan above has just discarded the pairs of a file that is older than a payment
    // of its own, so no counter is used twice. The counter this payment moves is saved WITH its record, before a byte leaves (`record_sent_with_payer`).
    let mut payer = store.payer().map_err(|e| after_scan(&e))?;
    let built = {
        let store: &Store = store;
        let look = |n: &Note| -> Option<Membership> {
            let mut hasher = Hasher::new().ok()?;
            store.membership(&mut hasher, n.leaf_index?).ok()
        };
        prefer_settled(&view, |notes| send::build_payment_excluding_with(h, keys, &mut payer, notes, &view.award_pks, &look, &request, one, two, &req.settings)).map_err(|e| after_scan(&e))?
    };
    let record = built.sent_record(req.network);
    let (wire, two_input, fee, owed, warnings, published) = match built {
        BuiltPlonk::One(b) => (b.wire.clone(), false, b.statement.fee, b.statement.owed, b.warnings.clone(), vec![(u32::from(b.statement.city), b.statement.owed)]),
        BuiltPlonk::Two(b) => (
            b.wire.clone(),
            true,
            b.statement.fee,
            b.statement.owed_a + b.statement.owed_b,
            b.warnings.clone(),
            vec![(u32::from(b.statement.city_a), b.statement.owed_a), (u32::from(b.statement.city_b), b.statement.owed_b)],
        ),
    };
    // Story 21.26a: the record is on disk BEFORE the payment is (so no payment file, offered now or later, is without one) and before any node is sent a byte.
    store.record_sent_with_payer(std::slice::from_ref(&record), &payer).map_err(|e| after_scan(&crate::words::sent_not_recorded(&e)))?;
    let local = store.local_key().map_err(|e| after_scan(&e))?;
    // The marker is there BEFORE the bytes leave, so a kill or a hung node mid-offer still leaves the guard; a node's answer about THESE bytes settles it.
    let kept = write_outbox_unanswered(outbox, &wire, &local).map_err(|e| after_scan(&e))?;
    match offer(&wire, transport) {
        Ok(offered) => {
            settle_marker(&kept, offered);
            Ok(SentPayment { path: kept, offered, two_input, wire_len: wire.len(), fee, owed, published, warnings, preview, scan: report })
        },
        Err(SubmitError::Rejected(reason)) => {
            let Aside { kept, passed_epoch, not_moved } = set_refused(store, outbox, kept, &wire, req.network);
            Err(SendStop::Refused { node: node.to_string(), reason, kept, passed_epoch, not_moved, undone: undone_by(&report) })
        },
        Err(e) => Err(SendStop::Unreachable { why: e.to_string(), kept, undone: undone_by(&report) }),
    }
}

/// The marker beside an outbox file whose offer is not settled: no answer (Story 18.3), or none that names its bytes (Story 21.3). Its extension is not the
/// outbox's, so no scan of payments reads it as one.
const UNANSWERED_EXTENSION: &str = "unanswered";

fn marker_of(payment: &Path) -> PathBuf {
    payment.with_extension(UNANSWERED_EXTENSION)
}

/// Records that `payment`'s offer is not settled yet (written before the bytes leave): until it is, `send` and `sweep` build nothing else. Written as the payment
/// file is (synced, renamed into place, the directory synced): a payment file without its marker reads as accepted.
fn mark_unanswered(payment: &Path) -> Result<(), SendError> {
    send::write_wire(b"offered, no answer\n", &marker_of(payment))
}

/// The marker goes: the payment is settled, or it has left the outbox.
fn clear_unanswered(payment: &Path) {
    let _ = std::fs::remove_file(marker_of(payment));
}

/// **The one rule for what an answer does to the marker** (Story 21.3): it goes only when the answer [`Offered::settles`] the payment; any other leaves it
/// as it was. The payment file is never touched here.
pub fn settle_marker(payment: &Path, offered: Offered) {
    if offered.settles() {
        clear_unanswered(payment);
    }
}

/// Whether `payment` carries the marker: until it is settled `send` and `sweep` build nothing else.
pub fn is_unanswered(payment: &Path) -> bool {
    marker_of(payment).is_file()
}

/// The first outbox payment whose offer is not settled, if any. A marker whose payment is gone (refused, archived) is stale and removed.
pub fn unresolved_payment(outbox: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(outbox).ok()?;
    let mut found: Vec<PathBuf> = Vec::new();
    for e in entries.flatten() {
        let m = e.path();
        if m.extension().is_some_and(|x| x == UNANSWERED_EXTENSION) {
            let payment = m.with_extension(OUTBOX_EXTENSION);
            if payment.is_file() {
                found.push(payment);
            } else {
                let _ = std::fs::remove_file(&m);
            }
        }
    }
    found.sort();
    found.into_iter().next()
}

/// Where [`set_refused`] left a refused payment's file.
struct Aside {
    kept: PathBuf,
    passed_epoch: Option<u32>,
    not_moved: Option<NotMoved>,
}

/// **A payment a node refused on `send` or `sweep` (Story 21.10):** it moves to `outbox/refused/`, where it still holds its note. Its unanswered marker goes
/// only once it is there; a file that cannot be moved keeps it. Where the wallet's own checked tip shows the payment's epoch has passed
/// ([`epoch_has_passed`]; the node's reason only prompts this and its text is never read), it is let go at once, to `outbox/abandoned/`.
fn set_refused(store: &Store, outbox: &Path, kept: PathBuf, wire: &[u8], network: agc_constants::Network) -> Aside {
    let refused = match move_aside(outbox, &kept, REFUSED) {
        Ok(refused) => refused,
        Err(why) => {
            let not_moved = NotMoved { file: kept.clone(), to: outbox.join(REFUSED), why, unanswered: true };
            return Aside { kept, passed_epoch: None, not_moved: Some(not_moved) };
        },
    };
    clear_unanswered(&kept);
    let mined = matches!(hold_of(store, wire), Hold::Mined { .. } | Hold::MinedUnchecked { .. });
    let passed = payment_epoch(wire).filter(|e| !mined && store.tree_verified_height().is_some_and(|tip| epoch_has_passed(network, tip, *e)));
    let Some(epoch) = passed else { return Aside { kept: refused, passed_epoch: None, not_moved: None } };
    match move_aside(outbox, &refused, ABANDONED) {
        Ok(let_go) => Aside { kept: let_go, passed_epoch: Some(epoch), not_moved: None },
        Err(why) => {
            let not_moved = NotMoved { file: refused.clone(), to: outbox.join(ABANDONED), why, unanswered: false };
            Aside { kept: refused, passed_epoch: None, not_moved: Some(not_moved) }
        },
    }
}

/// **Story 18.5: the user LETS GO of a payment, on their own word.** The file moves (kept, same mode) to `outbox/abandoned/`, its `.unanswered` marker goes,
/// and its note is spendable again. The bytes are kept: nothing is deleted. ⚠️ Nothing here shows the old bytes can no longer be mined (where the wallet's own
/// scan does, [`release_due`] has let the payment go already), so the caller must have warned the user and had them confirm. Only a file directly inside the
/// `outbox` the caller names (THIS wallet's) or its `refused/` directory is let go; a bare file name from inside either works too.
pub fn abandon(payment: &Path, outbox: &Path) -> Result<PathBuf, String> {
    check_abandonable(payment, outbox)?;
    let moved = move_aside(outbox, payment, ABANDONED).map_err(|why| format!("{} could not be moved aside ({why}); it still holds its note", payment.display()))?;
    clear_unanswered(payment);
    Ok(moved)
}

/// A payment may be let go only if it is a `.agcpay` file directly inside THIS wallet's `outbox` (the directory the caller names) or its `refused/`
/// directory. Nothing is touched.
pub fn check_abandonable(payment: &Path, outbox: &Path) -> Result<(), String> {
    if !matches!(place_of(payment, outbox), Place::Outbox { .. } | Place::Refused) {
        return Err(format!("{} is not in an outbox/ directory beside this wallet ({}); nothing was changed", payment.display(), outbox.display()));
    }
    if !std::fs::symlink_metadata(payment).is_ok_and(|m| m.file_type().is_file()) || !payment.extension().is_some_and(|x| x == OUTBOX_EXTENSION) {
        return Err(format!("{} is not a payment waiting in the outbox", payment.display()));
    }
    Ok(())
}

/// Moves the file at `kept` into `outbox/sub/`, and returns where it is. A file that could not be moved stays where it is (and still pins its note), and the
/// error says why.
fn move_aside(outbox: &Path, kept: &Path, sub: &str) -> Result<PathBuf, String> {
    use std::os::unix::fs::DirBuilderExt;
    let dir = outbox.join(sub);
    let n = kept.file_name().ok_or_else(|| "it has no file name".to_string())?;
    // Never overwrite a file already kept there: a name taken gets a numbered suffix, so "kept, never deleted" holds.
    let mut t = dir.join(n);
    let mut i = 1u32;
    while t.exists() {
        // The counter goes BEFORE the extension (`x.1.agcpay`), so a kept file is still found by its extension.
        let p = Path::new(n);
        let mut name = p.file_stem().map(|s| s.to_os_string()).unwrap_or_default();
        name.push(format!(".{i}"));
        if let Some(ext) = p.extension() {
            name.push(".");
            name.push(ext);
        }
        t = dir.join(name);
        i += 1;
    }
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir).map_err(|e| format!("the directory could not be made: {e}"))?;
    std::fs::rename(kept, &t).map_err(|e| e.to_string())?;
    // The new place, the old one and the directory that may have just been made, before a caller clears a marker. The file HAS moved: a sync that fails is not
    // said as a move that failed.
    for synced in [Some(dir.as_path()), kept.parent(), Some(outbox)].into_iter().flatten() {
        let _ = sync_dir(synced);
    }
    Ok(t)
}

/// Makes the entries of `dir` durable (an empty path is the current directory).
fn sync_dir(dir: &Path) -> std::io::Result<()> {
    let dir = if dir.as_os_str().is_empty() { Path::new(".") } else { dir };
    std::fs::File::open(dir)?.sync_all()
}

/// A wallet file that was moved elsewhere and linked back leaves what is kept beside a wallet where the link is. The wallet acts on the target, so it would not
/// see those: a payment with no answer among them would not stop the next one. `Err` names the first such thing, in words.
pub fn check_left_beside_link(link: &Path, target: &Path) -> Result<(), String> {
    let beside = |p: &Path| p.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new(".")).to_path_buf();
    let (here, there) = (beside(link), beside(target));
    let mut left = None;
    if std::fs::canonicalize(&here).ok() != std::fs::canonicalize(&there).ok() {
        let outbox = outbox_dir(link);
        for dir in [outbox.clone(), outbox.join(REFUSED), outbox.join(ABANDONED), archive_dir(link)] {
            if let (None, Some(file)) = (&left, payment_files(&dir)?.into_iter().next()) {
                let place = dir.strip_prefix(outbox.parent().unwrap_or(Path::new(""))).unwrap_or(&dir);
                left = Some((file, there.join(place)));
            }
        }
    }
    // The record is named after the wallet file, so it is left behind by a link under another name even in the same directory.
    let record = crate::founder::sidecar_path(link);
    let wanted = crate::founder::sidecar_path(target);
    if left.is_none() && record.exists() && std::fs::canonicalize(&record).ok() != std::fs::canonicalize(&wanted).ok() {
        left = Some((record, wanted));
    }
    let Some((file, to)) = left else { return Ok(()) };
    Err(format!(
        "{} is a link to {}. The wallet keeps its payment files and its checkpoint record beside the file itself, and {} is beside the link. Nothing was changed. If it is this wallet's, move it to {}; if it is another wallet's, run again with --wallet {}.",
        link.display(),
        target.display(),
        file.display(),
        to.display(),
        target.display()
    ))
}

/// Writes a payment to the outbox (the directory is made, mode 0700, if it is not there), sealed under `key` (Story 22.14).
pub fn write_outbox(outbox: &Path, wire: &[u8], key: &crate::seal::LocalKey) -> Result<PathBuf, SendError> {
    let path = outbox_file_for(outbox, wire, key)?;
    send::write_sealed(key, wire, &path)?;
    Ok(path)
}

/// [`write_outbox`] for a payment about to be offered: its marker is on disk first, so a machine that stops between the two never leaves a payment file that
/// reads as accepted. A marker left with no payment is stale, and [`unresolved_payment`] removes it.
fn write_outbox_unanswered(outbox: &Path, wire: &[u8], key: &crate::seal::LocalKey) -> Result<PathBuf, SendError> {
    let path = outbox_file_for(outbox, wire, key)?;
    let marked = || mark_unanswered(&path).map_err(|e| SendError::Io(format!("the unanswered-offer marker could not be written, so the payment was not offered ({e})")));
    marked()?;
    send::write_sealed(key, wire, &path)?;
    // Wallets in one directory share the outbox: another one's `send` may have taken the marker for a stale one before the payment was there.
    if !is_unanswered(&path) {
        marked()?;
    }
    Ok(path)
}

/// The outbox (made if it is not there) and the name `wire` has in it.
fn outbox_file_for(outbox: &Path, wire: &[u8], key: &crate::seal::LocalKey) -> Result<PathBuf, SendError> {
    use std::os::unix::fs::DirBuilderExt;
    let io = |e: std::io::Error| SendError::Io(format!("{}: {e}", outbox.display()));
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(outbox).map_err(io)?;
    // The first payment makes the directory, and the files synced into it are no safer than its own entry.
    sync_dir(outbox.parent().unwrap_or(Path::new("."))).map_err(io)?;
    // ⭐ Story 22.14: named by a keyed hash.
    Ok(sealed_outbox_file(key, outbox, wire))
}

/// Stops keeping a path for each held note whose spend is recorded (the spend key's and every bound award key's), and records which notes those are.
/// Story 21.22: `rescan` calls it first, so that a spent note it finds again takes no path from an unspent one. Since Story 21.19 the scan itself does
/// this for every spend it sees; what is left here is a mark that no scan made (a wallet file from before).
pub fn drop_spent_paths(store: &mut Store, h: &mut Hasher, keys: &Keys) -> Result<(), RouteError> {
    let mut sks: Vec<Field> = vec![*keys.spend_key()];
    let entropy = store.entropy()?;
    let awards = store.awards()?;
    for (c, _) in awards {
        let sk = Keys::award_secret(&entropy, store.network()?, &c).map_err(|e| RouteError::Io(e.to_string()))?;
        sks.push(*sk);
    }
    // ⭐ Story 22.12: a coinbase or Foundation note is spent under its own key.
    for (_, sk) in crate::one_time::held(store, h).map_err(RouteError::Io)? {
        sks.push(*sk);
    }
    store.prune_spent_paths(h, &sks)?;
    Ok(())
}

/// Is one of the payments named by `ids` ([`payment_name`]) a file directly in the outbox (waiting; not in `refused/`, `abandoned/` or `archive/`)?
fn waiting_in_outbox(store: &Store, outbox: &Path, ids: &[String]) -> Result<bool, String> {
    let key = store.local_key().map_err(|e| e.to_string())?;
    for path in payment_files(outbox)? {
        match crate::seal::read_payment_file(&path, Some(&key)).map_err(|e| e.words(&path))? {
            crate::seal::Opened::Payment(wire) if ids.contains(&payment_name(&wire)) => return Ok(true),
            _ => {},
        }
    }
    Ok(false)
}

/// The notes this wallet can still sweep (award notes, and since Story 22.12 coinbase and Foundation notes): one-time-key notes whose nullifier (under their own key) is not recorded as spent and not in the outbox.
pub fn unspent_award_notes(store: &Store, h: &mut Hasher, outbox: &Path) -> Result<Vec<Note>, RouteError> {
    let pending = pending_nullifiers(outbox, Some(&store.local_key()?)).map_err(RouteError::Io)?;
    let entropy = store.entropy()?;
    let mut out = Vec::new();
    for (c, pk) in store.awards()? {
        let sk = Keys::award_secret(&entropy, store.network()?, &c).map_err(|e| RouteError::Io(e.to_string()))?;
        for n in store.notes()?.into_iter().filter(|n| n.pk == pk) {
            let nf = n.nullifier(h, &sk).map_err(SendError::from)?;
            if !store.spent_nullifiers().contains(&hex(&nf)) && !pending.contains(&nf) {
                out.push(n);
            }
        }
    }
    // ⭐ Story 22.12: and the notes paid to a one-time key (a coinbase, a Foundation payment), swept the same way.
    for (n, sk) in crate::one_time::held(store, h).map_err(RouteError::Io)? {
        let nf = n.nullifier(h, &sk).map_err(SendError::from)?;
        if !store.spent_nullifiers().contains(&hex(&nf)) && !pending.contains(&nf) {
            out.push(n);
        }
    }
    Ok(out)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// What a sweep came to.
#[derive(Clone, Debug)]
pub struct Swept {
    pub plan: send::SweepPlan,
    pub path: PathBuf,
    pub offered: Offered,
    pub scan: ScanReport,
}

/// Scans `node`, then sweeps ONE award note, alone, to the wallet's own address (Story 9.13), by the same route as [`send_through_node`]: the wallet's own
/// path, the outbox first, the node asked first. `epoch` is the epoch of the block the sweep will land in. Like [`send_through_node`] it asks no term
/// question of its own: a caller that sweeps for a user passes its check to [`sweep_through_node_checked`], as the CLI does.
#[allow(clippy::too_many_arguments)]
pub fn sweep_through_node(
    store: &mut Store,
    h: &mut Hasher,
    keys: &Keys,
    node: &str,
    transport: &GrpcTransport,
    network: agc_constants::Network,
    epoch: Option<u32>,
    outbox: &Path,
    prover: &dyn PlonkProve,
) -> Result<Swept, SendStop> {
    sweep_through_node_checked(store, h, keys, node, transport, network, epoch, outbox, prover, &mut |_| Ok(()))
}

/// [`sweep_through_node`] with the caller's check of the city the sweep drew (Story 21.5, DW-953). `city_check` is called once, with that city, after
/// the draw and BEFORE anything is proved, written or offered; `Err` stops the sweep with exactly those words ([`SendStop::City`]). The city is never
/// drawn again here.
#[allow(clippy::too_many_arguments)]
pub fn sweep_through_node_checked(
    store: &mut Store,
    h: &mut Hasher,
    keys: &Keys,
    node: &str,
    transport: &GrpcTransport,
    network: agc_constants::Network,
    epoch: Option<u32>,
    outbox: &Path,
    prover: &dyn PlonkProve,
    city_check: &mut dyn FnMut(u32) -> Result<(), String>,
) -> Result<Swept, SendStop> {
    sweep_through_node_checked_removing(store, h, keys, node, transport, network, epoch, outbox, prover, &[], city_check)
}

/// [`sweep_through_node_checked`] drawing the sweep's city from the cities live now, never one of `removed` (Story 22.8: the cities the node's term answer lists as removed,
/// `term::removed_cities`). The city is still drawn once per build, from the list as the caller has it now: a sweep the node refuses is kept and holds its note (Story
/// 21.10), and the next build draws again.
#[allow(clippy::too_many_arguments)]
pub fn sweep_through_node_checked_removing(
    store: &mut Store,
    h: &mut Hasher,
    keys: &Keys,
    node: &str,
    transport: &GrpcTransport,
    network: agc_constants::Network,
    epoch: Option<u32>,
    outbox: &Path,
    prover: &dyn PlonkProve,
    removed: &[u32],
    city_check: &mut dyn FnMut(u32) -> Result<(), String>,
) -> Result<Swept, SendStop> {
    if let Some(kept) = unresolved_payment(outbox) {
        return Err(SendStop::Unresolved { kept });
    }
    let mut report = scan_node_with(node, transport.plaintext_allowed(), network, store, keys, h, transport.scan_bucket()).map_err(scan_stopped)?;
    release_after_scan(store, outbox, &mut report)?;
    let after_scan = |e: &dyn std::fmt::Display| SendStop::Before(said_after(&report, e));
    drop_spent_paths(store, h, keys).map_err(|e| after_scan(&e))?;
    let epoch = landing_epoch(store, network, epoch);
    // ⭐ Story 22.12 (D-913 item iv, DW-2184): ONE sweep per anchor root. A payment to oneself built against the root the tree has now and still waiting in the outbox (not let
    // go, not refused, not yet in a block: a block that holds it adds leaves, so the root would have moved) would be tied to a second sweep built against that root.
    let on_root = store.payments_to_self_on_this_root(&keys.address().pk);
    if !on_root.is_empty() && waiting_in_outbox(store, outbox, &on_root).map_err(|e| after_scan(&e))? {
        return Err(after_scan(&"a sweep is still waiting in the outbox that was built against the same root this wallet's note tree has now, and a second sweep (of another award note, block this wallet mined or Foundation payment) against the same root would tie the two notes together. Nothing was swept. Scan again once a newer block that holds a note has come, then sweep the next note"));
    }
    let notes = unspent_award_notes(store, h, outbox).map_err(|e| after_scan(&e))?;
    // Every note in `notes` is a one-time note (an award's, a coinbase or a Foundation payment): the plan may pick any.
    let pks: Vec<Field> = notes.iter().map(|n| n.pk).collect();
    let plan = send::plan_sweep_with(&notes, &pks, epoch, removed).map_err(|e| after_scan(&e))?;
    if let Err(words) = city_check(plan.city) {
        return Err(SendStop::City { words, scan: Box::new(report) });
    }
    let note = notes[plan.note_index].clone();
    let of_file = store.network().map_err(|e| after_scan(&e))?;
    let entropy = store.entropy().map_err(|e| after_scan(&e))?;
    let sk = match store.award_c_for_pk(&note.pk).map_err(|e| after_scan(&e))? {
        Some(c) => Keys::award_secret(&entropy, of_file, &c).map_err(|e| after_scan(&e))?,
        // ⭐ Story 22.12 (T5): a coinbase's key by the height its `r` names, a Foundation payee's by index; the key is CHECKED against the note's `pk`.
        None => crate::one_time::Resolver::of_store(store)
            .map_err(|e| after_scan(&e))?
            .secret_for(&note, h)
            .map_err(|e| after_scan(&e))?
            .ok_or_else(|| after_scan(&"this note's key is not one this wallet's seed derives (not an award key, a block this wallet mined or a Foundation key it handed out), so it is not swept"))?,
    };
    let built = {
        let store: &Store = store;
        let look = |n: &Note| -> Option<Membership> {
            let mut hasher = Hasher::new().ok()?;
            store.membership(&mut hasher, n.leaf_index?).ok()
        };
        send::build_sweep(h, keys, &note, &sk, epoch, plan.city, &look, prover).map_err(|e| after_scan(&e))?
    };
    // Story 21.26a: recorded as `send_through_node` does it; the recipient is this wallet's own address.
    store.record_sent(&[built.sent_record(network)]).map_err(|e| after_scan(&crate::words::sent_not_recorded(&e)))?;
    let local = store.local_key().map_err(|e| after_scan(&e))?;
    let kept = write_outbox_unanswered(outbox, &built.wire, &local).map_err(|e| after_scan(&e))?;
    match offer(&built.wire, transport) {
        Ok(offered) => {
            settle_marker(&kept, offered);
            Ok(Swept { plan, path: kept, offered, scan: report })
        },
        Err(SubmitError::Rejected(reason)) => {
            let Aside { kept, passed_epoch, not_moved } = set_refused(store, outbox, kept, &built.wire, network);
            Err(SendStop::Refused { node: node.to_string(), reason, kept, passed_epoch, not_moved, undone: undone_by(&report) })
        },
        Err(e) => Err(SendStop::Unreachable { why: e.to_string(), kept, undone: undone_by(&report) }),
    }
}

#[cfg(test)]
mod marker_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// The unanswered-offer marker is written as the payment file is: a new file, synced, renamed into place, its directory synced (`send::write_wire`). A write
    /// into the old file, with no sync, can be lost when the machine stops, and the payment then reads as accepted. Seen here by the new file: a second name of
    /// the old marker keeps the old bytes.
    #[test]
    fn the_unanswered_marker_is_written_the_crash_safe_way() {
        let dir = std::env::temp_dir().join(format!("agc-wallet-marker-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let payment = dir.join("p.agcpay");
        let (marker, old) = (marker_of(&payment), dir.join("old"));
        std::fs::write(&marker, b"before").unwrap();
        std::fs::hard_link(&marker, &old).unwrap();
        mark_unanswered(&payment).unwrap();
        assert!(is_unanswered(&payment));
        assert_eq!(std::fs::read(&old).unwrap(), b"before", "the marker was written into the old file, not put in its place whole");
        assert_eq!(std::fs::metadata(&marker).unwrap().permissions().mode() & 0o777, 0o600);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The marker is there before the payment is: where it cannot be written no payment file is left, and where the payment cannot be written the marker left
    /// alone is stale. It stops nothing and the next look removes it.
    #[test]
    fn a_payment_to_be_offered_is_never_in_the_outbox_without_its_marker() {
        let dir = std::env::temp_dir().join(format!("agc-wallet-marked-first-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let key = crate::seal::LocalKey::of_entropy(&[7; 32]);
        let (outbox, wire) = (dir.join("outbox"), vec![1u8; crate::send::wire_size()]);
        let payment = sealed_outbox_file(&key, &outbox, &wire);
        // A directory in a file's place: the rename onto it fails.
        std::fs::create_dir_all(marker_of(&payment)).unwrap();
        assert!(write_outbox_unanswered(&outbox, &wire, &key).is_err());
        assert!(!payment.exists(), "a payment was written that has no marker");
        std::fs::remove_dir(marker_of(&payment)).unwrap();

        std::fs::create_dir(&payment).unwrap();
        assert!(write_outbox_unanswered(&outbox, &wire, &key).is_err());
        assert!(marker_of(&payment).is_file(), "the marker was not written first");
        assert_eq!(unresolved_payment(&outbox), None, "a marker alone stops nothing");
        assert!(!marker_of(&payment).exists(), "and it is removed");
        std::fs::remove_dir(&payment).unwrap();

        assert_eq!(write_outbox_unanswered(&outbox, &wire, &key).unwrap(), payment);
        assert_eq!(unresolved_payment(&outbox), Some(payment));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
