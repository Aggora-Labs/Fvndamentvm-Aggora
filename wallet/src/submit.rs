//! Story 3.3b (the WALLET half, D-99): hand a finished payment file to a node and see it accepted, behind a [`Transport`]
//! trait. ⛔ A trait is not a transport dependency: there is no network crate here and nothing from `node/`. The concrete
//! wire, and the node that answers it, are Story 3.3c.
//!
//! The payment file written by `send::BuiltPayment::write_to` is the outbox. ⭐ **Story 16.6 (D-803 2a): it is NEVER deleted.** When it is decided (below),
//! the file MOVES to the archive beside the outbox, with what the node said and the evidence it served: the wallet never loses its only copy.
//!
//! ⭐ **Story 21.19 (D-835): this module marks no note spent.** A note is spent when a block the wallet scanned shows it (`scan.rs`, a mark at that
//! block's height, which a rollback undoes), or, for as long as its payment is in the outbox, because that payment is pending
//! (`route::pending_nullifiers`).
//!
//! ⭐ **Story 21.9 (D-835): the SCAN decides, and the node's answer is kept beside the decision.** "Included" is the wallet's own record that its scan saw
//! the payment's two output commitments as adjacent leaves of a block; "superseded" is its record of a block that lists a nullifier of the payment and
//! holds neither output (`inclusion.rs`). A file leaves the outbox on that record alone, once the block is deep enough below the wallet's own checked
//! tip; no claim and no evidence of a node can make it leave, and none is needed. What a node says that differs from the record is said to the user and
//! kept with the archive. Without a record nothing moves, and "no record" is never read as "not included".
//!
//! ⭐ **Story 22.11 (D-836, L14): a node is asked about a payment only when the scan cannot decide it, and a second node is never asked about one.**
//! [`decide_from_scan`] decides or holds a payment the wallet's own scan has recorded with no transport at all; `status` asks the first node about at most
//! ONE undecided payment a run (`status::check_outbox_with`), so a node cannot read the outbox as a set. [`settle_one`] and [`confirm`] keep their contracts
//! (`agc_pay confirm` calls them): they ask the transport they are given.
use crate::city::{self, Chosen, CityError};
use crate::evidence::{Checked, Evidence};
use crate::grpc::SpentBy;
use crate::hash::Field;
use crate::inclusion::{Fact, PaymentKey, PaymentRecord};
use crate::node_sync::NodeSync;
use crate::send::PaymentRequest;
use crate::store::{SpendMark, Store, StoreError, ROLLBACK_CAP};
use std::path::{Path, PathBuf};

/// What a transport can say. The reason in `Rejected` is the node's, byte for byte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransportError {
    Rejected(String),
    Unreachable(String),
    /// The caller's own bytes are not a payment: not the node's verdict, and nothing was offered.
    Malformed(String),
    /// The node's answer broke the protocol (an unknown state, a contradiction): not a verdict on the payment either.
    Protocol(String),
}

pub trait Transport {
    /// Offer exactly these payment bytes to a node.
    fn submit(&self, wire: &[u8]) -> Result<(), TransportError>;
    /// Whether the chain has this payment (identified by its bytes) in a block.
    fn is_included(&self, wire: &[u8]) -> Result<bool, TransportError>;
    /// Story 3.3d (DW-271): what the chain did with this payment, which is more than [`Transport::is_included`] can say: the
    /// nullifier is the NOTE's, so a DIFFERENT payment of the same note can be the one that was mined. The default knows only
    /// what `is_included` knows (a transport that cannot tell the two apart must not claim to); a transport that can overrides it.
    fn inclusion(&self, wire: &[u8]) -> Result<Inclusion, TransportError> {
        Ok(if self.is_included(wire)? { Inclusion::Included } else { Inclusion::NotYet })
    }
    /// Story 16.6 (D-803): [`Transport::inclusion`] with WHOSE word it is and what the node showed for it. The default knows only the verdict (a transport
    /// with no node behind it has no name and no evidence to show); the gRPC transport overrides it.
    fn inclusion_report(&self, wire: &[u8]) -> Result<NodeClaim, TransportError> {
        Ok(NodeClaim::bare(self.inclusion(wire)?))
    }
    /// ⭐ Story 22.11: the depth a TEST set on this transport (`GrpcTransport::with_final_depth`), a local setting and never a question to a node, so that
    /// `status` can settle a payment from the wallet's own scan at the same depth its claims carry (`decide_from_scan`). `None` unless `with_final_depth` was called, which only a test does.
    fn test_final_depth(&self) -> Option<u64> {
        None
    }
}

