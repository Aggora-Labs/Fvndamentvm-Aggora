//! **Story 21.26b (D-835, E-2): a payer can hand over a receipt, and anyone can check it.** `[CANDIDATE]`; nothing here clears I-9.
//!
//! A receipt is ONE file that shows a payment's recipient output in a block, so a question ("they say they were not paid") can be settled by someone other than
//! the payer's node. It holds the OPENING of the recipient's output, the block the payer's own scan recorded, and the inclusion evidence of that block.
//!
//! The wallet keeps that evidence only when `status` asked a node about the payment, and `status` asks none about a payment the scan decided. So for an ordinary
//! payment there is none, and `receipt --node` may ask one node for it, once, after every check that needs no node ([`Receipt::look`], [`Wanted`]).
//!
//! ## The file (`receipt.v1`, all integers little-endian, no padding, no trailing byte)
//!
//! ```text
//! magic          7   "AGCRCPT"
//! version        1   1
//! network        1   the network's wire byte (0xA5 main, 0x14 test, 0x29 local: `evidence::network_byte`)
//! pk            32   the recipient's address, first key
//! pk_d          32   the recipient's address, second key
//! amount         8   u64, atomic units (COIN = 10^9)
//! rseed         32   the output's randomness seed; the commitment's blinding is `enc::note_r(rseed)`
//! stamp          4   u32, the epoch the output was created in
//! commitment    32   H(TAG_NOTE, pk, amount, note_r(rseed), stamp)
//! height         8   the block the wallet's scan recorded
//! block_hash    32
//! first_leaf     8   the tree index of the earlier of the payment's two output leaves (the pair is adjacent)
//! -- the evidence (the node's `status` evidence: kept in the archive, or asked for by `receipt --node`) --
//! header_len     4   <= 64 KiB, then that many bytes (the header, canonical bytes)
//! ids_len        4   a multiple of 32, <= MAX_IDS * 32, then the one-input transaction ids
//! two_len        4   as above, then the two-input transaction ids
//! coinbase_len   1   0 or 64, then the coinbase
//! list_roots   160   five roots
//! position       4   u32
//! listed         1   0 one-input, 1 two-input, 2 not in block
//! ```
//!
//! The reader checks every length before it allocates or slices, and refuses a file that is too long, too short, of another version or with a byte left over.
//!
//! ## What it proves, and what it does not
//!
//! **Proves:** a payment of the amount to the address sits in the block (its output leaf is among the block's leaves, found on a node the CHECKER chose).
//! **Does NOT prove who paid:** the payer and the recipient both hold the opening, so either can make this file. Binding the payer needs a signature
//! construction, which is out of scope. **Reveals:** to whoever holds the file, the link between the leaf and the address's keys and the amount. Later spends stay
//! unlinkable: a nullifier needs the spending key, which no receipt holds. The file is not secret but it is not for everyone: show it to the people the question
//! is for. It holds neither the seed, nor a spending key, nor the opening of the payment's change output.
use crate::enc::note_r;
use crate::evidence::{self, Evidence, Listed};
use crate::grpc::GrpcTransport;
use crate::hash::{Field, Hasher};
use crate::inclusion::{Fact, PaymentRecord, PaymentWatch};
use crate::store::{SentRecord, Store};
use agc_constants::Network;
use std::path::Path;

/// The first seven bytes of a receipt file.
pub const MAGIC: &[u8; 7] = b"AGCRCPT";
/// The format's version byte.
pub const VERSION: u8 = 1;
/// The extension a receipt is written with.
pub const EXTENSION: &str = "agcreceipt";
/// The most bytes a receipt file may have: the fixed part, the header, two id lists of the most a block can hold, the coinbase and the roots.
pub const MAX_FILE_BYTES: usize = 7 + 1 + 1 + 32 + 32 + 8 + 32 + 4 + 32 + 8 + 32 + 8 + 4 + evidence::MAX_HEADER_BYTES + 4 + 32 * evidence::MAX_IDS + 4 + 32 * evidence::MAX_IDS + 1 + 64 + 160 + 4 + 1;

