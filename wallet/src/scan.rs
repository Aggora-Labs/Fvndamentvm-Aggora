//! Story 3.2: the block scanner. It finds the notes sent to this wallet, on this device, without telling anyone which are its own.
//!
//! # Detection, restated from `docs/note-encryption.md` (the D-234 format; D-32's measured correction still applies)
//!
//! * [x] **Scheme (D-17 decided; D-234 trimmed):** key exchange on **Grumpkin**, **ONE `epk` per transaction**, a 40 B
//!       ciphertext with **no AEAD tag** (the commitment check IS the authentication), a **1-byte view tag per output**,
//!       and a KDF that binds the output's INDEX in its transaction and its commitment.
//!       ⚠️ **Story 22.21 (2026-12-09): that line and the pass-1 line below describe the REPLACED scheme (Story 14.8's D-234 format).** Since Story 24.7a (D-848, D-904) the
//!       tag of an output is **FOUR bytes** (`pair::RECIPIENT_TAG_LEN`, `pair::CHANGE_TAG_LEN`), a hash of the pair's key and a counter (or of the change secret and the
//!       commitment), the scan does **no ECDH per output** (one ECDH and one decapsulation only for a first payment's handshake trailer), and a tag that matches a watched
//!       tag by chance is a false positive of about 2^-32 for each tag compared (`pair::recipient_tag`, `pair::change_tag`; measured as a prefix ladder by
//!       `tests/story_22_21.rs`, which must fall by 2^8 a byte). A scan of other people's outputs therefore opens next to nothing, so false positives give a timing observer
//!       next to nothing; this says nothing of what the scan's requests or its timing show a node (Stories 22.9, 22.10, 22.21).
//! * [x] **Pass 1 (replaced scheme, history; the present one is in the note above):** per output 33 bytes served (`epk` and the tag byte), ONE ECDH `ivk * epk`, ONE
//!       BLAKE2b of the shared secret, compare with the served tag; all but a 2^-8 share of the non-matching outputs stopped there.
//! * [x] **Pass 2, only on the survivors:** take the 40-byte ciphertext and the commitment (fetched for the whole block, see below), then KDF, plaintext and
//!       the commitment check.
//! * [x] **Commitment check (the authentication):** recompute the Poseidon2 commitment from the decrypted plaintext. A
//!       mismatch is **Dropped**: nothing is stored and nothing is reported as a note. Under the D-234 format there is no
//!       AEAD tag, so this check is the authentication itself; the Story 3.2 "griefed note" bookkeeping (a stored,
//!       unspendable note) died with the old format: a wrong plaintext can never open, so there is nothing to record.
//! * [x] **The output's SLOT in its payment** is derived from the block's leaf order, which is consensus: a block appends its matured coinbase leaf, then each
//!       payment's two outputs, slot 0 then slot 1, adjacently, then the public notes. So among a block's ENCRYPTED outputs in leaf order, even ranks are
//!       slot 0 and odd ranks are slot 1; the source carries the derived `slot` in `CompactOutput`. ⭐ **A slot is a position and nothing more (Story 22.3, D-837
//!       item 2): the wallet that built the payment chose at random which slot holds the change, so neither slot is the recipient's and the scan assumes no role
//!       from it.** Every output is tried against both of this wallet's tags (its change tag and its pairs' recipient tags), and the handshake trailer of a first
//!       payment, which rides on slot 0 whichever role slot 0 has, is read for the whole payment.
//! * [x] **A repeated commitment is ONE note** (U-1): counted once, reported as a duplicate.
//! * [x] **Reorg:** each scanned block's hash is kept; a mismatch rolls the store back to the fork height and re-scans. ⛔ **Story 21.2 (D-835):** on a node's
//!       word the wallet goes back at most [`crate::store::ROLLBACK_CAP`] blocks (the node's own rewind cap) below the highest block it has checked; deeper is
//!       [`ScanError::Stranded`], which changes nothing, and only `rescan` goes further. A store whose tree does not start from this launch's first leaf is
//!       [`ScanError::OtherLaunch`] before the node is asked anything.
//! * [x] **Resumable:** a block is committed in ONE atomic save (`Store::apply_scanned_block`).
//! * [x] **Spends are learned from the chain, Story 21.19 (D-835):** a source that serves encrypted outputs also serves each block's nullifiers
//!       ([`ChainSource::block_nullifiers`]). The scanner computes, on this device, the nullifier of every note it holds (dust included) under that
//!       note's own key, and a held note whose nullifier a block lists is recorded spent AT that block's height, in the block's atomic save; a rollback
//!       below it undoes the mark. Its path is freed at once, so a later note can have it (DW-1270). The gRPC source gets the list in the pass-1 read it
//!       already makes, so this adds no request. ⚠️ The note root does not bind nullifiers: see below.
//! * [x] **A payment's inclusion is a fact of this scan, Story 21.9 (D-835):** while it reads a block, a scan that keeps a tree matches the block's leaves
//!       against the two outputs of every payment beside the wallet (`inclusion.rs`) and records, with the block's atomic save, the payment whose outputs
//!       are adjacent leaves ("included") or whose nullifier the block lists without them ("superseded"). A rollback below the block undoes the record and
//!       the report says so ([`ScanReport::undone`]). The match needs no request and sends nothing: it costs one lookup a leaf. A block that holds a
//!       payment's outputs spends its coins whatever nullifiers it lists, so the held notes it spends are marked at that height too.
//! * [x] **D-33 item 8:** a node may serve `epk` uncompressed; the served `y` is checked against the chain's `x` first.
//!
//! ⚠️ **The spec asked for the view tag to be checked "before any elliptic-curve work". That is not possible, and D-32
//! measured it:** the tag is a hash of the ECDH shared secret, so the one scalar multiplication per output (89% of a
//! scan's cost) has already been done when the tag can be read. What the tag skips is the KDF, the decryption and the
//! Poseidon2 commitment; since Story 16.9 it skips no download over gRPC (below). This scanner does what the format
//! allows: pass 1 does the ECDH, pass 2 does everything else on the 2^-8 share the one-byte tag let through.
//! ⚠️ **That paragraph is the replaced scheme's (D-32 measured the D-234 format, one ECDH per output, 1-byte tag).** Under the pair-key scheme of Story 24.7a the tag does not
//! come from an ECDH at all, so the order the spec asked for is the one the scan has: a tag is compared with the watched tags first (a hash-table lookup, plus one keyed hash
//! of the commitment for the change tag), and the commitment check, the keystream and the Poseidon2 commitment follow only for a match, which for an output that is not
//! this wallet's happens about once in 2^32 tags compared (Story 22.21's ladder). The one-byte tag's 2^-8 share is the replaced scheme's, kept here as the dated record.
//!
//! # The wallet's own note tree, Story 3.7
//!
//! A source that [`ChainSource::serves_tree`] also hands the scanner the commitment of EVERY leaf of each block ([`ChainSource::block_leaves`], from data
//! the two passes already fetch: the public notes' commitments and the encrypted outputs' ones, so this adds no request) and the node's note root at its tip
//! ([`ChainSource::tip_note_root`]). The wallet keeps a tree of its own from those leaves (`tree.rs`, saved with each block in the same atomic save) with one path
//! per note it holds, and when a scan reaches the tip it compares its root with the node's: **equal, and the tree is trusted to spend from; different, and every
//! block since the last agreement is removed from the store (notes and tree) and the scan fails naming the tip block.** The root is read at the TIP only: a
//! node cannot serve every old block's root at O(1), so a wrong leaf is caught when the scan arrives and undone as a whole, never stored. This closes DW-355: a
//! self-consistent public note the tree does not hold makes the roots differ, so it is removed with the rest. A wallet file from before this (no tree) is
//! scanned again from genesis, with one line saying so, never refused. The tree adds no request that depends on what the wallet holds (Story 16.9).
//! ⭐ **Story 22.9 (D-836, finding L12): the height a scan resumes from is a function of this wallet (its last scanned height plus one), so no request names it exactly.** Every window
//! the gRPC source asks for (public notes, pass 1, headers) starts at a multiple of its span counted from block 1 (`grpc::window_start`), and a scan that resumes inside a
//! bucket first reads the blocks of that bucket below its resume height again and discards them ([`ChainSource::cover_from`], the COVER READ: nothing of a cover block is
//! stored, counted, found or reported twice). So the requests of two wallets that stopped in one bucket are the same bytes in the same order, and the requests of a scan are
//! a function of the chain, the tip and the bucket alone. The bucket is 16 blocks by default (about sixteen minutes at the 60 s block); `--scan-bucket` widens it, at a
//! download of up to a bucket a scan. ⚠️ The node still learns the resume height to within a bucket (`docs/wallet/wallet-ux.md` rule 3).
//! ⭐ **Story 22.10 (D-836, finding L15): the requests of a window are sent as a burst, then its blocks are processed.** A scan used to ask for the ciphertexts of block
//! `h + 1` only after the whole of block `h` was processed, and that processing differs with what the block holds for this wallet (a tag that matched costs a hash and a
//! commitment check, an opened trailer a pair's tag table and a look-back, a found note a path), so a node that sent a block sealed to a candidate address and timed the next request could
//! test whether the wallet held it. Now [`ChainSource::read_block`] makes the source read a RUN of blocks together (the gRPC source's burst: the blocks of a pass-1 window of 16 from here,
//! cut at an output budget), in the order a scan always asked for them, and the scan then processes the run with no request left to send in it, so inside a burst the gaps between
//! requests are the network's. A block's leaves are held to its header's note root BEFORE any of its outputs is tried, for a node that serves a header; that stops the trial of outputs the
//! leaves do not account for, for a header this wallet would accept, and it is no defence against a node that invents its header too (no proof of work is checked, D-803). The encrypted
//! outputs of a block are bounded by the byte cap (`grpc::max_encrypted_outputs`). ⚠️ **The residual, said plainly:** the gap BETWEEN two bursts holds the work of the whole run, which grows with
//! the matches in it, so a node that times the gap before the next window still learns how much work the run took; with no match in the run the run's work does not depend on a match, though it still differs with the wallet's size and store. A match costs
//! microseconds to milliseconds (`[INFERRED]`; `benches/scan_cost.rs`); the probe now shows at burst granularity instead of block granularity, nobody has measured the signal before or after, and it is not zero. No delay is added. Since Story 24.7a the scan makes one key agreement per
//! handshake TRAILER (one ECDH and one decapsulation, whether or not the trailer is this wallet's) and none per output or match, so there is no second agreement that depends on a match (DW-867).
//!
//! ⚠️ **What the node learns (Story 16.9, DW-361: it used to be the survivors).** The gRPC source asks the node, in pass 1's step, for the
//! ciphertext of EVERY encrypted output of a block that has at least one (the positions pass 1 has just made public), whether or not any tag
//! matched, in chunks of the node's cap and in leaf order; `full_outputs` then answers from what was fetched and sends nothing. So the bytes
//! sent are a function of the block and not of this wallet: a block with no survivor is asked for exactly like a block with one. The cost is the
//! download the tag used to save (72 B an output). What REMAINS visible to a node from a scan: the height it starts from, to within a bucket (the wallet's own, or the one the user names with
//! `rescan --from`; finding L12 of the AGC-17 report, Story 22.9; a first scan or a restore starts at block 1 and shows that it does; a look-back or a reorganisation re-reads
//! from a lower start and shows that too), which blocks the wallet scans (all of them from there) and when it asks (what the timing shows is said in the Story 22.10 paragraph below; no wall-clock figure is claimed here). Other commands tell a node
//! more (`docs/design.md` section 9, the dated note of 2026-11-28). This is not claimed to be a complete list.
//! A `ChainSource` of another kind (a test's, or a future one) is free to behave otherwise; this is the contract the gRPC source keeps.
//! D-62 forbids server-assisted scanning; this is not that. Nothing secret is ever sent.
//!
//! # Public notes, Story 9.2 (D-131): a second, by-`pk` pass
//!
//! A coinbase, a Foundation payment and a stage release are NOT encrypted: their opening `(pk, amount, r, stamp)` is derivable from
//! public block data, so the payee finds them by comparing `pk` with its own, with no key exchange and no view tag. Pass 1 cannot see them
//! (it assumes every output has an `epk`; one without counts as malformed) so they get their own seam, [`ChainSource::public_notes`], read
//! beside `compact_outputs`. For each block the source serves the public notes with their leaf index; this pass keeps those whose `pk` is
//! the wallet's (Story 21.1: after EVERY served opening, whoever it is paid to, has been hashed and compared with its commitment) and stores them
//! with the block's height like any found note, so a rollback removes them with it. ⚠️ A coinbase `amount` is `reward + fees - P`, derived
//! by the NODE (it needs the whole block and its item fees); the wallet takes the served amount and never recomputes it. The commitment
//! check binds the opening to the SERVED commitment only: ⚠️ that check alone does not tie the commitment to `note_root`, so a hostile source can serve a self-consistent note the tree does not hold and the wallet stores and
//! balances it, though it can never be spent (DW-355: closed by the tree and the root check of Story 3.7, below, for a source that serves them).
//! A source that DECLARES it cannot serve encrypted outputs (`serves_encrypted_outputs() == false`) is scanned for public notes only, and the
//! report says so: a wallet must never read "nothing found" as "nothing sent". The gRPC source always declares `true` (Story 9.5), so a node
//! without the encrypted-output routes fails its scan loudly rather than being scanned for public notes only.
//!
//! # What the note root does not bind, Story 21.1
//!
//! The root binds commitments, not what a wallet finds its notes with, so a node could serve the true tree and still hide a payment. The scanner checks two such
//! things itself, for every [`ChainSource`]: a block's served `epoch` must be the one its height gives on the source's network (an encrypted note opens only under
//! its own epoch, so a wrong one drops it in silence), and every public note's opening must hash to its leaf, the wallet's own and every other's (another `pk` on
//! the wallet's note used to be skipped before anything was hashed). Either failing is [`ScanError::BadSource`] and nothing from the block is stored.
//! ⚠️ The residue is in `docs/wallet/wallet-ux.md` section 6.5: this does not make one node's answer complete.
//!
//! Nor does it bind a block's nullifiers (Story 21.19): a node can leave one out, so a spent coin is counted, or list one for a coin it saw offered, so an
//! unspent coin is not counted until a `rescan` against another node. What the scanner refuses is what it can see: for the gRPC source, a block that holds
//! payments and lists none, a nullifier of the wrong width, and more or fewer than the block's payments publish (`grpc.rs`). `docs/wallet/wallet-ux.md` section 6.6.
//!
//! The scanner opens no socket itself. [`ChainSource`] is the seam Story 2.6's gRPC endpoint plugs into.
use crate::enc::{ScanKey, CT_LEN};
use crate::pair::{PairOutput, TRAILER_LEN};
use crate::pair_state::{FoundBy, History, PairTx, Payee, Payer};
use crate::hash::{Field, HashError, Hasher};
use crate::inclusion::{self, Fact, PaymentWatch, Undone};
use crate::keys::Keys;
use crate::note::Note;
use crate::store::{Spend, Store, StoreError, TreeBlock};
use crate::view::{agc, epoch_of_height};
use agc_constants::{agc_network_leaf, Network};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use zeroize::Zeroizing;

