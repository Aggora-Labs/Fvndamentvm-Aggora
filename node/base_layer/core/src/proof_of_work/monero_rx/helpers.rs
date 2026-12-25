//  Copyright 2021, The Tari Project
//
//  Redistribution and use in source and binary forms, with or without modification, are permitted provided that the
//  following conditions are met:
//
//  1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following
//  disclaimer.
//
//  2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the
//  following disclaimer in the documentation and/or other materials provided with the distribution.
//
//  3. Neither the name of the copyright holder nor the names of its contributors may be used to endorse or promote
//  products derived from this software without specific prior written permission.
//
//  THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES,
//  INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
//  DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
//  SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
//  SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY,
//  WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE
//  USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
use std::{iter, sync::Mutex};

use log::*;
use monero::{
    VarInt,
    blockdata::transaction::{ExtraField, RawExtraField, SubField},
    consensus,
    consensus::Encodable,
    cryptonote::hash::Hashable,
};
use primitive_types::U256;
use sha2::{Digest, Sha256};
use tari_common_types::types::FixedHash;
#[cfg(test)]
use tari_node_components::blocks::BlockHeader;
use tari_transaction_components::{
    consensus::{PowVariant, consensus_constants::MAX_MONERO_COINBASE_PREFIX_SIZE},
    tari_proof_of_work::Difficulty,
};
use tari_utilities::hex::HexError;

use super::{
    error::MergeMineError,
    fixed_array::FixedByteArray,
    merkle_tree::{create_merkle_proof, expected_branch_len, tree_hash},
    pow_data::{CoinbasePrefix, CoinbasePrefixMode, CoinbaseTxPrefix, MoneroPowData},
};
use crate::{
    blocks::HeaderFields,
    common::AuxChainHashes,
    consensus::BaseNodeConsensusManager,
    proof_of_work::{
        monero_rx::merkle_tree_parameters::MerkleTreeParameters,
        randomx_factory::{RandomXFactory, RandomXVMInstance},
    },
};

pub const LOG_TARGET: &str = "c::pow::monero_rx";

/// Story 19.2c (D-905 question 4, item 4): the largest Monero block `major_version` this release knows. NODE POLICY, never
/// a verdict: it is not a consensus constant, not in the register and not in the genesis manifest; it only decides
/// whether the operator is warned. 16 is Monero's major version since its last released hard fork (v0.18, 2022), read
/// from the real Monero block template in `tests/data/story_19_12/monero_template.json` (its blob opens `0x10 0x10`);
/// the older fixtures of this module read 12 and 14.
pub const MONERO_MAJOR_VERSION_KNOWN_MAX: u64 = 16;

/// How many distinct unknown Monero versions a process remembers (and so warns about): a hostile peer can neither spam
/// the log nor grow the set. A value past the bound is neither logged nor remembered.
const UNKNOWN_MONERO_VERSIONS_REMEMBERED: usize = 8;

/// The distinct unknown Monero versions this process has already warned about (Story 19.2c).
static UNKNOWN_MONERO_VERSIONS_SEEN: Mutex<Vec<u64>> = Mutex::new(Vec::new());

/// Story 19.2c (D-905 question 4, item 4): warns the operator, once per distinct version per process (at most
/// [`UNKNOWN_MONERO_VERSIONS_REMEMBERED`] of them), that a header whose cheap merge-mining checks have PASSED carries a
/// Monero `major_version` above [`MONERO_MAJOR_VERSION_KNOWN_MAX`]. Node policy, no verdict: it refuses nothing.
/// Returns whether it logged. Story 19.9 (DW-2292): called only once a header's RandomX work has CLEARED its target
/// (`AgcChainState::verify_pow_once`, after `check_achieved_difficulty`), so a header that fails the cheap checks, one
/// refused for its version, one refused by the seed budget and one whose work misses the target all warn nothing:
/// filling the set costs real work.
pub fn note_unknown_monero_version(major_version: u64) -> bool {
    if major_version <= MONERO_MAJOR_VERSION_KNOWN_MAX {
        return false;
    }
    let mut seen = UNKNOWN_MONERO_VERSIONS_SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if seen.contains(&major_version) || seen.len() >= UNKNOWN_MONERO_VERSIONS_REMEMBERED {
        return false;
    }
    seen.push(major_version);
    warn!(
        target: LOG_TARGET,
        "A merge-mined header carries Monero major_version {major_version}, above {MONERO_MAJOR_VERSION_KNOWN_MAX}, the \
         largest this AGC release knows. Its work is still judged as usual; but merge mining may stop if this Monero \
         upgrade changes the proof of work or the formats. Look for a new AGC release."
    );
    true
}