/// **Story 16.22 (D-805 section 6): whether the pool of a node that says PENDING holds THIS payment**, as that node says (its word, never checked here).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PendingIs {
    /// The node did not say which payment it holds (an older node, or the question was not asked): the wallet shows only "reports it pending".
    #[default]
    NotAsked,
    /// The node says its pool holds this payment: "seen by your node".
    This,
    /// The node says its pool holds a DIFFERENT payment of this coin and not this one.
    Other,
}

/// What the evidence a node served came to (D-803 2c).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EvidenceState {
    /// This transport serves no evidence (a test stub, or a node-less transport): the claim is the node's bare word.
    NotOffered,
    /// The node was asked for evidence for an included payment and sent none (an older node): the claim stays unchecked.
    Missing,
    /// The evidence is consistent with itself and names this payment at its place (see `evidence`: the work behind it is NOT checked).
    Consistent(Evidence, Checked),
    /// The evidence does not hold, for this reason: the claim is not believed.
    Failed(String),
}

/// **One node's answer about one payment, and whose it is** (D-803 2d). Every statement the wallet prints about a payment is built from one or two of
/// these, so it can say "your node" or "two nodes" and never a bare fact.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeClaim {
    /// `host:port` the answer came from (empty for a transport with no address).
    pub node: String,
    pub inclusion: Inclusion,
    /// The node holds the payment in its pool.
    pub pending: bool,
    /// Story 16.22: when `pending`, whether the node says its pool holds this payment or another of the same coin.
    pub pending_is: PendingIs,
    /// Story 16.22: the node says it also saw a different payment of the same coin (held beside its pool; either may be mined).
    pub conflict_seen: bool,
    /// Stories 18.2 and 21.3: which payment the node says spent the note. Only [`SpentBy::This`] is ever "Paid"; [`SpentBy::Other`] is a different payment of
    /// this coin, however shallow; the other two are no attribution at all.
    pub spent_by: SpentBy,
    /// The block the node says spent the payment's note, with the tip it said it at.
    pub height: Option<u64>,
    pub tip_height: Option<u64>,
    /// How deep the payment must be before this wallet acts on the claim.
    pub needed_depth: Option<u64>,
    /// ⭐ Story 21.11: the `safe_depth` the NODE said (kept in the archive record as its word; it moves nothing here, Story 21.4). `None` for a claim with no
    /// node behind it.
    pub safe_depth: Option<u64>,
    /// ⭐ Story 21.4 (D-835): the WALLET's own tip, the other tip a depth is counted to ([`NodeClaim::depth`]): the block it has scanned to, or the lower block it
    /// last checked (`unchecked_to`). `None` for a claim as the
    /// transport made it; [`settle`] sets it on every claim before it judges or hands one back.
    pub scanned_tip: Option<u64>,
    /// Story 21.4: the block the wallet has scanned to, only when it is ABOVE `scanned_tip` (which is then the last block whose note root a scan checked, and
    /// the words call it that). `None` otherwise. [`settle`] sets it with `scanned_tip`.
    pub unchecked_to: Option<u64>,
    pub block_hash: Option<Field>,
    pub evidence: EvidenceState,
    /// ⭐ **Story 21.20 (D-835, T15): what the node said of its own sync state in the answer this claim is made from.** A node that says it is not synced, or whose
    /// tip is stale, is not decisive ([`NodeClaim::decisive`]): its "nothing has happened to your payment", its "a different payment was mined" and its
    /// silence are an older chain's, and decide nothing here.
    pub sync: NodeSync,
}

impl NodeClaim {
    /// Whether this node's word may decide anything: false when it says it is not synced or its tip is stale. A claim with no node behind it, and one from a
    /// node that does not send the fields (an older one), decide as they always did ([`NodeSync::decisive`]).
    pub fn decisive(&self) -> bool {
        self.sync.decisive()
    }