/// A receipt, as the file holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub network: Network,
    pub pk: Field,
    pub pk_d: [u8; 32],
    pub amount: u64,
    pub rseed: [u8; 32],
    pub stamp: u32,
    pub commitment: Field,
    pub height: u64,
    pub block_hash: Field,
    pub first_leaf: u64,
    pub evidence: Evidence,
}

/// Every way a receipt is refused, each by its own name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReceiptError {
    /// `receipt`: this wallet has no sent record of the payment.
    NoSentRecord(String),
    /// `receipt`: this wallet's own scan never recorded the payment in a block, so a receipt would be a node's word, not a fact of the chain it scanned.
    NotScannedIntoBlock(String),
    /// `receipt`: the scan's record is of a payment another one superseded.
    Superseded(String),
    /// `receipt`: the record is in a block the scan has not checked against a node's note root.
    NotChecked(String),
    /// `receipt`: the wallet kept no evidence for the block its scan recorded.
    NoEvidence(String),
    /// `receipt --node`: the payment's bytes are not in a file beside the wallet, so there is nothing to ask a node about.
    NoPaymentFile(String),
    /// `receipt --node`: the node's answer holds no inclusion evidence.
    NodeSentNoEvidence { node: String, payment: String },
    /// `receipt --node`: the node's evidence does not check for this payment and network.
    NodeEvidenceDoesNotHold { node: String, why: String },
    /// `receipt --node`: the node's evidence does not place the payment in its block.
    NodeEvidenceNotInBlock { node: String },
    /// `receipt --node`: the node's evidence is of another block than the one the scan recorded.
    NodeEvidenceOfOtherBlock { node: String, served: Field },
    /// The evidence does not hold together (or is of another block than the receipt names).
    EvidenceDoesNotHold(String),
    /// The opening does not open to the commitment.
    OpeningDoesNotOpen,
    /// The file is not a receipt: wrong magic.
    NotAReceipt,
    /// A version this wallet does not read.
    WrongVersion(u8),
    /// The file ends before its fields do.
    Truncated,
    /// A length in the file is outside what an honest file holds.
    LengthOutOfBounds(&'static str),
    /// Bytes remain after the last field.
    TrailingBytes(usize),
    /// A byte that names a network or a list that does not exist.
    UnknownCode(&'static str),
    /// The file is longer than any receipt can be.
    TooLarge,
    /// A node's answer could not be had.
    NodeAnswered { node: String, why: String },
    /// A node does not have the block, or its block is not the one the receipt names.
    BlockDiffers { node: String, served: Field },
    /// The block on the node holds no leaf with the receipt's commitment where the receipt says.
    LeafMissing { node: String },
    /// The receipt's leaf position is not inside the block's leaves.
    LeafOutsideBlock { node: String },
    /// The file's network is not one this build knows (it cannot be: kept for a future byte).
    OtherNetwork,
    /// The receipt's header height is not the receipt's height.
    HeightDiffers { header: u64, receipt: u64 },
    /// `check` was given no node to ask: a receipt is checked on a node the checker chose, and with none nothing was checked.
    NoNodeAsked,
    /// Two nodes served the block but disagree about where the commitment is.
    NodesDisagree { first: String, first_leaf: u64, other: String, other_leaf: u64 },
    /// An I/O error on the file.
    Io(String),
}

impl std::fmt::Display for ReceiptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use ReceiptError::*;
        match self {
            NoSentRecord(p) => write!(f, "no receipt: this wallet has no record of having built a payment named {}. `agc-wallet sent` lists the ones it has.", crate::words::inert(p)),
            NotScannedIntoBlock(p) => write!(f, "no receipt: this wallet's own scan has not recorded payment {} in a block. A receipt of it would rest on a node's word, not on a block this wallet read, so nothing was written. Run `agc-wallet scan --node HOST:PORT`, then `status`.", crate::words::inert(p)),
            Superseded(p) => write!(f, "no receipt: this wallet's scan recorded that another payment spent payment {}'s coin; no block holds payment {}.", crate::words::inert(p), crate::words::inert(p)),
            NotChecked(p) => write!(f, "no receipt: the block this wallet recorded payment {} in is above the last block whose note root a scan checked. Scan again, then ask again.", crate::words::inert(p)),
            NoEvidence(p) => write!(f, "no receipt: this wallet holds no inclusion evidence for payment {p}, and `receipt` asks no node unless you name one. Nothing was written. Run `agc-wallet receipt {p} --node HOST:PORT`: it asks that one node for the evidence once, and that names this payment to that node.", p = crate::words::inert(p)),
            NoPaymentFile(p) => write!(f, "no receipt: the file of payment {} is not in outbox/ or archive/ beside the wallet file, so there is nothing to ask a node about. No node was asked and nothing was written.", crate::words::inert(p)),
            NodeSentNoEvidence { node, payment } => write!(f, "no receipt: {} sent no inclusion evidence for payment {}: it does not have the payment in a block, or cannot show it. Nothing was written.", crate::words::inert(node), crate::words::inert(payment)),
            NodeEvidenceDoesNotHold { node, why } => write!(f, "no receipt: the inclusion evidence {} sent does not hold: {}. Nothing was written.", crate::words::inert(node), crate::words::inert(why)),
            NodeEvidenceNotInBlock { node } => write!(f, "no receipt: the evidence {} sent says the payment is not in that block, and this wallet's scan found it in one. Nothing was written.", crate::words::inert(node)),
            NodeEvidenceOfOtherBlock { node, served } => write!(f, "no receipt: the evidence {} sent is of block {}, not of the block this wallet's scan recorded. Nothing was written.", crate::words::inert(node), hex(served)),
            EvidenceDoesNotHold(why) => write!(f, "the evidence does not hold together: {}", crate::words::inert(why)),
            OpeningDoesNotOpen => write!(f, "the opening (address, amount, randomness, stamp) does not give the commitment the receipt names: the file was changed, or is not what it says"),
            NotAReceipt => write!(f, "this is not a receipt file (its first bytes are not the receipt magic)"),
            WrongVersion(v) => write!(f, "this receipt is version {v}; this wallet reads version {VERSION}"),
            Truncated => write!(f, "this receipt ends before its fields do"),
            LengthOutOfBounds(what) => write!(f, "this receipt names {what} of a length no honest receipt has"),
            TrailingBytes(n) => write!(f, "this receipt has {n} byte(s) after its last field"),
            UnknownCode(what) => write!(f, "this receipt holds a code for {what} that is not defined"),
            TooLarge => write!(f, "this file is longer than any receipt can be"),
            NodeAnswered { node, why } => write!(f, "{} did not answer the question: {}", crate::words::inert(node), crate::words::inert(why)),
            BlockDiffers { node, served } => write!(f, "{} serves a block at that height that is not the receipt's (its hash is {}): either the receipt is of a chain that node does not follow, or the node is not on this chain", crate::words::inert(node), hex(served)),
            LeafMissing { node } => write!(f, "{} serves the receipt's block, and no leaf of it holds the receipt's commitment where the receipt says", crate::words::inert(node)),
            LeafOutsideBlock { node } => write!(f, "the receipt's leaf is not among the leaves of the block {} serves", crate::words::inert(node)),
            OtherNetwork => write!(f, "this receipt names a network this wallet does not know"),
            HeightDiffers { header, receipt } => write!(f, "the evidence's header is of block {header}, the receipt says block {receipt}"),
            NoNodeAsked => write!(f, "no node was asked: a receipt is checked on a node you choose (--node HOST:PORT), and with none nothing was checked"),
            NodesDisagree { first, first_leaf, other, other_leaf } => write!(f, "{} finds the commitment at leaf {first_leaf} and {} at leaf {other_leaf}: two nodes that disagree about one block, so nothing is shown", crate::words::inert(first), crate::words::inert(other)),
            Io(why) => write!(f, "{}", crate::words::inert(why)),
        }
    }
}

