//! `check-blocks`: the check for a payment a node kept `scan` from finding.
//!
//! A header's `note_root` covers the commitments of a block's outputs, not the view tag, the ephemeral key or the ciphertext the wallet finds its payment with. A node
//! can serve one bent byte under the true root, and the scan misses the payment in silence. The header's `body_root` does cover every byte of every payment (through
//! its transaction id), and a node already serves whole blocks (`GetAgcBlockRange`). So, for a range of heights, this reads the whole blocks, holds every byte to the
//! block hash the wallet stored when it scanned, and tries each payment with the wallet's keys as the scan does. It changes nothing in the store.
//!
//! ⚠️ **What it does not show.** No proof of work is checked: a chain a node invented, consistent with itself, passes. Spent coins are not checked. The public notes
//! (coinbase, Foundation, release) are left to `scan`, which holds each one to its leaf. A pruning node cannot serve old blocks. `[CANDIDATE]`.
//!
//! The store keeps the hashes of its last [`crate::store::REORG_WINDOW`] blocks only. An older block is held to them through the chain of parents: the read goes on
//! up to the first block whose hash the store has, and nothing is said until it is reached.
use crate::enc::ScanKey;
use crate::evidence::{self, ChainHeader, Evidence, Listed};
use crate::grpc::{window_start, GrpcTransport, HeaderRefusal};
use crate::hash::{Field, Hasher};
use crate::pair::{PairOutput, CT_LEN, RECIPIENT_TAG_LEN, TRAILER_LEN};
use crate::pair_pay as pay;
use crate::pair_state::{History, PairTx, MAX_IDLE_PAIRS_LIMIT};
use crate::store::{Store, StoreError};
use crate::submit::TransportError;
use crate::view::epoch_of_height;
use agc_constants::Network;
use phase1_math::{HYBRID_ED25519_KEY_BYTES, HYBRID_ED25519_SIGNATURE_BYTES, HYBRID_KEY_BYTES, HYBRID_SIGNATURE_BYTES};

/// The blocks one request names: the node's own cap. Every request ends at the end of an aligned window, so the requests are a function of the range and of the node's
/// page size, never of which payments are this wallet's.
pub const BLOCK_WINDOW: u64 = 64;

const TOO_LARGE: &str = "the block is over the size a node serves this way, so it cannot be checked";

/// A whole block, as far as this check reads it. Nothing in it is believed before its header's hash is held to the chain.
struct Block {
    header: ChainHeader,
    /// The one-input payments, then the two-input ones: the order of their outputs in the note tree.
    payments: Vec<PairTx>,
}

fn take<'a>(input: &mut &'a [u8], n: usize) -> Result<&'a [u8], String> {
    if input.len() < n {
        return Err("the block ends inside a field".into());
    }
    let (head, tail) = input.split_at(n);
    *input = tail;
    Ok(head)
}

fn take_u8(input: &mut &[u8]) -> Result<usize, String> {
    Ok(usize::from(take(input, 1)?[0]))
}

fn take_u16(input: &mut &[u8]) -> Result<usize, String> {
    Ok(usize::from(u16::from_le_bytes(take(input, 2)?.try_into().expect("2 bytes"))))
}

fn take_u32(input: &mut &[u8]) -> Result<u32, String> {
    Ok(u32::from_le_bytes(take(input, 4)?.try_into().expect("4 bytes")))
}

/// `n` signatures, each behind its signer's `u32` index.
fn skip_signatures(input: &mut &[u8], n: usize) -> Result<(), String> {
    for _ in 0..n {
        take(input, 4 + HYBRID_SIGNATURE_BYTES)?;
    }
    Ok(())
}

// The five item lists. The wallet needs only where each ends: its root is a hash of its bytes, so a length read wrong gives a `body_root` that is not the header's.
// The layouts are the node's (`blocks/agc_block/items.rs`, `chain_storage/foundation`).

