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
use std::{
    fmt,
    fmt::{Display, Formatter},
    io,
    io::{Cursor, Write},
};

use borsh::{BorshDeserialize, BorshSerialize};
use monero::{
    VarInt,
    blockdata::transaction::{RawExtraField, TxIn, TxOut, TxOutTarget},
    consensus::{Decodable, Encodable},
    cryptonote::hash::Hashable,
    util::ringct::{RctSigBase, RctType},
};
use tari_max_size::MaxSizeBytes;
use tari_transaction_components::consensus::{
    ConsensusConstants,
    consensus_constants::MAX_MONERO_COINBASE_PREFIX_SIZE,
};
use tari_utilities::{
    ByteArray,
    hex::{Hex, to_hex},
};
use tiny_keccak::{Hasher, Keccak};

use super::{error::MergeMineError, fixed_array::FixedByteArray, helpers::check_monero_major_version, merkle_tree::MerkleProof};
use crate::{
    blocks::HeaderFields,
    consensus::BaseNodeConsensusManager,
    proof_of_work::monero_rx::helpers::create_block_hashing_blob,
};

// ---------------------------------------------------------------------------------------------------------------
// GHSA-3qmx-q9pv-f3m4: how the Monero coinbase prefix hash gets into a Tari header.
//
// The coinbase prefix hash is what ties a Monero block - and therefore its RandomX solution - to one particular
// Tari header. `is_coinbase_valid_merkle_root` hashes the Monero coinbase transaction prefix together with
// `coinbase_tx_extra` (which is where the Tari merge mining tag lives), rebuilds the coinbase hash from that, and
// checks it against `merkle_root` through `coinbase_merkle_proof`.
//
// Before the fork, `pow_data` carried a *live Keccak sponge* for that hash: a 200-byte state plus `offset`, `rate`
// and `mode`, rebuilt field by field by borsh out of bytes the sender chose, then cloned, fed the extra field and
// finalized. Those 200 bytes are the entire Keccak state, rate and capacity both. The sender was handing the
// verifier a mid-computation state and the verifier was treating it as authoritative.
//
// That is forgeable by arithmetic, not by search. With `offset = 0` the only permutation a short extra field ever
// triggers is the single `fill_block()` after `pad()`, so
//
//     prefix_hash = Keccak-f(B XOR extra@0 XOR 0x01@len(extra) XOR 0x80@135)[0..32]
//
// where `B` is the buffer that arrived on the wire. An attacker fixes the state `A` that reproduces some real
// Monero block's coinbase prefix hash and then, for *any* extra field - including one carrying their own Tari
// merge mining tag - solves `B = A XOR extra XOR pad`. One XOR. No inversion, no collision search. The result is
// a perfectly well-formed sponge: `offset = 0`, `rate = 136`, `mode = Absorbing`. So an attacker takes a real
// Monero block, keeps its genuine header, merkle root and coinbase merkle proof - and with them its genuine
// multi-GH difficulty - and mints Tari blocks at that difficulty having done no work at all.
//
// Constraining `offset`, `rate` and `mode` does not close this: the forgery satisfies all three. Fixing
// `tiny-keccak` does not close it either: the forged state is well formed and the hasher behaves correctly on it.
// The root cause is structural - an attacker-chosen mid-computation state was accepted as authoritative - so the
// fix is structural. From the activation height, `pow_data` carries the raw coinbase transaction prefix bytes
// (`version | unlock_time | inputs | outputs`, the Monero `transaction_prefix` minus its extra field) and the
// verifier builds its own `Keccak::v256()` and absorbs `prefix || extra` itself. No sponge state is on the wire at
// all any more, and the prefix hash depends on `coinbase_tx_extra` by preimage resistance.
//
// Tari had to keep the pre-fork shape parseable forever, because its merge mined history carries it, and chose it
// by height rather than by a discriminant on the wire. AGC has no such history: every AGC network uses the derived
// format at every height (the `derive_monero_coinbase_hasher` flag is true on every entry), so Story 19.9 (D-834)
// deleted the legacy sponge format, its parameter checks and its mode. `CoinbasePrefixMode` keeps its one variant so
// the callers that name a mode (and the wire, which never carried a discriminant) are unchanged byte for byte.
//
// Putting the prefix bytes on the wire raises a second question the sponge never had to answer: where does the
// prefix end and `coinbase_tx_extra` begin? Bounding only the prefix's *length* leaves that split ambiguous, and an
// ambiguous split means one RandomX solution backing several differing Tari headers. The prefix is therefore
// required to be self-delimiting - see `CoinbasePrefix::check_prefix_is_well_formed`, enforced in
// `from_header`.

/// The raw Monero coinbase transaction prefix carried by a post-fork [`MoneroPowData`].
///
/// The bound is [`MAX_MONERO_COINBASE_PREFIX_SIZE`], derived in `consensus_constants.rs` from what a Monero
/// coinbase prefix can actually be. It is a type-level invariant rather than a runtime check so it holds for every
/// value that exists, including ones decoded straight from a peer.
pub type CoinbaseTxPrefix = MaxSizeBytes<MAX_MONERO_COINBASE_PREFIX_SIZE>;

/// The coinbase wire format a [`MoneroPowData`] uses (GHSA-3qmx-q9pv-f3m4).
///
/// One variant since Story 19.9 (D-834): Tari's pre-fork `Legacy` format (a serialized Keccak sponge state, taken on
/// trust) was unreachable on every AGC network and is deleted. The type stays so that every caller still names the
/// format its height requires, and the wire (which never carried a discriminant) is unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoinbasePrefixMode {
    /// The raw coinbase transaction prefix, from which the verifier derives the sponge itself.
    Derived,
}

impl CoinbasePrefixMode {
    /// The format a header at `height` must use on this network.
    pub fn for_height(consensus: &BaseNodeConsensusManager, height: u64) -> Self {
        CoinbasePrefixMode::for_constants(consensus.consensus_constants(height))
    }

    /// The format the given constants require. Use this instead of [`CoinbasePrefixMode::for_height`] where the
    /// caller already has the constants for the height in hand, so the lookup only happens once.
    ///
    /// Always [`CoinbasePrefixMode::Derived`] (Story 19.9, D-912 reading A): `derive_monero_coinbase_hasher` stays in
    /// the constants, the genesis manifest and the register, and is true on every entry of every network, which
    /// `story_19_9_the_three_flags_are_true_on_every_entry_of_every_network` pins. No branch reads it any more.
    pub fn for_constants(_constants: &ConsensusConstants) -> Self {
        CoinbasePrefixMode::Derived
    }
}

impl Display for CoinbasePrefixMode {
    fn fmt(&self, fmt: &mut Formatter<'_>) -> fmt::Result {
        match self {
            CoinbasePrefixMode::Derived => write!(fmt, "coinbase transaction prefix"),
        }
    }
}

/// Everything of the Monero coinbase transaction that is hashed before `coinbase_tx_extra`, in the wire format the
/// header's height requires. See the note at the top of this file. One variant since Story 19.9 (D-834): Tari's
/// `Legacy(Keccak)` sponge is deleted.
#[derive(Clone, Debug)]
pub enum CoinbasePrefix {
    /// The raw coinbase transaction prefix. The verifier absorbs this into a fresh sponge of its own.
    Prefix(CoinbaseTxPrefix),
}

impl CoinbasePrefix {
    /// The wire format this value is in.
    pub fn mode(&self) -> CoinbasePrefixMode {
        match self {
            CoinbasePrefix::Prefix(_) => CoinbasePrefixMode::Derived,
        }
    }

    /// The sponge with everything but the coinbase extra field absorbed, ready to be finalized over it.
    ///
    /// The state is *derived* here, from bytes, so there is nothing left for a sender to choose.
    fn seeded_hasher(&self) -> Keccak {
        match self {
            CoinbasePrefix::Prefix(prefix) => {
                let mut hasher = Keccak::v256();
                hasher.update(prefix);
                hasher
            },
        }
    }

    /// Checks everything the wire format this value is in allows to be checked about its own shape: the
    /// prefix/extra boundary, which is what the rest of this comment is about.
    ///
    /// # The prefix/extra boundary
    ///
    /// This checks that the boundary between the coinbase prefix and `coinbase_tx_extra` is where the bytes say
    /// it is.
    ///
    /// The hash that ties a Monero block to a Tari header is taken over `prefix || VarInt(len(extra)) || extra`
    /// (see [`MoneroPowData::is_coinbase_valid_merkle_root`]). Bounding only the *length* of the prefix leaves that
    /// concatenation ambiguous: for any `j` with `extra[j] == len(extra) - j - 1`, the split
    ///
    /// ```text
    ///     prefix' = prefix || VarInt(len(extra)) || extra[..j]
    ///     extra'  = extra[j + 1..]
    /// ```
    ///
    /// re-concatenates to the *same byte string*, so it has the same prefix hash, coinbase hash, merkle root and
    /// blockhashing blob - one RandomX solution, two headers. The condition is not exotic: an extra field ending in
    /// a `Nonce` sub-field satisfies it at the nonce's own length byte. The two interpretations can carry different
    /// merge mining tags (`mining_hash()` covers neither `pow` nor `pow_data`, so there is no circularity to stop
    /// it), which hands a miner free equivocation - the same work backing several valid, *differing* Tari headers,
    /// a ready made reorg / selfish mining hedge.
    ///
    /// The fix is to make the prefix self-delimiting: it must decode as a real Monero coinbase transaction prefix -
    /// `version | unlock_time | inputs | outputs`, exactly what `construct_monero_data` encodes - and consume every
    /// byte it was given. Decoding is a deterministic function of the leading bytes, so at most one split point can
    /// satisfy that, and the shifted interpretation above (which leaves `VarInt(len(extra)) || extra[..j]`
    /// unconsumed after a complete prefix) stops being expressible.
    fn check_prefix_is_well_formed(&self) -> Result<(), MergeMineError> {
        match self {
            CoinbasePrefix::Prefix(prefix) => check_coinbase_prefix_bytes(prefix.as_ref()),
        }
    }