impl std::error::Error for ReceiptError {}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 || !s.is_ascii() {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

fn network_of_byte(b: u8) -> Option<Network> {
    [Network::MainNet, Network::TestNet, Network::LocalNet].into_iter().find(|n| evidence::network_byte(*n) == b)
}

fn listed_code(l: Listed) -> u8 {
    match l {
        Listed::OneInput => 0,
        Listed::TwoInput => 1,
        Listed::NotInBlock => 2,
    }
}

/// The commitment an opening gives, by this wallet's own function.
pub fn commitment_of(pk: &Field, amount: u64, rseed: &[u8; 32], stamp: u32) -> Result<Field, ReceiptError> {
    let mut h = Hasher::new().map_err(|e| ReceiptError::Io(e.to_string()))?;
    h.note(pk, amount, &note_r(rseed), stamp).map_err(|e| ReceiptError::Io(e.to_string()))
}

impl Receipt {
    /// The file's bytes.
    pub fn encode(&self) -> Vec<u8> {
        let e = &self.evidence;
        let mut o = Vec::with_capacity(512 + e.header.len() + e.payment_ids.len() + e.two_input_ids.len());
        o.extend_from_slice(MAGIC);
        o.push(VERSION);
        o.push(evidence::network_byte(self.network));
        o.extend_from_slice(&self.pk);
        o.extend_from_slice(&self.pk_d);
        o.extend_from_slice(&self.amount.to_le_bytes());
        o.extend_from_slice(&self.rseed);
        o.extend_from_slice(&self.stamp.to_le_bytes());
        o.extend_from_slice(&self.commitment);
        o.extend_from_slice(&self.height.to_le_bytes());
        o.extend_from_slice(&self.block_hash);
        o.extend_from_slice(&self.first_leaf.to_le_bytes());
        o.extend_from_slice(&(e.header.len() as u32).to_le_bytes());
        o.extend_from_slice(&e.header);
        o.extend_from_slice(&(e.payment_ids.len() as u32).to_le_bytes());
        o.extend_from_slice(&e.payment_ids);
        o.extend_from_slice(&(e.two_input_ids.len() as u32).to_le_bytes());
        o.extend_from_slice(&e.two_input_ids);
        o.push(e.coinbase.len() as u8);
        o.extend_from_slice(&e.coinbase);
        o.extend_from_slice(&e.list_roots);
        o.extend_from_slice(&e.position.to_le_bytes());
        o.push(listed_code(e.listed));
        o
    }

