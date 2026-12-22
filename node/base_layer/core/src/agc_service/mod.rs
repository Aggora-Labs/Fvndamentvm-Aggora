// Copyright 2026. The AggoraCoin Project
//
// Story 2.6c: **the mempool, the relay, the view-tag endpoint and the block template of the AGC note model**, served by the live node
// (the cutover is done: AGC's note model is the only model on every network, and the `agc_note_model` flag was removed by Story 2.6u).
//
// What lives here, and the story's own words for each:
//
// - `mempool`: Story 2.6's `PaymentMempool` put in the node's service. A payment is admitted cheap-before-expensive (the
//   pool's own refusal first, then the validator's N-1..N-9 order, the proof last); the pool has a byte limit by default
//   and evicts the lowest fee-per-byte first (JR-11, DW-116); `revalidate` runs on every accepted block and every reorg.
// - `relay`: compact-block relay re-keyed on the payment's nullifier (`PaymentTransaction::short_id()`, D-22 item 6). A block
//   announced as its header, its coinbase and its short ids is rebuilt from held payments; exactly the missing ones are
//   fetched, once; the relay never asks a peer for more than the block it announced.
// - `view_tags`: the bounded range endpoint of Story 3.2's scan. (Corrected by Story 22.6, 2026-11-28: the "~96 MB a
//   day instead of ~7.6 GB" once claimed here is history; since Story 16.9 the wallet fetches every ciphertext of
//   every scanned block that has one, so the view tag saves it no download.)
// - `template`: the rational block template (H-7, JR-4, D-34 condition ii), then `AgcChainState::preview_block` for the roots
//   and the coinbase the node derives from `(pk, tag_field)`.
// - `junk_defence` (Story 2.6d, JR-9): the per-peer verification budget, the score and the ban, between the cheap checks and the
//   first expensive one; consulted by `AgcMempool::submit_from` and by nothing on the block path.
// - `miner`: the miner's `pk` and `tag_field` from configuration (the only part of the coinbase a miner chooses).
//
// ⛔ **Nothing here is reachable from a live path** (`agc_service_is_reachable_from_no_live_path` scans for it): the legacy
// mempool, `NewBlock` and `FetchMempoolTransactionsByExcessSigs` are untouched, so a peer that still runs the old model sees
// no message whose meaning changed (the story's "Ask First" is a check, and it passes: these are new types, not edits of old
// ones, and a chain with no history has no such peer). Wiring them to the p2p service and the gRPC server is Story 2.6d's
// cutover. ⚠️ `[RESEARCH-GRADE]`: nothing here is audited (I-9).
pub mod ban_policy;
pub mod header_gate;
pub mod item_lane;
pub mod item_relay;
pub mod junk_defence;
pub mod mempool;
pub mod payment_conflict;
pub mod proven_ledger;
pub mod miner;
pub mod relay;
pub mod template;
pub mod view_tags;

pub use proven_ledger::{ProvenLedger, PROVEN_LEDGER_CAPACITY, PROVEN_SNAPSHOT_ROWS, PROVEN_STANDING_PERIOD};
pub use ban_policy::{BanPolicy, BanTerm, FaultClass, PeerBanSink};
pub use junk_defence::{JunkProofDefence, Origin, PeerAction};
pub use item_lane::{ItemLane, ItemSelection, LaneItem, LaneKey};
pub use item_relay::{BlockRelayQueue, BoundedQueue, RelayBlock, RelayItem, RelayQueue, SentLedger};
pub use payment_conflict::{same_payment_by_fields, ConflictTable, MAX_HELD_CONFLICTS};
pub use mempool::{AgcMempool, ConflictSubmit, AgcMempoolError, ItemReadd, ItemRevalidation, PeerSubmit, ReorgReadd, SubmitOutcome};
pub use miner::{AgcMinerConfig, MinerConfigError};
pub use relay::{
    fetch_budget,
    max_ids_per_fetch,
    max_payments_per_block,
    new_relay_secret,
    nonce_seed,
    pick_nonce,
    pool_held_by_short_ids,
    rebuild_block,
    rebuild_block_with,
    relay_id,
    salted_short_id,
    serve_fetch,
    short_id_of,
    AgcCompactBlock,
    AnnouncedBlock,
    FetchBudget,
    FetchByShortIds,
    FetchedPayments,
    PoolLookup,
    PreparedPush,
    PoolRef,
    RebuildContext,
    RebuildPlan,
    RebuildReport,
    RelayError,
    RelayPeer,
    ShortId,
    ShortIdKey,
    FETCH_REPLY_CAP_BYTES,
    MAX_NONCE_ATTEMPTS,
    MAX_RELAY_FETCH_ROUNDS,
    SHORT_ID_BYTES,
    SHORT_ID_LABEL,
};
pub use template::{
    build_template,
    build_template_bytes,
    build_template_checked,
    check_header_lengths,
    AgcTemplate,
    TemplateError,
    MAX_DECLARED_HEADER_BYTES,
    MAX_TEMPLATE_DROPS,
    MAX_TEMPLATE_ITEM_DROPS,
    TEMPLATE_HEADER_MARGIN_BYTES,
};
pub use view_tags::{view_tags_of, ViewTagError, ViewTagSource, ViewTags};