    /// A verdict with nothing behind it. The attribution is the one the verdict itself states ([`Inclusion::Included`] is "THIS payment is in a block",
    /// [`Inclusion::Superseded`] "a DIFFERENT one"); an undecided verdict attributes nothing.
    pub fn bare(inclusion: Inclusion) -> NodeClaim {
        NodeClaim {
            node: String::new(),
            inclusion,
            pending: false,
            pending_is: PendingIs::NotAsked,
            conflict_seen: false,
            spent_by: match inclusion {
                Inclusion::Included => SpentBy::This,
                Inclusion::Superseded => SpentBy::Other,
                Inclusion::NotYet => SpentBy::NotAsked,
            },
            height: None,
            tip_height: None,
            needed_depth: None,
            safe_depth: None,
            scanned_tip: None,
            unchecked_to: None,
            block_hash: None,
            evidence: EvidenceState::NotOffered,
            sync: NodeSync::UNKNOWN,
        }
    }

    /// Whether the claim was made under a TEST depth, shorter than any the shipped wallet waits for (only a test or a local test tool sets one:
    /// `GrpcTransport::with_final_depth`; nothing a node says can).
    pub fn test_depth(&self) -> bool {
        self.needed_depth.is_some_and(|n| n < ROLLBACK_CAP)
    }

    /// **Story 21.4:** whether the wallet has not scanned PAST the payment's block, so it has seen no depth at all, whatever tip the node says.
    pub fn depth_unseen(&self) -> bool {
        !self.test_depth() && matches!((self.height, self.scanned_tip), (Some(h), Some(s)) if s <= h)
    }

    /// ⭐ **Blocks between the payment's block and the LOWER of the node's tip and the wallet's own scanned tip** (Story 21.4, finding T14: one node can
    /// say any tip it likes). `None` when the wallet has not scanned past the block ([`NodeClaim::depth_unseen`]). A claim not yet put against the wallet's
    /// tip, and one under a test depth, is counted to the node's tip. `words` says which tip a depth was counted to.
    pub fn depth(&self) -> Option<u64> {
        if self.depth_unseen() {
            return None;
        }
        let node = self.tip_height?;
        let tip = match self.scanned_tip {
            Some(mine) if !self.test_depth() => node.min(mine),
            _ => node,
        };
        tip.checked_sub(self.height?)
    }

    /// Whether the block this claim names is as deep as this wallet needs it ([`ROLLBACK_CAP`] unless a test set another). A claim that names no block (a
    /// transport with no node behind it: [`NodeClaim::bare`]) has no depth to judge here, and rests on that transport's verdict.
    fn deep_enough(&self) -> bool {
        self.height.is_none() || self.depth().is_some_and(|d| d >= self.needed_depth.unwrap_or(ROLLBACK_CAP))
    }
}

/// Puts each claim against the wallet's own scanned tip (Story 21.4): the block it scanned to and, where it keeps a note tree, no higher than the block whose
/// note root it last checked. A scan cut short leaves blocks above that one unchecked, and Story 21.2 measures its rollback cap from a checked block, so a spend
/// recorded this deep stays out of reach of every rollback that cap allows.
fn on_my_tip(claims: &mut [NodeClaim], store: &Store) {
    let scanned = store.last_scanned_height();
    let mine = store.tree_verified_height().map_or(scanned, |checked| checked.min(scanned));
    for c in claims {
        c.scanned_tip = Some(mine);
        c.unchecked_to = (mine < scanned).then_some(scanned);
    }
}

/// What a NODE says the chain did with a payment, once it is deep enough by that node's figures. Since Story 21.9 it decides nothing ([`settle`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Inclusion {
    /// Not (finally) in a block: wait, or ask again.
    NotYet,
    /// THIS payment is in a block, deep enough to forget.
    Included,
    /// The payment's note was spent, deep enough to forget, by a DIFFERENT payment: this one lost and will never be mined.
    Superseded,
}