    /// Reads a receipt STRICTLY: every length is checked against its bound and against what is left before anything is taken; nothing may remain.
    pub fn decode(bytes: &[u8]) -> Result<Receipt, ReceiptError> {
        if bytes.len() > MAX_FILE_BYTES {
            return Err(ReceiptError::TooLarge);
        }
        let mut r = Reader { b: bytes, at: 0 };
        if r.take(7).map_err(|_| ReceiptError::NotAReceipt)? != MAGIC {
            return Err(ReceiptError::NotAReceipt);
        }
        let version = r.u8()?;
        if version != VERSION {
            return Err(ReceiptError::WrongVersion(version));
        }
        let network = network_of_byte(r.u8()?).ok_or(ReceiptError::UnknownCode("the network"))?;
        let pk = r.arr32()?;
        let pk_d = r.arr32()?;
        let amount = r.u64()?;
        let rseed = r.arr32()?;
        let stamp = r.u32()?;
        let commitment = r.arr32()?;
        let height = r.u64()?;
        let block_hash = r.arr32()?;
        let first_leaf = r.u64()?;
        let header_len = r.u32()? as usize;
        if header_len > evidence::MAX_HEADER_BYTES {
            return Err(ReceiptError::LengthOutOfBounds("a header"));
        }
        let header = r.take(header_len)?.to_vec();
        let ids_len = r.u32()? as usize;
        if ids_len % 32 != 0 || ids_len / 32 > evidence::MAX_IDS {
            return Err(ReceiptError::LengthOutOfBounds("the one-input transaction ids"));
        }
        let payment_ids = r.take(ids_len)?.to_vec();
        let two_len = r.u32()? as usize;
        if two_len % 32 != 0 || two_len / 32 > evidence::MAX_IDS {
            return Err(ReceiptError::LengthOutOfBounds("the two-input transaction ids"));
        }
        let two_input_ids = r.take(two_len)?.to_vec();
        let coinbase_len = r.u8()? as usize;
        if coinbase_len != 0 && coinbase_len != 64 {
            return Err(ReceiptError::LengthOutOfBounds("a coinbase"));
        }
        let coinbase = r.take(coinbase_len)?.to_vec();
        let list_roots = r.take(160)?.to_vec();
        let position = r.u32()?;
        let listed = match r.u8()? {
            0 => Listed::OneInput,
            1 => Listed::TwoInput,
            2 => Listed::NotInBlock,
            _ => return Err(ReceiptError::UnknownCode("the list")),
        };
        if r.at != bytes.len() {
            return Err(ReceiptError::TrailingBytes(bytes.len() - r.at));
        }
        Ok(Receipt {
            network,
            pk,
            pk_d,
            amount,
            rseed,
            stamp,
            commitment,
            height,
            block_hash,
            first_leaf,
            evidence: Evidence { block_hash, header, payment_ids, two_input_ids, coinbase, list_roots, position, listed },
        })
    }

