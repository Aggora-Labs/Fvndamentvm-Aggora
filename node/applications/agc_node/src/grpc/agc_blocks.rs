// Copyright 2026. The AggoraCoin Project
//
// Story 2.6g (D-103): **the two AGC block RPCs**, kept out of the server's trait impl so they can be tested without building a
// node (as `view_tags` is). ADDITIVE: `GetAgcBlockTemplate` and `SubmitAgcBlock` sit beside the Tari block methods, which are not
// touched, and are served only through the driver in the `ChainModelHandle`, which start-up fills on every node (Story 2.6u
// removed the `agc_note_model` flag). With the slot empty both answer `Unimplemented`.
//
// This is the node-to-miner API on localhost: it is not consensus and not peer wire (Story 2.6j), and it freezes nothing. The
// driver trait names no AGC type (bytes in, bytes out); the AGC types appear only here, at the proto boundary, through the
// conversions Story 2.6a wrote (`conversions/agc_block.rs`), which refuse by name what the binary decoder refuses.
//
// ⛔ The driver BLOCKS until the model's thread answers (an apply can take as long as a proof verification), so both calls run on
// `spawn_blocking`. ⛔ A block the node refuses comes back as `invalid_argument` carrying the engine's own reason, whole.
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, LazyLock, Mutex},
};

use minotari_app_grpc::tari_rpc;
use sha2::{Digest, Sha256};
use tari_common::configuration::Network;
use tari_core::{
    blocks::agc_block::{
        body_root_from_ids,
        list_root,
        pruned::{PrunedBlock, PrunedHeader},
        AgcBlock,
        CoinbaseOutput,
        LABEL_AWARDS,
        LABEL_CANCELS,
        LABEL_FOUNDATION,
        LABEL_STAGE_ACTIONS,
        LABEL_TERM,
    },
    chain_storage::chain_model_driver::{ChainModelDriver, DriverError},
    validation::payment::{proof_digest, PAIR_FIRST_WIRE_LEN, PAIR_TWO_INPUT_FIRST_WIRE_LEN, PAIR_TWO_INPUT_WIRE_LEN, PAIR_WIRE_LEN, PROOF_LEN},
};
use tonic::Status;

/// The serialized length of a merge-mined AGC header the template is built for (`build_template`'s `header_bytes`): the node cannot
/// know it before the proof of work exists. The fixed fields are 114 B; a merge-mined proof of work carries a Monero header, a
/// coinbase prefix and two Merkle proofs. Since Story 17.18 the header is outside the fee weight, so this figure moves neither the
/// selection's penalty nor the coinbase: it counts only against the absolute ceiling, and as what a real header is compared with.
pub const TEMPLATE_HEADER_BYTES: usize = 1_024;

/// The proto messages the two RPCs carry, aliased HERE so the server files that implement the trait name no AGC block type
/// (`agc_block_types_are_reachable_from_no_live_path` scans them); this file is the one named exception.
pub type ProtoCoinbase = tari_rpc::AgcCoinbaseOutput;
pub type ProtoBlock = tari_rpc::AgcBlock;
pub type ProtoTemplate = tari_rpc::AgcBlockTemplate;

/// **I-10 (DW-241): how many AGC block calls may be on the blocking pool at once.** Each template or apply holds a
/// `spawn_blocking` thread for as long as the model's thread takes (an apply can wait on proof verification), so without a bound
/// a caller could pin the pool with calls that cost the node real work and cost the caller nothing. Past the bound the call is
/// refused at once with `resource_exhausted`, never queued without limit. (`agc_miner` does not retry: it exits with the error,
/// and whoever runs it decides.)
pub const MAX_CONCURRENT_BLOCKING_CALLS: usize = 4;

/// Templates and submits have SEPARATE bounds: a flood of template requests must not be able to starve the miner's `SubmitAgcBlock`.
static TEMPLATE_CALLS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(MAX_CONCURRENT_BLOCKING_CALLS);
static SUBMIT_CALLS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(MAX_CONCURRENT_BLOCKING_CALLS);

/// The bound `GetAgcBlockTemplate` takes its permit from (one place, so a test can pin that it is not submit's).
fn template_calls() -> &'static tokio::sync::Semaphore {
    &TEMPLATE_CALLS
}

/// The bound `SubmitAgcBlock` takes its permit from.
fn submit_calls() -> &'static tokio::sync::Semaphore {
    &SUBMIT_CALLS
}

fn busy(bound: usize) -> Status {
    Status::resource_exhausted(format!(
        "the node is already serving {bound} AGC block calls; retry shortly"
    ))
}

fn unimplemented() -> Status {
    Status::unimplemented("this node does not run the AGC note model: the AGC block methods are not served")
}

fn status_of(e: DriverError) -> Status {
    match e {
        DriverError::NoChainModel => unimplemented(),
        DriverError::Unavailable(why) => Status::unavailable(format!("the AGC chain model is unavailable: {why}")),
        // The model REFUSED what the caller sent (a malformed coinbase, a block the engine rejects): the caller's to fix.
        DriverError::Model(why) => Status::invalid_argument(why.to_string()),
        // The model failed on ITS side (storage, a poisoned or uninitialised state, a missing mempool): not the caller's fault.
        DriverError::ModelFault(why) => Status::internal(format!("the AGC chain model failed: {why}")),
    }
}

/// **For the miner (Story 2.6h, D-103): the hash a merge-mined proof of work must commit to**, the template header's
/// merge-mining hash for `network`. It is the one value the Monero side needs from the AGC block, so the miner (a separate binary
/// that names no AGC block type) asks for it here, where the conversions already live.
pub fn merge_mining_hash_of(block: &tari_rpc::AgcBlock, network: tari_common::configuration::Network) -> Result<[u8; 32], String> {
    let native = AgcBlock::try_from(block.clone()).map_err(|e| e.to_string())?;
    let hash = native.header.merge_mining_hash_for_network(network);
    <[u8; 32]>::try_from(hash.as_slice()).map_err(|_| format!("the merge-mining hash is {} bytes, not 32", hash.as_slice().len()))
}

/// **For the miner: whether `block` pays the coinbase output it asked for, and only that.** The node builds the block, so its word is not enough.
/// The header's `body_root` is held to the body too: the proof of work covers the header alone, so a node that showed one body and kept a
/// header committing to another could put the other one out, with the miner's proof of work.
pub fn check_template_coinbase(
    block: &tari_rpc::AgcBlock,
    network: tari_common::configuration::Network,
    asked: &tari_rpc::AgcCoinbaseOutput,
) -> Result<(), String> {
    let words = |c: &tari_rpc::AgcCoinbaseOutput| format!("pk {} tag {}", hex::encode(&c.pk), hex::encode(&c.tag_field));
    let paid = block.body.as_ref().map_or(&[][..], |b| b.coinbase.as_slice());
    if paid != std::slice::from_ref(asked) {
        let got = match paid {
            [] => "no coinbase output".to_string(),
            outputs => outputs.iter().map(words).collect::<Vec<_>>().join(" and "),
        };
        return Err(format!("the node's block does not pay this miner: asked for {}, the block pays {got}", words(asked)));
    }
    let native = AgcBlock::try_from(block.clone()).map_err(|e| e.to_string())?;
    native.check_body_root_for_network(network).map_err(|e| {
        format!("the node's block shows the coinbase asked for ({}), but {e}: the proof of work could pay another key", words(asked))
    })
}

/// The root of a message's body under `network`, for the miner's fake node: its file names no block type.
#[cfg(test)]
pub(crate) fn body_root_of(block: &tari_rpc::AgcBlock, network: tari_common::configuration::Network) -> Vec<u8> {
    let native = AgcBlock::try_from(block.clone()).expect("a block");
    native.body.body_root_for_network(network, native.header.version).expect("a body root").to_vec()
}

/// **For the miner: a template with its proof of work filled in.** `pow_data` is the Borsh-serialized `MoneroPowData` (the RandomXM
/// algorithm's payload); the node verifies the RandomX proof and the merge-mining data itself.
pub fn with_pow_data(block: tari_rpc::AgcBlock, pow_data: Vec<u8>) -> Result<tari_rpc::AgcBlock, String> {
    use tari_transaction_components::tari_proof_of_work::{PowAlgorithm, PowData, ProofOfWork};
    let mut native = AgcBlock::try_from(block).map_err(|e| e.to_string())?;
    let mut pow = ProofOfWork::new(PowAlgorithm::RandomXM);
    pow.pow_data = PowData::try_from(pow_data).map_err(|e| format!("{e:?}"))?;
    native.header.pow = pow;
    tari_rpc::AgcBlock::try_from(&native).map_err(|e| e.to_string())
}

/// **For the miner (Story 14.9): what a mined block weighs**, read back from its consensus encoding (the miner names no AGC block type, so it asks here).
/// Additive tooling output only: nothing a node accepts depends on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockMeasure {
    /// The whole encoded block.
    pub block_bytes: usize,
    /// The encoded header alone (its proof-of-work data is the variable part).
    pub header_bytes: usize,
    pub payments: usize,
    pub two_input_payments: usize,
    /// Items in the five other lists (awards, stage actions, cancellations, Foundation payments, term items): a block with none has a closed byte formula.
    pub other_list_items: usize,
}

pub fn measure_block(block: &tari_rpc::AgcBlock) -> Result<BlockMeasure, String> {
    let native = AgcBlock::try_from(block.clone()).map_err(|e| format!("the mined block does not decode: {e}"))?;
    let bytes = native.to_bytes().map_err(|e| format!("the mined block does not encode: {e:?}"))?;
    let (_, rest) = AgcBlock::decode_header(&bytes).map_err(|e| format!("the mined block's header does not decode: {e:?}"))?;
    let b = &native.body;
    Ok(BlockMeasure {
        block_bytes: bytes.len(),
        header_bytes: bytes.len() - rest.len(),
        payments: b.payments.len(),
        two_input_payments: b.two_input_payments.len(),
        other_list_items: b.awards.len() + b.stage_actions.len() + b.cancels.len() + b.foundation_payments.len() + b.term_items.len(),
    })
}

/// Story 16.6 (D-803 2c): **the most header bytes the evidence carries.** A header holds a Monero coinbase prefix (1.7 KB to about 28 KB by the P2Pool
/// figures, D-805 section 2); a kept header above this is not served as evidence (the reply carries none: a node never errs for it).
pub const MAX_EVIDENCE_HEADER_BYTES: usize = 64 * 1024;

/// The fixed part of the evidence: the block hash, the coinbase (64 B), the five list roots, and the two position fields with their framing.
const EVIDENCE_FIXED_BYTES: usize = 32 + 64 + 5 * 32 + 64;

/// **The most bytes the evidence of one reply can add to a status answer**: a header, and 32 B for each payment a block of the ceiling's size can hold
/// (the smallest payment is `PAIR_WIRE_LEN`, 751 B; a two-input one is larger, so the sum over both lists is bounded by the same count). Named so a test
/// holds it against [`tari_common::MAX_GRPC_MESSAGE_SIZE`] (8 MiB) and the wallet client's decode limit (tonic's 4 MiB default).
pub const MAX_EVIDENCE_BYTES: usize =
    MAX_EVIDENCE_HEADER_BYTES + 32 * (tari_core::blocks::agc_block::MAX_BLOCK_BYTES / tari_core::validation::payment::PAIR_WIRE_LEN) + EVIDENCE_FIXED_BYTES;