#[derive(Debug, thiserror::Error)]
pub enum SubmitError {
    /// ⛔ The node's reason, verbatim and nothing else: this Display is the reason itself.
    #[error("{0}")]
    Rejected(String),
    #[error("no node answered ({0}); the payment is kept on disk and can be submitted again")]
    Unreachable(String),
    #[error("{0}")]
    Io(String),
    #[error("{0}")]
    Store(#[from] StoreError),
    #[error("{0} is not a payment file ({1} bytes; a payment is {2})")]
    NotAPayment(String, usize, usize),
}

/// What happened to a submit that was not refused.
#[derive(Debug, PartialEq, Eq)]
pub enum Confirmation {
    /// Included: the wallet's own scan recorded the payment's two outputs in a block that is deep enough (Story 21.9), and the payment MOVED to the
    /// archive, with that record and what the node said (D-803 2a).
    Included,
    /// Not decided yet: no record, or a record not deep enough below this wallet's own checked tip. Nothing changed; the file stays.
    NotYet,
    /// Story 3.3d (DW-271), Story 21.9: a block the wallet scanned lists the payment's nullifier and holds neither output, so a DIFFERENT payment spent
    /// that coin and THIS one was never paid. Deep enough, the payment is archived (it can never be mined on that chain), but a caller must NOT tell
    /// its user that this payment arrived.
    Superseded,
    /// Story 16.6: the node says the payment is in a block and showed no evidence (an older node), and the scan has no record. Nothing changed.
    NoEvidence,
    /// Story 16.6: the node's evidence does not hold, for this reason, and the scan has no record. Nothing changed; the file stays.
    EvidenceFails(String),
    /// Story 21.9: the node says the payment is decided and the wallet's own scan has no record of it; Story 21.20: the node that was asked says it is not
    /// synced. Nothing changed; the file stays. The words say which.
    Held(String),
}

/// **Story 21.9: the record of the wallet's own scan that a statement rests on, put against the wallet's checked tip.** Every "included", "Paid:" and
/// "superseded" the wallet says of a payment on its own account is built from one of these.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scanned {
    /// A CHECKED record (its block is at or below the last one whose note root a scan checked).
    pub record: PaymentRecord,
    /// The wallet's own tip the depth is counted to (Story 21.4): the block it scanned to, or the lower block it last checked (`unchecked_to`).
    pub tip: u64,
    /// The block the wallet has scanned to, only when it is above `tip`.
    pub unchecked_to: Option<u64>,
    /// How deep the record must be before the payment is archived: [`ROLLBACK_CAP`], unless a test set another on its transport. Nothing a node says.
    pub needed_depth: u64,
}

impl Scanned {
    /// Blocks between the record's block and the wallet's own tip. No node's tip is in it (Story 21.9).
    pub fn depth(&self) -> u64 {
        self.tip.saturating_sub(self.record.height)
    }

    /// Whether the needed depth is a TEST depth, shorter than any the shipped wallet waits for.
    pub fn test_depth(&self) -> bool {
        self.needed_depth < ROLLBACK_CAP
    }

    pub fn deep_enough(&self) -> bool {
        self.tip.checked_sub(self.record.height).is_some_and(|d| d >= self.needed_depth)
    }

    /// Story 21.4: whether the wallet has scanned PAST the block, which "Paid:" needs.
    pub fn depth_seen(&self) -> bool {
        self.tip > self.record.height || self.test_depth()
    }

    pub fn is_included(&self) -> bool {
        matches!(self.record.fact, Fact::Included { .. })
    }

    /// Whether a node's claim says THIS payment, in the very block of this record: what "two nodes" may be counted on.
    pub fn agreed_by(&self, claim: &NodeClaim) -> bool {
        claim.spent_by == SpentBy::This
            && claim.inclusion != Inclusion::Superseded
            && claim.height == Some(self.record.height)
            && claim.block_hash.is_none_or(|h| h == self.record.block_hash)
            && !matches!(claim.evidence, EvidenceState::Missing | EvidenceState::Failed(_))
    }

    /// Whether a node's claim says something this record does not: the other fate, another block or hash, or evidence it was to give and did not, or that
    /// fails. (Since Story 22.11 no second node is asked about a payment, so nothing in `submit` calls this; Stories 21.11 and 21.23 compare headers.)
    pub fn contradicted_by(&self, claim: &NodeClaim) -> bool {
        let other_fate = if self.is_included() {
            claim.inclusion == Inclusion::Superseded || claim.spent_by == SpentBy::Other
        } else {
            claim.inclusion == Inclusion::Included || (claim.spent_by == SpentBy::This && claim.height.is_some())
        };
        other_fate
            || claim.height.is_some_and(|h| h != self.record.height)
            || claim.block_hash.is_some_and(|h| h != self.record.block_hash)
            || matches!(claim.evidence, EvidenceState::Missing | EvidenceState::Failed(_))
    }
}

