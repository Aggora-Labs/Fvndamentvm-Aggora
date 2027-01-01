//! Story 21.16 (D-835, package T-5): **the wallet's payment state machine under random node answers.**
//!
//! A byte string is a script of steps over ONE real wallet (its encrypted store, its outbox and its archive in a temporary directory) and a scripted node.
//! The node holds a small chain it can grow, reorganise and lie about; the steps run the wallet's own `scan::sync` and `route::release_due`, `route::offer`
//! and `route::settle_marker`, and `status::check_outbox_seeded` (the draw of the one payment asked is seeded from the step's bytes, so a crash input replays; `submit::decide_from_scan`/`settle_one`, `words::settled`, `words::paid`; Story 22.11: a second node is asked nothing about a payment). After EVERY step the four
//! invariants of the story are asserted ([`paid_is_attributed`], [`no_note_free_and_spent`], [`included_has_record`], [`store_is_bounded`]).
//!
//! **No export of the wallet was needed:** everything here is its public library (`GrpcTransport::scripted` and `GrpcChainSource::from_transport` exist since
//! Story 16.9), so no feature of the wallet changes. This file is ALSO compiled into `wallet/tests/story_21_16.rs` (by path), which shows each invariant
//! failing on a hand-made bad state; it may therefore name only `wallet`, `prost` and the standard library.
//!
//! ⚠️ Two things the script does itself because the wallet's own function is private and reached only through `send`, which needs a socket and the prover:
//! it writes the unanswered marker beside each outbox file at the start, and its "refused" step moves a file to `outbox/refused/`. Payments are synthetic
//! wire bytes (status and the scan read only the nullifiers and the two output commitments). `[CANDIDATE]`; nothing clears I-9.
use prost::Message;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use wallet::enc::ScanKey;
use wallet::grpc::{GrpcChainSource, GrpcTransport};
use wallet::hash::{from_u64, Field, Hasher};
use wallet::inclusion::{Fact, PaymentKey, PaymentRecord};
use wallet::keys::{network_of_version, Address, Keys};
use wallet::note::Note;
use wallet::route::{self, Offered};
use wallet::scan::{self, ChainSource};
use wallet::send::Paid;
use wallet::store::{Kdf, SentRecord, Store, PATHED_NOTE_MAX_BYTES, SENT_RECORD_MAX_BYTES};
use wallet::submit::TransportError;
use wallet::tree::NoteTree;
use wallet::{pair_pay, status, words};

const COIN: u64 = 1_000_000_000;
const PASS: &str = "pw";
/// Steps of one script; more bytes are ignored.
const MAX_STEPS: usize = 24;
/// The most blocks the node's chain may reach (above the wallet's `RELEASE_WAIT` plus the template, so the release rule is reachable).
const MAX_HEIGHT: usize = route::RELEASE_WAIT as usize + 32;
/// The most coins the wallet may be paid in one script, the template's three included.
const MAX_COINS: usize = 8;
const PAYMENTS: usize = 3;

fn localnet_version() -> u8 {
    3
}

// ---- the invariants -------------------------------------------------------------------------------------------------------------------------------

/// **Invariant 1: never "Paid" without attribution.** A `Paid:` line needs the wallet's own checked record that THIS payment is included, and says whose word
/// it is; where it says a node confirmed it, that node's answer in this step attributed the spend to this payment.
pub fn paid_is_attributed(line: &str, record: Option<&PaymentRecord>, first_said_this: bool, second_said_this: bool) -> Result<(), String> {
    if !line.contains("Paid:") {
        return Ok(());
    }
    if !record.is_some_and(|r| r.checked && matches!(r.fact, Fact::Included { .. })) {
        return Err(format!("\"Paid:\" with no checked record of inclusion ({record:?}): {line}"));
    }
    if line.contains("confirmed by two nodes") {
        if !(first_said_this && second_said_this) {
            return Err(format!("\"Paid:\" confirmed by two nodes, and not both attributed the spend to this payment: {line}"));
        }
    } else if line.contains(words::ONE_NODE_ONLY) {
        if !first_said_this {
            return Err(format!("\"Paid:\" confirmed by your node, which did not attribute the spend to this payment: {line}"));
        }
    } else if !line.contains(words::SCAN_ONLY) && !line.contains(status::PAID_NO_NODE_ASKED) {
        return Err(format!("\"Paid:\" that names no source: {line}"));
    }
    Ok(())
}

/// **Invariant 1, the offer path.** An answer that settles a payment (and clears its unanswered marker) rests on the node attributing it: it took these bytes,
/// or said its pool or block holds this payment.
pub fn offer_is_attributed(offered: Offered, said_pending_this: bool, said_spent_this: bool, took_the_bytes: bool) -> Result<(), String> {
    let rests = match offered {
        Offered::Accepted => took_the_bytes,
        Offered::AlreadyPending => said_pending_this,
        Offered::AlreadyIncluded { .. } => said_spent_this,
        _ => return if offered.settles() { Err(format!("{offered:?} settles and attributes nothing")) } else { Ok(()) },
    };
    if rests {
        Ok(())
    } else {
        Err(format!("{offered:?} with no such word from the node"))
    }
}

/// **Invariant 2: never a note both free and spent.** `free` is what the wallet would build a payment from; `spent` is every nullifier something the wallet
/// holds calls spent or committed (a spend mark, a record of an included payment, a payment waiting in the outbox or `refused/`), with which.
pub fn no_note_free_and_spent(free: &[Field], spent: &[(Field, &str)]) -> Result<(), String> {
    for nf in free {
        if let Some((_, why)) = spent.iter().find(|(s, _)| s == nf) {
            return Err(format!("a coin is offered for spending and is also spent: {why} (nullifier {})", hex(&nf[..8])));
        }
    }
    Ok(())
}

/// **Invariant 3: never "included" without 21.9's record.** A line that calls a payment included, paid, superseded or confirmed needs the wallet's checked record
/// of it, of that kind; and an included record needs a block the wallet was served with the two outputs side by side.
pub fn included_has_record(line: &str, record: Option<&PaymentRecord>, scanned_adjacent: bool) -> Result<(), String> {
    let says_included = line.starts_with("Included") || line.starts_with("Paid:");
    let says_superseded = line.starts_with("Superseded");
    let says_decided = says_included || says_superseded || line.starts_with("Confirmed by two nodes") || line.contains("This wallet's own scan records that");
    if !says_decided {
        return Ok(());
    }
    let Some(record) = record.filter(|r| r.checked) else {
        return Err(format!("a decision is said with no checked record of the wallet's scan: {line}"));
    };
    let included = matches!(record.fact, Fact::Included { .. });
    if says_included && !included {
        return Err(format!("\"included\" is said over a superseded record: {line}"));
    }
    if says_superseded && included {
        return Err(format!("\"superseded\" is said over an included record: {line}"));
    }
    if included && !scanned_adjacent {
        return Err(format!("the record of block {} names no block the wallet was served with both outputs side by side", record.height));
    }
    Ok(())
}

/// What the store's size may depend on. Neither the number of answers nor the number of scans is in it.
#[derive(Clone, Copy, Debug)]
pub struct Held {
    /// The blocks the wallet holds (`last_scanned_height`).
    pub blocks: u64,
    /// The distinct coins the chain ever paid this wallet.
    pub coins: u64,
    /// The payments this wallet recorded as built.
    pub payments: u64,
}