/// What a node tells a scanner about the chain's end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tip {
    pub height: u64,
    pub hash: Field,
}

/// One block, without its outputs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockMeta {
    pub height: u64,
    pub hash: Field,
    pub prev_hash: Field,
    /// The epoch the block's notes are stamped with (public; the plaintext does not carry it).
    pub epoch: u32,
    /// The position in the note tree of this block's first output.
    pub first_index: u64,
    pub output_count: u32,
}

/// Pass 1's record (Story 24.7a): an output's 4-byte tag, the handshake trailer on a first payment's slot 0 output, and where it sits in its payment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompactOutput {
    /// The 4-byte tag (the recipient's tag of the pair, or the change tag).
    pub tag: [u8; 4],
    /// The 800 B handshake trailer a FIRST payment carries on its slot 0 output; `None` on every other output.
    pub trailer: Option<Box<[u8; TRAILER_LEN]>>,
    /// `false` for a public note's leaf (a coinbase, a Foundation payment or a release), which has no tag and no ciphertext; the by-`pk` pass reads those.
    pub encrypted: bool,
    /// The output's slot in its payment (0 or 1), derived by the SOURCE from the block's leaf order (see the module doc), never a node-sent field: a payment's two
    /// output leaves are adjacent and every public leaf sits outside the payment run.
    pub slot: u8,
}

/// Pass 2's record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FullOutput {
    pub commitment: Field,
    pub ciphertext: [u8; CT_LEN],
}

/// Story 9.2: a public note as a node serves it: its opening, the commitment the chain holds for it, and its leaf. The tag field is not
/// needed (a public note has no view tag to test).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicNote {
    pub leaf_index: u64,
    pub pk: Field,
    pub amount: u64,
    pub r: Field,
    pub stamp: u32,
    pub commitment: Field,
}

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct SourceError(pub String);

/// ⭐ **Story 21.31 (D-835, D-915): the founder checkpoint a scan holds the chain to** (`founder::Held::pin`). `binding`: the scan stops rather than store a block at
/// `height` that is not `block_hash`, and refuses a reorganisation below it once the wallet has scanned past it; advisory (`false`): it is compared and said, never
/// enforced. `conflict`: the founder key signed a second block at `height`; no scan runs until the user clears the record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FounderPin {
    pub height: u64,
    pub block_hash: Field,
    pub binding: bool,
    pub conflict: Option<Field>,
    /// LocalNet's published key (for the words: it vouches for nothing).
    pub published: bool,
}

/// Story 21.18: what a source says when asked for a block's header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HeaderAnswer {
    /// This source has no such read at all (a test double): nothing is checked and nothing is said.
    NotOffered,
    /// The node could not give it, for this reason, which the user is told; the scan goes on as before.
    Unavailable(String),
    /// The 155 B stripped form (`evidence::STRIPPED_HEADER_BYTES`). Nothing about it is believed before `chain::read_header`.
    Header(Vec<u8>),
}