    /// Writes the format this value is in. There is no discriminant on the wire (there never was).
    fn serialize<W: Write>(&self, writer: &mut W) -> io::Result<()> {
        match self {
            CoinbasePrefix::Prefix(prefix) => BorshSerialize::serialize(prefix, writer),
        }
    }

    /// Reads the format `mode` calls for. The bytes cannot choose; see [`CoinbasePrefixMode`].
    fn deserialize_reader<R: io::Read>(reader: &mut R, mode: CoinbasePrefixMode) -> Result<Self, io::Error> {
        match mode {
            // `CoinbaseTxPrefix` refuses an over-long length before reading any of it, so a peer cannot make the
            // node allocate on the strength of a length prefix alone.
            CoinbasePrefixMode::Derived => Ok(CoinbasePrefix::Prefix(BorshDeserialize::deserialize_reader(reader)?)),
        }
    }
}

/// Decodes one component of a Monero coinbase transaction prefix, naming it if it will not decode.
fn decode_prefix_component<T: Decodable>(cursor: &mut Cursor<&[u8]>, what: &str) -> Result<T, MergeMineError> {
    T::consensus_decode(cursor).map_err(|e| MergeMineError::NonCanonicalCoinbasePrefix(format!("{what}: {e}")))
}

/// Re-encodes one component, for the canonicality comparison in [`check_coinbase_prefix_bytes`].
fn encode_prefix_component<T: Encodable>(value: &T, into: &mut Vec<u8>) -> Result<(), MergeMineError> {
    value
        .consensus_encode(into)
        .map(|_| ())
        .map_err(|e| MergeMineError::NonCanonicalCoinbasePrefix(format!("could not re-encode the prefix: {e}")))
}

/// Decodes the output vector of a Monero coinbase the way monero's `impl Decodable for Vec<TxOut>` does, but without
/// believing the count before any of it has been read, and naming an output target tag this release does not decode.
///
/// Monero's own impl calls `Vec::with_capacity(count)` up front, bounded only by its 32 MiB
/// `MAX_VEC_MEM_ALLOC_SIZE`. That is a sane bound for a whole block but not for this path, where a peer supplied
/// prefix of at most [`MAX_MONERO_COINBASE_PREFIX_SIZE`] bytes would otherwise turn a 10-byte VarInt into a 32 MiB
/// allocation on every header validated. Every element costs at least one byte, so a count larger than the bytes
/// remaining cannot be honest and is refused before anything is allocated on it.
///
/// Be precise about what that covers: **this bounds the count of this vector only.** The prefix has exactly two
/// counted vectors and they are handled differently:
///
///   * inputs - `TxIn::ToKey` holds `key_offsets: Vec<VarInt>`, which is nested and unbounded here: `8 * 4_194_304 ==
///     33_554_432` is exactly `MAX_VEC_MEM_ALLOC_SIZE`, so a count of `4_194_304` passes monero's `>` test and reserves
///     the full 32 MiB off a ~9-byte prefix. That vector is therefore *not* decoded here - see
///     [`decode_coinbase_inputs`], which never reaches the `ToKey` branch at all.
///   * outputs - `TxOut` is `amount: VarInt` plus `TxOutTarget`, and `TxOutTarget` is a one-byte tag plus a `[u8; 32]`
///     key and, for `ToTaggedKey`, a `u8` view tag. Every field is fixed width and nothing nests a `Vec`, so the count
///     bound here is the whole bound. An element costs at least 34 bytes, so the vector that is actually built is
///     smaller still.
///
/// Story 19.9 (D-912, the room's ruling of question 2 as narrowed): an output whose target TAG is neither `ToKey`
/// (0x02) nor `ToTaggedKey` (0x03) is refused [`MergeMineError::UnknownOutputTargetTag`], which is NOT a ban: the
/// day a Monero hard fork adds an output type (as `ToTaggedKey` was added in 2022), the peers relaying honest new
/// work must not be banned for it. Junk stays priced: the prefix is reached only after the Monero header parse and
/// its version check, a refused header leaves nothing for the node to remember, and the relay budget still bounds a
/// flood. Every OTHER malformation met BEFORE an unknown tag (a varint, the count, an earlier output's truncated key)
/// stays [`MergeMineError::NonCanonicalCoinbasePrefix`], a Long ban, with the text it always had: the amount, the tag
/// and the target are read with the same decoders `TxOut::consensus_decode` uses, in the same order. ⚠️ An unknown tag
/// RETURNS EARLY: whatever follows it (a later output, trailing bytes, the canonical re-encode, the merkle root, the
/// aux tag) is never judged, so a malformed prefix that puts an unknown tag on an output is refused WITHOUT a ban. That
/// is accepted by D-912 (the layout after an unknown tag cannot be known, and a no-ban refusal before RandomX already
/// exists through `MerkleTreeParamsError`); the flood bound is DW-2297 and the escape's width is pinned by DW-2062's
/// test (Story 19.9's supervised reads, V19.9-1).
fn decode_coinbase_outputs(cursor: &mut Cursor<&[u8]>) -> Result<Vec<TxOut>, MergeMineError> {
    const WHAT: &str = "outputs";
    let count = decode_prefix_component::<VarInt>(cursor, WHAT)?.0;
    let remaining = u64::try_from(cursor.get_ref().len())
        .unwrap_or(u64::MAX)
        .saturating_sub(cursor.position());
    if count > remaining {
        return Err(MergeMineError::NonCanonicalCoinbasePrefix(format!(
            "{WHAT}: a count of {count} cannot fit in the {remaining} bytes that are left"
        )));
    }
    let mut items = Vec::new();
    for index in 0..count {
        let amount = decode_prefix_component::<VarInt>(cursor, WHAT)?;
        let tag_at = cursor.position();
        let tag = decode_prefix_component::<u8>(cursor, WHAT)?;
        if tag != MONERO_OUTPUT_TAG_TO_KEY && tag != MONERO_OUTPUT_TAG_TO_TAGGED_KEY {
            return Err(MergeMineError::UnknownOutputTargetTag(format!(
                "output {index} of {count} has target tag {tag:#04x}; this release decodes only \
                 {MONERO_OUTPUT_TAG_TO_KEY:#04x} (ToKey) and {MONERO_OUTPUT_TAG_TO_TAGGED_KEY:#04x} (ToTaggedKey)"
            )));
        }
        // The tag is read again by the target's own decoder, so the bytes it judges are exactly monero's.
        cursor.set_position(tag_at);
        let target = decode_prefix_component::<TxOutTarget>(cursor, WHAT)?;
        items.push(TxOut { amount, target });
    }
    Ok(items)
}

/// The output target tags monero 0.21 decodes (`impl Decodable for TxOutTarget`): `ToKey` and `ToTaggedKey`.
const MONERO_OUTPUT_TAG_TO_KEY: u8 = 0x02;
const MONERO_OUTPUT_TAG_TO_TAGGED_KEY: u8 = 0x03;

/// The tag monero gives a coinbase (`Gen`) input. See `impl Decodable for TxIn` in `monero-0.21.0`.
const MONERO_COINBASE_INPUT_TAG: u8 = 0xff;

/// Decodes the input vector of a Monero *coinbase* transaction, which is always exactly one `TxIn::Gen`.
///
/// This deliberately does not go through `TxIn::consensus_decode`. That function dispatches on a leading tag byte
/// and, for `0x02` (`ToKey`), decodes `key_offsets: Vec<VarInt>` with monero's blanket `impl Decodable for
/// Vec<T>`, which reserves `Vec::with_capacity(count)` up front bounded only by `MAX_VEC_MEM_ALLOC_SIZE`. For
/// `VarInt` that bound is `32 MiB / 8 == 4_194_304` elements and the check is `>`, so a count of exactly
/// `4_194_304` passes and reserves the full 32 MiB. The whole payload needed for that is nine bytes -
/// `02 00 01 02 00 80 80 80 02` - well inside [`MAX_MONERO_COINBASE_PREFIX_SIZE`], and it would run on every
/// peer supplied header. The allocation happens *inside* `consensus_decode`, before any value comes back that
/// could be inspected, so rejecting `ToKey` after the fact is too late: the tag has to be refused before the
/// decoder is handed the rest.
///
/// Requiring one `Gen` input is not just a bound, it is the correct rule. A Monero coinbase has exactly one input
/// and it is always `Gen` - that is what makes it a coinbase - and `construct_monero_data` encodes
/// `block.miner_tx.prefix.inputs` straight from a Monero block, so honest data always satisfies this. Tightening
/// the accepted format here costs nothing and removes the `ToKey` decoder from the attack surface entirely.
fn decode_coinbase_inputs(cursor: &mut Cursor<&[u8]>) -> Result<Vec<TxIn>, MergeMineError> {
    let count = decode_prefix_component::<VarInt>(cursor, "inputs")?.0;
    if count != 1 {
        return Err(MergeMineError::NonCanonicalCoinbasePrefix(format!(
            "a Monero coinbase has exactly one input, but {count} were encoded"
        )));
    }
    let tag = decode_prefix_component::<u8>(cursor, "input tag")?;
    if tag != MONERO_COINBASE_INPUT_TAG {
        return Err(MergeMineError::NonCanonicalCoinbasePrefix(format!(
            "a Monero coinbase's only input must be a `Gen` input (tag {MONERO_COINBASE_INPUT_TAG:#04x}), but the tag \
             was {tag:#04x}"
        )));
    }
    let height = decode_prefix_component::<VarInt>(cursor, "input height")?;
    Ok(vec![TxIn::Gen { height }])
}

