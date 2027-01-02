//! AGC's wallet (Story 3.1): keys made on this device, notes kept encrypted at rest, and a listing of each note's
//! amount and age. `docs/wallet/wallet-ux.md` is the behavioural specification; presentation here is minimal and replaceable.
//!
//! * [`keys`]: BIP-39 seed (D-52) to spend key, view key and address. `[CANDIDATE]`: the derivation and address text
//!   are not yet frozen (see `keys.rs`).
//! * [`note`]: the note record `(pk, amount, r, stamp)` and its commitment, as the `poseidon2/` crate hashes it (one copy, node and wallet).
//! * [`store`]: the passphrase-encrypted store: notes, spent nullifiers, last scanned height, the reorg window's block
//!   hashes and the reorg window's block hashes.
//! * [`enc`] and [`scan`] (Story 3.2; `enc` is the D-234 format since Story 14.8): the note encryption and the block scanner that finds this wallet's notes.
//! * [`send`] (Story 3.3a; PLONK since Story 14.8): selects the note and builds the pair-key payment (751 B, 1,551 B for a first payment to a recipient) into a file. Submitting it is [`submit`]'s job, over [`grpc`].
//! * [`submit`] (Story 3.3b, the wallet half): a `Transport` trait, submit and confirm against it, and the spend's city hand-off.
//! * [`grpc`] (Story 3.3c): the one concrete `Transport`, over gRPC to an `agc_node`. A wire, not an import: nothing from `node/`.
//! * [`value`] (Story 3.4): true value per note and per wallet, and the pre-send preview. Same integers as the chain.
//! * [`city`] (Story 3.5): the hash-checked roster, lookup, and the default-or-override rule for a spend's city.
//! * [`term`] (Story 10.6): the Foundation's term decision as the wallet shows it: a warning with the epochs of notice when the chosen city is
//!   announced for removal, and a refusal to build a spend that names a city the node says is removed, which the user may set aside (Story 21.5).
//!   The question it asks the node names no city.
//! * [`plonk`] (Story 14.6, Epic 14; **the default since the cutover, Story 14.8**): the pinned `agc_prover`, the D-234 note format
//!   and the pair-key payment (Story 24.7a). The old `nargo`/`bb` path and the old note format are gone; PLONK is what `send` builds.
//! * [`tree`] (Story 3.7): the wallet's OWN note tree (a frontier and one membership path per held note, rolled back with a reorg), checked against the node's note root
//!   by the scan, so a payment is proved from a path the wallet computed and no node was asked where a note sits.
//! * [`route`] (Story 3.7): scan, send and sweep through a real node as library functions (the CLI is a thin shell over them): the one selection rule, the outbox, and an offer
//!   that asks the node where the payment is first.
//! * [`evidence`], [`archive`], [`words`] (Story 16.6, D-803): the inclusion evidence a node serves and what the wallet can check of it with no node code; the archive a
//!   payment moves to (never deleted) with what the node said; and the one place that words whose claim a statement is ("your node", "two nodes", never a bare claim of finality).
//! * [`inclusion`] (Story 21.9, D-835): the scan matches each block's leaves against the outputs of the wallet's own payments; "included" and "superseded"
//!   are facts of the chain the wallet scanned, never a node's word.
//! * [`chain`] (Story 21.18, D-835): each network's genesis hash, compiled in, and the checks of a served header: the scan follows the parents from the
//!   genesis, compares each `note_root`, and refuses a tip from beyond the future limit. ⛔ No proof of work is checked.
//! * [`founder`] (Story 21.31, D-835, D-915): the newest founder checkpoint the wallet has seen, checked against the founder key compiled into it, kept beside the
//!   wallet file, and the chain the scan reads held to it. ⛔ No proof of work is checked: a stolen founder key could vouch for an invented chain.
//! * [`blocks`]: `check-blocks`, which reads whole blocks from a node and finds a payment the scan was kept from finding. ⛔ No proof of work is checked.
//! * [`view`]: the listing. Every figure comes from `reference/phase1-math` (NFR4).
//!
//! * [`pair`] and [`pair_state`] (Story 24.7, D-848): the pair-key format (an ML-KEM-512 and Grumpkin handshake, a key and tag per output from a counter) and
//!   the payer's and payee's state of it. ⛔ A library BESIDE the running path: no command reaches it and no payment uses it until Story 24.7a.
//! * [`pair_pay`] (Story 17.27): the new payment's bytes and the witness of the new circuits. ⛔ Beside the running path, as above.
//!
//! Exactly one module of this crate's own source opens a socket: [`grpc`], and only when a payment is submitted or asked about
//! (`tests/wallet.rs` pins that); `tonic` links `tokio`, `mio` and `socket2`, so the source check in `tests/wallet.rs` cannot
//! speak for the binary. Only the offline test's network-namespace run does, and it runs only where unprivileged user
//! namespaces are available. The only child process is the pinned `agc_prover`, over a pipe, with the witness on stdin and
//! nowhere else; Poseidon2 is the in-process crate `agc-poseidon2` (Story 14.3), not a child.
pub mod archive;
pub mod blocks;
pub mod chain;
pub mod city;
pub mod compare;
pub mod details;
pub mod enc;
pub mod evidence;
/// ⭐ Story 21.31 (D-835, D-915): the founder checkpoint a wallet holds, checks and holds its scanned chain to (`founder.rs`).
pub mod founder;
pub mod grpc;
pub mod hash;
pub mod import;
pub mod inclusion;
pub mod keys;
pub mod node_sync;
pub mod note;
pub mod one_time;
pub mod pair;
pub mod pair_pay;
pub mod pair_state;
pub mod pinned_tls;
pub mod plonk;
pub mod plonk_prover;
pub mod receipt;
pub mod route;
pub mod scan;
pub mod seal;
pub mod send;
pub mod status;
pub mod store;
pub mod term;
pub mod tree;
pub mod twonodes;
pub mod submit;
pub mod value;
pub mod view;
pub mod words;
