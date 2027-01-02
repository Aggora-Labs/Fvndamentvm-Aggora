//! The encrypted note store: notes, spent nullifiers, the last scanned height, the record of the payments built and the seed entropy, in one file.
//!
//! ```text
//! file = "AGCW" | version u8 | m_kib u32 LE | t u32 LE | p u32 LE | salt[16] | nonce[24] | ciphertext
//! key  = Argon2id(passphrase, salt, m_kib, t, p) -> 32 bytes
//! ct   = XChaCha20-Poly1305(key, nonce, aad = every header byte before the ciphertext) over the JSON state
//! ```
//!
//! Wrong passphrase: the AEAD tag fails and `open` returns an error having written nothing (it never opens the file
//! for writing). Every save writes a temporary sibling, fsyncs it, and renames it over the store, so a crash leaves
//! either the old file or the new one, never half of one. The file is created mode 0600.
//!
//! `[CANDIDATE]` (D-58): this is a persisted format. It is versioned, but not frozen until the wallet-ux sitting.
//! The seed entropy lives inside the encrypted state because a later story must sign with the spend key; no command
//! prints it after creation (wallet-ux 3.1 step 3).
use crate::hash::Field;
use crate::inclusion::{Fact, Match, PaymentKey, PaymentRecord};
use crate::keys::{address_version, network_of_version, Address};
use crate::note::Note;
use crate::pair_state::{Payee, PayeeSnapshot, Payer, PayerSnapshot, MAX_IDLE_PAIRS};
use crate::send::Paid;
use crate::tree::{FirstLeaf, NoteTree, TreeError};
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{aead::{Aead, KeyInit, Payload}, XChaCha20Poly1305, XNonce};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use agc_constants::Network;
use zeroize::{Zeroize, Zeroizing};

const MAGIC: &[u8; 4] = b"AGCW";
/// Story 9.13 (D-141 2.2): 2 added `awards`. A version 1 file opens (its state has no `awards`, which reads as none) and is written back as 2.
/// Story 3.7: 3 added `tree` (the wallet's own note tree). An older file opens with none, which a scan against a node that serves the root answers by
/// scanning again from genesis (never a refusal), and is written back as 3.
/// ⭐ Story 24.7b (D-848, D-901 items 3 and 4): 4 added `pairs` (the payer's pair keys and counters and the payee's pairs, [`crate::pair_state`]). An older file opens
/// with none (every payment from it is a FIRST payment, with a new handshake) and is written back as 4. A build from before refuses a file of version 4.
/// ⭐ Story 22.12 (D-836): 5 added `foundation_next` (the count of Foundation payee keys handed out). An older file opens with 0 (a scan's window of 20 finds the payees
/// already paid, and raises it) and is written back as 5. A build from before refuses a file of version 5.
const VERSION: u8 = 5;
const OLDEST_READABLE_VERSION: u8 = 1;
const HEADER_LEN: usize = 4 + 1 + 12 + 16 + 24;
/// A damaged or hostile file may not make the wallet allocate more than this to check a passphrase.
const MAX_M_KIB: u32 = 256 * 1024;
const MAX_T: u32 = 64;
const MAX_P: u32 = 16;
/// How many recent block hashes the store keeps to find a reorg's fork point (Story 3.2). Deeper than this, the wallet
/// rescans from genesis rather than guess. Story 1.25: 2,000 (it was 1,000 at 120 s), so it stays above the node's rewind depth (1,440).
pub const REORG_WINDOW: u64 = 2_000;

/// Story 21.21: the longest node name [`Store::set_scanned_from`] keeps.
pub const MAX_SCANNED_FROM: usize = 200;

/// **Story 21.2 (D-835): how many blocks below the highest block this wallet has checked one node's word may take it back.** It is the node's own rewind cap
/// (`MAX_REWIND_DEPTH`: the chain never reorganises deeper), read from the wallet's one copy of it ([`crate::grpc::SAFE_DEPTH_FLOOR`], which a node test pins to
/// the node's: `the_wallets_copies_of_the_nodes_constants_agree_with_the_node`), never a second literal. Deeper takes the user's own `rescan`.
pub const ROLLBACK_CAP: u64 = crate::grpc::SAFE_DEPTH_FLOOR;
// The hashes and the tree's journal reach further back than the cap, or a reorganisation inside it could not be followed.
const _: () = assert!(REORG_WINDOW > ROLLBACK_CAP);

/// **Story 18.6 (DR-11): K, the fewest blocks a scan applies between two saves of the store.** Every save rewrites the whole encrypted file (the notes, the tree
/// with its paths and journal, the dust list), so saving each block costs the file's size per block; saving every K costs it once in K. K = 100 is a little under
/// two hours of blocks at the 60 s target (D-805): it divides a block's average write by a hundred. A file larger than K x [`WRITE_PER_BLOCK_BOUND`] is saved
/// less often still (Story 21.22), so a crash loses at most K blocks of scanning, or one block for every [`WRITE_PER_BLOCK_BOUND`] bytes of the file when that is
/// more; a rescan of the same blocks rebuilds it from the node. It is NOT a consensus value and moves no validity rule. Anything that is not rebuildable by a scan (a firm
/// spent mark, an award key, the default city, a rescan, a rollback) is saved at once, never deferred: only the scanner's own progress waits for the K-th block.
/// A spend mark a scan learned (Story 21.19) is part of that progress: it is saved in the same write as the block that showed it, never without it.
pub const SAVE_EVERY_BLOCKS: u64 = 100;

/// **Story 21.22 (D-835): the most bytes a scan writes to disk per block, on average, however many notes the wallet holds.** The 40 KiB Story 18.6's test
/// stated (2.5 GB over a day of blocks that are all new to the wallet at 1,440 a day, catching up; a wallet that is at the tip writes its file once or twice per
/// command, whatever this says). A scan holds it by saving only once `blocks waiting x this` covers the file ([`SAVE_EVERY_BLOCKS`] is the fewest it waits).
pub const WRITE_PER_BLOCK_BOUND: u64 = 40 * 1024;

/// **Story 21.22 (D-835): the most notes the wallet keeps a Merkle path for.** A note worth one fee or more beyond this is kept whole in the store, with no path:
/// not counted in the balance, never offered for a payment, listed apart. When all are taken, a new note gets a path only if it is worth MORE than the smallest
/// note that has one, which then loses it: many small notes never push a larger one out. A note without a path gets one from a `rescan` made after paths came
/// free (spent notes take none).
///
/// The bound is what stands after a root check. Until one passes, the notes above the last checked height have a pool of this size of their own, so the
/// tree can hold up to twice as many paths in the middle of a scan (the compile-time arithmetic below is of what stands after the check; the save timing
/// of a larger file is [`WRITE_PER_BLOCK_BOUND`]'s).
///
/// The arithmetic: a note with a path costs at most [`PATHED_NOTE_MAX_BYTES`] of file, so 512 of them are at most 3,870,720 B, which is under the
/// K x [`WRITE_PER_BLOCK_BOUND`] = 4,096,000 B a save every K blocks may write (checked below at compile time). A note without a path costs at most
/// [`NOTE_RECORD_MAX_BYTES`]. The rest of the file does not depend on the notes held `[ESTIMATE]`: about 150 KB of block hashes (2,000 of them), and the tree's
/// journal (2,000 blocks), which grows with the chain's leaves per block and has no figure from a live chain; where it takes the file past 4,096,000 B, the scan
/// saves less often and the write per block still holds. The record of the payments built (Story 21.26a, [`SENT_RECORD_MAX_BYTES`] each) is the same: it
/// is in the size the scan's save rule reads.
pub const MAX_PATHED_NOTES: usize = 512;
/// One note's record in the file, at most: three 32-byte fields in hex, the amount, stamp, leaf index and height, the names (at most 331 B), and the 14 B of the
/// leaf index that marks a note as having no path.
pub const NOTE_RECORD_MAX_BYTES: u64 = 360;
/// One path in the saved tree, at most: 40 siblings of at most 89 B (32 bytes in hex and a height below 10^10) and the leaf index.
pub const PATH_MAX_BYTES: u64 = 3_600;
/// A note that has a path: its record, and its path twice (the tree, and the copy of it as a node last agreed with it).
pub const PATHED_NOTE_MAX_BYTES: u64 = NOTE_RECORD_MAX_BYTES + 2 * PATH_MAX_BYTES;
const _: () = assert!(MAX_PATHED_NOTES as u64 * PATHED_NOTE_MAX_BYTES <= SAVE_EVERY_BLOCKS * WRITE_PER_BLOCK_BOUND);

/// **Story 21.26a: one record of a built payment ([`SentRecord`]) in the file, at most.** Their number is NOT bounded: there is one for each payment this
/// wallet builds (the user's own sends and sweeps, never anything a node or another person does), and none is ever dropped, for no scan could make it again.
/// At ten payments a month that is under 77 KB a year `[ESTIMATE]`. It adds nothing to what a scan writes per block on average
/// ([`WRITE_PER_BLOCK_BOUND`]): a scan saves a larger file less often. Building a payment costs one save of the file.
/// Story 21.10: 640 (it was 512), for the four fields of the payment's anchor ([`Anchor`]).
pub const SENT_RECORD_MAX_BYTES: u64 = 640;

/// The extension of the copy of the wallet file that `scan --second-node` scans the second node into (Story 16.6).
const SECOND_SCAN_EXTENSION: &str = "agcw-second-scan";

/// Argon2id cost, stored in the header so it can be raised later without breaking old files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Kdf {
    pub m_kib: u32,
    pub t: u32,
    pub p: u32,
}

impl Kdf {
    /// The bounds `open` holds a file's header to, applied at `create` too so no wallet is ever written that its own
    /// `open` would refuse.
    fn check(self) -> Result<(), StoreError> {
        if self.m_kib > MAX_M_KIB || self.t == 0 || self.t > MAX_T || self.p == 0 || self.p > MAX_P {
            return Err(StoreError::Unreadable("implausible key-derivation cost".into()));
        }
        Ok(())
    }

    /// 64 MiB, 3 passes, 1 lane.
    pub const DEFAULT: Kdf = Kdf { m_kib: 64 * 1024, t: 3, p: 1 };
    /// Cheap, for tests only.
    pub const TESTING: Kdf = Kdf { m_kib: 64, t: 1, p: 1 };
}

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// wallet-ux 3.3. The file was not touched.
    #[error("That passphrase is wrong. Nothing was changed; your wallet files are intact.")]
    WrongPassphrase,
    /// wallet-ux 3.3.
    #[error("The wallet file could not be read ({0}). Your coins are not affected; they are on the chain. Recover from your seed.")]
    Unreadable(String),
    #[error("a wallet already exists at {0}; nothing was changed")]
    Exists(PathBuf),
    /// Story 18.5 (DR-8): another wallet command holds this store. Nothing was written by the refused one.
    #[error("The wallet at {0} is in use: another wallet command is running on it. Nothing was changed; wait for it to finish, then run this again.")]
    InUse(PathBuf),
    #[error("could not write the wallet file: {0}")]
    Io(#[from] std::io::Error),
    /// Story 21.22.
    #[error("{}", crate::words::wallet_named_like_the_second_copy(SECOND_SCAN_EXTENSION))]
    NamedLikeTheSecondCopy,
    /// Story 21.22: the name of the second scan's copy is taken by a file that is not a copy of this wallet.
    #[error("{}", crate::words::second_copy_name_taken(&.0.display().to_string()))]
    SecondCopyNameTaken(PathBuf),
    /// D-902: a wallet file is for one network.
    #[error("this wallet file is for {}, and this command is acting on {} (pass --network {}). Nothing was changed.", crate::keys::network_name(*.file), crate::keys::network_name(*.asked), crate::keys::network_flag(*.file))]
    WrongNetwork { file: Network, asked: Network },
    /// D-902: a file from before each network had its own keys.
    #[error("this wallet file records no network: it was made before each network had its own keys (D-902), and no key is derived from it. Restore from your seed into a new file: agc-wallet --wallet NEWFILE --network main|test|local restore. The new file has other keys: it will not find coins that were sent to this file's address, and an award key this file gave out cannot be derived again. This file was not changed.")]
    NoNetwork,
    #[error("a note with this commitment is already in the store")]
    DuplicateNote,
    /// Story 3.2: the scanner may only append the next block (no gap, no repeat).
    #[error("block {got} was offered but the next block to scan is {expected}; nothing was changed")]
    BlockOutOfOrder { expected: u64, got: u64 },
    /// Story 3.5, H-3: a default city must be a roster index.
    #[error("city {0} is not on the roster; nothing was changed")]
    CityNotOnRoster(u32),
    /// Story 9.13, W-3: an award code or key is already bound to something else.
    #[error("that award code or key is already recorded with a different key or code; nothing was changed")]
    AwardKeyConflict,
    /// Story 3.7: the wallet's own note tree refused a block. Nothing was changed.
    #[error("the note tree refused block {height}: {why}; nothing was changed")]
    Tree { height: u64, why: String },
    /// Story 3.7: a block with leaves was offered to a store that has scanned blocks without a tree. The scanner resets such a store first.
    #[error("this wallet has scanned blocks without keeping a note tree; it must scan again from the start. Nothing was changed.")]
    TreeMissing,
    /// Story 3.7: a membership path was asked for from a tree no node has confirmed. A payment is never built from such a tree.
    #[error("this wallet's note tree has not been checked against a node's note root at block {last_scanned} (last checked: block {verified}); scan again before sending. Nothing was changed.")]
    TreeUnchecked { last_scanned: u64, verified: u64 },
    #[error("this wallet's note tree holds no path for the note at leaf {0}; scan again from the start")]
    NoPathForNote(u64),
}

/// **Story 21.19 (D-835): a note a scanned block showed spent**: the note's commitment, and the nullifier the block lists, which this wallet computed
/// from that commitment and the note's own key. The scanner builds these; the store holds no key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spend {
    pub commitment: Field,
    pub nullifier: Field,
}

/// Story 21.19: what a recorded spend rests on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpendMark {
    /// This wallet's scan saw the nullifier in the block at this height. A rollback below it undoes the mark.
    At(u64),
    /// A mark with no height, which no rollback undoes: a store from before Story 21.19 recorded it on a node's word about a payment.
    Firm,
}

/// **Story 21.26a (DW-863): what this wallet records of a payment it built**: whom its recipient output pays, how much and the opening of that output,
/// with what names the payment. It says what was BUILT, never that the payment was offered or arrived: whether a block holds it is what the scan records
/// ([`Store::payment_record`] of [`SentRecord::key`]). It is in the encrypted state only, and a restore from the seed does not bring it back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentRecord {
    pub paid: Paid,
    /// The recipient's output commitment, which `paid` opens.
    pub commitment: Field,
    /// The payment's other output commitment.
    pub change_commitment: Field,
    /// The payment's id in this store (`route::payment_name`: the first 8 bytes of the sha256 of its bytes). ⭐ Story 22.14: it is NOT the name of its file, which is
    /// keyed (`seal::keyed_name`); the file is found by the payment's outputs, through `inclusion::PaymentWatch`, as `sent` does. The id lives in the encrypted store only.
    pub payment: String,
    /// The network it was built for.
    pub network: Network,
    /// **Story 21.10 (D-835): the block the wallet had scanned to when it built this payment**, with [`SentRecord::anchor_leaves`]. [`Store::record_sent`]
    /// sets both from the store's own checked tree, whatever the caller passes. `None`: no anchor (a store with no checked tree, or a record from before the
    /// story), so the window never releases the payment.
    pub anchor_height: Option<u64>,
    /// The number of leaves the wallet's note tree held at that block: the count at which the payment's root was taken.
    pub anchor_leaves: Option<u64>,
}

/// **Story 21.10: what the wallet knows of when a payment's root stops being acceptable** ([`Store::anchor_of`]). The tree is append-only, so a root is the
/// tree's root at exactly the heights at which the tree holds the same number of leaves; the node counts its window from the LATEST of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Anchor {
    /// The block the wallet had scanned to when it built the payment.
    pub height: u64,
    /// The tree's leaf count then.
    pub leaves: u64,
    /// The first block after `height` that left the tree with more than `leaves` leaves: the root was last current at the block before it. `None`: no block
    /// scanned since has added a leaf, so the root is still current.
    pub moved_at: Option<u64>,
    /// The scan was rolled back below `height`: the root may or may not come back, and the wallet cannot tell.
    pub orphaned: bool,
}

impl SentRecord {
    pub(crate) fn new(paid: &Paid, commitment: Field, change_commitment: Field, wire: &[u8], network: Network) -> SentRecord {
        SentRecord { paid: paid.clone(), commitment, change_commitment, payment: crate::route::payment_name(wire), network, anchor_height: None, anchor_leaves: None }
    }