fn skip_award(input: &mut &[u8]) -> Result<(), String> {
    take(input, 32 + 4 + 16 + 4 + 32)?;
    let stages = take_u8(input)?;
    take(input, 2 * stages + HYBRID_SIGNATURE_BYTES).map(|_| ())
}

fn skip_stage_action(input: &mut &[u8]) -> Result<(), String> {
    match take_u8(input)? {
        0 => take(input, 32 + HYBRID_ED25519_KEY_BYTES + 32 + HYBRID_ED25519_SIGNATURE_BYTES).map(|_| ()),
        1 => take(input, 32 + 32 + 2).map(|_| ()),
        _ => Err("an unknown kind of stage action".into()),
    }
}

fn skip_cancel(input: &mut &[u8]) -> Result<(), String> {
    take(input, 32 + 4 + 32 + HYBRID_SIGNATURE_BYTES).map(|_| ())
}

fn skip_foundation(input: &mut &[u8]) -> Result<(), String> {
    take(input, 8 + 8 + 32 + 32)?;
    let purpose = take_u16(input)?;
    take(input, purpose + 8 + 8)?;
    let signatures = take_u16(input)?;
    skip_signatures(input, signatures)
}

fn skip_term(input: &mut &[u8]) -> Result<(), String> {
    match take_u8(input)? {
        // A seal: its removals, then its signatures.
        0 => {
            take(input, 4 + 4 + 4 + 32 + 8)?;
            for _ in 0..take_u16(input)? {
                take(input, 4 + 2)?;
                let reason = take_u16(input)?;
                take(input, reason)?;
            }
            let signatures = take_u16(input)?;
            skip_signatures(input, signatures)
        },
        // A chunk: its entries, then its Merkle path.
        1 => {
            take(input, 4 + 4)?;
            for _ in 0..take_u16(input)? {
                match take_u8(input)? {
                    0 => take(input, 4 + 8)?,
                    1 => take(input, 4 + 1 + 8 + HYBRID_KEY_BYTES)?,
                    _ => return Err("an unknown kind of term entry".into()),
                };
            }
            let path = take_u8(input)?;
            take(input, 32 * path).map(|_| ())
        },
        // A city re-key: its reason, its cities, then the Foundation's and the founder's signatures.
        2 => {
            take(input, 4 + 2)?;
            let reason = take_u16(input)?;
            take(input, reason)?;
            for _ in 0..take_u16(input)? {
                take(input, 4 + HYBRID_KEY_BYTES + 4)?;
            }
            let foundation = take_u8(input)?;
            skip_signatures(input, foundation)?;
            let founder = take_u8(input)?;
            skip_signatures(input, founder)
        },
        _ => Err("an unknown kind of term item".into()),
    }
}

/// Where a shape's fields stand in its wire bytes.
struct Offsets {
    flag: usize,
    out: [usize; 2],
    ct: [usize; 2],
    tag: [usize; 2],
    trailer: usize,
    /// The length with no trailer.
    len: usize,
}

const ONE_INPUT: Offsets = Offsets {
    flag: pay::OFF_FLAG,
    out: [pay::OFF_OUT0, pay::OFF_OUT1],
    ct: [pay::OFF_CT0, pay::OFF_CT1],
    tag: [pay::OFF_TAG0, pay::OFF_TAG1],
    trailer: pay::OFF_TRAILER,
    len: pay::WIRE_LEN,
};

const TWO_INPUT: Offsets = Offsets {
    flag: pay::OFF2_FLAG,
    out: [pay::OFF2_OUT0, pay::OFF2_OUT1],
    ct: [pay::OFF2_CT0, pay::OFF2_CT1],
    tag: [pay::OFF2_TAG0, pay::OFF2_TAG1],
    trailer: pay::OFF2_TRAILER,
    len: pay::WIRE_LEN_TWO,
};