    /// Reads the file at `path`: its size is judged BEFORE it is read, so a huge file is never taken into memory.
    pub fn read(path: &Path) -> Result<Receipt, ReceiptError> {
        let io = |e: std::io::Error| ReceiptError::Io(format!("{}: {e}", path.display()));
        let meta = std::fs::metadata(path).map_err(io)?;
        if !meta.is_file() {
            return Err(ReceiptError::Io(format!("{}: not a regular file", path.display())));
        }
        if meta.len() > MAX_FILE_BYTES as u64 {
            return Err(ReceiptError::TooLarge);
        }
        Receipt::decode(&std::fs::read(path).map_err(io)?)
    }

    /// What every reader checks with no node: the opening gives the commitment, and the evidence holds together, is of the block the receipt names and of its
    /// height. The evidence is never trusted for more than that (it holds no proof of work).
    pub fn check_local(&self) -> Result<(), ReceiptError> {
        if commitment_of(&self.pk, self.amount, &self.rseed, self.stamp)? != self.commitment {
            return Err(ReceiptError::OpeningDoesNotOpen);
        }
        if self.evidence.block_hash != self.block_hash {
            return Err(ReceiptError::EvidenceDoesNotHold("it is the evidence of another block than the one the receipt names".into()));
        }
        if self.evidence.listed == Listed::NotInBlock {
            return Err(ReceiptError::EvidenceDoesNotHold("the evidence says the payment is not in the block".into()));
        }
        let c = evidence::check_block(&self.evidence, evidence::network_byte(self.network)).map_err(ReceiptError::EvidenceDoesNotHold)?;
        if c.height != self.height {
            return Err(ReceiptError::HeightDiffers { header: c.height, receipt: self.height });
        }
        Ok(())
    }

    /// Makes the receipt of the payment `sent` names from the wallet's own scan record and the evidence it kept. Every refusal is named; nothing is made up.
    pub fn assemble(sent: &SentRecord, record: Option<&PaymentRecord>, evidence: Option<Evidence>) -> Result<Receipt, ReceiptError> {
        let name = sent.payment.clone();
        let record = record.ok_or_else(|| ReceiptError::NotScannedIntoBlock(name.clone()))?;
        let first_leaf = match record.fact {
            Fact::Included { first_leaf } => first_leaf,
            Fact::Superseded => return Err(ReceiptError::Superseded(name)),
        };
        if !record.checked {
            return Err(ReceiptError::NotChecked(name));
        }
        let evidence = evidence.ok_or_else(|| ReceiptError::NoEvidence(name))?;
        let r = Receipt {
            network: sent.network,
            pk: sent.paid.recipient.pk,
            pk_d: sent.paid.recipient.pk_d,
            amount: sent.paid.amount,
            rseed: sent.paid.rseed,
            stamp: sent.paid.stamp,
            commitment: sent.commitment,
            height: record.height,
            block_hash: record.block_hash,
            first_leaf,
            evidence,
        };
        r.check_local()?;
        Ok(r)
    }

    /// `receipt PAYMENT` with no node: the sent record named `payment`, the scan's record of it and the evidence kept in `archive/` beside the wallet file.
    pub fn build(store: &Store, payment: &str) -> Result<Receipt, ReceiptError> {
        match Receipt::look(store, payment)? {
            Found::Made(r) => Ok(*r),
            Found::Wanting { why, .. } => Err(why),
        }
    }