/// The self-delimiting check itself: `bytes` must be exactly one canonically encoded Monero coinbase transaction
/// prefix. See [`CoinbasePrefix::check_prefix_is_well_formed`] for why that is what pins the boundary.
///
/// Decoding alone is not enough - a decoder that accepts several spellings of one value would put several byte
/// strings back in play for the same logical prefix - so the decoded value is re-encoded and compared byte for
/// byte, the same way [`MoneroPowData::from_header`] does for the whole `pow_data`. Monero's `VarInt` decoder does
/// already reject the only non-minimal spelling its format admits, a zero group in any position but the first
/// (`monero-0.21.0`, `impl Decodable for VarInt`); `non_canonical_varints_are_rejected` pins that rather than
/// assuming it. The comparison stays as the thing that is actually load bearing, so this does not depend on a
/// third party decoder keeping that property.
fn check_coinbase_prefix_bytes(bytes: &[u8]) -> Result<(), MergeMineError> {
    let mut cursor = Cursor::new(bytes);
    // The same four components, in the same order, that `construct_monero_data` encodes.
    let version = decode_prefix_component::<VarInt>(&mut cursor, "version")?;
    let unlock_time = decode_prefix_component::<VarInt>(&mut cursor, "unlock time")?;
    // Not `decode_coinbase_outputs`' path: the input vector is the one place a nested unbounded allocation is reachable.
    // See `decode_coinbase_inputs`.
    let inputs = decode_coinbase_inputs(&mut cursor)?;
    let outputs = decode_coinbase_outputs(&mut cursor)?;

    // Nothing may be left over. This is the boundary check: bytes after a complete prefix are exactly what the
    // shifted interpretation needs somewhere to put `VarInt(len(extra)) || extra[..j]`.
    let consumed = usize::try_from(cursor.position()).unwrap_or(usize::MAX);
    if consumed != bytes.len() {
        return Err(MergeMineError::NonCanonicalCoinbasePrefix(format!(
            "a complete coinbase prefix ends after {consumed} bytes but {} bytes were supplied",
            bytes.len()
        )));
    }

    let mut re_encoded = Vec::with_capacity(bytes.len());
    encode_prefix_component(&version, &mut re_encoded)?;
    encode_prefix_component(&unlock_time, &mut re_encoded)?;
    encode_prefix_component(&inputs, &mut re_encoded)?;
    encode_prefix_component(&outputs, &mut re_encoded)?;
    if re_encoded.as_slice() != bytes {
        return Err(MergeMineError::NonCanonicalCoinbasePrefix(
            "the bytes are not the canonical encoding of the coinbase prefix they decode to".to_string(),
        ));
    }

    Ok(())
}

/// This is a struct to deserialize the data from the pow field into data required for the randomX Monero merged mine
/// pow.
#[derive(Clone, Debug)]
pub struct MoneroPowData {
    /// Monero header fields
    pub header: monero::BlockHeader,
    /// RandomX vm key - the key length varies to a maximum length of 60. We'll allow a up to 63 bytes represented in
    /// fixed 64-byte struct (63 bytes + 1-byte length).
    pub randomx_key: FixedByteArray,
    /// The number of transactions included in this Monero block. This is used to produce the blockhashing_blob
    pub transaction_count: u16,
    /// Transaction root
    pub merkle_root: monero::Hash,
    /// Coinbase merkle proof hashes
    pub coinbase_merkle_proof: MerkleProof,
    /// The part of the coinbase transaction that is hashed before the extra field, in the wire format this
    /// header's height requires (GHSA-3qmx-q9pv-f3m4)
    pub coinbase_prefix: CoinbasePrefix,
    /// extra field of the coinbase
    pub coinbase_tx_extra: RawExtraField,
    /// aux chain merkle proof hashes
    pub aux_chain_merkle_proof: MerkleProof,
}

impl BorshSerialize for MoneroPowData {
    /// Serialization needs no mode: the variant held by `coinbase_prefix` *is* the mode, and it was chosen from the
    /// header's height when the value was built or decoded. That is what makes the re-serialize canonicality check
    /// in [`MoneroPowData::from_header`] compare like with like.
    fn serialize<W: Write>(&self, writer: &mut W) -> io::Result<()> {
        self.header.consensus_encode(writer)?;
        BorshSerialize::serialize(&self.randomx_key, writer)?;
        BorshSerialize::serialize(&self.transaction_count, writer)?;
        self.merkle_root.consensus_encode(writer)?;
        BorshSerialize::serialize(&self.coinbase_merkle_proof, writer)?;
        self.coinbase_prefix.serialize(writer)?;
        BorshSerialize::serialize(&self.coinbase_tx_extra.0, writer)?;
        BorshSerialize::serialize(&self.aux_chain_merkle_proof, writer)?;
        Ok(())
    }
}

impl MoneroPowData {
    /// Deserializes pow data in the given wire format.
    ///
    /// There is deliberately no `BorshDeserialize` impl: which format is legal depends on the header's height and
    /// nothing on the wire says which one it is, so a caller that cannot name a mode cannot safely decode.
    pub fn deserialize_with_mode<R: io::Read>(
        reader: &mut R,
        mode: CoinbasePrefixMode,
    ) -> Result<MoneroPowData, io::Error> {
        let header = monero::BlockHeader::consensus_decode(reader)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
        let randomx_key = BorshDeserialize::deserialize_reader(reader)?;
        let transaction_count = BorshDeserialize::deserialize_reader(reader)?;
        let merkle_root = monero::Hash::consensus_decode(reader)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
        let coinbase_merkle_proof = BorshDeserialize::deserialize_reader(reader)?;
        let coinbase_prefix = CoinbasePrefix::deserialize_reader(reader, mode)?;
        let coinbase_tx_extra = RawExtraField(BorshDeserialize::deserialize_reader(reader)?);
        let aux_chain_merkle_proof = BorshDeserialize::deserialize_reader(reader)?;
        Ok(Self {
            header,
            randomx_key,
            transaction_count,
            merkle_root,
            coinbase_merkle_proof,
            coinbase_prefix,
            coinbase_tx_extra,
            aux_chain_merkle_proof,
        })
    }

    /// Create a new MoneroPowData struct from the given header, using the consensus rules that apply at the
    /// header's own height.
    ///
    /// This is what consensus validation wants: by the time a header is validated it is linked to a parent, so its
    /// height is a fact about the chain rather than a claim. Callers that are looking at an *unlinked* header -
    /// the gossip pre-validation gate - must use [`MoneroPowData::from_header_at_rules_height`] instead and pass a
    /// height they can corroborate.
    pub fn from_header<H: HeaderFields + ?Sized>(
        tari_header: &H,
        consensus: &BaseNodeConsensusManager,
    ) -> Result<MoneroPowData, MergeMineError> {
        Self::from_header_at_rules_height(tari_header, consensus, tari_header.height())
    }