/// What [`settle`] did, with what it rested on and where the payment is now.
#[derive(Debug)]
pub struct Settled {
    pub confirmation: Confirmation,
    /// The first node's claim (the only one: Story 22.11).
    pub claims: Vec<NodeClaim>,
    /// Where the payment was archived, when it was.
    pub archived_at: Option<PathBuf>,
    /// Story 21.9: the wallet's own record of the payment, when it has a checked one. Without it nothing is archived.
    pub scan: Option<Scanned>,
    /// Story 21.9: why the node asked gave no answer, where the wallet's record stands without one (the first claim then says nothing).
    pub silent: Option<String>,
    /// Story 21.9: said beside an outcome that rests on no record: what the wallet's scan does and does not know, and what finds a payment.
    pub note: Option<String>,
    /// ⭐ Story 22.11 (D-836): whether any node was asked about this payment. `false` only for [`decide_from_scan`]: the wallet's own record decided or
    /// holds it, and the single claim in `claims` is a bare stand-in that names no node and is no word of one.
    pub asked: bool,
}

/// The archive directory of an outbox file: `archive/` beside the `outbox/` directory the file is in, or `archive/` inside the directory it is in when that is
/// not called `outbox` (a payment kept elsewhere). Nothing in this crate deletes from it.
pub fn archive_dir_of(path: &Path) -> PathBuf {
    let dir = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => Path::new("."),
    };
    if dir.file_name().is_some_and(|n| n == "outbox") {
        dir.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new(".")).join("archive")
    } else {
        dir.join("archive")
    }
}

fn read_payment(path: &Path, key: Option<&crate::seal::LocalKey>) -> Result<(Vec<u8>, Vec<Field>), SubmitError> {
    // ⭐ Story 22.14: sealed or plain, through the one reader; the length is judged after the file is opened.
    let wire = match crate::seal::read_payment_file(path, key) {
        Ok(crate::seal::Opened::Payment(wire)) => wire,
        Ok(crate::seal::Opened::NotAPayment(len)) => return Err(SubmitError::NotAPayment(path.display().to_string(), len, crate::send::wire_size())),
        Err(e) => return Err(SubmitError::Io(e.words(path))),
    };
    // A payment is exactly one of the four lengths (751 or 1,551 B with one input, 793 or 1,593 B with two); anything else is refused before a byte of it is offered
    // to a node or, worse, recorded as a spent nullifier.
    let nullifiers = match crate::pair_pay::shape_of_len(wire.len()) {
        Some((crate::pair_pay::Shape::One, _)) => {
            // DW-231: the offset is `send::WIRE_NULLIFIER`, defined beside the layout and pinned against a real payment (tests/send.rs).
            vec![crate::send::wire_nullifier(&wire).expect("a one-input payment holds a nullifier")]
        },
        Some((crate::pair_pay::Shape::Two, _)) => {
            let at = |from: usize| -> Field { wire[from..from + 32].try_into().expect("32 bytes") };
            vec![at(crate::pair_pay::OFF2_NULLIFIER_A), at(crate::pair_pay::OFF2_NULLIFIER_B)]
        },
        None => return Err(SubmitError::NotAPayment(path.display().to_string(), wire.len(), crate::send::wire_size())),
    };
    Ok((wire, nullifiers))
}

fn transport_error(e: TransportError) -> SubmitError {
    match e {
        TransportError::Rejected(r) => SubmitError::Rejected(r),
        TransportError::Unreachable(r) => SubmitError::Unreachable(r),
        TransportError::Malformed(r) => SubmitError::Io(r),
        TransportError::Protocol(r) => SubmitError::Unreachable(format!("the node broke the protocol: {r}")),
    }
}