    /// What the wallet holds for a receipt of `payment`, with no node asked. Every refusal that does not depend on the evidence is an `Err` here, so a payment
    /// that could not get a receipt is never named to a node.
    pub fn look(store: &Store, payment: &str) -> Result<Found, ReceiptError> {
        let sent = store
            .sent_records()
            .map_err(|e| ReceiptError::Io(e.to_string()))?
            .into_iter()
            .find(|s| s.payment == payment)
            .ok_or_else(|| ReceiptError::NoSentRecord(payment.to_string()))?;
        let record = store.payment_record(&sent.key());
        let local = store.local_key().map_err(|e| ReceiptError::Io(e.to_string()))?;
        let evidence = match &record {
            Some(r) => evidence_in_archive(&crate::route::archive_dir(store.path()), payment, &r.block_hash, Some(&local)),
            None => None,
        };
        let why = match Receipt::assemble(&sent, record.as_ref(), evidence) {
            Ok(r) => return Ok(Found::Made(Box::new(r))),
            // Only these are about the evidence: another node's copy may serve.
            Err(e @ (ReceiptError::NoEvidence(_) | ReceiptError::EvidenceDoesNotHold(_) | ReceiptError::HeightDiffers { .. })) => e,
            Err(e) => return Err(e),
        };
        // `assemble` judges the opening only once it has evidence.
        if commitment_of(&sent.paid.recipient.pk, sent.paid.amount, &sent.paid.rseed, sent.paid.stamp)? != sent.commitment {
            return Err(ReceiptError::OpeningDoesNotOpen);
        }
        let record = record.ok_or_else(|| ReceiptError::NotScannedIntoBlock(sent.payment.clone()))?;
        Ok(Found::Wanting { wanted: Box::new(Wanted { sent, record }), why })
    }
}

/// What [`Receipt::look`] found.
pub enum Found {
    /// The evidence the wallet kept made the receipt: no node is needed.
    Made(Box<Receipt>),
    /// Everything but usable evidence is here. `why` is the refusal to give when no node was named.
    Wanting { wanted: Box<Wanted>, why: ReceiptError },
}

/// A payment the wallet's own scan recorded in a checked block, for which only the evidence is missing.
pub struct Wanted {
    sent: SentRecord,
    record: PaymentRecord,
}

impl Wanted {
    /// The payment's bytes, from its file beside the wallet (found by its outputs, as `sent` finds it). Called before a node is told of anything.
    pub fn wire(&self, store: &Store) -> Result<Vec<u8>, ReceiptError> {
        let none = || ReceiptError::NoPaymentFile(self.sent.payment.clone());
        let local = store.local_key().map_err(|e| ReceiptError::Io(e.to_string()))?;
        let watch = PaymentWatch::load(store.path(), &[], Some(&local)).map_err(ReceiptError::Io)?;
        let path = watch.path_of(&self.sent.key()).ok_or_else(none)?;
        match crate::seal::read_payment_file(path, Some(&local)) {
            // The file must be the payment that was named, not another with the same outputs.
            Ok(crate::seal::Opened::Payment(wire)) if crate::route::payment_name(&wire) == self.sent.payment => Ok(wire),
            Ok(_) => Err(none()),
            Err(e) => Err(ReceiptError::Io(e.words(path))),
        }
    }

    /// Asks ONE node, once, for the inclusion evidence of this payment and makes the receipt of it. Nothing the node says is believed beyond the evidence: it
    /// must check for these bytes on this network, place the payment in its block and be of the block the wallet's scan recorded. The evidence is not written
    /// to `archive/`: a record there is written only when a payment is moved into it, and the receipt file holds the evidence.
    pub fn ask(&self, wire: &[u8], node: &str, transport: &GrpcTransport) -> Result<Receipt, ReceiptError> {
        let (_, served) = transport.status_with_evidence(wire).map_err(|e| ReceiptError::NodeAnswered { node: node.to_string(), why: transport_text(e) })?;
        let served = served.ok_or_else(|| ReceiptError::NodeSentNoEvidence { node: node.to_string(), payment: self.sent.payment.clone() })?;
        let checked = evidence::check(&served, wire, evidence::network_byte(self.sent.network))
            .map_err(|why| ReceiptError::NodeEvidenceDoesNotHold { node: node.to_string(), why })?;
        if !checked.payment_placed {
            return Err(ReceiptError::NodeEvidenceNotInBlock { node: node.to_string() });
        }
        if served.block_hash != self.record.block_hash {
            return Err(ReceiptError::NodeEvidenceOfOtherBlock { node: node.to_string(), served: served.block_hash });
        }
        // The height, the opening and the receipt's own check.
        Receipt::assemble(&self.sent, Some(&self.record), Some(served))
    }
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], ReceiptError> {
        let end = self.at.checked_add(n).filter(|e| *e <= self.b.len()).ok_or(ReceiptError::Truncated)?;
        let s = &self.b[self.at..end];
        self.at = end;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, ReceiptError> {
        Ok(self.take(1)?[0])
    }
    fn u32(&mut self) -> Result<u32, ReceiptError> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().expect("4 bytes")))
    }
    fn u64(&mut self) -> Result<u64, ReceiptError> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().expect("8 bytes")))
    }
    fn arr32(&mut self) -> Result<[u8; 32], ReceiptError> {
        Ok(self.take(32)?.try_into().expect("32 bytes"))
    }
}