/// The rest of the file: the seed, the keys, the frontier of the tree and its checked copy, the field names.
const FIXED_BYTES: u64 = 16 * 1024;
/// One held block: its hash (about 80 B as text) and its entry in the tree's journal (the frontier's changes and, per tracked path, what it gained).
/// Measured on the seed scripts: about 200 B a block over 200 empty blocks.
const PER_BLOCK_BYTES: u64 = 1_024;
/// One payment's records of the scan (included and superseded: height, hash, node name), both kinds.
const PER_PAYMENT_RECORD_BYTES: u64 = 1_024;

/// **The bound of invariant 4 and why:** the wallet file may grow only with what the chain it HOLDS carries (one hash and one journal entry a block), with the
/// coins it was paid (each at most `PATHED_NOTE_MAX_BYTES`, the wallet's own figure) and with the payments it built (`SENT_RECORD_MAX_BYTES` each, plus the
/// scan's two records of one). A node that answers more often, reorganises back and forth or lies must add nothing.
pub fn store_bound(held: &Held) -> u64 {
    FIXED_BYTES + held.blocks * PER_BLOCK_BYTES + held.coins * PATHED_NOTE_MAX_BYTES + held.payments * (SENT_RECORD_MAX_BYTES + PER_PAYMENT_RECORD_BYTES)
}