    /// What names the payment to the scan's record.
    pub fn key(&self) -> PaymentKey {
        PaymentKey::of_outputs(self.commitment, self.change_commitment)
    }
}

/// A block's leaves, for a store that keeps the note tree ([`Store::apply_scanned_block_with_tree`] says what each is).
pub struct TreeBlock<'a> {
    pub hasher: &'a mut crate::hash::Hasher,
    pub first_index: u64,
    pub leaves: &'a [Field],
    pub genesis_leaf: Option<&'a Field>,
}

/// What [`Store::rescan`] dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rescanned {
    pub notes_removed: usize,
    /// "Superseded" marks taken back (the notes they hid are counted again once found).
    pub superseded_cleared: usize,
    /// The first block the next scan reads.
    pub from: u64,
}

/// What `apply_scanned_block` did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Applied {
    pub added: usize,
    /// The commitments that were new.
    pub added_commitments: Vec<Field>,
    /// Commitments already held: counted once (U-1, a repeated commitment is ONE spendable note).
    pub duplicates: Vec<Field>,
    /// Story 21.22: how many notes this block left without a path (new ones, and ones from blocks not yet checked that gave their path to a larger one;
    /// a checked note gives its path up only at [`Store::mark_tree_verified`]).
    pub without_path: usize,
}

#[derive(Clone, Serialize, Deserialize, Default)]
struct NoteRec {
    pk: String,
    amount: u64,
    r: String,
    stamp: u32,
    commitment: String,
    leaf_index: Option<u64>,
    /// The block the note was found in (Story 3.2); a rollback drops notes above the fork. Files from before the scan
    /// read as 0.
    #[serde(default)]
    height: u64,
}

/// Story 9.13: an award this wallet bound a one-time key for. Public values only: `sk_C` is re-derived from the entropy and `c`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct AwardRec {
    /// The award's code `C` (hex).
    c: String,
    /// `pk_C` (hex).
    pk: String,
}

#[derive(Clone, Serialize, Deserialize)]
struct State {
    entropy: String,
    pk: String,
    pk_d: String,
    /// **D-902 (Story 24.7):** the network whose keys this file holds, as the version byte of its addresses. A file from before it reads as none, and
    /// nothing derives a key from such a file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    network: Option<u8>,
    backup_confirmed: bool,
    last_scanned_height: u64,
    notes: Vec<NoteRec>,
    spent_nullifiers: BTreeSet<String>,
    /// Story 3.2: hashes of the last `REORG_WINDOW` scanned blocks, hex, by height.
    #[serde(default)]
    block_hashes: BTreeMap<u64, String>,
    /// Story 3.5 (D-49): the wallet-level default city, a roster index. Absent until chosen; files from before it read
    /// as none.
    #[serde(default)]
    default_city: Option<u32>,
    /// How many people who paid once and not again a scan of this file keeps, where the user raised it (`rescan --max-payers`). Absent, as in files from before
    /// it: [`MAX_IDLE_PAIRS`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    max_payers: Option<usize>,
    /// Story 9.2: the first block a scan read from a source that serves NO encrypted outputs (the gRPC source until Story 9.5), so
    /// that block and every one after it were looked at for public notes only. The next scan by a source that does serve them rolls
    /// back to the block before it and scans those blocks again, so a payment sent to this wallet in them is not skipped forever.
    /// Absent: every scanned block was scanned whole. Files from before it read as none (they were all scanned whole).
    #[serde(default)]
    public_only_from: Option<u64>,
    /// Story 9.13 (D-141 2.2): the awards this wallet bound a fresh key for. Files from before it (version 1) read as none.
    #[serde(default)]
    awards: Vec<AwardRec>,
    /// ⭐ Story 22.12 (D-836, T6): how many Foundation payee keys this wallet handed out (`agc-wallet foundation-pk`): the next index to hand out. A file from before it reads
    /// as 0. A restore from the phrase has no counter; the scan's window of 20 finds the payees and raises it.
    #[serde(default)]
    foundation_next: u32,
    /// Story 3.7: the wallet's own note tree (frontier, one path per held note, the reorg window's undo journal). `None` for a file from before it, or
    /// after blocks were scanned by a source that serves no leaves.
    #[serde(default, deserialize_with = "lenient_tree")]
    tree: Option<NoteTree>,
    /// Story 18.4 (DR-20): a copy of the tree (frontier and paths, no journal) as it was the last time its root was found equal to a node's. A scan that
    /// ran past the reorg window since then has no journal to undo it with, so a wrong leaf would otherwise send the wallet back to the genesis; with this
    /// copy it goes back to the last CHECKED root. Its own `verified_height` is the height it holds.
    #[serde(default, deserialize_with = "lenient_tree")]
    checked_tree: Option<NoteTree>,
    /// Story 21.2: the highest height the tree was found equal to a node's root, which a rollback on a node's word does NOT lower (the tree's own checked height
    /// follows the fork down, so a limit measured from it alone would let a node step the wallet back [`ROLLBACK_CAP`] at a time to the genesis). Read through
    /// [`Store::highest_checked_height`]. A `rescan`, or dropping the tree, starts it again. A file from before it reads as 0 (the tree's own checked height stands).
    #[serde(default)]
    highest_checked: u64,
    /// Story 18.4 (DR-19): the nullifiers recorded as spent on a node's word that a DIFFERENT payment of the note was mined ("superseded"). They are also in
    /// `spent_nullifiers` (so the note is not counted); `rescan` takes them out of both, and `mark_spent` makes one firm. Since Story 21.19 no command
    /// records one (a file from before may hold some), and a scan that sees one's nullifier turns it into a mark at that block's height.
    #[serde(default)]
    superseded: BTreeSet<String>,
    /// Story 18.6 (DR-11): the notes found worth LESS THAN ONE PAYMENT'S FEE at the time they were found (`send::fee_for_size(wire_size())`). Each is the user's money
    /// and is never deleted, but it cannot pay for its own spend, so it is held with no Merkle path in the tree (the leaf is still taken: the root depends on every
    /// leaf), not counted in the balance, and listed apart (count and total). A file from before it reads as none.
    #[serde(default)]
    dust: Vec<NoteRec>,
    /// Story 21.22: the leaf indices of the notes in `notes` that are held with NO path because [`MAX_PATHED_NOTES`] others have one. Only leaf indices: the
    /// records stay in `notes`, so no note is ever moved out of reach. A file from before it reads as none.
    #[serde(default)]
    without_path: BTreeSet<u64>,
    /// Story 21.22: commitment -> nullifier, for every held note the wallet once recorded as spent ([`Store::prune_spent_paths`], and since Story 21.19 the
    /// scan). The store cannot compute a nullifier itself; with this, a note found again by a rescan takes no path while its nullifier is still in
    /// `spent_nullifiers`, and takes one only after every note never recorded as spent once that mark is cleared (a node's "superseded" word, taken back by
    /// `rescan`, or a scan's mark undone by a rollback that removed the note too). A rollback that undoes a mark and KEEPS the note drops its entry.
    #[serde(default)]
    spent_commitments: BTreeMap<String, String>,
    /// **Story 21.19 (D-835): nullifier -> the height of the scanned block that showed it**, for every mark a SCAN made (each is also in
    /// `spent_nullifiers`). A rollback below that height removes the mark. A nullifier in `spent_nullifiers` with no entry here is FIRM: a store from before
    /// this story recorded it with no height, and no rollback ever removes it.
    #[serde(default)]
    spent_heights: BTreeMap<String, u64>,
    /// Story 21.19: the highest block this store holds that was scanned before the wallet read spends, so a coin spent in it may still be counted
    /// (0: none). `None` only in a file from before the field, which [`Store::open`] reads as every block it had scanned. A rollback lowers it.
    #[serde(default)]
    spends_unread_through: Option<u64>,
    /// **Story 21.9 (D-835): payment (its two outputs) -> the scanned block that holds them side by side**, saved with that block. A rollback below it
    /// removes the record. No entry says nothing at all: not "not included". A file from before the field reads as none.
    #[serde(default)]
    payments_included: BTreeMap<String, PaymentRec>,
    /// **Story 21.21 (D-835, T5): the node the last scan read its blocks from** (`host:port` as the user gave it), so `list`, which asks no node, can name the word its total
    /// rests on. At most [`MAX_SCANNED_FROM`] bytes. A file from before it reads as none, and says so. Written only by [`Store::set_scanned_from`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scanned_from: Option<String>,
    /// Story 21.9: payment -> the scanned block that listed a nullifier of it and held neither output (another payment spent that coin).
    #[serde(default)]
    payments_superseded: BTreeMap<String, PaymentRec>,
    /// **Story 21.26a (DW-863): the payments this wallet built**, in the order built ([`SentRecord`]). No scan can make one again, so no rollback or rescan
    /// touches them. A file from before the field reads as none: nothing is made up for its past payments.
    #[serde(default)]
    sent: Vec<SentRec>,
    /// **Story 24.7b (D-848): the pair state**, saved with the block that changed it and with the payment that moved a counter. A file from before it reads as none.
    /// ⛔ Its pair keys are secrets: nothing here is printed. Only the `key` field of each record is zeroized on drop; the serialisation buffer and clones are not wiped.
    #[serde(default)]
    pairs: PairRec,
}

/// The pair state of the wallet file (Story 24.7b).
#[derive(Clone, Default, Serialize, Deserialize)]
struct PairRec {
    #[serde(default)]
    payer: PayerSnapshot,
    #[serde(default)]
    payee: PayeeSnapshot,
}

/// [`SentRecord`] as the state keeps it.
#[derive(Clone, Serialize, Deserialize)]
struct SentRec {
    to_pk: String,
    to_pk_d: String,
    amount: u64,
    rseed: String,
    stamp: u32,
    commitment: String,
    change_commitment: String,
    payment: String,
    /// The network, as the version byte of its addresses (`keys::address_version`).
    network: u8,
    /// Story 21.10: [`Anchor`]'s four fields. A file from before them reads as no anchor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    anchor_height: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    anchor_leaves: Option<u64>,
    /// Written by the scan, with the block's save; a rollback below it clears it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    moved_at: Option<u64>,
    /// Written by a rollback below `anchor_height`; never cleared.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    orphaned: bool,
}

impl SentRec {
    /// Story 21.10: whether a block at `height`, which left the tree with `leaves` leaves, is the first to move the tree past this payment's root.
    /// One comparison or two; no hash.
    fn moved_by(&self, height: u64, leaves: u64) -> bool {
        !self.orphaned && self.moved_at.is_none() && self.anchor_height.is_some_and(|a| height > a) && self.anchor_leaves.is_some_and(|n| leaves > n)
    }
}

/// Story 21.9: one record of a payment in a scanned block.
#[derive(Clone, Serialize, Deserialize)]
struct PaymentRec {
    height: u64,
    /// The tree index of the earlier of the two outputs (an inclusion only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    first_leaf: Option<u64>,
    block_hash: String,
    /// The node that served the block to the scan.
    #[serde(default)]
    served_by: String,
}

impl State {
    /// The note's spend is recorded now.
    fn known_spent(&self, commitment: &str) -> bool {
        self.spent_commitments.get(commitment).is_some_and(|nf| self.spent_nullifiers.contains(nf))
    }

    /// What a note is worth when paths are handed out: its amount; nothing for one that was once recorded as spent.
    fn path_rank(&self, commitment: &str, amount: u64) -> u64 {
        if self.spent_commitments.contains_key(commitment) {
            0
        } else {
            amount
        }
    }

    /// Story 21.19: records the spend a scanned block at `height` showed. A firm mark stays firm (no rollback may un-spend it). A "superseded" one was one
    /// node's word that `rescan` clears; the chain now shows it, so it becomes a mark at this height. A spent note is not one "held without a path".
    fn record_spend(&mut self, height: u64, spend: &Spend, index: &HeldIndex) -> Recorded {
        let (commitment, nullifier) = (hex(&spend.commitment), hex(&spend.nullifier));
        let was_superseded = self.superseded.remove(&nullifier);
        let newly = self.spent_nullifiers.insert(nullifier.clone());
        let marked = newly || was_superseded;
        if marked {
            self.spent_heights.insert(nullifier.clone(), height);
        }
        let leaf = index.commitments.get(&commitment).and_then(|(leaf, _)| *leaf);
        let unparked = leaf.filter(|i| self.without_path.remove(i));
        let before = self.spent_commitments.insert(commitment.clone(), nullifier.clone());
        Recorded { commitment, nullifier, newly, was_superseded, before, unparked }
    }

    /// Puts back what [`State::record_spend`] changed (a save that failed).
    fn unrecord_spend(&mut self, r: Recorded) {
        if r.newly || r.was_superseded {
            self.spent_heights.remove(&r.nullifier);
        }
        if r.newly {
            self.spent_nullifiers.remove(&r.nullifier);
        }
        if r.was_superseded {
            self.superseded.insert(r.nullifier);
        }
        match r.before {
            Some(nf) => self.spent_commitments.insert(r.commitment, nf),
            None => self.spent_commitments.remove(&r.commitment),
        };
        self.without_path.extend(r.unparked);
    }

    /// Whether this note is held with no path. A store with no tree has no path for any note and marks none.
    fn lacks_path(&self, n: &NoteRec) -> bool {
        self.tree.is_some() && n.leaf_index.is_some_and(|i| self.without_path.contains(&i))
    }
}

/// What [`State::record_spend`] changed.
struct Recorded {
    commitment: String,
    nullifier: String,
    newly: bool,
    was_superseded: bool,
    before: Option<String>,
    unparked: Option<u64>,
}

/// **Story 21.22: what [`Store::apply_scanned_block_spending`] looks up for each note a block holds, so its cost does not grow with the notes held.** In memory only, built from the
/// state when needed and dropped by whatever changes the lists other than a scanned block.
#[derive(Default)]
struct HeldIndex {
    /// Every held commitment, dust included, with its leaf index and amount.
    commitments: HashMap<String, (Option<u64>, u64)>,
    /// The notes ABOVE the last checked height that the tree keeps a path for (all of them where nothing was checked), the first to lose it first: lowest
    /// rank, and among equals the latest leaf. A note at or below that height is not here: a block not yet checked takes no path from it
    /// to give to another note. (A spend the block shows does free the path, Story 21.19; the tree's journal gives it back on a rollback.)
    pathed: BTreeSet<(u64, Reverse<u64>)>,
    /// Their commitments, by leaf index.
    pathed_commitments: HashMap<u64, String>,
}

/// What one block does to the paths.
#[derive(Default)]
struct Paths {
    /// Leaves of this block the tree keeps a path for.
    track: BTreeSet<u64>,
    /// Leaves of earlier blocks whose path is dropped.
    untrack: Vec<u64>,
    /// Story 21.19: leaves of notes this block shows spent: their paths are dropped too, and kept in the block's journal.
    spent: Vec<u64>,
    /// Leaves of notes now held without a path.
    park: Vec<u64>,
}

impl HeldIndex {
    fn build(state: &State) -> HeldIndex {
        let tracked: BTreeSet<u64> = state.tree.as_ref().map(|t| t.tracked_leaves().into_iter().collect()).unwrap_or_default();
        let checked = state.tree.as_ref().map_or(0, NoteTree::verified_height);
        let held = state.notes.iter().chain(state.dust.iter()).map(|n| (n.commitment.clone(), (n.leaf_index, n.amount))).collect();
        let mut index = HeldIndex { commitments: held, ..HeldIndex::default() };
        for n in state.notes.iter().filter(|n| n.height > checked) {
            if let Some(i) = n.leaf_index.filter(|i| tracked.contains(i)) {
                index.pathed.insert((state.path_rank(&n.commitment, n.amount), Reverse(i)));
                index.pathed_commitments.insert(i, n.commitment.clone());
            }
        }
        index
    }

    /// **Story 21.19 (DW-1270): the held note `commitment` is spent in the block being applied**: its path goes, and its place among the unchecked notes
    /// that have one is free at once, for a note this block or a later one holds. Call it before the spend is recorded in the state (its rank is read).
    fn spend(&mut self, state: &State, paths: &mut Paths, commitment: &str) {
        let Some(&(Some(leaf), amount)) = self.commitments.get(commitment) else { return };
        if self.pathed.remove(&(state.path_rank(commitment, amount), Reverse(leaf))) {
            self.pathed_commitments.remove(&leaf);
        }
        paths.spent.push(leaf);
    }