/// The evidence of block `block_hash` that an archive record of the payment `payment` holds, if one does: a claim whose evidence the wallet found consistent.
/// ⭐ Story 22.14: a record is SEALED (`seal`) and its file is named after the payment's FILE, which is a keyed hash, not the payment's id; so every `*.json` record of
/// the directory is read (through `key`; a sealed one with no key is passed over) and one is taken for this payment when its body names it (`"payment"`, the id) or,
/// for a record written before the story, when its file is named `<payment>.json` or `<payment>.N.json`. The archive never overwrites a record.
pub fn evidence_in_archive(dir: &Path, payment: &str, block_hash: &Field, key: Option<&crate::seal::LocalKey>) -> Option<Evidence> {
    let mut names: Vec<std::path::PathBuf> = std::fs::read_dir(dir).ok()?.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
    names.sort();
    for path in names {
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let bytes = if crate::seal::is_sealed(&bytes) {
            match key.and_then(|k| k.open(&bytes).ok()) {
                Some(plain) => plain,
                None => continue,
            }
        } else {
            bytes
        };
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(&bytes) else { continue };
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let named_so = stem == payment || stem.strip_prefix(payment).is_some_and(|rest| rest.starts_with('.'));
        if !(named_so || v["payment"].as_str() == Some(payment)) {
            continue;
        }
        for claim in v["claims"].as_array().into_iter().flatten() {
            if claim["evidence_state"] != "consistent" {
                continue;
            }
            if let Some(e) = evidence_from_json(&claim["evidence"]) {
                if &e.block_hash == block_hash {
                    return Some(e);
                }
            }
        }
    }
    None
}

/// The inverse of `archive::evidence_json`. `None` for anything that is not exactly its shape.
pub fn evidence_from_json(v: &serde_json::Value) -> Option<Evidence> {
    let bytes = |k: &str| v[k].as_str().and_then(unhex);
    Some(Evidence {
        block_hash: bytes("block_hash")?.try_into().ok()?,
        header: bytes("header")?,
        payment_ids: bytes("payment_ids")?,
        two_input_ids: bytes("two_input_ids")?,
        coinbase: bytes("coinbase")?,
        list_roots: bytes("list_roots")?,
        position: u32::try_from(v["position"].as_u64()?).ok()?,
        listed: match v["listed"].as_str()? {
            "one_input" => Listed::OneInput,
            "two_input" => Listed::TwoInput,
            "not_in_block" => Listed::NotInBlock,
            _ => return None,
        },
    })
}

/// A node of the checker's choosing: its name as the words use it, and the transport to it.
pub struct Asked<'a> {
    pub name: &'a str,
    pub transport: &'a GrpcTransport,
}

/// What a check established: the node(s) whose word the block stands on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    pub height: u64,
    pub block_hash: Field,
    /// The tree index of the leaf that holds the commitment.
    pub leaf_index: u64,
    /// The names of the nodes that served the block and the leaf (one, or two).
    pub nodes: Vec<String>,
}