/// **Invariant 4: the store's size is bounded** by [`store_bound`].
pub fn store_is_bounded(len: u64, held: &Held) -> Result<(), String> {
    let bound = store_bound(held);
    if len <= bound {
        Ok(())
    } else {
        Err(format!("the wallet file is {len} B, over the {bound} B that {held:?} allow"))
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

// ---- the node's messages (field numbers from base_node.proto) -------------------------------------------------------------------------------------

#[derive(Clone, PartialEq, Message)]
struct RangeReq {
    #[prost(uint64, tag = "1")]
    start: u64,
    #[prost(uint64, tag = "2")]
    end: u64,
}
#[derive(Clone, PartialEq, Message)]
struct PubResp {
    #[prost(uint64, tag = "1")]
    tip_height: u64,
    #[prost(bytes = "vec", tag = "2")]
    tip_hash: Vec<u8>,
    #[prost(uint64, tag = "3")]
    max_range: u64,
    #[prost(message, repeated, tag = "4")]
    blocks: Vec<PubBlock>,
    #[prost(bytes = "vec", tag = "5")]
    tip_note_root: Vec<u8>,
}
#[derive(Clone, PartialEq, Message)]
struct PubBlock {
    #[prost(uint64, tag = "1")]
    height: u64,
    #[prost(bytes = "vec", tag = "2")]
    hash: Vec<u8>,
    #[prost(bytes = "vec", tag = "3")]
    prev_hash: Vec<u8>,
    #[prost(uint32, tag = "4")]
    epoch: u32,
    #[prost(uint64, tag = "5")]
    first_index: u64,
    #[prost(uint32, tag = "6")]
    output_count: u32,
    #[prost(message, repeated, tag = "7")]
    notes: Vec<PubNote>,
}
#[derive(Clone, PartialEq, Message)]
struct PubNote {
    #[prost(uint64, tag = "1")]
    leaf_index: u64,
    #[prost(bytes = "vec", tag = "2")]
    pk: Vec<u8>,
    #[prost(uint64, tag = "3")]
    amount: u64,
    #[prost(bytes = "vec", tag = "4")]
    r: Vec<u8>,
    #[prost(uint32, tag = "5")]
    stamp: u32,
    #[prost(bytes = "vec", tag = "6")]
    commitment: Vec<u8>,
}
#[derive(Clone, PartialEq, Message)]
struct EncResp {
    #[prost(uint64, tag = "1")]
    tip_height: u64,
    #[prost(bytes = "vec", tag = "2")]
    tip_hash: Vec<u8>,
    #[prost(uint64, tag = "3")]
    max_range: u64,
    #[prost(uint64, tag = "4")]
    max_outputs: u64,
    #[prost(message, repeated, tag = "5")]
    blocks: Vec<EncBlock>,
    #[prost(uint64, tag = "6")]
    next_height: u64,
}
#[derive(Clone, PartialEq, Message)]
struct EncBlock {
    #[prost(uint64, tag = "1")]
    height: u64,
    #[prost(bytes = "vec", tag = "2")]
    hash: Vec<u8>,
    #[prost(uint64, tag = "3")]
    first_index: u64,
    #[prost(uint32, tag = "4")]
    output_count: u32,
    #[prost(message, repeated, tag = "5")]
    outputs: Vec<EncOut>,
    #[prost(bytes = "vec", repeated, tag = "6")]
    nullifiers: Vec<Vec<u8>>,
}
#[derive(Clone, PartialEq, Message)]
struct EncOut {
    #[prost(uint32, tag = "1")]
    offset: u32,
    #[prost(bytes = "vec", tag = "2")]
    epk: Vec<u8>,
    #[prost(uint32, tag = "3")]
    tag: u32,
}
#[derive(Clone, PartialEq, Message)]
struct CtReq {
    #[prost(uint64, tag = "1")]
    height: u64,
    #[prost(uint32, repeated, tag = "2")]
    positions: Vec<u32>,
}
#[derive(Clone, PartialEq, Message)]
struct CtResp {
    #[prost(uint64, tag = "1")]
    height: u64,
    #[prost(bytes = "vec", tag = "2")]
    hash: Vec<u8>,
    #[prost(uint64, tag = "3")]
    max_positions: u64,
    #[prost(message, repeated, tag = "4")]
    outputs: Vec<CtOut>,
}
#[derive(Clone, PartialEq, Message)]
struct CtOut {
    #[prost(uint32, tag = "1")]
    offset: u32,
    #[prost(bytes = "vec", tag = "2")]
    commitment: Vec<u8>,
    #[prost(bytes = "vec", tag = "3")]
    ciphertext: Vec<u8>,
}
#[derive(Clone, PartialEq, Message)]
struct HeaderResp {
    #[prost(uint64, tag = "1")]
    tip_height: u64,
    #[prost(bytes = "vec", tag = "2")]
    tip_hash: Vec<u8>,
    #[prost(uint64, tag = "3")]
    max_range: u64,
    #[prost(bytes = "vec", repeated, tag = "4")]
    headers: Vec<Vec<u8>>,
}
#[derive(Clone, PartialEq, Message)]
struct StatusReq {
    #[prost(bytes = "vec", tag = "1")]
    nullifier: Vec<u8>,
    #[prost(bytes = "vec", tag = "2")]
    payment: Vec<u8>,
    #[prost(bool, tag = "3")]
    with_evidence: bool,
}
/// The status reply's fields 1 to 15 (16.6's evidence and 16.22's two included).
#[derive(Clone, PartialEq, Message)]
pub struct StatusResp {
    #[prost(int32, tag = "1")]
    pub state: i32,
    #[prost(uint64, tag = "2")]
    pub included_height: u64,
    #[prost(uint64, tag = "3")]
    pub tip_height: u64,
    #[prost(uint64, tag = "4")]
    pub safe_depth: u64,
    #[prost(int32, tag = "5")]
    pub spent_by: i32,
    #[prost(bytes = "vec", tag = "6")]
    pub block_hash: Vec<u8>,
    #[prost(bytes = "vec", tag = "7")]
    pub header: Vec<u8>,
    #[prost(bytes = "vec", tag = "8")]
    pub payment_ids: Vec<u8>,
    #[prost(bytes = "vec", tag = "9")]
    pub two_input_ids: Vec<u8>,
    #[prost(bytes = "vec", tag = "10")]
    pub coinbase: Vec<u8>,
    #[prost(bytes = "vec", tag = "11")]
    pub list_roots: Vec<u8>,
    #[prost(uint32, tag = "12")]
    pub position: u32,
    #[prost(uint32, tag = "13")]
    pub position_list: u32,
    #[prost(int32, tag = "14")]
    pub pending_is: i32,
    #[prost(bool, tag = "15")]
    pub conflict_seen: bool,
}

// ---- the node -------------------------------------------------------------------------------------------------------------------------------------

#[derive(Clone)]
struct Block {
    notes: Vec<Note>,
    /// The encrypted outputs' commitments, which follow the public notes' leaves.
    outputs: Vec<Field>,
    nullifiers: Vec<Field>,
    first_index: u64,
    hash: Field,
    header: Vec<u8>,
    root: Field,
    /// The evidence of the payment this block was mined for (one-input only): its lists, behind the body root in `header`.
    evidence: Option<(usize, wallet::evidence::Evidence)>,
    /// The tree after this block (it tracks no path).
    tree: NoteTree,
}

/// How the node lies to one scan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lie {
    None,
    WrongRoot,
    TipAbove(u8),
    TipBelow(u8),
    DropNullifiers,
    /// A block lists the nullifier of a coin of the wallet that nothing spent.
    InventSpend(u8),
    WrongEpoch,
    WrongHash,
    WrongOpening,
    /// The n-th call of the scan gets no answer.
    Silent(u8),
    /// One byte of the n-th call's reply is changed.
    Flip(u8, u16),
    /// The n-th call gets these bytes.
    Raw(u8),
    HeadersRefused,
}

#[derive(Clone)]
struct StatusPlan {
    reply: StatusResp,
    /// Bytes served instead of `reply` when set.
    raw: Option<Vec<u8>>,
    answers: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SubmitAnswer {
    Takes,
    Refuses,
    Silent,
    Broken,
}

struct Node {
    h: Hasher,
    seed: NoteTree,
    blocks: Vec<Block>,
    /// Every block ever mined: (height, leaves). What the node was able to serve.
    history: Vec<(u64, Vec<Field>)>,
    mined: u64,
    lie: Lie,
    raw_reply: Vec<u8>,
    calls: u32,
    /// The nullifiers of the wallet's coins, for the lies about spends.
    coins: Vec<Field>,
    status: StatusPlan,
    /// What the status calls of this step decoded to, as served.
    served: Vec<StatusResp>,
    submit: SubmitAnswer,
    took: bool,
}

impl Node {
    fn tip(&self) -> u64 {
        self.blocks.len() as u64
    }

    fn mine(&mut self, notes: Vec<Note>, outputs: Vec<Field>, nullifiers: Vec<Field>) {
        self.mine_with(notes, outputs, nullifiers, None);
    }

    /// With `paid`, the header's body root is the one that lists this payment, so that the block's evidence holds up in `evidence::check`.
    fn mine_with(&mut self, notes: Vec<Note>, outputs: Vec<Field>, nullifiers: Vec<Field>, paid: Option<(usize, &[u8])>) {
        let height = self.tip() + 1;
        let mut tree = self.blocks.last().map_or_else(|| self.seed.clone(), |b| b.tree.clone());
        let first_index = tree.leaf_count();
        let notes: Vec<Note> = notes.into_iter().enumerate().map(|(i, n)| Note { leaf_index: Some(first_index + i as u64), ..n }).collect();
        let leaves: Vec<Field> = notes.iter().map(|n| n.commitment).chain(outputs.iter().copied()).collect();
        tree.apply_block(&mut self.h, height, first_index, &leaves, &[]).expect("the node's own tree takes its block");
        let root = tree.root(&mut self.h).expect("the node's root");
        let network = network_of_version(localnet_version()).expect("LocalNet");
        let prev = self.blocks.last().map_or_else(|| wallet::chain::genesis_id(network), |b| b.hash);
        // The stripped header (Story 21.8's 155 B form); its body root is a counter, so two blocks at one height of two branches differ.
        self.mined += 1;
        let net = wallet::evidence::network_byte(network);
        let evidence = paid.map(|(p, wire)| (p, wallet::evidence::forge_for_test(net, wire, 1, 2)));
        // Bytes 82..114 of a stripped header are the body root.
        let body_root: Field = match &evidence {
            Some((_, e)) => e.header[82..114].try_into().expect("32 bytes"),
            None => from_u64(self.mined),
        };
        let mut header = Vec::with_capacity(155);
        header.extend_from_slice(&0u16.to_le_bytes());
        header.extend_from_slice(&height.to_le_bytes());
        header.extend_from_slice(&prev);
        header.extend_from_slice(&(1_000 + height).to_le_bytes());
        header.extend_from_slice(&root);
        header.extend_from_slice(&body_root);
        header.push(2);
        header.extend_from_slice(&[7; 32]);
        header.extend_from_slice(&self.mined.to_le_bytes());
        let hash = wallet::evidence::read_stripped_header(net, &header).expect("155 bytes").hash;
        self.history.push((height, leaves));
        self.blocks.push(Block { notes, outputs, nullifiers, first_index, hash, header, root, evidence, tree });
    }

    fn hash_at(&self, height: u64) -> Field {
        let network = network_of_version(localnet_version()).expect("LocalNet");
        match height.checked_sub(1).and_then(|i| self.blocks.get(i as usize)) {
            Some(b) => b.hash,
            None if height == 0 => wallet::chain::genesis_id(network),
            None => from_u64(0xDEAD_0000 + height),
        }
    }

    fn answer(&mut self, path: &str, bytes: &[u8]) -> Result<Vec<u8>, TransportError> {
        let name = path.rsplit('/').next().unwrap_or_default();
        match name {
            "GetAgcPaymentStatus" => {
                if !self.status.answers {
                    return Err(TransportError::Unreachable("no answer".into()));
                }
                let asked = StatusReq::decode(bytes).expect("the wallet's own request");
                let reply = match &self.status.raw {
                    Some(raw) => raw.clone(),
                    None => {
                        let mut r = self.status.reply.clone();
                        if !asked.with_evidence {
                            r.block_hash = Vec::new();
                            r.header = Vec::new();
                            r.payment_ids = Vec::new();
                            r.two_input_ids = Vec::new();
                            r.coinbase = Vec::new();
                            r.list_roots = Vec::new();
                            r.position = 0;
                            r.position_list = 0;
                        }
                        r.encode_to_vec()
                    },
                };
                if let Ok(seen) = StatusResp::decode(reply.as_slice()) {
                    self.served.push(seen);
                }
                Ok(reply)
            },
            "SubmitAgcPayment" => match self.submit {
                SubmitAnswer::Takes => {
                    self.took = true;
                    Ok(Vec::new())
                },
                SubmitAnswer::Refuses => Err(TransportError::Rejected("RootNotInWindow".into())),
                SubmitAnswer::Silent => Err(TransportError::Unreachable("no answer".into())),
                SubmitAnswer::Broken => Err(TransportError::Protocol("not a verdict".into())),
            },
            _ => self.chain_answer(name, bytes),
        }
    }

    fn chain_answer(&mut self, name: &str, bytes: &[u8]) -> Result<Vec<u8>, TransportError> {
        let call = self.calls;
        self.calls = self.calls.saturating_add(1);
        match self.lie {
            Lie::Silent(n) if u32::from(n) == call => return Err(TransportError::Unreachable("no answer".into())),
            Lie::Raw(n) if u32::from(n) == call => return Ok(self.raw_reply.clone()),
            Lie::HeadersRefused if name == "GetAgcHeaderRange" => return Err(TransportError::Unreachable("refused".into())),
            _ => {},
        }
        let mut out = self.honest_answer(name, bytes)?;
        if let Lie::Flip(n, at) = self.lie {
            if u32::from(n) == call && !out.is_empty() {
                let at = usize::from(at) % out.len();
                out[at] ^= 1;
            }
        }
        Ok(out)
    }

    fn honest_answer(&mut self, name: &str, bytes: &[u8]) -> Result<Vec<u8>, TransportError> {
        let real_tip = self.tip();
        let tip = match self.lie {
            Lie::TipAbove(k) => real_tip + 1 + u64::from(k % 4),
            Lie::TipBelow(k) => real_tip.saturating_sub(1 + u64::from(k % 4)),
            _ => real_tip,
        };
        let wrong = |mut f: Field| {
            f[31] ^= 1;
            f
        };
        // The one block the lies about a block's content touch: the last.
        let last = real_tip;
        let lie = self.lie;
        let network = network_of_version(localnet_version()).expect("LocalNet");
        Ok(match name {
            "GetAgcPublicNotes" => {
                let r = RangeReq::decode(bytes).expect("the wallet's own request");
                // Block 0 is the genesis, which a wallet looking back for a fork asks for with its window.
                let genesis = (r.start == 0 && r.end > 0).then(|| PubBlock {
                    height: 0,
                    hash: self.hash_at(0).to_vec(),
                    prev_hash: vec![0; 32],
                    epoch: 0,
                    first_index: 0,
                    // The network's first leaf is in no block's list (Story 16.38).
                    output_count: 0,
                    notes: Vec::new(),
                });
                let blocks = genesis
                    .into_iter()
                    .chain((r.start.max(1)..r.end.min(real_tip.min(tip) + 1)).map(|k| {
                        let b = &self.blocks[k as usize - 1];
                        PubBlock {
                            height: k,
                            hash: if lie == Lie::WrongHash && k == last { wrong(b.hash).to_vec() } else { b.hash.to_vec() },
                            prev_hash: self.hash_at(k - 1).to_vec(),
                            epoch: wallet::view::epoch_of_height(network, k) + u32::from(lie == Lie::WrongEpoch && k == last),
                            first_index: b.first_index,
                            output_count: (b.notes.len() + b.outputs.len()) as u32,
                            notes: b
                                .notes
                                .iter()
                                .map(|n| PubNote {
                                    leaf_index: n.leaf_index.unwrap_or(0),
                                    pk: n.pk.to_vec(),
                                    amount: n.amount + u64::from(lie == Lie::WrongOpening && k == last),
                                    r: n.r.to_vec(),
                                    stamp: n.stamp,
                                    commitment: n.commitment.to_vec(),
                                })
                                .collect(),
                        }
                    }))
                    .collect();
                let root = self.blocks.get((tip.min(real_tip) as usize).wrapping_sub(1)).map_or([0; 32], |b| b.root);
                let root = if lie == Lie::WrongRoot { wrong(root) } else { root };
                PubResp { tip_height: tip, tip_hash: self.hash_at(tip).to_vec(), max_range: 128, blocks, tip_note_root: root.to_vec() }.encode_to_vec()
            },
            "GetAgcEncryptedOutputs" => {
                let r = RangeReq::decode(bytes).expect("the wallet's own request");
                let blocks: Vec<EncBlock> = (r.start.max(1)..r.end.min(real_tip.min(tip) + 1))
                    .map(|k| {
                        let b = &self.blocks[k as usize - 1];
                        let mut nullifiers: Vec<Vec<u8>> = b.nullifiers.iter().map(|n| n.to_vec()).collect();
                        match lie {
                            Lie::DropNullifiers => nullifiers.clear(),
                            Lie::InventSpend(c) if k == last && !b.outputs.is_empty() && !self.coins.is_empty() => {
                                let coin = self.coins[usize::from(c) % self.coins.len()].to_vec();
                                if nullifiers.len() >= b.outputs.len() {
                                    nullifiers.pop();
                                }
                                nullifiers.push(coin);
                            },
                            _ => {},
                        }
                        EncBlock {
                            height: k,
                            hash: if lie == Lie::WrongHash && k == last { wrong(b.hash).to_vec() } else { b.hash.to_vec() },
                            first_index: b.first_index,
                            output_count: (b.notes.len() + b.outputs.len()) as u32,
                            outputs: (0..b.outputs.len()).map(|i| EncOut { offset: (b.notes.len() + i) as u32, epk: vec![0xEE; 32], tag: 0 }).collect(),
                            nullifiers,
                        }
                    })
                    .collect();
                let next_height = r.start.max(1) + blocks.len() as u64;
                EncResp { tip_height: tip, tip_hash: self.hash_at(tip).to_vec(), max_range: 32, max_outputs: 1 << 20, blocks, next_height }.encode_to_vec()
            },
            "GetAgcCiphertexts" => {
                let r = CtReq::decode(bytes).expect("the wallet's own request");
                let Some(b) = r.height.checked_sub(1).and_then(|i| self.blocks.get(i as usize)) else {
                    return Err(TransportError::Unreachable("no such block".into()));
                };
                let outputs = r
                    .positions
                    .iter()
                    .filter_map(|&p| {
                        let c = b.outputs.get((p as usize).checked_sub(b.notes.len())?)?;
                        Some(CtOut { offset: p, commitment: c.to_vec(), ciphertext: vec![0xC7; 40] })
                    })
                    .collect();
                CtResp { height: r.height, hash: b.hash.to_vec(), max_positions: 1024, outputs }.encode_to_vec()
            },
            "GetAgcHeaderRange" => {
                let r = RangeReq::decode(bytes).expect("the wallet's own request");
                let headers = (r.start.max(1)..r.end.min(real_tip + 1)).map(|k| self.blocks[k as usize - 1].header.clone()).collect();
                HeaderResp { tip_height: tip, tip_hash: self.hash_at(tip).to_vec(), max_range: 128, headers }.encode_to_vec()
            },
            other => return Err(TransportError::Unreachable(format!("{other} is not served"))),
        })
    }
}

// ---- the template: one wallet with three coins and three payments built over them ------------------------------------------------------------------

struct Payment {
    wire: Vec<u8>,
    outputs: [Field; 2],
    nullifiers: Vec<Field>,
}

struct Template {
    entropy: [u8; 32],
    wallet_bytes: Vec<u8>,
    blocks: Vec<Block>,
    history: Vec<(u64, Vec<Field>)>,
    seed: NoteTree,
    mined: u64,
    /// The coins' nullifiers, in the order of `payments`' use of them.
    coins: Vec<Field>,
    payments: Vec<Payment>,
}

static DIRS: AtomicU64 = AtomicU64::new(0);

/// A fresh directory, on a memory file system where there is one (the store syncs every save).
fn fresh_dir() -> PathBuf {
    let shm = Path::new("/dev/shm");
    let base = if shm.is_dir() { shm.to_path_buf() } else { std::env::temp_dir() };
    let dir = base.join(format!("agc-wallet-state-{}-{}", std::process::id(), DIRS.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a temporary directory");
    dir
}

fn keys_of(entropy: &[u8; 32], h: &mut Hasher) -> Keys {
    let network = network_of_version(localnet_version()).expect("LocalNet");
    Keys::from_entropy(entropy, network, h).expect("fixed keys")
}

/// A coin of `pk`: `r` names it, so each is distinct and the same in every run.
fn coin(h: &mut Hasher, pk: Field, r: u64) -> Note {
    Note::new(h, pk, 1_000 * COIN, from_u64(r), 0).expect("a note")
}

fn template() -> &'static Template {
    static TEMPLATE: OnceLock<Template> = OnceLock::new();
    TEMPLATE.get_or_init(|| {
        let network = network_of_version(localnet_version()).expect("LocalNet");
        let entropy = [0x21u8; 32];
        let mut h = Hasher::new().expect("the hasher");
        let keys = keys_of(&entropy, &mut h);
        let seed_leaf = GrpcChainSource::from_transport(GrpcTransport::scripted(Box::new(|_, _| Err(TransportError::Unreachable("none".into())))))
            .with_network(network)
            .genesis_leaf()
            .expect("the network's first leaf");
        let mut node = Node {
            seed: NoteTree::seeded(&mut h, &seed_leaf).expect("a seeded tree"),
            h: Hasher::new().expect("the hasher"),
            blocks: Vec::new(),
            history: Vec::new(),
            mined: 0,
            lie: Lie::None,
            raw_reply: Vec::new(),
            calls: 0,
            coins: Vec::new(),
            status: StatusPlan { reply: StatusResp::default(), raw: None, answers: true },
            served: Vec::new(),
            submit: SubmitAnswer::Takes,
            took: false,
        };
        let mut coins = Vec::new();
        for i in 0..3 {
            let n = coin(&mut node.h, keys.address().pk, 100 + i);
            coins.push(n.nullifier(&mut h, keys.spend_key()).expect("a nullifier"));
            node.mine(vec![n], Vec::new(), Vec::new());
        }
        let stranger = coin(&mut node.h, from_u64(5), 900);
        node.mine(vec![stranger], Vec::new(), Vec::new());

        // Two one-input payments of coin 0 (so one can supersede the other) and one two-input payment of coins 1 and 2.
        let payments: Vec<Payment> = (0..PAYMENTS)
            .map(|p| {
                let two = p == 2;
                let mut wire = vec![0u8; if two { pair_pay::WIRE_LEN_TWO } else { pair_pay::WIRE_LEN }];
                let outputs = [from_u64(7_000 + 2 * p as u64), from_u64(7_001 + 2 * p as u64)];
                let nullifiers = if two { vec![coins[1], coins[2]] } else { vec![coins[0]] };
                let mut put = |at: usize, f: &[u8]| wire[at..at + f.len()].copy_from_slice(f);
                if two {
                    put(pair_pay::OFF2_NULLIFIER_A, &nullifiers[0]);
                    put(pair_pay::OFF2_NULLIFIER_B, &nullifiers[1]);
                    put(pair_pay::OFF2_OUT0, &outputs[0]);
                    put(pair_pay::OFF2_OUT1, &outputs[1]);
                } else {
                    put(pair_pay::OFF_NULLIFIER, &nullifiers[0]);
                    put(pair_pay::OFF_OUT0, &outputs[0]);
                    put(pair_pay::OFF_OUT1, &outputs[1]);
                }
                Payment { wire, outputs, nullifiers }
            })
            .collect();

        let dir = fresh_dir();
        let file = dir.join("w.agcw");
        let mut store = Store::create(&file, PASS, Kdf::TESTING, &entropy, network, keys.address(), true).expect("a wallet");
        let node = Arc::new(Mutex::new(node));
        scan_once(&mut store, &keys, &node, &mut h).expect("the honest first scan");
        let records: Vec<SentRecord> = payments
            .iter()
            .map(|p| SentRecord {
                paid: Paid { recipient: Address { pk: from_u64(5), pk_d: [6; 32] }, amount: COIN, rseed: [8; 32], stamp: 0 },
                // A SYNTHETIC record (Story 22.3): the template's two outputs are named here, by this fixture alone, the recipient's and the change. The wallet
                // assumes no slot is either (it draws the slot at random for each payment); nothing below may read a role from a position.
                commitment: p.outputs[0],
                change_commitment: p.outputs[1],
                payment: route::payment_name(&p.wire),
                network,
                anchor_height: None,
                anchor_leaves: None,
            })
            .collect();
        store.record_sent(&records).expect("the records");
        drop(store);
        let wallet_bytes = std::fs::read(&file).expect("the wallet file");
        let _ = std::fs::remove_dir_all(&dir);
        let node = node.lock().expect("the node");
        Template {
            entropy,
            wallet_bytes,
            blocks: node.blocks.clone(),
            history: node.history.clone(),
            seed: node.seed.clone(),
            mined: node.mined,
            coins,
            payments,
        }
    })
}

fn transport(node: &Arc<Mutex<Node>>) -> GrpcTransport {
    let node = node.clone();
    let network = network_of_version(localnet_version()).expect("LocalNet");
    GrpcTransport::scripted(Box::new(move |path, bytes| node.lock().expect("the node").answer(path, bytes))).with_network(network)
}

fn scan_once(store: &mut Store, keys: &Keys, node: &Arc<Mutex<Node>>, h: &mut Hasher) -> Result<scan::ScanReport, scan::ScanFailed> {
    let key = ScanKey::from_keys(keys).expect("a scan key");
    let network = network_of_version(localnet_version()).expect("LocalNet");
    node.lock().expect("the node").calls = 0;
    let mut source = GrpcChainSource::from_transport(transport(node)).with_network(network);
    scan::sync(store, &key, &mut source, h)
}

// ---- the script ----------------------------------------------------------------------------------------------------------------------------------

struct Script<'a>(&'a [u8]);

impl<'a> Script<'a> {
    fn byte(&mut self) -> u8 {
        match self.0.split_first() {
            Some((b, rest)) => {
                self.0 = rest;
                *b
            },
            None => 0,
        }
    }

    fn take(&mut self, n: usize) -> &'a [u8] {
        let (head, rest) = self.0.split_at(n.min(self.0.len()));
        self.0 = rest;
        head
    }
}

/// What a script reached, so that a test can show the invariants were asked about real states.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reached {
    pub steps: u32,
    pub scans_ok: u32,
    pub scans_failed: u32,
    pub included_records: u32,
    pub superseded_records: u32,
    pub paid_lines: u32,
    pub archived: u32,
    pub released: u32,
    pub offers_settled: u32,
    pub offers_unsettled: u32,
    pub offers_refused: u32,
    /// The largest wallet file seen, and the bound that held for it.
    pub largest_store: u64,
    pub its_bound: u64,
}