    /// Takes the path from the lowest note that has one.
    fn release_lowest(&mut self, state: &State, paths: &mut Paths) {
        let Some((_, Reverse(leaf))) = self.pathed.pop_first() else { return };
        let commitment = self.pathed_commitments.remove(&leaf);
        if !paths.track.remove(&leaf) {
            paths.untrack.push(leaf);
        }
        // A spent note whose path had not been dropped yet is not "held without a path": it is spent.
        if !commitment.is_some_and(|c| state.known_spent(&c)) {
            paths.park.push(leaf);
        }
    }

    /// A new note asks for a path. With [`MAX_PATHED_NOTES`] taken, it gets one only if it ranks ABOVE the lowest that has one.
    fn offer(&mut self, state: &State, paths: &mut Paths, rank: u64, leaf: u64, commitment: &str) {
        if self.pathed.len() >= MAX_PATHED_NOTES {
            if !self.pathed.first().is_some_and(|(lowest, _)| rank > *lowest) {
                paths.park.push(leaf);
                return;
            }
            self.release_lowest(state, paths);
        }
        self.pathed.insert((rank, Reverse(leaf)));
        self.pathed_commitments.insert(leaf, commitment.to_string());
        paths.track.insert(leaf);
    }
}

/// A saved tree that does not validate (wrong lengths: `NoteTree`'s own deserializer refuses it) reads as NO tree, like a file from before the tree: the next scan
/// resets and scans again from genesis with its one line. It never makes the whole wallet unreadable.
fn lenient_tree<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<NoteTree>, D::Error> {
    let v = Option::<serde_json::Value>::deserialize(d)?;
    Ok(v.and_then(|v| serde_json::from_value(v).ok()))
}

impl Drop for State {
    fn drop(&mut self) {
        self.entropy.zeroize();
    }
}

pub struct Store {
    path: PathBuf,
    kdf: Kdf,
    salt: [u8; 16],
    key: Zeroizing<[u8; 32]>,
    state: State,
    /// Story 18.5: the exclusive advisory lock on this store (`<wallet file>.lock`), held for as long as the `Store` lives. The kernel drops it when the
    /// process exits or is killed, so it can never go stale; the lock file itself is an empty marker and its presence means nothing.
    _lock: StoreLock,
    /// Story 18.6: how many scanned blocks may pass between two saves (1: every block, the default for a direct caller; `scan::sync` sets [`SAVE_EVERY_BLOCKS`]).
    save_every: u64,
    /// Story 18.6: scanned blocks applied in memory since the last save.
    unsaved_blocks: std::cell::Cell<u64>,
    /// Story 18.6: bytes this store object has written to disk (the encrypted file, each save), so a test can state the write per block.
    bytes_written: std::cell::Cell<u64>,
    /// Story 21.22: the size of the file as last read or written, and the notes added since: when the next save of a scan is due.
    file_len: std::cell::Cell<u64>,
    notes_since_save: std::cell::Cell<u64>,
    /// Story 21.22: see [`HeldIndex`]. `None`: to be built at the next scanned block.
    index: Option<HeldIndex>,
}

/// The file `path` names. A symbolic link to a wallet file is followed, once, so that the lock, the temporary file of a save and the save itself are the
/// target's: a save renames a new file into place, which over a link would leave two copies of the wallet, each with its own lock. Any other path, a link to
/// nothing included, is returned as given.
pub fn resolve_path(path: &Path) -> PathBuf {
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_symlink() => fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()),
        _ => path.to_path_buf(),
    }
}

/// **Story 18.5: one process holds a wallet store.** An exclusive `flock` on `<path>.lock` (not on the wallet file itself: every save renames a new file over it,
/// so a lock on its inode would be lost at the first save). Non-blocking: a second holder is refused by name, at once. Rule chosen: EVERY command that opens
/// the store takes it, read-only ones too (`list`, `address`), because a reader beside a writer could read a half-finished scan's view and act on it.
fn lock_store(path: &Path) -> Result<StoreLock, StoreError> {
    let mut name = path.as_os_str().to_owned();
    name.push(".lock");
    let mut opts = fs::OpenOptions::new();
    opts.read(true).write(true).create(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let f = opts.open(PathBuf::from(name))?;
    #[cfg(unix)]
    {
        use std::os::unix::io::AsRawFd;
        // SAFETY: `flock` on a file descriptor this function owns.
        if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            let e = std::io::Error::last_os_error();
            return Err(if e.kind() == std::io::ErrorKind::WouldBlock { StoreError::InUse(path.to_path_buf()) } else { e.into() });
        }
    }
    Ok(StoreLock(f))
}

/// The held lock of a wallet store, released by NAME when the store is dropped (DW-1300). Closing the file alone is not enough: an `flock` belongs to the open file
/// description, and a child process another thread has forked but not yet `exec`'d still holds a copy of the descriptor (close-on-exec acts only at the `exec`),
/// so for that moment a closed store would still read as `InUse`.
struct StoreLock(fs::File);

impl Drop for StoreLock {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            use std::os::unix::io::AsRawFd;
            // SAFETY: `flock` on a file descriptor this value owns. A failure leaves the close that follows to release the lock.
            let _ = unsafe { libc::flock(self.0.as_raw_fd(), libc::LOCK_UN) };
        }
    }
}

#[cfg(all(test, unix))]
mod lock_tests {
    use std::os::unix::io::AsRawFd;

    use super::*;

    /// DW-1300: a second copy of the lock's descriptor, which is what a forked child holds until its `exec`, does not keep a dropped store locked.
    #[test]
    fn dw_1300_a_copied_lock_descriptor_does_not_keep_a_dropped_store_locked() {
        let path = std::env::temp_dir().join(format!("agc-wallet-dw1300-{}", std::process::id()));
        let held = lock_store(&path).expect("the first holder");
        assert!(matches!(lock_store(&path), Err(StoreError::InUse(_))), "while it is held, a second holder is refused");
        // SAFETY: duplicates a descriptor `held` owns; closed below.
        let copy = unsafe { libc::dup(held.0.as_raw_fd()) };
        assert!(copy >= 0, "dup");
        drop(held);
        let again = lock_store(&path);
        // SAFETY: closes the duplicate made above.
        unsafe { libc::close(copy) };
        assert!(again.is_ok(), "the dropped store still reads as in use: {:?}", again.err());
        drop(again);
        let mut lock_file = path.into_os_string();
        lock_file.push(".lock");
        let _ = fs::remove_file(lock_file);
    }
}

fn lock_file_of(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".lock");
    PathBuf::from(name)
}

/// Removes a second scan's copy, the temporary files a save of it cut short left behind, and its lock marker (last, so a removal cut short is taken up again).
/// The caller holds the copy's lock, or is the scan that made the copy.
fn remove_second_scan_files(copy: &Path) {
    let _ = fs::remove_file(copy);
    let dir = copy.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    if let (Some(name), Ok(entries)) = (copy.file_name().and_then(|n| n.to_str()), fs::read_dir(dir)) {
        let prefix = format!("{name}.");
        for e in entries.flatten() {
            // Exactly the name `Store::write` gives its temporary sibling: `<file>.<12 hex>.tmp`.
            let is_tmp = e.file_name().to_str().and_then(|f| f.strip_prefix(&prefix)?.strip_suffix(".tmp")).is_some_and(|r| r.len() == 12 && r.bytes().all(|b| b.is_ascii_hexdigit()));
            if is_tmp {
                let _ = fs::remove_file(e.path());
            }
        }
    }
    let _ = fs::remove_file(lock_file_of(copy));
}

/// The salt's bytes in a wallet file, after the magic, the version and the key-derivation cost. It is random for each wallet and no save changes it.
const SALT_AT: std::ops::Range<usize> = 17..33;

/// Whether the file at `copy` is a copy of the wallet file at `wallet`, whole or cut short: another wallet, or any other file, that happens to carry the
/// copy's name is not, and is never removed or overwritten.
fn is_second_copy_of(wallet: &Path, copy: &Path) -> bool {
    let head = |p: &Path| -> Option<Vec<u8>> {
        let mut out = Vec::new();
        fs::File::open(p).ok()?.take(SALT_AT.end as u64).read_to_end(&mut out).ok()?;
        Some(out)
    };
    let (Some(w), Some(c)) = (head(wallet), head(copy)) else { return false };
    if w.len() < SALT_AT.end {
        return false;
    }
    if c.len() < SALT_AT.end {
        return w.starts_with(&c);
    }
    c[..MAGIC.len()] == w[..MAGIC.len()] && c[SALT_AT] == w[SALT_AT]
}

/// **Story 21.22: a process killed during `scan --second-node` cannot remove its copy of the wallet file, so the next [`Store::open`] of the wallet does.**
/// A running scan holds the copy's own lock from before the copy exists until it ends: a copy whose lock cannot be taken is in use and is left alone.
fn remove_stale_second_scan(wallet: &Path) {
    let copy = wallet.with_extension(SECOND_SCAN_EXTENSION);
    if copy == wallet || (!copy.exists() && !lock_file_of(&copy).exists()) {
        return;
    }
    let Ok(held) = lock_store(&copy) else { return };
    if copy.exists() && !is_second_copy_of(wallet, &copy) {
        return;
    }
    remove_second_scan_files(&copy);
    drop(held);
}

/// The copy of a wallet file that `scan --second-node` scans the second node into. Dropping it removes the copy; a process killed before that leaves it to
/// the next [`Store::open`] of the wallet.
pub struct SecondScanCopy {
    path: PathBuf,
    lock: Option<StoreLock>,
}

impl SecondScanCopy {
    /// Opens the copy as a store, which takes over the copy's lock. Once.
    pub fn open(&mut self, passphrase: &str) -> Result<Store, StoreError> {
        let lock = self.lock.take().ok_or_else(|| StoreError::InUse(self.path.clone()))?;
        Store::open_locked(&self.path, passphrase, lock)
    }
}

impl Drop for SecondScanCopy {
    fn drop(&mut self) {
        remove_second_scan_files(&self.path);
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 || !s.is_ascii() {
        return None;
    }
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()).collect()
}

fn unhex32(s: &str) -> Result<Field, StoreError> {
    unhex(s)
        .and_then(|v| v.try_into().ok())
        .ok_or_else(|| StoreError::Unreadable("a stored field is malformed".into()))
}

fn derive_key(pass: &str, salt: &[u8; 16], kdf: Kdf) -> Result<Zeroizing<[u8; 32]>, StoreError> {
    let params = Params::new(kdf.m_kib, kdf.t, kdf.p, Some(32)).map_err(|e| StoreError::Unreadable(e.to_string()))?;
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(pass.as_bytes(), salt, &mut key[..])
        .map_err(|e| StoreError::Unreadable(e.to_string()))?;
    Ok(key)
}

impl Store {
    /// Writes a new store for `network`, whose keys `entropy` and `address` are (D-902). Refuses to overwrite one.
    pub fn create(
        path: &Path,
        passphrase: &str,
        kdf: Kdf,
        entropy: &[u8],
        network: Network,
        address: &Address,
        backup_confirmed: bool,
    ) -> Result<Store, StoreError> {
        let path = &resolve_path(path);
        if path.exists() {
            return Err(StoreError::Exists(path.to_path_buf()));
        }
        kdf.check()?;
        let lock = lock_store(path)?;
        let mut salt = [0u8; 16];
        rand::rngs::OsRng.fill_bytes(&mut salt);
        let key = derive_key(passphrase, &salt, kdf)?;
        let state = State {
            entropy: hex(entropy),
            pk: hex(&address.pk),
            pk_d: hex(&address.pk_d),
            network: Some(address_version(network)),
            backup_confirmed,
            last_scanned_height: 0,
            notes: Vec::new(),
            spent_nullifiers: BTreeSet::new(),
            block_hashes: BTreeMap::new(),
            default_city: None,
            max_payers: None,
            public_only_from: None,
            awards: Vec::new(),
            foundation_next: 0,
            tree: None,
            checked_tree: None,
            highest_checked: 0,
            superseded: BTreeSet::new(),
            dust: Vec::new(),
            without_path: BTreeSet::new(),
            spent_commitments: BTreeMap::new(),
            spent_heights: BTreeMap::new(),
            spends_unread_through: Some(0),
            payments_included: BTreeMap::new(),
            scanned_from: None,
            payments_superseded: BTreeMap::new(),
            sent: Vec::new(),
            pairs: PairRec::default(),
        };
        let s = Store::assemble(path, kdf, salt, key, state, lock, 0);
        s.write(true)?;
        Ok(s)
    }

    /// Opens a store. Read-only: a wrong passphrase leaves the file exactly as it was.
    pub fn open(path: &Path, passphrase: &str) -> Result<Store, StoreError> {
        let path = &resolve_path(path);
        // A file that is not there is refused before a lock file is made beside it.
        fs::metadata(path).map_err(|e| StoreError::Unreadable(e.to_string()))?;
        let lock = lock_store(path)?;
        let s = Store::open_locked(path, passphrase, lock)?;
        // Story 21.22: this process holds the wallet's lock and the passphrase was right: what a killed second-node scan left beside it goes.
        remove_stale_second_scan(path);
        Ok(s)
    }

    fn open_locked(path: &Path, passphrase: &str, lock: StoreLock) -> Result<Store, StoreError> {
        let bytes = fs::read(path).map_err(|e| StoreError::Unreadable(e.to_string()))?;
        if bytes.len() < HEADER_LEN + 16 || &bytes[..4] != MAGIC {
            return Err(StoreError::Unreadable("not an AGC wallet file".into()));
        }
        if bytes[4] < OLDEST_READABLE_VERSION || bytes[4] > VERSION {
            return Err(StoreError::Unreadable(format!("unknown file version {}", bytes[4])));
        }
        let u32_at = |o: usize| u32::from_le_bytes(bytes[o..o + 4].try_into().unwrap());
        let kdf = Kdf { m_kib: u32_at(5), t: u32_at(9), p: u32_at(13) };
        kdf.check()?;
        let salt: [u8; 16] = bytes[17..33].try_into().unwrap();
        let nonce = XNonce::from_slice(&bytes[33..57]);
        let key = derive_key(passphrase, &salt, kdf)?;
        let cipher = XChaCha20Poly1305::new(key.as_slice().into());
        let plain = cipher
            .decrypt(nonce, Payload { msg: &bytes[HEADER_LEN..], aad: &bytes[..HEADER_LEN] })
            .map_err(|_| StoreError::WrongPassphrase)?;
        let plain = Zeroizing::new(plain);
        let mut state: State =
            serde_json::from_slice(&plain).map_err(|e| StoreError::Unreadable(format!("state: {e}")))?;
        // Story 21.19: a file from before the wallet read spends has read none in any block it had scanned. Its firm marks stay as they are.
        state.spends_unread_through = Some(state.spends_unread_through.unwrap_or(state.last_scanned_height));
        Ok(Store::assemble(path, kdf, salt, key, state, lock, bytes.len() as u64))
    }

    #[allow(clippy::too_many_arguments)]
    fn assemble(path: &Path, kdf: Kdf, salt: [u8; 16], key: Zeroizing<[u8; 32]>, state: State, lock: StoreLock, file_len: u64) -> Store {
        Store {
            path: path.to_path_buf(),
            kdf,
            salt,
            key,
            state,
            _lock: lock,
            save_every: 1,
            unsaved_blocks: Default::default(),
            bytes_written: Default::default(),
            file_len: std::cell::Cell::new(file_len),
            notes_since_save: Default::default(),
            index: None,
        }
    }

    /// **Story 21.22:** copies the wallet file for a second node's scan. The copy's lock is taken BEFORE the copy exists and held until the copy is gone, so
    /// no other command takes a running scan's copy for one a killed process left. The caller has no scanned block waiting to be saved.
    pub fn second_scan_copy(&self) -> Result<SecondScanCopy, StoreError> {
        let copy = self.path.with_extension(SECOND_SCAN_EXTENSION);
        if copy == self.path {
            return Err(StoreError::NamedLikeTheSecondCopy);
        }
        let lock = lock_store(&copy)?;
        // Before anything that would remove it: a file under this name that is not this wallet's copy stays as it is.
        if copy.exists() && !is_second_copy_of(&self.path, &copy) {
            return Err(StoreError::SecondCopyNameTaken(copy));
        }
        let made = SecondScanCopy { path: copy, lock: Some(lock) };
        // Written beside the name and renamed over it: a copy made straight onto the name would write THROUGH a link there, and a link to the wallet itself
        // passes the check above, so the wallet would be emptied. The temporary name is one a clean-up removes.
        let mut rnd = [0u8; 6];
        rand::rngs::OsRng.fill_bytes(&mut rnd);
        let mut tmp = made.path.clone().into_os_string();
        tmp.push(format!(".{}.tmp", hex(&rnd)));
        let tmp = PathBuf::from(tmp);
        fs::copy(&self.path, &tmp)?;
        fs::rename(&tmp, &made.path)?;
        Ok(made)
    }