/// The inclusion evidence of one kept block (`AgcPaymentStatusResponse` fields 6 to 13), in node types.
#[derive(Debug, PartialEq, Eq)]
pub struct InclusionEvidence {
    pub block_hash: [u8; 32],
    pub header: Vec<u8>,
    pub payment_ids: Vec<u8>,
    pub two_input_ids: Vec<u8>,
    pub coinbase: Vec<u8>,
    pub list_roots: Vec<u8>,
    pub position: u32,
    /// 0 the one-input payments, 1 the two-input payments, 2 not in this block.
    pub position_list: u32,
}

/// **Story 21.20 (D-835, T15): the timestamp, in seconds, of the header at the front of `bytes`** (a whole block's bytes or a header's), or `None` when
/// they do not begin with a canonical header. The sync stamp of every wallet reply reads the tip's age from this.
pub fn header_time_of(bytes: &[u8]) -> Option<u64> {
    let (header, _) = AgcBlock::decode_header(bytes).ok()?;
    Some(header.timestamp.as_u64())
}

/// **Story 21.20 (DW-281): whether a kept block's BODY is the one its header commits to** (`AgcBlock::from_bytes`, then the body-root check for `network`).
/// The kept-block store checks a served block's header against the chain index and never its body, so a status that would tell a payer "another payment
/// won" asks this first. The caller runs it only on the path that would answer `Other`, once per status call. It decodes and hashes the whole block,
/// and any caller who names a spent nullifier can ask for it, so the verdict is remembered ([`BodyChecks`]): a repeat costs one hash of the bytes.
pub fn body_checks_out(network: Network, block: &[u8]) -> bool {
    BODY_CHECKS.verdict(network, block, || AgcBlock::from_bytes(block).is_ok_and(|b| b.check_body_root_for_network(network).is_ok()))
}

/// How many body checks are remembered (a 32 B digest and a verdict each, so a few hundred KiB at the most). A caller who walks through more
/// blocks than this still makes the node check each again; the status bound (`MAX_CONCURRENT_STATUS_CALLS`) is what holds then.
const REMEMBERED_BODY_CHECKS: usize = 4_096;

static BODY_CHECKS: LazyLock<BodyChecks> = LazyLock::new(|| BodyChecks::new(REMEMBERED_BODY_CHECKS));

/// The verdicts of the last body checks, the oldest forgotten first. The key is the SHA-256 of the network and the bytes read, not the block's hash:
/// a kept copy's body is not checked on read, so a copy damaged on disk must not inherit the verdict of the good one.
struct BodyChecks {
    capacity: usize,
    known: Mutex<(HashMap<[u8; 32], bool>, VecDeque<[u8; 32]>)>,
}

impl BodyChecks {
    fn new(capacity: usize) -> Self {
        Self { capacity, known: Mutex::new((HashMap::new(), VecDeque::new())) }
    }

    fn key(network: Network, block: &[u8]) -> [u8; 32] {
        Sha256::new().chain_update([network.as_byte()]).chain_update(block).finalize().into()
    }

    fn remembered(&self, key: &[u8; 32]) -> Option<bool> {
        self.known.lock().unwrap_or_else(|e| e.into_inner()).0.get(key).copied()
    }

    /// The remembered verdict on `block`, or `check`'s, which is then remembered. The lock is not held while `check` runs.
    fn verdict(&self, network: Network, block: &[u8], check: impl FnOnce() -> bool) -> bool {
        let key = Self::key(network, block);
        if let Some(known) = self.remembered(&key) {
            return known;
        }
        let verdict = check();
        let mut guard = self.known.lock().unwrap_or_else(|e| e.into_inner());
        let (known, order) = &mut *guard;
        if known.insert(key, verdict).is_none() {
            order.push_back(key);
            if order.len() > self.capacity {
                if let Some(oldest) = order.pop_front() {
                    known.remove(&oldest);
                }
            }
        }
        verdict
    }
}

/// **Story 21.18: the 155 B stripped form of a whole header's canonical bytes** (`H(pow_data)` in the place of `pow_data`), which hashes to the same block
/// hash. `None` unless `header` is exactly one canonical header. Served by `GetAgcHeaderRange`, for a wallet to follow the chain with.
pub fn stripped_header_of(network: Network, header: &[u8]) -> Option<Vec<u8>> {
    let (decoded, rest) = AgcBlock::decode_header(header).ok()?;
    rest.is_empty().then(|| PrunedHeader::from_header(network, &decoded).encode())
}

/// The evidence of the block `block` (the node's kept bytes of the block at `height`), for the payment `payment` (empty: none asked, so position list 2).
/// `None` when the node cannot stand behind its kept copy: the block is not there, does not decode, is not at `height`, has a header over
/// [`MAX_EVIDENCE_HEADER_BYTES`], or its body does not hash to its header's `body_root` (the kept copy's body is not checked on read, so it is
/// checked here, and a damaged copy is never served as proof).
pub fn evidence_of_bytes(network: Network, height: u64, block: Option<&[u8]>, payment: &[u8]) -> Option<InclusionEvidence> {
    let bytes = block?;
    let (header, rest) = AgcBlock::decode_header(bytes).ok()?;
    let header_bytes = bytes[..bytes.len() - rest.len()].to_vec();
    if header.height != height {
        return None;
    }
    let decoded = AgcBlock::decode_body(header, rest).ok()?;
    evidence_of_block(network, header_bytes, &decoded, payment)
}

/// [`evidence_of_bytes`] from a decoded block and its header's canonical bytes (the split a test uses to build a block without a real proof).
pub fn evidence_of_block(network: Network, header_bytes: Vec<u8>, block: &AgcBlock, payment: &[u8]) -> Option<InclusionEvidence> {
    if header_bytes.len() > MAX_EVIDENCE_HEADER_BYTES {
        return None;
    }
    let body = &block.body;
    let ids = body.transaction_ids_for_network(network).ok()?;
    let two_ids = body.two_input_ids_for_network(network).ok()?;
    // The five list roots, by the block module's own function and labels; the body root is then the module's own `body_root_from_ids`.
    let roots = [
        list_root(network, LABEL_AWARDS, &body.awards).ok()?,
        list_root(network, LABEL_STAGE_ACTIONS, &body.stage_actions).ok()?,
        list_root(network, LABEL_CANCELS, &body.cancels).ok()?,
        list_root(network, LABEL_FOUNDATION, &body.foundation_payments).ok()?,
        list_root(network, LABEL_TERM, &body.term_items).ok()?,
    ];
    // Story 17.21 (`test-list7`): the fold is the header version's, so a version-1 block's root is recomputed over its seventh list too.
    #[cfg(feature = "test-list7")]
    let root = tari_core::blocks::agc_block::body_root_from_ids_and_test_seventh(
        network,
        block.header.version,
        body.coinbase.as_ref(),
        &ids,
        &body.awards,
        &body.stage_actions,
        &body.cancels,
        &body.foundation_payments,
        &body.term_items,
        &two_ids,
        &body.test_seventh,
    )
    .ok()?;
    #[cfg(not(feature = "test-list7"))]
    let root = body_root_from_ids(
        network,
        block.header.version,
        body.coinbase.as_ref(),
        &ids,
        &body.awards,
        &body.stage_actions,
        &body.cancels,
        &body.foundation_payments,
        &body.term_items,
        &two_ids,
    )
    .ok()?;
    if root != block.header.body_root {
        return None;
    }
    let block_hash = *block.header.hash_for_network(network);
    Some(assemble_evidence(network, block_hash, header_bytes, &ids, &two_ids, body.coinbase.as_ref(), &roots, payment))
}

/// Story 24.7a (D-813): the bytes of a ONE-input payment are exactly 751 or 1,551 long, a TWO-input payment's exactly 793 or 1,593: the length is the shape.
fn is_one_input_len(n: usize) -> bool {
    n == PAIR_WIRE_LEN || n == PAIR_FIRST_WIRE_LEN
}

/// See [`is_one_input_len`].
fn is_two_input_len(n: usize) -> bool {
    n == PAIR_TWO_INPUT_WIRE_LEN || n == PAIR_TWO_INPUT_FIRST_WIRE_LEN
}

/// **Story 21.13 (D-835), the lying node: evidence for a block `payment` is not in, consistent with itself.** `header` is a real kept header's
/// canonical bytes; its `body_root` is replaced by the root of a body whose only item is this payment's id, and the block hash is that of the new
/// header (so it is not on the chain). It carries a made-up coinbase, as every block above the genesis has one. The header's proof of work is the true
/// header's and does not commit to the new fields. `None` for bytes of neither payment length, or a header that does not decode or is over
/// [`MAX_EVIDENCE_HEADER_BYTES`].
#[cfg(feature = "localnet-lying-node")]
pub fn fabricated_evidence(network: Network, header: &[u8], payment: &[u8]) -> Option<InclusionEvidence> {
    use tari_core::{
        blocks::agc_block::AgcBlockBody,
        validation::payment::{transaction_id_of_wire_bytes, two_input_transaction_id_of_wire_bytes},
    };
    /// Version (2), height (8), parent (32), timestamp (8) and note root (32) come before the body root.
    const BODY_ROOT_AT: std::ops::Range<usize> = 82..114;
    let (ids, two_ids) = match payment.len() {
        n if is_one_input_len(n) => (vec![transaction_id_of_wire_bytes(network, payment)], Vec::new()),
        n if is_two_input_len(n) => (Vec::new(), vec![two_input_transaction_id_of_wire_bytes(network, payment)]),
        _ => return None,
    };
    if header.len() > MAX_EVIDENCE_HEADER_BYTES {
        return None;
    }
    let (true_header, _) = AgcBlock::decode_header(header).ok()?;
    let coinbase = CoinbaseOutput::new([5; 32], [6; 32]).ok()?;
    let empty = AgcBlockBody::default();
    let roots = [
        list_root(network, LABEL_AWARDS, &empty.awards).ok()?,
        list_root(network, LABEL_STAGE_ACTIONS, &empty.stage_actions).ok()?,
        list_root(network, LABEL_CANCELS, &empty.cancels).ok()?,
        list_root(network, LABEL_FOUNDATION, &empty.foundation_payments).ok()?,
        list_root(network, LABEL_TERM, &empty.term_items).ok()?,
    ];
    let root = body_root_from_ids(
        network,
        true_header.version,
        Some(&coinbase),
        &ids,
        &empty.awards,
        &empty.stage_actions,
        &empty.cancels,
        &empty.foundation_payments,
        &empty.term_items,
        &two_ids,
    )
    .ok()?;
    let mut forged = header.to_vec();
    forged.get_mut(BODY_ROOT_AT)?.copy_from_slice(root.as_slice());
    let (decoded, rest) = AgcBlock::decode_header(&forged).ok()?;
    if !rest.is_empty() || decoded.body_root != root {
        return None;
    }
    let block_hash = *decoded.hash_for_network(network);
    Some(assemble_evidence(network, block_hash, forged, &ids, &two_ids, Some(&coinbase), &roots, payment))
}