/// Offer the payment file's bytes, exactly, to the transport. The file is never touched. A rejection comes back verbatim;
/// an unreachable node is a distinct, re-submittable error.
pub fn submit(path: &Path, transport: &dyn Transport, key: Option<&crate::seal::LocalKey>) -> Result<(), SubmitError> {
    let (wire, _) = read_payment(path, key)?;
    transport.submit(&wire).map_err(|e| match e {
        TransportError::Rejected(r) => SubmitError::Rejected(r),
        TransportError::Unreachable(r) => SubmitError::Unreachable(r),
        TransportError::Malformed(r) => SubmitError::Io(r),
        TransportError::Protocol(r) => SubmitError::Unreachable(format!("the node broke the protocol: {r}")),
    })
}

/// Ask where the payment is and settle it. Only the wallet's own record, deep enough, moves the payment (Story 21.9), and it is ARCHIVED, never deleted
/// (D-803 2a). The scan saved that record, with the spends, before this ran, so a crash here leaves them on disk and a re-checkable file, never a lost
/// payment.
pub fn confirm(path: &Path, transport: &dyn Transport, store: &mut Store) -> Result<Confirmation, SubmitError> {
    Ok(settle_one(path, transport, store)?.confirmation)
}

/// The wallet's checked record of these payment bytes, if it has one.
fn checked_record(store: &Store, wire: &[u8]) -> Option<PaymentRecord> {
    PaymentKey::of(wire).and_then(|k| store.payment_record(&k)).filter(|r| r.checked)
}

/// [`confirm`] with the claim and the record it rested on and where the payment went, for the words (`words::settled`). A node that gives no answer
/// is an error, unless the wallet's own record is there: that record needs no node (Story 21.9).
pub fn settle_one(path: &Path, transport: &dyn Transport, store: &mut Store) -> Result<Settled, SubmitError> {
    let (wire, nullifiers) = read_payment(path, Some(&store.local_key()?))?;
    match transport.inclusion_report(&wire) {
        Ok(claim) => settle(path, &wire, &nullifiers, vec![claim], store),
        Err(e) => {
            if checked_record(store, &wire).is_none() {
                return Err(transport_error(e));
            }
            // The bare claim stands in for the node that was asked, so a line can name it; it is not a word of that node and is not kept as one.
            settle_asked(path, &wire, &nullifiers, vec![NodeClaim::bare(Inclusion::NotYet)], Some(reason_of(e)), store)
        },
    }
}

fn reason_of(e: TransportError) -> String {
    match e {
        TransportError::Rejected(r) | TransportError::Unreachable(r) | TransportError::Malformed(r) | TransportError::Protocol(r) => r,
    }
}

/// ⭐ **Story 22.11 (D-836, L14): what the wallet's OWN scan decides about a payment, with no node asked.** `None` when the scan has no checked record of
/// these bytes: that payment is undecided, and only then may a node be asked about it (`status::check_outbox_with`). With a checked record that is deep
/// enough below the wallet's own checked tip the payment is ARCHIVED exactly as [`settle`] would, with the bare claim standing in for the node and no claim
/// kept; one not yet deep enough is [`Confirmation::NotYet`], waiting, nothing moved. The function takes no transport: the type says it asks no node.
/// `test_depth` is a test's own depth, as `Transport::test_final_depth` gives it; `None` is [`ROLLBACK_CAP`].
pub fn decide_from_scan(path: &Path, store: &Store, test_depth: Option<u64>) -> Result<Option<Settled>, SubmitError> {
    let (wire, _) = read_payment(path, Some(&store.local_key()?))?;
    let Some(record) = checked_record(store, &wire) else {
        return Ok(None);
    };
    // `test_depth` is a test's own shorter depth (`Transport::test_final_depth`), never a node's word; `None` is the wallet's own `ROLLBACK_CAP`.
    let mut claims = vec![NodeClaim { needed_depth: test_depth, ..NodeClaim::bare(Inclusion::NotYet) }];
    on_my_tip(&mut claims, store);
    let scan = scanned(record, &claims[0]);
    if !scan.deep_enough() {
        return Ok(Some(Settled { confirmation: Confirmation::NotYet, claims, archived_at: None, scan: Some(scan), silent: None, note: None, asked: false }));
    }
    let (confirmation, outcome) = if scan.is_included() { (Confirmation::Included, "included") } else { (Confirmation::Superseded, "superseded") };
    let archived = crate::archive::file_with_record(path, &wire, &archive_dir_of(path), outcome, &[], Some(&scan), Some(&store.local_key()?)).map_err(SubmitError::Io)?;
    Ok(Some(Settled { confirmation, claims, archived_at: Some(archived), scan: Some(scan), silent: None, note: None, asked: false }))
}