/// **`check-receipt`: the receipt against the nodes the checker chose.** First what needs no node ([`Receipt::check_local`]). Then, on each node, the
/// CHEAPEST route that proves the leaf: `GetAgcEncryptedOutputs` for the one block (its hash and where its leaves start; no other block is read), then
/// `GetAgcCiphertexts` for the two positions of the payment's adjacent output pair (its commitments), never the whole block. The block's hash must be the
/// receipt's and the commitment must be at one of the two positions. Every node asked must say the same; the result names them.
pub fn check(receipt: &Receipt, nodes: &[Asked<'_>]) -> Result<Checked, ReceiptError> {
    if nodes.is_empty() {
        return Err(ReceiptError::NoNodeAsked);
    }
    receipt.check_local()?;
    let end_height = receipt.height.checked_add(1).ok_or(ReceiptError::LengthOutOfBounds("a block height"))?;
    let mut agreed: Option<(String, u64)> = None;
    for n in nodes {
        let fail = |why: String| ReceiptError::NodeAnswered { node: n.name.to_string(), why };
        let page = n.transport.encrypted_outputs(receipt.height, end_height, None).map_err(|e| fail(transport_text(e)))?;
        let block = page.blocks.first().filter(|b| b.height == receipt.height).ok_or_else(|| fail(format!("it has no block {}", receipt.height)))?;
        if block.hash != receipt.block_hash {
            return Err(ReceiptError::BlockDiffers { node: n.name.to_string(), served: block.hash });
        }
        let off = receipt.first_leaf.checked_sub(block.first_index).ok_or_else(|| ReceiptError::LeafOutsideBlock { node: n.name.to_string() })?;
        if off.checked_add(2).map_or(true, |end| end > u64::from(block.output_count)) {
            return Err(ReceiptError::LeafOutsideBlock { node: n.name.to_string() });
        }
        let off = off as u32;
        let cts = n.transport.ciphertexts(receipt.height, &[off, off + 1]).map_err(|e| fail(transport_text(e)))?;
        if cts.hash != receipt.block_hash {
            return Err(ReceiptError::BlockDiffers { node: n.name.to_string(), served: cts.hash });
        }
        let leaf = match cts.outputs.iter().position(|o| o.commitment == receipt.commitment) {
            Some(i) => receipt.first_leaf + i as u64,
            None => return Err(ReceiptError::LeafMissing { node: n.name.to_string() }),
        };
        match &agreed {
            Some((first, first_leaf)) if *first_leaf != leaf => {
                return Err(ReceiptError::NodesDisagree { first: first.clone(), first_leaf: *first_leaf, other: n.name.to_string(), other_leaf: leaf })
            },
            Some(_) => {},
            None => agreed = Some((n.name.to_string(), leaf)),
        }
    }
    let leaf_index = agreed.map(|a| a.1).unwrap_or(receipt.first_leaf);
    Ok(Checked { height: receipt.height, block_hash: receipt.block_hash, leaf_index, nodes: nodes.iter().map(|n| n.name.to_string()).collect() })
}

fn transport_text(e: crate::submit::TransportError) -> String {
    use crate::submit::TransportError as T;
    match e {
        T::Rejected(s) | T::Unreachable(s) | T::Malformed(s) | T::Protocol(s) => s,
    }
}

fn already_there(path: &Path) -> ReceiptError {
    ReceiptError::Io(format!("{} already exists: a receipt is never written over a file; move it or remove it by hand, then ask again", path.display()))
}

/// The refusal [`write`] would give, asked BEFORE a node is told of a payment whose receipt could not be written.
pub fn refuse_existing(path: &Path) -> Result<(), ReceiptError> {
    match path.symlink_metadata() {
        Ok(_) => Err(already_there(path)),
        Err(_) => Ok(()),
    }
}

/// Writes `receipt` to `path`, never over a file that is there. The file is private to its owner until the owner chooses to hand it over. A write that fails
/// part-way leaves no partial file.
pub fn write(path: &Path, receipt: &Receipt) -> Result<(), ReceiptError> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let io = |e: std::io::Error| ReceiptError::Io(format!("{}: {e}", path.display()));
    let mut f = match std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Err(already_there(path)),
        Err(e) => return Err(io(e)),
    };
    let done = f.write_all(&receipt.encode()).and_then(|()| f.sync_all());
    if let Err(e) = done {
        drop(f);
        let _ = std::fs::remove_file(path);
        return Err(io(e));
    }
    Ok(())
}