/// Tests only (Story 19.2c): forget every unknown Monero version warned about, so a test can count.
#[cfg(test)]
pub(crate) fn reset_unknown_monero_versions_for_test() {
    UNKNOWN_MONERO_VERSIONS_SEEN.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// Tests only (Story 19.2c): the unknown Monero versions warned about so far.
#[cfg(test)]
pub(crate) fn unknown_monero_versions_for_test() -> Vec<u64> {
    UNKNOWN_MONERO_VERSIONS_SEEN.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Story 19.2c (D-905 question 4, items 1 to 3): the ONE place that judges a Monero header's `major_version`.
///
/// The entry is the one for the header's OWN AGC height (`header_height`), never a caller's `rules_height`: a caller
/// (the gossip gate) may name the height the other rules are read from, and must not be able to name a verifier.
/// - The entry names no number (`randomx_v2_first_major_version() == None`, every shipped entry): no header is refused
///   for its `major_version`, whatever it is. Its work is judged under the variant the entry schedules (RandomX v1), and
///   work that is not that work fails as bad work.
/// - The entry names `Some(n)`: the header names RandomX v2 if `major_version >= n`, else v1. If that is not the
///   scheduled variant (either way) it is refused by name, [`MergeMineError::MoneroVersionRefused`], NEVER a ban.
///
/// Made FIRST (D-912): [`MoneroPowData::from_header_at_rules_height`] calls it right after the Monero header is parsed
/// and before the coinbase prefix is decoded, so a header of a new Monero version whose coinbase format changed is refused
/// softly, never banned by a check written for the old format; and so before any seed budget or RandomX machine.
pub fn check_monero_major_version(
    data: &MoneroPowData,
    consensus: &BaseNodeConsensusManager,
    header_height: u64,
) -> Result<(), MergeMineError> {
    let entry = consensus.consensus_constants(header_height);
    let Some(first_v2) = entry.randomx_v2_first_major_version() else {
        return Ok(());
    };
    let major_version = data.header.major_version.0;
    let named = if major_version >= first_v2 {
        PowVariant::RandomXv2
    } else {
        PowVariant::RandomXv1
    };
    let scheduled = entry.pow_variant();
    if named != scheduled {
        return Err(MergeMineError::MoneroVersionRefused {
            major_version,
            first_v2,
            scheduled: scheduled.name(),
        });
    }
    Ok(())
}

///  Calculates the achieved Monero difficulty for the `BlockHeader`. An error is returned if the BlockHeader does not
/// contain valid Monero PoW data.
pub fn monero_randomx_difficulty<H: HeaderFields + ?Sized>(
    header: &H,
    randomx_factory: &RandomXFactory,
    genesis_block_hash: &FixedHash,
    consensus: &BaseNodeConsensusManager,
) -> Result<Difficulty, MergeMineError> {
    monero_randomx_difficulty_at_rules_height(header, randomx_factory, genesis_block_hash, consensus, header.height())
}

/// As [`monero_randomx_difficulty`], but selects the consensus rules from `rules_height` instead of from the
/// header's own (possibly unverified) `height` field. See [`verify_header_at_rules_height`].
pub fn monero_randomx_difficulty_at_rules_height<H: HeaderFields + ?Sized>(
    header: &H,
    randomx_factory: &RandomXFactory,
    genesis_block_hash: &FixedHash,
    consensus: &BaseNodeConsensusManager,
    rules_height: u64,
) -> Result<Difficulty, MergeMineError> {
    let monero_pow_data = verify_header_at_rules_height(header, genesis_block_hash, consensus, rules_height)?;
    trace!(target: LOG_TARGET, "Valid Monero data: {monero_pow_data}");
    let blockhashing_blob = monero_pow_data.to_blockhashing_blob();
    // Story 12.10 (M-3): the variant is the one the constants vector schedules for the header's OWN height, never the
    // caller's `rules_height`: a caller (the gossip gate) can name the height the other rules are read from, and it
    // must not be able to name a verifier. Story 19.2c (D-905): whether the Monero header's `major_version` agrees with
    // it was judged, once, by `check_monero_major_version`, inside the parse `verify_header_at_rules_height` made above.
    let scheduled = consensus.consensus_constants(header.height()).pow_variant();
    let vm = match scheduled {
        PowVariant::RandomXv1 => {
            randomx_factory.create_for_variant(scheduled, monero_pow_data.randomx_key(), None, None)?
        },
        PowVariant::RandomXv2 => return Err(MergeMineError::UnsupportedPowVariant(scheduled.name().to_string())),
    };
    get_random_x_difficulty(&blockhashing_blob, &vm).map(|(diff, _)| diff)
}

/// Calculate the RandomX mining hash using the virtual machine together with the achieved difficulty
pub(super) fn get_random_x_difficulty(input: &[u8], vm: &RandomXVMInstance) -> Result<(Difficulty, Vec<u8>), MergeMineError> {
    let hash = vm.calculate_hash(input)?;
    debug!(target: LOG_TARGET, "RandomX Hash: {hash:?}");
    let difficulty = Difficulty::little_endian_difficulty(&hash)?;
    Ok((difficulty, hash))
}

// Parsing an extra field from bytes will always return an extra field with sub-fields that could be read, even if it
// does not represent the original extra field. As per Monero consensus rules, an error here will not represent a
// failure to deserialize a block, so no need to error here.
/// Story 18.12 (DR-14): `monero`'s `Vec<T>::consensus_decode` runs `Vec::with_capacity(len)` on a length the SENDER chose (a VarInt of up to
/// five bytes), so a short extra field claiming `Nonce` of 32 MiB reserves 32 MiB before a single byte is read, before any proof of work.
/// This is `ExtraField::try_parse` with exactly the same cursor movement and the same accept/refuse result, except that the three
/// variable-length sub-fields (Nonce 0x02, AdditionalPublicKey 0x04, MysteriousMinerGate 0xde) are read WITHOUT reserving: the vector grows
/// only as real bytes are read, so what is reserved is bounded by the field's real length. Node policy: no validity rule moves.
pub(crate) fn try_parse_extra_bounded(raw: &RawExtraField) -> Result<ExtraField, ExtraField> {
    try_parse_extra_bounded_counting(raw).0
}

/// [`try_parse_extra_bounded`] and the largest single vector CAPACITY (elements) it ever held (for the tests: bounded by twice the bytes present, plus the vector's minimum of 8).
pub(crate) fn try_parse_extra_bounded_counting(raw: &RawExtraField) -> (Result<ExtraField, ExtraField>, usize) {
    use std::io::Cursor;

    use monero::consensus::{Decodable, encode};
    fn grown<T: Decodable>(r: &mut Cursor<&[u8]>, peak: &mut usize) -> Result<Vec<T>, encode::Error> {
        let len = usize::try_from(*VarInt::consensus_decode(r)?)
            .map_err(|_| encode::Error::ParseFailed("VarInt overflows usize"))?;
        // The same ceiling the crate applies (32 MiB of elements): the same refusal, at the same cursor position.
        if std::mem::size_of::<T>().saturating_mul(len) > encode::MAX_VEC_MEM_ALLOC_SIZE {
            return Err(encode::Error::ParseFailed("consensus_decode for Vec<T>: length exceeds maximum allocatable bytes"));
        }
        let mut ret = Vec::new();
        for _ in 0..len {
            ret.push(T::consensus_decode(r)?);
            // Track CAPACITY, not length: a `with_capacity(len)` regression would show here (Vec growth is at most 2x the pushed count, min 8).
            *peak = (*peak).max(ret.capacity());
        }
        Ok(ret)
    }
    let bytes = &raw.0[..];
    let mut cur = Cursor::new(bytes);
    let mut fields: Vec<SubField> = vec![];
    let mut err = false;
    let mut peak = 0usize;
    while cur.position() < bytes.len() as u64 {
        let at = cur.position();
        let tag = bytes[at as usize];
        let field: Result<SubField, encode::Error> = match tag {
            0x2 | 0x4 | 0xde => {
                cur.set_position(at + 1);
                match tag {
                    0x2 => grown::<u8>(&mut cur, &mut peak).map(SubField::Nonce),
                    0x4 => grown::<monero::PublicKey>(&mut cur, &mut peak).map(SubField::AdditionalPublickKey),
                    _ => grown::<u8>(&mut cur, &mut peak).map(SubField::MysteriousMinerGate),
                }
            },
            _ => SubField::consensus_decode(&mut cur),
        };
        match field {
            Ok(f) => fields.push(f),
            Err(_) => err = true,
        }
    }
    (if err { Err(ExtraField(fields)) } else { Ok(ExtraField(fields)) }, peak)
}

fn parse_extra_field_truncate_on_error(raw_extra_field: &RawExtraField) -> ExtraField {
    match try_parse_extra_bounded(raw_extra_field) {
        Ok(val) => val,
        Err(val) => {
            warn!(
                target: LOG_TARGET,
                "Some sub-fields could not be parsed successfully from the Monero coinbase extra field and will be \
                excluded"
            );
            val
        },
    }
}

/// Validates the monero data contained in the given header, making these assetions:
/// 1. The MoneroPowData is well-formed (i.e. can be deserialized)
/// 1. The header's merge mining hash is included in the coinbase extra field
/// 1. The merkle proof and coinbase hash produce a matching merkle root
///
/// If these assertions pass, a valid `MoneroPowData` instance is returned
pub fn verify_header<H: HeaderFields + ?Sized>(
    header: &H,
    genesis_block_hash: &FixedHash,
    consensus: &BaseNodeConsensusManager,
) -> Result<MoneroPowData, MergeMineError> {
    verify_header_at_rules_height(header, genesis_block_hash, consensus, header.height())
}

/// As [`verify_header`], but selects the consensus rules from `rules_height` rather than from `header.height`.
///
/// Consensus validation always passes `header.height`, because a header being validated is already linked to a
/// parent and its height is therefore a fact. The gossip pre-validation gate cannot: it is looking at an
/// unlinked header whose `height` is whatever the announcing peer wrote, and picking the rule set from that lets
/// the peer pick its own rules. That caller passes a height it can corroborate instead.
pub fn verify_header_at_rules_height<H: HeaderFields + ?Sized>(
    header: &H,
    genesis_block_hash: &FixedHash,
    consensus: &BaseNodeConsensusManager,
    rules_height: u64,
) -> Result<MoneroPowData, MergeMineError> {
    let monero_data = MoneroPowData::from_header_at_rules_height(header, consensus, rules_height)?;
    let expected_merge_mining_hash = header.merge_mining_hash();
    let extra_field = try_parse_extra_bounded(&monero_data.coinbase_tx_extra);
    let extra_field = extra_field.unwrap_or_else(|ex_field| {
        trace!(target: LOG_TARGET, "Error deserializing, Monero extra field");
        ex_field
    });
    debug!(target: LOG_TARGET, "Extra field: {extra_field:?}");
    // Check that the Tari MM hash is found in the Monero coinbase transaction
    // and that only 1 Tari header is found

    // Story 19.9 (D-834): the aux-chain check is the same at every height of every AGC network: the depth binding and
    // the strict decoding of the merge mining parameters always apply (the three GHSA-3qmx-q9pv-f3m4 flags are true on
    // every entry, `story_19_9_the_three_flags_are_true_on_every_entry_of_every_network`). Tari's pre-fork branches
    // and its shadow check were unreachable here and are deleted.
    // The outcome of the *single* permitted merge mining tag, or `None` if the coinbase carried no tag at all.
    // Keeping the reason instead of collapsing it to a bool is what makes a rejection diagnosable: every failure
    // below used to be reported to the operator, and to the peer ban, as "Expected merge mining tag was not
    // found", which was actively false whenever a tag *was* found and simply did not check out.
    let mut aux_chain_outcome: Option<Result<(), MergeMineError>> = None;
    let mut already_seen_mmfield = false;
    for item in extra_field.0 {
        if let SubField::MergeMining(depth, merge_mining_hash) = item {
            if already_seen_mmfield {
                return Err(MergeMineError::ValidationError(
                    "More than one merge mining tag found in coinbase".to_string(),
                ));
            }
            already_seen_mmfield = true;
            aux_chain_outcome = Some(check_aux_chains(
                &monero_data,
                depth,
                &merge_mining_hash,
                &expected_merge_mining_hash,
                genesis_block_hash,
                header.height(),
            ));
        }
    }

    match aux_chain_outcome {
        Some(Ok(())) => {},
        Some(Err(err)) => return Err(err),
        None => {
            return Err(MergeMineError::ValidationError(
                "Expected merge mining tag was not found in Monero coinbase transaction".to_string(),
            ));
        },
    }

    if !monero_data.is_coinbase_valid_merkle_root() {
        return Err(MergeMineError::InvalidMerkleRoot);
    }

    // Story 19.9 (DW-2292): the unknown-version warning is NOT noted here any more. Here the work has not been compared
    // with the target, so a header with no work behind it could fill the warning set; the chain state notes the
    // version only after `check_achieved_difficulty` succeeds (`AgcChainState::verify_pow_once`).

    Ok(monero_data)
}

/// The leaf of the aux-chain merkle tree a chain with `aux_chain_id` occupies, in a tag that declares `number_of_chains`
/// chains and carries `aux_nonce`: `SHA256(id | nonce | "m") % N` (P2Pool's `docs/MERGE_MINING.MD`; 109 is `'m'`). The one
/// derivation, shared by the verifier below and by the position tests that hold AGC's id to the pools' (D-53 §3).
pub(crate) fn aux_hash_position(aux_chain_id: &FixedHash, aux_nonce: u32, number_of_chains: u8) -> u32 {
    U256::from_little_endian(
        &Sha256::new()
            .chain_update(aux_chain_id)
            .chain_update(aux_nonce.to_le_bytes())
            .chain_update((109_u8).to_le_bytes())
            .finalize(),
    )
    .low_u32() %
        u32::from(number_of_chains)
}

/// Checks that the aux-chain merkle proof in `monero_data` really binds this Tari header to the aux-chain merkle
/// root carried in the Monero coinbase's merge mining tag.
///
/// Returns `Ok(())` when it does, and a `MergeMineError::ValidationError` naming the actual reason when it does
/// not. The reason is the point: this used to return a bare `bool`, the detailed message built inside
/// `calculate_root_with_pos` was discarded, and `verify_header` reported *every* failure here as "Expected merge
/// mining tag was not found in Monero coinbase transaction" - a message that is false whenever a tag was found
/// and parsed, which is every path through this function. Operators saw nothing to act on and the peer ban reason
/// named the wrong fault.
///
/// The merge mining parameters are decoded strictly (GHSA-3qmx-q9pv-f3m4 item 3): a varint that is not the canonical
/// encoding of the parameters it decodes to is rejected, and that rejection is reported as
/// `MergeMineError::MerkleTreeParamsError` rather than as a `ValidationError`, because it is the one failure in this
/// function that must never ban the relaying peer. See the comment at the decode site. Story 19.9 (D-834): the depth
/// binding and the strict decoder are unconditional; Tari's pre-fork branches are deleted.
// Ristretto point/scalar arithmetic, not integer arithmetic: cannot overflow.
#[allow(clippy::arithmetic_side_effects)]
fn check_aux_chains(
    monero_data: &MoneroPowData,
    merge_mining_params: VarInt,
    aux_chain_merkle_root: &monero::Hash,
    tari_hash: &FixedHash,
    tari_genesis_block_hash: &FixedHash,
    height: u64,
) -> Result<(), MergeMineError> {
    let t_hash = monero::Hash::from_slice(tari_hash.as_slice());
    let proof = &monero_data.aux_chain_merkle_proof;
    let branch_len = proof.branch().len();
    let path_bitmap = proof.path();
    if merge_mining_params == VarInt(0) {
        // we interpret 0 as there is only 1 chain, tari.
        // A single chain is a zero-depth tree: the Tari hash *is* the root, so the branch must be empty. Taking
        // this shortcut with a non-empty branch would let the same Monero proof of work stand behind arbitrarily
        // many distinct Tari headers. The bitmap must be zero for the same reason `check_coinbase_path` requires
        // it of the coinbase proof: with an empty branch nothing ever reads it, so any bit set in it is free
        // block hash malleability.
        if t_hash == *aux_chain_merkle_root && branch_len == 0 && path_bitmap == 0 {
            return Ok(());
        }
    }
    let merkle_tree_params = match MerkleTreeParameters::from_varint(merge_mining_params) {
        Ok(params) => params,
        Err(e) => {
            // A decode failure is reported as its own error rather than folded into the generic validation failure
            // below. The tag *was* found; it decoded and was then rejected as non-canonical, and a message about the
            // proof or the tag being absent would send whoever is on call looking for the wrong thing. The height
            // lives in this log line and not in the error, because the error variant cannot carry it.
            warn!(
                target: LOG_TARGET,
                "Merge mining parameters in the Monero coinbase of the block at height {height} could not be decoded: \
                 {e}"
            );
            // Deliberately *not* a `ValidationError`: `get_ban_reason` maps `MerkleTreeParamsError` to `None`, which
            // is the judgement that merge mining parameter problems are not peer misbehaviour, and it is the right
            // one here. The relaying peer did not author this varint and cannot alter it - it is committed to by the
            // Monero proof of work - and it cannot know whether this node's parameter decoder agrees with its own.
            // AGC has no pre-fork height (Story 19.9 deleted Tari's lenient decoder), but the argument survives it:
            // a node of another build, or another chain's software relaying the same Monero work, may read the
            // parameters differently, and banning on that disagreement would turn it into an eclipse of whichever
            // side is the minority - and hand any observer a free remote probe for which decoder a node is running.
            return Err(e.into());
        },
    };
    let number_of_chains = merkle_tree_params.number_of_chains();
    if number_of_chains == 0 {
        let reason = format!(
            "Aux chain merkle proof rejected: the merge mining tag declares zero aux chains (tari hash {tari_hash}, \
             height {height}, branch length {branch_len}, path bitmap {path_bitmap:#010x})"
        );
        warn!(target: LOG_TARGET, "{reason}");
        return Err(MergeMineError::ValidationError(reason));
    }
    let hash_position = aux_hash_position(tari_genesis_block_hash, merkle_tree_params.aux_nonce(), number_of_chains);

    let expected_len = expected_branch_len(number_of_chains, hash_position);
    // Everything an operator needs to tell a forgery from a bug: all of it is either derived from the genesis
    // hash and the aux nonce, or read straight off the wire, so none of it can be misleading. Deliberately a
    // closure rather than a value: this runs for every merge mined header, and the overwhelming majority of them
    // are honest, so the accept path must not pay for a string it never uses.
    let context = || {
        format!(
            "tari hash {tari_hash}, height {height}, chains {number_of_chains}, aux nonce {}, expected position \
             {hash_position}, branch length {branch_len} (expected {expected_len}), path bitmap {path_bitmap:#010x}",
            merkle_tree_params.aux_nonce(),
        )
    };

    // Bind the proof's depth to the chain count *before* trusting the proof for anything. `hash_position` is
    // derived from the genesis hash and the aux nonce alone, so the expected branch length is known independently
    // of anything the miner supplied.
    if branch_len != expected_len {
        let reason = format!(
            "Aux chain merkle proof rejected: branch length does not match the chain count; {}",
            context()
        );
        warn!(target: LOG_TARGET, "{reason}");
        return Err(MergeMineError::ValidationError(reason));
    }

    let (merkle_root, pos) = match proof.calculate_root_with_pos(&t_hash, number_of_chains) {
        Ok(val) => val,
        Err(err) => {
            let reason = format!("Aux chain merkle proof rejected: {err}; {}", context());
            warn!(target: LOG_TARGET, "{reason}");
            return Err(MergeMineError::ValidationError(reason));
        },
    };
    if hash_position != pos {
        let reason = format!(
            "Aux chain merkle proof rejected: the path bitmap encodes leaf position {pos}, but this chain is assigned \
             position {hash_position}; {}",
            context()
        );
        warn!(target: LOG_TARGET, "{reason}");
        return Err(MergeMineError::ValidationError(reason));
    }

    if merkle_root != *aux_chain_merkle_root {
        let reason = format!(
            "Aux chain merkle proof rejected: the proof reconstructs root {merkle_root} but the merge mining tag \
             commits to {aux_chain_merkle_root}; {}",
            context()
        );
        warn!(target: LOG_TARGET, "{reason}");
        return Err(MergeMineError::ValidationError(reason));
    }

    Ok(())
}

/// Extracts the Monero block hash from the coinbase transaction's extra field
pub fn extract_aux_merkle_root_from_block(monero: &monero::Block) -> Result<Option<monero::Hash>, MergeMineError> {
    // When we extract the merge mining hash, we do not care if the extra field can be parsed without error.
    let extra_field = parse_extra_field_truncate_on_error(&monero.miner_tx.prefix.extra);

    // Only one merge mining tag is allowed
    let merge_mining_hashes: Vec<monero::Hash> = extra_field
        .0
        .iter()
        .filter_map(|item| {
            if let SubField::MergeMining(_depth, merge_mining_hash) = item {
                Some(*merge_mining_hash)
            } else {
                None
            }
        })
        .collect();
    if merge_mining_hashes.len() > 1 {
        return Err(MergeMineError::ValidationError(
            "More than one merge mining tag found in coinbase".to_string(),
        ));
    }

    if let Some(merge_mining_hash) = merge_mining_hashes.into_iter().next() {
        Ok(Some(merge_mining_hash))
    } else {
        Ok(None)
    }
}

/// Deserializes the given hex-encoded string into a Monero block
pub fn deserialize_monero_block_from_hex<T>(data: T) -> Result<monero::Block, MergeMineError>
where T: AsRef<[u8]> {
    let bytes = hex::decode(data).map_err(|_| HexError::HexConversionError {})?;
    let obj = consensus::deserialize::<monero::Block>(&bytes)
        .map_err(|e| MergeMineError::ValidationError(format!("blocktemplate blob invalid: {e}")))?;
    Ok(obj)
}

/// Serializes the given Monero block into a hex-encoded string
pub fn serialize_monero_block_to_hex(obj: &monero::Block) -> Result<String, MergeMineError> {
    let data = consensus::serialize::<monero::Block>(obj);
    let bytes = hex::encode(data);
    Ok(bytes)
}

/// Packages the consensus encoded coinbase transaction prefix into the wire format `mode` calls for.
///
/// GHSA-3qmx-q9pv-f3m4: in [`CoinbasePrefixMode::Derived`], the only format (Story 19.9 deleted Tari's legacy sponge
/// format), the bytes themselves travel, and the verifier derives the sponge from them.
fn coinbase_prefix_from(encoded_prefix: &[u8], mode: CoinbasePrefixMode) -> Result<CoinbasePrefix, MergeMineError> {
    match mode {
        CoinbasePrefixMode::Derived => {
            let prefix = CoinbaseTxPrefix::try_from(encoded_prefix.to_vec()).map_err(|_| {
                MergeMineError::CoinbasePrefixTooLarge {
                    size: encoded_prefix.len(),
                    max: MAX_MONERO_COINBASE_PREFIX_SIZE,
                }
            })?;
            Ok(CoinbasePrefix::Prefix(prefix))
        },
    }
}

/// Constructs the Monero PoW data from the given block and seed.
///
/// `coinbase_prefix_mode` must be the format the header this pow data is going into is at: on every AGC network that is
/// the coinbase prefix format (GHSA-3qmx-q9pv-f3m4) at every height. Use [`CoinbasePrefixMode::for_height`] to pick it.
pub fn construct_monero_data(
    block: monero::Block,
    seed: FixedByteArray,
    ordered_aux_chain_hashes: AuxChainHashes,
    tari_hash: FixedHash,
    coinbase_prefix_mode: CoinbasePrefixMode,
) -> Result<MoneroPowData, MergeMineError> {
    let hashes = create_ordered_transaction_hashes_from_block(&block);
    let root = tree_hash(&hashes)?;
    let hash = hashes.first().ok_or(MergeMineError::ValidationError(
        "No hashes for merkle proof".to_string(),
    ))?;
    let coinbase_merkle_proof = create_merkle_proof(&hashes, hash).ok_or_else(|| {
        MergeMineError::ValidationError(
            "create_merkle_proof returned None because the block had no coinbase (which is impossible because the \
             Block type does not allow that)"
                .to_string(),
        )
    })?;
    let coinbase = block.miner_tx.clone();

    let mut encoder_prefix = Vec::new();
    coinbase
        .prefix
        .version
        .consensus_encode(&mut encoder_prefix)
        .map_err(|e| MergeMineError::SerializeError(e.to_string()))?;
    coinbase
        .prefix
        .unlock_time
        .consensus_encode(&mut encoder_prefix)
        .map_err(|e| MergeMineError::SerializeError(e.to_string()))?;
    coinbase
        .prefix
        .inputs
        .consensus_encode(&mut encoder_prefix)
        .map_err(|e| MergeMineError::SerializeError(e.to_string()))?;
    coinbase
        .prefix
        .outputs
        .consensus_encode(&mut encoder_prefix)
        .map_err(|e| MergeMineError::SerializeError(e.to_string()))?;
    let coinbase_prefix = coinbase_prefix_from(&encoder_prefix, coinbase_prefix_mode)?;

    let t_hash = monero::Hash::from_slice(tari_hash.as_slice());
    let aux_chain_merkle_proof = create_merkle_proof(&ordered_aux_chain_hashes, &t_hash).ok_or_else(|| {
        MergeMineError::ValidationError(
            "create_merkle_proof returned None, could not find tari hash in ordered aux chain hashes".to_string(),
        )
    })?;
    // Story 19.6: a count the `u16` field cannot encode is refused by name, never truncated.
    let transaction_count = u16::try_from(hashes.len()).map_err(|_| {
        MergeMineError::SerializeError(format!(
            "The Monero block has {} transactions, more than the {} the proof of work's transaction count can encode",
            hashes.len(),
            u16::MAX
        ))
    })?;
    Ok(MoneroPowData {
        header: block.header,
        randomx_key: seed,
        transaction_count,
        merkle_root: root,
        coinbase_merkle_proof,
        coinbase_tx_extra: block.miner_tx.prefix.extra,
        coinbase_prefix,
        aux_chain_merkle_proof,
    })
}

/// Creates a hex encoded Monero blockhashing_blob that's used by the pow hash
pub fn create_blockhashing_blob_from_block(block: &monero::Block) -> Result<String, MergeMineError> {
    let tx_hashes = create_ordered_transaction_hashes_from_block(block);
    let root = tree_hash(&tx_hashes)?;
    let blob = create_block_hashing_blob(&block.header, &root, tx_hashes.len() as u64);
    Ok(hex::encode(blob))
}

/// Create a set of ordered transaction hashes from a Monero block
pub fn create_ordered_transaction_hashes_from_block(block: &monero::Block) -> Vec<monero::Hash> {
    iter::once(block.miner_tx.hash())
        .chain(block.tx_hashes.clone())
        .collect()
}

/// Inserts aux chain merkle root and info into a Monero block
pub fn insert_aux_chain_mr_and_info_into_block<T: AsRef<[u8]>>(
    block: &mut monero::Block,
    aux_chain_mr: T,
    aux_chain_count: u8,
    aux_nonce: u32,
) -> Result<(), MergeMineError> {
    if aux_chain_count == 0 {
        return Err(MergeMineError::ZeroAuxChains);
    }
    if aux_chain_mr.as_ref().len() != monero::Hash::len_bytes() {
        return Err(MergeMineError::HashingError(format!(
            "Expected source to be {} bytes, but it was {} bytes",
            monero::Hash::len_bytes(),
            aux_chain_mr.as_ref().len()
        )));
    }
    // When we insert the merge mining tag, we need to make sure that the extra field is valid.
    let mut extra_field = ExtraField::try_parse(&block.miner_tx.prefix.extra)
        .map_err(|_| MergeMineError::DeserializeError("Invalid extra field".to_string()))?;

    // Adding more than one merge mining tag is not allowed
    for item in &extra_field.0 {
        if let SubField::MergeMining(_, _) = item {
            return Err(MergeMineError::ValidationError(
                "More than one merge mining tag in coinbase not allowed".to_string(),
            ));
        }
    }

    // If `SubField::Padding(n)` with `n < 255` is the last sub field in the extra field, then appending a new field
    // will always fail deserialization (`ExtraField::try_parse`) - the new field cannot be parsed in that sequence.
    // To circumvent this, we create a new extra field by appending the original extra field to the merge mining field
    // instead.
    let hash = monero::Hash::from_slice(aux_chain_mr.as_ref());
    let encoded = if aux_chain_count == 1 {
        VarInt(0)
    } else {
        let mt_params = MerkleTreeParameters::new(aux_chain_count, aux_nonce)?;
        mt_params.to_varint()
    };
    extra_field.0.insert(0, SubField::MergeMining(encoded, hash));
    debug!(target: LOG_TARGET, "Inserted extra field: {extra_field:?}");

    block.miner_tx.prefix.extra = extra_field.into();

    // lets test the block to ensure its serializes correctly
    let blocktemplate_blob = serialize_monero_block_to_hex(block)?;
    let bytes = hex::decode(blocktemplate_blob).map_err(|_| HexError::HexConversionError {})?;
    let de_block = monero::consensus::deserialize::<monero::Block>(&bytes[..])
        .map_err(|_| MergeMineError::ValidationError("blocktemplate blob invalid".to_string()))?;
    if block != &de_block {
        return Err(MergeMineError::SerializeError(
            "Blocks dont match after serialization".to_string(),
        ));
    }
    Ok(())
}

/// Creates a hex encoded Monero blockhashing_blob
pub fn create_block_hashing_blob(
    header: &monero::BlockHeader,
    merkle_root: &monero::Hash,
    transaction_count: u64,
) -> Vec<u8> {
    let mut blockhashing_blob = consensus::serialize(header);
    blockhashing_blob.extend_from_slice(merkle_root.as_bytes());
    let mut count = consensus::serialize(&VarInt(transaction_count));
    blockhashing_blob.append(&mut count);
    blockhashing_blob
}

#[cfg(test)]
mod test {
    #![allow(clippy::indexing_slicing)]
    use std::{
        cmp::max,
        convert::{TryFrom, TryInto},
    };

    use borsh::{BorshDeserialize, BorshSerialize};
    use monero::{
        Hash,
        PublicKey,
        Transaction,
        TransactionPrefix,
        TxIn,
        TxOut,
        blockdata::transaction::TxOutTarget,
        consensus::deserialize,
        util::ringct::{RctSig, RctSigBase, RctType},
    };
    use tari_common::configuration::Network;
    use tari_test_utils::unpack_enum;
    use tari_transaction_components::{
        consensus::{ConsensusConstants, ConsensusConstantsBuilder},
        tari_proof_of_work::{PowAlgorithm, PowData, ProofOfWork},
    };
    use tari_utilities::{
        ByteArray,
        epoch_time::EpochTime,
        hex::{Hex, from_hex},
    };

    use tiny_keccak::{Hasher, Keccak};

    use super::*;
    use crate::proof_of_work::monero_rx::{
        merkle_tree::MerkleProof,
        merkle_tree_parameters::MerkleTreeParametersError,
    };

    /// Story 19.9 (D-834): a shipped network's own schedule. The three GHSA-3qmx-q9pv-f3m4 flags are true on every
    /// entry of every network, so there is no pre-fork schedule left to build (the two-entry `rules_with_ghsa_fork`
    /// fixture went with the branches it toggled).
    fn shipped_rules(network: Network) -> BaseNodeConsensusManager {
        BaseNodeConsensusManager::builder(network).build().expect("a shipped schedule builds")
    }

    // This tests checks the hash of monero-rs
    #[test]
    fn test_monero_rs_miner_tx_hash() {
        let tx = "f8ad7c58e6fce1792dd78d764ce88a11db0e3c3bb484d868ae05a7321fb6c6b0";

        let pk_extra = vec![
            179, 155, 220, 223, 213, 23, 81, 160, 95, 232, 87, 102, 151, 63, 70, 249, 139, 40, 110, 16, 51, 193, 175,
            208, 38, 120, 65, 191, 155, 139, 1, 4,
        ];
        let transaction = Transaction {
            prefix: TransactionPrefix {
                version: VarInt(2),
                unlock_time: VarInt(2143845),
                inputs: vec![TxIn::Gen {
                    height: VarInt(2143785),
                }],
                outputs: vec![TxOut {
                    amount: VarInt(1550800739964),
                    target: TxOutTarget::ToKey {
                        key: hex::decode("e2e19d8badb15e77c8e1f441cf6acd9bcde34a07cae82bbe5ff9629bf88e6e81")
                            .unwrap()
                            .as_slice()
                            .try_into()
                            .unwrap(),
                    },
                }],
                extra: ExtraField(vec![
                    SubField::TxPublicKey(PublicKey::from_slice(pk_extra.as_slice()).unwrap()),
                    SubField::Nonce(vec![196, 37, 4, 0, 27, 37, 187, 163, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
                ])
                .into(),
            },
            signatures: vec![],
            rct_signatures: RctSig {
                sig: Option::from(RctSigBase {
                    rct_type: RctType::Null,
                    txn_fee: Default::default(),
                    pseudo_outs: vec![],
                    ecdh_info: vec![],
                    out_pk: vec![],
                }),
                p: None,
            },
        };
        assert_eq!(
            tx.as_bytes().to_vec(),
            hex::encode(transaction.hash().0.to_vec()).as_bytes().to_vec()
        );
        let hex = hex::encode(consensus::serialize::<Transaction>(&transaction));
        deserialize::<Transaction>(&hex::decode(hex).unwrap()).unwrap();
    }

    // This tests checks the blockhashing blob of monero-rs
    #[test]
    fn test_monero_rs_block_serialize() {
        // block with only the miner tx and no other transactions
        let hex = "0c0c94debaf805beb3489c722a285c092a32e7c6893abfc7d069699c8326fc3445a749c5276b6200000000029b892201ffdf882201b699d4c8b1ec020223df524af2a2ef5f870adb6e1ceb03a475c39f8b9ef76aa50b46ddd2a18349402b012839bfa19b7524ec7488917714c216ca254b38ed0424ca65ae828a7c006aeaf10208f5316a7f6b99cca60000";
        // blockhashing blob for above block as accepted by monero
        let hex_blockhash_blob = "0c0c94debaf805beb3489c722a285c092a32e7c6893abfc7d069699c8326fc3445a749c5276b6200000000602d0d4710e2c2d38da0cce097accdf5dc18b1d34323880c1aae90ab8f6be6e201";
        let bytes = hex::decode(hex).unwrap();
        let block = deserialize::<monero::Block>(&bytes[..]).unwrap();
        let header = consensus::serialize::<monero::BlockHeader>(&block.header);
        let tx_count = 1 + block.tx_hashes.len() as u64;
        let mut count = consensus::serialize::<VarInt>(&VarInt(tx_count));
        #[allow(clippy::cast_possible_truncation)]
        let mut hashes = Vec::with_capacity(tx_count as usize);
        hashes.push(block.miner_tx.hash());
        for item in block.clone().tx_hashes {
            hashes.push(item);
        }
        let root = tree_hash(&hashes).unwrap();
        let mut encode2 = header;
        encode2.extend_from_slice(root.as_bytes());
        encode2.append(&mut count);
        assert_eq!(hex::encode(encode2), hex_blockhash_blob);
        let bytes2 = consensus::serialize::<monero::Block>(&block);
        assert_eq!(bytes, bytes2);
        let hex2 = hex::encode(bytes2);
        assert_eq!(hex, hex2);
    }

    #[test]
    fn test_monero_partial_hash() {
        let blocktemplate_blob = "0c0c8cd6a0fa057fe21d764e7abf004e975396a2160773b93712bf6118c3b4959ddd8ee0f76aad0000000002e1ea2701ffa5ea2701d5a299e2abb002028eb3066ced1b2cc82ea046f3716a48e9ae37144057d5fb48a97f941225a1957b2b0106225b7ec0a6544d8da39abe68d8bd82619b4a7c5bdae89c3783b256a8fa47820208f63aa86d2e857f070000".to_string();
        let bytes = hex::decode(blocktemplate_blob).unwrap();
        let mut block = deserialize::<monero::Block>(&bytes[..]).unwrap();
        let block_header = BlockHeader::new(0);
        let hash = block_header.merge_mining_hash();
        insert_aux_chain_mr_and_info_into_block(&mut block, hash, 1, 0).unwrap();

        let coinbase = block.miner_tx.clone();
        let extra = coinbase.prefix.extra;
        let mut keccak = Keccak::v256();
        let mut encoder_prefix = Vec::new();
        coinbase.prefix.version.consensus_encode(&mut encoder_prefix).unwrap();
        coinbase
            .prefix
            .unlock_time
            .consensus_encode(&mut encoder_prefix)
            .unwrap();
        coinbase.prefix.inputs.consensus_encode(&mut encoder_prefix).unwrap();
        coinbase.prefix.outputs.consensus_encode(&mut encoder_prefix).unwrap();
        keccak.update(&encoder_prefix);

        let mut finalised_prefix_keccak = keccak.clone();
        let mut encoder_extra_field = Vec::new();
        extra.consensus_encode(&mut encoder_extra_field).unwrap();
        finalised_prefix_keccak.update(&encoder_extra_field);
        let mut prefix_hash: [u8; 32] = [0; 32];
        finalised_prefix_keccak.finalize(&mut prefix_hash);

        let test_prefix_hash = block.miner_tx.prefix.hash();
        let test2 = monero::Hash::from_slice(&prefix_hash);
        assert_eq!(test_prefix_hash, test2);

        // let mut finalised_keccak = Keccak::v256();
        let rct_sig_base = RctSigBase {
            rct_type: RctType::Null,
            txn_fee: Default::default(),
            pseudo_outs: vec![],
            ecdh_info: vec![],
            out_pk: vec![],
        };
        let hashes = vec![test2, rct_sig_base.hash(), monero::Hash::null()];
        let encoder_final: Vec<u8> = hashes.into_iter().flat_map(|h| Vec::from(&h.to_bytes()[..])).collect();
        let coinbase = monero::Hash::new(encoder_final);
        let coinbase_hash = block.miner_tx.hash();
        assert_eq!(coinbase, coinbase_hash);
    }

    #[test]
    fn test_monero_data() {
        let blocktemplate_blob = "0c0c8cd6a0fa057fe21d764e7abf004e975396a2160773b93712bf6118c3b4959ddd8ee0f76aad0000000002e1ea2701ffa5ea2701d5a299e2abb002028eb3066ced1b2cc82ea046f3716a48e9ae37144057d5fb48a97f941225a1957b2b0106225b7ec0a6544d8da39abe68d8bd82619b4a7c5bdae89c3783b256a8fa47820208f63aa86d2e857f070000".to_string();
        let seed_hash = "9f02e032f9b15d2aded991e0f68cc3c3427270b568b782e55fbd269ead0bad97".to_string();
        let bytes = hex::decode(blocktemplate_blob).unwrap();
        let rules = BaseNodeConsensusManager::builder(Network::LocalNet).build().unwrap();
        let mut block = deserialize::<monero::Block>(&bytes[..]).unwrap();
        let mut block_header = BlockHeader {
            version: 0,
            height: 0,
            prev_hash: FixedHash::zero(),
            timestamp: EpochTime::now(),
            output_mr: FixedHash::zero(),
            block_output_mr: FixedHash::zero(),
            output_smt_size: 0,
            kernel_mr: FixedHash::zero(),
            kernel_mmr_size: 0,
            input_mr: FixedHash::zero(),
            total_kernel_offset: Default::default(),
            total_script_offset: Default::default(),
            nonce: 0,
            pow: ProofOfWork::default(),
        };
        let hash = block_header.merge_mining_hash();
        insert_aux_chain_mr_and_info_into_block(&mut block, hash, 1, 0).unwrap();
        let hashes = create_ordered_transaction_hashes_from_block(&block);
        assert_eq!(hashes.len(), block.tx_hashes.len() + 1);
        let root = tree_hash(&hashes).unwrap();
        let coinbase_merkle_proof = create_merkle_proof(&hashes, &hashes[0]).unwrap();
        let aux_hashes = vec![monero::Hash::from_slice(hash.as_ref())];
        let aux_chain_merkle_proof = create_merkle_proof(&aux_hashes, &aux_hashes[0]).unwrap();

        let coinbase = block.miner_tx.clone();
        let extra = coinbase.prefix.extra;
        let mut keccak = Keccak::v256();
        let mut encoder_prefix = Vec::new();
        coinbase.prefix.version.consensus_encode(&mut encoder_prefix).unwrap();
        coinbase
            .prefix
            .unlock_time
            .consensus_encode(&mut encoder_prefix)
            .unwrap();
        coinbase.prefix.inputs.consensus_encode(&mut encoder_prefix).unwrap();
        coinbase.prefix.outputs.consensus_encode(&mut encoder_prefix).unwrap();
        keccak.update(&encoder_prefix);

        let monero_data = MoneroPowData {
            header: block.header,
            randomx_key: FixedByteArray::from_canonical_bytes(&from_hex(&seed_hash).unwrap()).unwrap(),
            transaction_count: u16::try_from(hashes.len()).unwrap(),
            merkle_root: root,
            coinbase_merkle_proof,
            coinbase_prefix: CoinbasePrefix::Prefix(encoder_prefix.clone().try_into().unwrap()),
            coinbase_tx_extra: extra.clone(),
            aux_chain_merkle_proof,
        };
        let mut serialized = Vec::new();
        monero_data.serialize(&mut serialized).unwrap();
        let pow = ProofOfWork {
            pow_algo: PowAlgorithm::RandomXM,
            pow_data: PowData::try_from(serialized).unwrap(),
        };
        block_header.pow = pow;
        MoneroPowData::from_header(&block_header, &rules).unwrap();

        // lets test the hashesh
        let mut finalised_prefix_keccak = keccak.clone();
        let mut encoder_extra_field = Vec::new();
        extra.consensus_encode(&mut encoder_extra_field).unwrap();
        finalised_prefix_keccak.update(&encoder_extra_field);
        let mut prefix_hash: [u8; 32] = [0; 32];
        finalised_prefix_keccak.finalize(&mut prefix_hash);

        let test_prefix_hash = block.miner_tx.prefix.hash();
        let test2 = monero::Hash::from_slice(&prefix_hash);
        assert_eq!(test_prefix_hash, test2);

        // let mut finalised_keccak = Keccak::v256();
        let rct_sig_base = RctSigBase {
            rct_type: RctType::Null,
            txn_fee: Default::default(),
            pseudo_outs: vec![],
            ecdh_info: vec![],
            out_pk: vec![],
        };
        let hashes = vec![test2, rct_sig_base.hash(), monero::Hash::null()];
        let encoder_final: Vec<u8> = hashes.into_iter().flat_map(|h| Vec::from(&h.to_bytes()[..])).collect();
        let coinbase = monero::Hash::new(encoder_final);
        let coinbase_hash = block.miner_tx.hash();
        assert_eq!(coinbase, coinbase_hash);
    }

    /// Binding the aux-chain merkle proof's branch length to the chain count declared in the merge mining tag.
    ///
    /// Without the binding, `calculate_root` walks an attacker-chosen `branch.len()` levels while the position
    /// check derives its own depth from `number_of_chains`. Under the single-chain encoding the position check is
    /// vacuous, so one Monero proof of work can commit to a whole tree of distinct Tari headers at one height.
    mod aux_chain_depth_binding {
        use integer_encoding::VarIntWriter;

        use super::*;
        use crate::proof_of_work::monero_rx::merkle_tree::MerkleProof;

        /// The old MainNet activation height of the aux-chain depth binding. Story 19.9: there is no gate; the
        /// heights around it are sampled to show the binding holds at every height.
        const AUX_DEPTH_BINDING_ACTIVATION: u64 = 350_000;

        const BLOCKTEMPLATE_BLOB: &str = "0c0c8cd6a0fa057fe21d764e7abf004e975396a2160773b93712bf6118c3b4959ddd8ee0f76aad0000000002e1ea2701ffa5ea2701d5a299e2abb002028eb3066ced1b2cc82ea046f3716a48e9ae37144057d5fb48a97f941225a1957b2b0106225b7ec0a6544d8da39abe68d8bd82619b4a7c5bdae89c3783b256a8fa47820208f63aa86d2e857f070000";
        const SEED_HASH: &str = "9f02e032f9b15d2aded991e0f68cc3c3427270b568b782e55fbd269ead0bad97";

        /// `MoneroPowData` carrying the given aux-chain proof. `check_aux_chains` reads nothing else from it.
        fn pow_data_with(aux_chain_merkle_proof: MerkleProof) -> MoneroPowData {
            let coinbase: monero::Transaction = Default::default();
            let mut encoder_prefix = Vec::new();
            coinbase.prefix.version.consensus_encode(&mut encoder_prefix).unwrap();
            coinbase
                .prefix
                .unlock_time
                .consensus_encode(&mut encoder_prefix)
                .unwrap();
            coinbase.prefix.inputs.consensus_encode(&mut encoder_prefix).unwrap();
            coinbase.prefix.outputs.consensus_encode(&mut encoder_prefix).unwrap();

            MoneroPowData {
                header: Default::default(),
                randomx_key: FixedByteArray::default(),
                transaction_count: 1,
                merkle_root: Default::default(),
                coinbase_merkle_proof: MerkleProof::default(),
                // Fed straight to `check_aux_chains`, which never reads the coinbase prefix.
                coinbase_prefix: CoinbasePrefix::Prefix(encoder_prefix.try_into().unwrap()),
                coinbase_tx_extra: coinbase.prefix.extra,
                aux_chain_merkle_proof,
            }
        }

        /// A proof built the way one actually arrives - through Borsh - rather than through a constructor. That
        /// keeps the forgeries honest: each one is something a peer could really put on the wire.
        fn wire_proof(branch: &[monero::Hash], path_bitmap: u32) -> MerkleProof {
            let mut buf = Vec::new();
            buf.write_varint(branch.len()).unwrap();
            for hash in branch {
                buf.extend_from_slice(hash.as_bytes());
            }
            buf.write_varint(path_bitmap).unwrap();
            MerkleProof::deserialize(&mut buf.as_slice()).unwrap()
        }

        /// Mirrors the leaf position derivation in `check_aux_chains`. It depends only on the genesis hash and the
        /// aux nonce - never on the proof - which is what lets a verifier know the expected branch length before
        /// it trusts anything the miner supplied.
        fn derived_position(genesis: &FixedHash, aux_nonce: u32, number_of_chains: u8) -> u32 {
            U256::from_little_endian(
                &Sha256::new()
                    .chain_update(genesis)
                    .chain_update(aux_nonce.to_le_bytes())
                    .chain_update((109_u8).to_le_bytes())
                    .finalize(),
            )
            .low_u32()
            .checked_rem(u32::from(number_of_chains))
            .expect("number_of_chains is never zero here")
        }

        /// The vulnerability, and its fix: a tag declaring one aux chain, carrying a real proof into a four leaf
        /// tree. Every one of the four Tari headers validated against the same Monero root under Tari's pre-fork
        /// rules; Story 19.9 deleted that branch, so only the refusal is pinned.
        #[test]
        fn a_single_chain_tag_cannot_carry_a_tree_of_tari_headers() {
            let genesis = FixedHash::zero();
            let tari_hashes: Vec<FixedHash> = (0..4u8).map(|i| FixedHash::from([i; 32])).collect();
            let aux_hashes: Vec<monero::Hash> = tari_hashes
                .iter()
                .map(|h| monero::Hash::from_slice(h.as_slice()))
                .collect();
            let aux_root = tree_hash(&aux_hashes).unwrap();

            for (pos, tari_hash) in tari_hashes.iter().enumerate() {
                let proof = create_merkle_proof(&aux_hashes, &aux_hashes[pos]).unwrap();
                let monero_data = pow_data_with(proof);
                assert!(
                    check_aux_chains(&monero_data, VarInt(0), &aux_root, tari_hash, &genesis, 0).is_err(),
                    "header {pos} is still accepted under a single-chain tag"
                );
            }
        }

        /// The honest single-chain case: the Tari hash *is* the root and the branch is empty.
        #[test]
        fn an_honest_single_chain_proof_is_accepted() {
            let tari_hash = FixedHash::from([9u8; 32]);
            let aux = monero::Hash::from_slice(tari_hash.as_slice());
            let proof = create_merkle_proof(&[aux], &aux).unwrap();
            assert!(proof.branch().is_empty());
            assert!(check_aux_chains(&pow_data_with(proof), VarInt(0), &aux, &tari_hash, &FixedHash::zero(), 0).is_ok());
        }

        /// Every branch length except the honest one is rejected, at the honest leaf position, for a range of
        /// chain counts. The path bitmap is left honest so the derived position is unchanged and the length is the
        /// only thing that varies.
        #[test]
        fn wrong_branch_lengths_are_rejected_for_every_chain_count() {
            let genesis = FixedHash::from([3u8; 32]);
            let aux_nonce = 7u32;
            let tari_hash = FixedHash::from([42u8; 32]);
            let t_hash = monero::Hash::from_slice(tari_hash.as_slice());

            for n in [2u8, 3, 4, 5, 255] {
                let params = MerkleTreeParameters::new(n, aux_nonce).unwrap();
                let varint = params.to_varint();
                assert_eq!(
                    MerkleTreeParameters::from_varint(varint.clone()),
                    Ok(params.clone()),
                    "n={n} varint round trip"
                );

                // Distinct filler leaves that cannot collide with `t_hash`: byte 1 is 0xAA, which [42; 32] is not.
                let mut aux_hashes: Vec<monero::Hash> = (0..n)
                    .map(|i| {
                        let mut buf = [0xAAu8; 32];
                        buf[0] = i;
                        monero::Hash::from_slice(&buf)
                    })
                    .collect();
                // Put Tari at the position the protocol assigns it, as an honest miner would.
                let pos = derived_position(&genesis, aux_nonce, n);
                aux_hashes[usize::try_from(pos).unwrap()] = t_hash;
                let aux_root = tree_hash(&aux_hashes).unwrap();

                let honest = create_merkle_proof(&aux_hashes, &t_hash).unwrap();
                let honest_len = honest.branch().len();
                assert_eq!(honest_len, expected_branch_len(n, pos), "n={n}");

                // The honest proof is accepted: the binding rejects forgeries only.
                assert!(
                    check_aux_chains(&pow_data_with(honest.clone()), varint.clone(), &aux_root, &tari_hash, &genesis, 0)
                        .is_ok(),
                    "n={n} honest proof rejected"
                );

                for len in 0..(honest_len + 3).min(31) {
                    if len == honest_len {
                        continue;
                    }
                    let mut branch = honest.branch().to_vec();
                    branch.resize(len, monero::Hash::null());
                    let forged = wire_proof(&branch, honest.path());
                    assert!(
                        check_aux_chains(&pow_data_with(forged), varint.clone(), &aux_root, &tari_hash, &genesis, 0)
                            .is_err(),
                        "n={n}: branch of length {len} accepted, honest length is {honest_len}"
                    );
                }
            }
        }

        /// A full merge-mined block whose tag claims one aux chain while the proof reaches into a four leaf tree.
        /// Returns the header and the Tari merge mining hash it commits to.
        fn attack_block_at_height(rules: &BaseNodeConsensusManager, height: u64) -> BlockHeader {
            let bytes = hex::decode(BLOCKTEMPLATE_BLOB).unwrap();
            let mut block = deserialize::<monero::Block>(&bytes[..]).unwrap();
            let mut block_header = BlockHeader {
                version: 0,
                height,
                prev_hash: FixedHash::zero(),
                timestamp: EpochTime::now(),
                output_mr: FixedHash::zero(),
                block_output_mr: FixedHash::zero(),
                output_smt_size: 0,
                kernel_mr: FixedHash::zero(),
                kernel_mmr_size: 0,
                input_mr: FixedHash::zero(),
                total_kernel_offset: Default::default(),
                total_script_offset: Default::default(),
                nonce: 0,
                pow: ProofOfWork::default(),
            };
            let hash = block_header.merge_mining_hash();
            let t_hash = monero::Hash::from_slice(hash.as_ref());

            // Four candidate Tari headers under one aux root; ours is leaf 0.
            let mut aux_hashes = vec![t_hash];
            for i in 1..4u8 {
                aux_hashes.push(monero::Hash::from_slice(&[i; 32]));
            }
            let aux_root = tree_hash(&aux_hashes).unwrap();
            let aux_chain_merkle_proof = create_merkle_proof(&aux_hashes, &t_hash).unwrap();
            assert_eq!(aux_chain_merkle_proof.branch().len(), 2);

            // ...but the tag declares a single aux chain.
            insert_aux_chain_mr_and_info_into_block(&mut block, aux_root.as_bytes(), 1, 0).unwrap();

            // The coinbase changed, so the Monero side has to be recomputed after inserting the tag.
            let hashes = create_ordered_transaction_hashes_from_block(&block);
            let root = tree_hash(&hashes).unwrap();
            let coinbase_merkle_proof = create_merkle_proof(&hashes, &hashes[0]).unwrap();

            let coinbase = block.miner_tx.clone();
            let extra = coinbase.prefix.extra.clone();
            let mut encoder_prefix = Vec::new();
            coinbase.prefix.version.consensus_encode(&mut encoder_prefix).unwrap();
            coinbase
                .prefix
                .unlock_time
                .consensus_encode(&mut encoder_prefix)
                .unwrap();
            coinbase.prefix.inputs.consensus_encode(&mut encoder_prefix).unwrap();
            coinbase.prefix.outputs.consensus_encode(&mut encoder_prefix).unwrap();

            // GHSA-3qmx-q9pv-f3m4: which coinbase wire format is legal is a function of the height, so ask the
            // same question the node will ask rather than hard coding an answer.
            let coinbase_prefix = match CoinbasePrefixMode::for_height(rules, height) {
                CoinbasePrefixMode::Derived => CoinbasePrefix::Prefix(encoder_prefix.try_into().unwrap()),
            };

            let monero_data = MoneroPowData {
                header: block.header,
                randomx_key: FixedByteArray::from_canonical_bytes(&from_hex(SEED_HASH).unwrap()).unwrap(),
                transaction_count: u16::try_from(hashes.len()).unwrap(),
                merkle_root: root,
                coinbase_merkle_proof,
                coinbase_prefix,
                coinbase_tx_extra: extra,
                aux_chain_merkle_proof,
            };
            let mut serialized = Vec::new();
            monero_data.serialize(&mut serialized).unwrap();
            block_header.pow = ProofOfWork {
                pow_algo: PowAlgorithm::RandomXM,
                pow_data: PowData::try_from(serialized).unwrap(),
            };
            block_header
        }

        /// The forged block is refused at every height of every shipped network. (Story 19.9: the name is history.
        /// Tari accepted it one block below its activation height; that pre-fork branch is deleted, so there is no
        /// gate and the half that accepted it cannot be written.)
        #[test]
        fn the_fix_is_gated_at_the_activation_height() {
            for network in [Network::LocalNet, Network::TestNet, Network::MainNet] {
                let rules = shipped_rules(network);
                for height in [1, AUX_DEPTH_BINDING_ACTIVATION - 1, AUX_DEPTH_BINDING_ACTIVATION] {
                    let at = attack_block_at_height(&rules, height);
                    let err = verify_header(&at, &FixedHash::zero(), &rules).expect_err(&format!(
                        "{network}: the forgery is accepted at height {height}"
                    ));
                    unpack_enum!(MergeMineError::ValidationError(details) = err);
                    // The message must name the real fault. It used to say "Expected merge mining tag was not found",
                    // which was false: the tag was found and parsed, its proof just did not check out.
                    assert!(
                        details.contains("branch length does not match the chain count"),
                        "{network}: unexpected error {details}"
                    );
                    assert!(
                        !details.contains("Expected merge mining tag was not found"),
                        "{network}: the rejection still reports a missing tag: {details}"
                    );
                }
            }
        }

        /// An honest merge-mined block at `height`: one aux chain declared, one aux leaf, an empty branch - the
        /// shape the merge mining proxy actually produces. When `path_bitmap` is `Some`, the aux-chain proof's
        /// bitmap is overwritten with that value before serialization; with an empty branch every one of its 32
        /// bits is unread, so this is exactly the malleability under test. Returns the header and the Tari merge
        /// mining hash it commits to.
        fn honest_block_at_height(
            rules: &BaseNodeConsensusManager,
            height: u64,
            path_bitmap: Option<u32>,
        ) -> (BlockHeader, FixedHash) {
            let bytes = hex::decode(BLOCKTEMPLATE_BLOB).unwrap();
            let mut block = deserialize::<monero::Block>(&bytes[..]).unwrap();
            let mut block_header = BlockHeader {
                version: 0,
                height,
                prev_hash: FixedHash::zero(),
                // Fixed, not `now()`: two calls at the same height must differ in nothing but the path bitmap,
                // otherwise the malleability comparison below proves nothing.
                timestamp: EpochTime::from(1_700_000_000u64),
                output_mr: FixedHash::zero(),
                block_output_mr: FixedHash::zero(),
                output_smt_size: 0,
                kernel_mr: FixedHash::zero(),
                kernel_mmr_size: 0,
                input_mr: FixedHash::zero(),
                total_kernel_offset: Default::default(),
                total_script_offset: Default::default(),
                nonce: 0,
                pow: ProofOfWork::default(),
            };
            let hash = block_header.merge_mining_hash();
            insert_aux_chain_mr_and_info_into_block(&mut block, hash, 1, 0).unwrap();

            let hashes = create_ordered_transaction_hashes_from_block(&block);
            let root = tree_hash(&hashes).unwrap();
            let coinbase_merkle_proof = create_merkle_proof(&hashes, &hashes[0]).unwrap();
            let aux_hashes = vec![monero::Hash::from_slice(hash.as_ref())];
            let aux_chain_merkle_proof = match path_bitmap {
                // Round-tripped through Borsh, so the tampered proof is something a peer could really put on the
                // wire rather than something only a constructor can build.
                Some(bitmap) => wire_proof(&[], bitmap),
                None => create_merkle_proof(&aux_hashes, &aux_hashes[0]).unwrap(),
            };
            assert!(aux_chain_merkle_proof.branch().is_empty());

            let coinbase = block.miner_tx.clone();
            let extra = coinbase.prefix.extra.clone();
            let mut encoder_prefix = Vec::new();
            coinbase.prefix.version.consensus_encode(&mut encoder_prefix).unwrap();
            coinbase
                .prefix
                .unlock_time
                .consensus_encode(&mut encoder_prefix)
                .unwrap();
            coinbase.prefix.inputs.consensus_encode(&mut encoder_prefix).unwrap();
            coinbase.prefix.outputs.consensus_encode(&mut encoder_prefix).unwrap();

            // GHSA-3qmx-q9pv-f3m4: which coinbase wire format is legal is a function of the height, so ask the
            // same question the node will ask rather than hard coding an answer.
            let coinbase_prefix = match CoinbasePrefixMode::for_height(rules, height) {
                CoinbasePrefixMode::Derived => CoinbasePrefix::Prefix(encoder_prefix.try_into().unwrap()),
            };

            let monero_data = MoneroPowData {
                header: block.header,
                randomx_key: FixedByteArray::from_canonical_bytes(&from_hex(SEED_HASH).unwrap()).unwrap(),
                transaction_count: u16::try_from(hashes.len()).unwrap(),
                merkle_root: root,
                coinbase_merkle_proof,
                coinbase_prefix,
                coinbase_tx_extra: extra,
                aux_chain_merkle_proof,
            };
            let mut serialized = Vec::new();
            monero_data.serialize(&mut serialized).unwrap();
            block_header.pow = ProofOfWork {
                pow_algo: PowAlgorithm::RandomXM,
                pow_data: PowData::try_from(serialized).unwrap(),
            };

            (block_header, hash)
        }

        /// Regression: an honest merge-mined block validates exactly as before, with the binding live.
        #[test]
        fn an_honest_merge_mined_block_still_validates() {
            let rules = BaseNodeConsensusManager::builder(Network::LocalNet).build().unwrap();
            assert!(
                rules.consensus_constants(0).aux_chain_merkle_proof_depth_binding(),
                "LocalNet is expected to have the binding live from height 0"
            );

            let (block_header, hash) = honest_block_at_height(&rules, 0, None);
            verify_header(&block_header, &hash, &rules).unwrap();
        }

        /// The malleability the bitmap rule closes. In production `aux_chain_count == 1`, so the branch is empty,
        /// `calculate_root` returns early and `get_position_from_path` never reads the bitmap: all 32 bits are
        /// free. Flipping one changes the serialized `pow_data`, and therefore `BlockHeader::hash()` - which
        /// chains `pow` where `merge_mining_hash()` does not - while leaving the proof of work, the root and the
        /// position identical. That is a distinct, still valid block hash for no hashpower, which misses the
        /// block-hash-keyed dedup, bad block cache and reconciliation lock and buys a free RandomX hash off every
        /// node that receives it.
        ///
        /// Story 19.9: the name is history. Tari accepted the flipped bit below its activation height; that branch is
        /// deleted, so the flipped bit is refused at every height of every shipped network.
        #[test]
        fn a_flipped_unread_path_bit_is_rejected_only_after_the_fork() {
            for network in [Network::LocalNet, Network::TestNet, Network::MainNet] {
                let rules = shipped_rules(network);
                let activation = AUX_DEPTH_BINDING_ACTIVATION;

                for bit in [0u32, 1, 7, 8, 16, 31] {
                    let bitmap = 1u32 << bit;

                    // The tampering really does produce a different block off the same proof of work.
                    let (honest, _) = honest_block_at_height(&rules, activation, None);
                    let (tampered, hash) = honest_block_at_height(&rules, activation, Some(bitmap));
                    assert_eq!(
                        honest.merge_mining_hash(),
                        tampered.merge_mining_hash(),
                        "{network} bit {bit}: the merge mining hash must be untouched, or this proves nothing"
                    );
                    assert_ne!(
                        honest.hash(),
                        tampered.hash(),
                        "{network} bit {bit}: the block hash must differ, or there is no malleability"
                    );

                    let (below, below_hash) =
                        honest_block_at_height(&rules, activation.saturating_sub(1), Some(bitmap));
                    for (header, hash, at) in [
                        (&below, &below_hash, "one below the old activation height"),
                        (&tampered, &hash, "the old activation height"),
                    ] {
                        let err = verify_header(header, hash, &rules).expect_err(&format!(
                            "{network} bit {bit}: the flipped path bit is accepted at {at}"
                        ));
                        unpack_enum!(MergeMineError::ValidationError(details) = err);
                        assert!(
                            details.contains("path bitmap"),
                            "{network} bit {bit}: unexpected error {details}"
                        );
                    }
                }
            }
        }

        /// The refactor from `bool` to `Result` must move the *message*, never the verdict. Every branch of
        /// `check_aux_chains` is pinned here; if a future edit to the error plumbing changes an accept into a reject
        /// or vice versa, this fails. Story 19.9: the fifth column (`_pre_fork_record`) is what Tari's deleted pre-fork
        /// branch answered for each case. It is no longer run, because that branch is gone; it stays in the table, unread,
        /// as the record of which cases the deletion turned from accepted into refused, so a reader can see the fork's
        /// effect case by case without the deleted code (the name is history).
        #[test]
        fn the_accept_reject_verdict_is_pinned_on_both_sides_of_the_fork() {
            let genesis = FixedHash::from([3u8; 32]);
            let aux_nonce = 7u32;
            let tari_hash = FixedHash::from([42u8; 32]);
            let t_hash = monero::Hash::from_slice(tari_hash.as_slice());
            let other_root = monero::Hash::from_slice(&[0x5Au8; 32]);

            // (case name, merge mining params, proof, aux root, accepted pre-fork, accepted post-fork)
            let mut cases: Vec<(&str, VarInt, MerkleProof, monero::Hash, bool, bool)> = vec![
                ("honest single chain", VarInt(0), wire_proof(&[], 0), t_hash, true, true),
                (
                    "single chain, non-empty branch",
                    VarInt(0),
                    wire_proof(&[monero::Hash::null()], 0),
                    t_hash,
                    true,
                    false,
                ),
                (
                    "single chain, unread path bit",
                    VarInt(0),
                    wire_proof(&[], 1 << 31),
                    t_hash,
                    true,
                    false,
                ),
                (
                    "single chain, wrong root",
                    VarInt(0),
                    wire_proof(&[], 0),
                    other_root,
                    false,
                    false,
                ),
            ];

            // A real four-leaf tree, with Tari at the position the protocol assigns it.
            let params = MerkleTreeParameters::new(4, aux_nonce).unwrap();
            let varint = params.to_varint();
            let pos = derived_position(&genesis, aux_nonce, 4);
            let mut aux_hashes: Vec<monero::Hash> = (0..4u8)
                .map(|i| {
                    let mut buf = [0xAAu8; 32];
                    buf[0] = i;
                    monero::Hash::from_slice(&buf)
                })
                .collect();
            aux_hashes[usize::try_from(pos).unwrap()] = t_hash;
            let aux_root = tree_hash(&aux_hashes).unwrap();
            let honest = create_merkle_proof(&aux_hashes, &t_hash).unwrap();
            assert_eq!(honest.branch().len(), 2);
            cases.push((
                "four chains, honest",
                varint.clone(),
                honest.clone(),
                aux_root,
                true,
                true,
            ));
            cases.push((
                "four chains, unread path bit",
                varint.clone(),
                wire_proof(honest.branch(), honest.path() | (1 << 20)),
                aux_root,
                true,
                false,
            ));
            cases.push((
                "four chains, short branch",
                varint.clone(),
                wire_proof(&honest.branch()[..1], honest.path()),
                aux_root,
                false,
                false,
            ));
            cases.push((
                "four chains, long branch",
                varint.clone(),
                wire_proof(&[honest.branch(), &[monero::Hash::null()]].concat(), honest.path()),
                aux_root,
                false,
                false,
            ));
            cases.push(("four chains, wrong root", varint, honest, other_root, false, false));

            for (name, params, proof, root, _pre_fork_record, expected) in cases {
                let verdict = check_aux_chains(&pow_data_with(proof), params, &root, &tari_hash, &genesis, 0).is_ok();
                assert_eq!(verdict, expected, "{name}: the verdict must be {expected}");
            }
        }
    }

    #[test]
    fn test_input_blob() {
        let blocktemplate_blob = "0c0c8cd6a0fa057fe21d764e7abf004e975396a2160773b93712bf6118c3b4959ddd8ee0f76aad0000000002e1ea2701ffa5ea2701d5a299e2abb002028eb3066ced1b2cc82ea046f3716a48e9ae37144057d5fb48a97f941225a1957b2b0106225b7ec0a6544d8da39abe68d8bd82619b4a7c5bdae89c3783b256a8fa47820208f63aa86d2e857f070000".to_string();
        let bytes = hex::decode(blocktemplate_blob).unwrap();
        let block = deserialize::<monero::Block>(&bytes[..]).unwrap();
        let input_blob = create_blockhashing_blob_from_block(&block).unwrap();
        assert_eq!(
            input_blob,
            "0c0c8cd6a0fa057fe21d764e7abf004e975396a2160773b93712bf6118c3b4959ddd8ee0f76aad0000000058b030b6800d433bbcb2b560afe2a08e4dc152fa77ead96d37aaf14897d3c09601"
        );
    }

    #[test]
    fn test_append_mm_tag() {
        let rules = BaseNodeConsensusManager::builder(Network::LocalNet).build().unwrap();
        let blocktemplate_blob = "0c0c8cd6a0fa057fe21d764e7abf004e975396a2160773b93712bf6118c3b4959ddd8ee0f76aad0000000002e1ea2701ffa5ea2701d5a299e2abb002028eb3066ced1b2cc82ea046f3716a48e9ae37144057d5fb48a97f941225a1957b2b0106225b7ec0a6544d8da39abe68d8bd82619b4a7c5bdae89c3783b256a8fa47820208f63aa86d2e857f070000".to_string();
        let seed_hash = "9f02e032f9b15d2aded991e0f68cc3c3427270b568b782e55fbd269ead0bad97".to_string();
        let bytes = hex::decode(blocktemplate_blob).unwrap();
        let mut block = deserialize::<monero::Block>(&bytes[..]).unwrap();
        let mut block_header = BlockHeader {
            version: 0,
            height: 0,
            prev_hash: FixedHash::zero(),
            timestamp: EpochTime::now(),
            output_mr: FixedHash::zero(),
            block_output_mr: FixedHash::zero(),
            output_smt_size: 0,
            kernel_mr: FixedHash::zero(),
            kernel_mmr_size: 0,
            input_mr: FixedHash::zero(),
            total_kernel_offset: Default::default(),
            total_script_offset: Default::default(),
            nonce: 0,
            pow: ProofOfWork::default(),
        };
        let hash = block_header.merge_mining_hash();
        insert_aux_chain_mr_and_info_into_block(&mut block, hash, 1, 0).unwrap();
        let count = 1 + (u16::try_from(block.tx_hashes.len()).unwrap());
        let mut hashes = Vec::with_capacity(count as usize);
        hashes.push(block.miner_tx.hash());
        // Note: tx_hashes is empty, so |hashes| == 1
        for item in block.clone().tx_hashes {
            hashes.push(item);
        }
        let root = tree_hash(&hashes).unwrap();
        assert_eq!(root, hashes[0]);
        let coinbase_merkle_proof = create_merkle_proof(&hashes, &hashes[0]).unwrap();
        let aux_hashes = vec![monero::Hash::from_slice(hash.as_ref())];
        let aux_chain_merkle_proof = create_merkle_proof(&aux_hashes, &aux_hashes[0]).unwrap();

        let coinbase = block.miner_tx.clone();
        let extra = coinbase.prefix.extra.clone();
        let mut keccak = Keccak::v256();
        let mut encoder_prefix = Vec::new();
        coinbase.prefix.version.consensus_encode(&mut encoder_prefix).unwrap();
        coinbase
            .prefix
            .unlock_time
            .consensus_encode(&mut encoder_prefix)
            .unwrap();
        coinbase.prefix.inputs.consensus_encode(&mut encoder_prefix).unwrap();
        coinbase.prefix.outputs.consensus_encode(&mut encoder_prefix).unwrap();
        keccak.update(&encoder_prefix);

        let monero_data = MoneroPowData {
            header: block.header,
            randomx_key: FixedByteArray::from_canonical_bytes(&from_hex(&seed_hash).unwrap()).unwrap(),
            transaction_count: count,
            merkle_root: root,
            coinbase_merkle_proof,
            coinbase_prefix: CoinbasePrefix::Prefix(encoder_prefix.clone().try_into().unwrap()),
            coinbase_tx_extra: extra,
            aux_chain_merkle_proof,
        };
        let mut serialized = Vec::new();
        monero_data.serialize(&mut serialized).unwrap();
        let pow = ProofOfWork {
            pow_algo: PowAlgorithm::RandomXM,
            pow_data: PowData::try_from(serialized).unwrap(),
        };
        block_header.pow = pow;

        verify_header(&block_header, &hash, &rules).unwrap();
    }

    #[test]
    fn test_append_mm_tag_no_tag() {
        let rules = BaseNodeConsensusManager::builder(Network::LocalNet).build().unwrap();
        let blocktemplate_blob = "0c0c8cd6a0fa057fe21d764e7abf004e975396a2160773b93712bf6118c3b4959ddd8ee0f76aad0000000002e1ea2701ffa5ea2701d5a299e2abb002028eb3066ced1b2cc82ea046f3716a48e9ae37144057d5fb48a97f941225a1957b2b0106225b7ec0a6544d8da39abe68d8bd82619b4a7c5bdae89c3783b256a8fa47820208f63aa86d2e857f070000".to_string();
        let seed_hash = "9f02e032f9b15d2aded991e0f68cc3c3427270b568b782e55fbd269ead0bad97".to_string();
        let bytes = hex::decode(blocktemplate_blob).unwrap();
        let block = deserialize::<monero::Block>(&bytes[..]).unwrap();
        let mut block_header = BlockHeader {
            version: 0,
            height: 0,
            prev_hash: FixedHash::zero(),
            timestamp: EpochTime::now(),
            output_mr: FixedHash::zero(),
            block_output_mr: FixedHash::zero(),
            output_smt_size: 0,
            kernel_mr: FixedHash::zero(),
            kernel_mmr_size: 0,
            input_mr: FixedHash::zero(),
            total_kernel_offset: Default::default(),
            total_script_offset: Default::default(),
            nonce: 0,
            pow: ProofOfWork::default(),
        };
        let count = 1 + (u16::try_from(block.tx_hashes.len()).unwrap());
        let mut hashes = Vec::with_capacity(count as usize);
        hashes.push(block.miner_tx.hash());
        for item in block.clone().tx_hashes {
            hashes.push(item);
        }
        let root = tree_hash(&hashes).unwrap();
        let coinbase_merkle_proof = create_merkle_proof(&hashes, &hashes[0]).unwrap();
        let aux_hashes = vec![monero::Hash::from_slice(block_header.hash().as_ref())];
        let aux_chain_merkle_proof = create_merkle_proof(&aux_hashes, &aux_hashes[0]).unwrap();

        let coinbase = block.miner_tx.clone();
        let extra = coinbase.prefix.extra.clone();
        let mut keccak = Keccak::v256();
        let mut encoder_prefix = Vec::new();
        coinbase.prefix.version.consensus_encode(&mut encoder_prefix).unwrap();
        coinbase
            .prefix
            .unlock_time
            .consensus_encode(&mut encoder_prefix)
            .unwrap();
        coinbase.prefix.inputs.consensus_encode(&mut encoder_prefix).unwrap();
        coinbase.prefix.outputs.consensus_encode(&mut encoder_prefix).unwrap();
        keccak.update(&encoder_prefix);

        let monero_data = MoneroPowData {
            header: block.header,
            randomx_key: FixedByteArray::from_canonical_bytes(&from_hex(&seed_hash).unwrap()).unwrap(),
            transaction_count: count,
            merkle_root: root,
            coinbase_merkle_proof,
            coinbase_prefix: CoinbasePrefix::Prefix(encoder_prefix.clone().try_into().unwrap()),
            coinbase_tx_extra: extra,
            aux_chain_merkle_proof,
        };

        let mut serialized = Vec::new();
        monero_data.serialize(&mut serialized).unwrap();
        let pow = ProofOfWork {
            pow_algo: PowAlgorithm::RandomXM,
            pow_data: PowData::try_from(serialized).unwrap(),
        };
        block_header.pow = pow;
        let err = verify_header(&block_header, &block_header.hash(), &rules).unwrap_err();
        unpack_enum!(MergeMineError::ValidationError(details) = err);
        assert!(details.contains("Expected merge mining tag was not found in Monero coinbase transaction"));
    }

    #[test]
    fn test_append_mm_tag_wrong_hash() {
        let rules = BaseNodeConsensusManager::builder(Network::LocalNet).build().unwrap();
        let blocktemplate_blob = "0c0c8cd6a0fa057fe21d764e7abf004e975396a2160773b93712bf6118c3b4959ddd8ee0f76aad0000000002e1ea2701ffa5ea2701d5a299e2abb002028eb3066ced1b2cc82ea046f3716a48e9ae37144057d5fb48a97f941225a1957b2b0106225b7ec0a6544d8da39abe68d8bd82619b4a7c5bdae89c3783b256a8fa47820208f63aa86d2e857f070000".to_string();
        let seed_hash = "9f02e032f9b15d2aded991e0f68cc3c3427270b568b782e55fbd269ead0bad97".to_string();
        let bytes = hex::decode(blocktemplate_blob).unwrap();
        let mut block = deserialize::<monero::Block>(&bytes[..]).unwrap();
        let mut block_header = BlockHeader {
            version: 0,
            height: 0,
            prev_hash: FixedHash::zero(),
            timestamp: EpochTime::now(),
            output_mr: FixedHash::zero(),
            block_output_mr: FixedHash::zero(),
            output_smt_size: 0,
            kernel_mr: FixedHash::zero(),
            kernel_mmr_size: 0,
            input_mr: FixedHash::zero(),
            total_kernel_offset: Default::default(),
            total_script_offset: Default::default(),
            nonce: 0,
            pow: ProofOfWork::default(),
        };
        let hash = Hash::null();
        insert_aux_chain_mr_and_info_into_block(&mut block, hash, 1, 0).unwrap();
        let count = 1 + (u16::try_from(block.tx_hashes.len()).unwrap());
        let mut hashes = Vec::with_capacity(count as usize);
        let mut proof = Vec::with_capacity(count as usize);
        hashes.push(block.miner_tx.hash());
        proof.push(block.miner_tx.hash());
        for item in block.clone().tx_hashes {
            hashes.push(item);
            proof.push(item);
        }
        let root = tree_hash(&hashes).unwrap();
        let coinbase_merkle_proof = create_merkle_proof(&hashes, &hashes[0]).unwrap();
        let aux_hashes = vec![monero::Hash::from_slice(hash.as_ref())];
        let aux_chain_merkle_proof = create_merkle_proof(&aux_hashes, &aux_hashes[0]).unwrap();

        let coinbase = block.miner_tx.clone();
        let extra = coinbase.prefix.extra.clone();
        let mut keccak = Keccak::v256();
        let mut encoder_prefix = Vec::new();
        coinbase.prefix.version.consensus_encode(&mut encoder_prefix).unwrap();
        coinbase
            .prefix
            .unlock_time
            .consensus_encode(&mut encoder_prefix)
            .unwrap();
        coinbase.prefix.inputs.consensus_encode(&mut encoder_prefix).unwrap();
        coinbase.prefix.outputs.consensus_encode(&mut encoder_prefix).unwrap();
        keccak.update(&encoder_prefix);

        let monero_data = MoneroPowData {
            header: block.header,
            randomx_key: FixedByteArray::from_canonical_bytes(&from_hex(&seed_hash).unwrap()).unwrap(),
            transaction_count: count,
            merkle_root: root,
            coinbase_merkle_proof,
            coinbase_prefix: CoinbasePrefix::Prefix(encoder_prefix.clone().try_into().unwrap()),
            coinbase_tx_extra: extra,
            aux_chain_merkle_proof,
        };
        let mut serialized = Vec::new();
        monero_data.serialize(&mut serialized).unwrap();
        let pow = ProofOfWork {
            pow_algo: PowAlgorithm::RandomXM,
            pow_data: PowData::try_from(serialized).unwrap(),
        };
        block_header.pow = pow;
        let err = verify_header(&block_header, &block_header.hash(), &rules).unwrap_err();
        unpack_enum!(MergeMineError::ValidationError(details) = err);
        // The tag *is* present and parses; it just commits to the wrong aux-chain root. The message used to claim
        // the tag was missing, which sent operators looking in the wrong place.
        assert!(
            details.contains("the proof reconstructs root"),
            "unexpected error {details}"
        );
        assert!(
            !details.contains("Expected merge mining tag was not found"),
            "a present-but-wrong tag is still reported as a missing one: {details}"
        );
    }

    #[test]
    fn test_duplicate_append_mm_tag() {
        let rules = BaseNodeConsensusManager::builder(Network::LocalNet).build().unwrap();
        let blocktemplate_blob = "0c0c8cd6a0fa057fe21d764e7abf004e975396a2160773b93712bf6118c3b4959ddd8ee0f76aad0000000002e1ea2701ffa5ea2701d5a299e2abb002028eb3066ced1b2cc82ea046f3716a48e9ae37144057d5fb48a97f941225a1957b2b0106225b7ec0a6544d8da39abe68d8bd82619b4a7c5bdae89c3783b256a8fa47820208f63aa86d2e857f070000".to_string();
        let seed_hash = "9f02e032f9b15d2aded991e0f68cc3c3427270b568b782e55fbd269ead0bad97".to_string();
        let bytes = hex::decode(blocktemplate_blob).unwrap();
        let mut block = deserialize::<monero::Block>(&bytes[..]).unwrap();
        let mut block_header = BlockHeader {
            version: 0,
            height: 0,
            prev_hash: FixedHash::zero(),
            timestamp: EpochTime::now(),
            output_mr: FixedHash::zero(),
            block_output_mr: FixedHash::zero(),
            output_smt_size: 0,
            kernel_mr: FixedHash::zero(),
            kernel_mmr_size: 0,
            input_mr: FixedHash::zero(),
            total_kernel_offset: Default::default(),
            total_script_offset: Default::default(),
            nonce: 0,
            pow: ProofOfWork::default(),
        };
        let hash = block_header.merge_mining_hash();
        insert_aux_chain_mr_and_info_into_block(&mut block, hash, 1, 0).unwrap();
        #[allow(clippy::redundant_clone)]
        let mut block_header2 = block_header.clone();
        block_header2.version = 1;
        let hash2 = block_header2.merge_mining_hash();
        assert!(extract_aux_merkle_root_from_block(&block).is_ok());

        // Try via the API - this will fail because more than one merge mining tag is not allowed
        assert!(insert_aux_chain_mr_and_info_into_block(&mut block, hash2, 1, 0).is_err());

        // Now bypass the API - this will effectively allow us to insert more than one merge mining tag,
        // like trying to sneek it in. Later on, when we call `verify_header(&block_header)`, it should fail.
        let mut extra_field = ExtraField::try_parse(&block.miner_tx.prefix.extra).unwrap();
        let hash = monero::Hash::from_slice(hash.as_ref());
        extra_field.0.insert(0, SubField::MergeMining(VarInt(0), hash));
        block.miner_tx.prefix.extra = extra_field.into();

        // Trying to extract the Tari hash will fail because there are more than one merge mining tag
        let err = extract_aux_merkle_root_from_block(&block).unwrap_err();
        unpack_enum!(MergeMineError::ValidationError(details) = err);
        assert!(details.contains("More than one merge mining tag found in coinbase"));

        let count = 1 + (u16::try_from(block.tx_hashes.len()).unwrap());
        let mut hashes = Vec::with_capacity(count as usize);
        hashes.push(block.miner_tx.hash());
        // Note: tx_hashes is empty, so |hashes| == 1
        for item in block.clone().tx_hashes {
            hashes.push(item);
        }
        let root = tree_hash(&hashes).unwrap();
        assert_eq!(root, hashes[0]);
        let coinbase_merkle_proof = create_merkle_proof(&hashes, &hashes[0]).unwrap();
        let aux_hashes = vec![monero::Hash::from_slice(hash.as_ref())];
        let aux_chain_merkle_proof = create_merkle_proof(&aux_hashes, &aux_hashes[0]).unwrap();

        let coinbase = block.miner_tx.clone();
        let extra = coinbase.prefix.extra.clone();
        let mut keccak = Keccak::v256();
        let mut encoder_prefix = Vec::new();
        coinbase.prefix.version.consensus_encode(&mut encoder_prefix).unwrap();
        coinbase
            .prefix
            .unlock_time
            .consensus_encode(&mut encoder_prefix)
            .unwrap();
        coinbase.prefix.inputs.consensus_encode(&mut encoder_prefix).unwrap();
        coinbase.prefix.outputs.consensus_encode(&mut encoder_prefix).unwrap();
        keccak.update(&encoder_prefix);

        let monero_data = MoneroPowData {
            header: block.header,
            randomx_key: FixedByteArray::from_canonical_bytes(&from_hex(&seed_hash).unwrap()).unwrap(),
            transaction_count: count,
            merkle_root: root,
            coinbase_merkle_proof,
            coinbase_prefix: CoinbasePrefix::Prefix(encoder_prefix.clone().try_into().unwrap()),
            coinbase_tx_extra: extra,
            aux_chain_merkle_proof,
        };
        let mut serialized = Vec::new();
        monero_data.serialize(&mut serialized).unwrap();
        let pow = ProofOfWork {
            pow_algo: PowAlgorithm::RandomXM,
            pow_data: PowData::try_from(serialized).unwrap(),
        };
        block_header.pow = pow;

        // Header verification will fail because there are more than one merge mining tag
        let err = verify_header(&block_header, &block_header.hash(), &rules).unwrap_err();
        unpack_enum!(MergeMineError::ValidationError(details) = err);
        assert!(details.contains("More than one merge mining tag found in coinbase"));
    }

    #[test]
    fn test_extra_field_with_parsing_error() {
        let blocktemplate_blob = "0c0c8cd6a0fa057fe21d764e7abf004e975396a2160773b93712bf6118c3b4959ddd8ee0f76aad0000000002e1ea2701ffa5ea2701d5a299e2abb002028eb3066ced1b2cc82ea046f3716a48e9ae37144057d5fb48a97f941225a1957b2b0106225b7ec0a6544d8da39abe68d8bd82619b4a7c5bdae89c3783b256a8fa47820208f63aa86d2e857f070000".to_string();
        let bytes = hex::decode(blocktemplate_blob).unwrap();
        let mut block = deserialize::<monero::Block>(&bytes[..]).unwrap();
        let block_header = BlockHeader {
            version: 0,
            height: 0,
            prev_hash: FixedHash::zero(),
            timestamp: EpochTime::now(),
            output_mr: FixedHash::zero(),
            block_output_mr: FixedHash::zero(),
            output_smt_size: 0,
            kernel_mr: FixedHash::zero(),
            kernel_mmr_size: 0,
            input_mr: FixedHash::zero(),
            total_kernel_offset: Default::default(),
            total_script_offset: Default::default(),
            nonce: 0,
            pow: ProofOfWork::default(),
        };

        // Let us manipulate the extra field to make it invalid
        let mut extra_field_before_parse = ExtraField::try_parse(&block.miner_tx.prefix.extra).unwrap();
        assert_eq!(
            "ExtraField([TxPublicKey(06225b7ec0a6544d8da39abe68d8bd82619b4a7c5bdae89c3783b256a8fa4782), Nonce([246, \
             58, 168, 109, 46, 133, 127, 7])])",
            &format!("{extra_field_before_parse:?}")
        );
        assert!(ExtraField::try_parse(&extra_field_before_parse.clone().into()).is_ok());

        extra_field_before_parse.0.insert(0, SubField::Padding(230));
        assert_eq!(
            "ExtraField([Padding(230), TxPublicKey(06225b7ec0a6544d8da39abe68d8bd82619b4a7c5bdae89c3783b256a8fa4782), \
             Nonce([246, 58, 168, 109, 46, 133, 127, 7])])",
            &format!("{extra_field_before_parse:?}")
        );
        assert!(ExtraField::try_parse(&extra_field_before_parse.clone().into()).is_err());

        // Now insert the merge mining tag - this would also clean up the extra field and remove the invalid sub-fields
        let hash = block_header.merge_mining_hash();
        insert_aux_chain_mr_and_info_into_block(&mut block, hash, 1, 0).unwrap();
        assert!(ExtraField::try_parse(&block.miner_tx.prefix.extra.clone()).is_ok());

        // Verify that the merge mining tag is there
        let extra_field_after_tag = ExtraField::try_parse(&block.miner_tx.prefix.extra.clone()).unwrap();
        assert_eq!(
            &format!(
                "ExtraField([MergeMining(0, 0x{}), \
                 TxPublicKey(06225b7ec0a6544d8da39abe68d8bd82619b4a7c5bdae89c3783b256a8fa4782), Nonce([246, 58, 168, \
                 109, 46, 133, 127, 7])])",
                hex::encode(hash)
            ),
            &format!("{extra_field_after_tag:?}")
        );
    }

    #[test]
    fn test_verify_header_no_coinbase() {
        let rules = BaseNodeConsensusManager::builder(Network::LocalNet).build().unwrap();
        let blocktemplate_blob = "0c0c8cd6a0fa057fe21d764e7abf004e975396a2160773b93712bf6118c3b4959ddd8ee0f76aad0000000002e1ea2701ffa5ea2701d5a299e2abb002028eb3066ced1b2cc82ea046f3716a48e9ae37144057d5fb48a97f941225a1957b2b0106225b7ec0a6544d8da39abe68d8bd82619b4a7c5bdae89c3783b256a8fa47820208f63aa86d2e857f070000".to_string();
        let seed_hash = "9f02e032f9b15d2aded991e0f68cc3c3427270b568b782e55fbd269ead0bad97".to_string();
        let bytes = hex::decode(blocktemplate_blob).unwrap();
        let mut block = deserialize::<monero::Block>(&bytes[..]).unwrap();
        let mut block_header = BlockHeader {
            version: 0,
            height: 0,
            prev_hash: FixedHash::zero(),
            timestamp: EpochTime::now(),
            output_mr: FixedHash::zero(),
            block_output_mr: FixedHash::zero(),
            output_smt_size: 0,
            kernel_mr: FixedHash::zero(),
            kernel_mmr_size: 0,
            input_mr: FixedHash::zero(),
            total_kernel_offset: Default::default(),
            total_script_offset: Default::default(),
            nonce: 0,
            pow: ProofOfWork::default(),
        };
        let hash = block_header.merge_mining_hash();
        insert_aux_chain_mr_and_info_into_block(&mut block, hash, 1, 0).unwrap();
        let count = 1 + (u16::try_from(block.tx_hashes.len()).unwrap());
        let mut hashes = Vec::with_capacity(count as usize);
        let mut proof = Vec::with_capacity(count as usize);
        hashes.push(block.miner_tx.hash());
        proof.push(block.miner_tx.hash());
        for item in block.clone().tx_hashes {
            hashes.push(item);
            proof.push(item);
        }
        let root = tree_hash(&hashes).unwrap();
        let coinbase_merkle_proof = create_merkle_proof(&hashes, &hashes[0]).unwrap();
        let aux_hashes = vec![monero::Hash::from_slice(hash.as_ref())];
        let aux_chain_merkle_proof = create_merkle_proof(&aux_hashes, &aux_hashes[0]).unwrap();

        // `monero::Transaction::default()` has an empty input vector, which no real coinbase has and which
        // `check_coinbase_prefix_bytes` refuses. Put the single `TxIn::Gen` back so this test fails on the thing
        // it is about - the missing merge mining tag - rather than on the fixture.
        let mut coinbase: monero::Transaction = Default::default();
        coinbase.prefix.inputs = vec![TxIn::Gen { height: VarInt(0) }];
        let extra = coinbase.prefix.extra.clone();
        let mut keccak = Keccak::v256();
        let mut encoder_prefix = Vec::new();
        coinbase.prefix.version.consensus_encode(&mut encoder_prefix).unwrap();
        coinbase
            .prefix
            .unlock_time
            .consensus_encode(&mut encoder_prefix)
            .unwrap();
        coinbase.prefix.inputs.consensus_encode(&mut encoder_prefix).unwrap();
        coinbase.prefix.outputs.consensus_encode(&mut encoder_prefix).unwrap();
        keccak.update(&encoder_prefix);

        let monero_data = MoneroPowData {
            header: block.header,
            randomx_key: FixedByteArray::from_canonical_bytes(&from_hex(&seed_hash).unwrap()).unwrap(),
            transaction_count: count,
            merkle_root: root,
            coinbase_merkle_proof,
            coinbase_prefix: CoinbasePrefix::Prefix(encoder_prefix.clone().try_into().unwrap()),
            coinbase_tx_extra: extra,
            aux_chain_merkle_proof,
        };
        let mut serialized = Vec::new();
        monero_data.serialize(&mut serialized).unwrap();
        let pow = ProofOfWork {
            pow_algo: PowAlgorithm::RandomXM,
            pow_data: PowData::try_from(serialized).unwrap(),
        };
        block_header.pow = pow;
        let err = verify_header(&block_header, &block_header.hash(), &rules).unwrap_err();
        unpack_enum!(MergeMineError::ValidationError(details) = err);
        assert!(details.contains("Expected merge mining tag was not found in Monero coinbase transaction"));
    }

    #[test]
    fn test_verify_header_no_data() {
        let rules = BaseNodeConsensusManager::builder(Network::LocalNet).build().unwrap();
        let mut block_header = BlockHeader {
            version: 0,
            height: 0,
            prev_hash: FixedHash::zero(),
            timestamp: EpochTime::now(),
            output_mr: FixedHash::zero(),
            block_output_mr: FixedHash::zero(),
            output_smt_size: 0,
            kernel_mr: FixedHash::zero(),
            kernel_mmr_size: 0,
            input_mr: FixedHash::zero(),
            total_kernel_offset: Default::default(),
            total_script_offset: Default::default(),
            nonce: 0,
            pow: ProofOfWork::default(),
        };
        // `monero::Transaction::default()` has an empty input vector, which no real coinbase has and which
        // `check_coinbase_prefix_bytes` refuses. Put the single `TxIn::Gen` back so this test fails on the thing
        // it is about - the missing merge mining tag - rather than on the fixture.
        let mut coinbase: monero::Transaction = Default::default();
        coinbase.prefix.inputs = vec![TxIn::Gen { height: VarInt(0) }];

        let extra = coinbase.prefix.extra.clone();
        let mut keccak = Keccak::v256();
        let mut encoder_prefix = Vec::new();
        coinbase.prefix.version.consensus_encode(&mut encoder_prefix).unwrap();
        coinbase
            .prefix
            .unlock_time
            .consensus_encode(&mut encoder_prefix)
            .unwrap();
        coinbase.prefix.inputs.consensus_encode(&mut encoder_prefix).unwrap();
        coinbase.prefix.outputs.consensus_encode(&mut encoder_prefix).unwrap();
        keccak.update(&encoder_prefix);

        let monero_data = MoneroPowData {
            header: Default::default(),
            // Any non-empty key: a zero length one is rejected by the deserializer, and this test is about the
            // missing merge mining tag.
            randomx_key: FixedByteArray::from_canonical_bytes(&[1u8; 32]).unwrap(),
            transaction_count: 1,
            merkle_root: Default::default(),
            coinbase_merkle_proof: create_merkle_proof(&[Hash::null()], &Hash::null()).unwrap(),
            coinbase_prefix: CoinbasePrefix::Prefix(encoder_prefix.clone().try_into().unwrap()),
            coinbase_tx_extra: extra,
            aux_chain_merkle_proof: Default::default(),
        };
        let mut serialized = Vec::new();
        monero_data.serialize(&mut serialized).unwrap();
        let pow = ProofOfWork {
            pow_algo: PowAlgorithm::RandomXM,
            pow_data: PowData::try_from(serialized).unwrap(),
        };
        block_header.pow = pow;
        let err = verify_header(&block_header, &block_header.hash(), &rules).unwrap_err();
        unpack_enum!(MergeMineError::ValidationError(details) = err);
        assert!(details.contains("Expected merge mining tag was not found in Monero coinbase transaction"));
    }

    #[test]
    fn test_verify_invalid_root() {
        let rules = BaseNodeConsensusManager::builder(Network::LocalNet).build().unwrap();
        let blocktemplate_blob = "0c0c8cd6a0fa057fe21d764e7abf004e975396a2160773b93712bf6118c3b4959ddd8ee0f76aad0000000002e1ea2701ffa5ea2701d5a299e2abb002028eb3066ced1b2cc82ea046f3716a48e9ae37144057d5fb48a97f941225a1957b2b0106225b7ec0a6544d8da39abe68d8bd82619b4a7c5bdae89c3783b256a8fa47820208f63aa86d2e857f070000".to_string();
        let seed_hash = "9f02e032f9b15d2aded991e0f68cc3c3427270b568b782e55fbd269ead0bad97".to_string();
        let bytes = hex::decode(blocktemplate_blob).unwrap();
        let mut block = deserialize::<monero::Block>(&bytes[..]).unwrap();
        let mut block_header = BlockHeader {
            version: 0,
            height: 0,
            prev_hash: FixedHash::zero(),
            timestamp: EpochTime::now(),
            output_mr: FixedHash::zero(),
            block_output_mr: FixedHash::zero(),
            output_smt_size: 0,
            kernel_mr: FixedHash::zero(),
            kernel_mmr_size: 0,
            input_mr: FixedHash::zero(),
            total_kernel_offset: Default::default(),
            total_script_offset: Default::default(),
            nonce: 0,
            pow: ProofOfWork::default(),
        };
        let hash = block_header.merge_mining_hash();
        insert_aux_chain_mr_and_info_into_block(&mut block, hash, 1, 0).unwrap();
        let count = 1 + (u16::try_from(block.tx_hashes.len()).unwrap());
        let mut hashes = Vec::with_capacity(count as usize);
        let mut proof = Vec::with_capacity(count as usize);
        hashes.push(block.miner_tx.hash());
        proof.push(block.miner_tx.hash());
        for item in block.clone().tx_hashes {
            hashes.push(item);
            proof.push(item);
        }

        let coinbase_merkle_proof = create_merkle_proof(&hashes, &hashes[0]).unwrap();
        let aux_hashes = vec![monero::Hash::from_slice(hash.as_ref())];
        let aux_chain_merkle_proof = create_merkle_proof(&aux_hashes, &aux_hashes[0]).unwrap();

        let coinbase = block.miner_tx.clone();
        let extra = coinbase.prefix.extra.clone();
        let mut keccak = Keccak::v256();
        let mut encoder_prefix = Vec::new();
        coinbase.prefix.version.consensus_encode(&mut encoder_prefix).unwrap();
        coinbase
            .prefix
            .unlock_time
            .consensus_encode(&mut encoder_prefix)
            .unwrap();
        coinbase.prefix.inputs.consensus_encode(&mut encoder_prefix).unwrap();
        coinbase.prefix.outputs.consensus_encode(&mut encoder_prefix).unwrap();
        keccak.update(&encoder_prefix);

        let monero_data = MoneroPowData {
            header: block.header,
            randomx_key: FixedByteArray::from_canonical_bytes(&from_hex(&seed_hash).unwrap()).unwrap(),
            transaction_count: count,
            merkle_root: Hash::null(),
            coinbase_merkle_proof,
            coinbase_prefix: CoinbasePrefix::Prefix(encoder_prefix.clone().try_into().unwrap()),
            coinbase_tx_extra: extra,
            aux_chain_merkle_proof,
        };
        let mut serialized = Vec::new();
        monero_data.serialize(&mut serialized).unwrap();
        let pow = ProofOfWork {
            pow_algo: PowAlgorithm::RandomXM,
            pow_data: PowData::try_from(serialized).unwrap(),
        };
        block_header.pow = pow;
        let err = verify_header(&block_header, &block_header.hash(), &rules).unwrap_err();
        unpack_enum!(MergeMineError::InvalidMerkleRoot = err);
    }

    #[test]
    fn test_difficulty() {
        // Taken from block: https://stagenet.xmrchain.net/search?value=672576
        let versions = "0c0c";
        // Tool for encoding VarInts:
        // https://gchq.github.io/CyberChef/#recipe=VarInt_Encode()To_Hex('Space',0)From_Hex('Auto'/disabled)VarInt_Decode(/disabled)&input=MTYwMTAzMTIwMg
        let timestamp = "a298b7fb05"; // 1601031202
        let prev_block = "046f4fe371f9acdc27c377f4adee84e93b11f89246a74dd77f1bf0856141da5c";
        let nonce = "FE394F12"; // 307182078
        let tx_hash = "77139305ea53cfe95cf7235d2fed6fca477395b019b98060acdbc0f8fb0b8b92"; // miner tx
        let count = "01";

        let input = from_hex(&format!("{versions}{timestamp}{prev_block}{nonce}{tx_hash}{count}")).unwrap();
        let key = from_hex("2aca6501719a5c7ab7d4acbc7cc5d277b57ad8c27c6830788c2d5a596308e5b1").unwrap();
        let rx = RandomXFactory::default();

        let (difficulty, hash) = get_random_x_difficulty(&input, &rx.create(&key, None, None).unwrap()).unwrap();
        assert_eq!(
            hash.to_hex(),
            "f68fbc8cc85bde856cd1323e9f8e6f024483038d728835de2f8c014ff6260000"
        );
        assert_eq!(difficulty.as_u64(), 430603);
    }

    #[test]
    fn test_extra_field_deserialize() {
        let bytes = vec![
            3, 33, 0, 149, 5, 198, 66, 174, 39, 113, 243, 68, 202, 221, 222, 116, 10, 209, 194, 56, 247, 252, 23, 248,
            28, 44, 81, 91, 44, 214, 211, 242, 3, 12, 70, 0, 0, 0, 1, 251, 88, 0, 0, 96, 49, 163, 82, 175, 205, 74,
            138, 126, 250, 226, 106, 10, 255, 139, 49, 41, 168, 110, 203, 150, 252, 208, 234, 140, 2, 17, 0, 0, 0, 0,
            0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ];
        let raw_extra_field = RawExtraField(bytes);
        let res = ExtraField::try_parse(&raw_extra_field);
        assert!(res.is_err());
        let field = res.unwrap_err();
        let mm_tag = SubField::MergeMining(
            VarInt(0),
            Hash::from_slice(
                hex::decode("9505c642ae2771f344caddde740ad1c238f7fc17f81c2c515b2cd6d3f2030c46")
                    .unwrap()
                    .as_slice(),
            ),
        );
        assert_eq!(field.0[0], mm_tag);
    }

    // ---------------------------------------------------------------------------------------------------------
    // GHSA-3qmx-q9pv-f3m4 item 3: the strict `MerkleTreeParameters` decoding gate.
    // ---------------------------------------------------------------------------------------------------------

    /// The block template every fixture below borrows a well formed Monero header and coinbase from.
    const TEST_BLOCK_TEMPLATE_BLOB: &str = "0c0c8cd6a0fa057fe21d764e7abf004e975396a2160773b93712bf6118c3b4959ddd8ee0f76aad0000000002e1ea2701ffa5ea2701d5a299e2abb002028eb3066ced1b2cc82ea046f3716a48e9ae37144057d5fb48a97f941225a1957b2b0106225b7ec0a6544d8da39abe68d8bd82619b4a7c5bdae89c3783b256a8fa47820208f63aa86d2e857f070000";
    const TEST_SEED_HASH: &str = "9f02e032f9b15d2aded991e0f68cc3c3427270b568b782e55fbd269ead0bad97";

    /// The old MainNet activation height of the strict-merkle-tree-params gate. Story 19.9: there is no gate; the
    /// heights around it are sampled to show the strict decoder holds at every height.
    const STRICT_DECODING_ACTIVATION: u64 = 350_000;

    /// The old Esmeralda (TestNet) activation height of the derived coinbase format. Story 19.9: there is no gate.
    const DERIVED_COINBASE_ACTIVATION: u64 = 900_000;

    /// A bit that no version of the decoder ever reads: the widest size field only takes the decoder up to bit 43.
    /// Setting it produces a varint that both decoders agree means the same thing, and that only the strict decoder
    /// can tell apart from the canonical form.
    const UNREAD_BIT: u64 = 1 << 50;

    /// The position `check_aux_chains` requires the Tari hash to sit at, recomputed here from the rule rather than
    /// borrowed from the function under test, so the fixture is independent of it.
    // The only arithmetic is `%`, and every caller passes a non-zero `number_of_chains`, so it cannot divide by zero.
    #[allow(clippy::arithmetic_side_effects)]
    fn expected_hash_position(genesis: &FixedHash, aux_nonce: u32, number_of_chains: u8) -> u32 {
        U256::from_little_endian(
            &Sha256::new()
                .chain_update(genesis)
                .chain_update(aux_nonce.to_le_bytes())
                .chain_update((109_u8).to_le_bytes())
                .finalize(),
        )
        .low_u32() %
            u32::from(number_of_chains)
    }

    /// Builds a two chain aux tree that `check_aux_chains` will accept: it searches for the nonce whose derived
    /// position matches where `tari_hash` actually sits in the tree, and the proof is a real two leaf proof, so its
    /// branch length and path bitmap also satisfy the aux-chain depth binding. Returns the nonce, the proof and the
    /// root.
    fn two_chain_aux_tree(tari_hash: &FixedHash, genesis: &FixedHash) -> (u32, MerkleProof, Hash) {
        let t_hash = Hash::from_slice(tari_hash.as_slice());
        let filler = Hash::from_slice(&[0x5au8; 32]);
        let aux_hashes = vec![t_hash, filler];
        let proof = create_merkle_proof(&aux_hashes, &t_hash).unwrap();
        // Asked for with the depth binding on, so a fixture that would trip that unrelated rule fails here rather
        // than inside the test it is used by.
        let (root, pos) = proof.calculate_root_with_pos(&t_hash, 2).unwrap();
        let aux_nonce = (0u32..10_000)
            .find(|n| expected_hash_position(genesis, *n, 2) == pos)
            .expect("a nonce landing on position {pos} exists well within 10 000 tries");
        (aux_nonce, proof, root)
    }

    /// A `MoneroPowData` whose only field `check_aux_chains` reads is the aux chain merkle proof. Everything else is
    /// taken from a real block template so the struct is well formed.
    fn pow_data_with_aux_proof(aux_chain_merkle_proof: MerkleProof) -> MoneroPowData {
        let bytes = hex::decode(TEST_BLOCK_TEMPLATE_BLOB).unwrap();
        let block = deserialize::<monero::Block>(&bytes[..]).unwrap();
        let coinbase_hash = block.miner_tx.hash();
        MoneroPowData {
            header: block.header,
            randomx_key: FixedByteArray::from_canonical_bytes(&from_hex(TEST_SEED_HASH).unwrap()).unwrap(),
            transaction_count: 1,
            merkle_root: Hash::null(),
            coinbase_merkle_proof: create_merkle_proof(&[coinbase_hash], &coinbase_hash).unwrap(),
            // Fed straight to `check_aux_chains`, which never reads the coinbase prefix.
            coinbase_prefix: CoinbasePrefix::Prefix(Vec::new().try_into().unwrap()),
            coinbase_tx_extra: block.miner_tx.prefix.extra,
            aux_chain_merkle_proof,
        }
    }

    /// GHSA-3qmx-q9pv-f3m4 item 3. `check_aux_chains` over a non-canonical varint and its canonical form: the
    /// canonical one is accepted (so the check is not simply rejecting everything) and the non-canonical one is
    /// refused, never as a ban. Story 19.9 (D-834): the name is history; Tari's legacy path, which accepted the
    /// non-canonical varint, is deleted, and that half of the differential cannot be written any more.
    #[test]
    fn check_aux_chains_gate_accepts_a_non_canonical_varint_only_on_the_legacy_path() {
        let tari_hash = FixedHash::from([0x11u8; 32]);
        let genesis = FixedHash::from([0x22u8; 32]);
        let (aux_nonce, proof, root) = two_chain_aux_tree(&tari_hash, &genesis);
        let monero_data = pow_data_with_aux_proof(proof);

        let canonical = MerkleTreeParameters::new(2, aux_nonce).unwrap().to_varint();
        let non_canonical = VarInt(canonical.0 | UNREAD_BIT);
        assert_ne!(canonical, non_canonical);

        let check = |params: VarInt| {
            check_aux_chains(&monero_data, params, &root, &tari_hash, &genesis, STRICT_DECODING_ACTIVATION)
        };

        // The canonical encoding is accepted, so the fixture really is a valid aux chain setup.
        assert!(check(canonical.clone()).is_ok(), "canonical");

        // The rejection is a `MerkleTreeParamsError` rather than the `ValidationError` every other rejection in
        // this function uses, because that variant is the one `get_ban_reason` maps to `None`. See the decode site.
        let err = check(non_canonical.clone()).unwrap_err();
        match &err {
            MergeMineError::MerkleTreeParamsError(MerkleTreeParametersError::NonCanonicalEncoding {
                varint,
                canonical: expected,
            }) => {
                assert_eq!(*varint, non_canonical.0);
                assert_eq!(*expected, canonical.0);
            },
            other => panic!("non-canonical must be rejected as a decode error, got {other:?}"),
        }
        assert!(
            err.get_ban_reason().is_none(),
            "a disagreement about merge mining parameters must never ban the relaying peer"
        );
    }

    /// GHSA-3qmx-q9pv-f3m4 item 3. The out-of-range aux chain count is a verification failure rather than a panic or
    /// a clamp.
    ///
    /// Not a differential test: Tari's legacy decoder (deleted by Story 19.9) saturated this varint to 255 chains. What
    /// is pinned is that the strict decoder surfaces it as a decode error rather than clamping it.
    #[test]
    fn check_aux_chains_treats_an_out_of_range_aux_chain_count_as_a_failure_on_the_strict_path() {
        let tari_hash = FixedHash::from([0x33u8; 32]);
        let genesis = FixedHash::from([0x44u8; 32]);
        let (_nonce, proof, root) = two_chain_aux_tree(&tari_hash, &genesis);
        let monero_data = pow_data_with_aux_proof(proof);

        // Size field 7 with every count bit set: 256 chains, which `number_of_chains` cannot hold.
        let out_of_range = VarInt((0b1111_1111u64 << 3) | 7);
        assert_eq!(
            MerkleTreeParameters::from_varint(out_of_range.clone()),
            Err(MerkleTreeParametersError::NumberOfChainsOutOfRange(256))
        );
        let err = check_aux_chains(&monero_data, out_of_range, &root, &tari_hash, &genesis, STRICT_DECODING_ACTIVATION)
            .unwrap_err();
        assert!(
            matches!(
                &err,
                MergeMineError::MerkleTreeParamsError(MerkleTreeParametersError::NumberOfChainsOutOfRange(256))
            ),
            "expected an out-of-range aux chain count rejection, got {err:?}"
        );
    }

    /// Story 12.7 (evidence O-2): the `number_of_chains == 0` refusal in `check_aux_chains` has NO wire value that reaches it, so it cannot
    /// be exercised by hand-writing a tag, and this test pins that fact instead of pretending otherwise. The decoder adds one to the raw
    /// count field (`count = raw + 1`, refusing 256; Tari's legacy decoder, deleted by Story 19.9, saturated at 255), `VarInt(0)` is the one-chain
    /// shortcut, and the encoder and `MerkleTreeParameters::new` refuse zero. So the refusal is defence in depth behind the decoders.
    /// If a future change to a decoder makes zero reachable, this test fails and the branch needs its own test then.
    ///
    /// The sweep: every size field (0..=7) crossed with the extreme and middle raw counts and nonces, the single-bit and the
    /// all-ones varints, and 20,000 pseudo random varints. Through the decoder and `check_aux_chains`.
    #[test]
    fn zero_chains_no_varint_reaches_the_zero_chain_refusal_in_check_aux_chains() {
        let tari_hash = FixedHash::from([0x66u8; 32]);
        let genesis = FixedHash::from([0x77u8; 32]);
        let (_nonce, proof, root) = two_chain_aux_tree(&tari_hash, &genesis);
        let monero_data = pow_data_with_aux_proof(proof);

        let mut varints: Vec<u64> = vec![0, 1, u64::MAX];
        varints.extend((0..64).map(|b| 1u64 << b));
        for size in 0u64..8 {
            for raw in [0u64, 1, 2, 127, 128, 254, 255] {
                for nonce in [0u64, 1, 0xdead_beef, 0x1_ffff_ffff] {
                    varints.push(size | (raw << 3) | (nonce << (4 + size)));
                }
            }
        }
        let mut x = 0x9e37_79b9_7f4a_7c15u64;
        for _ in 0..20_000 {
            // splitmix64: deterministic, and uniform enough for a sweep.
            x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = x;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            varints.push(z ^ (z >> 31));
        }

        for v in varints {
            if let Ok(p) = MerkleTreeParameters::from_varint(VarInt(v)) {
                assert!(p.number_of_chains() >= 1, "strict decoder, varint {v:#x}");
            }
            if let Err(MergeMineError::ValidationError(reason)) =
                check_aux_chains(&monero_data, VarInt(v), &root, &tari_hash, &genesis, STRICT_DECODING_ACTIVATION)
            {
                assert!(!reason.contains("zero aux chains"), "varint {v:#x} reached the zero-chain refusal: {reason}");
            }
        }
    }

    /// The other half of the same pin: nothing on the miner's side can WRITE a zero-chain tag either, so the by-hand tag the story asked for
    /// has no honest producer. The encoder refuses it by name, and so does the parameters constructor.
    #[test]
    fn zero_chains_the_encoder_and_the_parameters_constructor_refuse_a_zero_count() {
        let bytes = hex::decode(TEST_BLOCK_TEMPLATE_BLOB).unwrap();
        let mut block = deserialize::<monero::Block>(&bytes[..]).unwrap();
        let before = block.clone();
        let err = insert_aux_chain_mr_and_info_into_block(&mut block, [7u8; 32], 0, 0).unwrap_err();
        assert!(matches!(err, MergeMineError::ZeroAuxChains), "{err:?}");
        assert_eq!(block, before, "a refused insert leaves the block alone");
        assert_eq!(MerkleTreeParameters::new(0, 5), Err(MerkleTreeParametersError::NumberOfChainZero));
    }

    /// A header at `height` whose Monero coinbase carries a merge mining tag with a NON-CANONICAL varint.
    ///
    /// The aux chain setup itself is valid - including under the aux-chain depth binding - and the varint differs from
    /// the canonical one only in a bit the decoder never reads, so only canonicality refuses it. The coinbase merkle
    /// root is left deliberately invalid, so a header that gets *past* the aux chain check fails with
    /// `InvalidMerkleRoot` and one that does not fails earlier and differently. Returns the header and the genesis hash
    /// the aux tree was built against.
    fn non_canonical_header_at(rules: &BaseNodeConsensusManager, height: u64) -> (BlockHeader, FixedHash) {
        let mut block_header = BlockHeader {
            version: 0,
            height,
            prev_hash: FixedHash::zero(),
            timestamp: EpochTime::now(),
            output_mr: FixedHash::zero(),
            block_output_mr: FixedHash::zero(),
            output_smt_size: 0,
            kernel_mr: FixedHash::zero(),
            kernel_mmr_size: 0,
            input_mr: FixedHash::zero(),
            total_kernel_offset: Default::default(),
            total_script_offset: Default::default(),
            nonce: 0,
            pow: ProofOfWork::default(),
        };
        // The merge mining hash depends on the height, so the aux tree has to be rebuilt for each one.
        let tari_hash = block_header.merge_mining_hash();
        let genesis = FixedHash::from([0x66u8; 32]);
        let (aux_nonce, aux_chain_merkle_proof, root) = two_chain_aux_tree(&tari_hash, &genesis);

        let bytes = hex::decode(TEST_BLOCK_TEMPLATE_BLOB).unwrap();
        let mut block = deserialize::<monero::Block>(&bytes[..]).unwrap();
        insert_aux_chain_mr_and_info_into_block(&mut block, root, 2, aux_nonce).unwrap();
        // Rewrite the tag's varint into the non-canonical form: the same parameters, a different varint, so everything
        // downstream of the decode is untouched.
        let mut extra_field = ExtraField::try_parse(&block.miner_tx.prefix.extra).unwrap();
        for item in &mut extra_field.0 {
            if let SubField::MergeMining(params, hash) = item {
                *item = SubField::MergeMining(VarInt(params.0 | UNREAD_BIT), *hash);
            }
        }
        block.miner_tx.prefix.extra = extra_field.into();

        let coinbase_hash = block.miner_tx.hash();
        let coinbase = block.miner_tx.clone();
        let mut encoder_prefix = Vec::new();
        coinbase.prefix.version.consensus_encode(&mut encoder_prefix).unwrap();
        coinbase
            .prefix
            .unlock_time
            .consensus_encode(&mut encoder_prefix)
            .unwrap();
        coinbase.prefix.inputs.consensus_encode(&mut encoder_prefix).unwrap();
        coinbase.prefix.outputs.consensus_encode(&mut encoder_prefix).unwrap();
        // GHSA-3qmx-q9pv-f3m4: ask the same question the node will ask rather than hard coding an answer.
        let coinbase_prefix = match CoinbasePrefixMode::for_height(rules, height) {
            CoinbasePrefixMode::Derived => CoinbasePrefix::Prefix(encoder_prefix.try_into().unwrap()),
        };
        let monero_data = MoneroPowData {
            header: block.header,
            randomx_key: FixedByteArray::from_canonical_bytes(&from_hex(TEST_SEED_HASH).unwrap()).unwrap(),
            transaction_count: 1,
            // Deliberately wrong, so a header that gets past the aux chain check fails here instead.
            merkle_root: Hash::null(),
            coinbase_merkle_proof: create_merkle_proof(&[coinbase_hash], &coinbase_hash).unwrap(),
            coinbase_prefix,
            coinbase_tx_extra: block.miner_tx.prefix.extra,
            aux_chain_merkle_proof,
        };
        let mut serialized = Vec::new();
        monero_data.serialize(&mut serialized).unwrap();
        block_header.pow = ProofOfWork {
            pow_algo: PowAlgorithm::RandomXM,
            pow_data: PowData::try_from(serialized).unwrap(),
        };
        (block_header, genesis)
    }

    /// GHSA-3qmx-q9pv-f3m4 item 3. The *same* non-canonical Monero data is refused by the strict decoder at every
    /// height of every shipped network, as a `MerkleTreeParamsError` that names the fault and never bans. (Story 19.9:
    /// the name is history. Tari read a gate from `header.height` and accepted this below its activation height; the
    /// gate and the lenient decoder are deleted, so that half cannot be written. A header that gets PAST the aux chain
    /// check fails on the coinbase merkle root, which this fixture leaves invalid, so the two outcomes stay distinct.)
    #[test]
    fn verify_header_reads_the_strict_decoding_gate_from_the_header_height() {
        for network in [Network::LocalNet, Network::TestNet, Network::MainNet] {
            let rules = shipped_rules(network);
            for height in [1, STRICT_DECODING_ACTIVATION - 1, STRICT_DECODING_ACTIVATION] {
                let (header, genesis) = non_canonical_header_at(&rules, height);
                let err = verify_header(&header, &genesis, &rules).unwrap_err();
                match &err {
                    MergeMineError::MerkleTreeParamsError(inner) => {
                        assert!(
                            matches!(inner, MerkleTreeParametersError::NonCanonicalEncoding { .. }),
                            "{network} at {height}: expected a non-canonical encoding rejection, got {inner:?}"
                        );
                    },
                    other => panic!("{network} at {height}: expected the aux chain check to fail, got {other:?}"),
                }
                assert!(
                    !err.to_string().contains("was not found"),
                    "the tag was found and decoded; reporting it as missing misdirects whoever is on call: {err}"
                );
                // The regression guard that matters: this must NOT ban the peer. The relaying peer did not author the
                // varint and cannot alter it - it is committed to by the Monero proof of work.
                assert!(
                    err.get_ban_reason().is_none(),
                    "a disagreement about merge mining parameters must never ban the relaying peer"
                );
            }
        }
    }

    // -----------------------------------------------------------------------------------------------------------
    // GHSA-3qmx-q9pv-f3m4: the rules height, not the header's claim, selects the verifiers
    // -----------------------------------------------------------------------------------------------------------

    /// A Tari header at `tari_height` carrying otherwise valid merge mining pow data, with
    /// `aux_chain_merkle_proof` set to `aux_proof`. Returns the header and the hash to pass as the genesis block
    /// hash (which is unused at depth 0, where there is only one aux chain and therefore no position to derive).
    ///
    /// The coinbase prefix is written in the wire format `tari_height` calls for (the derived format, at every height
    /// of every AGC network since Story 19.9).
    fn merge_mined_header_with_aux_proof(
        rules: &BaseNodeConsensusManager,
        tari_height: u64,
        aux_proof: MerkleProof,
    ) -> (BlockHeader, FixedHash) {
        let blocktemplate_blob = "0c0c8cd6a0fa057fe21d764e7abf004e975396a2160773b93712bf6118c3b4959ddd8ee0f76aad0000000002e1ea2701ffa5ea2701d5a299e2abb002028eb3066ced1b2cc82ea046f3716a48e9ae37144057d5fb48a97f941225a1957b2b0106225b7ec0a6544d8da39abe68d8bd82619b4a7c5bdae89c3783b256a8fa47820208f63aa86d2e857f070000".to_string();
        let seed_hash = "9f02e032f9b15d2aded991e0f68cc3c3427270b568b782e55fbd269ead0bad97".to_string();
        let bytes = hex::decode(blocktemplate_blob).unwrap();
        let mut block = deserialize::<monero::Block>(&bytes[..]).unwrap();
        let mut block_header = BlockHeader::new(0);
        block_header.height = tari_height;

        // One aux chain, so `insert_aux_chain_mr_and_info_into_block` writes `SubField::MergeMining(VarInt(0), ..)`
        // - the depth 0 case this test is about. `merge_mining_hash` covers neither `pow` nor `pow_data`, so it
        // does not change when the pow data is attached below.
        let hash = block_header.merge_mining_hash();
        insert_aux_chain_mr_and_info_into_block(&mut block, hash, 1, 0).unwrap();

        let hashes = create_ordered_transaction_hashes_from_block(&block);
        let root = tree_hash(&hashes).unwrap();
        let coinbase_merkle_proof = create_merkle_proof(&hashes, &hashes[0]).unwrap();

        let coinbase = block.miner_tx.clone();
        let extra = coinbase.prefix.extra.clone();
        let mut encoder_prefix = Vec::new();
        coinbase.prefix.version.consensus_encode(&mut encoder_prefix).unwrap();
        coinbase
            .prefix
            .unlock_time
            .consensus_encode(&mut encoder_prefix)
            .unwrap();
        coinbase.prefix.inputs.consensus_encode(&mut encoder_prefix).unwrap();
        coinbase.prefix.outputs.consensus_encode(&mut encoder_prefix).unwrap();

        let coinbase_prefix = match CoinbasePrefixMode::for_height(rules, tari_height) {
            CoinbasePrefixMode::Derived => CoinbasePrefix::Prefix(encoder_prefix.try_into().unwrap()),
        };

        let monero_data = MoneroPowData {
            header: block.header,
            randomx_key: FixedByteArray::from_canonical_bytes(&from_hex(&seed_hash).unwrap()).unwrap(),
            transaction_count: u16::try_from(hashes.len()).unwrap(),
            merkle_root: root,
            coinbase_merkle_proof,
            coinbase_prefix,
            coinbase_tx_extra: extra,
            aux_chain_merkle_proof: aux_proof,
        };
        let mut serialized = Vec::new();
        monero_data.serialize(&mut serialized).unwrap();
        block_header.pow = ProofOfWork {
            pow_algo: PowAlgorithm::RandomXM,
            pow_data: PowData::try_from(serialized).unwrap(),
        };
        (block_header, hash)
    }

    /// The empty proof an honest single-aux-chain miner produces. `construct_monero_data` builds it with
    /// `create_merkle_proof` over a one-leaf tree, which is exactly this - and it is what `check_aux_chains`
    /// requires of a `VarInt(0)` tag once the aux-chain depth binding is active.
    fn honest_single_chain_aux_proof() -> MerkleProof {
        let leaf = vec![monero::Hash::from_slice(&[0x11; 32])];
        let proof = create_merkle_proof(&leaf, &leaf[0]).unwrap();
        assert!(
            proof.branch().is_empty() && proof.path() == 0,
            "an honest depth 0 proof carries nothing"
        );
        proof
    }

    /// The gossip gate half of the advisory follow up: the pre-validation gate looks at an unlinked header, so
    /// `header.height` is a peer's assertion. Selecting the rules from it let a peer name a pre-fork height and be
    /// handed the pre-fork verifiers - including the forgeable Keccak sponge - at zero cost.
    ///
    /// `verify_header_at_rules_height` is what lets the gate pick the rules from a height it can corroborate
    /// instead. Story 19.9 (D-834): Tari's pre-fork verifiers are deleted, so the coinbase format no longer differs by
    /// height; what the rules height still decides for the merge-mining checks is the extra field's bound. A two-entry
    /// schedule whose later entry (from `activation`) bounds the extra field below what an honest coinbase carries:
    /// the header claims height 0 and verifies at its claim, and the same bytes judged at the corroborated height are
    /// refused by the later entry's bound, so the height argument, not the header's own field, is what decides. Then
    /// an honest header verifies at its own height and at any higher rules height.
    #[test]
    fn the_rules_height_overrides_the_headers_claim() {
        let activation = DERIVED_COINBASE_ACTIVATION;
        {
            let network = Network::TestNet;
            let first = ConsensusConstantsBuilder::new(network).with_effective_from_height(0).build();
            let mut later = serde_json::to_value(
                ConsensusConstantsBuilder::new(network).with_effective_from_height(activation).build(),
            )
            .unwrap();
            later["max_extra_field_size"] = serde_json::json!(4);
            let later: ConsensusConstants = serde_json::from_value(later).unwrap();
            assert_eq!(later.max_extra_field_size(), 4);
            let rules = BaseNodeConsensusManager::builder(network)
                .add_consensus_constants(first)
                .add_consensus_constants(later)
                .build()
                .unwrap();
            let (header, gen_hash) = merge_mined_header_with_aux_proof(&rules, 0, honest_single_chain_aux_proof());
            // Believing the claim validates it.
            verify_header(&header, &gen_hash, &rules).unwrap();
            verify_header_at_rules_height(&header, &gen_hash, &rules, 0).unwrap();
            // The same bytes at the corroborated height are judged by that height's entry.
            let err = verify_header_at_rules_height(&header, &gen_hash, &rules, activation).unwrap_err();
            assert!(
                matches!(&err, MergeMineError::DeserializeError(t) if t.contains("is larger than allowed 4 bytes")),
                "{err}"
            );
        }
        let rules = shipped_rules(Network::TestNet);

        // A header judged at its own height validates, so the override is not simply rejecting everything:
        // `max(tip, claimed)` on an honest announcement is the claimed height.
        let (post_fork, gen_hash) =
            merge_mined_header_with_aux_proof(&rules, activation, honest_single_chain_aux_proof());
        verify_header_at_rules_height(&post_fork, &gen_hash, &rules, activation).unwrap();

        // A peer that lies the *other* way, claiming a height above our tip, gets rules at least as strict as
        // ours, never weaker - which is why taking the max is safe.
        let claimed = activation + 10;
        let (post_fork, gen_hash) = merge_mined_header_with_aux_proof(&rules, claimed, honest_single_chain_aux_proof());
        verify_header_at_rules_height(&post_fork, &gen_hash, &rules, max(activation, claimed)).unwrap();
    }

    /// Story 12.10 (M-3): a two-entry schedule, RandomX v1 from height 0 and `second` from `at`.
    fn rules_with_pow_variant(at: u64, second: PowVariant) -> BaseNodeConsensusManager {
        let network = Network::TestNet;
        let first = ConsensusConstantsBuilder::new(network)
            .with_pow_variant(PowVariant::RandomXv1)
            .with_effective_from_height(0)
            .build();
        let later = ConsensusConstantsBuilder::new(network)
            .with_pow_variant(second)
            .with_effective_from_height(at)
            .build();
        BaseNodeConsensusManager::builder(network)
            .add_consensus_constants(first)
            .add_consensus_constants(later)
            .build()
            .unwrap()
    }

    /// Story 19.2c: a one-entry schedule (from height 0) that schedules `scheduled` and names `first_v2` as the first Monero
    /// major version that names RandomX v2.
    fn rules_with_first_v2_major(first_v2: Option<u64>, scheduled: PowVariant) -> BaseNodeConsensusManager {
        let network = Network::TestNet;
        let only = ConsensusConstantsBuilder::new(network)
            .with_pow_variant(scheduled)
            .with_randomx_v2_first_major_version(first_v2)
            .with_effective_from_height(0)
            .build();
        BaseNodeConsensusManager::builder(network)
            .add_consensus_constants(only)
            .build()
            .unwrap()
    }

    /// The same header with the Monero header's `major_version` rewritten (the one field that selects the variant).
    /// Decodes without judging the version (Story 19.2c: `from_header_at_rules_height` now judges it, and the header
    /// being rewritten may be one the rules refuse).
    fn with_monero_major_version(
        mut header: BlockHeader,
        rules: &BaseNodeConsensusManager,
        major_version: u64,
    ) -> BlockHeader {
        let mode = CoinbasePrefixMode::for_height(rules, header.height);
        let bytes = header.pow.pow_data.to_vec();
        let mut data = MoneroPowData::deserialize_with_mode(&mut bytes.as_slice(), mode).unwrap();
        data.header.major_version = VarInt(major_version);
        let mut serialized = Vec::new();
        data.serialize(&mut serialized).unwrap();
        header.pow.pow_data = PowData::try_from(serialized).unwrap();
        header
    }

    /// Story 19.2c: the refusal by name for the version, as `(major_version, first_v2, scheduled)`, or `None`.
    fn version_refusal(err: &MergeMineError) -> Option<(u64, u64, &'static str)> {
        match err {
            MergeMineError::MoneroVersionRefused {
                major_version,
                first_v2,
                scheduled,
            } => Some((*major_version, *first_v2, *scheduled)),
            _ => None,
        }
    }

    // Story 19.2c: every test below that verifies a header of a Monero major version above the known maximum notes it in
    // the process-wide warning set, so they are `#[serial]` with the test that counts that set.
    #[test]
    #[serial_test::serial]
    fn pow_variant_dispatch_switches_at_the_scheduled_height_with_the_same_header_bytes() {
        const H: u64 = 50;
        let rules = rules_with_pow_variant(H, PowVariant::RandomXv2);
        let rx = RandomXFactory::default();

        // Below H: RandomX v1 verifies (the template's major_version is 12).
        let (below, gen_hash) = merge_mined_header_with_aux_proof(&rules, H - 1, honest_single_chain_aux_proof());
        monero_randomx_difficulty(&below, &rx, &gen_hash, &rules).unwrap();

        // At and above H: the SAME kind of header is dispatched to v2. It is refused by name (there is no v2 library),
        // which shows the dispatch switched at H. Story 19.2c: the entry names no Monero version, so the header's
        // `major_version` (12) is not refused for its number; the scheduled verifier is what refuses it.
        let (at, gen_hash) = merge_mined_header_with_aux_proof(&rules, H, honest_single_chain_aux_proof());
        let err = monero_randomx_difficulty(&at, &rx, &gen_hash, &rules).unwrap_err();
        assert!(matches!(err, MergeMineError::UnsupportedPowVariant(ref n) if n == "RandomXv2"), "{err}");

        // Story 19.2c (re-based): a header that names v2 THROUGH THE ENTRY (the entry names 17, the header carries 17)
        // reaches the v2 verifier and is refused as unsupported, by name. It used the old module constant.
        let named = rules_with_first_v2_major(Some(17), PowVariant::RandomXv2);
        let (at, gen_hash) = merge_mined_header_with_aux_proof(&named, H, honest_single_chain_aux_proof());
        let v2 = with_monero_major_version(at, &named, 17);
        let err = monero_randomx_difficulty(&v2, &rx, &gen_hash, &named).unwrap_err();
        assert!(matches!(err, MergeMineError::UnsupportedPowVariant(ref n) if n == "RandomXv2"), "{err}");

        // Both headers parse with the one format and carry the same Monero `major_version`; this checks the parsed field,
        // not the serialized bytes (no encoding code is touched).
        let (at, _) = merge_mined_header_with_aux_proof(&rules, H, honest_single_chain_aux_proof());
        assert_eq!(
            MoneroPowData::from_header_at_rules_height(&below, &rules, H - 1)
                .unwrap()
                .header
                .major_version,
            MoneroPowData::from_header_at_rules_height(&at, &rules, H).unwrap().header.major_version
        );
    }

    /// Story 19.2c (re-based): the refusal both ways is now `MoneroVersionRefused` with the entry naming 17 (it was a
    /// `ValidationError` against the module constant, a ban), and never a ban.
    #[test]
    fn pow_variant_a_major_version_that_disagrees_with_the_schedule_is_refused_both_ways() {
        let rx = RandomXFactory::default();
        // Scheduled v1, header names v2.
        let v1_rules = rules_with_first_v2_major(Some(17), PowVariant::RandomXv1);
        let (h, gen_hash) = merge_mined_header_with_aux_proof(&v1_rules, 10, honest_single_chain_aux_proof());
        let h = with_monero_major_version(h, &v1_rules, 17);
        let err = monero_randomx_difficulty(&h, &rx, &gen_hash, &v1_rules).unwrap_err();
        assert_eq!(version_refusal(&err), Some((17, 17, "RandomXv1")), "{err}");
        assert!(err.get_ban_reason().is_none(), "{err}");
        // Scheduled v2, header names v1 (the template's 12).
        let v2_rules = rules_with_first_v2_major(Some(17), PowVariant::RandomXv2);
        let (h, gen_hash) = merge_mined_header_with_aux_proof(&v2_rules, 10, honest_single_chain_aux_proof());
        let err = monero_randomx_difficulty(&h, &rx, &gen_hash, &v2_rules).unwrap_err();
        assert_eq!(version_refusal(&err), Some((12, 17, "RandomXv2")), "{err}");
        assert!(err.get_ban_reason().is_none(), "{err}");
    }

    #[test]
    fn pow_variant_a_caller_cannot_choose_another_height() {
        let rules = rules_with_pow_variant(50, PowVariant::RandomXv2);
        let rx = RandomXFactory::default();
        // A v1 header at a v1 height, judged by a caller that names a v2 height: the variant still comes from the
        // header's own height, so it still verifies under v1.
        let (h, gen_hash) = merge_mined_header_with_aux_proof(&rules, 10, honest_single_chain_aux_proof());
        monero_randomx_difficulty_at_rules_height(&h, &rx, &gen_hash, &rules, 1000).unwrap();
        // And a header at a v2 height cannot be rescued by naming a v1 height.
        let (h, gen_hash) = merge_mined_header_with_aux_proof(&rules, 60, honest_single_chain_aux_proof());
        let err = monero_randomx_difficulty_at_rules_height(&h, &rx, &gen_hash, &rules, 0).unwrap_err();
        assert!(err.to_string().contains("RandomXv2"), "{err}");
    }

    /// Story 19.2c (D-905 question 4, item 1). Wrong rule caught: the old `>= 17` branch (a version-17 header refused
    /// while no entry names a number), so the day Monero raises its version stops merge mining for nothing.
    #[test]
    #[serial_test::serial]
    fn story_19_2c_with_no_number_a_version_17_header_is_verified_under_v1() {
        let rules = rules_with_first_v2_major(None, PowVariant::RandomXv1);
        let rx = RandomXFactory::default();
        let (h, gen_hash) = merge_mined_header_with_aux_proof(&rules, 10, honest_single_chain_aux_proof());
        let control = with_monero_major_version(h.clone(), &rules, 16);
        monero_randomx_difficulty(&control, &rx, &gen_hash, &rules).unwrap();
        let v17 = with_monero_major_version(h, &rules, 17);
        let d = monero_randomx_difficulty(&v17, &rx, &gen_hash, &rules).unwrap();
        assert!(d.as_u64() >= 1, "a difficulty");
    }

    /// Story 19.2c (item 1). Wrong rule caught: any other threshold (a header refused for its number, whatever the
    /// number, while the entry names none).
    #[test]
    #[serial_test::serial]
    fn story_19_2c_with_no_number_no_major_version_is_refused_for_its_number() {
        let rules = rules_with_first_v2_major(None, PowVariant::RandomXv1);
        let rx = RandomXFactory::default();
        let (h, gen_hash) = merge_mined_header_with_aux_proof(&rules, 10, honest_single_chain_aux_proof());
        for m in [0u64, 1, 12, 16, 17, 18, 255, u64::MAX] {
            let header = with_monero_major_version(h.clone(), &rules, m);
            let got = monero_randomx_difficulty(&header, &rx, &gen_hash, &rules);
            assert!(got.is_ok(), "major_version {m}: {:?}", got.err().map(|e| e.to_string()));
            // The parse alone (the place the number is judged) refuses nothing either.
            MoneroPowData::from_header(&header, &rules).unwrap();
        }
    }

    /// Story 19.2c (item 2). Wrong rule caught: the old `ValidationError` (a ban class) for a version that disagrees with
    /// the schedule, or a refusal in one direction only.
    #[test]
    #[serial_test::serial]
    fn story_19_2c_with_a_number_the_refusal_is_by_name_both_ways_and_no_ban() {
        let rx = RandomXFactory::default();
        let v1 = rules_with_first_v2_major(Some(17), PowVariant::RandomXv1);
        let (h, gen_hash) = merge_mined_header_with_aux_proof(&v1, 10, honest_single_chain_aux_proof());
        for m in [17u64, 18] {
            let header = with_monero_major_version(h.clone(), &v1, m);
            let err = monero_randomx_difficulty(&header, &rx, &gen_hash, &v1).unwrap_err();
            assert_eq!(version_refusal(&err), Some((m, 17, "RandomXv1")), "{err}");
            assert!(err.get_ban_reason().is_none(), "{err}");
            assert_eq!(
                err.to_string(),
                format!(
                    "Monero header major_version {m} is not the variant this AGC height schedules (RandomXv1; RandomX v2 \
                     from major version 17)"
                )
            );
        }
        monero_randomx_difficulty(&with_monero_major_version(h, &v1, 16), &rx, &gen_hash, &v1).unwrap();

        let v2 = rules_with_first_v2_major(Some(17), PowVariant::RandomXv2);
        let (h, gen_hash) = merge_mined_header_with_aux_proof(&v2, 10, honest_single_chain_aux_proof());
        let err = monero_randomx_difficulty(&with_monero_major_version(h.clone(), &v2, 16), &rx, &gen_hash, &v2).unwrap_err();
        assert_eq!(version_refusal(&err), Some((16, 17, "RandomXv2")), "{err}");
        assert!(err.get_ban_reason().is_none(), "{err}");
        // The variant agrees and is v2: no verifier in this build, the unchanged refusal by name, also no ban.
        let err = monero_randomx_difficulty(&with_monero_major_version(h, &v2, 17), &rx, &gen_hash, &v2).unwrap_err();
        assert!(matches!(err, MergeMineError::UnsupportedPowVariant(ref n) if n == "RandomXv2"), "{err}");
        assert!(err.get_ban_reason().is_none(), "{err}");
    }

    /// Story 19.2c (items 1 and 3). Wrong rule caught: the caller choosing the verifier (the number read from the
    /// caller's `rules_height` rather than the header's own height), or a header below the number refused.
    #[test]
    #[serial_test::serial]
    fn story_19_2c_a_header_below_the_number_is_still_verified_under_v1() {
        let rx = RandomXFactory::default();
        let rules = rules_with_first_v2_major(Some(17), PowVariant::RandomXv1);
        let (h, gen_hash) = merge_mined_header_with_aux_proof(&rules, 10, honest_single_chain_aux_proof());
        for m in [16u64, 12] {
            monero_randomx_difficulty(&with_monero_major_version(h.clone(), &rules, m), &rx, &gen_hash, &rules).unwrap();
        }

        // Entry 0 names no number, the entry from 50 names 17; both schedule v1.
        let network = Network::TestNet;
        let rules = BaseNodeConsensusManager::builder(network)
            .add_consensus_constants(ConsensusConstantsBuilder::new(network).with_effective_from_height(0).build())
            .add_consensus_constants(
                ConsensusConstantsBuilder::new(network)
                    .with_randomx_v2_first_major_version(Some(17))
                    .with_effective_from_height(50)
                    .build(),
            )
            .build()
            .unwrap();
        // A version-17 header at height 10 (no number) is judged by its own height, whatever height the caller names.
        let (h, gen_hash) = merge_mined_header_with_aux_proof(&rules, 10, honest_single_chain_aux_proof());
        let h = with_monero_major_version(h, &rules, 17);
        monero_randomx_difficulty_at_rules_height(&h, &rx, &gen_hash, &rules, 1000).unwrap();
        // A version-17 header at height 60 (17 named) cannot be rescued by naming height 0.
        let (h, gen_hash) = merge_mined_header_with_aux_proof(&rules, 60, honest_single_chain_aux_proof());
        let h = with_monero_major_version(h, &rules, 17);
        let err = monero_randomx_difficulty_at_rules_height(&h, &rx, &gen_hash, &rules, 0).unwrap_err();
        assert_eq!(version_refusal(&err), Some((17, 17, "RandomXv1")), "{err}");
        let err = verify_header_at_rules_height(&h, &gen_hash, &rules, 0).unwrap_err();
        assert_eq!(version_refusal(&err), Some((17, 17, "RandomXv1")), "{err}");
    }

    /// Story 19.2c (item 3, D-912). Wrong rule caught: the version check placed after the cheap checks (an honest block
    /// of a new version would then be banned by a check written for the old format), or a version that excuses garbage
    /// below the number.
    #[test]
    #[serial_test::serial]
    fn story_19_2c_the_version_refusal_comes_before_the_cheap_checks_and_never_hides_a_bad_proof() {
        let rules = rules_with_first_v2_major(Some(17), PowVariant::RandomXv1);
        let rx = RandomXFactory::default();
        let (h, gen_hash) = merge_mined_header_with_aux_proof(&rules, 10, honest_single_chain_aux_proof());
        // The merge-mining tag is broken: the AGC header no longer hashes to what the Monero coinbase commits to.
        let mut broken = h.clone();
        broken.prev_hash = FixedHash::from([7u8; 32]);
        // The broken tag alone (version 12, below the number) is a ban-class refusal, as before.
        let err = verify_header(&broken, &gen_hash, &rules).unwrap_err();
        assert!(version_refusal(&err).is_none() && err.get_ban_reason().is_some(), "{err}");

        // Version 17 with the same broken tag: the version is judged first.
        let v17 = with_monero_major_version(broken.clone(), &rules, 17);
        let err = verify_header(&v17, &gen_hash, &rules).unwrap_err();
        assert_eq!(version_refusal(&err), Some((17, 17, "RandomXv1")), "{err}");
        let err = monero_randomx_difficulty(&v17, &rx, &gen_hash, &rules).unwrap_err();
        assert_eq!(version_refusal(&err), Some((17, 17, "RandomXv1")), "{err}");

        // Version 16 with the same broken tag: refused as before, a ban class (no version excuses it).
        let v16 = with_monero_major_version(broken, &rules, 16);
        let err = monero_randomx_difficulty(&v16, &rx, &gen_hash, &rules).unwrap_err();
        assert!(version_refusal(&err).is_none() && err.get_ban_reason().is_some(), "{err}");

        // A version-17 header whose coinbase prefix is not a Monero prefix the old format decodes: still the version
        // refusal, never the ban-class `NonCanonicalCoinbasePrefix` (the check precedes the prefix decode, D-912).
        let mode = CoinbasePrefixMode::for_height(&rules, h.height);
        assert_eq!(mode, CoinbasePrefixMode::Derived);
        let mut data = MoneroPowData::deserialize_with_mode(&mut h.pow.pow_data.to_vec().as_slice(), mode).unwrap();
        data.header.major_version = VarInt(17);
        data.coinbase_prefix = CoinbasePrefix::Prefix(vec![0xffu8; 7].try_into().unwrap());
        let mut serialized = Vec::new();
        data.serialize(&mut serialized).unwrap();
        let mut new_format = h.clone();
        new_format.pow.pow_data = PowData::try_from(serialized).unwrap();
        let err = verify_header(&new_format, &gen_hash, &rules).unwrap_err();
        assert_eq!(version_refusal(&err), Some((17, 17, "RandomXv1")), "{err}");
        // ...and the same bytes at version 16 are the ban-class refusal of the prefix.
        let old_format = with_monero_major_version(new_format, &rules, 16);
        let err = verify_header(&old_format, &gen_hash, &rules).unwrap_err();
        assert!(matches!(err, MergeMineError::NonCanonicalCoinbasePrefix(_)), "{err}");
        assert!(err.get_ban_reason().is_some(), "{err}");
    }

    /// Story 19.2c (item 4): the warning is node policy, once per distinct version, bounded. Wrong rule caught: a
    /// warning with no bound (a hostile peer spams the log or grows the set), or one made on a refusal path.
    #[test]
    #[serial_test::serial]
    fn story_19_2c_an_unknown_version_warns_once_and_the_set_is_bounded() {
        reset_unknown_monero_versions_for_test();
        assert!(!note_unknown_monero_version(MONERO_MAJOR_VERSION_KNOWN_MAX));
        assert!(!note_unknown_monero_version(0));
        assert!(note_unknown_monero_version(17));
        assert!(!note_unknown_monero_version(17), "once per distinct version");
        reset_unknown_monero_versions_for_test();
        let logged = (1001u64..=1009).filter(|m| note_unknown_monero_version(*m)).count();
        assert_eq!(logged, 8, "nine distinct values: eight logged");
        assert_eq!(unknown_monero_versions_for_test(), (1001u64..=1008).collect::<Vec<_>>());
        assert!(!note_unknown_monero_version(1009), "the ninth is not remembered");
        assert!(!unknown_monero_versions_for_test().contains(&1009));

        // A refusal path warns nothing: a header refused for its version, and garbage naming version 99.
        reset_unknown_monero_versions_for_test();
        let rules = rules_with_first_v2_major(Some(17), PowVariant::RandomXv1);
        let rx = RandomXFactory::default();
        let (h, gen_hash) = merge_mined_header_with_aux_proof(&rules, 10, honest_single_chain_aux_proof());
        let refused = with_monero_major_version(h.clone(), &rules, 77);
        monero_randomx_difficulty(&refused, &rx, &gen_hash, &rules).unwrap_err();
        let none_rules = rules_with_first_v2_major(None, PowVariant::RandomXv1);
        let mut garbage = with_monero_major_version(h.clone(), &none_rules, 99);
        garbage.prev_hash = FixedHash::from([7u8; 32]);
        verify_header(&garbage, &gen_hash, &none_rules).unwrap_err();
        assert!(unknown_monero_versions_for_test().is_empty(), "a refused header warns nothing");
        // Story 19.9 (DW-2292): a header of an unknown version that passes the cheap checks warns NOTHING here either: its
        // work has not been compared with the target. The note is taken by the chain state once the work clears it
        // (`dw2292_a_header_refused_for_seed_budget_or_low_work_takes_no_warning_slot`, `agc_state/tests/story_19_9.rs`).
        let (h, gen_hash) = merge_mined_header_with_aux_proof(&none_rules, 10, honest_single_chain_aux_proof());
        let ok = with_monero_major_version(h, &none_rules, 99);
        verify_header(&ok, &gen_hash, &none_rules).unwrap();
        verify_header(&ok, &gen_hash, &none_rules).unwrap();
        assert!(unknown_monero_versions_for_test().is_empty(), "the cheap checks alone take no warning slot");
        reset_unknown_monero_versions_for_test();
    }

    /// Story 4.2: AGC rides beside Tari in ONE Monero coinbase, through P2Pool's multi-aux-chain merge-mining tag
    /// (SChernykh/p2pool `docs/MERGE_MINING.MD`), which is what this file implements and what both chains verify with.
    ///
    /// Everything here goes through the same functions a merge miner and a node use:
    /// `insert_aux_chain_mr_and_info_into_block` writes the tag, `construct_monero_data` builds each chain's pow
    /// data (its slice of the aux merkle tree), and `verify_header` is the check a node runs on a block it is
    /// handed. The only code written here is the slot rule (`SHA256(unique_id | nonce | "m") % N`), from the spec,
    /// so that the tests do not merely mirror `check_aux_chains`. The live version of the same claims, against a
    /// real Tari node and a real `agc_node`, is `testnet/scripts/dual_aux.sh`.
    ///
    /// Every test here is `#[serial]`: a header's hashes are domain-separated by the *current network*, which the
    /// genesis tests switch through a process-wide environment variable, so a test that builds a header and then
    /// verifies it must not overlap them.
    mod dual_aux_merge_mining {
        use integer_encoding::VarIntWriter;
        use serial_test::serial;

        use super::*;
        use crate::proof_of_work::monero_rx::merkle_tree::MerkleProof;

        const BLOCKTEMPLATE_BLOB: &str = "0c0c8cd6a0fa057fe21d764e7abf004e975396a2160773b93712bf6118c3b4959ddd8ee0f76aad0000000002e1ea2701ffa5ea2701d5a299e2abb002028eb3066ced1b2cc82ea046f3716a48e9ae37144057d5fb48a97f941225a1957b2b0106225b7ec0a6544d8da39abe68d8bd82619b4a7c5bdae89c3783b256a8fa47820208f63aa86d2e857f070000";
        const SEED_HASH: &str = "9f02e032f9b15d2aded991e0f68cc3c3427270b568b782e55fbd269ead0bad97";

        /// Two chains' unique ids: arbitrary, distinct 32-byte values. (`FixedHash::zero()` and the like would do;
        /// these are not, so a mix-up between them and a default value cannot pass.)
        fn agc_id() -> FixedHash {
            FixedHash::from([0xA6; 32])
        }

        fn tari_id() -> FixedHash {
            FixedHash::from([0x7A; 32])
        }

        /// P2Pool's `get_aux_slot`, from the spec: the chain's leaf is `SHA256(unique_id | nonce (4 bytes LE) | "m") %
        /// N`.
        fn slot(unique_id: &FixedHash, nonce: u32, n: u8) -> u32 {
            if n <= 1 {
                return 0;
            }
            let digest = Sha256::new()
                .chain_update(unique_id.as_slice())
                .chain_update(nonce.to_le_bytes())
                .chain_update([b'm'])
                .finalize();
            u32::from_le_bytes([digest[0], digest[1], digest[2], digest[3]]) % u32::from(n)
        }

        /// P2Pool's `find_aux_nonce`: the smallest nonce that gives every chain a slot of its own (and passes `also`).
        fn find_nonce(ids: &[FixedHash], also: impl Fn(u32) -> bool) -> u32 {
            let n = u8::try_from(ids.len()).unwrap();
            (0u32..10_000)
                .find(|nonce| {
                    let mut slots: Vec<u32> = ids.iter().map(|id| slot(id, *nonce, n)).collect();
                    slots.sort_unstable();
                    slots.dedup();
                    slots.len() == ids.len() && also(*nonce)
                })
                .expect("a nonce that separates the chains")
        }

        /// The tag for these chains (a claimed unique id and the hash each commits to): count, nonce, the hashes in
        /// slot order and their root.
        #[derive(Clone)]
        struct Tag {
            n: u8,
            nonce: u32,
            ordered: Vec<monero::Hash>,
            root: monero::Hash,
        }

        fn tag_for(chains: &[(FixedHash, monero::Hash)], also: impl Fn(u32) -> bool) -> Tag {
            let n = u8::try_from(chains.len()).unwrap();
            let ids: Vec<FixedHash> = chains.iter().map(|(id, _)| *id).collect();
            let nonce = if n == 1 { 0 } else { find_nonce(&ids, also) };
            let mut ordered = vec![monero::Hash::null(); usize::from(n)];
            for (id, hash) in chains {
                ordered[slot(id, nonce, n) as usize] = *hash;
            }
            tag_over(n, nonce, ordered)
        }

        fn tag_over(n: u8, nonce: u32, ordered: Vec<monero::Hash>) -> Tag {
            let root = if ordered.len() == 1 {
                ordered[0]
            } else {
                tree_hash(&ordered).unwrap()
            };
            Tag {
                n,
                nonce,
                ordered,
                root,
            }
        }

        /// A Tari-shaped header at `height`; `salt` makes each chain's merge mining hash its own.
        fn header(height: u64, salt: u8) -> (BlockHeader, monero::Hash) {
            let mut header = BlockHeader::new(0);
            header.height = height;
            header.prev_hash = FixedHash::from([salt; 32]);
            // **Pinned (DW-121).** `BlockHeader::new` stamps the wall clock, and the merge-mining hash covers the timestamp: a
            // header built for the tag and the same header rebuilt for `honest()` a few milliseconds later differed whenever a
            // second boundary fell between them, so "could not find tari hash in ordered aux chain hashes" (about 3 runs in
            // 100 alone, far more under load).
            header.timestamp = tari_utilities::epoch_time::EpochTime::from(1_700_000_000);
            let hash = monero::Hash::from_slice(header.merge_mining_hash().as_slice());
            (header, hash)
        }

        /// One Monero block with `tag` in its coinbase, written by the function every merge miner uses.
        fn monero_block_with(tag: &Tag) -> monero::Block {
            let bytes = hex::decode(BLOCKTEMPLATE_BLOB).unwrap();
            let mut block = deserialize::<monero::Block>(&bytes[..]).unwrap();
            insert_aux_chain_mr_and_info_into_block(&mut block, tag.root.as_bytes(), tag.n, tag.nonce).unwrap();
            block
        }

        /// The header a chain would put on the wire for this Monero block: its pow data is `construct_monero_data` over
        /// `proof_ordered` (the honest ordered hashes, or a deliberately wrong list), optionally tampered with
        /// afterwards.
        fn header_with_pow(
            rules: &BaseNodeConsensusManager,
            mut header: BlockHeader,
            block: &monero::Block,
            proof_ordered: &[monero::Hash],
            tamper: impl FnOnce(&mut MoneroPowData),
        ) -> BlockHeader {
            let mm_hash = header.merge_mining_hash();
            let mut data = construct_monero_data(
                block.clone(),
                FixedByteArray::from_canonical_bytes(&from_hex(SEED_HASH).unwrap()).unwrap(),
                AuxChainHashes::try_from(proof_ordered.to_vec()).unwrap(),
                mm_hash,
                CoinbasePrefixMode::for_height(rules, header.height),
            )
            .unwrap();
            tamper(&mut data);
            let mut serialized = Vec::new();
            data.serialize(&mut serialized).unwrap();
            header.pow = ProofOfWork {
                pow_algo: PowAlgorithm::RandomXM,
                pow_data: PowData::try_from(serialized).unwrap(),
            };
            header
        }

        fn honest(
            rules: &BaseNodeConsensusManager,
            header: BlockHeader,
            block: &monero::Block,
            tag: &Tag,
        ) -> BlockHeader {
            header_with_pow(rules, header, block, &tag.ordered, |_| {})
        }

        /// The tag as a node reads it back out of the coinbase: how many chains, the nonce, the root.
        fn read_tag(block: &monero::Block) -> (u8, u32, monero::Hash) {
            let extra = ExtraField::try_parse(&block.miner_tx.prefix.extra).unwrap();
            let tags: Vec<_> = extra
                .0
                .into_iter()
                .filter_map(|f| {
                    if let SubField::MergeMining(d, h) = f {
                        Some((d, h))
                    } else {
                        None
                    }
                })
                .collect();
            assert_eq!(tags.len(), 1, "exactly one merge mining tag");
            let (depth, root) = tags[0].clone();
            if depth == VarInt(0) {
                return (1, 0, root);
            }
            let p = MerkleTreeParameters::from_varint(depth).unwrap();
            (p.number_of_chains(), p.aux_nonce(), root)
        }

        fn rules() -> BaseNodeConsensusManager {
            let rules = BaseNodeConsensusManager::builder(Network::LocalNet).build().unwrap();
            let constants = rules.consensus_constants(1);
            assert!(
                constants.aux_chain_merkle_proof_depth_binding() && constants.strict_merkle_tree_parameter_decoding(),
                "AGC's localnet has every hardening of the tag live from height 0"
            );
            rules
        }

        /// `verify_header` must refuse, and for the aux-chain reason (not, say, a malformed coinbase): the message says
        /// so.
        fn assert_refused(what: &str, result: Result<MoneroPowData, MergeMineError>, reason: &str) {
            match result {
                Ok(_) => panic!("{what}: accepted"),
                Err(MergeMineError::ValidationError(message)) => {
                    assert!(
                        message.contains(reason),
                        "{what}: refused, but for '{message}', not '{reason}'"
                    )
                },
                Err(other) => {
                    panic!("{what}: refused with {other:?}, not an aux-chain ValidationError containing '{reason}'")
                },
            }
        }

        /// The spec's headline: one Monero block whose coinbase carries both hashes is accepted by both chains, and
        /// each chain's accepted header proves work of that same Monero block.
        #[test]
        #[serial]
        fn merge_mining_one_monero_block_carries_tari_and_agc_and_both_accept() {
            let rules = rules();
            let (h_agc, mm_agc) = header(1, 1);
            let (h_tari, mm_tari) = header(1, 2);
            let tag = tag_for(&[(agc_id(), mm_agc), (tari_id(), mm_tari)], |_| true);
            assert_eq!(tag.n, 2);
            let block = monero_block_with(&tag);

            // The tag in the coinbase is P2Pool's: two chains, the nonce that separates them, the root of both hashes.
            assert_eq!(read_tag(&block), (2, tag.nonce, tag.root));
            assert_ne!(slot(&agc_id(), tag.nonce, 2), slot(&tari_id(), tag.nonce, 2));
            assert_eq!(tag.root, tree_hash(&[tag.ordered[0], tag.ordered[1]]).unwrap());

            let agc = honest(&rules, h_agc, &block, &tag);
            let tari = honest(&rules, h_tari, &block, &tag);
            let agc_pow = verify_header(&agc, &agc_id(), &rules).expect("AGC takes its block");
            let tari_pow = verify_header(&tari, &tari_id(), &rules).expect("Tari takes its block");
            assert_eq!(
                agc_pow.to_blockhashing_blob(),
                tari_pow.to_blockhashing_blob(),
                "both chains' pow data name one Monero block"
            );
            // Each chain got a merkle path of its own: the other chain's hash is its sibling.
            assert_ne!(
                agc_pow.aux_chain_merkle_proof.branch(),
                tari_pow.aux_chain_merkle_proof.branch()
            );
            assert_eq!(agc_pow.aux_chain_merkle_proof.branch(), &[mm_tari]);
            assert_eq!(tari_pow.aux_chain_merkle_proof.branch(), &[mm_agc]);

            // Neither chain's id makes the other's block valid: swapped ids refuse whenever the slots differ (they do).
            assert_refused(
                "Tari's block under AGC's id",
                verify_header(&tari, &agc_id(), &rules),
                "assigned position",
            );
            assert_refused(
                "AGC's block under Tari's id",
                verify_header(&agc, &tari_id(), &rules),
                "assigned position",
            );
        }

        /// The same holds for every nonce a pool might land on, in every order, and for more chains than two (up to
        /// eight: the tag's width field, the bits that carry the chain count, is 1, 2 and 3 bits across these).
        #[test]
        #[serial]
        fn merge_mining_every_leaf_order_of_two_chains_and_more_is_accepted() {
            let rules = rules();
            let ids = [
                agc_id(),
                tari_id(),
                FixedHash::from([0x33; 32]),
                FixedHash::from([0x44; 32]),
                FixedHash::from([0x55; 32]),
                FixedHash::from([0x66; 32]),
                FixedHash::from([0x77; 32]),
                FixedHash::from([0x88; 32]),
            ];
            for n in [2usize, 3, 4, 5, 6, 8] {
                let count = u8::try_from(n).unwrap();
                // Walk the separating nonces in turn, so every chain turns up in more than one leaf. What is recorded is
                // the slot each chain got (the layout), not the nonce: two nonces are two layouts only if a slot moved.
                let mut layouts = std::collections::BTreeSet::new();
                let mut agc_leaves = std::collections::BTreeSet::new();
                let mut skip = 0u32;
                for _ in 0..6 {
                    let chains: Vec<(FixedHash, monero::Hash)> = (0..n)
                        .map(|i| (ids[i], header(1, 10 + u8::try_from(i).unwrap()).1))
                        .collect();
                    let tag = tag_for(&chains, |nonce| nonce >= skip);
                    skip = tag.nonce + 1;
                    let layout: Vec<u32> = ids.iter().take(n).map(|id| slot(id, tag.nonce, count)).collect();
                    agc_leaves.insert(layout[0]);
                    layouts.insert(layout);
                    let block = monero_block_with(&tag);
                    assert_eq!(read_tag(&block), (count, tag.nonce, tag.root));
                    for (i, id) in ids.iter().take(n).enumerate() {
                        let h = honest(&rules, header(1, 10 + u8::try_from(i).unwrap()).0, &block, &tag);
                        verify_header(&h, id, &rules)
                            .unwrap_or_else(|e| panic!("n={n} nonce={} chain {i}: {e}", tag.nonce));
                    }
                }
                assert!(layouts.len() > 1, "n={n}: the sweep only ever saw one layout: {layouts:?}");
                assert!(agc_leaves.len() > 1, "n={n}: AGC was only ever in one leaf: {agc_leaves:?}");
            }
        }

        /// I/O matrix row 2: a Monero block with AGC's tag alone. Tari's proxy writes exactly this shape for Tari,
        /// AGC's for AGC (Story 4.1: every block of the private network). Tari does not take it, and AGC does
        /// not take Tari's.
        #[test]
        #[serial]
        fn merge_mining_agc_alone_is_accepted_and_is_not_taris_block() {
            let rules = rules();
            let (h_agc, mm_agc) = header(1, 1);
            let (h_tari, mm_tari) = header(1, 2);

            let tag = tag_for(&[(agc_id(), mm_agc)], |_| true);
            assert_eq!(tag.n, 1);
            let block = monero_block_with(&tag);
            assert_eq!(
                read_tag(&block),
                (1, 0, mm_agc),
                "one chain: the tag is the plain form, and the root is the hash itself"
            );
            let agc = honest(&rules, h_agc.clone(), &block, &tag);
            verify_header(&agc, &agc_id(), &rules).expect("AGC alone");

            // The same Monero block is worthless to a chain whose hash is not in it: the best a pool could hand Tari is
            // the proof of a one-leaf tree over Tari's own hash.
            let tari = header_with_pow(&rules, h_tari.clone(), &block, &[mm_tari], |_| {});
            assert_refused(
                "AGC's block handed to Tari",
                verify_header(&tari, &tari_id(), &rules),
                "reconstructs root",
            );

            // And a block a Tari-only pool made, handed to AGC.
            let tari_tag = tag_for(&[(tari_id(), mm_tari)], |_| true);
            let tari_block = monero_block_with(&tari_tag);
            verify_header(&honest(&rules, h_tari, &tari_block, &tari_tag), &tari_id(), &rules).expect("Tari alone");
            let agc_on_taris = header_with_pow(&rules, h_agc, &tari_block, &[mm_agc], |_| {});
            assert_refused(
                "Tari's block handed to AGC",
                verify_header(&agc_on_taris, &agc_id(), &rules),
                "reconstructs root",
            );
        }

        /// I/O matrix, the negative case: a block tagged for a different aux chain is refused by AGC.
        #[test]
        #[serial]
        fn merge_mining_a_block_tagged_for_another_chain_is_refused_by_agc() {
            let rules = rules();
            let (h_agc, mm_agc) = header(1, 1);
            let (_, mm_tari) = header(1, 2);

            // (a) The pool believed AGC's unique id was another one. The nonce is chosen so that other id's slot is not
            // AGC's.
            let wrong = FixedHash::from([0x5E; 32]);
            let tag = tag_for(&[(wrong, mm_agc), (tari_id(), mm_tari)], |nonce| {
                slot(&wrong, nonce, 2) != slot(&agc_id(), nonce, 2)
            });
            assert_ne!(slot(&wrong, tag.nonce, 2), slot(&agc_id(), tag.nonce, 2));
            let block = monero_block_with(&tag);
            // Under the id the pool used, the block is fine: nothing else is wrong with it.
            verify_header(&honest(&rules, h_agc.clone(), &block, &tag), &wrong, &rules)
                .expect("valid for the id the pool used");
            assert_refused(
                "AGC's hash placed by another id",
                verify_header(&honest(&rules, h_agc.clone(), &block, &tag), &agc_id(), &rules),
                "assigned position",
            );

            // (b) A tag with no AGC leaf at all: two other chains. The most plausible forgery is the proof of a
            // relabelled tree.
            let third = FixedHash::from([0x66; 32]);
            let tag = tag_for(
                &[(tari_id(), mm_tari), (third, monero::Hash::from_slice(&[0x66; 32]))],
                |_| true,
            );
            let block = monero_block_with(&tag);
            let mut relabelled = tag.ordered.clone();
            relabelled[slot(&agc_id(), tag.nonce, 2) as usize] = mm_agc;
            let refused = header_with_pow(&rules, h_agc.clone(), &block, &relabelled, |_| {});
            assert_refused(
                "a tag without AGC",
                verify_header(&refused, &agc_id(), &rules),
                "reconstructs root",
            );

            // (c) A tag for Tari alone, at Tari's plain-form single-chain tag.
            let tag = tag_for(&[(tari_id(), mm_tari)], |_| true);
            let block = monero_block_with(&tag);
            let refused = header_with_pow(&rules, h_agc, &block, &[mm_agc], |_| {});
            assert_refused(
                "a tag for Tari alone",
                verify_header(&refused, &agc_id(), &rules),
                "reconstructs root",
            );
        }

        /// The spec's other negative: an aux block whose merge-mining proof does not tie to the Monero coinbase is
        /// refused, for a tag whose AGC leaf is the left leaf and for one where it is the right leaf.
        #[test]
        #[serial]
        fn merge_mining_a_merkle_path_that_does_not_tie_to_the_coinbase_is_refused() {
            let rules = rules();
            let (h_agc, mm_agc) = header(1, 1);
            let (_, mm_tari) = header(1, 2);
            let decoy = monero::Hash::from_slice(&[0xDE; 32]);

            let mut leaves_seen = std::collections::BTreeSet::new();
            for want_slot in [0u32, 1] {
                let tag = tag_for(&[(agc_id(), mm_agc), (tari_id(), mm_tari)], |nonce| {
                    slot(&agc_id(), nonce, 2) == want_slot
                });
                let s = slot(&agc_id(), tag.nonce, 2) as usize;
                leaves_seen.insert(s);
                let block = monero_block_with(&tag);
                let verdict = |what: &str, h: BlockHeader, reason: &str| {
                    assert_refused(what, verify_header(&h, &agc_id(), &rules), reason);
                };
                // Control: the same block, the honest path.
                verify_header(&honest(&rules, h_agc.clone(), &block, &tag), &agc_id(), &rules).unwrap();

                // The sibling is not the other chain's hash.
                let mut sibling = tag.ordered.clone();
                sibling[1 - s] = decoy;
                verdict(
                    "wrong sibling",
                    header_with_pow(&rules, h_agc.clone(), &block, &sibling, |_| {}),
                    "reconstructs root",
                );

                // The path bitmap names the other leaf.
                let mut swapped = tag.ordered.clone();
                swapped.swap(0, 1);
                verdict(
                    "wrong leaf position",
                    header_with_pow(&rules, h_agc.clone(), &block, &swapped, |_| {}),
                    "assigned position",
                );

                // The branch is empty, though two chains need one hash.
                verdict(
                    "branch dropped",
                    header_with_pow(&rules, h_agc.clone(), &block, &[mm_agc], |_| {}),
                    "branch length",
                );

                // The branch is too long: a proof from a four-leaf tree.
                let four = [mm_agc, mm_tari, decoy, monero::Hash::from_slice(&[0xAD; 32])];
                let mut long = four.to_vec();
                long.swap(0, s); // keep the leaf in AGC's slot so only the depth is wrong
                verdict(
                    "branch too long",
                    header_with_pow(&rules, h_agc.clone(), &block, &long, |_| {}),
                    "branch length",
                );

                // A bit set above the branch: never read, so it would be free block-hash malleability.
                let malleable = header_with_pow(&rules, h_agc.clone(), &block, &tag.ordered, |data| {
                    data.aux_chain_merkle_proof = wire_proof(
                        data.aux_chain_merkle_proof.branch(),
                        data.aux_chain_merkle_proof.path() | 0b1000,
                    );
                });
                verdict("unread path bit", malleable, "bits set at or above the branch length");

                // The tag's root is not the tree the proof belongs to (the coinbase commits to something else).
                let elsewhere = tag_over(2, tag.nonce, vec![decoy, monero::Hash::from_slice(&[0xAD; 32])]);
                let other_block = monero_block_with(&elsewhere);
                verdict(
                    "the coinbase commits to another tree",
                    header_with_pow(&rules, h_agc.clone(), &other_block, &tag.ordered, |_| {}),
                    "reconstructs root",
                );
            }
            assert_eq!(leaves_seen.len(), 2, "both leaf positions were exercised");
        }

        /// A proof built the way one arrives - through Borsh - as `aux_chain_depth_binding::wire_proof` does.
        fn wire_proof(branch: &[monero::Hash], path_bitmap: u32) -> MerkleProof {
            let mut buf = Vec::new();
            buf.write_varint(branch.len()).unwrap();
            for hash in branch {
                buf.extend_from_slice(hash.as_bytes());
            }
            buf.write_varint(path_bitmap).unwrap();
            MerkleProof::deserialize(&mut buf.as_slice()).unwrap()
        }

        /// The tag's encoding is P2Pool's, checked against the spec's bit layout rather than against `to_varint`:
        /// bits 0..2 hold `N-1` (the width, in bits, of the chain count), then `n_aux_chains - 1`, then the 32-bit
        /// nonce. For two chains the count needs one bit, so the parameters are `(nonce << 4) | (1 << 3) | 0`.
        #[test]
        #[serial]
        fn merge_mining_the_two_chain_tag_parameters_are_the_p2pool_layout() {
            for nonce in [0u32, 1, 5, 4242, u32::MAX] {
                let expected = (u64::from(nonce) << 4) | (1 << 3);
                assert_eq!(
                    MerkleTreeParameters::new(2, nonce).unwrap().to_varint(),
                    VarInt(expected),
                    "nonce {nonce}"
                );
                assert_eq!(
                    MerkleTreeParameters::from_varint(VarInt(expected)).unwrap().aux_nonce(),
                    nonce
                );
            }
            // Three and four chains: the count is 2 or 3, in two bits (width field 1): `(nonce << 5) | ((n-1) << 3) |
            // 1`.
            for (n, nonce) in [(3u8, 7u32), (4, 9)] {
                let expected = (u64::from(nonce) << 5) | (u64::from(n - 1) << 3) | 1;
                assert_eq!(
                    MerkleTreeParameters::new(n, nonce).unwrap().to_varint(),
                    VarInt(expected)
                );
            }
        }
    }

    /// Story 18.12 (DR-14): a five-byte VarInt length claiming 32 MiB, in a short field, reserves no more than the field holds (the old decode reserved
    /// the claim first), and the bounded parse accepts and refuses EXACTLY what `ExtraField::try_parse` does, partial results included.
    #[test]
    fn a_five_byte_length_claiming_32_mib_reserves_no_more_than_the_field_holds() {
        use monero::blockdata::transaction::{ExtraField, RawExtraField};

        use super::{try_parse_extra_bounded, try_parse_extra_bounded_counting};
        // VarInt of 33,554,432 (32 MiB) is five bytes: 0x80 0x80 0x80 0x80 0x10.
        let claim = [0x80u8, 0x80, 0x80, 0x80, 0x10];
        let mut cases: Vec<Vec<u8>> = Vec::new();
        for tag in [0x02u8, 0x04, 0xde] {
            let mut f = vec![tag];
            f.extend_from_slice(&claim);
            f.extend_from_slice(&[7u8; 20]);
            cases.push(f); // X1: claims 32 MiB, holds 20 bytes
            let mut g = vec![tag];
            g.extend_from_slice(&claim);
            cases.push(g); // nothing after the length
        }
        // X2: five claims in a 200-byte field.
        let mut five = Vec::new();
        for _ in 0..5 {
            five.push(0x02);
            five.extend_from_slice(&claim);
            five.extend_from_slice(&[1u8; 30]);
        }
        cases.push(five);
        // X0: honest shapes, and a spread of truncated and odd ones.
        cases.push(vec![0x01; 33]);
        cases.push([&[0x02u8, 3][..], &[9, 9, 9][..]].concat());
        cases.push([&[0x02u8, 3][..], &[9, 9][..]].concat());
        cases.push([&[0x04u8, 2][..], &[5u8; 64][..]].concat());
        cases.push([&[0x04u8, 2][..], &[5u8; 40][..]].concat());
        cases.push([&[0xdeu8, 1, 4][..], &[0x00, 0x00, 0x00][..]].concat());
        cases.push(vec![0x02, 0x80]);
        cases.push(vec![0x02, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01]);
        cases.push(vec![0x07, 0x02, 0x00]);
        cases.push([&[0x03u8, 33, 0][..], &[2u8; 32][..], &[0x02, 1, 0xaa][..]].concat());
        let mut seed = 0x1234_5678u32;
        for _ in 0..300 {
            let mut f = Vec::new();
            let n = (seed % 40) as usize;
            for _ in 0..n {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                f.push([0x00, 0x01, 0x02, 0x03, 0x04, 0xde, 0x05, 0x80, 0x10][(seed >> 24) as usize % 9] ^ if seed % 5 == 0 { (seed >> 16) as u8 } else { 0 });
            }
            cases.push(f);
        }
        for c in cases {
            let raw = RawExtraField(c.clone());
            assert_eq!(ExtraField::try_parse(&raw), try_parse_extra_bounded(&raw), "same accept/refuse and same partial parse for {c:02x?}");
            let (_, peak) = try_parse_extra_bounded_counting(&raw);
            assert!(peak <= 2 * c.len() + 8, "capacity {peak} exceeds twice the {} bytes present (+8) for {c:02x?}", c.len());
        }
    }
}

/// Story 26.9: the one-tag chain check of a real proof, and every way to miss it.
pub(crate) fn kat_aux_chains(
    k: &mut crate::blocks::genesis_kats::Kat,
    data: &MoneroPowData,
    params: VarInt,
    root: &monero::Hash,
    aux_hash: &FixedHash,
    aux_chain_id: &FixedHash,
) {
    let other = FixedHash::from([0x54; 32]);
    let mut check = |params: VarInt, root: &monero::Hash, hash: &FixedHash, id: &FixedHash| {
        k.flag(check_aux_chains(data, params, root, hash, id, 1).is_ok());
    };
    check(params.clone(), root, aux_hash, aux_chain_id);
    check(VarInt(params.0 | (1 << 62)), root, aux_hash, aux_chain_id);
    check(VarInt(0), root, aux_hash, aux_chain_id);
    check(VarInt(1), root, aux_hash, aux_chain_id);
    check(params.clone(), &monero::Hash::from_slice(&[0x55; 32]), aux_hash, aux_chain_id);
    check(params.clone(), root, &other, aux_chain_id);
    check(params.clone(), root, aux_hash, &other);
    check(VarInt(0), &monero::Hash::from_slice(aux_hash.as_slice()), aux_hash, aux_chain_id);
}

/// Story 26.9: the bounded extra-field parser: what it keeps and whether it refused.
pub(crate) fn kat_extra_field(k: &mut crate::blocks::genesis_kats::Kat, real: &RawExtraField) {
    use monero::consensus::serialize;
    let mut trailing = real.0.clone();
    trailing.extend_from_slice(&[0x02, 0xff]);
    for raw in [real.0.clone(), vec![], trailing, vec![0x00, 0x00], vec![0x02, 3, 1, 2, 3], vec![0x99], vec![0x04, 0xff, 0x01]] {
        let parsed = try_parse_extra_bounded(&RawExtraField(raw));
        k.flag(parsed.is_ok());
        let fields = parsed.unwrap_or_else(|kept| kept);
        k.num(fields.0.len() as u128);
        for field in &fields.0 {
            k.bytes(serialize(field));
        }
    }
}