    fn save(&self) -> Result<(), StoreError> {
        self.write(false)?;
        self.unsaved_blocks.set(0);
        self.notes_since_save.set(0);
        Ok(())
    }

    /// Story 18.6: sets how many scanned blocks may pass between two saves (at least 1; above 1, a file too large for [`WRITE_PER_BLOCK_BOUND`] waits longer,
    /// Story 21.22).
    pub fn set_save_every(&mut self, blocks: u64) {
        self.save_every = blocks.max(1);
    }

    /// Story 18.6: writes the scanner's progress if any block is held only in memory. A scan calls it when it ends, success or failure.
    pub fn flush(&mut self) -> Result<(), StoreError> {
        if self.unsaved_blocks.get() > 0 {
            self.save()?;
        }
        Ok(())
    }

    /// Story 18.6: the bytes this `Store` has written to disk since it was opened (every save is the whole file).
    pub fn bytes_written(&self) -> u64 {
        self.bytes_written.get()
    }

    /// `exclusive`: the final name must not exist at the moment of publishing (hard link fails if it does), so a
    /// wallet created concurrently is never overwritten.
    fn write(&self, exclusive: bool) -> Result<(), StoreError> {
        let plain = Zeroizing::new(serde_json::to_vec(&self.state).expect("state serialises"));
        let mut nonce = [0u8; 24];
        rand::rngs::OsRng.fill_bytes(&mut nonce);
        let mut header = Vec::with_capacity(HEADER_LEN);
        header.extend_from_slice(MAGIC);
        header.push(VERSION);
        for v in [self.kdf.m_kib, self.kdf.t, self.kdf.p] {
            header.extend_from_slice(&v.to_le_bytes());
        }
        header.extend_from_slice(&self.salt);
        header.extend_from_slice(&nonce);
        let cipher = XChaCha20Poly1305::new(self.key.as_slice().into());
        let ct = cipher
            .encrypt(XNonce::from_slice(&nonce), Payload { msg: &plain, aad: &header })
            .expect("encryption cannot fail");
        header.extend_from_slice(&ct);
        self.bytes_written.set(self.bytes_written.get() + header.len() as u64);

        let mut tmp = self.path.clone().into_os_string();
        let mut rnd = [0u8; 6];
        rand::rngs::OsRng.fill_bytes(&mut rnd);
        tmp.push(format!(".{}.tmp", hex(&rnd)));
        let tmp = PathBuf::from(tmp);
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
        let mut f = opts.open(&tmp)?;
        // Any failure from here on removes the temporary file: it holds the encrypted seed.
        let r = f.write_all(&header).and_then(|_| f.sync_all());
        drop(f);
        let published = r.and_then(|_| if exclusive { fs::hard_link(&tmp, &self.path) } else { fs::rename(&tmp, &self.path) });
        let _ = fs::remove_file(&tmp);
        match published {
            Err(e) if exclusive && e.kind() == std::io::ErrorKind::AlreadyExists => Err(StoreError::Exists(self.path.clone())),
            Err(e) => Err(e.into()),
            // The new name is durable only once its directory entry is.
            Ok(()) => {
                self.file_len.set(header.len() as u64);
                self.sync_dir()
            },
        }
    }