/// One list of payments: its count, then each payment, as long as its own flag says.
fn take_payments<'a>(input: &mut &'a [u8], at: &Offsets) -> Result<Vec<&'a [u8]>, String> {
    let mut out = Vec::new();
    // Each turn takes bytes or fails, so a count that lies costs no more than the block's length.
    for _ in 0..take_u32(input)? {
        let len = match input.get(at.flag) {
            Some(0) => at.len,
            Some(1) => at.len + TRAILER_LEN,
            _ => return Err("a payment has no flag where one belongs".into()),
        };
        out.push(take(input, len)?);
    }
    Ok(out)
}

fn pair_tx(wire: &[u8], at: &Offsets, epoch: u32) -> PairTx {
    let field = |from: usize| -> Field { wire[from..from + 32].try_into().expect("32 bytes") };
    let output = |i: usize| PairOutput {
        commitment: field(at.out[i]),
        ciphertext: wire[at.ct[i]..at.ct[i] + CT_LEN].try_into().expect("a ciphertext"),
        tag: wire[at.tag[i]..at.tag[i] + RECIPIENT_TAG_LEN].try_into().expect("a tag"),
    };
    let trailer = (wire[at.flag] == 1).then(|| wire[at.trailer..at.trailer + TRAILER_LEN].to_vec());
    PairTx { epoch, trailer, outputs: vec![output(0), output(1)] }
}

/// Reads the canonical block at `height` (never the genesis) strictly and holds its body to its header: every transaction id, the list roots and the `body_root`
/// are recomputed from the bytes. The header's hash is returned for the caller to hold to the chain.
fn read_block(network: Network, height: u64, bytes: &[u8]) -> Result<Block, String> {
    let net = evidence::network_byte(network);
    // The header: 119 bytes up to the proof of work's data, the data, and the nonce.
    let pow_len = bytes.get(115..119).ok_or("it is too short to hold a header")?;
    let header_len = (u32::from_le_bytes(pow_len.try_into().expect("4 bytes")) as usize).saturating_add(119 + 8);
    if header_len > evidence::MAX_HEADER_BYTES {
        return Err("its header is longer than any this wallet believes".into());
    }
    let mut rest = bytes;
    let header_bytes = take(&mut rest, header_len)?;
    // Another version has other lists, which this wallet does not know.
    if header_bytes[0..2] != [0, 0] {
        return Err("its block version is not one this wallet reads".into());
    }
    let (header, _) = evidence::read_full_header(net, header_bytes)?;
    // Refused before the height is used for anything: a made-up one is too large to have an epoch.
    if header.height != height {
        return Err(format!("the block served is block {}", header.height));
    }
    let coinbase = take(&mut rest, 64)?;
    let one = take_payments(&mut rest, &ONE_INPUT)?;
    type Skip = fn(&mut &[u8]) -> Result<(), String>;
    let lists: [(&str, Skip); 5] = [
        ("agc_body.awards", skip_award),
        ("agc_body.stage_actions", skip_stage_action),
        ("agc_body.cancels", skip_cancel),
        ("agc_body.foundation", skip_foundation),
        ("agc_body.term", skip_term),
    ];
    let mut list_roots = Vec::with_capacity(5 * 32);
    for (label, skip) in lists {
        let start = rest;
        for _ in 0..take_u32(&mut rest)? {
            skip(&mut rest)?;
        }
        list_roots.extend_from_slice(&evidence::list_root(net, label, &start[..start.len() - rest.len()]));
    }
    let two = take_payments(&mut rest, &TWO_INPUT)?;
    if !rest.is_empty() {
        return Err(format!("{} bytes follow its last list", rest.len()));
    }
    let evidence = Evidence {
        block_hash: header.hash,
        header: header_bytes.to_vec(),
        payment_ids: one.iter().flat_map(|w| evidence::transaction_id(net, w)).collect(),
        two_input_ids: two.iter().flat_map(|w| evidence::two_input_transaction_id(net, w)).collect(),
        coinbase: coinbase.to_vec(),
        list_roots,
        position: 0,
        listed: Listed::NotInBlock,
    };
    if evidence::check_block(&evidence, net).is_err() {
        return Err("its bytes do not hash to the body_root in its header: something in it was changed".into());
    }
    let epoch = epoch_of_height(network, height);
    let payments = one.iter().map(|w| pair_tx(w, &ONE_INPUT, epoch)).chain(two.iter().map(|w| pair_tx(w, &TWO_INPUT, epoch))).collect();
    Ok(Block { header, payments })
}