/// Story 21.14 (D-835), the rewriter: the canonical header bytes at the front of a block's bytes, as the block range route serves them. It is here
/// so that `rewriter.rs` names no AGC block type.
#[cfg(feature = "localnet-lying-node")]
pub fn header_of_kept_bytes(block: &[u8]) -> Option<Vec<u8>> {
    let (_, rest) = AgcBlock::decode_header(block).ok()?;
    block.get(..block.len() - rest.len()).map(<[u8]>::to_vec)
}

/// Story 21.14: a real block's bytes (the LocalNet genesis) for the rewriter's tests and the payment status's.
#[cfg(test)]
pub fn sample_kept_bytes() -> Vec<u8> {
    tari_core::blocks::genesis_block::get_agc_genesis_block(Network::LocalNet).to_bytes().expect("the genesis encodes")
}

/// The one place the evidence's fields are laid out, from either kind of kept item (whose body root the caller has checked).
#[allow(clippy::too_many_arguments)]
fn assemble_evidence(
    network: Network,
    block_hash: [u8; 32],
    header: Vec<u8>,
    ids: &[tari_common_types::types::FixedHash],
    two_ids: &[tari_common_types::types::FixedHash],
    coinbase: Option<&CoinbaseOutput>,
    roots: &[tari_common_types::types::FixedHash],
    payment: &[u8],
) -> InclusionEvidence {
    let (position, position_list) = if payment.is_empty() {
        (0, 2)
    } else if is_one_input_len(payment.len()) {
        let id = tari_core::validation::payment::transaction_id_of_wire_bytes(network, payment);
        ids.iter().position(|i| *i == id).map_or((0, 2), |p| (p as u32, 0))
    } else if is_two_input_len(payment.len()) {
        let id = tari_core::validation::payment::two_input_transaction_id_of_wire_bytes(network, payment);
        two_ids.iter().position(|i| *i == id).map_or((0, 2), |p| (p as u32, 1))
    } else {
        (0, 2)
    };
    let flat = |v: &[tari_common_types::types::FixedHash]| v.iter().flat_map(|i| i.as_slice().to_vec()).collect::<Vec<u8>>();
    let coinbase = coinbase.map(|c| [c.pk.as_slice(), c.tag_field.as_slice()].concat()).unwrap_or_default();
    InclusionEvidence {
        block_hash,
        header,
        payment_ids: flat(ids),
        two_input_ids: flat(two_ids),
        coinbase,
        list_roots: flat(roots),
        position,
        position_list,
    }
}

/// **Story 21.8: a pruned record the node can stand behind for the block at `height`:** it decodes, it is at that height, and its ids, coinbase and
/// lists hash to its own header's `body_root` (the host has already held that header's hash to the chain index). `None` for anything else.
pub fn checked_record(network: Network, height: u64, bytes: &[u8]) -> Option<PrunedBlock> {
    let refused = |why: String| log::warn!(target: "agc::grpc", "the pruned record at height {height} is not served: {why}");
    let record = PrunedBlock::from_bytes(bytes).map_err(|e| refused(e.to_string())).ok()?;
    if record.header.height != height {
        refused(format!("it is the record of height {}", record.header.height));
        return None;
    }
    record.check_body_root(network).map_err(|e| refused(e.to_string())).ok()?;
    Some(record)
}

/// **Story 21.8: the evidence from a record [`checked_record`] returned.** The header served is the 155 B stripped one (`H(pow_data)` in place of
/// `pow_data`): it hashes to the same block hash, and the wallet recomputes it. It goes out here and, for a block the node keeps whole, from
/// `GetAgcHeaderRange` (Story 21.18, [`stripped_header_of`]); never on the peer header service (its proof of work cannot be re-checked). The record is never
/// turned into a block.
pub fn evidence_of_record(network: Network, record: &PrunedBlock, payment: &[u8]) -> Option<InclusionEvidence> {
    let ids: Vec<_> = record.payments.iter().map(|p| p.id(network)).collect();
    let two_ids: Vec<_> = record.two_input.iter().map(|p| p.id(network)).collect();
    let (awards, stage_actions, cancels, foundation, term) = &record.lists;
    let roots = [
        list_root(network, LABEL_AWARDS, awards).ok()?,
        list_root(network, LABEL_STAGE_ACTIONS, stage_actions).ok()?,
        list_root(network, LABEL_CANCELS, cancels).ok()?,
        list_root(network, LABEL_FOUNDATION, foundation).ok()?,
        list_root(network, LABEL_TERM, term).ok()?,
    ];
    let block_hash = *record.header.hash_for_network(network);
    Some(assemble_evidence(network, block_hash, record.header.encode(), &ids, &two_ids, record.coinbase.as_ref(), &roots, payment))
}

/// **Story 21.8: who spent `nullifier`, from a record [`checked_record`] returned.** A record holds no proof, so "these bytes" is the statement AND
/// `H(proof)` of the payment sent (what its transaction id is made of): the same statement under another proof is not `This`. `Other` needs the
/// nullifier in a statement of this block (either slot of a two-input payment); anything else, and bytes of neither payment length, is `Unknown`
/// (the node cannot compare them, so it never says they lost).
pub fn spent_by_record(record: &PrunedBlock, payment: &[u8], nullifier: &[u8; 32]) -> tari_rpc::AgcSpentBy {
    let is_this = match payment.len() {
        n if is_one_input_len(n) => {
            let (statement, proof) = payment.split_at(n - PROOF_LEN);
            let digest = proof_digest(proof);
            record.payments.iter().any(|p| p.statement.as_slice() == statement && p.proof_digest == digest)
        },
        n if is_two_input_len(n) => {
            let (statement, proof) = payment.split_at(n - PROOF_LEN);
            let digest = proof_digest(proof);
            record.two_input.iter().any(|p| p.statement.as_slice() == statement && p.proof_digest == digest)
        },
        _ => return tari_rpc::AgcSpentBy::Unknown,
    };
    if is_this {
        return tari_rpc::AgcSpentBy::This;
    }
    let (Ok(one), Ok(two)) = (record.statements(), record.two_input_statements()) else { return tari_rpc::AgcSpentBy::Unknown };
    if one.iter().any(|p| p.nullifier == *nullifier) || two.iter().any(|p| p.nf_a == *nullifier || p.nf_b == *nullifier) {
        tari_rpc::AgcSpentBy::Other
    } else {
        tari_rpc::AgcSpentBy::Unknown
    }
}


/// `GetAgcBlockTemplate`: the template for a miner's coinbase output.
pub async fn template(
    driver: Option<Arc<dyn ChainModelDriver>>,
    coinbase: tari_rpc::AgcCoinbaseOutput,
) -> Result<tari_rpc::AgcBlockTemplate, Status> {
    template_bounded(template_calls(), MAX_CONCURRENT_BLOCKING_CALLS, driver, coinbase).await
}

/// `template` against a given bound (a test passes its own, so it cannot starve the other tests of the process-wide one).
async fn template_bounded(
    calls: &'static tokio::sync::Semaphore,
    bound: usize,
    driver: Option<Arc<dyn ChainModelDriver>>,
    coinbase: tari_rpc::AgcCoinbaseOutput,
) -> Result<tari_rpc::AgcBlockTemplate, Status> {
    let driver = driver.ok_or_else(unimplemented)?;
    // The shape of the output is checked here, at the boundary, so a malformed coinbase is `invalid_argument` and never reaches
    // the engine.
    let coinbase = CoinbaseOutput::try_from(coinbase).map_err(|e| Status::invalid_argument(e.to_string()))?;
    let mut bytes = Vec::with_capacity(64);
    bytes.extend_from_slice(&coinbase.pk);
    bytes.extend_from_slice(&coinbase.tag_field);
    let permit = calls.try_acquire().map_err(|_| busy(bound))?;
    let built = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        driver.build_template(bytes, TEMPLATE_HEADER_BYTES)
    })
        .await
        .map_err(|e| Status::internal(format!("the template task failed: {e}")))?
        .map_err(status_of)?;
    if let Some(dropped) = built.degraded_after {
        log::warn!(target: "agc::grpc", "served a coinbase-only template after dropping {dropped} payments (D-85 §7)");
    }
    let block = AgcBlock::from_bytes(&built.block_bytes)
        .map_err(|e| Status::internal(format!("the node built a template it cannot decode: {e}")))?;
    let block = tari_rpc::AgcBlock::try_from(&block).map_err(|e| Status::internal(e.to_string()))?;
    // DW-241: the miner is TOLD it got a coinbase-only template, not left to notice.
    let (degraded, payments_dropped) = match built.degraded_after {
        Some(n) => (true, n as u64),
        None => (false, 0),
    };
    // Story 19.11b: what a miner needs to solve it, carried from the node's own reading (the target the proof of work is held to, the merge-mining hash it
    // checks, the chain id the tag commits to), so a miner links no node internals to compute them.
    Ok(tari_rpc::AgcBlockTemplate {
        block: Some(block),
        degraded,
        payments_dropped,
        target_difficulty: built.target_difficulty,
        merge_mining_hash: built.merge_mining_hash.to_vec(),
        chain_id: built.chain_id.to_vec(),
    })
}

/// **Story 19.11b: `GetAgcTip`**, the tip's height and hash and nothing else, so a miner polls this (a fixed answer, one tip read) and not a whole template.
/// Chosen over a server stream because a unary read holds no slot between calls: the cost bound is the status-read bound (`MAX_CONCURRENT_STATUS_CALLS`,
/// 8 reads at once; past it `RESOURCE_EXHAUSTED`, retryable), the same bound every other read draws on (I-10: a caller costs the node one tip read per
/// call and the caller must spend its own request to do it; nothing is held for it).
pub async fn respond_tip(driver: Option<Arc<dyn ChainModelDriver>>) -> Result<tari_rpc::AgcTipResponse, Status> {
    use super::agc_payments::{MAX_CONCURRENT_STATUS_CALLS, STATUS_CALLS};
    respond_tip_bounded(&STATUS_CALLS, MAX_CONCURRENT_STATUS_CALLS, driver).await
}

/// **Story 25.11: `GetAgcTip` as the server answers it.** While the model's thread is in a branch command this is the tip it held
/// before, answered at once: no thread is waited on, so no read slot is taken. Otherwise [`respond_tip`]. ⛔ A caller that decides on
/// the current chain (the merge-mining RPC) keeps [`respond_tip`], which waits.
pub async fn respond_reported_tip(driver: Option<Arc<dyn ChainModelDriver>>) -> Result<tari_rpc::AgcTipResponse, Status> {
    use super::agc_payments::{MAX_CONCURRENT_STATUS_CALLS, STATUS_CALLS};
    respond_reported_tip_bounded(&STATUS_CALLS, MAX_CONCURRENT_STATUS_CALLS, driver).await
}

async fn respond_reported_tip_bounded(
    calls: &'static tokio::sync::Semaphore,
    bound: usize,
    driver: Option<Arc<dyn ChainModelDriver>>,
) -> Result<tari_rpc::AgcTipResponse, Status> {
    let Some(busy) = driver.as_deref().and_then(|d| d.report_tip_while_busy()) else {
        return respond_tip_bounded(calls, bound, driver).await;
    };
    let tip = busy.tip.ok_or_else(no_genesis)?;
    Ok(tari_rpc::AgcTipResponse { height: tip.height, hash: tip.hash.to_vec(), switching: busy.switching })
}

fn no_genesis() -> Status {
    Status::unavailable("the chain has no genesis yet")
}