    fn sync_dir(&self) -> Result<(), StoreError> {
        #[cfg(unix)]
        {
            let dir = match self.path.parent() {
                Some(d) if !d.as_os_str().is_empty() => d,
                _ => Path::new("."),
            };
            fs::File::open(dir)?.sync_all()?;
        }
        Ok(())
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The seed entropy, for a later story's signing. Never printed by the CLI.
    pub fn entropy(&self) -> Result<Zeroizing<Vec<u8>>, StoreError> {
        unhex(&self.state.entropy).map(Zeroizing::new).ok_or_else(|| StoreError::Unreadable("seed".into()))
    }

    /// **Story 22.14:** the key of the files beside the wallet (`seal::LocalKey`), derived from the seed entropy. Never stored, never printed.
    pub fn local_key(&self) -> Result<crate::seal::LocalKey, StoreError> {
        Ok(crate::seal::LocalKey::of_entropy(&self.entropy()?))
    }

    pub fn address(&self) -> Result<Address, StoreError> {
        Ok(Address { pk: unhex32(&self.state.pk)?, pk_d: unhex32(&self.state.pk_d)? })
    }

    /// **D-902:** the network this file is for. Every key of this wallet is derived for it. An error for a file that records none.
    pub fn network(&self) -> Result<Network, StoreError> {
        let v = self.state.network.ok_or(StoreError::NoNetwork)?;
        network_of_version(v).ok_or_else(|| StoreError::Unreadable("it names no network this wallet knows".into()))
    }

    /// **D-902: the file refuses any other network.** `asked` is what the command acts on (`--network`, or MainNet when none was given).
    pub fn require_network(&self, asked: Network) -> Result<(), StoreError> {
        let file = self.network()?;
        if file != asked {
            return Err(StoreError::WrongNetwork { file, asked });
        }
        Ok(())
    }

    pub fn backup_confirmed(&self) -> bool {
        self.state.backup_confirmed
    }

    pub fn set_backup_confirmed(&mut self) -> Result<(), StoreError> {
        self.state.backup_confirmed = true;
        self.save()
    }

    pub fn last_scanned_height(&self) -> u64 {
        self.state.last_scanned_height
    }

    pub fn set_last_scanned_height(&mut self, h: u64) -> Result<(), StoreError> {
        self.state.last_scanned_height = h;
        self.save()
    }

    /// Story 9.2: the first block scanned for public notes only, if any: the next scan by a source that serves encrypted outputs starts again from it.
    pub fn public_only_from(&self) -> Option<u64> {
        self.state.public_only_from
    }

    /// Story 9.2: records that the scan of block `height` and every block after it reads public notes only. The first such block is
    /// kept: an earlier mark is never moved up. Saved before the block is scanned, so a crash in between leaves a mark at a block not
    /// yet scanned, which costs the next whole scan nothing.
    pub fn mark_public_only_from(&mut self, height: u64) -> Result<(), StoreError> {
        if self.state.public_only_from.is_some() {
            return Ok(());
        }
        self.state.public_only_from = Some(height);
        if let Err(e) = self.save() {
            self.state.public_only_from = None;
            return Err(e);
        }
        Ok(())
    }

    /// The notes this wallet holds and counts. **Story 18.4 (DR-20): a note from a block the wallet's tree was not yet checked at is NOT counted.** With a
    /// note tree, the notes a scan stored above the last height at which the tree's root equalled a node's (a scan cut short, or one still running) are
    /// kept but not listed here, not balanced and not offered for a spend, until a later scan reaches the tip and the root agrees; a wrong root removes them.
    /// A store with no tree (blocks scanned from a source that serves none) lists every note, as before.
    /// **Story 21.22: nor is a note held without a path** ([`MAX_PATHED_NOTES`]): see [`Store::notes_without_path`].
    pub fn notes(&self) -> Result<Vec<Note>, StoreError> {
        self.state_notes(|n| self.is_checked(n) && !self.state.lacks_path(n))
    }

    /// Story 18.4: not above the last checked height of the tree, if there is a tree.
    fn is_checked(&self, n: &NoteRec) -> bool {
        self.state.tree.as_ref().map_or(true, |t| n.height <= t.verified_height())
    }

    /// **Story 21.22: the checked notes held with no path**, because [`MAX_PATHED_NOTES`] others have one. Kept whole, never deleted, not in [`Store::notes`].
    /// Those since spent may be among them; [`Store::unspent_without_path`] leaves them out.
    pub fn notes_without_path(&self) -> Result<Vec<Note>, StoreError> {
        self.state_notes(|n| self.is_checked(n) && self.state.lacks_path(n))
    }

    /// Story 21.22: [`Store::notes_without_path`] less those whose nullifier, under any of `sks` (the spend key and the award keys' secrets), is recorded as spent.
    pub fn unspent_without_path(&self, h: &mut crate::hash::Hasher, sks: &[Field]) -> Result<Vec<Note>, StoreError> {
        let mut out = Vec::new();
        for n in self.notes_without_path()? {
            if self.recorded_nullifier(h, &n, sks)?.is_none() {
                out.push(n);
            }
        }
        Ok(out)
    }

    /// Story 21.22: how many notes are held without a path, checked or not.
    pub fn without_path_count(&self) -> usize {
        if self.state.tree.is_some() {
            self.state.without_path.len()
        } else {
            0
        }
    }

    /// The note's nullifier under one of `sks` that is in the spent set, if one is.
    fn recorded_nullifier(&self, h: &mut crate::hash::Hasher, n: &Note, sks: &[Field]) -> Result<Option<String>, StoreError> {
        for sk in sks {
            let nf = hex(&n.nullifier(h, sk).map_err(|e| StoreError::Unreadable(format!("a nullifier could not be computed: {e}")))?);
            if self.state.spent_nullifiers.contains(&nf) {
                return Ok(Some(nf));
            }
        }
        Ok(None)
    }

    /// **Story 18.6 (DR-11): the dust this wallet holds, as `(count, total in base units)`**, apart from the balance. Never deleted, never counted as spendable.
    /// Story 21.19 (DW-1121): less the dust a scan saw spent (from another device, say), which is no longer the user's.
    pub fn dust_summary(&self) -> (usize, u128) {
        (self.unspent_dust().count(), self.unspent_dust().map(|n| u128::from(n.amount)).sum())
    }

    fn unspent_dust(&self) -> impl Iterator<Item = &NoteRec> {
        self.state.dust.iter().filter(|n| !self.state.known_spent(&n.commitment))
    }

    /// Story 18.6: the dust notes themselves (every one found, spent ones included: none is ever deleted), in the order found.
    pub fn dust_notes(&self) -> Result<Vec<Note>, StoreError> {
        self.state.dust.iter().map(Self::note_of).collect()
    }

    /// Story 18.6: how many held dust notes are worth at least `fee` now (the fee price moved since they were found). Such a note has no path in the tree;
    /// a rescan (`agc-wallet rescan`) finds it again, no longer dust, and gives it one by the rule of [`MAX_PATHED_NOTES`].
    pub fn dust_now_spendable(&self, fee: u64) -> usize {
        self.unspent_dust().filter(|n| n.amount >= fee).count()
    }

    /// Story 18.4: the notes stored above the last checked height, with the block each was found in (the ones [`Store::notes`] does not count yet), in height order.
    pub fn unchecked_notes(&self) -> Result<Vec<(u64, Note)>, StoreError> {
        let Some(v) = self.state.tree.as_ref().map(NoteTree::verified_height) else { return Ok(Vec::new()) };
        let mut out: Vec<(u64, Note)> = Vec::new();
        for r in self.state.notes.iter().filter(|n| n.height > v) {
            out.push((r.height, Self::note_of(r)?));
        }
        out.sort_by_key(|(h, _)| *h);
        Ok(out)
    }

    /// Story 18.4: the notes found in blocks above `above` that a checked tree now covers (height at most the last checked), with their blocks.
    pub fn checked_notes_above(&self, above: u64) -> Result<Vec<(u64, Note)>, StoreError> {
        let Some(v) = self.state.tree.as_ref().map(NoteTree::verified_height) else { return Ok(Vec::new()) };
        let mut out = Vec::new();
        for r in self.state.notes.iter().filter(|n| n.height > above && n.height <= v) {
            out.push((r.height, Self::note_of(r)?));
        }
        out.sort_by_key(|(h, _)| *h);
        Ok(out)
    }

    /// Story 21.19: every held note a scan must watch for a spend: all of them, checked or not, with a path or without, dust included, less those whose
    /// spend is recorded.
    pub(crate) fn notes_to_watch(&self) -> Result<Vec<Note>, StoreError> {
        self.state.notes.iter().chain(self.state.dust.iter()).filter(|n| !self.state.known_spent(&n.commitment)).map(Self::note_of).collect()
    }

    /// Story 21.19: what the record of `nullifier` as spent rests on, or `None` if it is not recorded.
    pub fn spend_mark(&self, nullifier: &Field) -> Option<SpendMark> {
        let key = hex(nullifier);
        match self.state.spent_heights.get(&key) {
            Some(h) => Some(SpendMark::At(*h)),
            None => self.state.spent_nullifiers.contains(&key).then_some(SpendMark::Firm),
        }
    }

    /// **Story 21.9 (D-835): what this wallet's own scan recorded of the payment `key` names**, or `None`: no record, which never means "not included"
    /// (a block read before the record existed, or before the payment's file was beside the wallet, was matched against nothing). An inclusion is
    /// answered before a "superseded", and a record the scan has checked before one it has not. `checked`: the block is at or below the last one whose
    /// note root a scan found equal to a node's; a store that keeps no tree checks none.
    pub fn payment_record(&self, key: &PaymentKey) -> Option<PaymentRecord> {
        let verified = self.tree_verified_height();
        let key = key.to_text();
        let read = |r: &PaymentRec, fact: Fact| -> Option<PaymentRecord> {
            Some(PaymentRecord {
                fact,
                height: r.height,
                block_hash: unhex32(&r.block_hash).ok()?,
                served_by: r.served_by.clone(),
                checked: verified.is_some_and(|v| r.height <= v),
            })
        };
        let included = self.state.payments_included.get(&key).and_then(|r| read(r, Fact::Included { first_leaf: r.first_leaf? }));
        let superseded = self.state.payments_superseded.get(&key).and_then(|r| read(r, Fact::Superseded));
        match (included, superseded) {
            (Some(i), Some(s)) => Some(if i.checked || !s.checked { i } else { s }),
            (i, s) => i.or(s),
        }
    }

    /// Story 21.19: the highest block this store holds whose spends it never read (0: none): see [`Store::rescan`].
    pub fn spends_unread_through(&self) -> u64 {
        self.state.spends_unread_through.unwrap_or(0)
    }

    fn note_of(n: &NoteRec) -> Result<Note, StoreError> {
        Ok(Note { pk: unhex32(&n.pk)?, amount: n.amount, r: unhex32(&n.r)?, stamp: n.stamp, commitment: unhex32(&n.commitment)?, leaf_index: n.leaf_index })
    }

    fn state_notes(&self, keep: impl Fn(&NoteRec) -> bool) -> Result<Vec<Note>, StoreError> {
        self.state
            .notes
            .iter()
            .filter(|n| keep(n))
            .map(|n| {
                Ok(Note {
                    pk: unhex32(&n.pk)?,
                    amount: n.amount,
                    r: unhex32(&n.r)?,
                    stamp: n.stamp,
                    commitment: unhex32(&n.commitment)?,
                    leaf_index: n.leaf_index,
                })
            })
            .collect()
    }

    /// Adds a note the caller has already checked (`Note::new` computes the commitment; Story 3.2's scan checks it
    /// against the chain). A commitment already held is refused (D-53: duplicates collapse, they do not multiply).
    ///
    /// **DW-176 (Story 9.2):** the caller states `height`, the block the note is in, and the note is recorded there, so a
    /// rollback below that block removes it and a rollback at or above it keeps it, exactly as for a note the scan found there (a
    /// note recorded at 0 survived every rollback, so a reorganised-away note stayed and was balanced and spent). Recording it at
    /// any other height is wrong both ways: below its block, a rollback that removes the block keeps the note (and a scan that
    /// re-finds it collapses the duplicate without moving it, `apply_scanned_block`); above it, a rollback that keeps the block
    /// removes the note and the rescan, which starts above the fork, never finds it again.
    pub fn add_note(&mut self, n: &Note, height: u64) -> Result<(), StoreError> {
        let c = hex(&n.commitment);
        if self.state.notes.iter().any(|x| x.commitment == c) {
            return Err(StoreError::DuplicateNote);
        }
        self.state.notes.push(NoteRec {
            pk: hex(&n.pk),
            amount: n.amount,
            r: hex(&n.r),
            stamp: n.stamp,
            commitment: c,
            leaf_index: n.leaf_index,
            height,
        });
        self.index = None;
        self.save()
    }

    /// **Story 21.21 (D-835, T5): the block a held note was found in**, as this wallet's own scan recorded it. `None`: no held note has this commitment. `Some(0)`: a
    /// note from before the wallet recorded the block (a file from before Story 3.2), which is never called arriving: nothing is made up for it.
    pub fn note_height(&self, commitment: &Field) -> Option<u64> {
        let c = hex(commitment);
        self.state.notes.iter().chain(self.state.dust.iter()).find(|n| n.commitment == c).map(|n| n.height)
    }

    /// Story 21.21: the node the last scan read from, if this file recorded one.
    pub fn scanned_from(&self) -> Option<&str> {
        self.state.scanned_from.as_deref()
    }

    /// **Story 21.21:** records the node a scan read its blocks from. Saves only when it changed; a name longer than [`MAX_SCANNED_FROM`] bytes is cut at a
    /// character boundary. A failed save puts the old value back, as the other setters do.
    pub fn set_scanned_from(&mut self, node: &str) -> Result<(), StoreError> {
        // After review: a node name with a control character (a newline, an escape) would be printed on `list`'s source line; they are dropped.
        let clean: String = node.chars().filter(|c| !c.is_control()).collect();
        let mut end = clean.len().min(MAX_SCANNED_FROM);
        while !clean.is_char_boundary(end) {
            end -= 1;
        }
        let new = Some(clean[..end].to_string()).filter(|s| !s.is_empty());
        if self.state.scanned_from == new {
            return Ok(());
        }
        let old = std::mem::replace(&mut self.state.scanned_from, new);
        if let Err(e) = self.save() {
            self.state.scanned_from = old;
            return Err(e);
        }
        Ok(())
    }

    /// The hash of a scanned block still inside the reorg window.
    pub fn block_hash(&self, height: u64) -> Option<Field> {
        self.state.block_hashes.get(&height).and_then(|h| unhex32(h).ok())
    }

    /// Heights with a stored hash, highest first.
    pub fn scanned_heights_desc(&self) -> Vec<u64> {
        self.state.block_hashes.keys().rev().copied().collect()
    }

    /// Commits ONE scanned block: its notes, its hash and the new `last_scanned_height`, in a single
    /// atomic save. A scanner killed before this returns has changed nothing; killed after, the block is done. That is
    /// the whole of the "no duplicate and no gap" guarantee. Only `last_scanned_height + 1` is accepted.
    /// (The Story 3.2 "griefed notes" list died with the old note format: under D-234 the commitment check is the
    /// authentication, so an output that does not open is Dropped and nothing is stored.)
    pub fn apply_scanned_block(
        &mut self,
        height: u64,
        hash: &Field,
        found: &[Note],
    ) -> Result<Applied, StoreError> {
        // A block applied without its leaves leaves the tree behind the chain: it is dropped (the next scan that has leaves starts again).
        self.apply_scanned_block_spending(height, hash, found, None, &[])
    }

    /// **Story 3.7: [`Store::apply_scanned_block`] with the block's leaves.** The same ONE atomic save also takes the block's leaf commitments
    /// (`leaves`, in leaf order, the first at tree index `first_index`) into the wallet's note tree and keeps a path for every NEW note the block holds. A
    /// leaf the tree takes at a held note's index must be that note's commitment, or the block is refused (nothing is stored). The tree's root is
    /// compared with a node's separately ([`Store::tree_root`], [`Store::mark_tree_verified`]).
    ///
    /// **Story 16.38 (D-824 section 1):** `genesis_leaf` is the network's first leaf, the leaf at index 0 that belongs to no block. A store with no tree yet
    /// (nothing scanned) starts its tree with it, so `first_index` of block 1 is 1; `None` starts an empty tree, as before. A tree that already exists
    /// is never re-seeded (it has the leaf, or was built without one by a source that has none).
    pub fn apply_scanned_block_with_tree(
        &mut self,
        hasher: &mut crate::hash::Hasher,
        height: u64,
        hash: &Field,
        found: &[Note],
        first_index: u64,
        leaves: &[Field],
        genesis_leaf: Option<&Field>,
    ) -> Result<Applied, StoreError> {
        self.apply_scanned_block_spending(height, hash, found, Some(TreeBlock { hasher, first_index, leaves, genesis_leaf }), &[])
    }

    /// **Story 21.19 (D-835): the one commit of a scanned block, with the notes its nullifiers show spent** (`spends`; the scanner passes only notes held
    /// from EARLIER blocks, since a payment spends against an earlier root). In the same atomic save as the block: each spend is recorded AT this height,
    /// so a rollback below it undoes it; and its note's path is freed before the block's new notes ask for one (DW-1270), kept in the tree's journal for
    /// that rollback. A firm mark (no height) stays firm; a "superseded" one the chain now shows becomes a mark at this height.
    pub fn apply_scanned_block_spending(
        &mut self,
        height: u64,
        hash: &Field,
        found: &[Note],
        with_tree: Option<TreeBlock<'_>>,
        spends: &[Spend],
    ) -> Result<Applied, StoreError> {
        self.apply_scanned_block_matching(height, hash, found, with_tree, spends, &[], "")
    }

    /// **Story 21.9: [`Store::apply_scanned_block_spending`] with what the block showed of the wallet's own payments** (`matches`, from
    /// [`crate::inclusion::PaymentWatch::match_block`] over the very leaves of `with_tree`), served by the node `served_by`. The records go in the same
    /// atomic save as the block. The FIRST block that showed a payment is the one kept, so a rollback below a later one cannot take back what an earlier
    /// block still shows. A block taken without its leaves records nothing: there was nothing to match.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_scanned_block_matching(
        &mut self,
        height: u64,
        hash: &Field,
        found: &[Note],
        with_tree: Option<TreeBlock<'_>>,
        spends: &[Spend],
        matches: &[Match],
        served_by: &str,
    ) -> Result<Applied, StoreError> {
        let expected = self.state.last_scanned_height + 1;
        if height != expected {
            return Err(StoreError::BlockOutOfOrder { expected, got: height });
        }
        // Story 21.22: nothing of the state is copied or walked per block. Everything that can refuse the block comes first and changes nothing; an early
        // return drops the index, which is then built again.
        let mut index = self.index.take().unwrap_or_else(|| HeldIndex::build(&self.state));
        let tree_mode = with_tree.is_some();
        let mut applied = Applied::default();
        let mut paths = Paths::default();
        let (mut new_notes, mut new_dust): (Vec<NoteRec>, Vec<NoteRec>) = (Vec::new(), Vec::new());
        // Story 18.6: a note worth less than one payment's fee is dust (the fee as it is NOW, from `fee_for_size`, never a second constant).
        let dust_below = crate::send::fee_for_size(crate::send::wire_size());
        // Story 21.19: spends first, so a path they free is free for this block's notes. Only the index changes here: the state takes the marks below,
        // once nothing can refuse the block.
        for s in spends {
            index.spend(&self.state, &mut paths, &hex(&s.commitment));
        }
        for n in found {
            let c = hex(&n.commitment);
            if index.commitments.contains_key(&c) {
                applied.duplicates.push(n.commitment);
                continue;
            }
            index.commitments.insert(c.clone(), (n.leaf_index, n.amount));
            let is_dust = n.amount < dust_below;
            if tree_mode && n.leaf_index.is_none() {
                return Err(StoreError::Tree { height, why: "a note found in this block has no leaf index".into() });
            }
            if let (Some(i), Some(TreeBlock { first_index: first, leaves, .. })) = (n.leaf_index, &with_tree) {
                // The leaf the tree is about to take at this note's index must BE this note's commitment.
                let at = i.checked_sub(*first).and_then(|o| usize::try_from(o).ok()).and_then(|o| leaves.get(o));
                if at != Some(&n.commitment) {
                    return Err(StoreError::Tree { height, why: format!("the leaf at index {i} is not the commitment of the note found there") });
                }
                // A dust note takes its leaf (the tree's root depends on every leaf) and keeps no path; a spent one keeps none either; the others ask for
                // one (Story 21.22: there are at most `MAX_PATHED_NOTES`).
                if !is_dust && !self.state.known_spent(&c) {
                    index.offer(&self.state, &mut paths, self.state.path_rank(&c, n.amount), i, &c);
                }
            }
            let rec = NoteRec { pk: hex(&n.pk), amount: n.amount, r: hex(&n.r), stamp: n.stamp, commitment: c, leaf_index: n.leaf_index, height };
            if is_dust {
                new_dust.push(rec);
            } else {
                new_notes.push(rec);
            }
            applied.added += 1;
            applied.added_commitments.push(n.commitment);
        }
        let tree = match with_tree {
            Some(TreeBlock { hasher, first_index, leaves, genesis_leaf }) => {
                // A copy (its size is bounded by the paths and the journal): the held tree stands until the whole block is in.
                let mut tree = match &self.state.tree {
                    Some(t) => t.clone(),
                    None if self.state.last_scanned_height == 0 => match genesis_leaf.map(|leaf| NoteTree::seeded(hasher, leaf)) {
                        Some(Ok(t)) => t,
                        Some(Err(e)) => return Err(StoreError::Tree { height, why: e.to_string() }),
                        None => NoteTree::new(),
                    },
                    None => return Err(StoreError::TreeMissing),
                };
                let track: Vec<u64> = paths.track.iter().copied().collect();
                tree.apply_block(hasher, height, first_index, leaves, &track).map_err(|e| StoreError::Tree { height, why: e.to_string() })?;
                for i in &paths.untrack {
                    tree.untrack(*i);
                }
                for i in &paths.spent {
                    tree.untrack_spent(height, *i);
                }
                if height > REORG_WINDOW {
                    tree.prune_undo_through(height - REORG_WINDOW);
                }
                Some(tree)
            },
            None => None,
        };
        let (notes_before, dust_before) = (self.state.notes.len(), self.state.dust.len());
        let added_records = (new_notes.len() + new_dust.len()) as u64;
        self.state.notes.append(&mut new_notes);
        self.state.dust.append(&mut new_dust);
        let parked: Vec<u64> = paths.park.into_iter().filter(|i| self.state.without_path.insert(*i)).collect();
        applied.without_path = parked.len();
        let recorded: Vec<Recorded> = spends.iter().map(|s| self.state.record_spend(height, s, &index)).collect();
        let old_tree = std::mem::replace(&mut self.state.tree, tree);
        let old_highest = self.state.highest_checked;
        if !tree_mode {
            self.state.highest_checked = 0;
        }
        self.state.block_hashes.insert(height, hex(hash));
        // Story 21.9: `(superseded, key)` of each record this block added, so a save that fails takes back exactly those.
        let mut added_records_of_payments: Vec<(bool, String)> = Vec::new();
        for m in matches.iter().filter(|_| tree_mode) {
            let (superseded, first_leaf) = match m.fact {
                Fact::Included { first_leaf } => (false, Some(first_leaf)),
                Fact::Superseded => (true, None),
            };
            let key = m.key.to_text();
            let map = if superseded { &mut self.state.payments_superseded } else { &mut self.state.payments_included };
            if let Entry::Vacant(e) = map.entry(key.clone()) {
                e.insert(PaymentRec { height, first_leaf, block_hash: hex(hash), served_by: served_by.to_string() });
                added_records_of_payments.push((superseded, key));
            }
        }
        // Story 21.10: the first block after a payment's anchor that adds a leaf, saved with the block. One comparison a payment kept; nothing is hashed.
        let mut moved: Vec<usize> = Vec::new();
        if let Some(leaves) = self.state.tree.as_ref().map(NoteTree::leaf_count) {
            for (i, r) in self.state.sent.iter_mut().enumerate() {
                if r.moved_by(height, leaves) {
                    r.moved_at = Some(height);
                    moved.push(i);
                }
            }
        }
        let mut forgotten_hashes = BTreeMap::new();
        if height > REORG_WINDOW {
            let kept = self.state.block_hashes.split_off(&(height - REORG_WINDOW + 1));
            forgotten_hashes = std::mem::replace(&mut self.state.block_hashes, kept);
        }
        self.state.last_scanned_height = height;
        // Story 18.6: the block is saved when K blocks are waiting (K = 1 for a direct caller). A crash before that loses scanning, never a spent mark.
        // Story 21.22: above K = 1, not before the blocks waiting also pay for the file at `WRITE_PER_BLOCK_BOUND` each, as large as it was last written
        // plus the records added since.
        let waiting = self.unsaved_blocks.get() + 1;
        let added = self.notes_since_save.get() + added_records;
        let size = self.file_len.get().saturating_add(added.saturating_mul(NOTE_RECORD_MAX_BYTES));
        if waiting >= self.save_every && (self.save_every == 1 || waiting.saturating_mul(WRITE_PER_BLOCK_BOUND) >= size) {
            if let Err(e) = self.save() {
                // Memory must not say what the disk does not.
                self.state.notes.truncate(notes_before);
                self.state.dust.truncate(dust_before);
                for r in recorded.into_iter().rev() {
                    self.state.unrecord_spend(r);
                }
                for i in &parked {
                    self.state.without_path.remove(i);
                }
                for (superseded, key) in &added_records_of_payments {
                    let map = if *superseded { &mut self.state.payments_superseded } else { &mut self.state.payments_included };
                    map.remove(key);
                }
                for i in &moved {
                    self.state.sent[*i].moved_at = None;
                }
                self.state.tree = old_tree;
                self.state.highest_checked = old_highest;
                self.state.block_hashes.remove(&height);
                self.state.block_hashes.append(&mut forgotten_hashes);
                self.state.last_scanned_height = height - 1;
                return Err(e);
            }
        } else {
            self.unsaved_blocks.set(waiting);
            self.notes_since_save.set(added);
        }
        // A block taken without its leaves dropped the tree, and the paths with it.
        if !tree_mode {
            index.pathed.clear();
            index.pathed_commitments.clear();
        }
        self.index = Some(index);
        Ok(applied)
    }

    /// Story 3.7: whether this store keeps a note tree.
    pub fn has_tree(&self) -> bool {
        self.state.tree.is_some()
    }

    /// Story 3.7: the height at which the tree's root was last found equal to a node's, if the store keeps a tree (0: never).
    pub fn tree_verified_height(&self) -> Option<u64> {
        self.state.tree.as_ref().map(NoteTree::verified_height)
    }

    /// **Story 21.2: the highest block this wallet has checked** (its tree's root found equal to a node's there), if the store keeps a tree (0: never). Unlike
    /// [`Store::tree_verified_height`] a rollback on a node's word does not lower it, so [`Store::rollback_within_cap`] measures every such rollback from the
    /// same place. `None` for a store with no tree: nothing was checked.
    pub fn highest_checked_height(&self) -> Option<u64> {
        self.state.tree.as_ref().map(|t| t.verified_height().max(self.state.highest_checked))
    }

    /// **Story 21.2 (DW-1059, DW-1213): whether the tree this store keeps demonstrably does not start from `genesis_leaf`**, the first leaf the caller's build has
    /// compiled in for its network: it starts from another one, or from none. A tree that cannot show its first leaf ([`FirstLeaf::Unknown`]) is not accused. A
    /// leaf that matches is recorded, in memory (the next save keeps it). Nothing is ever removed.
    pub fn tree_is_of_another_launch(&mut self, genesis_leaf: &Field) -> bool {
        let last = self.state.last_scanned_height;
        let Some(t) = self.state.tree.as_mut() else { return false };
        match t.first_leaf(last) {
            FirstLeaf::Unknown => false,
            FirstLeaf::Is(leaf) if leaf == *genesis_leaf => {
                t.record_first_leaf(genesis_leaf);
                if let Some(c) = self.state.checked_tree.as_mut() {
                    c.record_first_leaf(genesis_leaf);
                }
                false
            },
            FirstLeaf::Is(_) | FirstLeaf::Absent => true,
        }
    }

    /// **Story 28.9: whether the tree shows a first leaf, and it is another than `genesis_leaf`**: the file records a chain of another genesis. Narrower than
    /// [`Store::tree_is_of_another_launch`], which a scan uses and which also refuses a tree with no first leaf at all (no build that could meet a reset
    /// writes one). Changes nothing: for commands that only read the file.
    pub fn tree_starts_from_another_leaf(&self, genesis_leaf: &Field) -> bool {
        let last = self.state.last_scanned_height;
        matches!(self.state.tree.as_ref().map(|t| t.first_leaf(last)), Some(FirstLeaf::Is(leaf)) if leaf != *genesis_leaf)
    }

    /// Story 3.7: the saved size of the tree in bytes, and its journal's heights (what a rollback can still undo).
    pub fn tree_saved_size(&self) -> usize {
        self.state.tree.as_ref().map_or(0, NoteTree::saved_size)
    }

    /// Story 3.7: the root of the wallet's own tree as of the last scanned block. A store at height 0 holds the empty tree, whose root is `empty[40]`.
    /// `None` when blocks were scanned and no tree is kept.
    pub fn tree_root(&self, h: &mut crate::hash::Hasher) -> Result<Option<Field>, StoreError> {
        match &self.state.tree {
            Some(t) => t.root(h).map(Some).map_err(|e| StoreError::Unreadable(format!("the tree root could not be computed: {e}"))),
            None if self.state.last_scanned_height == 0 => Ok(Some(crate::tree::empty_root())),
            None => Ok(None),
        }
    }