/// Where blocks come from. `compact_outputs` is pass 1 and `full_outputs` pass 2: a source that serves whole outputs for
/// pass 1 reintroduces the 5.9 GB a day (`docs/note-encryption.md`).
pub trait ChainSource {
    fn tip(&mut self) -> Result<Tip, SourceError>;
    fn block_meta(&mut self, height: u64) -> Result<BlockMeta, SourceError>;
    /// Every output of the block, in leaf order.
    fn compact_outputs(&mut self, height: u64) -> Result<Vec<CompactOutput>, SourceError>;
    /// The outputs at `positions` (indices into the block), in the order asked. (The gRPC source answers from the whole block it fetched in
    /// `compact_outputs`, Story 16.9; a source may do that or ask for these positions.)
    fn full_outputs(&mut self, height: u64, positions: &[u32]) -> Result<Vec<FullOutput>, SourceError>;
    /// **Story 21.19 (D-835): the nullifiers block `height`'s payments publish**, in the block's order. Called after `compact_outputs`, only of a source
    /// that serves encrypted outputs. An empty list says no coin was spent in the block, so a source that cannot tell that of a block with payments must
    /// answer with an error (the gRPC source does, for an older node). Default: none, so a source that predates it scans exactly as it did and teaches the
    /// wallet no spend.
    fn block_nullifiers(&mut self, _height: u64) -> Result<Vec<Field>, SourceError> {
        Ok(Vec::new())
    }
    /// Story 9.2: the block's PUBLIC notes (coinbase, Foundation, release), in leaf order, each with its tree index. Read by the by-`pk`
    /// pass beside `compact_outputs`, which cannot carry them (it assumes every output has an `epk`). Default: none, so a source that
    /// predates the pass scans exactly as it did.
    fn public_notes(&mut self, _height: u64) -> Result<Vec<PublicNote>, SourceError> {
        Ok(Vec::new())
    }
    /// Story 9.2: whether `compact_outputs` and `full_outputs` serve the block's encrypted outputs. `false` (a source that declares it
    /// cannot): neither is called, and the report says only public notes were looked for. The gRPC source never declares `false` (Story
    /// 9.5); against a node without the routes its scan is an error.
    fn serves_encrypted_outputs(&self) -> bool {
        true
    }
    /// ⭐ **Story 21.20 (D-835, T15): what the node said of its own sync state in the last answer it gave** (`synced`, `tip_age_secs`). Default: unknown, so
    /// a source that predates it scans and reports exactly as it did.
    fn node_sync(&self) -> crate::node_sync::NodeSync {
        crate::node_sync::NodeSync::UNKNOWN
    }
    /// Story 21.20: `host:port` of the node behind this source, for the sentence that says it is not synced. Default: none.
    fn node_name(&self) -> String {
        String::new()
    }
    /// Story 3.7: whether this source serves the leaves of each block ([`ChainSource::block_leaves`]) and its tip's note root
    /// ([`ChainSource::tip_note_root`]), so the scanner keeps a note tree and checks it against the node. Default `false`: a source that predates it
    /// scans exactly as it did, and the store drops any tree a block applied without leaves would leave behind.
    fn serves_tree(&self) -> bool {
        false
    }
    /// ⭐ **Story 22.10 (D-836, finding L15): what this source asks the node for, for block `height`, BEFORE the scan does any work on it.** The scan calls it once
    /// per block, right after the block's meta, epoch, parent, header and leaf numbering are checked and before [`ChainSource::block_leaves`], so a source may read a
    /// run of blocks together here (the gRPC source's BURST, `grpc.rs`) and the scan then works on them with no request left to send: the gap before the next request
    /// does not hold this block's work. It must send the requests a scan of the block would send, in that order, and a function of the chain and not of this wallet.
    /// Idempotent for a height already read. Default: nothing to read ahead.
    fn read_block(&mut self, _height: u64) -> Result<(), SourceError> {
        Ok(())
    }
    /// Story 3.7 (only when [`ChainSource::serves_tree`]): the commitment of every leaf of block `height`, in leaf order, `output_count` of them. ⭐ Story 22.10: called
    /// BEFORE any output of the block is tried (after [`ChainSource::read_block`]), so that the leaves can be held to the header's note root first; a source answers
    /// from what `read_block` (or its own state) holds, and must not need the scan's passes to have run on the block.
    fn block_leaves(&mut self, _height: u64) -> Result<Option<Vec<Field>>, SourceError> {
        Ok(None)
    }
    /// **Story 16.38 (D-824 section 1, DW-1024): the leaf at index 0 of this chain's note tree**, which belongs to the genesis and to no block: the first leaf of
    /// the network. ⛔ It comes from the WALLET'S OWN compiled-in constant for its network (`agc_constants::agc_network_leaf`), never from the node it reads
    /// (a node that chose it could choose the tree the wallet proves against: D-803). `Some` makes the scanner seed its tree with it, so every
    /// block's `first_index` counts it (block 1 starts at leaf 1); `None` (the default, and every test source that models a tree with no first leaf) leaves
    /// the tree to start empty, as before.
    fn genesis_leaf(&self) -> Option<Field> {
        None
    }
    /// **Story 21.1: the network this source's chain is on.** It fixes the epoch length every served [`BlockMeta::epoch`] is held to
    /// (`view::epoch_of_height`, the wallet's compiled-in `agc_constants::agc_blocks_per_epoch`). ⛔ Never the node's word. The default is the network whose
    /// first leaf [`ChainSource::genesis_leaf`] is, and MainNet when that names no other (MainNet is also the CLI's default `--network`). No answer turns the
    /// check off.
    fn network(&self) -> Network {
        let leaf = self.genesis_leaf();
        [Network::TestNet, Network::LocalNet].into_iter().find(|n| leaf == Some(agc_network_leaf(*n))).unwrap_or(Network::MainNet)
    }
    /// **Story 21.18: the hash block 1 must name as its parent**, from the wallet's own compiled-in table (`chain::genesis_id`), never the node's word.
    /// `None` for a source that models no genesis (no [`ChainSource::genesis_leaf`]).
    fn genesis_id(&self) -> Option<Field> {
        self.genesis_leaf().map(|_| crate::chain::genesis_id(self.network()))
    }
    /// **Story 21.18: block `height`'s header.** Default: not offered, so a source that predates it scans as it did.
    fn block_header(&mut self, _height: u64) -> Result<HeaderAnswer, SourceError> {
        Ok(HeaderAnswer::NotOffered)
    }
    /// ⭐ **Story 22.9 (D-836, finding L12): the height the scan's COVER READ starts from** for a scan that resumes at `height`: the start of the bucket that holds it.
    /// The scan reads the blocks from here up to `height - 1` again before it goes on, and discards them, so that a node that sees the requests cannot tell where
    /// in the bucket this wallet stopped. Default: `height` itself, so a source that is not a node (a test's) reads nothing extra.
    fn cover_from(&self, height: u64) -> u64 {
        height
    }
    /// Story 21.9: `host:port` of the node this source reads, recorded with a payment's inclusion so the wallet can say whose chain it scanned. Default:
    /// none, for a source with no address.
    fn served_by(&self) -> String {
        String::new()
    }
    /// Story 3.7 (only when [`ChainSource::serves_tree`]): the node's note-tree root as of the tip the last [`ChainSource::tip`] returned.
    fn tip_note_root(&mut self) -> Result<Option<Field>, SourceError> {
        Ok(None)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ScanError {
    #[error("the chain source failed: {0}")]
    Source(#[from] SourceError),
    #[error("the chain source answered inconsistently: {0}")]
    BadSource(String),
    /// Story 21.18 (DW-956): block 1 does not name this network's genesis, or a header is another network's.
    #[error("{}", crate::words::wrong_genesis(*.network))]
    WrongGenesis { network: Network },
    /// Story 21.18: the node's newest block is dated further ahead of this device's clock than the chain allows.
    #[error("{}", crate::words::tip_from_the_future(*.height, *.ahead, *.limit))]
    FutureTip { height: u64, ahead: u64, limit: u64 },
    #[error("{0}")]
    Store(#[from] StoreError),
    #[error("{0}")]
    Hash(#[from] HashError),
    /// Story 21.9: a payment file beside the wallet could not be read. A block read without it would never be matched against it again by a plain scan, so
    /// nothing is read at all.
    #[error("{}", crate::words::payment_files_unreadable(.0))]
    PaymentFiles(String),
    #[error("the chain kept changing under the scan; nothing wrong is stored, run the scan again")]
    Unsettled,
    /// Story 3.7 (DW-355): the tree this wallet built from the leaves the node served does not have the root the node reports at its tip.
    #[error("the note tree this wallet built does not match the node's note root at block {height}: the node served a leaf the chain does not hold, or left one out. Everything this scan stored above block {rolled_back_to} was removed; nothing from it is kept. Scan again, or ask another node. If this node is not a MainNet node, pass --network test or --network local: this wallet acts on MainNet unless told otherwise.")]
    TreeMismatch { height: u64, rolled_back_to: u64 },
    /// Story 18.4 (DR-6, I/O row C1) and Story 21.2 (D-835), ONE rule: the node cannot be followed from what this wallet recorded. Either its tip is below every
    /// recorded block (nothing to compare), or following it would take the wallet more than [`crate::store::ROLLBACK_CAP`] blocks below the highest block it
    /// checked. The scan cannot tell a node that is behind or on another branch from a wallet that was fed blocks the chain does not have, so it changes
    /// nothing and names the command that goes further.
    #[error("this scan stopped, and by this stop nothing was changed: the node's tip is block {tip} and this wallet recorded blocks up to {last}. Either that tip is below every block this wallet recorded, or following this node would take the wallet more than {cap} blocks below the highest block it checked, further than the chain itself reorganises, which one node's word cannot do. The likely cause: your node, or the node you used before, followed another branch for more than a day. (A wallet file of another launch that is too old to show its first leaf gets this stop too.) If this node is only behind, wait for it or ask another. Only `agc-wallet rescan --node HOST:PORT` goes further: run it against a node you trust, with the same --network; it forgets what was scanned and scans again, and keeps your seed, your award keys and your outbox.", cap = crate::store::ROLLBACK_CAP)]
    Stranded { tip: u64, last: u64 },
    /// Story 21.2 (DW-1059, DW-1213): the store's note tree does not start from the first leaf this build has compiled in for `network`, so no node's root can
    /// agree with it. Said before anything is asked or changed; re-seeding is the user's `rescan`.
    #[error("this wallet file's note tree does not start from this launch's first leaf for {network:?}. Nothing was changed. If the wallet belongs to another network, run the command again with the right --network. Otherwise the file was written by a build of another launch (or one from before the note tree had a first leaf). To re-seed it, run `agc-wallet rescan --node HOST:PORT` with the matching --network and without --from: it forgets what was scanned and scans again from block 1, and keeps your seed, your award keys and your outbox.")]
    OtherLaunch { network: Network },
    /// ⭐ Story 21.31: the node's chain does not hold the block a binding founder checkpoint names at `height` (`served`: the node's block there, `None` when its
    /// chain does not reach it). Nothing of that block or after it is stored, and nothing below it is rolled back.
    #[error("{}", crate::founder::contradicted(*.height, .vouched, .served.as_ref(), *.published, *.at))]
    CheckpointContradicted { height: u64, vouched: Field, served: Option<Field>, published: bool, at: crate::founder::Contradiction },
    /// ⭐ Story 21.31: the founder key signed two different blocks at `height`. The scan does not run until the user has read it and cleared the record.
    #[error("{}", crate::founder::conflict(*.height, .held, .offered, *.published))]
    CheckpointConflict { height: u64, held: Field, offered: Field, published: bool },
}

/// A sync that stopped part-way. Every block before the failure is committed and will not be scanned again, so
/// `partial` is the only time the user can be told what those blocks held: a caller must show its messages too.
#[derive(Debug, thiserror::Error)]
#[error("{error}")]
pub struct ScanFailed {
    pub error: ScanError,
    pub partial: ScanReport,
}

/// Work done, by kind. Since Story 24.7a `ecdh` counts the handshake trailers tried (one ECDH and one decapsulation each), not the outputs: the scan does no
/// ECDH per output. For a block of other people's notes `decrypt_attempts` is the tag false positives (about 2^-32 for each tag compared, Story 22.21), which is
/// all a timing observer could learn from a match.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScanStats {
    pub outputs: usize,
    pub malformed: usize,
    pub ecdh: usize,
    pub tag_matches: usize,
    pub decrypt_attempts: usize,
    /// Survivors whose plaintext did not reproduce the commitment (D-234's authentication): dropped, never stored.
    /// Almost all are the tag's false positives on other people's outputs: since Story 24.7a the tag is four bytes, so about 2^-32 for each tag compared
    /// (the 2^-8 of the replaced one-byte tag is history; Story 22.21 measures the ladder).
    pub dropped: usize,
    /// Story 9.2: public notes the source served (any `pk`).
    pub public_notes: usize,
    /// ⭐ Story 22.12 (D-836): public notes found under a one-time key: a coinbase of this wallet's (by the height its `r` names) or a Foundation payee key in the window.
    pub one_time_found: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundNote {
    pub height: u64,
    pub leaf_index: u64,
    pub amount: u64,
    pub commitment: Field,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScanReport {
    pub blocks_scanned: u64,
    pub stats: ScanStats,
    pub found: Vec<FoundNote>,
    /// Commitments that arrived again and were counted once (U-1).
    pub duplicates: Vec<Field>,
    /// A reorg: the height the store was rolled back to and how many notes that removed.
    pub rolled_back_to: Option<u64>,
    pub notes_removed: usize,
    /// Story 9.2: the source does not serve encrypted outputs, so this scan looked for coinbase, Foundation and release notes ONLY.
    /// Never hidden: "found nothing" is not "nothing was sent" while this is set.
    pub encrypted_outputs_skipped: bool,
    /// Story 9.2: blocks from this height up had been scanned for public notes only (by a source that serves no encrypted outputs);
    /// this scan's source serves them, so the wallet rolled back to the block before it and scanned those blocks again.
    pub rescanned_from: Option<u64>,
    /// Story 3.7: this wallet file kept no note tree (written before it), so it was reset and scans from genesis to build one.
    pub tree_rebuilt: bool,
    /// Story 21.22: this scan left a note without a path (`store::MAX_PATHED_NOTES`); how many the wallet holds without one now. 0: it left none.
    pub held_without_path: usize,
    /// Story 21.19: the wallet still holds blocks up to this height that were scanned before it read spends, so a coin spent in them may be counted (0: none).
    pub spends_unread_through: u64,
    /// Story 21.9: payments whose record (included, or superseded) was counted before this scan and is not the same after it.
    pub undone: Vec<Undone>,
    /// **Story 21.10:** payments in `outbox/refused/` or `outbox/abandoned/` that this scan is the first to count as included: where each file is, and the
    /// block.
    pub mined_set_aside: Vec<(PathBuf, u64)>,
    /// **Story 21.10:** payments the wallet let go after this scan, by the root window (`route::release_due`). The scan itself moves no file: its caller
    /// releases and records it here, so that it is said with the rest.
    pub released: Vec<crate::route::Released>,
    /// **Story 21.10:** payments that were due to be let go and whose file could not be moved, recorded here by the same caller.
    pub not_moved: Vec<crate::route::NotMoved>,
    /// Story 21.18: why the chain check could not be made of some or all of what this scan read (`None`: it was, or the source offers no headers at all).
    pub chain_unchecked: Option<String>,
    /// Story 21.18: the tip's height and its age in seconds by this device's clock (negative: dated ahead, within the limit), from its checked header.
    pub tip_age: Option<(u64, i64)>,
    /// Story 21.18: how many of the blocks this scan read were checked against their headers.
    pub headers_checked: u64,
    /// ⭐ Story 22.9: how many blocks below the resume height this scan read again and discarded (the cover read), so that the requests do not name that height.
    /// Nothing of them is stored, counted or reported.
    pub cover_blocks: u64,
    /// ⭐ Story 24.7b (D-901 items 3 and 4): this scan met a payment of this wallet's own that this wallet file has no record of (the file is older than a payment, or
    /// another copy of it is in use), so it discarded the payment keys it kept for paying: the next payment to each person is a first payment again.
    pub pairs_discarded: bool,
    /// ⭐ Story 24.7b: how many idle pairs THIS scan forgot over the bound ([`ScanReport::max_payers`]), not the file's running total; 0 means none. A later payment under
    /// a forgotten pair is not found by a scan, and a plain `rescan` does not find it either while the chain is the same: it reads the same blocks in the same order under
    /// the same bound. `rescan --max-payers` does, with a bound large enough.
    pub pairs_forgotten: u64,
    /// The bound on idle pairs this scan kept to ([`Store::max_payers`]).
    pub max_payers: usize,
    /// DW-2262: blocks were undone in this scan and the file had forgotten pairs before it: how many (the running total); 0 means none. What pushed them out may have been in
    /// the undone blocks, and only a scan from the start brings them back.
    pub forgotten_before_undone_blocks: u64,
    /// ⭐ Story 21.20 (D-835, T15): the node's own word on its sync state in the last answer this scan read (`NodeSync::UNKNOWN` from a source that has none).
    /// A node that is not synced is said so in the report, because everything this scan read is an older chain's.
    pub node_sync: crate::node_sync::NodeSync,
    /// Story 21.20: the name of the node the scan read (`host:port`), for that sentence; empty from a source with no address.
    pub node_name: String,
    /// ⭐ Story 21.31: the block this scan read at the held founder checkpoint's height, as `(height, hash)` (`None`: it read no block there).
    pub checkpoint_served: Option<(u64, Field)>,
    /// ⭐ Story 21.31 (review): that block's header was NOT read (the node does not offer the header route, or it was unavailable), so its hash is the node's word.
    pub checkpoint_header_unchecked: bool,
    /// ⭐ Story 21.31: what the founder checkpoint says of the chain scanned (`founder::state_lines`), filled in by the caller that holds the record.
    pub founder: Vec<String>,
}

impl ScanReport {
    /// What the user is told, plainly.
    pub fn messages(&self) -> Vec<String> {
        self.messages_at(None)
    }

    /// As [`messages`](Self::messages), and with the scan's tip given, each received payment also says how deep it is (Story 18.2, DR-17).
    pub fn messages_at(&self, tip: Option<u64>) -> Vec<String> {
        let mut m = Vec::new();
        if self.encrypted_outputs_skipped {
            m.push(
                "This node does not yet serve encrypted payments to a wallet. Only coinbase, Foundation and release notes were looked for; \
                 a payment sent to you in the ordinary way will not appear until this wallet scans a node that serves it, which goes \
                 back and scans these blocks again."
                    .into(),
            );
        }
        if self.tree_rebuilt {
            m.push("This wallet file kept no note tree, which a payment needs; it is scanning from the start to build one.".into());
        }
        if let Some(h) = self.rescanned_from {
            m.push(format!(
                "Blocks from {h} had been scanned for coinbase, Foundation and release notes only; they were scanned again for every payment."
            ));
        }
        if let Some(h) = self.rolled_back_to {
            m.push(format!(
                "The chain was reorganised: {} note(s) found above block {h} were removed and the blocks scanned again.",
                self.notes_removed
            ));
        }
        for f in &self.found {
            m.push(match tip {
                Some(t) => format!("Found a payment of {} in block {}, {}.", agc(u128::from(f.amount)), f.height, crate::words::receive_depth(f.height, t)),
                None => format!("Found a payment of {} in block {}.", agc(u128::from(f.amount)), f.height),
            });
        }
        for _ in &self.duplicates {
            m.push("A payment arrived twice with the same commitment. Only one copy can ever be spent, so it counts once.".into());
        }
        for u in &self.undone {
            m.push(crate::words::record_undone(u));
        }
        for (file, height) in &self.mined_set_aside {
            m.push(crate::words::set_aside_mined(file, *height));
        }
        for r in &self.released {
            m.push(crate::words::released(r));
        }
        for n in &self.not_moved {
            m.push(crate::words::release_not_moved(n));
        }
        if self.held_without_path > 0 {
            m.push(crate::words::scan_left_without_path(self.held_without_path, crate::store::MAX_PATHED_NOTES));
        }
        if self.spends_unread_through > 0 {
            m.push(crate::words::spends_unread(self.spends_unread_through));
        }
        // Story 21.20: a node that is behind (or stale) is not the chain, and everything above was read from it.
        if let Some(line) = crate::words::node_state(&self.node_name, &self.node_sync) {
            m.push(line);
        } else if !self.node_name.is_empty() && self.node_sync.verdict() == crate::node_sync::SyncVerdict::Unknown {
            // An older node sends neither field: said as unknown, never as synced.
            m.push(crate::words::node_sync_unsaid(&self.node_name));
        }
        // Story 21.18: what the headers showed, and what they cannot show.
        if let Some((height, age)) = self.tip_age {
            m.push(crate::words::tip_age(height, age));
        }
        if let Some(why) = &self.chain_unchecked {
            m.push(crate::words::chain_not_checked(why));
        }
        if self.headers_checked > 0 {
            m.push(crate::words::chain_checked(self.headers_checked));
        }
        if self.pairs_discarded {
            m.push(crate::words::PAIRS_DISCARDED.into());
        }
        if self.pairs_forgotten > 0 {
            m.push(crate::words::pairs_forgotten(self.pairs_forgotten, self.max_payers));
        }
        if self.forgotten_before_undone_blocks > 0 {
            m.push(crate::words::pairs_forgotten_before_undone_blocks(self.forgotten_before_undone_blocks, self.max_payers));
        }
        // Story 21.31: the founder checkpoint's sentences (`founder.rs`).
        m.extend(self.founder.iter().cloned());
        m
    }
}

const MAX_RESTARTS: usize = 8;

struct BlockResult {
    found: Vec<Note>,
    /// Story 21.1: `(leaf index, commitment)` of EVERY public note served for the block, each already shown to be its opening's hash and inside the block's
    /// leaf span. A scan that keeps a tree holds each one to the leaf it puts in the tree.
    public: Vec<(u64, Field)>,
    /// Story 21.19: the nullifiers the block's payments publish, as the source serves them.
    nullifiers: Vec<Field>,
}

/// **Story 21.19: what each held note will show in a block when it is spent.** Computed on this device from the wallet's seed (`H(sk, commitment)`: the
/// address key's secret for a note paid to the address, an award key's for a note paid to it) and compared there with what a block lists. Nothing of it
/// is ever sent.
struct SpendWatch {
    /// `(pk, sk)`: the address key and each bound award key.
    keys: Vec<(Field, Zeroizing<Field>)>,
    /// nullifier -> the held note's commitment.
    by_nullifier: HashMap<Field, Field>,
    /// ⭐ Story 22.12: finds the key of a note held under a one-time key (a coinbase's, a Foundation payee's), which is no key of `keys` above.
    one_time: crate::one_time::Resolver,
}

impl SpendWatch {
    /// Watches every held note whose spend is not recorded, as the store stands now (a rollback changes that, so a scan builds this after it).
    fn of(store: &Store, hasher: &mut Hasher) -> Result<SpendWatch, ScanError> {
        let bad = |e: crate::keys::KeyError| StoreError::Unreadable(format!("the seed gives no spend key: {e}"));
        let entropy = store.entropy()?;
        // D-902: the spend keys are those of the network the file is for.
        let network = store.network()?;
        let own = Keys::from_entropy(&entropy, network, hasher).map_err(bad)?;
        let mut keys = vec![(own.address().pk, Zeroizing::new(*own.spend_key()))];
        for (c, pk) in store.awards()? {
            keys.push((pk, Keys::award_secret(&entropy, network, &c).map_err(bad)?));
        }
        let one_time = crate::one_time::Resolver::new(&entropy, network, store.foundation_next()).map_err(bad)?;
        let mut watch = SpendWatch { keys, by_nullifier: HashMap::new(), one_time };
        for n in store.notes_to_watch()? {
            watch.add(hasher, &n)?;
        }
        Ok(watch)
    }

    fn add(&mut self, hasher: &mut Hasher, note: &Note) -> Result<(), HashError> {
        if let Some((_, sk)) = self.keys.iter().find(|(pk, _)| *pk == note.pk) {
            self.by_nullifier.insert(note.nullifier(hasher, sk)?, note.commitment);
        } else if let Some(sk) = self.one_time.secret_for(note, hasher)? {
            // Story 22.12: a coinbase or a Foundation note is spent under its own one-time key.
            self.by_nullifier.insert(note.nullifier(hasher, &sk)?, note.commitment);
            self.keys.push((note.pk, sk));
        }
        Ok(())
    }

    /// The held notes a block listing `nullifiers` shows spent. Each is watched no longer: a note is spent once.
    fn spends(&mut self, nullifiers: &[Field]) -> Vec<Spend> {
        nullifiers.iter().filter_map(|nf| self.by_nullifier.remove(nf).map(|commitment| Spend { commitment, nullifier: *nf })).collect()
    }
}

/// ⭐ **Story 24.7b: the pair state a scan carries**, loaded from the wallet file at its start and staged back into it with every block that changes it
/// ([`Store::stage_pair_state`]), so a file never holds a block without the pairs found in it.
struct PairScan {
    payee: Payee,
    payer: Payer,
    /// The blocks this scan read, for the payee's look-back (the look-back itself reads only these; a note it finds in one of them makes the scan go back and read from that
    /// height again, which does ask the node for those blocks once more, and costs one of `MAX_RESTARTS`).
    history: History,
    /// The commitments of the payments this wallet file recorded building (the recipient's output and the change of each).
    recorded: HashSet<Field>,
    /// A block showed a note found under this wallet's change tag whose payment `recorded` does not hold: a payment of this wallet's own that this file did not build.
    unrecorded_own: bool,
    /// The lowest block a look-back found a note in, below the block that made its pair: the store goes back to just below it and reads the blocks again.
    floor: Option<u64>,
    /// The height the store was taken back to for a look-back's re-read. The next pass keeps every pair when its rewind lands there or above (that is the re-read,
    /// not a reorganisation); a reconcile that took the store LOWER found a real reorganisation in between, and rewinds the pairs too.
    keep_pairs: Option<u64>,
}

impl PairScan {
    fn load(store: &Store, key: &ScanKey) -> Result<PairScan, ScanError> {
        let payee = payee_of(store, key)?;
        let payer = store.payer()?;
        // A file whose records cannot be read is an error: counting none as recorded would make every note of this wallet's own look foreign and discard the pairs.
        let recorded = store.sent_records()?.iter().flat_map(|r| [r.commitment, r.change_commitment]).collect();
        Ok(PairScan { payee, payer, history: History::new(), recorded, unrecorded_own: false, floor: None, keep_pairs: None })
    }

    /// The scan goes back to `height` (a reorganisation, or the start of a pass): the payee, the payer and the blocks kept all go back with it.
    fn rewind(&mut self, height: u64) {
        if self.keep_pairs.take().is_some_and(|kept| height >= kept) {
            self.payee.rewind_notes(height);
        } else {
            self.payee.rewind(height);
        }
        self.payer.rewind(height);
        self.history.truncate_above(height);
    }

    /// Puts what changed into the store's state, in memory: it is saved with the block applied next.
    fn stage(&mut self, store: &mut Store) {
        let payer = self.payer.is_dirty().then(|| self.payer.snapshot());
        let payee = self.payee.is_dirty().then(|| self.payee.snapshot());
        self.payer.clear_dirty();
        self.payee.clear_dirty();
        store.stage_pair_state(payer, payee);
    }
}

/// The payee a scan of this wallet file starts with. `check-blocks` (`blocks.rs`) tries payments with the same one.
pub(crate) fn payee_of(store: &Store, key: &ScanKey) -> Result<Payee, StoreError> {
    Ok(store.payee(key.pair_keys().clone())?.with_extra_pks(key.award_pks.iter().copied()))
}

fn scan_block<S: ChainSource>(
    source: &mut S,
    meta: &BlockMeta,
    key: &ScanKey,
    pairs: &mut PairScan,
    hasher: &mut Hasher,
    stats: &mut ScanStats,
) -> Result<BlockResult, ScanError> {
    let mut res = BlockResult { found: Vec::new(), public: Vec::new(), nullifiers: Vec::new() };
    if source.serves_encrypted_outputs() {
        scan_encrypted(source, meta, pairs, hasher, stats, &mut res)?;
        res.nullifiers = source.block_nullifiers(meta.height)?;
    }
    // Story 9.2: the by-`pk` pass over public notes, after the encrypted one, so a block's notes are stored in leaf order within each kind.
    scan_public(source, meta, key, hasher, stats, &mut res)?;
    Ok(res)
}

/// Story 9.2: the by-`pk` pass. The source's served notes must lie inside the block's leaf span, strictly increasing (leaf order), and (Story 21.1)
/// EVERY note's opening, whoever its `pk` names, must hash to its served commitment. Anything else is `BadSource`: nothing is stored from a block whose public
/// notes do not make sense.
fn scan_public<S: ChainSource>(
    source: &mut S,
    meta: &BlockMeta,
    key: &ScanKey,
    hasher: &mut Hasher,
    stats: &mut ScanStats,
    res: &mut BlockResult,
) -> Result<(), ScanError> {
    let served = source.public_notes(meta.height)?;
    // Story 22.12: the Foundation payee window is as wide as the counter says before a note of this block is looked at.
    key.prepare(hasher)?;
    let end = meta
        .first_index
        .checked_add(u64::from(meta.output_count))
        .ok_or_else(|| ScanError::BadSource(format!("block {} runs past the last leaf index", meta.height)))?;
    // A leaf is ONE output. If the encrypted pass already took a leaf of this block as a payment to this wallet, a
    // public note served at the same leaf is a source contradicting itself: refused, not counted twice.
    let claimed: std::collections::BTreeSet<u64> = res.found.iter().filter_map(|n| n.leaf_index).collect();
    let mut last: Option<u64> = None;
    for n in served {
        if n.leaf_index < meta.first_index || n.leaf_index >= end {
            return Err(ScanError::BadSource(format!(
                "block {} serves a public note at leaf {}, outside its leaves {}..{end}",
                meta.height, n.leaf_index, meta.first_index
            )));
        }
        if last.is_some_and(|l| n.leaf_index <= l) {
            return Err(ScanError::BadSource(format!(
                "block {} serves its public notes out of leaf order (leaf {} after leaf {})",
                meta.height,
                n.leaf_index,
                last.unwrap_or_default()
            )));
        }
        last = Some(n.leaf_index);
        if claimed.contains(&n.leaf_index) {
            return Err(ScanError::BadSource(format!(
                "block {} serves a public note at leaf {}, which is also an encrypted output",
                meta.height, n.leaf_index
            )));
        }
        stats.public_notes += 1;
        // Story 21.1 (T1): hashed BEFORE `pk` is looked at. A node that puts another key on this wallet's note, under the leaf the chain holds, is caught here;
        // skipping on `pk` first made that note disappear in silence. One hash per public note.
        let note = Note::new(hasher, n.pk, n.amount, n.r, n.stamp).map_err(|e| {
            ScanError::BadSource(format!("block {}: the public note at leaf {} has an opening that cannot be hashed: {e}", meta.height, n.leaf_index))
        })?;
        if note.commitment != n.commitment {
            return Err(ScanError::BadSource(format!(
                "block {}: the public note at leaf {} has an opening that does not hash to the commitment served",
                meta.height, n.leaf_index
            )));
        }
        res.public.push((n.leaf_index, note.commitment));
        // Story 9.13 (D-141 2.3): a SET of keys. The note keeps its `pk`, which is how the store knows which key opens it.
        // ⭐ Story 22.12 (T2/T3): a coinbase note is found by its own `r` (the height it was mined at: one HMAC and one hash, no list, no gap limit); a Foundation payee's by the
        // window (a set lookup), which a find moves. Both are stored like any public note, with their `pk`.
        let one_time = if key.owns_pk(&n.pk) {
            let moved = key.foundation_found(&n.pk);
            if moved {
                key.prepare(hasher)?;
            }
            moved
        } else if key.owns_coinbase(&n.pk, &n.r, meta.height, hasher)? {
            true
        } else {
            continue;
        };
        if one_time {
            stats.one_time_found += 1;
        }
        res.found.push(Note { leaf_index: Some(n.leaf_index), ..note });
    }
    Ok(())
}

fn scan_encrypted<S: ChainSource>(
    source: &mut S,
    meta: &BlockMeta,
    pairs: &mut PairScan,
    hasher: &mut Hasher,
    stats: &mut ScanStats,
    res: &mut BlockResult,
) -> Result<(), ScanError> {
    let compact = source.compact_outputs(meta.height)?;
    if compact.len() != meta.output_count as usize {
        return Err(ScanError::BadSource(format!(
            "block {} says {} outputs but {} were served",
            meta.height,
            meta.output_count,
            compact.len()
        )));
    }
    stats.outputs += compact.len();
    let positions: Vec<u32> = compact.iter().enumerate().filter(|(_, c)| c.encrypted).map(|(i, _)| i as u32).collect();
    if positions.is_empty() {
        // Nothing of this wallet's can be in a block with no encrypted output, but the block is read: the payer counts confirmations to it.
        pairs.payer.process_block(meta.height, &[]);
        return Ok(());
    }
    // ⭐ Story 24.7a: a payment's two outputs are adjacent among the block's encrypted ones, slot 0 then slot 1, and a handshake trailer rides on slot 0 only. A source
    // that breaks that is refused, as is an odd count.
    if positions.len() % 2 != 0 {
        return Err(ScanError::BadSource(format!("block {} has {} encrypted outputs, which is not a whole number of payments", meta.height, positions.len())));
    }
    for (k, &pos) in positions.iter().enumerate() {
        let c = &compact[pos as usize];
        if usize::from(c.slot) != k % 2 || (c.slot == 1 && c.trailer.is_some()) {
            return Err(ScanError::BadSource(format!("block {}: the output at position {pos} is out of place in its payment", meta.height)));
        }
    }
    // The ciphertexts of every encrypted output, as the source fetched them (the gRPC source fetches the whole block: Story 16.9).
    let full = source.full_outputs(meta.height, &positions)?;
    if full.len() != positions.len() {
        return Err(ScanError::BadSource(format!("asked for {} outputs, got {}", positions.len(), full.len())));
    }
    let mut txs = Vec::with_capacity(positions.len() / 2);
    let mut leaf_of: HashMap<Field, u64> = HashMap::new();
    for (pair, fulls) in positions.chunks(2).zip(full.chunks(2)) {
        let mut outputs = Vec::with_capacity(2);
        for (&pos, f) in pair.iter().zip(fulls) {
            let leaf = meta
                .first_index
                .checked_add(u64::from(pos))
                .ok_or_else(|| ScanError::BadSource(format!("block {} runs past the last leaf index", meta.height)))?;
            leaf_of.entry(f.commitment).or_insert(leaf);
            outputs.push(PairOutput { commitment: f.commitment, ciphertext: f.ciphertext, tag: compact[pos as usize].tag });
        }
        txs.push(PairTx { epoch: meta.epoch, trailer: compact[pair[0] as usize].trailer.as_ref().map(|t| t.to_vec()), outputs });
    }
    let before = pairs.payee.work();
    let bad_before = pairs.payee.bad_trailers();
    // ⭐ Story 24.7b: the look-back runs here, over the blocks this scan already read (DW-1854: before the idle bound; DW-1872: reading nothing twice).
    let found = pairs
        .payee
        .process_block_looking_back(hasher, &txs, meta.height, &pairs.history)
        .map_err(|e| ScanError::BadSource(format!("block {}: {e}", meta.height)))?;
    let after = pairs.payee.work();
    stats.ecdh += after.trailers_tried - before.trailers_tried;
    stats.malformed += (pairs.payee.bad_trailers() - bad_before) as usize;
    stats.tag_matches += after.tag_matches - before.tag_matches;
    stats.decrypt_attempts += after.tag_matches - before.tag_matches;
    stats.dropped += after.dropped - before.dropped;
    // The payer sees its own payments (and the trailers they carried) in the block, which is then kept for the look-backs to come.
    pairs.payer.process_block(meta.height, &txs);
    pairs.history.push(meta.height, txs);
    for f in found {
        if f.height < meta.height {
            // A repeat the look-back found in a block already stored: this block cannot take it. The scan goes back to it and reads on, and the pair finds it in order.
            pairs.floor = Some(pairs.floor.map_or(f.height, |lowest| lowest.min(f.height)));
            continue;
        }
        // A note under this wallet's own change tag whose payment this file did not record: another copy of this wallet paid (or this file is older than a payment).
        if f.by == FoundBy::Change && !pairs.recorded.contains(&f.note.commitment) {
            pairs.unrecorded_own = true;
        }
        let leaf_index = leaf_of.get(&f.note.commitment).copied();
        res.found.push(Note { leaf_index, ..f.note });
    }
    Ok(())
}

/// If the chain no longer has the blocks this store recorded, roll back to the highest height where they agree
/// (genesis if none within the reorg window does), within the cap of Story 21.2: further than that is [`ScanError::Stranded`] and nothing is changed.
/// A store with no recorded hashes cannot be checked and is trusted.
fn reconcile<S: ChainSource>(
    store: &mut Store,
    source: &mut S,
    tip: &Tip,
    report: &mut ScanReport,
    dups: &mut Vec<(u64, Field)>,
    pin: Option<FounderPin>,
) -> Result<(), ScanError> {
    let last = store.last_scanned_height();
    let heights = store.scanned_heights_desc();
    if last == 0 || heights.is_empty() {
        return Ok(());
    }
    // Only heights the node has can be compared. A node whose tip is below every stored height is lagging, not
    // a proof that history changed: rolling back to genesis on its word would wipe every note.
    let comparable: Vec<u64> = heights.into_iter().filter(|h| *h <= tip.height).collect();
    if comparable.is_empty() {
        // Story 28.9: a chain that was started again is short. Say that it is another genesis, not that the node is behind (`rescan` would not help).
        if let Some(genesis) = source.genesis_id() {
            let starts_from = if tip.height == 0 { tip.hash } else { source.block_meta(1)?.prev_hash };
            if starts_from != genesis {
                return Err(ScanError::WrongGenesis { network: source.network() });
            }
        }
        return Err(ScanError::Stranded { tip: tip.height, last });
    }
    let highest = comparable[0];
    let mut fork = 0;
    for h in comparable {
        let meta = source.block_meta(h)?;
        if meta.height != h {
            return Err(ScanError::BadSource(format!("asked for block {h}, got block {}", meta.height)));
        }
        if Some(meta.hash) == store.block_hash(h) {
            fork = h;
            break;
        }
    }
    // The node agrees with the highest stored block it has, but has nothing above it: it is behind, not on another
    // branch. A shorter chain that wins fork choice cannot contain our block at that height, so this is never a reorg.
    if fork == highest && fork < last {
        return Err(ScanError::BadSource(format!(
            "the node's tip (block {}) is behind the height this wallet has scanned (block {last}) and agrees with it; nothing was changed",
            tip.height
        )));
    }
    // Story 21.18: nothing agrees, so before anything is forgotten the node's chain must be one from this network's genesis.
    if fork == 0 {
        if let Some(genesis) = source.genesis_id() {
            if source.block_meta(1)?.prev_hash != genesis {
                return Err(ScanError::WrongGenesis { network: source.network() });
            }
        }
    }
    if fork < last {
        // Story 21.31: never below a binding founder checkpoint the wallet has scanned past, on a node's word.
        founder_refuses_fork(source, tip, pin, fork, last)?;
        // Story 21.2 (D-835): this fork is one node's word. The same stop as a tip below every recorded block, so a node one block longer is no different.
        let Some(removed) = store.rollback_within_cap(fork)? else {
            return Err(ScanError::Stranded { tip: tip.height, last });
        };
        // A rollback the note tree's journal could not undo went all the way to genesis (Story 3.7): read where it really ended.
        let fork = fork.min(store.last_scanned_height());
        // What this same sync reported above the fork is gone from the chain and is not news; what is at or below it
        // still stands and must still be reported.
        report.found.retain(|n| n.height <= fork);
        dups.retain(|(h, _)| *h <= fork);
        report.notes_removed += removed;
        report.rolled_back_to = Some(report.rolled_back_to.map_or(fork, |p| p.min(fork)));
    }
    Ok(())
}

/// ⭐ **Story 21.31 (Boundaries (b)): a fork below a BINDING founder checkpoint's height, once this wallet has scanned past that height, is refused**, as the node's own
/// rule refuses to reorganise away from a checkpointed block it follows: the wallet does not roll back below it on a node's word. A fork above it is followed as before.
fn founder_refuses_fork<S: ChainSource>(source: &mut S, tip: &Tip, pin: Option<FounderPin>, fork: u64, last: u64) -> Result<(), ScanError> {
    let Some(p) = pin.filter(|p| p.binding && fork < p.height && last >= p.height) else { return Ok(()) };
    let served = if p.height <= tip.height { Some(source.block_meta(p.height)?.hash) } else { None };
    // The node's chain holds the very block the checkpoint names: following it is not leaving the checkpoint (review, 2026-12-11). The block at that height is
    // held to the checkpoint again when the scan reaches it.
    if served == Some(p.block_hash) {
        return Ok(());
    }
    Err(ScanError::CheckpointContradicted { height: p.height, vouched: p.block_hash, served, published: p.published, at: crate::founder::Contradiction::Fork })
}

/// ⭐ **Story 21.31 (Boundaries (a)): the block a binding founder checkpoint names.** Read where the scan applies the block at its height, beside the parent check: a
/// different hash stops the scan before anything of the block is stored. Every block read at that height is recorded, binding or not, for the words.
fn founder_check_block(pin: Option<FounderPin>, meta: &BlockMeta, report: &mut ScanReport) -> Result<(), ScanError> {
    let Some(p) = pin.filter(|p| p.height == meta.height) else { return Ok(()) };
    report.checkpoint_served = Some((meta.height, meta.hash));
    if p.binding && meta.hash != p.block_hash {
        return Err(ScanError::CheckpointContradicted {
            height: p.height,
            vouched: p.block_hash,
            served: Some(meta.hash),
            published: p.published,
            at: crate::founder::Contradiction::Scanning,
        });
    }
    Ok(())
}

/// ⭐ **Story 21.31: before a scan runs.** A recorded conflict stops it; a binding checkpoint whose block this wallet already stores under another hash (a block
/// scanned before the checkpoint was held, Boundaries (d)) stops it too, before the node is asked anything.
fn founder_before_scan(store: &Store, pin: Option<FounderPin>) -> Result<(), ScanError> {
    let Some(p) = pin else { return Ok(()) };
    if let Some(offered) = p.conflict {
        return Err(ScanError::CheckpointConflict { height: p.height, held: p.block_hash, offered, published: p.published });
    }
    match store.block_hash(p.height) {
        Some(stored) if p.binding && stored != p.block_hash => {
            Err(ScanError::CheckpointContradicted {
                height: p.height,
                vouched: p.block_hash,
                served: Some(stored),
                published: p.published,
                at: crate::founder::Contradiction::StoredBefore,
            })
        },
        _ => Ok(()),
    }
}

/// Story 21.18: the newest block's header, read first: it must hash to the tip served, and its timestamp be no further ahead of this device's clock than the
/// chain's future time limit. A source that cannot give it is recorded and the scan goes on as before.
fn check_tip_header<S: ChainSource>(source: &mut S, tip: &Tip, report: &mut ScanReport) -> Result<(), ScanError> {
    if tip.height == 0 {
        return Ok(());
    }
    match source.block_header(tip.height)? {
        HeaderAnswer::NotOffered => {},
        HeaderAnswer::Unavailable(why) => {
            report.chain_unchecked.get_or_insert(why);
        },
        HeaderAnswer::Header(bytes) => {
            let network = source.network();
            let header = crate::chain::read_header(network, tip.height, &tip.hash, &bytes)?;
            report.tip_age = Some((tip.height, crate::chain::check_tip(network, &header, crate::chain::clock())?));
        },
    }
    Ok(())
}

/// Story 21.18: block `meta.height`'s header, held to the hash and the parent served with the block (`None`: the source could not give it).
fn checked_header<S: ChainSource>(
    source: &mut S,
    network: Network,
    meta: &BlockMeta,
    report: &mut ScanReport,
) -> Result<Option<crate::evidence::ChainHeader>, ScanError> {
    let h = meta.height;
    match source.block_header(h)? {
        HeaderAnswer::NotOffered => Ok(None),
        HeaderAnswer::Unavailable(why) => {
            report.chain_unchecked.get_or_insert(why);
            Ok(None)
        },
        HeaderAnswer::Header(bytes) => {
            let header = crate::chain::read_header(network, h, &meta.hash, &bytes)?;
            if header.prev_hash != meta.prev_hash {
                return Err(ScanError::BadSource(format!("block {h}: its header names a different parent from the one served; nothing from this block was stored")));
            }
            Ok(Some(header))
        },
    }
}

enum TipCheck {
    Agreed,
    /// The block the store holds at the tip's height is not the tip the source read: the chain moved, so run the whole pass again.
    ChainMoved,
}

/// Story 3.7: the scan has reached `tip`. Compare the wallet's own tree root with the node's. Equal: the tree is recorded as checked at this block. Different:
/// every block since the last agreement leaves the store (notes and tree, one atomic save) and the scan fails, naming the tip block.
fn check_tip_root<S: ChainSource>(
    store: &mut Store,
    source: &mut S,
    tip: &Tip,
    hasher: &mut Hasher,
    report: &mut ScanReport,
    dups: &mut Vec<(u64, Field)>,
) -> Result<TipCheck, ScanError> {
    if store.last_scanned_height() != tip.height || (tip.height > 0 && store.block_hash(tip.height) != Some(tip.hash)) {
        return Ok(TipCheck::ChainMoved);
    }
    if tip.height > 0 && store.tree_verified_height() == Some(tip.height) {
        // Already compared at this very block (a scan that found nothing new).
        return Ok(TipCheck::Agreed);
    }
    let node_root = source.tip_note_root()?;
    // Before the first block the store keeps no tree, but the chain's own already holds the network's first leaf (the wallet's compiled-in one, never the node's).
    let own_root = match source.genesis_leaf() {
        Some(leaf) if tip.height == 0 && !store.has_tree() => {
            Some(crate::tree::NoteTree::seeded(hasher, &leaf).and_then(|t| Ok(t.root(hasher)?)).map_err(|e| StoreError::Tree { height: 0, why: e.to_string() })?)
        },
        _ => store.tree_root(hasher)?,
    };
    if node_root.is_some() && own_root == node_root {
        if store.mark_tree_verified()? > 0 {
            report.held_without_path = store.without_path_count();
        }
        return Ok(TipCheck::Agreed);
    }
    // Either the roots differ, or the node serves no root to compare with (a source that said it serves a tree and does not): this scan's blocks are not
    // trusted. Everything since the last agreement leaves the store.
    let agreed = store.tree_verified_height().unwrap_or(0);
    // Story 21.2: this root is one node's word too, so the same cap. A tree this build checked keeps a checked copy and goes back to `agreed`; an older file
    // that has none, past its journal, could only go to the genesis: it stops instead.
    let Some(removed) = store.rollback_within_cap(agreed)? else {
        return Err(ScanError::Stranded { tip: tip.height, last: store.last_scanned_height() });
    };
    report.notes_removed += removed;
    let now = store.last_scanned_height();
    report.found.retain(|n| n.height <= now);
    dups.retain(|(h, _)| *h <= now);
    match node_root {
        Some(_) => Err(ScanError::TreeMismatch { height: tip.height, rolled_back_to: now }),
        None => Err(ScanError::BadSource(
            "this node is too old to spend against: it serves no note root, so this wallet cannot check the tree it would prove membership in. Nothing from this scan was kept.".into(),
        )),
    }
}

/// Scans from the block after `last_scanned_height` to the tip, committing one block at a time. On failure the
/// report of the blocks already committed comes back in [`ScanFailed::partial`]; it is never dropped.
pub fn sync<S: ChainSource>(
    store: &mut Store,
    key: &ScanKey,
    source: &mut S,
    hasher: &mut Hasher,
) -> Result<ScanReport, ScanFailed> {
    sync_watching(store, key, source, hasher, &[])
}

/// [`sync`] with payment files kept outside the wallet's own directories (`extra`), matched like the ones in them (Story 21.9). `agc-wallet` has none: this
/// is for a test tool that keeps its payments elsewhere.
pub fn sync_watching<S: ChainSource>(
    store: &mut Store,
    key: &ScanKey,
    source: &mut S,
    hasher: &mut Hasher,
    extra: &[PathBuf],
) -> Result<ScanReport, ScanFailed> {
    sync_pinned_watching(store, key, source, hasher, extra, None)
}

/// ⭐ **Story 21.31: [`sync`] holding the chain to a founder checkpoint** (`pin`: `founder::Held::pin`, `None` scans exactly as [`sync`]). The checkpoint's checks are
/// three: before anything (a recorded conflict, a stored block that contradicts it), at the block of its height, and at a reorganisation below it.
pub fn sync_pinned<S: ChainSource>(
    store: &mut Store,
    key: &ScanKey,
    source: &mut S,
    hasher: &mut Hasher,
    pin: Option<FounderPin>,
) -> Result<ScanReport, ScanFailed> {
    sync_pinned_watching(store, key, source, hasher, &[], pin)
}

fn sync_pinned_watching<S: ChainSource>(
    store: &mut Store,
    key: &ScanKey,
    source: &mut S,
    hasher: &mut Hasher,
    extra: &[PathBuf],
    pin: Option<FounderPin>,
) -> Result<ScanReport, ScanFailed> {
    let mut report = ScanReport { encrypted_outputs_skipped: !source.serves_encrypted_outputs(), ..ScanReport::default() };
    let mut dups: Vec<(u64, Field)> = Vec::new();
    // Story 18.4 (DR-20): a note is announced only once the tree it sits in has been checked against the node. What a scan that stopped found above the last
    // checked block stays in the store, not counted (`Store::notes`), and is announced by the scan that reaches the tip and checks it.
    let checked_before = if source.serves_tree() { store.tree_verified_height() } else { None };
    // Story 21.9: the wallet's own payments, read once. Only a scan that keeps a tree has leaves to match them against.
    // ⭐ Story 22.14: the payment files are sealed under the wallet's key; the scan reads them through it.
    let payments = match source.serves_tree().then(|| store.local_key().map_err(|e| e.to_string()).and_then(|k| PaymentWatch::load(store.path(), extra, Some(&k)))).transpose() {
        Ok(p) => p.unwrap_or_default(),
        Err(why) => return Err(ScanFailed { error: ScanError::PaymentFiles(why), partial: report }),
    };
    let counted_before = inclusion::counted(store, &payments);
    // Story 18.6: the store is saved every K blocks inside a scan, and once more when the scan ends, however it ends.
    store.set_save_every(crate::store::SAVE_EVERY_BLOCKS);
    let result = founder_before_scan(store, pin).and_then(|()| sync_into(store, key, source, hasher, &payments, &mut report, &mut dups, pin));
    store.set_save_every(1);
    let flushed = store.flush().map_err(ScanError::from);
    let result = result.and(flushed);
    let result = result.and_then(|()| announce_checked(store, checked_before, &mut report).map_err(ScanError::from));
    if result.is_err() && source.serves_tree() {
        if let Some(v) = store.tree_verified_height() {
            report.found.retain(|n| n.height <= v);
            dups.retain(|(h, _)| *h <= v);
        }
    }
    report.duplicates = dups.into_iter().map(|(_, c)| c).collect();
    // Story 21.20 (D-835, T15): what the node said of its own sync state in the last answer this scan read, so the report can say it is not the chain.
    report.node_sync = source.node_sync();
    report.node_name = source.node_name();
    // Story 21.19: as the store stands now (a rescan, or a rollback inside this scan, lowers it).
    report.spends_unread_through = store.spends_unread_through();
    // Story 21.9: whatever undid it (a reorganisation, a refused root, a rebuild), a record the user could have been told of is said to be gone.
    report.undone = inclusion::undone(&counted_before, store, &payments);
    // Story 21.10: the watch runs for a refused or let-go payment for ever, so one a later block (or a reorganisation) brings in is said.
    report.mined_set_aside = inclusion::set_aside_mined(&counted_before, store, &payments);
    if report.held_without_path > 0 {
        // As the store stands now: a rollback inside this scan may have removed some. Only CHECKED notes are counted, the ones `list` shows (Story 18.4,
        // DR-20): a scan that stopped says nothing about a note above the last checked block, not that it is the user's and held without a path.
        report.held_without_path = store.notes_without_path().map_or(0, |v| v.len());
    }
    match result {
        Ok(()) => Ok(report),
        Err(error) => Err(ScanFailed { error, partial: report }),
    }
}

/// Story 18.4 (DR-20): a scan that reached the tip and found the tree's root equal to the node's has checked every block it stored. The notes an EARLIER scan
/// stored above the last checked block (it was cut short) were not announced then; they are announced now, once, with this scan's own.
fn announce_checked(store: &Store, checked_before: Option<u64>, report: &mut ScanReport) -> Result<(), StoreError> {
    let (Some(before), Some(after)) = (checked_before, store.tree_verified_height()) else { return Ok(()) };
    if after <= before {
        return Ok(());
    }
    // Every checked note stored above what had been checked before this scan, and not already reported by it. One held without a path (Story 21.22)
    // is a payment received like any other.
    for (height, n) in store.checked_notes_above(before)? {
        if !report.found.iter().any(|f| f.commitment == n.commitment) {
            report.found.push(FoundNote { height, leaf_index: n.leaf_index.unwrap_or(0), amount: n.amount, commitment: n.commitment });
        }
    }
    report.found.sort_by_key(|f| f.height);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn sync_into<S: ChainSource>(
    store: &mut Store,
    key: &ScanKey,
    source: &mut S,
    hasher: &mut Hasher,
    payments: &PaymentWatch,
    report: &mut ScanReport,
    dups: &mut Vec<(u64, Field)>,
    pin: Option<FounderPin>,
) -> Result<(), ScanError> {
    // Story 3.7: a store that kept no tree is scanned again from genesis by a source that serves one: never refused.
    let tree_mode = source.serves_tree();
    // Story 16.38: read once, from the source's own compiled-in constant. It fixes the leaf NUMBERING (block 1 starts at leaf 1) whether or not a tree is kept;
    // only a scan that keeps a tree seeds it.
    let genesis_leaf = source.genesis_leaf();
    // Story 21.1: which epoch length the served epochs are held to.
    let network = source.network();
    // Story 21.9: whose chain this scan reads, kept with a payment's record.
    let served_by = source.served_by();
    // Story 21.2 (DW-1059, DW-1213): a tree of another launch is refused FIRST, before any rollback below and before the node is asked anything: its recorded
    // hashes would otherwise read as a reorganisation to the genesis.
    if tree_mode && genesis_leaf.is_some_and(|leaf| store.tree_is_of_another_launch(&leaf)) {
        return Err(ScanError::OtherLaunch { network });
    }
    // Story 9.2: blocks an earlier scan read for public notes only are scanned again, whole, by the first source that serves encrypted
    // outputs; otherwise the scan height would carry the wallet past a payment in them for ever.
    if source.serves_encrypted_outputs() {
        if let Some(from) = store.public_only_from() {
            report.notes_removed += store.rollback_to(from.saturating_sub(1))?;
            report.rescanned_from = Some(from);
        }
    }
    if tree_mode && store.last_scanned_height() > 0 && !store.has_tree() {
        report.notes_removed += store.rollback_to(0)?;
        report.tree_rebuilt = true;
    }
    // ⭐ Story 24.7b (D-848): the pair state is the wallet file's. It is loaded here, moves with every block that changes it (saved with that block), and a
    // payment of this wallet's own that the file did not build discards the payer's pairs (D-901 items 3 and 4).
    let mut pairs = PairScan::load(store, key)?;
    // The file keeps a running total; the report says what THIS scan forgot.
    let forgotten_before = pairs.payee.forgotten_pairs();
    report.max_payers = store.max_payers();
    for _ in 0..MAX_RESTARTS {
        let tip = source.tip()?;
        // Story 21.18: before anything is rolled back or read on this tip's word.
        match check_tip_header(source, &tip, report) {
            Ok(()) => {},
            // The tip and its header are two reads: a chain that moved between them is read again, not reported.
            Err(ScanError::BadSource(_) | ScanError::Source(_)) if source.tip().is_ok_and(|now| now != tip) => continue,
            Err(e) => return Err(e),
        }
        reconcile(store, source, &tip, report, dups, pin)?;
        // A reorganisation, or a restart, takes the payee, the payer and the blocks kept back to where the store now stands (a note found above it on an abandoned
        // branch is forgotten, so a block that brings it in again is read afresh; a handshake above it is no longer a pair, DW-1866; what the payer saw above it is no
        // longer confirmed). Where the restart is a look-back's own re-read, every pair is kept.
        pairs.rewind(store.last_scanned_height());
        // DW-2262: a pair pushed out over the bound does not come back with the blocks that pushed it out undone, so a scan that undid any says what does bring it back.
        if report.rolled_back_to.is_some() {
            report.forgotten_before_undone_blocks = pairs.payee.forgotten_pairs();
        }
        let mut restart = false;
        let mut h = store.last_scanned_height() + 1;
        // Story 21.18: the last block this pass held to its header's note root.
        let mut root_checked: Option<u64> = None;
        // Story 21.19: after the rollback above, which un-spends what it undid. Only where there is a block to read that can list a spend.
        let mut watch = (source.serves_encrypted_outputs() && h <= tip.height).then(|| SpendWatch::of(store, hasher)).transpose()?;
        if !source.serves_encrypted_outputs() && h <= tip.height {
            store.mark_public_only_from(h)?;
        }
        // The previous block's (first_index, output_count), to check the leaf numbering is contiguous.
        let mut prev_span: Option<(u64, u64)> = if h > 1 && h <= tip.height {
            let m = source.block_meta(h - 1)?;
            if m.height != h - 1 {
                return Err(ScanError::BadSource(format!("asked for block {}, got block {}", h - 1, m.height)));
            }
            Some((m.first_index, u64::from(m.output_count)))
        } else {
            None
        };
        // ⭐ Story 22.9 (L12): the COVER READ. The resume height is a function of this wallet, and the first block a scan asks for would name it. So a scan that
        // resumes inside a bucket first reads the blocks of that bucket below `h` again, in the order and by the requests a scan of them would make, and discards
        // them: nothing of a cover block is stored, counted, found or reported twice. After it every request is a function of the chain and of the tip, the same
        // for every wallet of the bucket. Only what is held to a stored hash is compared (a block past the reorg window has none).
        if h <= tip.height && source.serves_encrypted_outputs() {
            for b in source.cover_from(h).max(1)..h {
                let meta = source.block_meta(b)?;
                if meta.height != b {
                    return Err(ScanError::BadSource(format!("asked for block {b}, got block {}", meta.height)));
                }
                if store.block_hash(b).is_some_and(|stored| stored != meta.hash) {
                    // The chain moved between our calls (or the node serves another chain than the one stored): find the fork again.
                    restart = true;
                    break;
                }
                // The header window is read where a scan of this block would read it, so the request falls in the same place of the log whatever the resume height;
                // what it answers is not used (the block is not stored), and a failure of it is not this block's.
                let _ = source.block_header(b);
                source.compact_outputs(b)?;
                report.cover_blocks += 1;
            }
        }
        while !restart && h <= tip.height {
            let meta = source.block_meta(h)?;
            if meta.height != h {
                return Err(ScanError::BadSource(format!("asked for block {h}, got block {}", meta.height)));
            }
            // Story 21.18: block 1 names this network's genesis, or the chain served is not this network's. Nothing of it is stored.
            if h == 1 && source.genesis_id().is_some_and(|genesis| meta.prev_hash != genesis) {
                return Err(ScanError::WrongGenesis { network });
            }
            // Story 21.1: the epoch is a function of the height, so the wallet computes it and refuses any other. Before the block is read: pass 2 opens an
            // encrypted note only under its own epoch, and a wrong one would drop the note in silence under a true note root.
            let epoch = epoch_of_height(network, h);
            if meta.epoch != epoch {
                // A wallet told the wrong network first fails HERE, at the first height where the two epoch lengths part, with blocks already stored in a tree
                // that started from the wrong network's leaf. A tree no node's root ever agreed with holds nothing the wallet counts: it is dropped, or the next
                // scan, on the right network, would keep it and blame an honest node for the root.
                let mut forgot = "";
                if tree_mode && store.tree_verified_height() == Some(0) {
                    report.notes_removed += store.rollback_to(0)?;
                    report.found.clear();
                    dups.clear();
                    forgot = " Every block stored before it was forgotten too, since no node's note root had ever checked them; the next scan starts again from block 1.";
                }
                return Err(ScanError::BadSource(format!(
                    "block {h} was served with epoch {}, but on {network:?} a block at height {h} is in epoch {epoch}; nothing from this block was stored.{forgot} If the node is on another network, pass the matching --network (main, test or local; a wallet acts on MainNet when none is given).",
                    meta.epoch
                )));
            }
            if h > 1 {
                if let Some(prev) = store.block_hash(h - 1) {
                    if prev != meta.prev_hash {
                        // The chain moved between our calls: re-find the fork.
                        restart = true;
                        break;
                    }
                }
            }
            // Story 21.31: beside the parent check, before anything of the block is read or stored.
            founder_check_block(pin, &meta, report)?;
            // Story 21.18: the block's header, held to the hash and the parent the scan follows (the parent just compared with the stored block above).
            let header = match checked_header(source, network, &meta, report) {
                Ok(header) => header,
                // As at the tip: the block and its header are two reads.
                Err(ScanError::BadSource(_) | ScanError::Source(_)) if source.tip().is_ok_and(|now| now != tip) => {
                    restart = true;
                    break;
                },
                Err(e) => return Err(e),
            };
            // Story 21.31 (review): the founder checkpoint's block with no header read is a hash on the node's word alone; the words say so.
            if pin.is_some_and(|p| p.height == h) {
                report.checkpoint_header_unchecked = header.is_none();
            }
            // Story 16.38: with a first leaf, block 1 starts at leaf 1 (the leaf at index 0 is the network's, not any block's).
            let expected_first = match prev_span {
                Some((first, count)) => first
                    .checked_add(count)
                    .ok_or_else(|| ScanError::BadSource(format!("block {} ends past the last leaf index", h - 1)))?,
                None => u64::from(genesis_leaf.is_some()),
            };
            if (h == 1 || prev_span.is_some()) && meta.first_index != expected_first {
                return Err(ScanError::BadSource(format!(
                    "block {h} starts at leaf {} but the block before it ends at {expected_first}",
                    meta.first_index
                )));
            }
            prev_span = Some((meta.first_index, u64::from(meta.output_count)));
            // ⭐ Story 22.10 (L15): everything the node is asked for this block (and, for the gRPC source, the rest of its burst) is asked BEFORE any work on it, so no
            // request waits on what this wallet finds. Then the leaves, held to the header's note root before ANY output is tried (a node cannot flood a candidate
            // address with sealed outputs and time the answer, for a header the wallet would accept: the root check is no defence against a node that invents its
            // header too, since this wallet checks no work, D-803).
            source.read_block(h)?;
            let leaves = if tree_mode {
                let leaves = source
                    .block_leaves(h)?
                    .ok_or_else(|| ScanError::BadSource(format!("block {h}: the source says it serves a note tree and served no leaves")))?;
                if leaves.len() != meta.output_count as usize {
                    return Err(ScanError::BadSource(format!("block {h} says {} leaves but {} commitments were served", meta.output_count, leaves.len())));
                }
                // Story 21.18: the header commits to the tree after this block's leaves. Computed on a copy, before anything of the block is stored.
                if let Some(header) = &header {
                    if store.tree_root_with(hasher, h, meta.first_index, &leaves, genesis_leaf.as_ref())? != header.note_root {
                        // The wrong leaves may be those of a block stored before this one and never held to a header: reading this block again could not
                        // help then, so what no root has checked leaves the store, as at a tip whose root differs (and under the same cap).
                        let agreed = store.tree_verified_height().unwrap_or(0);
                        let mut forgot = String::new();
                        if root_checked != Some(h - 1) && agreed < h - 1 {
                            let Some(removed) = store.rollback_within_cap(agreed)? else {
                                return Err(ScanError::Stranded { tip: tip.height, last: store.last_scanned_height() });
                            };
                            report.notes_removed += removed;
                            let now = store.last_scanned_height();
                            report.found.retain(|n| n.height <= now);
                            dups.retain(|(height, _)| *height <= now);
                            forgot = format!(". The blocks above block {now}, which no note root had checked, were forgotten too");
                        }
                        return Err(ScanError::BadSource(format!(
                            "block {h}: the leaves served for it do not give the note_root its header commits to; nothing from this block was stored{forgot}"
                        )));
                    }
                }
                Some(leaves)
            } else {
                None
            };
            let res = scan_block(source, &meta, key, &mut pairs, hasher, &mut report.stats)?;
            // D-901 item 4: a payment of this wallet's own that this file did not build is a copy in use, or a file older than the payment. Its counters are not
            // the chain's, so the payer discards every pair (the next payment to each person is a first payment again) rather than reuse a tag.
            if std::mem::take(&mut pairs.unrecorded_own) && !pairs.payer.is_empty() {
                pairs.payer.discard_pairs();
                report.pairs_discarded = true;
            }
            report.pairs_forgotten = pairs.payee.forgotten_pairs().saturating_sub(forgotten_before);
            pairs.stage(store);
            let applied = if let Some(leaves) = &leaves {
                // Story 21.1: "hashes to its commitment" is only worth something if that commitment is the leaf the tree (and so the root check) takes. A source
                // may serve the two apart; they must be one.
                for (leaf, commitment) in &res.public {
                    let served = leaf.checked_sub(meta.first_index).and_then(|o| usize::try_from(o).ok()).and_then(|o| leaves.get(o));
                    if served != Some(commitment) {
                        return Err(ScanError::BadSource(format!(
                            "block {h}: the public note at leaf {leaf} has an opening that does not hash to the leaf served for the note tree"
                        )));
                    }
                }
                // Story 21.9: matched HERE, against the very leaves the tree takes; the tree keeps none it does not track, so this is the only chance.
                let matches = payments.match_block(meta.first_index, leaves, &res.nullifiers);
                // A block that holds a payment spends its coins, whatever it lists: so an included payment's coins are never offered again once it leaves
                // the outbox. A rollback below this block takes these marks back with the record.
                let mut spent = res.nullifiers.clone();
                for m in matches.iter().filter(|m| matches!(m.fact, Fact::Included { .. })) {
                    spent.extend_from_slice(&m.nullifiers);
                }
                // Story 21.19: against the notes held from EARLIER blocks only. This block's join the watch after it: a payment spends against an earlier root.
                let spends = watch.as_mut().map_or_else(Vec::new, |w| w.spends(&spent));
                let tree = TreeBlock { hasher: &mut *hasher, first_index: meta.first_index, leaves, genesis_leaf: genesis_leaf.as_ref() };
                store.apply_scanned_block_matching(h, &meta.hash, &res.found, Some(tree), &spends, &matches, &served_by)?
            } else {
                let spends = watch.as_mut().map_or_else(Vec::new, |w| w.spends(&res.nullifiers));
                store.apply_scanned_block_spending(h, &meta.hash, &res.found, None, &spends)?
            };
            if let Some(w) = watch.as_mut() {
                for n in &res.found {
                    w.add(hasher, n)?;
                }
            }
            report.blocks_scanned += 1;
            // Only with the note root compared is the block checked.
            report.headers_checked += u64::from(tree_mode && header.is_some());
            root_checked = (tree_mode && header.is_some()).then_some(h);
            if applied.without_path > 0 {
                report.held_without_path = store.without_path_count();
            }
            let mut reported: Vec<Field> = Vec::new();
            for n in &res.found {
                if applied.added_commitments.contains(&n.commitment) && !reported.contains(&n.commitment) {
                    reported.push(n.commitment);
                    report.found.push(FoundNote {
                        height: h,
                        leaf_index: n.leaf_index.unwrap_or(0),
                        amount: n.amount,
                        commitment: n.commitment,
                    });
                }
            }
            dups.extend(applied.duplicates.into_iter().map(|c| (h, c)));
            // A look-back found a repeat in a block this scan stored before: take the store back to just below it and read on. The pair is kept (so it finds the
            // repeat in order). This DOES ask the node for the blocks from there up once more, and each such restart is one of `MAX_RESTARTS`; the request pattern therefore depends on where
            // this wallet was paid (DW-2146).
            if let Some(floor) = pairs.floor.take() {
                store.rollback_to(floor.saturating_sub(1))?;
                let now = store.last_scanned_height();
                report.found.retain(|n| n.height <= now);
                dups.retain(|(at, _)| *at <= now);
                pairs.keep_pairs = Some(now);
                restart = true;
                break;
            }
            h += 1;
        }
        if !restart && tree_mode {
            match check_tip_root(store, source, &tip, hasher, report, dups)? {
                TipCheck::Agreed => return Ok(()),
                TipCheck::ChainMoved => restart = true,
            }
        }
        if !restart {
            return Ok(());
        }
        // The chain moved: the next pass's reconcile drops what this report holds above the fork it finds.
    }
    Err(ScanError::Unsettled)
}
