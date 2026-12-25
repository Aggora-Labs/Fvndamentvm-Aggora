// Copyright 2026. The AggoraCoin Project
//
// Story 16.14 (DW-631; Astra categories 25 and 19): **the node's reachable surface, written down once and tested against its sources.**
//
// ONE table, [`TABLE`], lists every method a stranger or an operator can reach on `agc_node`: the gRPC `BaseNode` service, the read-only HTTP
// routes, the peer RPC `t/agcsync/1`, the DHT's RPC service, the metrics scrape endpoint and the readiness listener. Each row says WHO may call it,
// whether it CHANGES state, its BUDGET (the constant or limit that bounds the work it can cost, I-10) and the NAMED TEST that exercises that bound.
//
// ⭐ **Adding a method is a one-line change here.** The tests below read the real sources (the proto, the router, the `#[rpc(method = N)]` list, the
// `GrpcMethod` enum) and FAIL on a method the table does not list and on a row whose method no longer exists. Story 16.9 (the read-only
// `GetAgcCityCounters` route; its row is below) and Story 14.8a/4.7 (new relay kinds on the peer RPC) add rows here.
//
// ⭐ Story 18.16 (D-828, AGC-25, AGC-09, AGC-24) extends the table to the INHERITED MESSAGING AND DHT SURFACE: the `t/msg/0.1` messaging protocol, the
// domain message types it carries, every `DhtMessageType`, the inbound DHT pipeline's layers and the transports a node can listen on. [`OFF`] lists the ones
// AGC does not need and switches off by default (store and forward, forwarding, Tor, every domain message but PingPong); a test shows each is not
// registered. [`FUZZ`] names the decoder fuzz target of each that remains, or the reason it has none yet.
//
// A budget is a RELAY or SERVING policy, never consensus: nothing in this file moves a constant of `docs/mechanisms.md` §2 or a validity rule.
// `[CANDIDATE]`; nothing clears I-9.

use crate::grpc_method::GrpcMethod;

/// Where a method is served from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Surface {
    /// The `BaseNode` gRPC service, behind `grpc_server_allow_methods` (default `[GetVersion]`).
    Grpc,
    /// The second `BaseNode` implementation served while the node is starting: every method answers `unavailable`.
    ReadinessGrpc,
    /// The read-only HTTP server (`http_listen_ip`, loopback by default).
    Http,
    /// `t/agcsync/1`, the AGC sync and relay protocol between peers.
    PeerRpc,
    /// `t/dht/1`, the DHT's RPC service.
    DhtRpc,
    /// The Prometheus scrape endpoint (`metrics.server_bind_address`, off unless set).
    Metrics,
    /// Story 18.16: a messaging protocol the comms stack registers (`t/msg/0.1`).
    Messaging,
    /// Story 18.16: a `TariMessageType` a peer may send over `t/msg/0.1` (a domain message, delivered to the subscribers of its type).
    DomainMessage,
    /// Story 18.16: a `DhtMessageType` of the DHT envelope.
    DhtMessage,
    /// Story 18.16: a layer of the inbound DHT pipeline (`Dht::inbound_middleware_layer`), in order.
    DhtLayer,
    /// Story 18.16: a transport the node can be configured to listen and dial on (`TransportType`).
    Transport,
    /// Story 19.14 (D-834, D-858): the merge-mining JSON-RPC port P2Pool polls (`merge_mining_rpc_listen_address`, off by default, loopback unless
    /// `merge_mining_rpc_allow_non_loopback`; no authentication). Its methods are `merge_mining_rpc::METHODS`.
    MergeMiningRpc,
}

/// Who may call a method.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Caller {
    /// Loopback or a configured address only, off unless the operator turns it on.
    LocalOperator,
    /// Any connected peer (an authenticated comms identity, but a stranger to this node).
    AnyPeer,
    /// Any caller that can reach the listener's port: the operator chooses the bind address and the allow list.
    AnyReachableCaller,
}

/// One reachable method.
#[derive(Debug, Clone, Copy)]
pub struct Row {
    pub surface: Surface,
    /// gRPC: the proto name. HTTP: the path. Peer RPC and DHT: `"<method id> <fn name>"`. Metrics: `"scrape"`. Readiness: `"*"` (all of them).
    /// Story 18.16: Messaging: the protocol id. DomainMessage and DhtMessage: `"<id> <Name>"`. DhtLayer: the layer type (a filter's predicate in brackets). Transport: the variant.
    pub name: &'static str,
    pub caller: Caller,
    /// Whether a call can change this node's state (chain state, mempool, held checkpoints, peer bans). A read is `false`.
    pub changes_state: bool,
    /// The constant or limit that bounds the work a call can cost. EMPTY means unbounded, and is refused for any caller but the operator.
    pub budget: &'static str,
    /// The name of a test (a `fn` somewhere under `node/`) that exercises the bound. The tests check it exists.
    pub test: &'static str,
}

const fn row(
    surface: Surface,
    name: &'static str,
    caller: Caller,
    changes_state: bool,
    budget: &'static str,
    test: &'static str,
) -> Row {
    Row { surface, name, caller, changes_state, budget, test }
}

use Caller::{AnyPeer, AnyReachableCaller as Reach, LocalOperator as Operator};
use Surface::{DhtLayer, DhtMessage, DhtRpc, DomainMessage, Grpc, Http, MergeMiningRpc, Messaging, Metrics, PeerRpc, ReadinessGrpc, Transport};