    /// **Story 21.18: the root the tree would have with `leaves` appended as block `height`**, from the genesis leaf where the store holds no tree yet. On a
    /// copy: nothing in the store changes.
    pub fn tree_root_with(&self, h: &mut crate::hash::Hasher, height: u64, first_index: u64, leaves: &[Field], genesis_leaf: Option<&Field>) -> Result<Field, StoreError> {
        let bad = |why: String| StoreError::Tree { height, why };
        let mut tree = match &self.state.tree {
            Some(t) => t.clone(),
            None if self.state.last_scanned_height == 0 => match genesis_leaf {
                Some(leaf) => NoteTree::seeded(h, leaf).map_err(|e| bad(e.to_string()))?,
                None => NoteTree::new(),
            },
            None => return Err(StoreError::TreeMissing),
        };
        tree.apply_block(h, height, first_index, leaves, &[]).map_err(|e| bad(e.to_string()))?;
        tree.root(h).map_err(|e| bad(e.to_string()))
    }

    /// Story 3.7: records that the tree's root at the last scanned block was found equal to a node's. Saved. Without a tree this is an error: there
    /// is nothing that was checked.
    ///
    /// **Story 21.22:** only here is the total brought down to [`MAX_PATHED_NOTES`], the lowest losing their paths. Until a check passes, the notes above
    /// the last checked height have a pool of paths of their own, so blocks that are refused, rolled back or never checked take no checked note's path (the
    /// tree cannot give a dropped path back). A file from before the bound comes under it here too. Returns how many notes this left without a path.
    pub fn mark_tree_verified(&mut self) -> Result<usize, StoreError> {
        let last = self.state.last_scanned_height;
        let Some(t) = self.state.tree.as_ref() else {
            // The empty tree at height 0 has nothing to record.
            return if last == 0 { Ok(0) } else { Err(StoreError::TreeMissing) };
        };
        if t.verified_height() == last {
            return Ok(0);
        }
        let mut agreed = t.clone();
        agreed.set_verified_height(last);
        let tracked: BTreeSet<u64> = agreed.tracked_leaves().into_iter().collect();
        let mut ranked: Vec<(u64, Reverse<u64>, &str)> = self
            .state
            .notes
            .iter()
            .filter_map(|n| {
                let i = n.leaf_index.filter(|i| tracked.contains(i))?;
                Some((self.state.path_rank(&n.commitment, n.amount), Reverse(i), n.commitment.as_str()))
            })
            .collect();
        ranked.sort_unstable();
        let mut park = Vec::new();
        for (_, Reverse(leaf), commitment) in &ranked[..ranked.len().saturating_sub(MAX_PATHED_NOTES)] {
            agreed.untrack(*leaf);
            if !self.state.known_spent(commitment) {
                park.push(*leaf);
            }
        }
        let parked: Vec<u64> = park.into_iter().filter(|i| self.state.without_path.insert(*i)).collect();
        // Which notes are above the checked height changes: the index is built again at the next block.
        self.index = None;
        // Story 18.4 (DR-20): keep the checked tree itself, journal left out, so a wrong leaf later is undone to HERE and not to the genesis.
        let old_checked = self.state.checked_tree.replace(agreed.checkpoint());
        let old_tree = self.state.tree.replace(agreed);
        let old_highest = self.state.highest_checked;
        self.state.highest_checked = old_highest.max(last);
        if let Err(e) = self.save() {
            self.state.highest_checked = old_highest;
            self.state.checked_tree = old_checked;
            self.state.tree = old_tree;
            for i in &parked {
                self.state.without_path.remove(i);
            }
            return Err(e);
        }
        Ok(parked.len())
    }

    /// **Story 3.7: where the note at `leaf_index` sits in the wallet's own tree**, against the root of the tree as it is now, which a node confirmed at
    /// the last scanned block. Refused, never guessed, when the tree was not confirmed at that block or holds no path for the note.
    pub fn membership(&self, h: &mut crate::hash::Hasher, leaf_index: u64) -> Result<crate::send::Membership, StoreError> {
        let last = self.state.last_scanned_height;
        let t = self.state.tree.as_ref().ok_or(StoreError::TreeMissing)?;
        if last == 0 || t.verified_height() != last {
            return Err(StoreError::TreeUnchecked { last_scanned: last, verified: t.verified_height() });
        }
        match t.path(h, leaf_index) {
            Ok((root, path)) => Ok(crate::send::Membership { root, index: leaf_index, path }),
            Err(TreeError::NotTracked(_) | TreeError::NoSuchLeaf(_)) => Err(StoreError::NoPathForNote(leaf_index)),
            Err(e) => Err(StoreError::Unreadable(format!("the note tree is damaged: {e}"))),
        }
    }

    /// Story 3.7: stops keeping a path for every held note whose nullifier, under any of `sks` (the spend key, and the award keys' secrets), is recorded as
    /// spent. The tree is bounded by what the wallet HOLDS: a spent note's path is dead weight. Returns how many were dropped.
    ///
    /// **Story 21.22:** it also records which held notes are spent (`spent_commitments`), so a note found again takes no path from an unspent one. Call it
    /// before a [`Store::rescan`], which cannot compute a nullifier (`route::drop_spent_paths` does). A spent note is no longer one "held without a path".
    pub fn prune_spent_paths(&mut self, h: &mut crate::hash::Hasher, sks: &[Field]) -> Result<usize, StoreError> {
        let tracked: BTreeSet<u64> = self.state.tree.as_ref().map(|t| t.tracked_leaves().into_iter().collect()).unwrap_or_default();
        let mut dead = Vec::new();
        let mut recorded = Vec::new();
        let mut unmarked = Vec::new();
        for r in &self.state.notes {
            if !self.state.known_spent(&r.commitment) {
                let Some(nf) = self.recorded_nullifier(h, &Self::note_of(r)?, sks)? else { continue };
                recorded.push((r.commitment.clone(), nf));
            }
            if let Some(i) = r.leaf_index {
                if tracked.contains(&i) {
                    dead.push(i);
                }
                if self.state.without_path.contains(&i) {
                    unmarked.push(i);
                }
            }
        }
        if dead.is_empty() && recorded.is_empty() && unmarked.is_empty() {
            return Ok(0);
        }
        let snapshot = self.state.clone();
        if let Some(t) = self.state.tree.as_mut() {
            for i in &dead {
                t.untrack(*i);
            }
        }
        self.state.spent_commitments.extend(recorded);
        for i in &unmarked {
            self.state.without_path.remove(i);
        }
        self.index = None;
        if let Err(e) = self.save() {
            self.state = snapshot;
            return Err(e);
        }
        Ok(dead.len())
    }

    /// A reorg: forget everything found above `fork` and resume scanning at `fork + 1`. Returns how many notes were removed.
    /// One atomic save. This includes the public notes the by-`pk` pass found (coinbase, Foundation, release): they are stored
    /// with their block's height like any found note, so a rollback removes them and a rescan finds the new chain's.
    ///
    /// **Story 21.19 (D-835): a spend mark sits at the height of the block that showed the nullifier, and a rollback below that height undoes it** (this
    /// replaces DW-177's rule, under which marks were never touched because a node's deep "included" word made them). The note is unspent again, and the
    /// blocks scanned from `fork + 1` mark it again if they show it. Its path comes back from the tree's journal; where the tree left has none for it, it is
    /// held without one. A FIRM mark (a store from before this story; it has no height) is never removed here. A payment pending in the outbox keeps its
    /// notes from being offered whatever the marks say.
    ///
    /// **Story 21.2:** this one is not limited. A rollback to a fork or a root a node answered with goes through [`Store::rollback_within_cap`]. The scan's
    /// own rebuilds use this one (blocks read for public notes only, a store with no tree, a tree no node ever checked).
    ///
    /// **Story 3.7:** the note tree rolls back with the notes, to exactly what it was after block `fork`, from its journal. A rollback the journal cannot undo (a
    /// block above the fork older than the reorg window) resets to height 0, tree and notes, and the wallet scans again from genesis: the same rule as a fork
    /// deeper than the window. The scanner reads the height it ended at from [`Store::last_scanned_height`].
    pub fn rollback_to(&mut self, fork: u64) -> Result<usize, StoreError> {
        let snapshot = self.state.clone();
        let removed = self.rollback_in_memory(fork);
        if let Err(e) = self.save() {
            self.state = snapshot;
            return Err(e);
        }
        Ok(removed)
    }

    /// **Story 21.2 (D-835): [`Store::rollback_to`] on a node's word.** `Ok(None)`, with nothing changed and nothing written, when the wallet would END more than
    /// [`ROLLBACK_CAP`] blocks below [`Store::highest_checked_height`]. Judged on where the rollback ends, not on the fork asked for: a fork the journal cannot
    /// undo to ends lower (at the checked copy, or the genesis). A store with nothing checked (no tree, or a tree never checked) has no limit, and blocks above the
    /// checked height are not protected by it.
    pub fn rollback_within_cap(&mut self, fork: u64) -> Result<Option<usize>, StoreError> {
        let floor = self.highest_checked_height().unwrap_or(0).saturating_sub(ROLLBACK_CAP);
        let snapshot = self.state.clone();
        let removed = self.rollback_in_memory(fork);
        if self.state.last_scanned_height < floor {
            self.state = snapshot;
            return Ok(None);
        }
        if let Err(e) = self.save() {
            self.state = snapshot;
            return Err(e);
        }
        Ok(Some(removed))
    }

    /// [`Store::rollback_to`] without the save: the caller saves once (Story 18.4: `rescan` takes its marks back in the same save).
    fn rollback_in_memory(&mut self, fork: u64) -> usize {
        let before = self.state.notes.len();
        let dust_before = self.state.dust.len();
        let last = self.state.last_scanned_height;
        let highest = self.highest_checked_height().unwrap_or(0);
        let mut fork = fork;
        if fork < last {
            if let Some(t) = self.state.tree.as_mut() {
                let undone = fork != 0 && t.rollback_to(fork, last);
                // Story 21.2: a tree the journal took back to a checked height is a prefix of a checked tree. It replaces the checked copy (dropped below, being
                // above the fork), so a wrong leaf more than a journal's window later still goes back HERE and not to the genesis.
                if undone && t.verified_height() == fork {
                    self.state.checked_tree = Some(t.checkpoint());
                }
                if !undone {
                    // Story 18.4 (DR-20): the journal cannot undo this far. The tree as it was when a node last agreed with it can, if it is at or below
                    // the fork: the wallet goes back to THAT block (the last checked root), and only without one to the genesis.
                    match self.state.checked_tree.clone().filter(|c| fork != 0 && c.verified_height() > 0 && c.verified_height() <= fork) {
                        Some(c) => {
                            fork = c.verified_height();
                            self.state.tree = Some(c);
                        },
                        None => {
                            self.state.tree = None;
                            fork = 0;
                        },
                    }
                }
            }
        }
        // Story 21.19: the marks a scan made above where the rollback ends are undone (`fork` is that height now). A firm mark has none and stays.
        let undone: BTreeSet<String> = self.state.spent_heights.iter().filter(|(_, h)| **h > fork).map(|(nf, _)| nf.clone()).collect();
        for nf in &undone {
            self.state.spent_heights.remove(nf);
            self.state.spent_nullifiers.remove(nf);
        }
        // A checked copy above the height the wallet now stands at, or without a tree, describes a chain it no longer holds.
        if self.state.tree.is_none() || self.state.checked_tree.as_ref().is_some_and(|c| c.verified_height() > fork.min(last)) {
            self.state.checked_tree = None;
        }
        self.state.notes.retain(|n| n.height <= fork);
        self.state.dust.retain(|n| n.height <= fork);
        // Story 21.22: a note stays marked "without a path" only while it is held and the tree left has none for it (the checked copy may still hold the
        // path of a note that lost it after the copy was made). A path the journal cannot give back, a `rescan` can.
        let tracked: BTreeSet<u64> = self.state.tree.as_ref().map(|t| t.tracked_leaves().into_iter().collect()).unwrap_or_default();
        self.state.without_path = self.state.notes.iter().filter_map(|n| n.leaf_index).filter(|i| self.state.without_path.contains(i) && !tracked.contains(i)).collect();
        // Story 21.19: a note still HELD whose mark was just undone is unspent as far as the blocks left show: it ranks by its amount again, and where the
        // tree left holds no path for it, it is held without one (never counted with a path it does not have). A note the rollback REMOVED keeps its record,
        // so a rescan that finds it again hands the paths to the others first (DW-1270).
        let was_undone = |n: &&NoteRec| self.state.spent_commitments.get(&n.commitment).is_some_and(|nf| undone.contains(nf));
        // (Dust never has a path, so only the other notes can be left held without one.)
        let pathless: Vec<u64> = if self.state.tree.is_some() {
            self.state.notes.iter().filter(was_undone).filter_map(|n| n.leaf_index).filter(|i| !tracked.contains(i)).collect()
        } else {
            Vec::new()
        };
        let freed: Vec<String> = self.state.notes.iter().chain(self.state.dust.iter()).filter(was_undone).map(|n| n.commitment.clone()).collect();
        self.state.without_path.extend(pathless);
        for c in &freed {
            self.state.spent_commitments.remove(c);
        }
        self.index = None;
        // Story 21.9: a payment's record sits at its block, like a spend mark, and goes with it.
        self.state.payments_included.retain(|_, r| r.height <= fork);
        self.state.payments_superseded.retain(|_, r| r.height <= fork);
        self.state.block_hashes.retain(|h, _| *h <= fork);
        self.state.last_scanned_height = self.state.last_scanned_height.min(fork);
        // Story 21.10: the blocks above where the rollback ends are gone. A payment's `moved_at` above it goes with its block and is found again by the scan;
        // one built above it has lost the chain its root belonged to, for good: it is never released by the window.
        let ends_at = self.state.last_scanned_height;
        for r in &mut self.state.sent {
            if r.moved_at.is_some_and(|m| m > ends_at) {
                r.moved_at = None;
            }
            if r.anchor_height.is_some_and(|a| ends_at < a) {
                r.orphaned = true;
            }
        }
        // Story 21.19: what is left to read again will be read with its spends.
        self.state.spends_unread_through = self.state.spends_unread_through.map(|u| u.min(self.state.last_scanned_height));
        // Story 21.2: the highest checked height is kept across a rollback that stays within the cap of it. One that ends lower (only the wallet's own: a
        // `rescan`, a rebuild) starts again from what the tree it leaves was checked at.
        self.state.highest_checked = match &self.state.tree {
            Some(t) if self.state.last_scanned_height >= highest.saturating_sub(ROLLBACK_CAP) => highest,
            Some(t) => t.verified_height(),
            None => 0,
        };
        // Story 9.2: a rollback below the first public-only block removes every block that was scanned without encrypted outputs.
        if self.state.public_only_from.is_some_and(|f| f > fork) {
            self.state.public_only_from = None;
        }
        before - self.state.notes.len() + dust_before - self.state.dust.len()
    }

    /// Story 9.13: the award keys this wallet bound, `(C, pk_C)` in the order bound.
    pub fn awards(&self) -> Result<Vec<(Field, Field)>, StoreError> {
        self.state.awards.iter().map(|a| Ok((unhex32(&a.c)?, unhex32(&a.pk)?))).collect()
    }

    /// Story 9.13: just the bound `pk_C`s, for the scan's key set and for note selection.
    pub fn award_pks(&self) -> Result<Vec<Field>, StoreError> {
        self.state.awards.iter().map(|a| unhex32(&a.pk)).collect()
    }

    /// Story 9.13: the code `C` an award key was bound for, if `pk` is one of this wallet's award keys.
    pub fn award_c_for_pk(&self, pk: &Field) -> Result<Option<Field>, StoreError> {
        let want = hex(pk);
        self.state.awards.iter().find(|a| a.pk == want).map(|a| unhex32(&a.c)).transpose()
    }