    /// As [`MoneroPowData::from_header`], but selects the consensus constants from `rules_height` rather than from
    /// the header's own `height` field.
    ///
    /// Only for callers holding a header that is not yet linked to the chain, where `tari_header.height` is a
    /// peer's unverified assertion and choosing rules from it lets the peer choose its own rules. Pass a height
    /// the node can corroborate.
    pub fn from_header_at_rules_height<H: HeaderFields + ?Sized>(
        tari_header: &H,
        consensus: &BaseNodeConsensusManager,
        rules_height: u64,
    ) -> Result<MoneroPowData, MergeMineError> {
        let constants = consensus.consensus_constants(rules_height);
        // GHSA-3qmx-q9pv-f3m4. The coinbase wire format this header must be in (the derived format, at every height of
        // every AGC network since Story 19.9); see the note at the top of this file. Doing it here covers all three
        // call paths into `MoneroPowData` - `check_target_difficulty` (header validation), `check_monero_seed_height`
        // (body validation) and `insert_header` - in one place.
        let mode = CoinbasePrefixMode::for_constants(constants);
        let mut v = tari_header.pow().pow_data.as_bytes();
        let pow_data = MoneroPowData::deserialize_with_mode(&mut v, mode).map_err(|e| {
            MergeMineError::DeserializeError(format!("{e:?} (expected the {mode} format at height {rules_height})"))
        })?;
        // Story 19.2c (D-905 question 4, D-912): the Monero `major_version` is judged FIRST, right after the parse and
        // before the coinbase prefix is decoded as a Monero transaction prefix (`check_prefix_is_well_formed` below),
        // the extra field's bound or any merge-mining check: a header of a new Monero version whose coinbase format
        // changed is refused by name and never banned by a check written for the old format. Read against the entry
        // of the header's OWN height, never `rules_height`. A no-op while the entry names no number (every shipped one).
        check_monero_major_version(&pow_data, consensus, tari_header.height())?;
        if pow_data.coinbase_tx_extra.0.len() > constants.max_extra_field_size() {
            return Err(MergeMineError::DeserializeError(format!(
                "Extra size({}) is larger than allowed {} bytes",
                pow_data.coinbase_tx_extra.0.len(),
                constants.max_extra_field_size()
            )));
        }
        if !v.is_empty() {
            return Err(MergeMineError::DeserializeError(format!(
                "{} bytes leftover after deserialize",
                v.len()
            )));
        }
        // Whatever the format allows to be checked about its own shape: the prefix/extra boundary, which has to be
        // unambiguous or one RandomX solution backs several differing Tari headers.
        //
        // Enforced here rather than in `CoinbasePrefix::deserialize_reader` for two reasons: this is the single
        // funnel every validation path goes through (`verify_header`, `block_body_full_validator` and
        // `insert_header` all reach `MoneroPowData` only via `from_header`), and a `MergeMineError` carries a ban
        // reason where an `io::Error` from the deserializer cannot.
        pow_data.coinbase_prefix.check_prefix_is_well_formed()?;
        let mut test_serialized_data = vec![];

        // This is an inefficient test, so maybe it can be removed in future, but because we rely
        // on third party parsing libraries, there could be a case where the data we deserialized
        // can be generated from multiple input data. This way we test that there is only one of those
        // inputs that is allowed. Remember that the data in powdata is used for the hash, so having
        // multiple pow_data that generate the same randomx difficulty could be a problem.
        //
        // This re-serializes in the mode it just deserialized in, because `coinbase_prefix` carries the variant
        // that `mode` selected.
        BorshSerialize::serialize(&pow_data, &mut test_serialized_data)
            .map_err(|e| MergeMineError::SerializeError(format!("{e:?}")))?;
        if test_serialized_data != tari_header.pow().pow_data.to_vec() {
            return Err(MergeMineError::SerializedPowDataDoesNotMatch(
                "Serialized pow data does not match original pow data".to_string(),
            ));
        }

        Ok(pow_data)
    }

    /// Returns true if the coinbase merkle proof produces the `merkle_root` hash, otherwise false
    pub fn is_coinbase_valid_merkle_root(&self) -> bool {
        // A fresh `Keccak::v256()` with the coinbase prefix bytes absorbed, so the state is derived here rather than
        // accepted from the wire (GHSA-3qmx-q9pv-f3m4).
        let mut finalised_prefix_keccak = self.coinbase_prefix.seeded_hasher();
        let mut encoder_extra_field = Vec::new();
        // Encoding into a `Vec` cannot actually fail, but an unprovable hash is never a valid one, so answer `false`
        // rather than panicking on a path that runs while validating peer supplied headers.
        if self
            .coinbase_tx_extra
            .consensus_encode(&mut encoder_extra_field)
            .is_err()
        {
            return false;
        }
        finalised_prefix_keccak.update(&encoder_extra_field);
        let mut prefix_hash: [u8; 32] = [0; 32];
        finalised_prefix_keccak.finalize(&mut prefix_hash);

        let final_prefix_hash = monero::Hash::from_slice(&prefix_hash);

        // let mut finalised_keccak = Keccak::v256();
        let rct_sig_base = RctSigBase {
            rct_type: RctType::Null,
            txn_fee: Default::default(),
            pseudo_outs: vec![],
            ecdh_info: vec![],
            out_pk: vec![],
        };
        let hashes = vec![final_prefix_hash, rct_sig_base.hash(), monero::Hash::null()];
        let encoder_final: Vec<u8> = hashes.into_iter().flat_map(|h| Vec::from(&h.to_bytes()[..])).collect();
        let coinbase_hash = monero::Hash::new(encoder_final);

        let merkle_root = self.coinbase_merkle_proof.calculate_root(&coinbase_hash);
        (self.merkle_root == merkle_root) && self.coinbase_merkle_proof.check_coinbase_path()
    }

    /// Returns the blockhashing_blob for the Monero block
    pub fn to_blockhashing_blob(&self) -> Vec<u8> {
        create_block_hashing_blob(&self.header, &self.merkle_root, u64::from(self.transaction_count))
    }

    /// Returns the RandomX vm key
    pub fn randomx_key(&self) -> &[u8] {
        self.randomx_key.as_slice()
    }
}

impl Display for MoneroPowData {
    fn fmt(&self, fmt: &mut Formatter<'_>) -> fmt::Result {
        writeln!(fmt, "MoneroBlockHeader: {} ", self.header)?;
        writeln!(fmt, "RandomX vm key: {}", self.randomx_key.to_hex())?;
        writeln!(fmt, "Monero tx count: {}", self.transaction_count)?;
        writeln!(fmt, "Coinbase format: {}", self.coinbase_prefix.mode())?;
        writeln!(fmt, "Monero tx root: {}", to_hex(self.merkle_root.as_bytes()))
    }
}

/// Story 26.2 (D-919, D-925): the rules of this file that the genesis manifest carries, each read from the constant itself.
pub(crate) fn genesis_values() -> Vec<(&'static str, String)> {
    vec![
        ("MONERO_OUTPUT_TAG_TO_KEY", MONERO_OUTPUT_TAG_TO_KEY.to_string()),
        ("MONERO_OUTPUT_TAG_TO_TAGGED_KEY", MONERO_OUTPUT_TAG_TO_TAGGED_KEY.to_string()),
        ("MONERO_COINBASE_INPUT_TAG", MONERO_COINBASE_INPUT_TAG.to_string()),
    ]
}

#[cfg(test)]
mod test {
    use borsh::BorshSerialize;
    use monero::{
        BlockHeader,
        Hash,
        VarInt,
        blockdata::transaction::{ExtraField, RawExtraField, SubField, TxIn, TxOut, TxOutTarget},
        consensus::{Decodable, Encodable},
    };
    use tari_common::configuration::Network;
    use tari_common_types::types::PrivateKey;
    use tari_crypto::keys::SecretKey;
    use tari_node_components::blocks::BlockHeader as TariBlockHeader;
    use tari_transaction_components::{
        consensus::{
            NetworkConsensus,
            consensus_constants::MAX_MONERO_COINBASE_PREFIX_SIZE,
        },
        tari_proof_of_work::{PowAlgorithm, PowData, ProofOfWork},
    };
    use tari_utilities::ByteArray;
    use tiny_keccak::{Hasher, Keccak};

    use super::{CoinbasePrefix, CoinbasePrefixMode, MoneroPowData};
    use crate::{
        consensus::BaseNodeConsensusManager,
        proof_of_work::monero_rx::{FixedByteArray, MergeMineError, merkle_tree::MerkleProof},
    };

    // -----------------------------------------------------------------------------------------------------------
    // Building blocks
    // -----------------------------------------------------------------------------------------------------------

    /// `version | unlock_time | inputs | outputs` for a minimal Monero coinbase - the bytes the wire format carries
    /// (Tari's pre-fork format, deleted by Story 19.9, absorbed them into a sponge before sending).
    ///
    /// `monero::Transaction::default()` has an *empty* input vector, which no real coinbase ever has, so the single
    /// `TxIn::Gen` is put back: `check_coinbase_prefix_bytes` requires exactly one `Gen` input, and a fixture that
    /// did not have one would be testing the fixture rather than the format.
    fn default_coinbase_prefix() -> Vec<u8> {
        let mut coinbase: monero::Transaction = Default::default();
        coinbase.prefix.inputs = vec![TxIn::Gen { height: VarInt(0) }];
        let mut encoded = Vec::new();
        coinbase.prefix.version.consensus_encode(&mut encoded).unwrap();
        coinbase.prefix.unlock_time.consensus_encode(&mut encoded).unwrap();
        coinbase.prefix.inputs.consensus_encode(&mut encoded).unwrap();
        coinbase.prefix.outputs.consensus_encode(&mut encoded).unwrap();
        encoded
    }

    /// A coinbase prefix of the shape a real Monero block has: a version, a timelock, the single `TxIn::Gen` every
    /// coinbase carries, and `outputs` tagged-key outputs. `construct_monero_data` encodes exactly these four
    /// values, in this order.
    fn realistic_coinbase_prefix(outputs: usize) -> Vec<u8> {
        let version = VarInt(2);
        let unlock_time = VarInt(3_000_060);
        let inputs = vec![TxIn::Gen {
            height: VarInt(3_000_000),
        }];
        let outputs = (0..outputs)
            .map(|i| TxOut {
                amount: VarInt(600_000_000_000),
                target: TxOutTarget::ToTaggedKey {
                    key: [u8::try_from(i % 251).expect("a remainder below 251 fits in a u8"); 32],
                    view_tag: 0x5a,
                },
            })
            .collect::<Vec<_>>();
        let mut encoded = Vec::new();
        version.consensus_encode(&mut encoded).unwrap();
        unlock_time.consensus_encode(&mut encoded).unwrap();
        inputs.consensus_encode(&mut encoded).unwrap();
        outputs.consensus_encode(&mut encoded).unwrap();
        encoded
    }

    fn encoded_extra(extra: &RawExtraField) -> Vec<u8> {
        let mut encoded = Vec::new();
        extra.consensus_encode(&mut encoded).unwrap();
        encoded
    }

    fn encoded_subfield(subfield: &SubField) -> Vec<u8> {
        let mut encoded = Vec::new();
        subfield.consensus_encode(&mut encoded).unwrap();
        encoded
    }