/// The record against the tip [`on_my_tip`] put on the claim.
fn scanned(record: PaymentRecord, claim: &NodeClaim) -> Scanned {
    Scanned {
        record,
        tip: claim.scanned_tip.unwrap_or(0),
        unchecked_to: claim.unchecked_to,
        needed_depth: claim.needed_depth.unwrap_or(ROLLBACK_CAP),
    }
}

/// **The one decision (Story 21.9, D-835), from the claim already in hand.** The payment is archived only on the wallet's own checked record of it, once
/// that record is deep enough below the wallet's own tip: "included" for the two outputs seen side by side, "superseded" for the nullifier seen without
/// them. No claim, no evidence and no node's tip decides it, in either direction. Without a record nothing is archived, whatever any node says. The one
/// claim is the user's own node's: ⭐ since Story 22.11 a second node is never asked about a payment, so a settle holds exactly one. The store is read,
/// never changed.
pub fn settle(path: &Path, wire: &[u8], nullifiers: &[Field], claims: Vec<NodeClaim>, store: &mut Store) -> Result<Settled, SubmitError> {
    settle_asked(path, wire, nullifiers, claims, None, store)
}

/// [`settle`], where `silent` says why the one node asked gave no answer (then `claims` only names it, and the archive keeps no claim).
fn settle_asked(path: &Path, wire: &[u8], nullifiers: &[Field], mut claims: Vec<NodeClaim>, silent: Option<String>, store: &mut Store) -> Result<Settled, SubmitError> {
    if claims.len() != 1 {
        return Err(SubmitError::Io("Story 22.11: a settle rests on one node's claim; a second node is never asked about a payment".to_string()));
    }
    on_my_tip(&mut claims, store);
    let Some(record) = checked_record(store, wire) else {
        return Ok(without_record(wire, nullifiers, claims, store));
    };
    let first = claims.first().expect("a settle has a first claim");
    let scan = scanned(record, first);
    // ⭐ Story 21.20 (D-835, T15): a payment is not called LOST (superseded) while a node that was asked says it is not synced, or its tip is stale: that
    // verdict, drawn from blocks a node that is behind served, is not made on the word of a node that says it is not the chain. It is held and said.
    if !scan.is_included() {
        if let Some(behind) = claims.iter().find(|c| !c.decisive()) {
            let why = crate::words::unsynced_hold(behind);
            return Ok(Settled { confirmation: Confirmation::Held(why), claims, archived_at: None, scan: Some(scan), silent, note: None, asked: true });
        }
    }
    if !scan.deep_enough() {
        return Ok(Settled { confirmation: Confirmation::NotYet, claims, archived_at: None, scan: Some(scan), silent, note: None, asked: true });
    }
    let (confirmation, outcome) = if scan.is_included() { (Confirmation::Included, "included") } else { (Confirmation::Superseded, "superseded") };
    // A file moved away between the read and here (a concurrent check) is the answer we want; a check AFTER the move fails in `read_payment` instead.
    let said: &[NodeClaim] = if silent.is_some() { &[] } else { &claims };
    let local = store.local_key()?;
    let archived = crate::archive::file_with_record(path, wire, &archive_dir_of(path), outcome, said, Some(&scan), Some(&local)).map_err(SubmitError::Io)?;
    Ok(Settled { confirmation, claims, archived_at: Some(archived), scan: Some(scan), silent, note: None, asked: true })
}