/// **For tests only (hidden from the docs): a whole block and its hash, self-consistent by construction.** It holds these payments and no award, stage action,
/// cancellation, Foundation payment or term item, and its proof of work is arbitrary bytes. It exists so a test can serve blocks, then alter them one way at a
/// time. What the reading is held to is the node's own vectors, in this module's tests.
#[doc(hidden)]
pub fn forge_for_test(net: u8, height: u64, prev_hash: Field, coinbase: &[u8; 64], payments: &[Vec<u8>]) -> (Vec<u8>, Field) {
    let mut e = Evidence {
        block_hash: [0; 32],
        header: Vec::new(),
        payment_ids: payments.iter().flat_map(|w| evidence::transaction_id(net, w)).collect(),
        two_input_ids: vec![],
        coinbase: coinbase.to_vec(),
        list_roots: ["awards", "stage_actions", "cancels", "foundation", "term"].iter().flat_map(|l| evidence::list_root(net, &format!("agc_body.{l}"), &[0; 4])).collect(),
        position: 0,
        listed: Listed::NotInBlock,
    };
    let mut block = [&0u16.to_le_bytes()[..], &height.to_le_bytes(), &prev_hash, &height.to_le_bytes(), &[3; 32], &evidence::body_root_of(net, &e)].concat();
    block.extend_from_slice(&[0, 3, 0, 0, 0, 7, 8, 9]);
    block.extend_from_slice(&height.to_le_bytes());
    e.block_hash = evidence::read_full_header(net, &block).expect("a header").0.hash;
    block.extend_from_slice(coinbase);
    block.extend_from_slice(&(payments.len() as u32).to_le_bytes());
    for w in payments {
        block.extend_from_slice(w);
    }
    // The five empty lists, and no two-input payment.
    block.extend_from_slice(&[0; 24]);
    (block, e.block_hash)
}

/// A payment that is in a block and that the wallet does not hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Missing {
    pub height: u64,
    pub amount: u64,
}

/// What a completed check found. An incomplete one is a [`CheckError`], never a report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub from: u64,
    pub to: u64,
    /// The block whose stored hash the range was held to (at or above `to`).
    pub held_to: u64,
    /// How many payments the range holds, whoever they pay.
    pub payments: u64,
    pub missing: Vec<Missing>,
}