/// ⭐ THE TABLE. The one definition site (D-38): the tests read it, and there is no second list.
pub const TABLE: &[Row] = &[
    // ---- gRPC `BaseNode` (every one is gated by `check_method_enabled`; the default allow list is `[GetVersion]`) ----
    row(Grpc, "GetVersion", Reach, false, "fixed-size answer", "the_method_gate_is_checked_through_the_server"),
    row(Grpc, "GetPeers", Reach, false, "MAX_GRPC_PEERS 2,048 entries (Story 16.14)", "story_16_14_get_peers_and_list_connected_peers_answer_at_most_the_cap"),
    row(Grpc, "Identify", Reach, false, "fixed-size answer", "the_method_gate_is_checked_through_the_server"),
    row(Grpc, "GetNetworkStatus", Reach, false, "fixed-size answer", "the_method_gate_is_checked_through_the_server"),
    row(Grpc, "ListConnectedPeers", Reach, false, "MAX_GRPC_PEERS 2,048 entries (Story 16.14)", "story_16_14_get_peers_and_list_connected_peers_answer_at_most_the_cap"),
    row(Grpc, "GetNetworkState", Reach, false, "one tip read, fixed-size answer; Story 19.11b: and the hashrate estimate, two work reads and two header reads under the status-read bound (a busy bound reports 0)", "get_network_state_answers_from_the_chain_model"),
    row(Grpc, "GetViewTags", Reach, false, "MAX_VIEW_TAG_RANGE, MAX_CONCURRENT_OUTPUT_READS 4", "view_tag_cap_is_served_and_cap_plus_one_is_refused"),
    row(Grpc, "GetAgcBlockTemplate", Reach, false, "MAX_CONCURRENT_BLOCKING_CALLS 4", "calls_past_the_bound_are_refused_and_the_permit_comes_back"),
    row(Grpc, "SubmitAgcBlock", Reach, true, "MAX_CONCURRENT_BLOCKING_CALLS 4; the block's own proof of work is checked first", "template_and_submit_have_separate_bounds"),
    row(Grpc, "SubmitAgcPayment", Reach, true, "MAX_PAYMENT_BYTES, MAX_CONCURRENT_PAYMENT_CALLS 4, the junk-proof defence per sender (JR-9)", "past_the_bound_a_submit_is_refused_at_once_never_queued"),
    row(Grpc, "SubmitAgcItem", Reach, true, "per-kind byte maxima, MAX_CONCURRENT_ITEM_CALLS 4, the item lane's check budget per sender", "an_item_submit_checks_the_request_before_the_driver_and_is_bounded"),
    row(Grpc, "SubmitAgcCheckpoint", Reach, true, "MAX_CHECKPOINT_WIRE_BYTES, MAX_CONCURRENT_CHECKPOINT_CALLS 2, cheap chain checks before any signature", "story_12_30_past_the_concurrency_bound_a_call_is_refused_at_once_and_retryably"),
    row(Grpc, "GetAgcPaymentStatus", Reach, false, "MAX_CONCURRENT_STATUS_CALLS 8; Story 16.6: inclusion evidence only when asked AND INCLUDED, one kept block read and one pass of hashing over it (Story 21.8: below a pruning node's floor the item is the pruned record, decoded and hashed to its body_root even without evidence and hashed again with it; a whole block still below the floor is first turned into its record on the chain host's thread), at most MAX_EVIDENCE_BYTES (a header of at most 64 KiB plus 32 B a payment of one block: under 1.5 MB, inside the wallet client's 4 MiB decode limit and the 8 MiB message limit); Story 16.22: for a PENDING payment, one read of the node's own pool and conflict table (`pending_is`, `conflict_seen`), no proof, no store read, no block read", "past_the_status_bound_a_status_or_a_counter_is_refused_at_once_and_submit_is_unaffected"),
    row(Grpc, "GetAgcCityCounter", Reach, false, "MAX_CONCURRENT_STATUS_CALLS 8", "past_the_status_bound_a_status_or_a_counter_is_refused_at_once_and_submit_is_unaffected"),
    row(Grpc, "GetAgcCityCounters", Reach, false, "CITY_COUNTERS_PAGE 1,000 cities (under 230 KB a page), MAX_CONCURRENT_STATUS_CALLS 8, a page past the last refused before any row is read", "story_16_9_a_counters_page_is_bounded_and_a_page_past_the_last_is_refused_without_asking_the_chain"),
    row(Grpc, "GetAgcFoundation", Reach, false, "MAX_CONCURRENT_STATUS_CALLS 8", "the_foundation_read_is_bounded_and_absent_on_a_legacy_node"),
    row(Grpc, "GetAgcTerm", Reach, false, "MAX_CONCURRENT_STATUS_CALLS 8", "past_the_status_bound_a_status_or_a_counter_is_refused_at_once_and_submit_is_unaffected"),
    row(Grpc, "GetAgcCityKey", Reach, false, "MAX_CONCURRENT_STATUS_CALLS 8; one city, two or three row reads, a fixed-size answer; off unless named in grpc_server_allow_methods (Story 18.19)", "past_the_status_bound_a_status_or_a_counter_is_refused_at_once_and_submit_is_unaffected"),
    row(Grpc, "GetAgcPublicNotes", Reach, false, "the public-note range cap, a concurrent-read bound", "the_cap_is_served_and_the_cap_plus_one_is_refused_without_asking_the_chain"),
    row(Grpc, "GetAgcBlockRange", Reach, false, "MAX_DIGEST_RANGE 64 blocks checked before any read, MAX_DIGEST_RESPONSE_BYTES 4 MiB a page, MAX_CONCURRENT_STATUS_CALLS 8; off unless named in grpc_server_allow_methods (Story 16.26)", "the_cap_is_served_and_the_cap_plus_one_is_refused_without_reading_the_chain"),
    row(Grpc, "GetAgcChainHealth", Reach, false, "MAX_CONCURRENT_STATUS_CALLS 8; fixed-size answer; off unless named in grpc_server_allow_methods (Story 16.26)", "health_gives_the_tip_the_floor_and_counters_that_are_absent_when_not_counted"),
    row(Grpc, "GetAgcTip", Reach, false, "MAX_CONCURRENT_STATUS_CALLS 8; one tip read, a fixed answer of at most 42 bytes, no slot held between calls; while the node switches chains, the tip held before with no slot and no wait (Story 25.11); off unless named in grpc_server_allow_methods (Story 19.11b)", "story_19_11b_the_tip_signal_follows_the_tip_and_is_bounded"),
    row(Grpc, "GetAgcEncryptedOutputs", Reach, false, "MAX_ENCRYPTED_RANGE, MAX_PASS_ONE_ANSWER_BYTES 4 MiB an answer (whole payments, a cursor continues a block; Story 24.7a), MAX_CONCURRENT_OUTPUT_READS 4", "pass_one_cap_is_served_and_cap_plus_one_is_refused_without_asking_the_chain"),
    row(Grpc, "GetAgcCiphertexts", Reach, false, "MAX_CIPHERTEXT_POSITIONS, MAX_CONCURRENT_OUTPUT_READS 4", "pass_two_cap_is_served_and_cap_plus_one_is_refused_without_asking_the_chain"),
    row(Grpc, "GetAgcHeaderRange", Reach, false, "MAX_AGC_HEADER_RANGE 128 heights checked before any read, MAX_AGC_HEADER_READ_BYTES 64 MiB of kept blocks read a request, 155 B a header, MAX_CONCURRENT_STATUS_CALLS 8 (Story 21.18)", "story_21_18_a_range_over_the_budget_is_refused_without_a_read"),
    row(Grpc, "GetAgcFounderCheckpoint", Reach, false, "an empty request; one tip read and one read of the node's checkpoint store, a fixed answer of at most MAX_CHECKPOINT_WIRE_BYTES 31,977 B (8,025 B for one signer), the same bytes for every caller; MAX_CONCURRENT_STATUS_CALLS 8; read-only, never the submit door's bound (Story 21.31)", "story_21_31_the_route_serves_the_latest_signed_checkpoint_and_nothing_else"),
    // ---- the readiness listener: the same trait, answered by stubs while the node starts ----
    row(ReadinessGrpc, "*", Reach, false, "every method answers `unavailable` from a stub; no chain access, no state", "the_readiness_stubs_answer_unavailable"),
    // ---- HTTP: five GET routes, no body (the router's RequestBodyLimitLayer stays) ----
    row(Http, "/get_agc_tip", Reach, false, "MAX_CONCURRENT_HTTP_CALLS 4; fixed-size answer; while the node switches chains, the tip held before with no slot and no wait (Story 25.11)", "past_the_bound_a_request_is_refused_at_once"),
    row(Http, "/get_agc_hash_at", Reach, false, "MAX_CONCURRENT_HTTP_CALLS 4; one hash", "past_the_bound_a_request_is_refused_at_once"),
    row(Http, "/get_agc_foundation", Reach, false, "MAX_CONCURRENT_HTTP_CALLS 4; fixed-size answer", "the_foundation_read_is_bounded_and_absent_on_a_legacy_node"),
    row(Http, "/get_agc_awards", Reach, false, "MAX_CONCURRENT_HTTP_CALLS 4; counts and a digest", "the_award_read_is_unavailable_before_genesis_and_serves_the_drivers_read_after"),
    row(Http, "/get_agc_alerts", Reach, false, "MAX_CONCURRENT_HTTP_CALLS 4, the same semaphore as /get_agc_tip; the last sampled evaluation, no driver call, no disk read, no peer request (Story 16.20)", "alerts_route_is_bounded_by_the_http_semaphore"),
    // ---- Story 19.14 (D-858): the merge-mining JSON-RPC port (off unless `merge_mining_rpc_listen_address` is set; POST / and /json_rpc) ----
    row(MergeMiningRpc, "merge_mining_get_chain_id", Reach, false, "MERGE_MINING_RPC_MAX_BODY 8,192 B refused before parsing, MERGE_MINING_RPC_RATE 20 a second with MERGE_MINING_RPC_BURST 40 for the whole port, MERGE_MINING_RPC_IN_FLIGHT 4, MERGE_MINING_RPC_MAX_DEPTH 8, no batch; one id, a fixed answer; off by default, loopback unless merge_mining_rpc_allow_non_loopback", "story_19_14_get_chain_id_returns_the_genesis_id_ticker_and_denomination"),
    row(MergeMiningRpc, "merge_mining_get_aux_block", Reach, false, "the port's budget (MERGE_MINING_RPC_RATE 20/s, MERGE_MINING_RPC_BURST 40, MERGE_MINING_RPC_IN_FLIGHT 4, MERGE_MINING_RPC_MAX_BODY 8,192 B, MERGE_MINING_RPC_MAX_DEPTH 8) checked before any parse or build; one tip read under MAX_CONCURRENT_STATUS_CALLS 8; a poll on an unchanged tip answered from the held template for TEMPLATE_REUSE_SECS 30 s; one build at a time under MAX_CONCURRENT_BLOCKING_CALLS 4, at most TEMPLATE_RETRIES 3 more when a block lands, each tip read and build bounded by TEMPLATE_BUILD_TIMEOUT_SECS 30 s; TEMPLATE_CACHE_MAX 16 templates of TEMPLATE_CACHE_SECS 600 s; the payee from the node's key file (MAX_KEY_ENTRIES 100,000, MAX_KEY_FILE_BYTES), never from the label (MAX_LABEL_CHARS 763); changes only the module's cache and the used-key file (D-858)", "story_19_14_the_bucket_refuses_the_twenty_first_request_in_a_second_with_32001_and_builds_nothing"),
    row(MergeMiningRpc, "merge_mining_submit_solution", Reach, true, "Story 19.15: the port's budget (MERGE_MINING_RPC_RATE 20/s, MERGE_MINING_RPC_BURST 40, MERGE_MINING_RPC_IN_FLIGHT 4, MERGE_MINING_RPC_MAX_DEPTH 8) and its own, in this order: a body of at most MERGE_MINING_RPC_MAX_SUBMIT_BODY 600,000 B (any other method stays at MERGE_MINING_RPC_MAX_BODY 8,192 B, refused before parsing; a body over 8,192 B that names the submit spends a SUBMIT_RATE token before its parse); SUBMIT_IN_FLIGHT 1 taken before the fields are read and held until the node's apply really ends; the fields (a blob of at most MAX_SUBMIT_BLOB_BYTES 262,144 B, a proof of at most MAX_AUX_PROOF_LEN 31 hashes, no path bit above the proof), the held template (TEMPLATE_CACHE_SECS 600 s), its aux_blob and the tip; only then one SUBMIT_RATE 2-a-second token; the block applied through the node's one submit path, which shares MAX_CONCURRENT_BLOCKING_CALLS 4 and refuses when full (answered -32000), not a queue; the reply bounded by SUBMIT_TIMEOUT_SECS 120 s; ACCEPTED_REMEMBERED 64 accepted hashes kept to refuse a replay; the payee is the held template's, never the request's (D-858)", "story_19_15_one_submit_in_flight_and_two_a_second"),
    // ---- the metrics scrape endpoint ----
    row(Metrics, "scrape", Operator, false, "a registry rendered as text; off unless `metrics.server_bind_address` is set", ""),
    // ---- peer RPC `t/agcsync/1` (session limits from `p2p_config`: rpc_max_simultaneous_sessions, rpc_max_sessions_per_peer, deadlines) ----
    row(PeerRpc, "1 get_agc_tip", AnyPeer, false, "fixed-size answer", "agc_sync_the_server_clamps_ranges_and_refuses_malformed_requests"),
    row(PeerRpc, "2 find_agc_chain_split", AnyPeer, false, "MAX_AGC_FIND_POINTS 64", "agc_sync_the_server_clamps_ranges_and_refuses_malformed_requests"),
    row(PeerRpc, "3 sync_agc_headers", AnyPeer, false, "MAX_AGC_SYNC_HEADERS, the per-peer header window (Story 12.22), one stream session per peer", "header_windows_spend_down_expire_and_stay_bounded"),
    row(PeerRpc, "4 sync_agc_blocks", AnyPeer, false, "MAX_AGC_SYNC_BLOCKS 128, MAX_AGC_SYNC_RESPONSE_BYTES 64 MiB, one stream session per peer", "agc_sync_the_response_budget_stops_a_stream_early_and_the_sync_asks_again"),
    row(PeerRpc, "5 sync_agc_blocks_compact", AnyPeer, false, "the range, clamp and response budget of method 4", "story_4_5_the_compact_stream_stops_at_the_response_budget"),
    row(PeerRpc, "6 fetch_agc_payments", AnyPeer, false, "the per-peer fetch window and its response cap (Story 16.16)", "story_16_16_fetch_windows_spend_down_expire_and_stay_bounded"),
    row(PeerRpc, "7 submit_agc_item", AnyPeer, true, "relay slots per peer, the junk defence keyed by the peer's node id; Story 16.22: a payment of a pooled note that is a CONFLICT (not a proof variant) is verified once under the sender's junk budget and held beside the pool (at most one per nullifier, MAX_HELD_CONFLICTS 4096, never in a template), a proof variant or any later conflict is refused before proof work, and an honest relayer of a verified conflict is not scored", "relay_slots_one_peer_cannot_hold_them_all_and_exhaustion_is_refused_not_queued"),
    row(PeerRpc, "8 push_agc_block", AnyPeer, true, "push slots per peer, the length checked against max_whole_block_bytes before any decode", "push_slots_one_peer_cannot_hold_every_slot_and_a_slot_frees_on_drop"),
    row(PeerRpc, "9 push_agc_compact_block", AnyPeer, true, "push slots per peer (one rebuild in flight), the announcement bounded before decode, the header's proof of work before any item is decoded or any id fetched, the fetch budget computed from the constants", "story_4_7_one_rebuild_per_peer"),
    // ---- peer RPC `t/agcsync/2` (Story 16.25: a block above one message, in pieces; the same session limits and the same per-peer stream session as version 1) ----
    row(PeerRpc, "1 sync_agc_block_pieces", AnyPeer, false, "the range clamp, the response budget, one stream session per peer, the per-peer and node-wide reassembly reservation", "story_16_25_many_peers_start_a_block_and_stop_and_memory_stays_inside_the_budget"),
    // ---- the DHT's RPC service `t/dht/1` ----
    row(DhtRpc, "10 get_peers", AnyPeer, false, "Story 20.17: REGISTERED ONCE (on agc_node's budgeted RPC server; `tari_p2p` no longer adds a second, unbudgeted one), at most GET_PEERS_CALLS_PER_WINDOW 4 calls per peer per GET_PEERS_WINDOW 60 s (the next is refused), the budget table bounded at GET_PEERS_MAX_TRACKED_PEERS 1,000; `max_peers_to_sync_per_round` caps the peers served; max_items 65,536 decode budget; the RPC session limits. What this node ASKS on a new connection is bounded too: FIRST_CONTACT_PEER_ROWS 24 rows, of which a source's quota of 100 unreached rows decides what is dialled", "story_20_17_get_peers_is_budgeted_per_peer"),
    // ---- Story 18.16: the inherited messaging and DHT surface. Peer discovery and the join (`DhtMessage` rows 1-3) are NEEDED: sync depends on them. ----
    row(Messaging, "t/msg/0.1", AnyPeer, true, "MAX_FRAME_LENGTH 8 MiB checked by the framing codec before any decode, max_concurrent_inbound_tasks 100 on the pipeline, per-peer and node-wide outbound byte budgets; a flooding peer does not starve another", "oversized_frame_is_reported_on_the_internal_channel"),
    row(DhtMessage, "0 None", AnyPeer, false, "a domain message: decoded under the envelope budget, passed to the subscribers of its type (only PingPong has one); duplicates are counted by the dedup layer", "test_stack_dedups_reencoded_signature"),
    row(DhtMessage, "1 Join", AnyPeer, true, "claims and addresses per message capped (peer_validator_config); a bad signature bans the signer, a malformed one is dropped without a ban; a stored peer is validated first; Story 20.17: the row is held to its source's quota (100 unreached rows), the Join is NEVER carried on (`propagate_joins` is off, as is `auto_join`, so this node sends none), and a flood of Joins is counted against their signers, never the relay that passed them on", "story_20_17_by_default_a_join_is_not_propagated_and_a_discovery_is_not_answered"),
    row(DhtMessage, "2 Discovery", AnyPeer, false, "Story 20.17: OFF BY DEFAULT (`answer_discovery`): dropped before it is decoded, so no row is stored, nothing is answered and no address of the sender's choosing is dialled; AGC sends no Discovery of its own. When switched on: a claim over this node's limits is dropped without a ban; a valid one is answered once, by one outbound message", "story_20_17_by_default_a_join_is_not_propagated_and_a_discovery_is_not_answered"),
    row(DhtMessage, "3 DiscoveryResponse", AnyPeer, false, "only the signer's own response from the source peer is accepted (a replayer is banned); it is handed to the discovery service, which holds one request per destination", "a_valid_discovery_response_is_passed_to_the_discovery_service"),
    row(DhtMessage, "20 SafRequestMessages", AnyPeer, false, "SWITCHED OFF: discarded by the first filter layer before decryption, no work (Story 18.16)", "story_18_16_both_store_and_forward_types_are_discarded_and_no_other"),
    row(DhtMessage, "21 SafStoredMessages", AnyPeer, false, "SWITCHED OFF: discarded by the first filter layer before decryption, no work (Story 18.16; before this story it fell through to the domain connector)", "story_18_16_both_store_and_forward_types_are_discarded_and_no_other"),
    row(DomainMessage, "1 PingPong", AnyPeer, false, "the liveness service's subscription; one pong per ping, the metadata ping interval", "ping_pong_is_the_only_subscribed_domain_message"),
    row(DomainMessage, "2 Chat", AnyPeer, false, "SWITCHED OFF: no subscriber; the pubsub drops it", "a_switched_off_handler_is_not_registered"),
    row(DomainMessage, "65 NewTransaction", AnyPeer, false, "SWITCHED OFF: no subscriber; the pubsub drops it", "a_switched_off_handler_is_not_registered"),
    row(DomainMessage, "66 NewBlock", AnyPeer, false, "SWITCHED OFF: no subscriber; the pubsub drops it (blocks travel on t/agcsync/1)", "a_switched_off_handler_is_not_registered"),
    row(DomainMessage, "67 SenderPartialTransaction", AnyPeer, false, "SWITCHED OFF: no subscriber; the pubsub drops it", "a_switched_off_handler_is_not_registered"),
    row(DomainMessage, "68 ReceiverPartialTransactionReply", AnyPeer, false, "SWITCHED OFF: no subscriber; the pubsub drops it", "a_switched_off_handler_is_not_registered"),
    row(DomainMessage, "69 BaseNodeRequest", AnyPeer, false, "SWITCHED OFF: no subscriber; the pubsub drops it", "a_switched_off_handler_is_not_registered"),
    row(DomainMessage, "70 BaseNodeResponse", AnyPeer, false, "SWITCHED OFF: no subscriber; the pubsub drops it", "a_switched_off_handler_is_not_registered"),
    row(DomainMessage, "71 MempoolRequest", AnyPeer, false, "SWITCHED OFF: no subscriber; the pubsub drops it", "a_switched_off_handler_is_not_registered"),
    row(DomainMessage, "72 MempoolResponse", AnyPeer, false, "SWITCHED OFF: no subscriber; the pubsub drops it", "a_switched_off_handler_is_not_registered"),
    row(DomainMessage, "73 TransactionFinalized", AnyPeer, false, "SWITCHED OFF: no subscriber; the pubsub drops it", "a_switched_off_handler_is_not_registered"),
    row(DomainMessage, "74 TransactionCancelled", AnyPeer, false, "SWITCHED OFF: no subscriber; the pubsub drops it", "a_switched_off_handler_is_not_registered"),
    row(DomainMessage, "225 Text", AnyPeer, false, "SWITCHED OFF: no subscriber; the pubsub drops it", "a_switched_off_handler_is_not_registered"),
    row(DomainMessage, "226 TextAck", AnyPeer, false, "SWITCHED OFF: no subscriber; the pubsub drops it", "a_switched_off_handler_is_not_registered"),
    row(DhtLayer, "MetricsLayer", AnyPeer, false, "counts only; bounded memory; counts every message against the peer that delivered it, before anything is decoded", ""),
    row(DhtLayer, "RelayedMetricsLayer", AnyPeer, false, "Story 20.17 (E12): after the signature is checked and the message is known not to be a repeat, moves a message signed by somebody else from the delivering peer's flood count to its signer's (a repeat is charged to nobody's flood count); the relay is charged in a separate relayed count with a limit of flood_ban_max_msg_count x the 12-peer pool, so it is not banned at the sender's limit and not free either; counts only, two words a relaying peer", "relayed_joins_cannot_ban_the_relay"),
    row(DhtLayer, "DeserializeLayer", AnyPeer, false, "the envelope decodes under the decode budget and must be canonical, else it is dropped", "a_non_canonical_envelope_is_dropped_by_the_relay"),
    row(DhtLayer, "FilterLayer(unsupported_saf_messages_filter)", AnyPeer, false, "both store-and-forward types discarded before decryption (Story 18.16)", "story_18_16_both_store_and_forward_types_are_discarded_and_no_other"),
    row(DhtLayer, "FilterLayer(discard_expired_messages)", AnyPeer, false, "an expired message is discarded before decryption", ""),
    row(DhtLayer, "DecryptionLayer", AnyPeer, false, "one ECDH and one decrypt per message addressed here; an invalid ephemeral key does not ban the relay", "an_ephemeral_key_that_is_not_a_point_does_not_ban_the_relay"),
    row(DhtLayer, "DedupLayer", AnyPeer, false, "dedup_allowed_message_occurrences; a duplicate is not processed again", "test_stack_dedups_reencoded_signature"),
    row(DhtLayer, "FilterLayer(filter_messages_to_rebroadcast)", AnyPeer, false, "only a first sighting, or a duplicate domain message of unknown destination, goes on", ""),
    row(DhtLayer, "MessageLoggingLayer", AnyPeer, false, "a log line per message at trace level; no state", ""),
    row(DhtLayer, "ForwardLayer", AnyPeer, false, "SWITCHED OFF: `enable_forwarding` is false by default (DhtConfig and agc_node's config), so a message this node cannot decrypt is passed on, never relayed (Story 18.16)", "a_switched_off_handler_is_not_registered"),
    row(DhtLayer, "DhtHandlerLayer", AnyPeer, false, "dispatches types 1-3 to the rows above; every other type goes to the connector", "a_valid_discovery_is_answered"),
    row(Transport, "Memory", Operator, false, "in-process only; a test and LocalNet-in-process transport", "a_switched_off_handler_is_not_registered"),
    row(Transport, "Tcp", Operator, false, "the transport the node runs by default (Story 18.16); the listener, per-IP and session limits of Stories 18.7-18.9 bound it", "a_switched_off_handler_is_not_registered"),
    row(Transport, "Tor", Operator, false, "SWITCHED OFF by default: needs a Tor control port and starts a hidden service", "a_switched_off_handler_is_not_registered"),
    row(Transport, "TorTcp", Operator, false, "SWITCHED OFF by default: as Tor, preferring onion addresses", "a_switched_off_handler_is_not_registered"),
    row(Transport, "TcpTor", Operator, false, "SWITCHED OFF by default (Tari's own default was this): as Tor, preferring TCP", "a_switched_off_handler_is_not_registered"),
    row(Transport, "Socks5", Operator, false, "SWITCHED OFF by default: dials through a SOCKS5 proxy", "a_switched_off_handler_is_not_registered"),
];