    fn encoded_varint(value: usize) -> Vec<u8> {
        let mut encoded = Vec::new();
        VarInt(u64::try_from(value).expect("test values are small"))
            .consensus_encode(&mut encoded)
            .unwrap();
        encoded
    }

    /// Every merge mining root an extra field parses to, the way `verify_header` reads it: a partial parse still
    /// counts, and one tag is what it demands.
    fn merge_mining_roots(extra: &RawExtraField) -> Vec<Hash> {
        let parsed = ExtraField::try_parse(extra).unwrap_or_else(|partial| partial);
        parsed
            .0
            .into_iter()
            .filter_map(|field| match field {
                SubField::MergeMining(_, root) => Some(root),
                _ => None,
            })
            .collect()
    }

    /// What Tari's pre-fork wire format carried in the coinbase prefix's place: the 203-byte borsh encoding of a
    /// Keccak sponge with `absorbed` already in it (the 200-byte state, then `offset`, `rate` and `mode`). Story 19.9
    /// deleted that format; these bytes are kept only to show they are refused.
    fn pre_fork_sponge_bytes(absorbed: &[u8]) -> Vec<u8> {
        let mut keccak = Keccak::v256();
        keccak.update(absorbed);
        let mut encoded = Vec::new();
        BorshSerialize::serialize(&keccak, &mut encoded).unwrap();
        assert_eq!(encoded.len(), 203, "the pre-fork sponge encoding");
        encoded
    }

    /// The bytes a peer sends for `pow_data` with `prefix_bytes` in the coinbase prefix's place, Borsh length-prefixed
    /// (a `u32` little-endian length, then the bytes) as the derived format's `CoinbaseTxPrefix` is, so they reach the
    /// coinbase-prefix decoder: the same field order `MoneroPowData::serialize` writes.
    fn pow_bytes_with_raw_prefix(pow_data: &MoneroPowData, prefix_bytes: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        pow_data.header.consensus_encode(&mut out).unwrap();
        BorshSerialize::serialize(&pow_data.randomx_key, &mut out).unwrap();
        BorshSerialize::serialize(&pow_data.transaction_count, &mut out).unwrap();
        pow_data.merkle_root.consensus_encode(&mut out).unwrap();
        BorshSerialize::serialize(&pow_data.coinbase_merkle_proof, &mut out).unwrap();
        BorshSerialize::serialize(&u32::try_from(prefix_bytes.len()).unwrap(), &mut out).unwrap();
        out.extend_from_slice(prefix_bytes);
        BorshSerialize::serialize(&pow_data.coinbase_tx_extra.0, &mut out).unwrap();
        BorshSerialize::serialize(&pow_data.aux_chain_merkle_proof, &mut out).unwrap();
        out
    }

    fn pow_data_with(coinbase_prefix: CoinbasePrefix, extra: RawExtraField) -> MoneroPowData {
        MoneroPowData {
            header: BlockHeader {
                major_version: VarInt(1),
                minor_version: VarInt(2),
                timestamp: VarInt(3),
                prev_id: Hash::new([4; 32]),
                nonce: 5,
            },
            randomx_key: FixedByteArray::from_canonical_bytes(&[6, 7, 8]).unwrap(),
            transaction_count: 9,
            merkle_root: Hash::new([10; 32]),
            coinbase_merkle_proof: MerkleProof::default(),
            coinbase_tx_extra: extra,
            coinbase_prefix,
            aux_chain_merkle_proof: MerkleProof::default(),
        }
    }

    /// A Tari header at `height` carrying `pow_data`, serialized the way a peer would send it.
    fn header_carrying(pow_data: &MoneroPowData, height: u64) -> TariBlockHeader {
        let mut serialized = Vec::new();
        pow_data.serialize(&mut serialized).unwrap();
        let mut header = TariBlockHeader::new(0);
        header.height = height;
        header.pow = ProofOfWork {
            pow_algo: PowAlgorithm::RandomXM,
            pow_data: PowData::try_from(serialized).unwrap(),
        };
        header
    }

    /// The prefix hash `is_coinbase_valid_merkle_root` computes - the value that ties the Monero coinbase, and so
    /// the RandomX solution, to this Tari header.
    fn prefix_hash(pow_data: &MoneroPowData) -> [u8; 32] {
        let mut hasher = pow_data.coinbase_prefix.seeded_hasher();
        hasher.update(&encoded_extra(&pow_data.coinbase_tx_extra));
        let mut out = [0u8; 32];
        hasher.finalize(&mut out);
        out
    }

    /// The old Esmeralda (TestNet) activation height of the derived coinbase format. Story 19.9: there is no gate;
    /// the heights around it are sampled to show the derived format is the one at every height.
    const DERIVED_COINBASE_ACTIVATION: u64 = 900_000;

    /// The shipped TestNet `BaseNodeConsensusManager`. (Story 19.9: this built a two-entry schedule toggling the
    /// derive-monero-coinbase-hasher rule with the builder setters, which are deleted; every shipped entry has all
    /// three GHSA-3qmx-q9pv-f3m4 flags true. The name is history.)
    fn esmeralda() -> BaseNodeConsensusManager {
        BaseNodeConsensusManager::builder(Network::TestNet)
            .build()
            .expect("the shipped schedule builds")
    }

    // -----------------------------------------------------------------------------------------------------------
    // Wire format round trips
    // -----------------------------------------------------------------------------------------------------------

    #[test]
    fn test_borsh_de_serialization() {
        let coinbase: monero::Transaction = Default::default();
        let monero_pow_data = pow_data_with(
            CoinbasePrefix::Prefix(default_coinbase_prefix().try_into().unwrap()),
            coinbase.prefix.extra.clone(),
        );
        let mut buf = Vec::new();
        monero_pow_data.serialize(&mut buf).unwrap();
        buf.extend_from_slice(&[1, 2, 3]);
        let buf = &mut buf.as_slice();
        MoneroPowData::deserialize_with_mode(buf, CoinbasePrefixMode::Derived).unwrap();
        assert_eq!(buf, &[1, 2, 3]);
    }

    #[test]
    fn max_monero_pow_data_bytes_fits_inside_proof_of_work_pow_data() {
        // A merkle proof is at most `MAX_MERKLE_TREE_PROOF_SIZE - 1` hashes, plus its length varint and path
        // bitmap. The proofs below are empty, so allow for two maximal ones on top of what is measured.
        const MAX_MERKLE_PROOF_BYTES: usize = 1 + 31 * 32 + 4;

        for network in [Network::MainNet, Network::LocalNet, Network::TestNet] {
            for consensus_constants in NetworkConsensus::from(network).create_consensus_constants() {
                for coinbase_prefix in [CoinbasePrefix::Prefix(
                    vec![7u8; MAX_MONERO_COINBASE_PREFIX_SIZE].try_into().unwrap(),
                )] {
                    let mut monero_pow_data = pow_data_with(
                        coinbase_prefix,
                        RawExtraField(vec![1u8; consensus_constants.max_extra_field_size()]),
                    );
                    monero_pow_data.header = BlockHeader {
                        major_version: VarInt(u64::MAX),
                        minor_version: VarInt(u64::MAX),
                        timestamp: VarInt(u64::MAX),
                        prev_id: Hash::new(PrivateKey::random(&mut rand::rng()).to_vec()),
                        nonce: u32::MAX,
                    };
                    // The longest key the deserializer will accept, so that this fixture really is the worst
                    // case: every other field here is maximal, and a default (empty) key understated the
                    // bound by up to `MAX_ARR_SIZE` bytes.
                    monero_pow_data.randomx_key = FixedByteArray::from_canonical_bytes(&[1u8; 60]).unwrap();
                    monero_pow_data.transaction_count = u16::MAX;
                    monero_pow_data.merkle_root = Hash::new(PrivateKey::random(&mut rand::rng()).to_vec());

                    let mut buf = Vec::new();
                    monero_pow_data.serialize(&mut buf).unwrap();
                    assert!(
                        buf.len().saturating_add(2 * MAX_MERKLE_PROOF_BYTES) <= PowData::default().max_size(),
                        "{network} pow data does not fit"
                    );
                }
            }
        }
    }

    /// The canonicality check in `from_header` re-serializes what it deserialized and demands the bytes match. It
    /// has to do that in the mode it read in, or it would reject every header ever written. (Story 19.9: the name is
    /// history; the legacy format and its half of this test are deleted, so the derived format is round-tripped at
    /// every sampled height, height 0 included.)
    #[test]
    fn pow_data_round_trips_byte_for_byte_in_both_formats() {
        let rules = esmeralda();
        let derived = pow_data_with(
            CoinbasePrefix::Prefix(default_coinbase_prefix().try_into().unwrap()),
            RawExtraField(vec![1, 2, 3]),
        );
        for height in [
            0,
            DERIVED_COINBASE_ACTIVATION.saturating_sub(1),
            DERIVED_COINBASE_ACTIVATION,
            DERIVED_COINBASE_ACTIVATION.saturating_add(1),
        ] {
            let header = header_carrying(&derived, height);
            let decoded = MoneroPowData::from_header(&header, &rules).unwrap();
            assert_eq!(decoded.coinbase_prefix.mode(), CoinbasePrefixMode::Derived);
            let mut re_serialized = Vec::new();
            decoded.serialize(&mut re_serialized).unwrap();
            assert_eq!(re_serialized, header.pow.pow_data.to_vec(), "derived at {height}");
            assert_eq!(prefix_hash(&decoded), prefix_hash(&derived));
        }
    }