    /// ⭐ **Story 22.12 (D-913 item iv, DW-2184): the ids ([`SentRecord::payment`]) of the payments to `own_pk` (this wallet's address: a sweep, or a send to oneself) built
    /// against the root the wallet's tree has NOW.** The tree is append-only, so a root is the tree's root at exactly the heights at which it holds the same number of leaves: the
    /// match is the leaf count. Two notes swept against one root would tie each other together, which hurts a miner most (many one-time notes), so the sweep builds one a root
    /// (`route::sweep_through_node_checked_removing`). Empty where the tree is not checked at the last scanned block (no anchor): that is the established behaviour of every anchor guard
    /// here (`record_sent`, `anchor_of`), and a sweep cannot be BUILT in that state either, since [`Store::membership`] serves a path only from a checked tree.
    pub fn payments_to_self_on_this_root(&self, own_pk: &Field) -> Vec<String> {
        let last = self.state.last_scanned_height;
        let Some(leaves) = self.state.tree.as_ref().filter(|t| last > 0 && t.verified_height() == last).map(NoteTree::leaf_count) else { return Vec::new() };
        let own = hex(own_pk);
        self.state.sent.iter().filter(|r| r.to_pk == own && r.anchor_leaves == Some(leaves) && !r.orphaned).map(|r| r.payment.clone()).collect()
    }

    /// ⭐ Story 22.12: the next Foundation payee index to hand out (the count handed out, or one past the highest a scan found).
    pub fn foundation_next(&self) -> u32 {
        self.state.foundation_next
    }

    /// ⭐ Story 22.12 (T6): hands out the next Foundation payee index and records `foundation_next + 1` in ONE atomic save; a failed save puts the counter back and hands out nothing.
    pub fn hand_out_foundation_index(&mut self) -> Result<u32, StoreError> {
        let index = self.state.foundation_next;
        let next = index.checked_add(1).ok_or_else(|| StoreError::Unreadable("the Foundation key counter is at its largest value".into()))?;
        self.state.foundation_next = next;
        if let Err(e) = self.save() {
            self.state.foundation_next = index;
            return Err(e);
        }
        Ok(index)
    }

    /// ⭐ Story 22.12: raises the counter to `next` if it is higher (a scan found a payee beyond it), so a hand-out never reuses a key already paid. Never lowers it. Saves only on a change.
    pub fn raise_foundation_next(&mut self, next: u32) -> Result<(), StoreError> {
        if next <= self.state.foundation_next {
            return Ok(());
        }
        let old = std::mem::replace(&mut self.state.foundation_next, next);
        if let Err(e) = self.save() {
            self.state.foundation_next = old;
            return Err(e);
        }
        Ok(())
    }

    /// Story 9.13 (D-141 2.5): records that this wallet bound `pk` for the award `c`. Idempotent for the same pair (returns `false`, saves
    /// nothing); a `c` already recorded with a DIFFERENT key, or a `pk` recorded for a different `c`, is refused (W-3: no key is shared).
    /// A failed save puts the list back as it was.
    pub fn record_award(&mut self, c: &Field, pk: &Field) -> Result<bool, StoreError> {
        let (c, pk) = (hex(c), hex(pk));
        if let Some(a) = self.state.awards.iter().find(|a| a.c == c || a.pk == pk) {
            if a.c == c && a.pk == pk {
                return Ok(false);
            }
            return Err(StoreError::AwardKeyConflict);
        }
        self.state.awards.push(AwardRec { c, pk });
        if let Err(e) = self.save() {
            self.state.awards.pop();
            return Err(e);
        }
        Ok(true)
    }

    /// **Story 21.26a (DW-863): records payments this wallet built**, in one save. A caller calls it BEFORE a payment's bytes can leave the machine
    /// (`route` calls it before the outbox file is written). A failed save puts the list back and is an error: the caller offers nothing.
    ///
    /// **Story 21.10:** it also records each payment's anchor, from THIS store's tree as it stands (never from the caller's record): the last scanned block
    /// and the tree's leaf count, only where that tree is checked at that block, which is the only state [`Store::membership`] builds a payment from. A tool
    /// that records later than it built records a later anchor, which only delays a release.
    pub fn record_sent(&mut self, records: &[SentRecord]) -> Result<(), StoreError> {
        let before = self.state.sent.len();
        let last = self.state.last_scanned_height;
        let leaves = self.state.tree.as_ref().filter(|t| last > 0 && t.verified_height() == last).map(NoteTree::leaf_count);
        let anchor_height = leaves.map(|_| last);
        self.state.sent.extend(records.iter().map(|r| SentRec {
            to_pk: hex(&r.paid.recipient.pk),
            to_pk_d: hex(&r.paid.recipient.pk_d),
            amount: r.paid.amount,
            rseed: hex(&r.paid.rseed),
            stamp: r.paid.stamp,
            commitment: hex(&r.commitment),
            change_commitment: hex(&r.change_commitment),
            payment: r.payment.clone(),
            network: address_version(r.network),
            anchor_height,
            anchor_leaves: leaves,
            moved_at: None,
            orphaned: false,
        }));
        if let Err(e) = self.save() {
            self.state.sent.truncate(before);
            return Err(e);
        }
        Ok(())
    }

    /// **Story 24.7b: records payments this wallet built, AND the payer that built them**, in one save: the counters a payment moved are on disk before its bytes
    /// can leave the machine, or neither is. (A pair counter that is not saved is a tag the next payment uses again.) A failed save puts both back.
    pub fn record_sent_with_payer(&mut self, records: &[SentRecord], payer: &Payer) -> Result<(), StoreError> {
        let before = std::mem::replace(&mut self.state.pairs.payer, payer.snapshot());
        if let Err(e) = self.record_sent(records) {
            self.state.pairs.payer = before;
            return Err(e);
        }
        Ok(())
    }

    /// **Story 24.7b: the payer this wallet file kept** (its pairs and counters; none for a file from before, or one that was restored from the seed), counting
    /// confirmations to the last block this wallet scanned.
    pub fn payer(&self) -> Result<Payer, StoreError> {
        let mut payer = Payer::from_snapshot(&self.state.pairs.payer).map_err(|e| StoreError::Unreadable(e.to_string()))?;
        payer.set_tip(self.state.last_scanned_height);
        Ok(payer)
    }

    /// **Story 24.7b: the payee this wallet file kept**, over `keys`, with this file's bound on idle pairs.
    pub fn payee(&self, keys: crate::pair::PairKeys) -> Result<Payee, StoreError> {
        let payee = Payee::from_snapshot(keys, &self.state.pairs.payee).map_err(|e| StoreError::Unreadable(e.to_string()))?;
        Ok(payee.with_max_idle(self.max_payers()))
    }

    /// How many people who paid once and not again a scan of this file keeps.
    pub fn max_payers(&self) -> usize {
        self.state.max_payers.unwrap_or(MAX_IDLE_PAIRS)
    }

    /// Sets that bound, for this and every later scan of the file. The command holds it to its range. A failed save changes nothing.
    pub fn set_max_payers(&mut self, max: usize) -> Result<(), StoreError> {
        let old = std::mem::replace(&mut self.state.max_payers, (max != MAX_IDLE_PAIRS).then_some(max));
        if let Err(e) = self.save() {
            self.state.max_payers = old;
            return Err(e);
        }
        Ok(())
    }

    /// ⭐ **Story 22.15: records an opening the sender handed over**, in one atomic save; the scan stores the note when it reads the block whose output has that
    /// commitment. `Ok(false)` if one for the commitment is already recorded (nothing changed). The caller has checked the opening against this wallet's key.
    /// A failed save puts the record back.
    pub fn import_opening(&mut self, rec: crate::pair_state::ImportRec) -> Result<bool, StoreError> {
        if self.state.pairs.payee.import_count() >= crate::pair_state::MAX_IMPORTS {
            return Err(StoreError::Unreadable("too many imported openings are recorded".into()));
        }
        let before = self.state.pairs.payee.clone();
        if !self.state.pairs.payee.add_import(rec) {
            return Ok(false);
        }
        if let Err(e) = self.save() {
            self.state.pairs.payee = before;
            return Err(e);
        }
        Ok(true)
    }

    /// Story 22.15: whether an opening for `commitment` is recorded.
    pub fn has_import(&self, commitment: &Field) -> bool {
        self.state.pairs.payee.has_import(commitment)
    }

    /// Whether any note record names `commitment`: counted or not, spent or not, dust included. `check-blocks` asks it of each payment it finds in a block.
    pub fn holds_note(&self, commitment: &Field) -> bool {
        let want = hex(commitment);
        self.state.notes.iter().chain(self.state.dust.iter()).any(|n| n.commitment == want)
    }

    /// Story 22.15: whether a note with this commitment is held (counted or not).
    pub fn holds_commitment(&self, commitment: &Field) -> bool {
        let want = hex(commitment);
        self.state.notes.iter().any(|n| n.commitment == want)
    }

    /// ⭐ Story 22.15: how many imported openings have no note in the store yet: pending, neither counted nor spent.
    pub fn pending_imports(&self) -> usize {
        self.state.pairs.payee.import_commitments().iter().filter(|c| !self.holds_commitment(c)).count()
    }

    /// How many pair keys this file keeps for paying (the payer's) and for being paid (the payee's). Counts only.
    pub fn pair_counts(&self) -> (usize, usize) {
        (self.state.pairs.payer.pair_count(), self.state.pairs.payee.pair_count())
    }

    /// **Story 24.7b: stages the pair state a scan holds, in memory.** The scan calls it BEFORE it applies the block that changed the state, so the save that
    /// writes the block (every K blocks, and when the scan ends) writes the state with it: a file never holds a block whose pairs it lacks. A state AHEAD of the
    /// block (the apply failed) is safe: a pair kept finds its handshake's own payment at counter 0 when the block is read again.
    pub fn stage_pair_state(&mut self, payer: Option<PayerSnapshot>, payee: Option<PayeeSnapshot>) {
        if let Some(p) = payer {
            self.state.pairs.payer = p;
        }
        if let Some(p) = payee {
            self.state.pairs.payee = p;
        }
    }

    /// Story 21.26a: the payments this wallet's file records as built, oldest first.
    pub fn sent_records(&self) -> Result<Vec<SentRecord>, StoreError> {
        self.state
            .sent
            .iter()
            .map(|r| {
                Ok(SentRecord {
                    paid: Paid {
                        recipient: Address { pk: unhex32(&r.to_pk)?, pk_d: unhex32(&r.to_pk_d)? },
                        amount: r.amount,
                        rseed: unhex32(&r.rseed)?,
                        stamp: r.stamp,
                    },
                    commitment: unhex32(&r.commitment)?,
                    change_commitment: unhex32(&r.change_commitment)?,
                    payment: r.payment.clone(),
                    network: network_of_version(r.network).ok_or_else(|| StoreError::Unreadable("a record of a payment names no network".into()))?,
                    anchor_height: r.anchor_height,
                    anchor_leaves: r.anchor_leaves,
                })
            })
            .collect()
    }

    /// **Story 21.10: the anchor of the payment named `payment`** ([`SentRecord::payment`], the hash of its bytes). `None` where it has no record, or a
    /// record of it has no anchor. Where more than one record carries the name, the answer is the one that releases LAST: orphaned if any is, still current
    /// if any has not moved, else the latest move.
    pub fn anchor_of(&self, payment: &str) -> Option<Anchor> {
        let mut out: Option<Anchor> = None;
        for r in self.state.sent.iter().filter(|r| r.payment == payment) {
            let this = Anchor { height: r.anchor_height?, leaves: r.anchor_leaves?, moved_at: r.moved_at, orphaned: r.orphaned };
            out = Some(match out {
                None => this,
                Some(held) => Anchor {
                    height: held.height.max(this.height),
                    leaves: held.leaves.max(this.leaves),
                    moved_at: held.moved_at.zip(this.moved_at).map(|(a, b)| a.max(b)),
                    orphaned: held.orphaned || this.orphaned,
                },
            });
        }
        out
    }

    /// The wallet-level default city (Story 3.5, D-49), or none if the user has not chosen one.
    pub fn default_city(&self) -> Option<u32> {
        self.state.default_city
    }

    /// Sets the default city. Free, local, revisable at any time; bound-checked (H-3), and a refusal changes nothing.
    pub fn set_default_city(&mut self, city: u32) -> Result<(), StoreError> {
        crate::city::check_index(city).map_err(|_| StoreError::CityNotOnRoster(city))?;
        let old = self.state.default_city.replace(city);
        if let Err(e) = self.save() {
            self.state.default_city = old;
            return Err(e);
        }
        Ok(())
    }

    /// The notes this wallet can still spend: the held notes whose nullifier (under `sk`, the spend key) is not recorded as spent.
    /// Story 9.2: what a balance and a note selection should read. A recorded spend is a mark at the height of the block that showed it (Story 21.19), or a
    /// firm one from a store before that story.
    pub fn unspent_notes(&self, h: &mut crate::hash::Hasher, sk: &Field) -> Result<Vec<Note>, StoreError> {
        let mut out = Vec::new();
        for n in self.notes()? {
            let nf = n.nullifier(h, sk).map_err(|e| StoreError::Unreadable(format!("a nullifier could not be computed: {e}")))?;
            if !self.state.spent_nullifiers.contains(&hex(&nf)) {
                out.push(n);
            }
        }
        Ok(out)
    }

    pub fn spent_nullifiers(&self) -> &BTreeSet<String> {
        &self.state.spent_nullifiers
    }

    /// Records `nullifier` as spent with a FIRM mark, one with no height that no rollback or rescan undoes. DW-234: if the save fails, the in-memory state
    /// is put back exactly as it was, so a failed `mark_spent` leaves neither the file nor this `Store` claiming a spend that was never written down (a
    /// retry then really retries, and a note is not hidden from selection by a spend the disk does not hold).
    ///
    /// ⛔ **Story 21.19 (D-835): no command of `agc-wallet` calls this, or [`Store::mark_superseded`], any more** (the load tool `agc_load` still calls this one). A spend is learned from the chain the wallet scanned
    /// ([`Store::apply_scanned_block_spending`]), at a height. These two write what a store from before that story holds, which such a store keeps.
    pub fn mark_spent(&mut self, nullifier: &Field) -> Result<(), StoreError> {
        let key = hex(nullifier);
        let newly = self.state.spent_nullifiers.insert(key.clone());
        // An "included" answer makes a "superseded" mark firm: it is no longer one `rescan` clears.
        let was_superseded = self.state.superseded.remove(&key);
        let was_at = self.state.spent_heights.remove(&key);
        if let Err(e) = self.save() {
            if let Some(h) = was_at {
                self.state.spent_heights.insert(key.clone(), h);
            }
            if newly {
                self.state.spent_nullifiers.remove(&key);
            }
            if was_superseded {
                self.state.superseded.insert(key);
            }
            return Err(e);
        }
        Ok(())
    }

    /// **Story 18.4 (DR-19): records `nullifier` as spent on a node's word that a DIFFERENT payment of the note was mined.** The note is not counted from here
    /// on (it is in the spent set), but the mark is kept apart so [`Store::rescan`] can clear it: it rests on a node's claim, and a lie must not cost the
    /// note for good. A nullifier already recorded as spent firmly (an "included" answer) is left as it is. A failed save puts both sets back.
    pub fn mark_superseded(&mut self, nullifier: &Field) -> Result<(), StoreError> {
        let key = hex(nullifier);
        if self.state.spent_nullifiers.contains(&key) {
            return Ok(());
        }
        self.state.spent_nullifiers.insert(key.clone());
        self.state.superseded.insert(key.clone());
        if let Err(e) = self.save() {
            self.state.spent_nullifiers.remove(&key);
            self.state.superseded.remove(&key);
            return Err(e);
        }
        Ok(())
    }

    /// The nullifiers recorded as spent only on a node's "superseded" word.
    pub fn superseded_nullifiers(&self) -> &BTreeSet<String> {
        &self.state.superseded
    }

    /// **Story 18.4: `rescan`.** Rebuilds the wallet's view of the chain from the next scan: every block from `from` up (`0` or `1`: all of them) is forgotten,
    /// with its notes, the tree above it and (Story 21.19) the spend marks those blocks showed, which the next scan learns again; and every "superseded" mark
    /// is cleared (DR-19). Kept, always: the seed, the award keys, the default city and the FIRM spent marks of a store from before Story 21.19 (a note
    /// re-found is still spent). The outbox and the archive are files beside the wallet
    /// and are not touched here. A start the note tree's journal cannot undo, and no checked copy of it reaches, is the genesis. Returns what was dropped.
    pub fn rescan(&mut self, from: u64) -> Result<Rescanned, StoreError> {
        // ONE save: the rollback and the marks' removal land together or not at all.
        let snapshot = self.state.clone();
        let notes_removed = self.rollback_in_memory(from.saturating_sub(1));
        // Story 21.2: `rescan` is the user's own word, the one thing that goes further than the cap: the limit starts again from what is left.
        self.state.highest_checked = self.state.tree.as_ref().map_or(0, NoteTree::verified_height);
        let cleared: Vec<String> = self.state.superseded.iter().cloned().collect();
        for k in &cleared {
            self.state.spent_nullifiers.remove(k);
        }
        self.state.superseded.clear();
        // Story 21.22: a note BELOW `from` whose mark was just cleared is not found again. Its path went when it was marked, so it is held without one.
        if let Some(t) = &self.state.tree {
            let tracked: BTreeSet<u64> = t.tracked_leaves().into_iter().collect();
            let back: Vec<u64> = self
                .state
                .notes
                .iter()
                .filter(|n| self.state.spent_commitments.get(&n.commitment).is_some_and(|nf| cleared.contains(nf)))
                .filter_map(|n| n.leaf_index)
                .filter(|i| !tracked.contains(i))
                .collect();
            self.state.without_path.extend(back);
        }
        // Read from the start again, what was forgotten is counted afresh: the old count would name payers this scan may keep.
        if self.state.last_scanned_height == 0 {
            self.state.pairs.payee.clear_forgotten();
        }
        if let Err(e) = self.save() {
            self.state = snapshot;
            return Err(e);
        }
        Ok(Rescanned { notes_removed, superseded_cleared: cleared.len(), from: self.state.last_scanned_height.saturating_add(1) })
    }
}