/// Story 18.16 (D-828): the rows above that are SWITCHED OFF, not registered by default. `a_switched_off_handler_is_not_registered` shows each from code.
pub const OFF: &[(Surface, &str)] = &[
    (DhtMessage, "20 SafRequestMessages"),
    (DhtMessage, "21 SafStoredMessages"),
    (DhtLayer, "ForwardLayer"),
    (DomainMessage, "2 Chat"),
    (DomainMessage, "65 NewTransaction"),
    (DomainMessage, "66 NewBlock"),
    (DomainMessage, "67 SenderPartialTransaction"),
    (DomainMessage, "68 ReceiverPartialTransactionReply"),
    (DomainMessage, "69 BaseNodeRequest"),
    (DomainMessage, "70 BaseNodeResponse"),
    (DomainMessage, "71 MempoolRequest"),
    (DomainMessage, "72 MempoolResponse"),
    (DomainMessage, "73 TransactionFinalized"),
    (DomainMessage, "74 TransactionCancelled"),
    (DomainMessage, "225 Text"),
    (DomainMessage, "226 TextAck"),
    (Transport, "Tor"),
    (Transport, "TorTcp"),
    (Transport, "TcpTor"),
    (Transport, "Socks5"),
];

/// Story 18.16 T3 (AGC-24): for each REMAINING (registered) row of the new surfaces, the decoder fuzz target in `fuzz/targets.tsv` (`target: <name>`),
/// or the stated reason it has none (`reason: ...`). `every_remaining_handler_has_a_fuzz_target_or_a_stated_reason` reads this and `fuzz/targets.tsv`.
/// Story 20.20 built the envelope, body, Join/Discovery/DiscoveryResponse and PingPong targets (DW-1136); the domain header has `domain_header`.
pub const FUZZ: &[(Surface, &str, &str)] = &[
    (Messaging, "t/msg/0.1", "reason: the frame length is checked against MAX_FRAME_LENGTH by the framing codec (the comms crate's own) before any decode, and the body is the DHT envelope, whose target is `dht_envelope` (Story 20.20, DW-1136)"),
    (DhtMessage, "0 None", "target: dht_envelope_body"),
    (DhtMessage, "1 Join", "target: dht_peer_claim"),
    (DhtMessage, "2 Discovery", "target: dht_peer_claim"),
    (DhtMessage, "3 DiscoveryResponse", "target: dht_peer_claim"),
    (DomainMessage, "1 PingPong", "target: ping_pong"),
    (DhtLayer, "MetricsLayer", "reason: it decodes nothing"),
    (DhtLayer, "RelayedMetricsLayer", "reason: it decodes nothing; it reads a field the decryption layer has already verified"),
    (DhtLayer, "DeserializeLayer", "target: dht_envelope"),
    (DhtLayer, "FilterLayer(unsupported_saf_messages_filter)", "reason: it reads one decoded header field"),
    (DhtLayer, "FilterLayer(discard_expired_messages)", "reason: it reads one decoded header field"),
    (DhtLayer, "DecryptionLayer", "reason: it decrypts bytes under an AEAD key; a failure is a refusal, and the ephemeral-key decode has its own test"),
    (DhtLayer, "DedupLayer", "reason: it hashes bytes already decoded"),
    (DhtLayer, "FilterLayer(filter_messages_to_rebroadcast)", "reason: it reads decoded header fields"),
    (DhtLayer, "MessageLoggingLayer", "reason: it decodes nothing"),
    (DhtLayer, "DhtHandlerLayer", "reason: it dispatches to the Join, Discovery and DiscoveryResponse decoders above"),
    (Transport, "Memory", "reason: not a peer decoder"),
    (Transport, "Tcp", "reason: not a decoder; the Noise handshake and framing are the comms crate's own"),
];