async fn respond_tip_bounded(
    calls: &'static tokio::sync::Semaphore,
    bound: usize,
    driver: Option<Arc<dyn ChainModelDriver>>,
) -> Result<tari_rpc::AgcTipResponse, Status> {
    let driver = driver.ok_or_else(unimplemented)?;
    let permit = calls.try_acquire().map_err(|_| super::agc_payments::busy_reading(bound))?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let tip = driver
            .tip()
            .map_err(status_of)?
            .ok_or_else(no_genesis)?;
        Ok(tari_rpc::AgcTipResponse { height: tip.height, hash: tip.hash.to_vec(), switching: false })
    })
    .await
    .map_err(|e| Status::internal(format!("the tip task failed: {e}")))?
}

/// **Story 19.11b: the window of the hashrate estimate**: the last this-many blocks (fewer when the chain is shorter; under two, no estimate).
pub const HASHRATE_WINDOW_BLOCKS: u64 = 60;

/// **Story 19.11b: the estimate from a window's figures**: the work (the sum of the difficulties of the blocks in it) over the seconds the window
/// spans. `blocks` under 2, or a span of 0 seconds (or one that runs backwards), is no estimate: 0. Saturating, never a division by zero.
pub fn hashrate_from(blocks: u64, work: u128, span_secs: u64) -> u64 {
    if blocks < 2 || span_secs == 0 {
        return 0;
    }
    u64::try_from(work / u128::from(span_secs)).unwrap_or(u64::MAX)
}

/// The header timestamp of the block at `height`, from the driver's kept header bytes; `None` if it is not held or not a header.
pub(crate) fn timestamp_at(driver: &dyn ChainModelDriver, height: u64) -> Option<u64> {
    let (bytes, _) = driver.header_bytes_at(height).ok()??;
    let (header, _) = AgcBlock::decode_header(&bytes).ok()?;
    Some(header.timestamp.as_u64())
}

/// **Story 19.11b: the node's estimated hashrate over its last [`HASHRATE_WINDOW_BLOCKS`] blocks** (hashes a second): the difference of the accumulated work
/// at the tip and `n` blocks below it, over the seconds between the two headers' timestamps. 0 when the chain is under two blocks long, a figure is not held
/// (a pruned header, a driver that keeps no work) or the span is 0: "no estimate", never an error. Blocking reads: call from `spawn_blocking`.
pub fn estimate_hashrate(driver: &dyn ChainModelDriver) -> u64 {
    let Ok(Some(tip)) = driver.tip() else { return 0 };
    // Genesis is never served, so its timestamp cannot be read: on a chain shorter than the window the base is block 1.
    let base = tip.height.saturating_sub(HASHRATE_WINDOW_BLOCKS).max(1);
    let n = tip.height.saturating_sub(base);
    if n < 2 {
        return 0;
    }
    let (Ok(Some(w_tip)), Ok(Some(w_base))) = (driver.work_at(tip.height), driver.work_at(base)) else { return 0 };
    let (Some(t_tip), Some(t_base)) = (timestamp_at(driver, tip.height), timestamp_at(driver, base)) else { return 0 };
    hashrate_from(n, w_tip.saturating_sub(w_base), t_tip.saturating_sub(t_base))
}

/// [`estimate_hashrate`] as the status route asks it: on the blocking pool, under the status-read bound; a node with no model, a busy bound or a failed
/// task reports 0 (no estimate) and the status answers all the same.
pub async fn hashrate_estimate(driver: Option<Arc<dyn ChainModelDriver>>) -> u64 {
    let Some(driver) = driver else { return 0 };
    let Ok(permit) = super::agc_payments::STATUS_CALLS.try_acquire() else { return 0 };
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        estimate_hashrate(driver.as_ref())
    })
    .await
    .unwrap_or(0)
}

/// `SubmitAgcBlock`: apply a mined block on top of the node's tip, through the driver.
pub async fn submit(
    driver: Option<Arc<dyn ChainModelDriver>>,
    block: tari_rpc::AgcBlock,
) -> Result<tari_rpc::AgcSubmitResponse, Status> {
    submit_bounded(submit_calls(), MAX_CONCURRENT_BLOCKING_CALLS, driver, block).await
}

async fn submit_bounded(
    calls: &'static tokio::sync::Semaphore,
    bound: usize,
    driver: Option<Arc<dyn ChainModelDriver>>,
    block: tari_rpc::AgcBlock,
) -> Result<tari_rpc::AgcSubmitResponse, Status> {
    let driver = driver.ok_or_else(unimplemented)?;
    let block = AgcBlock::try_from(block).map_err(|e| Status::invalid_argument(e.to_string()))?;
    let bytes = block.to_bytes().map_err(|e| Status::invalid_argument(e.to_string()))?;
    let permit = calls.try_acquire().map_err(|_| busy(bound))?;
    let applied = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        driver.apply_block_bytes(bytes)
    })
        .await
        .map_err(|e| Status::internal(format!("the apply task failed: {e}")))?
        .map_err(status_of)?;
    // Story 27.9: it carries this miner's time, so it says nothing about this node's clock
    crate::node_clock::note_own_block(hex::encode(applied.hash.as_slice()));
    Ok(tari_rpc::AgcSubmitResponse { block_hash: applied.hash.to_vec(), height: applied.height })
}

#[cfg(test)]
pub(crate) mod tests {
    /// A body check runs once for the same bytes, again for other bytes (a damaged copy), and the memory is bounded.
    #[test]
    fn a_body_check_is_remembered_by_the_blocks_bytes_and_the_memory_is_bounded() {
        let checks = super::BodyChecks::new(2);
        let ran = std::cell::Cell::new(0);
        let ask = |bytes: &[u8], verdict: bool| {
            checks.verdict(super::Network::LocalNet, bytes, || {
                ran.set(ran.get() + 1);
                verdict
            })
        };
        assert!(ask(b"one", true) && ask(b"one", false), "the second ask is answered from memory");
        assert_eq!(ran.get(), 1);
        assert!(!ask(b"one, damaged", false), "other bytes are checked for themselves");
        assert_eq!(ran.get(), 2);
        ask(b"three", true);
        assert_eq!(checks.known.lock().unwrap().0.len(), 2, "the oldest is forgotten");
        ask(b"one", true);
        assert_eq!(ran.get(), 4, "and is checked again");
    }

    /// The status route's check is the remembering one.
    #[test]
    fn the_status_routes_body_check_remembers_its_verdict() {
        let network = super::Network::LocalNet;
        let real = super::sample_kept_bytes();
        let mut damaged = real.clone();
        damaged.extend_from_slice(b"a copy nobody else asks about");
        for (block, verdict) in [(&real, true), (&damaged, false)] {
            assert_eq!(super::body_checks_out(network, block), verdict);
            assert_eq!(super::BODY_CHECKS.remembered(&super::BodyChecks::key(network, block)), Some(verdict));
        }
    }

    use tari_common::configuration::Network;
    use tari_core::{
        chain_storage::{
            agc_selector::ChainModelHost,
            chain_model_driver::{BusyTip, DrivenBlock, DrivenForkChoice, DrivenReorg, DrivenTemplate, DrivenTip, DriverHealth},
        },
        consensus::BaseNodeConsensusManager,
        test_helpers::merge_mining::{monero_pow_for, seed_for_height},
    };
    use tari_storage::lmdb_store::LMDBConfig;
    use tari_transaction_components::consensus::ConsensusConstantsBuilder;

    use super::*;

    /// Story 25.11: a driver whose thread is inside a switch: `tip()` reads height 9 (what a caller that waits would be told) and the
    /// report holds height 7. Here, and used by the HTTP route's test too, because this file is on the reachability list.
    pub(crate) struct Switching;

    impl ChainModelDriver for Switching {
        fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
            Ok(Some(DrivenTip { height: 9, hash: [9; 32].into() }))
        }

        fn report_tip_while_busy(&self) -> Option<BusyTip> {
            let tip = Some(DrivenTip { height: 7, hash: [7; 32].into() });
            Some(BusyTip { tip, health: DriverHealth::Healthy, switching: true })
        }

        fn health(&self) -> Result<DriverHealth, DriverError> {
            Ok(DriverHealth::Healthy)
        }

        fn apply_genesis(&self) -> Result<DrivenBlock, DriverError> {
            Err(DriverError::NoChainModel)
        }

        fn apply_block_bytes(&self, _: Vec<u8>) -> Result<DrivenBlock, DriverError> {
            Err(DriverError::NoChainModel)
        }

        fn choose_fork_bytes(&self, _: u64, _: Vec<Vec<u8>>) -> Result<DrivenForkChoice, DriverError> {
            Err(DriverError::NoChainModel)
        }

        fn reorg_or_restore_bytes(&self, _: u64, _: Vec<Vec<u8>>, _: Vec<Vec<u8>>) -> Result<DrivenReorg, DriverError> {
            Err(DriverError::NoChainModel)
        }