#[derive(Debug, thiserror::Error)]
pub enum CheckError {
    #[error("{}", crate::words::CHECK_BLOCKS_NOTHING_SCANNED)]
    NothingScanned,
    #[error("{}", crate::words::check_blocks_bad_range(*.from, *.to, *.scanned))]
    BadRange { from: u64, to: u64, scanned: u64 },
    #[error("{}", crate::words::check_blocks_no_hash(*.0))]
    NoHash(u64),
    #[error("{}", crate::words::check_blocks_not_served(.node, *.height))]
    NotServed { node: String, height: u64 },
    #[error("{}", crate::words::check_blocks_pruned(.node, *.height, *.floor))]
    Pruned { node: String, height: u64, floor: u64 },
    #[error("{}", crate::words::check_blocks_stopped(*.height, .why))]
    Block { height: u64, why: String },
    #[error("{0}")]
    Store(#[from] StoreError),
    #[error("{0}")]
    Hash(#[from] crate::pair_state::SyncError),
}

/// Checks the blocks `from` (default 1) to `to` (default the scanned tip). Reads the store and never writes it.
pub fn check(store: &Store, key: &ScanKey, node: &GrpcTransport, network: Network, from: Option<u64>, to: Option<u64>, h: &mut Hasher) -> Result<Report, CheckError> {
    let scanned = store.last_scanned_height();
    if scanned == 0 {
        return Err(CheckError::NothingScanned);
    }
    // The genesis holds no payment and no node serves it.
    let (from, to) = (from.unwrap_or(1).max(1), to.unwrap_or(scanned));
    if from > to || to > scanned {
        return Err(CheckError::BadRange { from, to, scanned });
    }
    // The first block at or above `to` whose hash the wallet stored.
    let held_to = store.scanned_heights_desc().into_iter().filter(|at| *at >= to).min().ok_or(CheckError::NoHash(to))?;
    // The same payee a scan starts with. No idle pair is dropped on the way: one dropped would be a payment passed over and reported as fine.
    let mut payee = crate::scan::payee_of(store, key)?.with_max_idle(MAX_IDLE_PAIRS_LIMIT);
    let mut history = History::new();
    let mut report = Report { from, to, held_to, payments: 0, missing: Vec::new() };
    let genesis = crate::chain::genesis_id(network);
    let mut parent: Option<Field> = if from == 1 { Some(genesis) } else { store.block_hash(from - 1) };
    // The next height to check, and where the next request starts.
    let mut need = from;
    let mut start = window_start(from, BLOCK_WINDOW);
    while need <= held_to {
        let stop = |why: String| CheckError::Block { height: need, why };
        let end = window_start(start, BLOCK_WINDOW).saturating_add(BLOCK_WINDOW);
        let page = match node.block_range(start, end) {
            Ok(page) => page,
            Err(HeaderRefusal::NotOffered) => return Err(CheckError::NotServed { node: node.node_name(), height: need }),
            // The aligned start is below a pruning node's floor and the block wanted is not: ask from the floor.
            Err(HeaderRefusal::Pruned(floor)) if floor > start && floor <= need => {
                start = floor;
                continue;
            },
            Err(HeaderRefusal::Pruned(floor)) => return Err(CheckError::Pruned { node: node.node_name(), height: need, floor }),
            Err(HeaderRefusal::Failed(
                TransportError::Rejected(why) | TransportError::Unreachable(why) | TransportError::Malformed(why) | TransportError::Protocol(why),
            )) => return Err(stop(why)),
        };
        if page.blocks.len() as u64 > BLOCK_WINDOW {
            return Err(stop("the node served more blocks than one request names".into()));
        }
        for served in &page.blocks {
            let height = served.height;
            if height < need {
                continue;
            }
            if need > held_to {
                break;
            }
            let bad = |why: String| CheckError::Block { height: need, why };
            if height != need {
                return Err(bad(if page.too_large.contains(&need) { TOO_LARGE.into() } else { format!("the node served block {height} where this one belongs") }));
            }
            let block = read_block(network, height, &served.block).map_err(bad)?;
            if parent.is_some_and(|p| p != block.header.prev_hash) {
                return Err(bad("its parent is not the block before it".into()));
            }
            if store.block_hash(height).is_some_and(|stored| stored != block.header.hash) {
                return Err(bad("it is not the block this wallet scanned at this height (another hash). If the chain was reorganised, run `scan` and check again".into()));
            }
            parent = Some(block.header.hash);
            if height <= to {
                report.payments += block.payments.len() as u64;
                for found in payee.process_block_looking_back(h, &block.payments, height, &history)? {
                    if !store.holds_note(&found.note.commitment) {
                        report.missing.push(Missing { height: found.height, amount: found.note.amount });
                    }
                }
                history.push(height, block.payments);
            }
            need += 1;
        }
        if need > held_to {
            break;
        }
        let stop = |why: String| CheckError::Block { height: need, why };
        if page.too_large.contains(&need) {
            return Err(stop(TOO_LARGE.into()));
        }
        // Every page must move on, and may not move past a block it did not serve.
        if page.next_height <= start || page.next_height > need {
            return Err(stop(format!("the node did not serve it (its tip is block {})", page.tip_height)));
        }
        start = page.next_height;
    }
    report.missing.sort_by_key(|m| m.height);
    Ok(report)
}

#[cfg(test)]
#[path = "blocks/tests.rs"]
mod tests;