/// proto method name -> the `GrpcMethod` variant that gates it. The names differ for two methods.
pub const GRPC_VARIANT_OF: &[(&str, GrpcMethod)] = &[
    ("GetVersion", GrpcMethod::GetVersion),
    ("GetPeers", GrpcMethod::GetPeers),
    ("Identify", GrpcMethod::Identify),
    ("GetNetworkStatus", GrpcMethod::GetNetworkStatus),
    ("ListConnectedPeers", GrpcMethod::ListConnectedPeers),
    ("GetNetworkState", GrpcMethod::GetNetworkState),
    ("GetViewTags", GrpcMethod::GetViewTags),
    ("GetAgcBlockTemplate", GrpcMethod::GetAgcTemplate),
    ("SubmitAgcBlock", GrpcMethod::SubmitAgcMined),
    ("SubmitAgcPayment", GrpcMethod::SubmitAgcPayment),
    ("SubmitAgcItem", GrpcMethod::SubmitAgcItem),
    ("SubmitAgcCheckpoint", GrpcMethod::SubmitAgcCheckpoint),
    ("GetAgcPaymentStatus", GrpcMethod::GetAgcPaymentStatus),
    ("GetAgcCityCounter", GrpcMethod::GetAgcCityCounter),
    ("GetAgcCityCounters", GrpcMethod::GetAgcCityCounters),
    ("GetAgcFoundation", GrpcMethod::GetAgcFoundation),
    ("GetAgcTerm", GrpcMethod::GetAgcTerm),
    ("GetAgcCityKey", GrpcMethod::GetAgcCityKey),
    ("GetAgcPublicNotes", GrpcMethod::GetAgcPublicNotes),
    ("GetAgcBlockRange", GrpcMethod::GetAgcRange),
    ("GetAgcChainHealth", GrpcMethod::GetAgcChainHealth),
    ("GetAgcTip", GrpcMethod::GetAgcTip),
    ("GetAgcEncryptedOutputs", GrpcMethod::GetAgcEncryptedOutputs),
    ("GetAgcCiphertexts", GrpcMethod::GetAgcCiphertexts),
    ("GetAgcHeaderRange", GrpcMethod::GetAgcHeaderRange),
    ("GetAgcFounderCheckpoint", GrpcMethod::GetAgcFounderCheckpoint),
];

/// The HTTP paths the table lists (for the router test in `http/server.rs`).
pub fn listed_http_routes() -> Vec<&'static str> {
    TABLE.iter().filter(|r| r.surface == Http).map(|r| r.name).collect()
}

#[cfg(test)]
mod tests {
    use std::{
        collections::BTreeSet,
        path::{Path, PathBuf},
    };

    use super::*;

    const PROTO: &str = include_str!("../../minotari_app_grpc/proto/base_node.proto");
    const HTTP_SERVER: &str = include_str!("http/server.rs");
    // Story 16.25: `t/agcsync/1` is declared in `mod.rs` and `t/agcsync/2` in `pieces.rs`: the scan reads both.
    const SYNC_MOD: &str = concat!(
        include_str!("../../../base_layer/core/src/base_node/sync/agc_sync/mod.rs"),
        "\n",
        include_str!("../../../base_layer/core/src/base_node/sync/agc_sync/pieces.rs")
    );
    const DHT_RPC: &str = include_str!("../../../comms/dht/src/rpc/mod.rs");
    const GRPC_SERVER: &str = include_str!("grpc/base_node_grpc_server.rs");
    const READINESS: &str = include_str!("grpc/readiness_grpc_server.rs");
    const METRICS: &str = include_str!("metrics.rs");
    // Story 18.16: the registration of the inherited messaging and DHT surface.
    const P2P_INIT: &str = include_str!("../../../base_layer/p2p/src/initialization.rs");
    const TARI_MESSAGE_PROTO: &str = include_str!("../../../base_layer/p2p/src/proto/message_type.proto");
    const DHT_ENVELOPE_PROTO: &str = include_str!("../../../comms/dht/src/proto/envelope.proto");
    const DHT_MOD: &str = include_str!("../../../comms/dht/src/dht.rs");
    const DHT_TASK: &str = include_str!("../../../comms/dht/src/inbound/dht_handler/task.rs");
    const TRANSPORT: &str = include_str!("../../../base_layer/p2p/src/transport.rs");
    // Story 19.14: the merge-mining port's method list (`METHODS`).
    const MERGE_MINING: &str = include_str!("merge_mining_rpc.rs");

    const WHERE: &str = "the table is `TABLE` in node/applications/agc_node/src/surface.rs: add or remove ONE row";

    /// The part of a source before its first top-level test module (`#[cfg(test)]` in column 0, then `mod`): a `#[cfg(test)]` on a field or a
    /// single item does not end the production code.
    fn non_test(src: &str) -> &str {
        let mut from = 0;
        while let Some(at) = src[from..].find("\n#[cfg(test)]\n") {
            let at = from + at;
            let next = &src[at + "\n#[cfg(test)]\n".len()..];
            if next.starts_with("mod ") || next.starts_with("pub mod ") || next.starts_with("pub(crate) mod ") {
                return &src[..at];
            }
            from = at + 1;
        }
        src
    }

    // ---- the extractors: pure functions over a source text, so a negative test can run them over a doctored copy ----

    /// The `rpc` names inside `service BaseNode { ... }`.
    fn proto_methods(src: &str) -> Vec<String> {
        let start = src.find("service BaseNode").expect("the proto has no `service BaseNode`");
        let body = &src[start..];
        let body = &body[..body.find("\n}").expect("the service is never closed")];
        body.lines()
            .map(str::trim)
            .filter_map(|l| l.strip_prefix("rpc "))
            .map(|l| l.split('(').next().unwrap().trim().to_string())
            .collect()
    }

    /// The paths of the `.route("..", get(..))` calls of the router, each of which must be a body-less GET.
    fn http_routes(src: &str) -> Vec<String> {
        let src = non_test(src);
        let mut out = Vec::new();
        for part in src.split(".route(\"").skip(1) {
            let (path, rest) = part.split_once('"').expect("an unterminated route literal");
            let call = rest.split(".route(").next().unwrap().split(".layer(").next().unwrap();
            assert!(call.trim_start().starts_with(", get("), "route `{path}` is not a plain GET: every route must be a GET with no body");
            out.push(path.to_string());
        }
        out
    }

    /// `"<id> <fn name>"` for each `#[rpc(method = N ...)]`.
    fn rpc_methods(src: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut pending: Option<String> = None;
        for line in src.lines().map(str::trim) {
            if let Some(rest) = line.strip_prefix("#[rpc(method = ") {
                let id: String = rest.chars().take_while(char::is_ascii_digit).collect();
                pending = Some(id);
            } else if let (Some(id), Some(rest)) = (&pending, line.strip_prefix("async fn ")) {
                out.push(format!("{id} {}", rest.split('(').next().unwrap().trim()));
                pending = None;
            }
        }
        out
    }

    /// `(fn name, the GrpcMethod variants its body gates on)` for each `async fn` of the non-test part of a `BaseNode` implementation.
    fn handlers(src: &str) -> Vec<(String, Vec<String>)> {
        non_test(src)
            .split("\n    async fn ")
            .skip(1)
            .map(|chunk| {
                let name = chunk.split('(').next().unwrap().trim().to_string();
                let gates = chunk
                    .split("check_method_enabled(GrpcMethod::")
                    .skip(1)
                    .map(|g| g.split(')').next().unwrap().to_string())
                    .collect();
                (name, gates)
            })
            .collect()
    }