/// **Nothing is archived without the wallet's record.** What is left is to say why: what the node claims, what its evidence lacks, and what the wallet's
/// scan does and does not know, with what would find the payment. "No record" is never worded as "not included".
fn without_record(wire: &[u8], nullifiers: &[Field], claims: Vec<NodeClaim>, store: &Store) -> Settled {
    let knows = scan_knows(wire, nullifiers, store);
    let confirmation = unrecorded(&claims, store, &knows);
    let note = match &confirmation {
        // The one held sentence that already says it all; it does not speak of a record not yet checked.
        Confirmation::Held(why) if knows.unchecked.is_none() && why.contains(crate::words::NO_RECORD_LEAD) => None,
        _ => crate::words::no_record_note(&claims[0], &knows),
    };
    Settled { confirmation, claims, archived_at: None, scan: None, silent: None, note, asked: true }
}

/// What the wallet's scan knows of a payment it has no checked record of.
fn scan_knows(wire: &[u8], nullifiers: &[Field], store: &Store) -> crate::words::ScanKnows {
    let unchecked = PaymentKey::of(wire).and_then(|k| store.payment_record(&k)).map(|r| r.height);
    // The highest block in which the wallet's scan saw a coin of this payment spent.
    let spend_seen = nullifiers
        .iter()
        .filter_map(|nf| match store.spend_mark(nf) {
            Some(SpendMark::At(h)) => Some(h),
            _ => None,
        })
        .max();
    crate::words::ScanKnows { unchecked, spend_seen, scanned: store.last_scanned_height() }
}

/// What to call a payment that has no record.
fn unrecorded(claims: &[NodeClaim], store: &Store, knows: &crate::words::ScanKnows) -> Confirmation {
    let first = &claims[0];
    if first.inclusion == Inclusion::NotYet {
        return Confirmation::NotYet;
    }
    // ⭐ Story 21.20: what a node that says it is not synced (or stale) says of a payment decides nothing, whatever evidence comes with it: held and said.
    if let Some(behind) = claims.iter().find(|c| !c.decisive()) {
        return Confirmation::Held(crate::words::unsynced_hold(behind));
    }
    match &first.evidence {
        EvidenceState::Missing => return Confirmation::NoEvidence,
        EvidenceState::Failed(why) => return Confirmation::EvidenceFails(why.clone()),
        EvidenceState::NotOffered | EvidenceState::Consistent(..) => {},
    }
    // Story 18.4 (DR-19): a "different payment of this coin was mined" whose evidence names no block of this wallet's is said to fail for that reason.
    // ⛔ Story 21.9: evidence that DOES name the wallet's block no longer makes the claim act: it never showed that the block holds the spend.
    if first.inclusion == Inclusion::Superseded {
        for claim in claims {
            let why = match &claim.evidence {
                EvidenceState::Consistent(e, checked) => match store.block_hash(checked.height) {
                    Some(mine) if mine == e.block_hash => None,
                    Some(_) => Some(format!("its block {} is not the block this wallet scanned at that height", checked.height)),
                    None => Some(format!("this wallet has not scanned block {}, so it cannot compare the evidence with its own copy; scan, then ask again", checked.height)),
                },
                // `Missing` and `Failed` on the first claim were returned above; a second node is never asked. A bare word is not evidence.
                _ => Some("a claim that a different payment was mined comes with no evidence this wallet can check".to_string()),
            };
            if let Some(why) = why {
                return Confirmation::EvidenceFails(why);
            }
        }
    }
    // Story 21.4: a block the node names that the wallet's own tip does not yet put deep enough is said as that, with how to bring the tip up.
    if !claims.iter().all(NodeClaim::deep_enough) {
        return Confirmation::NotYet;
    }
    Confirmation::Held(crate::words::no_record(first, knows))
}

/// DW-222: the city hand-off of a holder-facing spend. The override, else the default, else REFUSE (D-49): an `Err` here
/// is a refusal to spend, never a fallback. The request carries exactly the resolved city.
#[derive(Debug, Clone)]
pub struct SpendPlan {
    pub request: PaymentRequest,
    pub chosen: Chosen,
    /// The warning D-49 requires with this choice.
    pub warning: &'static str,
}

pub fn plan_spend(default_city: Option<u32>, override_city: Option<u32>, recipient: crate::pair::PairAddress, amount: u64, epoch: u32) -> Result<SpendPlan, CityError> {
    let chosen = city::resolve(default_city, override_city)?;
    Ok(SpendPlan { request: PaymentRequest { recipient, amount, city: chosen.city, epoch }, warning: chosen.warning(), chosen })
}