    /// Tari's pre-fork payload, a serialized Keccak sponge (honest, XOR-forgeable or degenerate), carried where the
    /// derived format's length-prefixed prefix goes, reaches the coinbase-prefix decoder and is refused there at every
    /// height of every shipped network as `NonCanonicalCoinbasePrefix`, a Long ban, because a sponge is not a coinbase
    /// prefix. The cases differ in the sponge's last three bytes and in the state, and the decoder refuses each for what
    /// its leading bytes are, so they add little over one another: they are kept as the record of the shapes the
    /// deleted sponge tests covered. (Story 19.9:
    /// the name is history. Tari accepted the sponge below its activation height and refused the derived format
    /// there; on AGC the derived format is the only one at every height, so the "wrong side" is every height.)
    #[test]
    fn each_coinbase_format_is_rejected_on_the_wrong_side_of_the_fork() {
        let template = pow_data_with(
            CoinbasePrefix::Prefix(default_coinbase_prefix().try_into().unwrap()),
            RawExtraField(vec![1, 2, 3]),
        );
        let honest_sponge = pre_fork_sponge_bytes(&default_coinbase_prefix());
        // `(state, offset, rate, mode)`: the XOR forgery's parameters are the honest ones (offset 0, rate 136,
        // absorbing, which `tari-tiny-keccak` encodes as 1; squeezing is 2); the others are the degenerate states that
        // made the old sponge ignore the extra field.
        const ABSORBING: u8 = 1;
        const SQUEEZING: u8 = 2;
        let mut sponges = vec![("an honest sponge", honest_sponge)];
        for (what, offset, rate, mode) in [
            ("the XOR forgery's shape", 0u8, 136u8, ABSORBING),
            ("a rate of 0", 0, 0, ABSORBING),
            ("a rate of 200", 0, 200, ABSORBING),
            ("an offset past the rate", 137, 136, ABSORBING),
            ("a squeezing sponge", 0, 136, SQUEEZING),
        ] {
            let mut bytes = vec![0x11u8; 200];
            bytes.extend_from_slice(&[offset, rate, mode]);
            sponges.push((what, bytes));
        }
        for network in [Network::LocalNet, Network::TestNet, Network::MainNet] {
            let rules = BaseNodeConsensusManager::builder(network).build().unwrap();
            for (what, sponge) in &sponges {
                for height in [0, DERIVED_COINBASE_ACTIVATION.saturating_sub(1), DERIVED_COINBASE_ACTIVATION] {
                    let mut header = TariBlockHeader::new(0);
                    header.height = height;
                    header.pow = ProofOfWork {
                        pow_algo: PowAlgorithm::RandomXM,
                        pow_data: PowData::try_from(pow_bytes_with_raw_prefix(&template, sponge)).unwrap(),
                    };
                    let err = MoneroPowData::from_header(&header, &rules)
                        .expect_err(&format!("{network}: {what} accepted at {height}"));
                    assert!(
                        matches!(err, MergeMineError::NonCanonicalCoinbasePrefix(_)),
                        "{network}: {what} at {height}: the sponge reaches the prefix decoder and is refused there: {err}"
                    );
                    assert_eq!(
                        err.get_ban_reason().map(|b| b.ban_duration),
                        Some(tari_transaction_components::BanPeriod::Long),
                        "{network}: {what} at {height}: {err}"
                    );
                }
            }
            // And the derived format is accepted at height 0: there is no pre-fork side.
            MoneroPowData::from_header(&header_carrying(&template, 0), &rules)
                .unwrap_or_else(|e| panic!("{network}: the derived format refused at height 0: {e}"));
        }
    }

    // -----------------------------------------------------------------------------------------------------------
    // GHSA-3qmx-q9pv-f3m4
    // -----------------------------------------------------------------------------------------------------------

    /// The property the whole fix exists for: under the new format, changing `coinbase_tx_extra` - which is where
    /// the Tari merge mining tag lives - changes the coinbase prefix hash. The verifier derives the sponge from
    /// the prefix bytes, so the hash is `Keccak-256(prefix || extra)` and nothing a sender ships can decouple the
    /// two.
    #[test]
    fn ghsa_3qmx_the_prefix_hash_depends_on_the_extra_field_in_the_derived_format() {
        let prefix = default_coinbase_prefix();
        let one = pow_data_with(
            CoinbasePrefix::Prefix(prefix.clone().try_into().unwrap()),
            RawExtraField(vec![1, 2, 3]),
        );
        let other = pow_data_with(
            CoinbasePrefix::Prefix(prefix.clone().try_into().unwrap()),
            RawExtraField(vec![9, 9, 9, 9, 9]),
        );

        assert_ne!(
            prefix_hash(&one),
            prefix_hash(&other),
            "two extra fields must not share a prefix hash"
        );
        assert_ne!(prefix_hash(&one), [0u8; 32]);
        assert_ne!(prefix_hash(&other), [0u8; 32]);

        // And it is the real Keccak-256 of `prefix || extra`, i.e. what Monero itself hashes over that coinbase.
        let mut expected = Keccak::v256();
        expected.update(&prefix);
        expected.update(&encoded_extra(&one.coinbase_tx_extra));
        let mut expected_hash = [0u8; 32];
        expected.finalize(&mut expected_hash);
        assert_eq!(prefix_hash(&one), expected_hash);
    }

    /// The prefix is peer supplied, so it is bounded. The bound is a type-level invariant, which means a header
    /// carrying an over-long prefix dies in the deserializer before anything is allocated on its say-so.
    #[test]
    fn a_coinbase_prefix_over_the_consensus_bound_is_rejected() {
        let rules = esmeralda();
        let height = DERIVED_COINBASE_ACTIVATION;

        // The largest prefix the bound was derived for - a coinbase paying the 1,000 recipients the derivation in
        // `consensus_constants.rs` budgets for - fits inside it, and round trips.
        let biggest_real_prefix = realistic_coinbase_prefix(1_000);
        assert!(
            biggest_real_prefix.len() <= MAX_MONERO_COINBASE_PREFIX_SIZE,
            "a 1,000 output coinbase prefix is {} bytes, over the {MAX_MONERO_COINBASE_PREFIX_SIZE} byte bound",
            biggest_real_prefix.len()
        );
        let at_bound = pow_data_with(
            CoinbasePrefix::Prefix(biggest_real_prefix.try_into().unwrap()),
            RawExtraField(vec![1, 2, 3]),
        );
        let header = header_carrying(&at_bound, height);
        let decoded = MoneroPowData::from_header(&header, &rules).unwrap();
        let mut re_serialized = Vec::new();
        decoded.serialize(&mut re_serialized).unwrap();
        assert_eq!(re_serialized, header.pow.pow_data.to_vec());

        // One byte past it cannot even be constructed...
        assert!(
            super::CoinbaseTxPrefix::try_from(vec![7u8; MAX_MONERO_COINBASE_PREFIX_SIZE.saturating_add(1)]).is_err()
        );

        // ...and a peer that writes the oversized length onto the wire by hand is rejected, bannably.
        let mut oversized = Vec::new();
        at_bound.serialize(&mut oversized).unwrap();
        let mut hand_rolled = Vec::new();
        at_bound.header.consensus_encode(&mut hand_rolled).unwrap();
        BorshSerialize::serialize(&at_bound.randomx_key, &mut hand_rolled).unwrap();
        BorshSerialize::serialize(&at_bound.transaction_count, &mut hand_rolled).unwrap();
        at_bound.merkle_root.consensus_encode(&mut hand_rolled).unwrap();
        BorshSerialize::serialize(&at_bound.coinbase_merkle_proof, &mut hand_rolled).unwrap();
        let too_long = u32::try_from(MAX_MONERO_COINBASE_PREFIX_SIZE.saturating_add(1)).unwrap();
        BorshSerialize::serialize(&too_long, &mut hand_rolled).unwrap();
        hand_rolled.extend_from_slice(&vec![7u8; MAX_MONERO_COINBASE_PREFIX_SIZE.saturating_add(1)]);
        BorshSerialize::serialize(&at_bound.coinbase_tx_extra.0, &mut hand_rolled).unwrap();
        BorshSerialize::serialize(&at_bound.aux_chain_merkle_proof, &mut hand_rolled).unwrap();

        let mut header = TariBlockHeader::new(0);
        header.height = height;
        header.pow = ProofOfWork {
            pow_algo: PowAlgorithm::RandomXM,
            pow_data: PowData::try_from(hand_rolled).unwrap(),
        };
        let err = MoneroPowData::from_header(&header, &rules).unwrap_err();
        assert!(matches!(err, MergeMineError::DeserializeError(_)), "{err}");
        assert!(err.get_ban_reason().is_some());
    }

    // -----------------------------------------------------------------------------------------------------------
    // GHSA-3qmx-q9pv-f3m4 follow-up: the prefix/extra boundary
    // -----------------------------------------------------------------------------------------------------------