    fn snake(camel: &str) -> String {
        let mut out = String::new();
        for (i, c) in camel.chars().enumerate() {
            if c.is_ascii_uppercase() {
                if i > 0 {
                    out.push('_');
                }
                out.push(c.to_ascii_lowercase());
            } else {
                out.push(c);
            }
        }
        out
    }

    /// The `(id, Name)` of each `<prefix><Name> = <id>;` line of a proto enum, the `0` (none) value included.
    fn proto_enum_values(src: &str, prefix: &str) -> Vec<(u32, String)> {
        src.lines()
            .map(str::trim)
            .filter_map(|l| l.strip_prefix(prefix))
            .filter(|l| l.starts_with(|c: char| c.is_ascii_uppercase()))
            .filter_map(|l| {
                let (name, id) = l.split_once('=')?;
                Some((id.trim().trim_end_matches(';').trim().parse().ok()?, name.trim().to_string()))
            })
            .collect()
    }

    /// The `ProtocolId`s the messaging protocol extension is registered under: `t/msg/0.1` from `MESSAGING_PROTOCOL_ID`, and the name of any
    /// other id handed to `MessagingProtocolExtension::new`.
    fn messaging_protocols(src: &str) -> Vec<String> {
        let src = non_test(src);
        let mut out = Vec::new();
        for part in src.split("MessagingProtocolExtension::new(").skip(1) {
            let arg: String = part.chars().skip_while(|c| c.is_whitespace()).take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            if arg == "MESSAGING_PROTOCOL_ID" {
                let decl = src.lines().find(|l| l.contains("static MESSAGING_PROTOCOL_ID")).expect("MESSAGING_PROTOCOL_ID is no longer declared");
                let id = decl.split("from_static(b\"").nth(1).and_then(|r| r.split('"').next()).expect("the id literal moved");
                out.push(id.to_string());
            } else {
                out.push(format!("<{arg}>"));
            }
        }
        out.sort();
        out.dedup();
        out
    }

    /// The layers of `Dht::inbound_middleware_layer`, in order, as the table names them.
    fn dht_layers(src: &str) -> Vec<String> {
        let src = non_test(src);
        let from = src.find("pub fn inbound_middleware_layer").expect("the inbound layer function moved");
        let body = &src[from..];
        let body = &body[..body.find("pub fn outbound_middleware_layer").expect("the outbound layer function moved")];
        body.split(".layer(")
            .skip(1)
            .map(|chunk| {
                let (head, rest) = chunk.split_once("::new(").expect("a layer that is not built by `new`");
                let ty = head.trim().rsplit("::").next().unwrap().to_string();
                if ty == "FilterLayer" {
                    let arg: String = rest.trim_start().chars().take_while(|c| !matches!(c, '(' | ')' | ',')).collect();
                    format!("{ty}({})", arg.trim().trim_start_matches("self."))
                } else {
                    ty
                }
            })
            .collect()
    }