struct World {
    dir: PathBuf,
    file: PathBuf,
    outbox: PathBuf,
    h: Hasher,
    keys: Keys,
    store: Option<Store>,
    node: Arc<Mutex<Node>>,
    second: Arc<Mutex<Node>>,
    /// One long growth a script (past the release window), no more.
    long_growth_used: bool,
    reached: Reached,
}

impl Drop for World {
    fn drop(&mut self) {
        self.store = None;
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn node_from(t: &Template) -> Node {
    Node {
        h: Hasher::new().expect("the hasher"),
        seed: t.seed.clone(),
        blocks: t.blocks.clone(),
        history: t.history.clone(),
        mined: t.mined,
        lie: Lie::None,
        raw_reply: Vec::new(),
        calls: 0,
        coins: t.coins.clone(),
        status: StatusPlan { reply: StatusResp::default(), raw: None, answers: true },
        served: Vec::new(),
        submit: SubmitAnswer::Takes,
        took: false,
    }
}

impl World {
    fn new() -> World {
        let t = template();
        let dir = fresh_dir();
        let file = dir.join("w.agcw");
        std::fs::write(&file, &t.wallet_bytes).expect("the wallet file");
        let outbox = route::outbox_dir(&file);
        std::fs::create_dir_all(&outbox).expect("the outbox");
        for p in &t.payments {
            let path = route::outbox_file(&outbox, &p.wire);
            std::fs::write(&path, &p.wire).expect("a payment file");
            std::fs::write(path.with_extension("unanswered"), b"offered, no answer\n").expect("its marker");
        }
        let mut h = Hasher::new().expect("the hasher");
        let keys = keys_of(&t.entropy, &mut h);
        let store = Store::open(&file, PASS).expect("the wallet opens");
        World {
            file,
            outbox,
            h,
            keys,
            store: Some(store),
            node: Arc::new(Mutex::new(node_from(t))),
            second: Arc::new(Mutex::new(node_from(t))),
            long_growth_used: false,
            reached: Reached::default(),
            dir,
        }
    }

    fn store(&mut self) -> &mut Store {
        self.store.as_mut().expect("the store is open")
    }

    /// Where payment `p`'s file is now, if it is in `outbox/`, `outbox/refused/` or `outbox/abandoned/`.
    fn file_of(&self, p: usize, subs: &[&str]) -> Option<PathBuf> {
        let name = format!("{}.agcpay", route::payment_name(&template().payments[p].wire));
        subs.iter().map(|s| if s.is_empty() { self.outbox.join(&name) } else { self.outbox.join(s).join(&name) }).find(|p| p.is_file())
    }

    fn record(&self, p: usize) -> Option<PaymentRecord> {
        let key = PaymentKey::of(&template().payments[p].wire).expect("a payment");
        self.store.as_ref().expect("the store is open").payment_record(&key)
    }

    // ---- steps ----

    fn mine(&mut self, kind: u8, which: u8) {
        let t = template();
        let p = usize::from(which) % PAYMENTS;
        let pay = &t.payments[p];
        let pk = self.keys.address().pk;
        let mut node = self.node.lock().expect("the node");
        if node.blocks.len() >= MAX_HEIGHT {
            return;
        }
        let height = node.mined;
        let filler = [from_u64(80_000 + 2 * height), from_u64(80_001 + 2 * height)];
        let [a, b] = pay.outputs;
        let nfs = pay.nullifiers.clone();
        // A payment lists as many nullifiers as it spends; the filler payment lists one of its own.
        let other = vec![from_u64(90_000 + height)];
        // A payment's proof opens its coins in the note tree, so no node takes a block that spends a coin its chain does not hold (a reorg may have
        // dropped it). Without this rule the script could mine the payment first and its coin after it, and call the wallet wrong for offering the coin.
        let held = nfs.iter().all(|nf| {
            let i = t.coins.iter().position(|c| c == nf).expect("a payment of the template's coins");
            let paid = coin(&mut node.h, pk, 100 + i as u64).commitment;
            node.blocks.iter().any(|b| b.notes.iter().any(|n| n.commitment == paid))
        });
        let kind = if (1..=6).contains(&(kind % 10)) && !held { 0 } else { kind };
        match kind % 10 {
            0 => {
                let n = coin(&mut node.h, from_u64(5), 10_000 + height);
                node.mine(vec![n], Vec::new(), Vec::new());
            },
            1 | 2 => {
                let outputs = if kind % 10 == 1 { vec![a, b] } else { vec![b, a] };
                let paid = (pay.wire.len() == pair_pay::WIRE_LEN).then_some((p, pay.wire.as_slice()));
                node.mine_with(Vec::new(), outputs, nfs, paid);
            },
            3 => node.mine(Vec::new(), vec![a, filler[0]], nfs[..1].to_vec()),
            // Four outputs are two payments at least, so two nullifiers.
            4 => {
                let both = nfs.iter().chain(&other).copied().take(2).collect();
                node.mine(Vec::new(), vec![a, filler[0], b, filler[1]], both);
            },
            5 => node.mine(Vec::new(), filler.to_vec(), nfs),
            // The outputs without the payment's nullifiers: a list the note root does not bind.
            6 => node.mine(Vec::new(), vec![a, b], other),
            7 => node.mine(Vec::new(), Vec::new(), Vec::new()),
            8 => {
                // A coin the chain already paid, served again (U-1: one note).
                let n = coin(&mut node.h, pk, 100 + u64::from(which % 3));
                node.mine(vec![n], filler.to_vec(), other);
            },
            _ => {
                let paid: BTreeSet<Field> = node.history.iter().flat_map(|(_, l)| l.iter().copied()).collect();
                // A new coin of the wallet, while fewer than `MAX_COINS` were ever paid.
                let new = (0..(MAX_COINS - 3) as u64).map(|i| coin(&mut node.h, pk, 200 + i)).find(|n| !paid.contains(&n.commitment));
                node.mine(new.into_iter().collect(), Vec::new(), Vec::new());
            },
        }
    }

    fn reorg(&mut self, depth: u8) {
        let mut node = self.node.lock().expect("the node");
        let keep = node.blocks.len().saturating_sub(1 + usize::from(depth % 8));
        node.blocks.truncate(keep);
    }

    fn grow(&mut self, n: u8) {
        let count = if self.long_growth_used || n < 128 { 1 + usize::from(n % 4) } else { route::RELEASE_WAIT as usize - 5 + usize::from(n % 12) };
        self.long_growth_used |= count > 4;
        for _ in 0..count {
            self.mine(0, 0);
        }
    }

    fn scan(&mut self, lie: u8, at: u8, param: u8, raw: &[u8]) {
        {
            let mut node = self.node.lock().expect("the node");
            node.lie = match lie % 24 {
                1 => Lie::WrongRoot,
                2 => Lie::TipAbove(param),
                3 => Lie::TipBelow(param),
                4 => Lie::DropNullifiers,
                5 => Lie::InventSpend(param),
                6 => Lie::WrongEpoch,
                7 => Lie::WrongHash,
                8 => Lie::WrongOpening,
                9 => Lie::Silent(at % 12),
                10 => Lie::Flip(at % 12, u16::from_le_bytes([param, raw.first().copied().unwrap_or(0)])),
                11 => Lie::Raw(at % 12),
                12 => Lie::HeadersRefused,
                _ => Lie::None,
            };
            node.raw_reply = raw.to_vec();
        }
        let store = self.store.as_mut().expect("the store is open");
        match scan_once(store, &self.keys, &self.node, &mut self.h) {
            Ok(_) => self.reached.scans_ok += 1,
            Err(_) => self.reached.scans_failed += 1,
        }
        self.node.lock().expect("the node").lie = Lie::None;
        // As `scan` and `send` do after their own scan.
        self.release();
    }

    fn release(&mut self) {
        let store = self.store.as_ref().expect("the store is open");
        if let Ok(done) = route::release_due(store, &self.outbox) {
            self.reached.released += done.released.len() as u32;
        }
    }

    /// The status answer the next steps give, from the script.
    fn plan_status(&self, node: &Arc<Mutex<Node>>, p: usize, s: &mut Script<'_>) {
        let t = template();
        let pay = &t.payments[p];
        let (state, height_sel, spent_by, flags) = (s.byte(), s.byte(), s.byte(), s.byte());
        let mut node = node.lock().expect("the node");
        let tip = node.tip();
        let holding = node.blocks.iter().rposition(|b| b.outputs.contains(&pay.outputs[0])).map(|i| i as u64 + 1);
        let height = match height_sel % 6 {
            0 | 1 => self.record(p).map(|r| r.height).or(holding).unwrap_or(tip),
            2 => holding.unwrap_or(tip.saturating_sub(1)),
            3 => tip + u64::from(height_sel / 6),
            4 => 7,
            _ => u64::from(height_sel / 6),
        };
        let mut reply = StatusResp {
            state: [0, 1, 2, 2, 9][usize::from(state % 5)],
            included_height: height,
            tip_height: if flags & 1 == 0 { tip } else { tip.saturating_add(2_000) },
            safe_depth: if flags & 2 == 0 { 1_440 } else { 0 },
            spent_by: [1, 1, 0, 2, 3, 7][usize::from(spent_by % 6)],
            pending_is: i32::from(flags >> 2 & 3),
            conflict_seen: flags & 16 != 0,
            ..Default::default()
        };
        // The evidence: none, consistent with itself (for block 7), with one byte changed, or for another payment.
        let evidence = flags >> 5;
        if evidence % 4 != 0 && pay.wire.len() == pair_pay::WIRE_LEN {
            let network = network_of_version(localnet_version()).expect("LocalNet");
            // The block's own evidence where this payment was mined at that height; else one consistent with itself and no block of this chain (height 7).
            let mined = height.checked_sub(1).and_then(|i| node.blocks.get(i as usize)).and_then(|b| {
                let (q, e) = b.evidence.as_ref()?;
                (*q == p).then(|| wallet::evidence::Evidence { block_hash: b.hash, header: b.header.clone(), ..e.clone() })
            });
            let other = if evidence % 4 == 3 { vec![0x31; pair_pay::WIRE_LEN] } else { pay.wire.clone() };
            let mut e = match mined.filter(|_| evidence % 4 != 3) {
                Some(e) => e,
                None => wallet::evidence::forge_for_test(wallet::evidence::network_byte(network), &other, 1, 2),
            };
            if evidence % 4 == 2 {
                e.header[60] ^= 1;
            }
            reply.block_hash = e.block_hash.to_vec();
            reply.header = e.header;
            reply.payment_ids = e.payment_ids;
            reply.two_input_ids = e.two_input_ids;
            reply.coinbase = e.coinbase;
            reply.list_roots = e.list_roots;
            reply.position = e.position;
            reply.position_list = 0;
        }
        let raw = (state >= 250).then(|| s.take(usize::from(spent_by) % 48).to_vec());
        node.status = StatusPlan { reply, raw, answers: state / 5 % 11 != 10 };
        node.served.clear();
        node.took = false;
    }

    fn offer(&mut self, which: u8, submit: u8, s: &mut Script<'_>) {
        let p = usize::from(which) % PAYMENTS;
        let node = self.node.clone();
        self.plan_status(&node, p, s);
        node.lock().expect("the node").submit =
            [SubmitAnswer::Takes, SubmitAnswer::Refuses, SubmitAnswer::Silent, SubmitAnswer::Broken][usize::from(submit % 4)];
        // The CLI's `submit FILE`: any of the wallet's own payment files.
        let Some(file) = self.file_of(p, &["", "refused", "abandoned"]) else { return };
        let was_marked = route::is_unanswered(&file);
        let answer = route::offer(&template().payments[p].wire, &transport(&node));
        match answer {
            Ok(offered) => {
                {
                    let node = node.lock().expect("the node");
                    let said_pending = node.served.iter().any(|r| r.state == 1 && r.pending_is == 1);
                    let said_spent = node.served.iter().any(|r| r.state == 2 && r.spent_by == 1);
                    hold(offer_is_attributed(offered, said_pending, said_spent, node.took));
                }
                route::settle_marker(&file, offered);
                if offered.settles() {
                    self.reached.offers_settled += 1;
                } else {
                    self.reached.offers_unsettled += 1;
                }
                hold(if was_marked && !offered.settles() && !route::is_unanswered(&file) {
                    Err(format!("{offered:?} does not settle, and the unanswered marker is gone"))
                } else {
                    Ok(())
                });
            },
            Err(_) => {
                self.reached.offers_refused += 1;
                hold(if was_marked && !route::is_unanswered(&file) { Err("a failed offer cleared the unanswered marker".into()) } else { Ok(()) });
            },
        }
    }

    fn status(&mut self, which: u8, mode: u8, s: &mut Script<'_>) {
        // One answer plan for each node, aimed at one payment; every payment in the outbox gets it.
        let p = usize::from(which) % PAYMENTS;
        let (first, second) = (self.node.clone(), self.second.clone());
        self.plan_status(&first, p, s);
        let two = mode & 1 == 1;
        if two {
            // The second node is a copy of the first's chain, with its own word about the payment.
            let (blocks, mined) = {
                let n = first.lock().expect("the node");
                (n.blocks.clone(), n.mined)
            };
            {
                let mut n = second.lock().expect("the node");
                n.blocks = blocks;
                n.mined = mined;
            }
            if mode & 4 == 4 {
                let n = first.lock().expect("the node");
                let (status, took) = (n.status.clone(), n.took);
                drop(n);
                let mut m = second.lock().expect("the node");
                m.status = status;
                m.took = took;
                m.served.clear();
            } else {
                self.plan_status(&second, p, s);
            }
        }
        let (a, b) = (transport(&first), transport(&second));
        // A test depth, so that archiving is reachable in a short chain; without it the wallet's own 1,440.
        let (a, b) = if mode & 2 == 2 { (a.with_final_depth(2), b.with_final_depth(2)) } else { (a, b) };
        let archive = route::archive_dir(&self.file);
        let before: BTreeSet<PathBuf> = wallet::archive::list(&archive, None).unwrap_or_default().into_iter().map(|x| x.path).collect();
        let first_node = status::Node { name: "first", transport: &a };
        let second_node = status::Node { name: "second", transport: &b };
        let report = status::check_outbox_seeded(&self.file, self.store.as_mut().expect("the store is open"), &first_node, two.then_some(&second_node), u64::from(which) << 8 | u64::from(mode));
        let Ok(report) = report else { return };
        // Every status call of this step is about the one answer plan, so "this node attributed a spend" is asked of the node, not of one payment.
        let said_this = |node: &Arc<Mutex<Node>>| {
            node.lock().expect("the node").served.iter().any(|r| r.state == 2 && r.spent_by == 1)
        };
        for (file, lines) in &report.lines {
            let Some(p) = self.payment_of(file) else { continue };
            let record = self.record(p);
            let adjacent = record.as_ref().is_some_and(|r| self.served_adjacent(p, r.height));
            for line in lines {
                self.reached.paid_lines += u32::from(line.starts_with("Paid:"));
                hold(paid_is_attributed(line, record.as_ref(), said_this(&first), two && said_this(&second)));
                hold(included_has_record(line, record.as_ref(), adjacent));
            }
        }
        for entry in wallet::archive::list(&archive, None).unwrap_or_default() {
            if before.contains(&entry.path) {
                continue;
            }
            self.reached.archived += 1;
            let Some(p) = self.payment_of(&entry.path) else { continue };
            let record = self.record(p);
            let adjacent = record.as_ref().is_some_and(|r| self.served_adjacent(p, r.height));
            let said = match entry.outcome.as_str() {
                "included" => "Included",
                "superseded" => "Superseded",
                other => other,
            };
            hold(included_has_record(said, record.as_ref(), adjacent));
        }
    }

    fn payment_of(&self, file: &Path) -> Option<usize> {
        let name = file.file_name()?.to_string_lossy().into_owned();
        template().payments.iter().position(|p| name.starts_with(&route::payment_name(&p.wire)))
    }

    /// Whether a block the node mined at `height` (on any branch) holds the payment's two outputs side by side.
    fn served_adjacent(&self, p: usize, height: u64) -> bool {
        let [a, b] = template().payments[p].outputs;
        self.node
            .lock()
            .expect("the node")
            .history
            .iter()
            .filter(|(h, _)| *h == height)
            .any(|(_, leaves)| leaves.windows(2).any(|w| (w[0] == a && w[1] == b) || (w[0] == b && w[1] == a)))
    }

    fn set_refused(&mut self, which: u8) {
        let p = usize::from(which) % PAYMENTS;
        let Some(file) = self.file_of(p, &[""]) else { return };
        let dir = self.outbox.join("refused");
        std::fs::create_dir_all(&dir).expect("refused/");
        let _ = std::fs::rename(&file, dir.join(file.file_name().expect("a name")));
        let _ = std::fs::remove_file(file.with_extension("unanswered"));
    }

    fn abandon(&mut self, which: u8) {
        let p = usize::from(which) % PAYMENTS;
        if let Some(file) = self.file_of(p, &["", "refused"]) {
            let _ = route::abandon(&file, &self.outbox);
        }
    }

    fn reopen(&mut self) {
        self.store = None;
        self.store = Some(Store::open(&self.file, PASS).expect("a wallet this run wrote opens again"));
    }

    fn rescan(&mut self, from: u8) {
        let last = self.store().last_scanned_height();
        let _ = self.store().rescan(1 + u64::from(from) % last.max(1));
    }

    // ---- the invariants that hold between steps ----

    fn check(&mut self) {
        let t = template();
        let records: Vec<Option<PaymentRecord>> = (0..PAYMENTS).map(|p| self.record(p)).collect();
        self.reached.included_records += records.iter().flatten().filter(|r| matches!(r.fact, Fact::Included { .. })).count() as u32;
        self.reached.superseded_records += records.iter().flatten().filter(|r| r.fact == Fact::Superseded).count() as u32;

        let store = self.store.as_ref().expect("the store is open");
        let view = route::spendable(store, &mut self.h, &self.keys, &self.outbox).expect("the wallet's own files are readable");
        let free: Vec<Field> = view.notes.iter().map(|n| n.nullifier(&mut self.h, self.keys.spend_key()).expect("a nullifier")).collect();
        let mut spent: Vec<(Field, &str)> = Vec::new();
        for nf in &free {
            if store.spend_mark(nf).is_some() {
                spent.push((*nf, "the store marks it spent"));
            }
        }
        for (p, record) in records.iter().enumerate() {
            if record.as_ref().is_some_and(|r| matches!(r.fact, Fact::Included { .. })) {
                spent.extend(t.payments[p].nullifiers.iter().map(|nf| (*nf, "the scan records a payment of it as included")));
            }
            if self.file_of(p, &["", "refused"]).is_some() {
                spent.extend(t.payments[p].nullifiers.iter().map(|nf| (*nf, "a payment of it waits in the outbox")));
            }
        }
        hold(no_note_free_and_spent(&free, &spent));
        // The same coin once.
        let distinct: BTreeSet<&Field> = free.iter().collect();
        hold(if distinct.len() == free.len() { Ok(()) } else { Err("a coin is offered twice".into()) });

        // `MAX_COINS`: the script never pays the wallet more.
        let held = Held { blocks: store.last_scanned_height(), coins: MAX_COINS as u64, payments: PAYMENTS as u64 };
        let len = std::fs::metadata(&self.file).expect("the wallet file").len();
        hold(store_is_bounded(len, &held));
        if len > self.reached.largest_store {
            (self.reached.largest_store, self.reached.its_bound) = (len, store_bound(&held));
        }
    }
}

/// A broken invariant is the fuzzer's crash.
fn hold(r: Result<(), String>) {
    if let Err(why) = r {
        panic!("wallet state invariant broken: {why}");
    }
}

/// Runs the script `data` against a fresh copy of the template wallet, asserting the invariants after every step.
pub fn run_script(data: &[u8]) -> Reached {
    let mut w = World::new();
    let mut s = Script(data);
    w.check();
    for _ in 0..MAX_STEPS {
        if s.0.is_empty() {
            break;
        }
        match s.byte() % 11 {
            0 => {
                let (kind, which) = (s.byte(), s.byte());
                w.mine(kind, which);
            },
            1 => {
                let depth = s.byte();
                w.reorg(depth);
            },
            2 => {
                let n = s.byte();
                w.grow(n);
            },
            3 => {
                let (lie, at, param) = (s.byte(), s.byte(), s.byte());
                let raw = if matches!(lie % 24, 10 | 11) {
                    let n = usize::from(s.byte() % 64);
                    s.take(n)
                } else {
                    &[]
                };
                w.scan(lie, at, param, raw);
            },
            4 => {
                let (which, submit) = (s.byte(), s.byte());
                w.offer(which, submit, &mut s);
            },
            5 => {
                let (which, mode) = (s.byte(), s.byte());
                w.status(which, mode, &mut s);
            },
            6 => {
                let which = s.byte();
                w.set_refused(which);
            },
            7 => {
                let which = s.byte();
                w.abandon(which);
            },
            8 => w.reopen(),
            9 => {
                let from = s.byte();
                w.rescan(from);
            },
            _ => w.release(),
        }
        w.reached.steps += 1;
        w.check();
    }
    w.reached
}