    /// The boundary bug, and the fix for it, in one test.
    ///
    /// `is_coinbase_valid_merkle_root` hashes `prefix || VarInt(len(extra)) || extra`. Bounding only the *length*
    /// of the prefix left the split point free: wherever `extra[j] == len(extra) - j - 1`, the byte at the cut can
    /// be re-read as the length VarInt of a shorter extra field, and
    ///
    ///     prefix' = prefix || VarInt(len(extra)) || extra[..j]      extra' = extra[j + 1..]
    ///
    /// re-concatenates to the identical byte string. The condition is not contrived: an extra field that ends in a
    /// `Nonce` sub-field meets it at the nonce's own length byte, which is what this test uses. Both readings parse
    /// to exactly one merge mining tag - a different one each - so one RandomX solution backed two valid Tari
    /// headers with different content. That is free equivocation, a ready made reorg hedge.
    ///
    /// The first half of the test shows the ambiguity is real (so it would have failed against the old behaviour);
    /// the second half shows `from_header` now takes the honest reading and refuses the shifted one.
    #[test]
    fn ghsa_3qmx_the_prefix_extra_boundary_admits_only_one_split() {
        let rules = esmeralda();
        let height = DERIVED_COINBASE_ACTIVATION;
        let prefix = realistic_coinbase_prefix(1);

        // An ordinary looking extra field: the Tari merge mining tag, then a nonce. A nonce is opaque bytes, so
        // nothing stops those bytes from themselves being a second, differently rooted merge mining tag.
        let honest_root = Hash::from_slice(&[0x11; 32]);
        let hidden_root = Hash::from_slice(&[0x22; 32]);
        let honest_tag = encoded_subfield(&SubField::MergeMining(VarInt(0), honest_root));
        let hidden_tag = encoded_subfield(&SubField::MergeMining(VarInt(0), hidden_root));
        let mut extra_bytes = honest_tag.clone();
        extra_bytes.extend_from_slice(&encoded_subfield(&SubField::Nonce(hidden_tag.clone())));
        let extra = RawExtraField(extra_bytes.clone());
        assert!(
            extra_bytes.len() <= rules.consensus_constants(height).max_extra_field_size(),
            "the example has to be an extra field a header is actually allowed to carry"
        );

        // The cut: the nonce's length byte, one past the honest tag.
        let cut = honest_tag.len().saturating_add(1);
        let total = extra_bytes.len();
        assert_eq!(
            usize::from(*extra_bytes.get(cut).expect("the cut is inside the extra field")),
            total.saturating_sub(cut).saturating_sub(1),
            "the realignment condition `extra[j] == len(extra) - j - 1`"
        );

        let mut shifted_prefix = prefix.clone();
        shifted_prefix.extend_from_slice(&encoded_varint(total));
        shifted_prefix.extend_from_slice(extra_bytes.get(..cut).expect("the cut is inside the extra field"));
        let shifted_extra = RawExtraField(
            extra_bytes
                .get(cut.saturating_add(1)..)
                .expect("the cut is inside the extra field")
                .to_vec(),
        );

        // (a) The ambiguity is real: the two readings hash the very same bytes...
        let mut honest_stream = prefix.clone();
        honest_stream.extend_from_slice(&encoded_extra(&extra));
        let mut shifted_stream = shifted_prefix.clone();
        shifted_stream.extend_from_slice(&encoded_extra(&shifted_extra));
        assert_eq!(
            honest_stream, shifted_stream,
            "the two splits must be the same byte string, or there is nothing to equivocate with"
        );

        let honest = pow_data_with(
            CoinbasePrefix::Prefix(prefix.clone().try_into().unwrap()),
            extra.clone(),
        );
        let shifted = pow_data_with(
            CoinbasePrefix::Prefix(shifted_prefix.clone().try_into().unwrap()),
            shifted_extra.clone(),
        );
        assert_eq!(
            prefix_hash(&honest),
            prefix_hash(&shifted),
            "same bytes, same prefix hash: one solution, two headers"
        );

        // ...while carrying different merge mining tags, which is what makes it equivocation rather than a curio.
        assert_eq!(merge_mining_roots(&extra), vec![honest_root]);
        assert_eq!(merge_mining_roots(&shifted_extra), vec![hidden_root]);

        // (b) Only the honest reading is a complete coinbase prefix, so only it is accepted.
        MoneroPowData::from_header(&header_carrying(&honest, height), &rules)
            .expect("the honest split is a real coinbase prefix");
        let err = MoneroPowData::from_header(&header_carrying(&shifted, height), &rules).unwrap_err();
        assert!(matches!(err, MergeMineError::NonCanonicalCoinbasePrefix(_)), "{err}");
        assert!(err.get_ban_reason().is_some(), "{err}");
    }

    /// Trailing bytes after an otherwise complete prefix are the core of the fix: they are where the shifted
    /// reading has to put `VarInt(len(extra)) || extra[..j]`.
    #[test]
    fn trailing_bytes_after_a_complete_coinbase_prefix_are_rejected() {
        let rules = esmeralda();
        let height = DERIVED_COINBASE_ACTIVATION;

        for trailing in [vec![0x00], vec![0x01, 0x02, 0x03], vec![0xff; 16]] {
            let mut prefix = realistic_coinbase_prefix(2);
            prefix.extend_from_slice(&trailing);
            let pow_data = pow_data_with(
                CoinbasePrefix::Prefix(prefix.try_into().unwrap()),
                RawExtraField(vec![1, 2, 3]),
            );
            let err = MoneroPowData::from_header(&header_carrying(&pow_data, height), &rules).unwrap_err();
            assert!(
                matches!(err, MergeMineError::NonCanonicalCoinbasePrefix(_)),
                "{trailing:?}: {err}"
            );
            assert!(err.get_ban_reason().is_some(), "{err}");
        }
    }

    /// Bytes that are not a coinbase prefix at all do not get to be one, and saying so is bannable.
    #[test]
    fn a_prefix_that_is_not_a_coinbase_prefix_is_rejected() {
        let rules = esmeralda();
        let height = DERIVED_COINBASE_ACTIVATION;

        let cases: Vec<(&str, Vec<u8>)> = vec![
            ("empty", vec![]),
            ("a VarInt that never ends", vec![0xff; 32]),
            ("truncated after the version", vec![0x02]),
            ("an input type that does not exist", vec![0x02, 0x00, 0x01, 0x09]),
            ("an input count with no inputs behind it", vec![0x02, 0x00, 0x04]),
            // Refused at the input count (zero), so the 0x07 behind it is never read as an output target tag. An unknown
            // output target tag itself is `UnknownOutputTargetTag`, not a ban (Story 19.9, D-912): see the verdict
            // table in `story_19_9.rs`.
            ("an input count of zero, before an output tag is read", vec![
                0x02, 0x00, 0x00, 0x01, 0x00, 0x07,
            ]),
            ("a 203-byte sponge, what the pre-fork format carried", vec![0xcd; 203]),
        ];
        for (what, prefix) in cases {
            let pow_data = pow_data_with(
                CoinbasePrefix::Prefix(prefix.try_into().unwrap()),
                RawExtraField(vec![1, 2, 3]),
            );
            let err = MoneroPowData::from_header(&header_carrying(&pow_data, height), &rules).unwrap_err();
            assert!(
                matches!(err, MergeMineError::NonCanonicalCoinbasePrefix(_)),
                "{what}: {err}"
            );
            assert!(err.get_ban_reason().is_some(), "{what}: {err}");
        }
    }

    /// Non-canonical VarInts would put several byte strings back in play for one logical prefix, so they are
    /// refused. This also *verifies* - rather than assumes - that monero's own VarInt decoder already rejects the
    /// only non-minimal spelling its format admits, which is what the comment on `check_coinbase_prefix_bytes`
    /// claims; the re-encode comparison is what the fix actually leans on either way.
    #[test]
    fn non_canonical_varints_are_rejected() {
        // `0x80 0x00` is 0 written in two groups instead of one. monero's decoder refuses it outright...
        assert!(
            VarInt::consensus_decode(&mut [0x80u8, 0x00].as_slice()).is_err(),
            "monero's VarInt decoder is expected to reject a zero group in a non-first position"
        );
        // ...while the minimal spelling of the same value decodes.
        assert_eq!(VarInt::consensus_decode(&mut [0x00u8].as_slice()).unwrap(), VarInt(0));

        let rules = esmeralda();
        let height = DERIVED_COINBASE_ACTIVATION;

        // The honest prefix, with its leading `version` VarInt re-spelled non-minimally. Nothing else changes.
        let honest = realistic_coinbase_prefix(1);
        let mut padded = vec![0x82, 0x00];
        padded.extend_from_slice(honest.get(1..).expect("the version is one byte"));
        assert_ne!(padded, honest);

        let pow_data = pow_data_with(
            CoinbasePrefix::Prefix(padded.try_into().unwrap()),
            RawExtraField(vec![1, 2, 3]),
        );
        let err = MoneroPowData::from_header(&header_carrying(&pow_data, height), &rules).unwrap_err();
        assert!(matches!(err, MergeMineError::NonCanonicalCoinbasePrefix(_)), "{err}");
        assert!(err.get_ban_reason().is_some(), "{err}");
    }