    /// The variants of `enum TransportType`.
    fn transport_variants(src: &str) -> Vec<String> {
        let from = src.find("pub enum TransportType {").expect("TransportType moved");
        let body = &src[from..];
        let body = &body[..body.find("\n}").unwrap()];
        body.lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with("//") && !l.starts_with("#["))
            .filter_map(|l| l.strip_suffix(','))
            .map(|l| l.trim().to_string())
            .filter(|l| l.chars().all(char::is_alphanumeric))
            .collect()
    }

    /// Story 19.14: the entries of `pub const METHODS: &[&str] = &[...];` in the merge-mining module's source.
    fn merge_mining_methods(src: &str) -> Vec<String> {
        let start = src.find("pub const METHODS: &[&str] = &[").expect("merge_mining_rpc.rs no longer declares `METHODS`");
        let body = &src[start + "pub const METHODS: &[&str] = &[".len()..];
        let body = &body[..body.find("];").expect("`METHODS` is never closed")];
        body.split(',').map(|e| e.trim().trim_matches('"').to_string()).filter(|e| !e.is_empty()).collect()
    }

    /// Story 18.16: the inherited messaging and DHT surface, from its registration in code.
    fn messaging_surface(init: &str, tari_proto: &str, dht_proto: &str, dht: &str, transport: &str) -> BTreeSet<(Surface, String)> {
        let mut set = BTreeSet::new();
        set.extend(messaging_protocols(init).into_iter().map(|n| (Messaging, n)));
        set.extend(proto_enum_values(tari_proto, "TariMessageType").into_iter().filter(|(id, _)| *id != 0).map(|(id, n)| (DomainMessage, format!("{id} {n}"))));
        set.extend(proto_enum_values(dht_proto, "DhtMessageType").into_iter().map(|(id, n)| (DhtMessage, format!("{id} {n}"))));
        set.extend(dht_layers(dht).into_iter().map(|n| (DhtLayer, n)));
        set.extend(transport_variants(transport).into_iter().map(|n| (Transport, n)));
        set
    }

    /// Every `(surface, name)` the sources say is reachable.
    fn actual_surface(proto: &str, http: &str, sync: &str, dht: &str) -> BTreeSet<(Surface, String)> {
        let mut set = BTreeSet::new();
        set.extend(proto_methods(proto).into_iter().map(|n| (Grpc, n)));
        set.extend(http_routes(http).into_iter().map(|n| (Http, n)));
        set.extend(rpc_methods(sync).into_iter().map(|n| (PeerRpc, n)));
        set.extend(rpc_methods(dht).into_iter().map(|n| (DhtRpc, n)));
        // The two listeners that are one entry each: every readiness method is a stub; the scrape endpoint is one route.
        set.insert((ReadinessGrpc, "*".into()));
        set.insert((Metrics, "scrape".into()));
        set.extend(messaging_surface(P2P_INIT, TARI_MESSAGE_PROTO, DHT_ENVELOPE_PROTO, DHT_MOD, TRANSPORT));
        set.extend(merge_mining_methods(MERGE_MINING).into_iter().map(|n| (MergeMiningRpc, n)));
        set
    }

    /// `(unlisted, stale)` of `actual` against `rows`.
    fn diff(actual: &BTreeSet<(Surface, String)>, rows: &[Row]) -> (Vec<String>, Vec<String>) {
        let listed: BTreeSet<(Surface, String)> = rows.iter().map(|r| (r.surface, r.name.to_string())).collect();
        assert_eq!(listed.len(), rows.len(), "a method is listed twice; {WHERE}");
        let unlisted = actual.difference(&listed).map(|(s, n)| format!("{s:?} {n}")).collect();
        let stale = listed.difference(actual).map(|(s, n)| format!("{s:?} {n}")).collect();
        (unlisted, stale)
    }

    fn live() -> BTreeSet<(Surface, String)> {
        actual_surface(PROTO, HTTP_SERVER, SYNC_MOD, DHT_RPC)
    }

    // ---- T1 ----

    /// ⭐ Story 16.14 T1: every method the sources serve has a row, and every row names a method that exists.
    #[test]
    fn story_16_14_every_reachable_method_is_listed() {
        let (unlisted, stale) = diff(&live(), TABLE);
        assert!(unlisted.is_empty(), "methods the node serves that the surface table does not list: {unlisted:?}; {WHERE}");
        assert!(stale.is_empty(), "stale rows: methods the table lists that no longer exist: {stale:?}; {WHERE}");
    }

    /// The same check, proved to bite: a method added to each source, and a row added or removed, each fail by name. Over COPIES of the
    /// sources, never by editing the real files.
    #[test]
    fn story_16_14_the_listing_test_fails_on_an_added_method_route_rpc_id_stale_row_or_removed_row() {
        // an added proto method
        let proto = PROTO.replacen("service BaseNode {", "service BaseNode {\n  rpc BrandNewMethod(Empty) returns (Empty);", 1);
        let (u, _) = diff(&actual_surface(&proto, HTTP_SERVER, SYNC_MOD, DHT_RPC), TABLE);
        assert_eq!(u, ["Grpc BrandNewMethod"]);
        // an added route
        let http = HTTP_SERVER.replacen(".route(\"/get_agc_tip\"", ".route(\"/brand_new\", get(h))\n        .route(\"/get_agc_tip\"", 1);
        let (u, _) = diff(&actual_surface(PROTO, &http, SYNC_MOD, DHT_RPC), TABLE);
        assert_eq!(u, ["Http /brand_new"]);
        // an added peer rpc id, and an added DHT method
        let sync = format!("{SYNC_MOD}\n    #[rpc(method = 9)]\n    async fn brand_new(&self);\n");
        let (u, _) = diff(&actual_surface(PROTO, HTTP_SERVER, &sync, DHT_RPC), TABLE);
        assert_eq!(u, ["PeerRpc 9 brand_new"]);
        let dht = format!("{DHT_RPC}\n    #[rpc(method = 11)]\n    async fn brand_new(&self);\n");
        let (u, _) = diff(&actual_surface(PROTO, HTTP_SERVER, SYNC_MOD, &dht), TABLE);
        assert_eq!(u, ["DhtRpc 11 brand_new"]);
        // a removed row
        let (u, _) = diff(&live(), &TABLE[1..]);
        assert_eq!(u, [format!("{:?} {}", TABLE[0].surface, TABLE[0].name)]);
        // a stale row
        let mut rows = TABLE.to_vec();
        rows.push(row(Grpc, "NoSuchMethod", Reach, false, "x", "x"));
        let (_, s) = diff(&live(), &rows);
        assert_eq!(s, ["Grpc NoSuchMethod"]);
        // a route that is not a GET is refused by the extractor itself
        let post = HTTP_SERVER.replacen("\"/get_agc_tip\", get(", "\"/get_agc_tip\", post(", 1);
        assert!(std::panic::catch_unwind(|| http_routes(&post)).is_err(), "a non-GET route must fail the listing");
    }

    /// The `GrpcMethod` enum has 50 variants and the proto 19 methods: the other 31 are Tari's leftovers, `not served`. Every proto method is
    /// gated by exactly its mapped variant and by no other; no handler gates a variant outside the map; so enabling an unserved variant in
    /// `grpc_server_allow_methods` opens nothing (the `BaseNode` trait is generated from the proto: there is no handler to reach).
    #[test]
    fn story_16_14_the_unserved_grpc_variants_have_no_handler() {
        let proto = proto_methods(PROTO);
        let mapped: BTreeSet<&str> = GRPC_VARIANT_OF.iter().map(|(n, _)| *n).collect();
        assert_eq!(mapped, proto.iter().map(String::as_str).collect::<BTreeSet<_>>(), "GRPC_VARIANT_OF and the proto disagree; {WHERE}");
        assert_eq!(GRPC_VARIANT_OF.iter().map(|(_, v)| format!("{v:?}")).collect::<BTreeSet<_>>().len(), proto.len(), "two methods share a variant");
        for (name, variant) in GRPC_VARIANT_OF {
            assert!(GrpcMethod::ALL_VARIANTS.contains(variant), "{name}: {variant:?} is not in ALL_VARIANTS");
        }
        for (label, src) in [("grpc/base_node_grpc_server.rs", GRPC_SERVER)] {
            let hs = handlers(src);
            assert_eq!(hs.len(), proto.len(), "{label}: {} handlers for {} proto methods", hs.len(), proto.len());
            for (name, variant) in GRPC_VARIANT_OF {
                let (_, gates) = hs.iter().find(|(h, _)| *h == snake(name)).unwrap_or_else(|| panic!("{label}: no handler `{}` for {name}", snake(name)));
                assert_eq!(gates, &[format!("{variant:?}")], "{label}: handler of {name} must gate exactly on {variant:?}");
            }
        }
        let readiness = handlers(READINESS);
        assert_eq!(readiness.len(), proto.len(), "the readiness listener implements every method");
        let src = non_test(READINESS);
        for token in ["chain_model", "driver", "check_method_enabled"] {
            assert!(!src.contains(token), "the readiness stubs reach `{token}`: they must change and read nothing");
        }
        let unserved: Vec<GrpcMethod> = GrpcMethod::ALL_VARIANTS.iter().copied().filter(|v| !GRPC_VARIANT_OF.iter().any(|(_, m)| m == v)).collect();
        assert_eq!(unserved.len(), GrpcMethod::ALL_VARIANTS.len() - proto.len(), "not-served count");
        assert!(unserved.contains(&GrpcMethod::CheckForUpdates), "the updater's method is a not-served leftover that an old config may still name");
    }

    // ---- T2 ----

    /// The rows the rule refuses: a state-changing or unbounded method, reachable by anyone but the operator, with no budget or no test.
    fn rule_violations(rows: &[Row]) -> Vec<String> {
        rows.iter()
            .filter(|r| (r.changes_state || r.budget.is_empty()) && r.caller != Operator)
            .filter(|r| r.budget.is_empty() || r.test.is_empty())
            .map(|r| format!("{:?} {} (budget {:?}, test {:?})", r.surface, r.name, r.budget, r.test))
            .collect()
    }

    fn node_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                if p.file_name().is_some_and(|n| n == "target" || n == ".git") {
                    continue;
                }
                rs_files(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }

    #[test]
    fn story_16_14_no_state_changing_or_unbounded_method_is_open_without_a_budget_and_a_test() {
        let v = rule_violations(TABLE);
        assert!(v.is_empty(), "open without a budget and a named test: {v:?}; {WHERE}");
        // the rule bites
        let bad = [
            row(Grpc, "A", Reach, true, "", "t"),
            row(Grpc, "B", AnyPeer, true, "x", ""),
            row(Grpc, "C", AnyPeer, false, "", ""),
        ];
        assert_eq!(rule_violations(&bad).len(), 3);
        assert!(rule_violations(&[row(Grpc, "D", Operator, true, "", "")]).is_empty(), "the operator's own method is exempt");

        // the state-changing set is pinned: reclassifying a method is a decision, not a drive-by
        let changing: BTreeSet<&str> = TABLE.iter().filter(|r| r.changes_state).map(|r| r.name).collect();
        assert_eq!(
            changing,
            BTreeSet::from([
                "SubmitAgcBlock",
                "SubmitAgcPayment",
                "SubmitAgcItem",
                "SubmitAgcCheckpoint",
                "7 submit_agc_item",
                "8 push_agc_block",
                "9 push_agc_compact_block",
                // Story 18.16: the messaging protocol and the join write the peer database
                "t/msg/0.1",
                "1 Join",
                // Story 19.14 listed it as changing state; Story 19.15 serves it: it applies a block
                "merge_mining_submit_solution"
            ])
        );
        for r in TABLE.iter().filter(|r| r.surface == Http) {
            assert!(!r.changes_state, "{}: an HTTP route is a read", r.name);
        }

        // every named test exists
        let mut files = Vec::new();
        rs_files(&node_root(), &mut files);
        let sources: Vec<String> = files.iter().filter_map(|p| std::fs::read_to_string(p).ok()).collect();
        for r in TABLE.iter().filter(|r| !r.test.is_empty()) {
            let needle = format!("fn {}(", r.test);
            assert!(sources.iter().any(|s| s.contains(&needle)), "{} {}: the named test `{}` does not exist; {WHERE}", format!("{:?}", r.surface), r.name, r.test);
        }
    }

    // ---- T3 ----

    /// Every `Origin::Local` mention and every call of a `Local` wrapper of `AgcMempool` in the non-test part of `src`. A call on a `driver` is
    /// the host's verb, which takes the sender and yields `Origin::Peer`; any other receiver of these names is the mempool's own `Local` wrapper.
    fn local_origin_uses(src: &str) -> Vec<String> {
        let src = non_test(src);
        let mut out = Vec::new();
        for (i, line) in src.lines().enumerate() {
            if line.trim_start().starts_with("//") {
                continue;
            }
            if line.contains("Origin::Local") {
                out.push(format!("line {}: {}", i + 1, line.trim()));
            }
            for call in [".submit(", ".submit_item(", ".submit_foundation(", ".submit_term("] {
                let mut from = 0;
                while let Some(at) = line[from..].find(call) {
                    let at = from + at;
                    let receiver: String =
                        line[..at].chars().rev().take_while(|c| c.is_alphanumeric() || *c == '_').collect::<Vec<_>>().into_iter().rev().collect();
                    if receiver != "driver" {
                        out.push(format!("line {}: {}", i + 1, line.trim()));
                    }
                    from = at + call.len();
                }
            }
        }
        out
    }

    fn network_facing_files() -> Vec<PathBuf> {
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut files = Vec::new();
        for dir in ["src/grpc", "src/http"] {
            rs_files(&here.join(dir), &mut files);
        }
        for f in std::fs::read_dir(here.join("src")).unwrap().flatten() {
            let p = f.path();
            if p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("agc_") && n.ends_with(".rs")) {
                files.push(p);
            }
        }
        let core = here.join("../../base_layer/core/src");
        rs_files(&core.join("base_node/sync/agc_sync"), &mut files);
        files.push(core.join("chain_storage/agc_selector.rs"));
        files
    }

    /// ⭐ Story 16.14 T3(a): no non-test code on a network path yields `Origin::Local`.
    #[test]
    fn story_16_14_no_origin_local_on_a_network_path() {
        let files = network_facing_files();
        assert!(files.len() > 15, "the scan found only {} files: a path moved", files.len());
        for p in &files {
            if p.file_name().is_some_and(|n| n == "agc_payment_e2e.rs") {
                continue; // a test module as a whole (`#[cfg(test)] mod agc_payment_e2e;` in grpc/mod.rs)
            }
            let src = std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            let uses = local_origin_uses(&src);
            assert!(uses.is_empty(), "{} names Origin::Local or a `Local` mempool wrapper on a network path: {uses:?}", p.display());
        }
        // the host's own entry takes the caller's key as an `Origin::Peer`
        let selector = std::fs::read_to_string(node_root().join("base_layer/core/src/chain_storage/agc_selector.rs")).unwrap();
        assert!(non_test(&selector).contains("Origin::Peer("), "agc_selector.rs no longer admits through Origin::Peer");
        // the scanner bites
        assert_eq!(local_origin_uses("fn f(){ mempool.submit(x); }\nfn g(){ let o = Origin::Local; }").len(), 2);
        assert!(local_origin_uses("fn f(){ driver.submit_item(k, w, sender); }\n#[cfg(test)]\nmod t { fn x(){ m.submit(1); } }").is_empty());
    }

    /// ⭐ Story 16.14 T3(c): there is no proxy in `agc_node`. The listeners are gRPC, the readiness gRPC, HTTP and metrics, each in the table, and
    /// none of their code is a client of another listener.
    #[test]
    fn story_16_14_no_listener_forwards_a_request_to_another() {
        for s in [Grpc, ReadinessGrpc, Http, Metrics, MergeMiningRpc] {
            assert!(TABLE.iter().any(|r| r.surface == s), "{s:?} has no row");
        }
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut files = Vec::new();
        rs_files(&here.join("src/grpc"), &mut files);
        rs_files(&here.join("src/http"), &mut files);
        files.push(here.join("src/metrics.rs"));
        files.push(here.join("src/merge_mining_rpc.rs"));
        for p in files {
            // A file that is a test module as a whole (declared `#[cfg(test)] mod` in grpc/mod.rs).
            if p.file_name().is_some_and(|n| n == "agc_payment_e2e.rs") {
                continue;
            }
            let src = std::fs::read_to_string(&p).unwrap();
            let src = non_test(&src);
            for token in ["BaseNodeClient", "reqwest", "hyper::client", "hyper_util::client", "Endpoint::from", "Channel::from", "Client::new("] {
                assert!(!src.contains(token), "{} names `{token}`: a listener must not forward a request", p.display());
            }
        }
        // the metrics endpoint is a pull endpoint that serves only a registry
        assert!(METRICS.contains("with_scrape_server"), "the scrape endpoint moved; re-read this row");
    }

    /// ⭐ Story 19.14 test 24: the merge-mining port's methods are read from its source and each has a row whose named test exists; a fourth method added to
    /// `METHODS` without a row turns the listing red, and a row for a method the module does not list is stale.
    #[test]
    fn story_19_14_every_row_of_the_surface_has_its_test_and_a_fourth_method_turns_the_listing_red() {
        let parsed = merge_mining_methods(MERGE_MINING);
        assert_eq!(parsed, crate::merge_mining_rpc::METHODS.iter().map(|m| m.to_string()).collect::<Vec<_>>(), "the parser reads the real list");
        assert_eq!(parsed.len(), 3);
        let rows: Vec<&Row> = TABLE.iter().filter(|r| r.surface == MergeMiningRpc).collect();
        assert_eq!(rows.len(), 3);
        for r in &rows {
            assert!(parsed.iter().any(|m| m == r.name), "{} has a row but is not a method of the port", r.name);
            // the submit's row names Story 19.15's test (the story that serves it)
            let story = if r.name == "merge_mining_submit_solution" { "story_19_15_" } else { "story_19_14_" };
            assert!(!r.budget.is_empty() && r.test.starts_with(story), "{}: budget {:?}, test {:?}", r.name, r.budget, r.test);
            assert!(MERGE_MINING.contains(&format!("fn {}(", r.test)), "{}: the named test `{}` is not in merge_mining_rpc.rs", r.name, r.test);
            assert_eq!(r.caller, Reach, "the operator chooses the bind; anyone who reaches it may call");
        }
        let submit = rows.iter().find(|r| r.name == "merge_mining_submit_solution").unwrap().budget;
        for bound in ["SUBMIT_IN_FLIGHT 1", "SUBMIT_RATE 2", "MERGE_MINING_RPC_MAX_SUBMIT_BODY 600,000", "MAX_SUBMIT_BLOB_BYTES 262,144", "MAX_AUX_PROOF_LEN 31"] {
            assert!(submit.contains(bound), "the submit's row names {bound}: {submit}");
        }
        // a fourth method added to the module without a row
        let added = MERGE_MINING.replacen("pub const METHODS: &[&str] = &[", "pub const METHODS: &[&str] = &[\"merge_mining_brand_new\", ", 1);
        let mut actual = live();
        actual.extend(merge_mining_methods(&added).into_iter().map(|n| (MergeMiningRpc, n)));
        let (u, s) = diff(&actual, TABLE);
        assert_eq!((u, s), (vec!["MergeMiningRpc merge_mining_brand_new".to_string()], Vec::<String>::new()));
        // a method removed from the module leaves its row stale
        let removed = MERGE_MINING.replacen("\"merge_mining_submit_solution\"", "", 1);
        let actual: BTreeSet<(Surface, String)> = live()
            .into_iter()
            .filter(|(s, _)| *s != MergeMiningRpc)
            .chain(merge_mining_methods(&removed).into_iter().map(|n| (MergeMiningRpc, n)))
            .collect();
        let (_, s) = diff(&actual, TABLE);
        assert_eq!(s, ["MergeMiningRpc merge_mining_submit_solution"]);
    }

    // ---- T5(a) ----

    fn updater_tokens(src: &str) -> Vec<&'static str> {
        let src = non_test(src);
        ["SoftwareUpdaterService", "SoftwareUpdaterHandle", "software_updater", "update_notifier", "check_for_updates", "CheckForUpdates", ".auto_update"]
            .into_iter()
            .filter(|t| src.contains(t))
            .collect()
    }

    /// ⭐ Story 16.14 T5(a) (DW-631): the updater does not come back. The check reads the code that would start it or show its notice; the
    /// removal is code, not a feature flag, so this covers every profile. (`grpc_method.rs` and `config.rs` keep a name each so an operator's
    /// old config file still parses; they start nothing, and the process test file `story_16_14_no_updater.rs` proves the binary.)
    #[test]
    fn story_16_14_no_updater_in_the_nodes_non_test_code() {
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut files = Vec::new();
        rs_files(&here.join("src"), &mut files);
        for p in files {
            let name = p.file_name().unwrap().to_str().unwrap();
            if name == "surface.rs" || name == "grpc_method.rs" || name == "config.rs" {
                continue;
            }
            let src = std::fs::read_to_string(&p).unwrap();
            let found = updater_tokens(&src);
            assert!(found.is_empty(), "{} names {found:?}: the software updater is back (Story 16.14, DW-631: delete, do not re-key)", p.display());
        }
        assert!(!here.join("src/commands/command/check_for_updates.rs").exists(), "the check-for-updates command file is back");
        // config.rs keeps the struct parseable and nothing else: no start-up code reads it
        let cfg = std::fs::read_to_string(here.join("src/config.rs")).unwrap();
        assert!(!non_test(&cfg).contains("SoftwareUpdater"), "config.rs names the updater service");
        // the check bites
        assert_eq!(updater_tokens("let h = ctx.software_updater();"), ["software_updater"]);
        assert!(updater_tokens("ok\n#[cfg(test)]\nmod t { fn f(){ software_updater } }").is_empty());
    }

    // ---- Story 18.16: the inherited messaging and DHT surface ----

    fn messaging_live() -> BTreeSet<(Surface, String)> {
        messaging_surface(P2P_INIT, TARI_MESSAGE_PROTO, DHT_ENVELOPE_PROTO, DHT_MOD, TRANSPORT)
    }

    fn only(set: &BTreeSet<(Surface, String)>, surfaces: &[Surface]) -> BTreeSet<(Surface, String)> {
        set.iter().filter(|(s, _)| surfaces.contains(s)).cloned().collect()
    }

    const MESSAGING_SURFACES: [Surface; 5] = [Messaging, DomainMessage, DhtMessage, DhtLayer, Transport];

    /// ⭐ Story 18.16 T1 (M0, M1): every inherited messaging and DHT handler found in the registration has a row. The registration is read from the
    /// sources: the protocol id handed to `MessagingProtocolExtension::new`, every `TariMessageType` and `DhtMessageType` of the two protos, every
    /// layer of the inbound DHT pipeline and every `TransportType`.
    #[test]
    fn every_inherited_messaging_and_dht_handler_is_in_the_inventory() {
        let (unlisted, _) = diff(&messaging_live(), TABLE);
        assert!(unlisted.is_empty(), "inherited messaging or DHT handlers the table does not list: {unlisted:?}; {WHERE}");
        let found = messaging_live();
        assert!(found.len() >= 35, "the scan found only {} items: a source moved", found.len());
        for must in [(Messaging, "t/msg/0.1"), (DhtMessage, "1 Join"), (DhtMessage, "20 SafRequestMessages"), (DhtLayer, "ForwardLayer"), (DomainMessage, "1 PingPong"), (Transport, "Tor")] {
            assert!(found.contains(&(must.0, must.1.to_string())), "the scan no longer finds {must:?}");
        }
        // every type the inbound handler dispatches is listed and is not switched off
        for arm in dispatched_dht_types() {
            let row = TABLE.iter().find(|r| r.surface == DhtMessage && r.name.ends_with(&format!(" {arm}"))).unwrap_or_else(|| panic!("the handler dispatches {arm}, which has no row; {WHERE}"));
            assert!(!OFF.iter().any(|(s, n)| *s == DhtMessage && *n == row.name), "{arm} is dispatched by the handler and listed as switched off");
        }
        // the scan bites: an added handler of each kind is found unlisted
        let init = P2P_INIT.replacen("MessagingProtocolExtension::new(", "MessagingProtocolExtension::new(\n        OTHER_PROTOCOL_ID.clone(),\n    )\n    .x(MessagingProtocolExtension::new(", 1);
        let (u, _) = diff(&messaging_surface(&init, TARI_MESSAGE_PROTO, DHT_ENVELOPE_PROTO, DHT_MOD, TRANSPORT), TABLE);
        assert_eq!(u, ["Messaging <OTHER_PROTOCOL_ID>"]);
        let tari = format!("{TARI_MESSAGE_PROTO}\n    TariMessageTypeBrandNew = 99;\n");
        let (u, _) = diff(&messaging_surface(P2P_INIT, &tari, DHT_ENVELOPE_PROTO, DHT_MOD, TRANSPORT), TABLE);
        assert_eq!(u, ["DomainMessage 99 BrandNew"]);
        let dht_proto = DHT_ENVELOPE_PROTO.replacen("DhtMessageTypeJoin = 1;", "DhtMessageTypeJoin = 1;\n    DhtMessageTypeBrandNew = 30;", 1);
        let (u, _) = diff(&messaging_surface(P2P_INIT, TARI_MESSAGE_PROTO, &dht_proto, DHT_MOD, TRANSPORT), TABLE);
        assert_eq!(u, ["DhtMessage 30 BrandNew"]);
        let dht = DHT_MOD.replacen(".layer(ForwardLayer::new(", ".layer(NewLayer::new(Default::default()))\n            .layer(ForwardLayer::new(", 1);
        let (u, _) = diff(&messaging_surface(P2P_INIT, TARI_MESSAGE_PROTO, DHT_ENVELOPE_PROTO, &dht, TRANSPORT), TABLE);
        assert_eq!(u, ["DhtLayer NewLayer"]);
        let tr = TRANSPORT.replacen("    Socks5,\n", "    Socks5,\n    Carrier,\n", 1);
        let (u, _) = diff(&messaging_surface(P2P_INIT, TARI_MESSAGE_PROTO, DHT_ENVELOPE_PROTO, DHT_MOD, &tr), TABLE);
        assert_eq!(u, ["Transport Carrier"]);
    }

    /// ⭐ Story 18.16 T1 (M2): a row for a handler that no longer exists fails, and the existing 16.14 test reads the same table.
    #[test]
    fn a_listed_handler_that_no_longer_exists_fails() {
        let (_, stale) = diff(&messaging_live(), TABLE);
        assert!(stale.is_empty() || stale.iter().all(|s| !MESSAGING_SURFACES.iter().any(|m| s.starts_with(&format!("{m:?} ")))), "stale rows: {stale:?}; {WHERE}");
        for s in MESSAGING_SURFACES {
            let mut rows = TABLE.to_vec();
            rows.push(row(s, "NoSuchHandler", Reach, false, "x", "x"));
            let (_, st) = diff(&live(), &rows);
            assert_eq!(st, [format!("{s:?} NoSuchHandler")]);
        }
        // a handler dropped from a source (the join type removed from the proto) leaves a stale row
        let dht_proto = DHT_ENVELOPE_PROTO.replacen("DhtMessageTypeJoin = 1;", "", 1);
        let (_, st) = diff(&messaging_surface(P2P_INIT, TARI_MESSAGE_PROTO, &dht_proto, DHT_MOD, TRANSPORT), TABLE);
        assert!(st.contains(&"DhtMessage 1 Join".to_string()), "{st:?}");
        // every OFF entry names a row
        for (s, n) in OFF {
            assert!(TABLE.iter().any(|r| r.surface == *s && r.name == *n), "OFF names a row the table does not have: {s:?} {n}");
        }
    }

    /// The `DhtMessageType::X =>` arms of the handler's dispatch (non-test code of `task.rs`).
    fn dispatched_dht_types() -> Vec<String> {
        non_test(DHT_TASK)
            .lines()
            .map(str::trim)
            .filter_map(|l| l.strip_prefix("DhtMessageType::"))
            .filter_map(|l| l.split_once(" =>"))
            .map(|(n, _)| n.to_string())
            .collect()
    }

    /// Every non-test mention of `get_subscription(TariMessageType::X`, as the names X, across the node's crates.
    fn subscribed_domain_types() -> BTreeSet<String> {
        let mut files = Vec::new();
        rs_files(&node_root(), &mut files);
        let mut out = BTreeSet::new();
        for p in files {
            let Ok(src) = std::fs::read_to_string(&p) else { continue };
            for part in non_test(&src).split(".get_subscription(").skip(1) {
                let arg = part.trim_start();
                let name = arg.strip_prefix("TariMessageType::").unwrap_or_else(|| panic!("{} subscribes to something that is not a `TariMessageType::` literal: {}", p.display(), &arg[..arg.len().min(40)]));
                out.insert(name.chars().take_while(|c| c.is_alphanumeric()).collect());
            }
        }
        out
    }

    /// Story 18.16 T2: the one domain message with a subscriber is the liveness ping.
    #[test]
    fn ping_pong_is_the_only_subscribed_domain_message() {
        assert_eq!(subscribed_domain_types(), BTreeSet::from(["PingPong".to_string()]), "a new subscriber is a new handler a peer can reach: give it a row and take it out of OFF");
    }

    /// ⭐ Story 18.16 T2 (M3): each handler listed as switched off is not registered, shown from code and from the default configuration.
    #[test]
    fn a_switched_off_handler_is_not_registered() {
        use tari_comms_dht::envelope::DhtMessageType;
        let subscribed = subscribed_domain_types();
        let layers = dht_layers(DHT_MOD);
        let default = crate::config::BaseNodeConfig::default();
        let loaded = {
            let cfg = config::Config::builder().build().unwrap();
            <crate::config::BaseNodeConfig as tari_common::DefaultConfigLoader>::load_from(&cfg).expect("an empty config loads")
        };
        for (surface, name) in OFF {
            let variant = name.split_once(' ').map_or(*name, |(_, v)| v);
            match surface {
                DhtMessage => {
                    let t = match variant {
                        "SafRequestMessages" => DhtMessageType::SafRequestMessages,
                        "SafStoredMessages" => DhtMessageType::SafStoredMessages,
                        other => panic!("OFF lists the DHT type {other}: teach this test how to show it is not registered"),
                    };
                    // not registered: the first filter refuses it before decryption, and no handler arm dispatches it
                    assert!(tari_comms_dht::is_unsupported_saf_message_type(t), "{name} is not refused at the front of the pipeline");
                    assert!(!dispatched_dht_types().iter().any(|a| a == variant), "{name} has a dispatch arm");
                    let filter = layers.iter().position(|l| l == "FilterLayer(unsupported_saf_messages_filter)").expect("the saf filter layer is gone");
                    assert!(filter < layers.iter().position(|l| l == "DecryptionLayer").unwrap() && filter < layers.iter().position(|l| l == "DhtHandlerLayer").unwrap(), "the saf filter must run before decryption and the handler");
                },
                DhtLayer => {
                    assert_eq!(*name, "ForwardLayer", "OFF lists the layer {name}: teach this test");
                    for (label, cfg) in [("default", &default), ("loaded from an empty config", &loaded)] {
                        assert!(!cfg.p2p.dht.enable_forwarding, "forwarding is on in the {label} configuration");
                    }
                    assert!(non_test(DHT_MOD).contains("self.config.enable_forwarding"), "the forward layer is no longer switched by `enable_forwarding`");
                },
                DomainMessage => {
                    assert!(!subscribed.contains(variant), "{name} has a subscriber, so it is registered");
                },
                Transport => {
                    let t = match variant {
                        "Tor" => tari_p2p::TransportType::Tor,
                        "TorTcp" => tari_p2p::TransportType::TorTcp,
                        "TcpTor" => tari_p2p::TransportType::TcpTor,
                        "Socks5" => tari_p2p::TransportType::Socks5,
                        other => panic!("OFF lists the transport {other}: teach this test"),
                    };
                    for (label, cfg) in [("default", &default), ("loaded from an empty config", &loaded)] {
                        assert_ne!(cfg.p2p.transport.transport_type, t, "{name} is the transport of the {label} configuration");
                        assert_eq!(cfg.p2p.transport.transport_type, tari_p2p::TransportType::Tcp, "the {label} transport is not plain TCP");
                        assert!(!cfg.p2p.transport.is_tor(), "the {label} configuration starts a hidden service");
                    }
                },
                other => panic!("OFF lists a {other:?} row: teach this test"),
            }
        }
        // the start-up code still starts the hidden service only for a transport that uses one
        let boot = include_str!("bootstrap.rs");
        assert!(boot.contains("if p2p_config.transport.transport_type.uses_tor_hidden_service()"), "bootstrap.rs changed how it decides on the hidden service");
        // M4, the positive control: the handlers peer discovery needs are dispatched
        assert_eq!(dispatched_dht_types().into_iter().collect::<BTreeSet<_>>(), BTreeSet::from(["Join".to_string(), "Discovery".to_string(), "DiscoveryResponse".to_string()]));
    }

    /// ⭐ Story 20.17 (D-834, AGC-09 N-6, E11, E12): the inherited peer gossip a stranger can still send is off or bounded, from the configuration
    /// and from the sources: this node broadcasts no Join, carries none on and answers no Discovery; `t/dht/1` is registered once; the flood count
    /// is moved to a message's signer after the signature is checked and the message is known not to be a repeat.
    #[test]
    fn story_20_17_the_inherited_peer_gossip_is_off_or_bounded() {
        let default = crate::config::BaseNodeConfig::default();
        let loaded = {
            let cfg = config::Config::builder().build().unwrap();
            <crate::config::BaseNodeConfig as tari_common::DefaultConfigLoader>::load_from(&cfg).expect("an empty config loads")
        };
        for (label, cfg) in [("default", &default), ("loaded from an empty config", &loaded)] {
            assert!(!cfg.p2p.dht.auto_join, "this node broadcasts a Join in the {label} configuration");
            assert!(!cfg.p2p.dht.propagate_joins, "this node carries a stranger's Join on in the {label} configuration");
            assert!(!cfg.p2p.dht.answer_discovery, "this node answers a stranger's Discovery in the {label} configuration");
        }
        // the switches are what the handler reads
        let task = non_test(DHT_TASK);
        assert!(task.contains("self.config.propagate_joins") && task.contains("self.config.answer_discovery"), "the handler no longer reads its two switches");
        // the positive control stays: the join, the discovery and its response are still dispatched, so the switches are what turns them off
        assert_eq!(dispatched_dht_types().into_iter().collect::<BTreeSet<_>>(), BTreeSet::from(["Join".to_string(), "Discovery".to_string(), "DiscoveryResponse".to_string()]));

        // `t/dht/1` is registered exactly once, on agc_node's own server
        let boot = include_str!("bootstrap.rs");
        let registrations = |src: &str| non_test(src).matches("add_service(dht.rpc_service())").count();
        assert_eq!(registrations(P2P_INIT), 0, "tari_p2p registers the DHT RPC service again, on a server with the default limits");
        assert_eq!(registrations(boot), 1, "the DHT RPC service must be registered exactly once in agc_node");
        assert_eq!(registrations(boot) + registrations(P2P_INIT), 1);

        // the flood count: first, before anything is decoded; then moved to the signer after the signature and the de-duplication
        let layers = dht_layers(DHT_MOD);
        let at = |name: &str| layers.iter().position(|l| l == name).unwrap_or_else(|| panic!("the layer {name} is gone: {layers:?}"));
        assert_eq!(at("MetricsLayer"), 0);
        assert!(at("DecryptionLayer") < at("DedupLayer") && at("DedupLayer") < at("RelayedMetricsLayer"), "the relayed count must follow the signature check and the de-duplication (a replay must not be charged to its signer): {layers:?}");

        // the budget of get_peers is the one the row states
        let row = TABLE.iter().find(|r| r.surface == DhtRpc && r.name == "10 get_peers").unwrap();
        assert!(row.budget.contains(&format!("GET_PEERS_CALLS_PER_WINDOW {}", tari_comms_dht::GET_PEERS_CALLS_PER_WINDOW)), "the get_peers row names another number of calls than the code");
        assert!(row.budget.contains(&format!("GET_PEERS_WINDOW {} s", tari_comms_dht::GET_PEERS_WINDOW.as_secs())));
        assert!(row.budget.contains(&format!("FIRST_CONTACT_PEER_ROWS {}", tari_comms_dht::FIRST_CONTACT_PEER_ROWS)), "the get_peers row names another first-contact bound than the code");
        assert!(row.budget.contains("GET_PEERS_MAX_TRACKED_PEERS 1,000") && tari_comms_dht::GET_PEERS_MAX_TRACKED_PEERS == 1_000);
    }

    /// Story 18.16 T3 (M5): each remaining handler has a decoder fuzz target in `fuzz/targets.tsv`, or a stated reason.
    #[test]
    fn every_remaining_handler_has_a_fuzz_target_or_a_stated_reason() {
        let tsv = std::fs::read_to_string(node_root().join("../fuzz/targets.tsv")).expect("fuzz/targets.tsv");
        let targets: BTreeSet<&str> = tsv.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split('\t').next()).collect();
        assert!(targets.contains("relay_fetch"), "fuzz/targets.tsv was not read");
        for r in TABLE.iter().filter(|r| MESSAGING_SURFACES.contains(&r.surface)) {
            if OFF.iter().any(|(s, n)| *s == r.surface && *n == r.name) {
                assert!(!FUZZ.iter().any(|(s, n, _)| *s == r.surface && *n == r.name), "{:?} {} is switched off and has no decoder to fuzz", r.surface, r.name);
                continue;
            }
            let (_, _, how) = FUZZ.iter().find(|(s, n, _)| *s == r.surface && *n == r.name).unwrap_or_else(|| panic!("{:?} {}: no fuzz target and no stated reason in FUZZ; {WHERE}", r.surface, r.name));
            if let Some(t) = how.strip_prefix("target: ") {
                assert!(targets.contains(t), "{:?} {}: the fuzz target `{t}` is not in fuzz/targets.tsv", r.surface, r.name);
            } else {
                assert!(how.starts_with("reason: ") && how.len() > 20, "{:?} {}: `{how}` is neither `target: <name>` nor a stated reason", r.surface, r.name);
            }
        }
        for (s, n, _) in FUZZ {
            assert!(TABLE.iter().any(|r| r.surface == *s && r.name == *n), "FUZZ names a row the table does not have: {s:?} {n}");
        }
    }
}