        fn build_template(&self, _: Vec<u8>, _: usize) -> Result<DrivenTemplate, DriverError> {
            Err(DriverError::NoChainModel)
        }
    }

    /// A driver that answers every verb with one canned error.
    struct Failing(fn() -> DriverError);

    impl ChainModelDriver for Failing {
        fn tip(&self) -> Result<Option<tari_core::chain_storage::chain_model_driver::DrivenTip>, DriverError> {
            Err((self.0)())
        }

        fn apply_genesis(&self) -> Result<tari_core::chain_storage::chain_model_driver::DrivenBlock, DriverError> {
            Err((self.0)())
        }

        fn apply_block_bytes(&self, _: Vec<u8>) -> Result<tari_core::chain_storage::chain_model_driver::DrivenBlock, DriverError> {
            Err((self.0)())
        }

        fn choose_fork_bytes(
            &self,
            _: u64,
            _: Vec<Vec<u8>>,
        ) -> Result<tari_core::chain_storage::chain_model_driver::DrivenForkChoice, DriverError> {
            Err((self.0)())
        }

        fn reorg_or_restore_bytes(
            &self,
            _: u64,
            _: Vec<Vec<u8>>,
            _: Vec<Vec<u8>>,
        ) -> Result<tari_core::chain_storage::chain_model_driver::DrivenReorg, DriverError> {
            Err((self.0)())
        }

        fn build_template(
            &self,
            _: Vec<u8>,
            _: usize,
        ) -> Result<tari_core::chain_storage::chain_model_driver::DrivenTemplate, DriverError> {
            Err((self.0)())
        }

        fn health(&self) -> Result<tari_core::chain_storage::chain_model_driver::DriverHealth, DriverError> {
            Err((self.0)())
        }
    }

    fn boxed(msg: &str) -> Box<dyn std::error::Error + Send + Sync> {
        msg.to_string().into()
    }

    /// Whose fault an error is decides its status: a refusal is `invalid_argument`, the model's own failure is `internal`, a
    /// dead or busy model is `unavailable`, an empty slot is `unimplemented`. Pinned through BOTH handlers.
    #[test]
    fn driver_errors_map_to_a_status_by_whose_fault_they_are() {
        let cases: [(fn() -> DriverError, tonic::Code); 4] = [
            (|| DriverError::Model(boxed("the engine refuses this block")), tonic::Code::InvalidArgument),
            (|| DriverError::ModelFault(boxed("store failed")), tonic::Code::Internal),
            (|| DriverError::Unavailable("thread gone".into()), tonic::Code::Unavailable),
            (|| DriverError::NoChainModel, tonic::Code::Unimplemented),
        ];
        // A valid block message to submit: a template from a real host, converted back.
        let dir = tempfile::tempdir().unwrap();
        let host = ChainModelHost::start(NET, rules(), dir.path(), LMDBConfig::default(), tari_core::proof_of_work::randomx_factory::RandomXFactory::default()).unwrap();
        host.apply_genesis().unwrap();
        let real: Arc<dyn ChainModelDriver> = Arc::new(host);
        run(async {
            let valid_block = template(Some(real.clone()), output(1)).await.expect("template").block.expect("block");
            for (make, want) in cases {
                let stub: Arc<dyn ChainModelDriver> = Arc::new(Failing(make));
                let e = template(Some(stub.clone()), output(1)).await.unwrap_err();
                assert_eq!(e.code(), want, "template: {e:?}");
                let e = submit(Some(stub), valid_block.clone()).await.unwrap_err();
                assert_eq!(e.code(), want, "submit: {e:?}");
            }
        });
    }

    const NET: Network = Network::LocalNet;

    fn rules() -> BaseNodeConsensusManager {
        BaseNodeConsensusManager::builder(NET)
            .add_consensus_constants(ConsensusConstantsBuilder::new(NET).build())
            .build()
            .expect("rules")
    }

    fn run<F: std::future::Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(f)
    }

    fn output(n: u8) -> tari_rpc::AgcCoinbaseOutput {
        let mut pk = vec![0u8; 32];
        pk[31] = n;
        tari_rpc::AgcCoinbaseOutput { pk, tag_field: vec![n; 32] }
    }

    /// Fill the proof of work the way a test miner would (`localnet` difficulty is 1): a Monero merge-mined proof for the
    /// template's merge-mining hash.
    fn mine(mut block: tari_rpc::AgcBlock) -> tari_rpc::AgcBlock {
        let mut native = AgcBlock::try_from(block.clone()).expect("the template converts back");
        let pow = monero_pow_for(&rules(), native.header.height, native.header.merge_mining_hash_for_network(NET), &seed_for_height(1), None);
        native.header.pow = pow;
        block = tari_rpc::AgcBlock::try_from(&native).expect("converts");
        block
    }

    /// **Flag TRUE, end to end through the gRPC handlers:** template -> proof of work -> submit -> the tip advanced and the
    /// engine is healthy; a second round builds on the first.
    #[test]
    fn a_template_mined_and_submitted_through_the_handlers_advances_the_tip() {
        let dir = tempfile::tempdir().unwrap();
        let host = ChainModelHost::start(NET, rules(), dir.path(), LMDBConfig::default(), tari_core::proof_of_work::randomx_factory::RandomXFactory::default()).unwrap();
        host.apply_genesis().expect("genesis");
        let driver: Arc<dyn ChainModelDriver> = Arc::new(host);
        run(async {
            for height in 1..=2u64 {
                let template = template(Some(driver.clone()), output(height as u8)).await.expect("a template").block.expect("block");
                let header = template.header.as_ref().expect("header");
                assert_eq!(header.height, height);
                assert!(header.pow.as_ref().is_none_or(|p| p.pow_data.is_empty()), "no proof of work in a template");
                let answer = submit(Some(driver.clone()), mine(template)).await.expect("the mined block is applied");
                assert_eq!(answer.height, height);
                let tip = driver.tip().unwrap().unwrap();
                assert_eq!((tip.height, tip.hash.to_vec()), (height, answer.block_hash));
            }
        });
        assert_eq!(driver.health().unwrap(), tari_core::chain_storage::chain_model_driver::DriverHealth::Healthy);
    }

    /// Story 2.6y (moved here by its follow-up review: this file may name the block type, `base_node_grpc_server.rs` may not):
    /// `GetNetworkState` follows the AGC tip above genesis. Mine block 1 through the server's own template and submit handlers;
    /// the answer reports height 1, the tip's hash and the block reward at height 1.
    #[tokio::test]
    async fn get_network_state_follows_a_mined_block() {
        use tari_rpc::base_node_server::BaseNode;

        use crate::{
            grpc::base_node_grpc_server::tests::{fixture, rules as server_rules},
            grpc_method::GrpcMethod,
        };
        let f = fixture(true, true, vec![GrpcMethod::GetNetworkState, GrpcMethod::GetAgcTemplate, GrpcMethod::SubmitAgcMined]);
        let t = f
            .server
            .get_agc_block_template(tonic::Request::new(output(1)))
            .await
            .expect("a template")
            .into_inner();
        f.server
            .submit_agc_block(tonic::Request::new(mine(t.block.expect("a block"))))
            .await
            .expect("the mined block is applied");
        let tip = f.driver().expect("agc driver").tip().expect("tip").expect("a tip");
        assert_eq!(tip.height, 1);
        let r = f.server.get_network_state(tonic::Request::new(Default::default())).await.expect("answers").into_inner();
        let m = r.metadata.expect("metadata");
        assert_eq!((m.best_block_height, m.best_block_hash), (1, tip.hash.to_vec()));
        assert_eq!(r.reward, server_rules().get_block_reward_at(1).as_u64());
        assert_eq!(r.monero_randomx_estimated_hash_rate, 0);
    }

    /// An unmined template is refused with the engine's own reason, and the tip does not move.
    #[test]
    fn submitting_an_unmined_template_is_invalid_argument_and_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let host = ChainModelHost::start(NET, rules(), dir.path(), LMDBConfig::default(), tari_core::proof_of_work::randomx_factory::RandomXFactory::default()).unwrap();
        host.apply_genesis().unwrap();
        let driver: Arc<dyn ChainModelDriver> = Arc::new(host);
        run(async {
            let t = template(Some(driver.clone()), output(1)).await.unwrap().block.unwrap();
            let e = submit(Some(driver.clone()), t).await.expect_err("no proof of work");
            assert_eq!(e.code(), tonic::Code::InvalidArgument, "{e:?}");
        });
        assert_eq!(driver.tip().unwrap().unwrap().height, 0);
    }

    /// A malformed coinbase output and a malformed block are `invalid_argument` at the boundary.
    #[test]
    fn malformed_messages_are_invalid_argument() {
        let dir = tempfile::tempdir().unwrap();
        let host = ChainModelHost::start(NET, rules(), dir.path(), LMDBConfig::default(), tari_core::proof_of_work::randomx_factory::RandomXFactory::default()).unwrap();
        host.apply_genesis().unwrap();
        let driver: Arc<dyn ChainModelDriver> = Arc::new(host);
        run(async {
            let bad = tari_rpc::AgcCoinbaseOutput { pk: vec![1; 31], tag_field: vec![0; 32] };
            assert_eq!(template(Some(driver.clone()), bad).await.unwrap_err().code(), tonic::Code::InvalidArgument);
            let empty = tari_rpc::AgcBlock::default();
            assert_eq!(submit(Some(driver.clone()), empty).await.unwrap_err().code(), tonic::Code::InvalidArgument);
        });
    }

    /// **Empty slot:** no driver in the slot, both answer `Unimplemented`.
    #[test]
    fn with_no_driver_both_methods_are_unimplemented() {
        run(async {
            assert_eq!(template(None, output(1)).await.unwrap_err().code(), tonic::Code::Unimplemented);
            assert_eq!(submit(None, tari_rpc::AgcBlock::default()).await.unwrap_err().code(), tonic::Code::Unimplemented);
        });
    }

    /// A driver that answers `build_template` with a canned report and blocks on a gate first (for the bound), and nothing else.
    struct Canned {
        report: tari_core::chain_storage::chain_model_driver::DrivenTemplate,
        gate: Option<Arc<std::sync::Barrier>>,
    }

    impl ChainModelDriver for Canned {
        fn tip(&self) -> Result<Option<tari_core::chain_storage::chain_model_driver::DrivenTip>, DriverError> {
            Err(DriverError::NoChainModel)
        }

        fn apply_genesis(&self) -> Result<tari_core::chain_storage::chain_model_driver::DrivenBlock, DriverError> {
            Err(DriverError::NoChainModel)
        }

        fn apply_block_bytes(&self, _: Vec<u8>) -> Result<tari_core::chain_storage::chain_model_driver::DrivenBlock, DriverError> {
            Err(DriverError::NoChainModel)
        }

        fn choose_fork_bytes(
            &self,
            _: u64,
            _: Vec<Vec<u8>>,
        ) -> Result<tari_core::chain_storage::chain_model_driver::DrivenForkChoice, DriverError> {
            Err(DriverError::NoChainModel)
        }

        fn reorg_or_restore_bytes(
            &self,
            _: u64,
            _: Vec<Vec<u8>>,
            _: Vec<Vec<u8>>,
        ) -> Result<tari_core::chain_storage::chain_model_driver::DrivenReorg, DriverError> {
            Err(DriverError::NoChainModel)
        }

        fn build_template(
            &self,
            _: Vec<u8>,
            _: usize,
        ) -> Result<tari_core::chain_storage::chain_model_driver::DrivenTemplate, DriverError> {
            if let Some(gate) = &self.gate {
                gate.wait();
            }
            Ok(self.report.clone())
        }

        fn health(&self) -> Result<tari_core::chain_storage::chain_model_driver::DriverHealth, DriverError> {
            Err(DriverError::NoChainModel)
        }
    }

    fn real_report(degraded_after: Option<usize>) -> tari_core::chain_storage::chain_model_driver::DrivenTemplate {
        let dir = tempfile::tempdir().unwrap();
        let host = ChainModelHost::start(NET, rules(), dir.path(), LMDBConfig::default(), tari_core::proof_of_work::randomx_factory::RandomXFactory::default()).unwrap();
        host.apply_genesis().unwrap();
        let mut report = host.build_template([&output(1).pk[..], &output(1).tag_field[..]].concat(), TEMPLATE_HEADER_BYTES).unwrap();
        report.degraded_after = degraded_after;
        report
    }

    /// DW-241: a template that DEGRADED to coinbase-only says so on the wire, and one that did not says that too.
    #[test]
    fn a_degraded_template_tells_the_miner_it_was_degraded() {
        let (degraded, whole) = (real_report(Some(3)), real_report(None));
        run(async {
            let d: Arc<dyn ChainModelDriver> = Arc::new(Canned { report: degraded, gate: None });
            let t = template(Some(d), output(1)).await.expect("a template");
            assert!(t.degraded, "the miner must be told");
            assert_eq!(t.payments_dropped, 3);
            assert!(t.block.is_some());
            let d: Arc<dyn ChainModelDriver> = Arc::new(Canned { report: whole, gate: None });
            let t = template(Some(d), output(1)).await.expect("a template");
            assert!(!t.degraded);
            assert_eq!(t.payments_dropped, 0);
        });
    }

    /// The two public handlers are bounded by DIFFERENT semaphores, so a flood of template requests cannot starve block
    /// submission (and the reverse).
    #[test]
    fn template_and_submit_have_separate_bounds() {
        assert!(!std::ptr::eq(template_calls(), submit_calls()));
    }

    /// DW-241 / I-10: past the bound a call is refused at once with `resource_exhausted`, and a permit comes back when a call ends.
    #[test]
    fn calls_past_the_bound_are_refused_and_the_permit_comes_back() {
        static CALLS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
        static OTHER: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
        let gate = Arc::new(std::sync::Barrier::new(3)); // two blocked callers + this test
        let report = real_report(None);
        // A block that DECODES (a real template, unmined), so a submit reaches the bound instead of failing on its shape first.
        let decodable = tari_rpc::AgcBlock::try_from(&AgcBlock::from_bytes(&report.block_bytes).expect("decodes")).expect("converts");
        let d: Arc<dyn ChainModelDriver> = Arc::new(Canned { report, gate: Some(gate.clone()) });
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        rt.block_on(async {
            let held: Vec<_> = (0..2)
                .map(|_| tokio::spawn(template_bounded(&CALLS, 2, Some(d.clone()), output(1))))
                .collect();
            // Wait until both permits are taken (the spawned calls reach `spawn_blocking` and park on the gate).
            let waited = std::time::Instant::now();
            while CALLS.available_permits() > 0 {
                assert!(waited.elapsed() < std::time::Duration::from_secs(10), "the two held calls never took their permits");
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
            let e = template_bounded(&CALLS, 2, Some(d.clone()), output(1)).await.unwrap_err();
            assert_eq!(e.code(), tonic::Code::ResourceExhausted, "{e:?}");
            let e = submit_bounded(&CALLS, 2, Some(d.clone()), tari_rpc::AgcBlock::default()).await.unwrap_err();
            // The bound is checked AFTER the block decodes, so a malformed block is the caller's fault first.
            assert_eq!(e.code(), tonic::Code::InvalidArgument, "{e:?}");
            // A well-formed block past the bound is refused by the bound.
            let e = submit_bounded(&CALLS, 2, Some(d.clone()), decodable.clone()).await.unwrap_err();
            assert_eq!(e.code(), tonic::Code::ResourceExhausted, "{e:?}");
            // And a submit with ITS OWN semaphore is not starved by templates holding theirs: it reaches the driver (which, being
            // canned, has no chain model to apply to).
            let e = submit_bounded(&OTHER, 2, Some(d.clone()), decodable.clone()).await.unwrap_err();
            assert_eq!(e.code(), tonic::Code::Unimplemented, "{e:?}");
            assert_eq!(OTHER.available_permits(), 2, "the submit's permit came back");
            tokio::task::spawn_blocking({
                let gate = gate.clone();
                move || gate.wait()
            })
            .await
            .unwrap();
            for h in held {
                h.await.unwrap().expect("the held calls finish");
            }
            assert_eq!(CALLS.available_permits(), 2, "every permit came back");
        });
    }

    // ---- Story 16.6 (D-803 2c): the inclusion evidence ------------------------------------------------------------------------

    fn evidence_payment(n: u8) -> tari_core::validation::payment::PaymentTransaction {
        use tari_core::validation::payment::{PairCarried, PaymentTransaction, CT_LEN, PAIR_TAG_LEN, PROOF_LEN};
        PaymentTransaction {
            root: [1; 32],
            nullifier: [n; 32],
            out0: [3; 32],
            out1: [4; 32],
            epoch: 3,
            city: 5,
            fee: 100,
            owed: 7,
            carried: PairCarried { ct0: [5; CT_LEN], tag0: [6; PAIR_TAG_LEN], ct1: [7; CT_LEN], tag1: [8; PAIR_TAG_LEN], trailer: None },
            proof: vec![n; PROOF_LEN],
        }
    }

    /// A block with `n` payments (nullifier bytes 1..=n, so n <= 9 for distinct ones) whose header carries the body's own `body_root`, and the header's
    /// canonical bytes. The proofs are stand-ins: the evidence never verifies one.
    fn evidence_block(payments: Vec<tari_core::validation::payment::PaymentTransaction>) -> (AgcBlock, Vec<u8>) {
        use tari_core::blocks::agc_block::{AgcBlockBody, AgcBlockHeader};
        use tari_transaction_components::tari_proof_of_work::{PowAlgorithm, ProofOfWork};
        let body = AgcBlockBody { coinbase: Some(CoinbaseOutput::new([5; 32], [6; 32]).unwrap()), payments, ..Default::default() };
        let header = AgcBlockHeader {
            version: 0,
            height: 5,
            prev_hash: Default::default(),
            timestamp: 1.into(),
            note_root: [0; 32],
            body_root: body.body_root_for_network(NET, 0).unwrap(),
            pow: ProofOfWork::new(PowAlgorithm::RandomXM),
            nonce: 3,
        };
        let bytes = borsh::to_vec(&header).unwrap();
        (AgcBlock::new(header, body), bytes)
    }

    /// Story 21.18: the stripped header the range route serves is read by the WALLET'S own reader as this very block, on every network: same hash, same
    /// parent, height, timestamp and note root. Anything that is not exactly one header is no header.
    #[test]
    fn story_21_18_the_stripped_header_is_read_by_the_wallet_as_the_nodes_block() {
        let (block, bytes) = evidence_block(vec![]);
        for (mine, node) in [
            (agc_constants::Network::MainNet, Network::MainNet),
            (agc_constants::Network::TestNet, Network::TestNet),
            (agc_constants::Network::LocalNet, Network::LocalNet),
        ] {
            let stripped = stripped_header_of(node, &bytes).expect("a canonical header");
            let read = wallet::evidence::read_stripped_header(wallet::evidence::network_byte(mine), &stripped).expect("155 bytes");
            assert_eq!(read.hash, *block.header.hash_for_network(node), "{node:?}");
            assert_eq!((read.height, read.timestamp, read.note_root), (5, 1, block.header.note_root));
            assert_eq!(read.prev_hash.as_slice(), block.header.prev_hash.as_slice());
        }
        let mut long = bytes.clone();
        long.push(0);
        assert!(stripped_header_of(NET, &long).is_none() && stripped_header_of(NET, &bytes[..bytes.len() - 1]).is_none());
    }

    /// ⭐ The evidence IS the preimage of `body_root`: the served ids, coinbase and list roots, hashed by the block module's own function, give the
    /// header's `body_root`; the header's bytes hash to the block hash by the node's own header function; and the payment's id is at the stated position.
    #[test]
    fn story_16_6_the_evidence_hashes_to_the_headers_body_root_and_the_block_hash_and_names_the_payments_position() {
        use tari_core::validation::payment::transaction_id_of_wire_bytes;
        let payments: Vec<_> = (1..=4).map(evidence_payment).collect();
        let wires: Vec<Vec<u8>> = payments.iter().map(|p| p.to_wire_bytes().unwrap()).collect();
        let (block, header_bytes) = evidence_block(payments);
        let e = evidence_of_block(NET, header_bytes.clone(), &block, &wires[2]).expect("a consistent block serves its evidence");
        assert_eq!((e.position, e.position_list), (2, 0));
        assert_eq!(e.header, header_bytes);
        // The header's own bytes, decoded by the node's reader, hash to the served block hash.
        let (header, rest) = AgcBlock::decode_header(&e.header).unwrap();
        assert!(rest.is_empty());
        assert_eq!(*header.hash_for_network(NET), e.block_hash);
        // The id at the stated position is the payment's, by the node's own id function.
        let ids: Vec<[u8; 32]> = e.payment_ids.chunks(32).map(|c| c.try_into().unwrap()).collect();
        assert_eq!(ids.len(), 4);
        assert_eq!(ids[e.position as usize], *transaction_id_of_wire_bytes(NET, &wires[2]));
        // The preimage, hashed as `body_root_from_ids` hashes it (this block has no item lists, so their roots are the empty lists' and are re-derived).
        let fixed = |c: &[u8; 32]| tari_common_types::types::FixedHash::from(*c);
        let ids: Vec<_> = ids.iter().map(fixed).collect();
        let coinbase = CoinbaseOutput::from_slices(&e.coinbase[..32], &e.coinbase[32..]).unwrap();
        let root = body_root_from_ids(NET, 0, Some(&coinbase), &ids, &[], &[], &[], &[], &[], &[]).unwrap();
        assert_eq!(root, header.body_root, "the served preimage hashes to the header's body_root");
        assert_eq!(e.list_roots.len(), 5 * 32);
        let empty = |label| list_root::<tari_core::blocks::agc_block::StageAction>(NET, label, &[]).unwrap();
        assert_eq!(&e.list_roots[32..64], empty(LABEL_STAGE_ACTIONS).as_slice(), "a list root is the module's own");
        // A payment that is not in the block is position list 2; none asked is the same; a corrupted body is no evidence at all.
        assert_eq!(evidence_of_block(NET, header_bytes.clone(), &block, &evidence_payment(9).to_wire_bytes().unwrap()).unwrap().position_list, 2);
        assert_eq!(evidence_of_block(NET, header_bytes.clone(), &block, &[]).unwrap().position_list, 2);
        let mut swapped = block.clone();
        swapped.body.payments.swap(0, 1);
        assert!(evidence_of_block(NET, header_bytes.clone(), &swapped, &wires[0]).is_none(), "a reordered body does not hash to its header's root");
        // Negative control for the position assertion: a different payment's id is not at that position.
        assert_ne!(ids[e.position as usize].as_slice(), transaction_id_of_wire_bytes(NET, &wires[3]).as_slice());
        // A header over the bound is not served.
        assert!(evidence_of_block(NET, vec![0; MAX_EVIDENCE_HEADER_BYTES + 1], &block, &wires[0]).is_none());
    }

    /// The bytes of one reply's evidence, worst case: a block of the ceiling's size full of the smallest payment and a header at its bound, held against
    /// the named bound, the server's message limit (8 MiB) and the wallet client's decode limit (tonic's default 4 MiB).
    #[test]
    fn story_16_6_the_worst_case_evidence_is_under_the_named_bound_and_both_message_limits() {
        use prost::Message;
        let count = tari_core::blocks::agc_block::MAX_BLOCK_BYTES / tari_core::validation::payment::PAIR_WIRE_LEN;
        let (block, _) = evidence_block(vec![evidence_payment(1); count]);
        let e = evidence_of_block(NET, vec![0xAB; MAX_EVIDENCE_HEADER_BYTES], &block, &[]).expect("the header is at its bound, not over it");
        assert_eq!(e.payment_ids.len(), 32 * count);
        let reply = tari_rpc::AgcPaymentStatusResponse {
            state: 2,
            included_height: u64::MAX,
            tip_height: u64::MAX,
            safe_depth: u64::MAX,
            spent_by: 3,
            block_hash: e.block_hash.to_vec(),
            header: e.header,
            payment_ids: e.payment_ids,
            two_input_ids: e.two_input_ids,
            coinbase: e.coinbase,
            list_roots: e.list_roots,
            position: u32::MAX,
            position_list: 2,
            pending_is: 0,
            conflict_seen: false,
            // Story 21.20: the two sync fields at their widest, so the bound counts them.
            synced: Some(true),
            tip_age_secs: u64::MAX,
        };
        let size = reply.encoded_len();
        assert!(size <= MAX_EVIDENCE_BYTES + 128, "{size} B against the named bound {MAX_EVIDENCE_BYTES}");
        assert!(size < 4 * 1024 * 1024, "{size} B must fit the wallet client's decode limit");
        assert!(size < tari_common::MAX_GRPC_MESSAGE_SIZE, "{size} B must fit the server's message limit");
        assert!(MAX_EVIDENCE_BYTES + 128 < 4 * 1024 * 1024, "the bound itself fits the wallet client's decode limit");
    }

    /// ⭐ The wallet has NO node code, so its copy of the hashing must agree with the node's on every value it checks: the network bytes, both transaction ids,
    /// and a whole node-built evidence, which the wallet's own `check` must accept (placing the payment at the node's position) and refuse once altered.
    #[test]
    fn story_16_6_the_wallets_own_hashing_agrees_with_the_nodes_on_everything_it_checks() {
        use tari_core::validation::payment::{transaction_id_of_wire_bytes, two_input_transaction_id_of_wire_bytes, PAIR_TWO_INPUT_WIRE_LEN};
        use wallet::evidence::{self as we, Evidence, Listed};
        for (mine, node) in [
            (agc_constants::Network::MainNet, Network::MainNet),
            (agc_constants::Network::TestNet, Network::TestNet),
            (agc_constants::Network::LocalNet, Network::LocalNet),
        ] {
            assert_eq!(we::network_byte(mine), node.as_byte(), "the wallet's copy of {node:?}'s wire byte");
            let wire: Vec<u8> = (0..tari_core::validation::payment::PAIR_WIRE_LEN).map(|i| (i % 251) as u8).collect();
            assert_eq!(we::transaction_id(node.as_byte(), &wire).as_slice(), transaction_id_of_wire_bytes(node, &wire).as_slice());
            let wire2: Vec<u8> = (0..PAIR_TWO_INPUT_WIRE_LEN).map(|i| (i % 241) as u8).collect();
            assert_eq!(we::two_input_transaction_id(node.as_byte(), &wire2).as_slice(), two_input_transaction_id_of_wire_bytes(node, &wire2).as_slice());
        }
        let payments: Vec<_> = (1..=4).map(evidence_payment).collect();
        let wires: Vec<Vec<u8>> = payments.iter().map(|p| p.to_wire_bytes().unwrap()).collect();
        let (block, header_bytes) = evidence_block(payments);
        let served = evidence_of_block(NET, header_bytes, &block, &wires[1]).unwrap();
        let theirs = Evidence {
            block_hash: served.block_hash,
            header: served.header.clone(),
            payment_ids: served.payment_ids.clone(),
            two_input_ids: served.two_input_ids.clone(),
            coinbase: served.coinbase.clone(),
            list_roots: served.list_roots.clone(),
            position: served.position,
            listed: match served.position_list {
                0 => Listed::OneInput,
                1 => Listed::TwoInput,
                _ => Listed::NotInBlock,
            },
        };
        let checked = we::check(&theirs, &wires[1], NET.as_byte()).expect("the wallet accepts the node's own evidence");
        assert!(checked.payment_placed && checked.body_root_matches_header && checked.block_hash_matches_header);
        assert_eq!(checked.height, 5);
        // Negative controls: another payment, another network, another position.
        assert!(we::check(&theirs, &wires[2], NET.as_byte()).is_err());
        assert!(we::check(&theirs, &wires[1], Network::MainNet.as_byte()).is_err());
        let mut moved = theirs.clone();
        moved.position = 3;
        assert!(we::check(&moved, &wires[1], NET.as_byte()).is_err());
        // A block that holds REAL two-input payments (non-empty `two_input_ids`): the sixth root and the second id function agree, at the stated position.
        {
            use tari_core::blocks::agc_block::{AgcBlockBody, AgcBlockHeader};
            use tari_core::validation::payment::{PairCarried, TwoInputPayment, CT_LEN, PAIR_TAG_LEN, PROOF_LEN};
            use tari_transaction_components::tari_proof_of_work::{PowAlgorithm, ProofOfWork};
            let two = |n: u8| TwoInputPayment {
                root: [1; 32],
                nf_a: [n; 32],
                nf_b: [n + 10; 32],
                out0: [3; 32],
                out1: [4; 32],
                epoch: 3,
                city_a: 5,
                owed_a: 7,
                city_b: 6,
                owed_b: 8,
                fee: 100,
                carried: PairCarried { ct0: [5; CT_LEN], tag0: [6; PAIR_TAG_LEN], ct1: [7; CT_LEN], tag1: [8; PAIR_TAG_LEN], trailer: None },
                proof: vec![n; PROOF_LEN],
            };
            let twos: Vec<_> = (1..=3).map(two).collect();
            let two_wires: Vec<Vec<u8>> = twos.iter().map(|p| p.to_wire_bytes().unwrap()).collect();
            let body = AgcBlockBody {
                coinbase: Some(CoinbaseOutput::new([5; 32], [6; 32]).unwrap()),
                payments: (1..=2).map(evidence_payment).collect(),
                two_input_payments: twos,
                ..Default::default()
            };
            let header = AgcBlockHeader {
                version: 0,
                height: 5,
                prev_hash: Default::default(),
                timestamp: 1.into(),
                note_root: [0; 32],
                body_root: body.body_root_for_network(NET, 0).unwrap(),
                pow: ProofOfWork::new(PowAlgorithm::RandomXM),
                nonce: 3,
            };
            let hb = borsh::to_vec(&header).unwrap();
            let block2 = AgcBlock::new(header, body);
            let served = evidence_of_block(NET, hb, &block2, &two_wires[1]).expect("a block with two-input payments serves evidence");
            assert_eq!((served.position, served.position_list), (1, 1));
            assert_eq!(served.two_input_ids.len(), 3 * 32, "the second list's ids are served");
            // The node's own function over the served ids (non-empty second list) gives the header's body root.
            let fixed = |b: &[u8]| -> Vec<tari_common_types::types::FixedHash> { b.chunks(32).map(|c| tari_common_types::types::FixedHash::from(<[u8; 32]>::try_from(c).unwrap())).collect() };
            let coinbase = CoinbaseOutput::from_slices(&served.coinbase[..32], &served.coinbase[32..]).unwrap();
            let root = body_root_from_ids(NET, 0, Some(&coinbase), &fixed(&served.payment_ids), &[], &[], &[], &[], &[], &fixed(&served.two_input_ids)).unwrap();
            assert_eq!(root, block2.header.body_root);
            let theirs = Evidence {
                block_hash: served.block_hash,
                header: served.header.clone(),
                payment_ids: served.payment_ids.clone(),
                two_input_ids: served.two_input_ids.clone(),
                coinbase: served.coinbase.clone(),
                list_roots: served.list_roots.clone(),
                position: served.position,
                listed: Listed::TwoInput,
            };
            let checked = we::check(&theirs, &two_wires[1], NET.as_byte()).expect("the wallet accepts the node's two-input evidence");
            assert!(checked.payment_placed && checked.body_root_matches_header && checked.block_hash_matches_header);
            // Negative controls: another two-input payment, the wrong list, a moved position.
            assert!(we::check(&theirs, &two_wires[2], NET.as_byte()).is_err());
            let mut wrong_list = theirs.clone();
            wrong_list.listed = Listed::OneInput;
            assert!(we::check(&wrong_list, &two_wires[1], NET.as_byte()).is_err());
            let mut moved = theirs;
            moved.position = 2;
            assert!(we::check(&moved, &two_wires[1], NET.as_byte()).is_err());
        }
    }

    /// ⭐ **Story 17.21: the evidence of a VERSION-1 block** (the test-only seventh list). `evidence_of_block` recomputes the root under the header's version's set, so a block
    /// whose root folds seven lists is served; one whose seventh list was altered (or a version-0 header over the same body) is not. A version-0 block's evidence is unchanged.
    #[cfg(feature = "test-list7")]
    #[test]
    fn story_17_21_evidence_of_a_version_one_block_folds_the_seventh_root() {
        use tari_core::blocks::agc_block::{AgcBlockBody, AgcBlockHeader, TestSeventhItem};
        use tari_transaction_components::tari_proof_of_work::{PowAlgorithm, ProofOfWork};
        let make = |version: u16, items: Vec<TestSeventhItem>| {
            let body = AgcBlockBody {
                coinbase: Some(CoinbaseOutput::new([5; 32], [6; 32]).unwrap()),
                payments: (1..=2).map(evidence_payment).collect(),
                test_seventh: items,
                ..Default::default()
            };
            let header = AgcBlockHeader {
                version,
                height: 5,
                prev_hash: Default::default(),
                timestamp: 1.into(),
                note_root: [0; 32],
                body_root: body.body_root_for_network(NET, version).unwrap(),
                pow: ProofOfWork::new(PowAlgorithm::RandomXM),
                nonce: 3,
            };
            let hb = borsh::to_vec(&header).unwrap();
            (AgcBlock::new(header, body), hb)
        };
        for items in [vec![], vec![TestSeventhItem { tag: 7, data: [7; 32] }]] {
            let (block, hb) = make(1, items.clone());
            let served = evidence_of_block(NET, hb.clone(), &block, &[]).expect("a version-1 block serves evidence");
            assert_eq!(served.block_hash, *block.header.hash_for_network(NET));
            assert_eq!(served.payment_ids.len(), 2 * 32);
            // The same body under a version-0 header has another root: its evidence is a different, still self-consistent, block.
            let mut as_v0 = block.clone();
            as_v0.header.version = 0;
            assert!(evidence_of_block(NET, hb, &as_v0, &[]).is_none(), "a header whose version does not match its stored root is not served");
        }
        let (v0, hb0) = make(0, vec![]);
        assert!(evidence_of_block(NET, hb0, &v0, &[]).is_some(), "version 0 is unchanged");
    }

    // ---- Story 21.8: the record readers ----------------------------------------------------------------------------------------

    /// A record holding the given payments' statements, as pruning keeps them. Its `body_root` is not read by `spent_by_record`.
    fn record_of(one: &[&[u8]], two: &[&[u8]]) -> PrunedBlock {
        use tari_core::blocks::agc_block::pruned::{PrunedHeader, PrunedPayment, PrunedTwoInput};
        let (block, _) = evidence_block(vec![]);
        PrunedBlock {
            header: PrunedHeader::from_header(NET, &block.header),
            coinbase: block.body.coinbase.clone(),
            payments: one
                .iter()
                .map(|w| {
                    let (statement, proof) = w.split_at(w.len() - PROOF_LEN);
                    PrunedPayment { proof_digest: proof_digest(proof), statement: statement.to_vec() }
                })
                .collect(),
            lists: Default::default(),
            two_input: two
                .iter()
                .map(|w| {
                    let (statement, proof) = w.split_at(w.len() - PROOF_LEN);
                    PrunedTwoInput { proof_digest: proof_digest(proof), statement: statement.to_vec() }
                })
                .collect(),
        }
    }

    /// A coin that went out as the SECOND input of a two-input payment lost to it, whatever shape the asking payment has; a nullifier the record
    /// does not hold, and bytes of neither payment length, are `Unknown` and never `Other`.
    #[test]
    fn story_21_8_a_record_answers_for_both_nullifier_slots_and_only_for_a_whole_payment() {
        // Story 24.7a P4: built here (stand-in proofs: the record never verifies one) instead of read from the old 778 B / 822 B fixtures.
        let one_tx = evidence_payment(1);
        let two_tx = {
            use tari_core::validation::payment::TwoInputPayment;
            TwoInputPayment {
                root: [1; 32],
                nf_a: [2; 32],
                nf_b: [3; 32],
                out0: [3; 32],
                out1: [4; 32],
                epoch: 3,
                city_a: 5,
                owed_a: 7,
                city_b: 5,
                owed_b: 8,
                fee: 100,
                carried: one_tx.carried.clone(),
                proof: vec![9; PROOF_LEN],
            }
        };
        let (one_bytes, two_bytes) = (one_tx.to_wire_bytes().unwrap(), two_tx.to_wire_bytes().unwrap());
        let (one, two): (&[u8], &[u8]) = (&one_bytes, &two_bytes);
        let at = |w: &[u8], from: usize| -> [u8; 32] { w[from..from + 32].try_into().unwrap() };
        let (second_slot, ones) = (at(two, 64), at(one, 32));
        let record = record_of(&[], &[two]);
        assert_eq!(spent_by_record(&record, two, &at(two, 32)), tari_rpc::AgcSpentBy::This);
        // A one-input payment of the coin in the second slot.
        let mut loser = one.to_vec();
        loser[32..64].copy_from_slice(&second_slot);
        assert_eq!(spent_by_record(&record, &loser, &second_slot), tari_rpc::AgcSpentBy::Other);
        assert_eq!(spent_by_record(&record, one, &ones), tari_rpc::AgcSpentBy::Unknown, "this block did not spend that coin");
        let record = record_of(&[one], &[]);
        assert_eq!(spent_by_record(&record, one, &ones), tari_rpc::AgcSpentBy::This);
        for bytes in [one[..one.len() - 1].to_vec(), [one, &[0u8]].concat()] {
            assert_eq!(spent_by_record(&record, &bytes, &ones), tari_rpc::AgcSpentBy::Unknown, "{} B", bytes.len());
        }
    }

    /// The five list roots from a record are the ones from the whole block, with a different item in each of four lists (the term list is empty),
    /// so a list hashed under another's label shows.
    #[test]
    fn story_21_8_a_records_list_roots_are_the_whole_blocks_when_the_block_carries_items() {
        use tari_core::blocks::agc_block::{decode_lists_prefix, pruned::PrunedHeader};
        // One item of all zero bytes (a release for the stage list: tag 1) in the list at `which`: the length is the one that decodes exactly.
        let item = |which: usize| -> Vec<u8> {
            (1..20_000)
                .find_map(|len| {
                    let mut item = vec![0u8; len];
                    if which == 1 {
                        item[0] = 1;
                    }
                    let mut bytes = Vec::new();
                    for list in 0..5 {
                        bytes.extend_from_slice(&u32::from(list == which).to_le_bytes());
                        if list == which {
                            bytes.extend_from_slice(&item);
                        }
                    }
                    matches!(decode_lists_prefix(&bytes), Ok((_, rest)) if rest.is_empty()).then_some(item)
                })
                .unwrap_or_else(|| panic!("no item of list {which} decodes from zeros"))
        };
        let mut bytes = Vec::new();
        for which in 0..4 {
            bytes.extend_from_slice(&1u32.to_le_bytes());
            bytes.extend_from_slice(&item(which));
        }
        bytes.extend_from_slice(&0u32.to_le_bytes());
        let (lists, rest) = decode_lists_prefix(&bytes).unwrap();
        assert!(rest.is_empty());
        let (mut block, _) = evidence_block(vec![]);
        block.body.awards = lists.0.clone();
        block.body.stage_actions = lists.1.clone();
        block.body.cancels = lists.2.clone();
        block.body.foundation_payments = lists.3.clone();
        block.header.body_root = block.body.body_root_for_network(NET, 0).unwrap();
        let header_bytes = borsh::to_vec(&block.header).unwrap();
        let whole = evidence_of_block(NET, header_bytes, &block, &[]).expect("a consistent block");
        let record = PrunedBlock {
            header: PrunedHeader::from_header(NET, &block.header),
            coinbase: block.body.coinbase.clone(),
            payments: vec![],
            lists,
            two_input: vec![],
        };
        record.check_body_root(NET).expect("the record belongs to its header");
        let pruned = evidence_of_record(NET, &record, &[]).expect("evidence");
        assert_eq!(pruned.list_roots, whole.list_roots);
        assert_eq!((pruned.block_hash, pruned.coinbase), (whole.block_hash, whole.coinbase));
    }

    // ---- Story 19.11b (written; owed in the no-test window) ----

    fn started_host(dir: &tempfile::TempDir) -> Arc<dyn ChainModelDriver> {
        let host = ChainModelHost::start(NET, rules(), dir.path(), LMDBConfig::default(), tari_core::proof_of_work::randomx_factory::RandomXFactory::default()).unwrap();
        host.apply_genesis().expect("genesis");
        Arc::new(host)
    }

    /// Mine `n` blocks on `driver` through the handlers.
    async fn mine_blocks(driver: &Arc<dyn ChainModelDriver>, n: u64) {
        for k in 1..=n {
            let t = template(Some(driver.clone()), output(k as u8)).await.expect("a template").block.expect("block");
            submit(Some(driver.clone()), mine(t)).await.expect("applied");
        }
    }

    /// Each template field carries the node's own value, and the honest control equals what the node computes for the same block.
    #[test]
    fn story_19_11b_the_template_carries_the_nodes_own_target_hash_and_chain_id() {
        let dir = tempfile::tempdir().unwrap();
        let driver = started_host(&dir);
        run(async {
            let t = template(Some(driver.clone()), output(1)).await.expect("a template");
            let block = t.block.clone().expect("block");
            // The merge-mining hash: the value the node computes for this very block (the control), 32 bytes.
            assert_eq!(t.merge_mining_hash, merge_mining_hash_of(&block, NET).unwrap().to_vec());
            assert_eq!(t.merge_mining_hash.len(), 32);
            // The chain id: the aux-chain id the node's merge-mining check is given.
            let want = *tari_core::blocks::genesis_block::aux_chain_id(&rules().get_genesis_block());
            assert_eq!(t.chain_id, want.to_vec());
            // The target: named (never the 0 of an older node), and the same for the same tip.
            assert!(t.target_difficulty >= 1, "the template names its target");
            let again = template(Some(driver.clone()), output(2)).await.expect("a template");
            assert_eq!(again.target_difficulty, t.target_difficulty);
            // The target the template names is the one the node holds the block to: a block mined at it is applied.
            submit(Some(driver.clone()), mine(block)).await.expect("applied");
            let next = template(Some(driver.clone()), output(3)).await.expect("a template");
            assert_ne!(next.merge_mining_hash, t.merge_mining_hash, "a new tip, a new hash");
            assert!(next.target_difficulty >= 1);
        });
    }

    /// The tip signal: it reports the tip, moves when the tip moves and not otherwise, and is bounded by the status-read bound.
    #[test]
    fn story_19_11b_the_tip_signal_follows_the_tip_and_is_bounded() {
        static CALLS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        let dir = tempfile::tempdir().unwrap();
        let driver = started_host(&dir);
        run(async {
            let first = respond_tip_bounded(&CALLS, 1, Some(driver.clone())).await.expect("a tip");
            let again = respond_tip_bounded(&CALLS, 1, Some(driver.clone())).await.expect("a tip");
            assert_eq!((first.height, first.hash.clone()), (again.height, again.hash.clone()), "no block, no change");
            assert_eq!(first.height, 0);
            mine_blocks(&driver, 1).await;
            let moved = respond_tip_bounded(&CALLS, 1, Some(driver.clone())).await.expect("a tip");
            let tip = driver.tip().unwrap().unwrap();
            assert_eq!((moved.height, moved.hash.clone()), (1, tip.hash.to_vec()));
            assert_ne!(moved.hash, first.hash, "the tip moved: the signal changed");
            // Bounded: with the only permit held, a call is refused at once and retryably; with it back, the call is served.
            let held = CALLS.try_acquire().unwrap();
            assert_eq!(respond_tip_bounded(&CALLS, 1, Some(driver.clone())).await.unwrap_err().code(), tonic::Code::ResourceExhausted);
            drop(held);
            respond_tip_bounded(&CALLS, 1, Some(driver.clone())).await.expect("the permit came back");
            assert_eq!(respond_tip_bounded(&CALLS, 1, None).await.unwrap_err().code(), tonic::Code::Unimplemented);
        });
    }

    /// Story 25.11: during a switch `GetAgcTip` answers the tip held before and says so, with no slot free; the read the merge-mining
    /// RPC uses keeps the bound and asks the model for its current tip.
    #[test]
    fn story_25_11_the_tip_call_answers_during_a_switch_and_merge_mining_still_waits() {
        static CALLS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        let driver: Arc<dyn ChainModelDriver> = Arc::new(Switching);
        run(async {
            let held = CALLS.try_acquire().unwrap();
            let told = respond_reported_tip_bounded(&CALLS, 1, Some(driver.clone())).await.expect("served");
            assert_eq!((told.height, told.hash, told.switching), (7, vec![7; 32], true));
            assert_eq!(respond_tip_bounded(&CALLS, 1, Some(driver.clone())).await.unwrap_err().code(), tonic::Code::ResourceExhausted);
            drop(held);
            let waited = respond_tip_bounded(&CALLS, 1, Some(driver.clone())).await.expect("a tip");
            assert_eq!((waited.height, waited.switching), (9, false));
        });
    }

    /// The estimate on a scripted window: work over span; under two blocks or a zero span, no estimate (0); never a division by zero; saturating.
    #[test]
    fn story_19_11b_the_hashrate_estimate_is_work_over_span_and_zero_without_a_window() {
        assert_eq!(hashrate_from(60, 6_000, 60), 100);
        assert_eq!(hashrate_from(2, 7, 2), 3, "integer division, floored");
        assert_eq!(hashrate_from(0, 1_000, 10), 0);
        assert_eq!(hashrate_from(1, 1_000, 10), 0, "one block is no window");
        assert_eq!(hashrate_from(60, 6_000, 0), 0, "a zero span never divides");
        assert_eq!(hashrate_from(60, u128::MAX, 1), u64::MAX, "saturates");
    }

    /// The estimate from a real chain: 0 on a short one, and on a longer one exactly the work difference over the timestamp span the node itself holds,
    /// and it never panics on a span of 0 (blocks mined in one second).
    #[test]
    fn story_19_11b_the_hashrate_estimate_reads_the_chain_and_is_zero_on_a_short_one() {
        let dir = tempfile::tempdir().unwrap();
        let driver = started_host(&dir);
        run(async {
            assert_eq!(estimate_hashrate(driver.as_ref()), 0, "genesis only");
            mine_blocks(&driver, 1).await;
            assert_eq!(estimate_hashrate(driver.as_ref()), 0, "one block above genesis is no window");
            mine_blocks(&driver, 3).await;
            let tip = driver.tip().unwrap().unwrap();
            assert_eq!(tip.height, 4);
            // Genesis is never served, so the window starts at block 1.
            let work = driver.work_at(4).unwrap().unwrap() - driver.work_at(1).unwrap().unwrap();
            let span = timestamp_at(driver.as_ref(), 4).unwrap().saturating_sub(timestamp_at(driver.as_ref(), 1).unwrap());
            assert_eq!(estimate_hashrate(driver.as_ref()), hashrate_from(3, work, span));
            // Through the status route's own path as well.
            assert_eq!(hashrate_estimate(Some(driver.clone())).await, hashrate_from(3, work, span));
            assert_eq!(hashrate_estimate(None).await, 0);
        });
    }
}