    /// Honest prefixes - the default fixture and a realistic coinbase - stay accepted, unchanged, and the prefix
    /// hash is still plain `Keccak-256(prefix || VarInt(len(extra)) || extra)`, so no difficulty moves.
    #[test]
    fn honest_coinbase_prefixes_are_still_accepted_unchanged() {
        let rules = esmeralda();
        let height = DERIVED_COINBASE_ACTIVATION;
        let extra = RawExtraField(encoded_subfield(&SubField::MergeMining(
            VarInt(0),
            Hash::from_slice(&[0x11; 32]),
        )));

        for prefix in [
            default_coinbase_prefix(),
            realistic_coinbase_prefix(1),
            realistic_coinbase_prefix(2),
            realistic_coinbase_prefix(16),
        ] {
            let pow_data = pow_data_with(
                CoinbasePrefix::Prefix(prefix.clone().try_into().unwrap()),
                extra.clone(),
            );
            let header = header_carrying(&pow_data, height);
            let decoded = MoneroPowData::from_header(&header, &rules)
                .unwrap_or_else(|e| panic!("an honest {} byte prefix must be accepted: {e}", prefix.len()));

            let mut expected = Keccak::v256();
            expected.update(&prefix);
            expected.update(&encoded_extra(&extra));
            let mut expected_hash = [0u8; 32];
            expected.finalize(&mut expected_hash);
            assert_eq!(prefix_hash(&decoded), expected_hash);
            assert_eq!(decoded.to_blockhashing_blob(), pow_data.to_blockhashing_blob());
        }
    }

    // -----------------------------------------------------------------------------------------------------------
    // GHSA-3qmx-q9pv-f3m4: the coinbase input vector
    // -----------------------------------------------------------------------------------------------------------

    /// A coinbase prefix built by hand, so that inputs that `monero::TxIn`'s own encoder would never produce can be
    /// expressed. `input_bytes` is spliced in where the input vector goes, count and all.
    fn prefix_with_raw_inputs(input_bytes: &[u8]) -> Vec<u8> {
        let mut encoded = Vec::new();
        VarInt(2).consensus_encode(&mut encoded).unwrap();
        VarInt(0).consensus_encode(&mut encoded).unwrap();
        encoded.extend_from_slice(input_bytes);
        Vec::<TxOut>::new().consensus_encode(&mut encoded).unwrap();
        encoded
    }

    fn prefix_rejection(prefix: Vec<u8>) -> MergeMineError {
        let pow_data = pow_data_with(
            CoinbasePrefix::Prefix(prefix.try_into().unwrap()),
            RawExtraField(vec![1, 2, 3]),
        );
        MoneroPowData::from_header(
            &header_carrying(&pow_data, DERIVED_COINBASE_ACTIVATION),
            &esmeralda(),
        )
        .unwrap_err()
    }

    /// A Monero coinbase has exactly one input. Anything else is refused, and refusing it is bannable.
    #[test]
    fn a_coinbase_prefix_must_carry_exactly_one_input() {
        for count in [0u64, 2, 3, 255] {
            let mut inputs = Vec::new();
            VarInt(count).consensus_encode(&mut inputs).unwrap();
            for _ in 0..count {
                TxIn::Gen { height: VarInt(7) }.consensus_encode(&mut inputs).unwrap();
            }
            let err = prefix_rejection(prefix_with_raw_inputs(&inputs));
            assert!(
                matches!(&err, MergeMineError::NonCanonicalCoinbasePrefix(e) if e.contains("exactly one input")),
                "{count} inputs: {err}"
            );
            assert!(err.get_ban_reason().is_some(), "{count} inputs: {err}");
        }

        // ...and exactly one *is* accepted, so the test above is not passing for the wrong reason.
        let mut inputs = Vec::new();
        vec![TxIn::Gen { height: VarInt(7) }]
            .consensus_encode(&mut inputs)
            .unwrap();
        let prefix = prefix_with_raw_inputs(&inputs);
        let pow_data = pow_data_with(
            CoinbasePrefix::Prefix(prefix.try_into().unwrap()),
            RawExtraField(vec![1, 2, 3]),
        );
        MoneroPowData::from_header(
            &header_carrying(&pow_data, DERIVED_COINBASE_ACTIVATION),
            &esmeralda(),
        )
        .unwrap();
    }

    /// The only input a coinbase may carry is `TxIn::Gen`. `TxIn::ToKey` is a spend, it cannot appear in a
    /// coinbase, and it is the variant that holds the nested `Vec<VarInt>` the next test is about.
    #[test]
    fn a_coinbase_prefix_with_a_spend_input_is_rejected() {
        let mut inputs = Vec::new();
        VarInt(1).consensus_encode(&mut inputs).unwrap();
        inputs.push(0x02); // TxIn::ToKey
        VarInt(0).consensus_encode(&mut inputs).unwrap(); // amount
        vec![VarInt(1)].consensus_encode(&mut inputs).unwrap(); // key_offsets
        inputs.extend_from_slice(&[0x44u8; 32]); // k_image

        let err = prefix_rejection(prefix_with_raw_inputs(&inputs));
        assert!(
            matches!(&err, MergeMineError::NonCanonicalCoinbasePrefix(e) if e.contains("`Gen` input")),
            "{err}"
        );
        assert!(err.get_ban_reason().is_some(), "{err}");
    }

    /// GHSA-3qmx-q9pv-f3m4 follow up: the nested `key_offsets` allocation.
    ///
    /// A generic counted-vector decoder bounds the *outer* vector's count by the bytes remaining, but it hands each element to
    /// `TxIn::consensus_decode`, which for tag `0x02` decodes `key_offsets: Vec<VarInt>` with monero's blanket
    /// `Decodable for Vec<T>`. That reserves `Vec::with_capacity(count)` up front and the only bound is
    /// `size_of::<VarInt>() * count > MAX_VEC_MEM_ALLOC_SIZE`, i.e. `8 * count > 32 MiB`. A count of exactly
    /// `4_194_304` makes that `33_554_432 > 33_554_432`, which is false, so it passes and reserves 32 MiB - off
    /// the nine bytes below, on every peer supplied header.
    ///
    /// The fix does not let the decoder get that far: the input tag is checked before anything is handed to
    /// `TxIn::consensus_decode` at all. The assertion on the message is what pins that down - a message about the
    /// tag means the `ToKey` branch was never entered, whereas one about `key_offsets` would mean the allocation
    /// had already happened and we only rejected the result.
    #[test]
    fn ghsa_3qmx_a_key_offsets_count_cannot_reserve_memory() {
        // Exactly the payload from the advisory review: version, unlock time, one input, `ToKey`, amount 0, then a
        // `key_offsets` count of 4_194_304.
        const KEY_OFFSETS_AT_THE_BOUNDARY: [u8; 9] = [0x02, 0x00, 0x01, 0x02, 0x00, 0x80, 0x80, 0x80, 0x02];
        // Sanity: that really is the count that lands on monero's limit rather than over it.
        assert_eq!(
            VarInt::consensus_decode(&mut [0x80u8, 0x80, 0x80, 0x02].as_slice()).unwrap(),
            VarInt(4_194_304)
        );
        assert_eq!(8 * 4_194_304usize, 32 * 1024 * 1024);

        let err = prefix_rejection(KEY_OFFSETS_AT_THE_BOUNDARY.to_vec());
        assert!(
            matches!(&err, MergeMineError::NonCanonicalCoinbasePrefix(e) if e.contains("`Gen` input")),
            "the input tag must be refused before the decoder is handed the rest: {err}"
        );
        assert!(err.get_ban_reason().is_some(), "{err}");
    }

    /// The other counted vector in the prefix, `outputs`, has no nested allocation to worry about - `TxOut` is a
    /// `VarInt` and a fixed width target - so `decode_coinbase_outputs`' bound is the whole bound there. This pins the
    /// two properties the comment on `decode_coinbase_outputs` claims: a count above the bytes remaining is refused
    /// without being believed, and a `TxOut` really is fixed width once its tag is read.
    #[test]
    fn an_output_count_larger_than_the_bytes_remaining_is_refused() {
        let mut prefix = Vec::new();
        VarInt(2).consensus_encode(&mut prefix).unwrap();
        VarInt(0).consensus_encode(&mut prefix).unwrap();
        vec![TxIn::Gen { height: VarInt(7) }]
            .consensus_encode(&mut prefix)
            .unwrap();
        // 4_194_304 outputs claimed, nothing behind them.
        prefix.extend_from_slice(&[0x80, 0x80, 0x80, 0x02]);

        let err = prefix_rejection(prefix);
        assert!(
            matches!(&err, MergeMineError::NonCanonicalCoinbasePrefix(e) if e.contains("cannot fit in")),
            "{err}"
        );
        assert!(err.get_ban_reason().is_some(), "{err}");
    }
}

/// Story 26.9: the coinbase prefix check on `prefix` and on the shapes it refuses.
pub(crate) fn kat_coinbase_prefix(k: &mut crate::blocks::genesis_kats::Kat, prefix: &[u8]) {
    let mut check = |bytes: &[u8]| k.flag(check_coinbase_prefix_bytes(bytes).is_ok());
    check(prefix);
    check(&prefix[..prefix.len() - 1]);
    let mut longer = prefix.to_vec();
    longer.push(0);
    check(&longer);
    // version 2, unlock time 60, then the inputs: one `Gen` at height 5, and one output.
    let mut head = vec![2u8, 60];
    let outputs = {
        let mut o = vec![1u8, 0, 2];
        o.extend_from_slice(&[7; 32]);
        o
    };
    for inputs in [&[1u8, 0xff, 5][..], &[0], &[2, 0xff, 5, 0xff, 5], &[1, 0x02, 5], &[1, 0xff, 0x85, 0x00]] {
        let mut bytes = head.clone();
        bytes.extend_from_slice(inputs);
        bytes.extend_from_slice(&outputs);
        check(&bytes);
    }
    head.clear();
    check(&head);
}