#[cfg(test)]
mod bound_tests {
    use super::*;
    use crate::hash::{from_u64, Hasher};

    /// Story 21.22: the two sizes the bound's arithmetic rests on hold for the longest record and the longest path the file can hold (a leaf index below 2^40,
    /// a height below 10^10).
    #[test]
    fn story_21_22_the_stated_sizes_hold_for_the_largest_record_and_path() {
        let long = "f".repeat(64);
        let leaf = (1u64 << 40) - 1;
        let rec = NoteRec { pk: long.clone(), amount: u64::MAX, r: long.clone(), stamp: u32::MAX, commitment: long.clone(), leaf_index: Some(leaf), height: 9_999_999_999 };
        let rec_len = serde_json::to_vec(&rec).unwrap().len() as u64 + 1;
        let mark_len = leaf.to_string().len() as u64 + 1;
        assert!(rec_len + mark_len <= NOTE_RECORD_MAX_BYTES, "a record is {rec_len} B and its mark {mark_len} B");
        let sib = serde_json::json!({ "v": long, "h": 9_999_999_999u64 });
        let tree = |tracked: serde_json::Value| -> NoteTree {
            serde_json::from_value(serde_json::json!({ "count": 0, "frontier": vec![serde_json::Value::Null; 40], "tracked": tracked, "undo": {}, "verified": 0 })).unwrap()
        };
        let none = tree(serde_json::json!({})).saved_size();
        let one = tree(serde_json::json!({ leaf.to_string(): vec![sib; 40] })).saved_size();
        assert!(((one - none) as u64 + 1) <= PATH_MAX_BYTES, "a path is {} B", one - none);
    }

    /// Story 21.26a: the stated size holds for the largest record the file can hold.
    #[test]
    fn story_21_26a_the_stated_size_holds_for_the_largest_record() {
        let long = "f".repeat(64);
        let rec = SentRec {
            to_pk: long.clone(),
            to_pk_d: long.clone(),
            amount: u64::MAX,
            rseed: long.clone(),
            stamp: u32::MAX,
            commitment: long.clone(),
            change_commitment: long,
            payment: "f".repeat(16),
            network: u8::MAX,
            anchor_height: Some(u64::MAX),
            anchor_leaves: Some(u64::MAX),
            moved_at: Some(u64::MAX),
            orphaned: true,
        };
        let len = serde_json::to_vec(&rec).unwrap().len() as u64 + 1;
        assert!(len <= SENT_RECORD_MAX_BYTES, "a record is {len} B");
    }

    /// Story 21.26a (I/O row R7): a file written before the record existed opens, with no record: none is made up for its past payments. The control is the
    /// same file with the field, whose record reads back after it is opened again.
    #[test]
    fn story_21_26a_a_store_from_before_this_story_opens_with_no_record() {
        let path = std::env::temp_dir().join(format!("agc-wallet-21-26a-old-{}", std::process::id()));
        let _ = fs::remove_file(&path);
        let address = Address { pk: [1u8; 32], pk_d: [2u8; 32] };
        let mut s = Store::create(&path, "pw", Kdf::TESTING, &[7u8; 32], Network::TestNet, &address, true).unwrap();
        let paid = Paid { recipient: address, amount: 5, rseed: [6; 32], stamp: 4 };
        let record = SentRecord::new(&paid, [8; 32], [9; 32], b"any bytes", Network::TestNet);
        s.record_sent(std::slice::from_ref(&record)).unwrap();
        drop(s);
        let mut s = Store::open(&path, "pw").unwrap();
        assert_eq!(s.sent_records().unwrap(), vec![record], "control: a record reads back from the file");
        // The old file has no such field.
        let mut json = serde_json::to_value(&s.state).unwrap();
        assert!(json.as_object_mut().unwrap().remove("sent").is_some());
        s.state = serde_json::from_value(json).unwrap();
        s.save().unwrap();
        drop(s);
        let s = Store::open(&path, "pw").expect("an old store opens");
        assert!(s.sent_records().unwrap().is_empty());
        drop(s);
        let _ = fs::remove_file(lock_file_of(&path));
        let _ = fs::remove_file(&path);
    }

    /// Story 21.10: a record written before the anchor existed (the file has none of the four fields) opens with no anchor, so the window never releases it;
    /// the control is the same store's record with its anchor. A record with no anchor takes none of the four fields in the file, and the largest anchored
    /// one fits the stated size.
    #[test]
    fn story_21_10_a_store_from_before_this_story_opens_with_no_anchor_and_the_record_fits_its_stated_size() {
        let mut h = Hasher::new().unwrap();
        let path = std::env::temp_dir().join(format!("agc-wallet-21-10-old-{}", std::process::id()));
        let _ = fs::remove_file(&path);
        let address = Address { pk: [1u8; 32], pk_d: [2u8; 32] };
        let mut s = Store::create(&path, "pw", Kdf::TESTING, &[7u8; 32], Network::TestNet, &address, true).unwrap();
        s.apply_scanned_block_with_tree(&mut h, 1, &[9; 32], &[], 0, &[from_u64(1), from_u64(2)], None).unwrap();
        let paid = Paid { recipient: address, amount: 5, rseed: [6; 32], stamp: 4 };
        let mut record = SentRecord::new(&paid, [8; 32], [9; 32], b"any bytes", Network::TestNet);
        // The tree is not checked at this block, so no payment could have been built from it: no anchor, whatever the caller's record says.
        (record.anchor_height, record.anchor_leaves) = (Some(1), Some(1));
        s.record_sent(std::slice::from_ref(&record)).unwrap();
        assert_eq!(s.anchor_of(&record.payment), None);
        s.state.sent.clear();
        s.mark_tree_verified().unwrap();
        s.record_sent(std::slice::from_ref(&record)).unwrap();
        assert_eq!(s.anchor_of(&record.payment), Some(Anchor { height: 1, leaves: 2, moved_at: None, orphaned: false }), "control: stamped from the store");
        let mut json = serde_json::to_value(&s.state).unwrap();
        let old = json["sent"][0].as_object_mut().unwrap();
        assert!(old.remove("anchor_height").is_some() && old.remove("anchor_leaves").is_some());
        assert!(!old.contains_key("moved_at") && !old.contains_key("orphaned"), "unset fields take no room");
        s.state = serde_json::from_value(json).unwrap();
        s.save().unwrap();
        drop(s);
        let s = Store::open(&path, "pw").expect("an old store opens");
        assert_eq!(s.anchor_of(&record.payment), None);
        assert_eq!(s.sent_records().unwrap().len(), 1);
        let largest = SentRec { anchor_height: Some(u64::MAX), anchor_leaves: Some(u64::MAX), moved_at: Some(u64::MAX), orphaned: true, ..s.state.sent[0].clone() };
        let grown = serde_json::to_vec(&largest).unwrap().len() as u64 - serde_json::to_vec(&s.state.sent[0]).unwrap().len() as u64;
        assert!(512 + grown <= SENT_RECORD_MAX_BYTES, "the anchor adds {grown} B to a record of at most 512 B before it");
        drop(s);
        let _ = fs::remove_file(lock_file_of(&path));
        let _ = fs::remove_file(&path);
    }

    /// Story 21.10: the first block that adds a leaf after a payment's anchor, whose save fails, leaves the anchor unmoved: a `moved_at` kept in memory for
    /// a block the store never kept could start the window early. The control is the same block saved.
    #[test]
    fn story_21_10_a_failed_block_save_leaves_the_anchor_unmoved() {
        use std::os::unix::fs::PermissionsExt;
        let mut h = Hasher::new().unwrap();
        let dir = std::env::temp_dir().join(format!("agc-wallet-21-10-failed-save-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let address = Address { pk: [1u8; 32], pk_d: [2u8; 32] };
        let mut s = Store::create(&dir.join("w.agcw"), "pw", Kdf::TESTING, &[7u8; 32], Network::TestNet, &address, true).unwrap();
        s.apply_scanned_block_with_tree(&mut h, 1, &[9; 32], &[], 0, &[from_u64(1)], None).unwrap();
        s.mark_tree_verified().unwrap();
        let paid = Paid { recipient: address, amount: 5, rseed: [6; 32], stamp: 4 };
        let record = SentRecord::new(&paid, [8; 32], [9; 32], b"any bytes", Network::TestNet);
        s.record_sent(std::slice::from_ref(&record)).unwrap();
        s.set_save_every(1);
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();
        if fs::write(dir.join("probe"), b"").is_ok() {
            // Running with privileges that ignore the mode: the failure cannot be staged here.
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
            let _ = fs::remove_dir_all(&dir);
            return;
        }
        let failed = s.apply_scanned_block_with_tree(&mut h, 2, &[10; 32], &[], 1, &[from_u64(2)], None);
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(failed.is_err());
        assert_eq!(s.anchor_of(&record.payment).and_then(|a| a.moved_at), None);
        s.apply_scanned_block_with_tree(&mut h, 2, &[10; 32], &[], 1, &[from_u64(2)], None).unwrap();
        assert_eq!(s.anchor_of(&record.payment).and_then(|a| a.moved_at), Some(2), "control: saved, it moves");
        drop(s);
        let _ = fs::remove_dir_all(&dir);
    }

    /// Story 21.10: where two records carry one payment's name, the anchor is the one that releases LAST: unmoved if either is, else the later move, and
    /// orphaned if either is.
    #[test]
    fn story_21_10_two_records_of_one_payment_release_by_the_later_one() {
        let mut h = Hasher::new().unwrap();
        let path = std::env::temp_dir().join(format!("agc-wallet-21-10-two-records-{}", std::process::id()));
        let _ = fs::remove_file(&path);
        let address = Address { pk: [1u8; 32], pk_d: [2u8; 32] };
        let mut s = Store::create(&path, "pw", Kdf::TESTING, &[7u8; 32], Network::TestNet, &address, true).unwrap();
        let paid = Paid { recipient: address, amount: 5, rseed: [6; 32], stamp: 4 };
        let record = SentRecord::new(&paid, [8; 32], [9; 32], b"any bytes", Network::TestNet);
        for (height, first_index) in [(1u64, 0u64), (2, 1)] {
            s.apply_scanned_block_with_tree(&mut h, height, &[9; 32], &[], first_index, &[from_u64(height)], None).unwrap();
            s.mark_tree_verified().unwrap();
            s.record_sent(std::slice::from_ref(&record)).unwrap();
        }
        // The first record has moved (block 2); the second, built at block 2, has not.
        assert_eq!(s.anchor_of(&record.payment), Some(Anchor { height: 2, leaves: 2, moved_at: None, orphaned: false }));
        s.apply_scanned_block_with_tree(&mut h, 3, &[9; 32], &[], 2, &[from_u64(3)], None).unwrap();
        assert_eq!(s.anchor_of(&record.payment).and_then(|a| a.moved_at), Some(3));
        s.state.sent[0].orphaned = true;
        assert!(s.anchor_of(&record.payment).is_some_and(|a| a.orphaned));
        drop(s);
        let _ = fs::remove_file(lock_file_of(&path));
        let _ = fs::remove_file(&path);
    }

    /// Story 21.22: between two root checks a larger note's path replaces a smaller unchecked one's IN THE TREE, not only in the marks, so a scan that is
    /// catching up never keeps more than the bound's paths for the blocks it has not checked. Read before any check, which would trim the tree anyway.
    #[test]
    fn story_21_22_a_path_taken_from_an_unchecked_note_leaves_the_tree_at_once() {
        let mut h = Hasher::new().unwrap();
        let path = std::env::temp_dir().join(format!("agc-wallet-21-22-untrack-{}", std::process::id()));
        let _ = fs::remove_file(&path);
        let address = Address { pk: [1u8; 32], pk_d: [2u8; 32] };
        let mut s = Store::create(&path, "pw", Kdf::TESTING, &[7u8; 32], Network::TestNet, &address, true).unwrap();
        s.set_save_every(u64::MAX);
        let blocks = MAX_PATHED_NOTES as u64 + 8;
        // One note a block, each worth more than the one before.
        for i in 0..blocks {
            let c = from_u64(10_000 + i);
            let note = Note { pk: [1; 32], amount: 2_000_000 + i, r: [3; 32], stamp: 0, commitment: c, leaf_index: Some(i) };
            s.apply_scanned_block_with_tree(&mut h, i + 1, &[9; 32], &[note], i, &[c], None).unwrap();
        }
        assert_eq!(s.state.tree.as_ref().unwrap().tracked_leaves(), (8..blocks).collect::<Vec<_>>());
        assert_eq!(s.without_path_count(), 8, "the eight smallest are held without a path");
        drop(s);
        let _ = fs::remove_file(lock_file_of(&path));
        let _ = fs::remove_file(&path);
    }

    /// Story 21.22 (I/O row B4): a file written before the bound, with more paths than it allows and neither of the new fields, opens with every note, and its
    /// next block that passes the root check brings the paths down to the bound, the smallest losing theirs. No note leaves the store.
    #[test]
    fn story_21_22_a_store_from_before_the_bound_opens_and_comes_under_it_at_its_next_block() {
        let mut h = Hasher::new().unwrap();
        let over = MAX_PATHED_NOTES + 40;
        let path = std::env::temp_dir().join(format!("agc-wallet-21-22-old-{}", std::process::id()));
        let _ = fs::remove_file(&path);
        let address = Address { pk: [1u8; 32], pk_d: [2u8; 32] };
        let mut s = Store::create(&path, "pw", Kdf::TESTING, &[7u8; 32], Network::TestNet, &address, true).unwrap();
        let leaves: Vec<Field> = (0..over as u64).map(|i| from_u64(10_000 + i)).collect();
        let mut tree = NoteTree::new();
        tree.apply_block(&mut h, 1, 0, &leaves, &(0..over as u64).collect::<Vec<_>>()).unwrap();
        tree.set_verified_height(1);
        s.state.notes = leaves
            .iter()
            .enumerate()
            .map(|(i, c)| NoteRec { pk: hex(&[1; 32]), amount: 1_000_000 + i as u64, r: hex(&[3; 32]), stamp: 0, commitment: hex(c), leaf_index: Some(i as u64), height: 1 })
            .collect();
        s.state.tree = Some(tree);
        s.state.block_hashes.insert(1, hex(&[9; 32]));
        s.state.last_scanned_height = 1;
        // The old file has neither field.
        let mut json = serde_json::to_value(&s.state).unwrap();
        assert!(json.as_object_mut().unwrap().remove("without_path").is_some() && json.as_object_mut().unwrap().remove("spent_commitments").is_some());
        s.state = serde_json::from_value(json).unwrap();
        s.save().unwrap();
        drop(s);
        let mut s = Store::open(&path, "pw").expect("an old store opens");
        assert_eq!((s.notes().unwrap().len(), s.without_path_count()), (over, 0));
        let applied = s.apply_scanned_block_with_tree(&mut h, 2, &[8; 32], &[], over as u64, &[], None).unwrap();
        assert_eq!((applied.without_path, s.without_path_count()), (0, 0), "a block not yet checked takes no checked note's path");
        assert_eq!(s.mark_tree_verified().unwrap(), 40);
        assert_eq!(s.state.tree.as_ref().unwrap().tracked_leaves(), (40..over as u64).collect::<Vec<_>>(), "the 40 smallest gave their paths up");
        assert_eq!((s.notes().unwrap().len(), s.notes_without_path().unwrap().len()), (MAX_PATHED_NOTES, 40), "every note is still held");
        drop(s);
        let _ = fs::remove_file(lock_file_of(&path));
        let _ = fs::remove_file(&path);
    }
}
