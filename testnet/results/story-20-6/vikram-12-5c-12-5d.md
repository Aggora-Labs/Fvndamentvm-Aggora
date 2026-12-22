# Story 20.6: Vikram attacks Stories 12.5c and 12.5d as they stand (read only, 2026-12-10, at `ab2b0c03`)

Read by a separate read-only agent loading `agc-agent-tari-expert` (Vikram): it wrote nothing, ran nothing, built nothing and kept no sanctum, and returned its report as text. The dev session of Story 20.6 re-read every `file:line` below at `ab2b0c03` and wrote this file; nothing the agent returned failed to resolve, so nothing was dropped (two line numbers corrected: the tokio-util reservation is at `length_delimited.rs:555`, not `:559`; the 64-stream queue is `MAX_QUEUED_INBOUND_STREAMS` at `yamux.rs:542`, not `:534`). The two stories were never attacked before (an internal security record (not published):45`). Not external review (I-9). A clearance here means "I did not find a way in", never "safe". `[CANDIDATE]`.

## The answer

Most of the 12.5c and 12.5d hardening still holds at `ab2b0c03`, including where Stories 18.7, 20.12b, 20.17, 20.18 and 20.28 changed the code around it. Two medium gaps were found by reading: the RPC server's global limit of 32 pending handshakes is checked before the server asks who the peer is, so strangers can fill it and lock out the peers the node chose (V20.6-1); and since Story 20.17 the DHT flood metrics keep one entry per signing identity for an hour, so the table grows with an attacker's free keys, not with connections (V20.6-2). One low (V20.6-3). The golden fixtures have not changed since they were committed, and they still pin struct encodings and constants, not the bytes the RPC and DHT send paths emit (DW-460 stands). V12.5e-1 still stands by reading (`dedup_cache.rs:240`).

## Findings

| id | severity | where (re-read at `ab2b0c03`) | ledger | evidence |
|---|---|---|---|---|
| V20.6-1 | medium | `node/comms/core/src/protocol/rpc/server/mod.rs:711` (global pending-handshake check, before `decide_session`/`classify_peer` at `:722`, `:779` and the reserve at `:820-821`); `:701` (per-peer check keyed on a free node id); `:436`, `:439`, `:445` (10 s, 32, 4); `node/applications/agc_node/src/bootstrap.rs:298-312` (neither limit set) | DW-2267, `owner: server` | by reading, not run |
| V20.6-2 | medium | `node/comms/dht/src/connectivity/metrics.rs:130-151` (`move_message_received` inserts an entry for the signer); `node/comms/dht/src/inbound/metrics.rs:130-133`; `metrics.rs:45`, `:49`, `:237` (prune at max(1 h, timespan)); `node/comms/dht/src/connectivity/mod.rs:397-407`, `:533-538` | DW-2268, `owner: server` | by reading; failing test written as text, expected red, run OWED: an internal security record (not published) |
| V20.6-3 | low | `node/comms/core/src/protocol/messaging/inbound.rs:320-322` (the documented blind spot); `node/comms/core/src/protocol/messaging/protocol.rs:106` (`MAX_FRAME_LENGTH` 8 MiB); tokio-util 0.7.18 `src/codec/length_delimited.rs:555` (`src.reserve`) | DW-2269, `owner: trigger-only` | by reading, not measured |
| V12.5e-1 (filed now) | low (medium if an unsigned message has a non-idempotent handler: not traced) | `node/comms/dht/src/dedup/dedup_cache.rs:240` (`for is_signed in [false, true]`, unchanged) | DW-2266, `owner: trigger-only` | the 12.5e repro, red at 12.5e: an internal security record (not published) |

**V20.6-1.** With 4 source addresses (IPv4, or 4 IPv6 /64s of one /48, since `per_source_key` buckets by /64: `node/comms/core/src/connection_manager/listener.rs:376-389`), two free node ids each and 4 RPC substreams a connection that never send the client handshake, the attacker holds all 32 pending-handshake slots (`sessions_for_address` counts accepted pending ones, `server/mod.rs:925-938`, so each address may hold 8). Each slot lasts 10 s and costs nothing to renew. Every other new RPC substream, dialled and proven peers included, is refused at `:711` by `reject_at_capacity` before it is classified, so the node opens no new sync, compact-fetch or relay session for anyone. Story 18.7 reserved session slots, not handshake slots. Fix shape (not built): cap pending handshakes per source address, or reserve part of the 32 for priority peers (classify first, with DW-1126 in mind), or a shorter handshake timeout for an inbound stranger.

**V20.6-2.** 12.5c's port of Tari PR 8110 bounded each entry's preallocation on the premise that entries scale with connections. Story 20.17 counts a relayed first-seen message against its signer, and any key can sign. One relay under its relayed limit (11,999 a minute against 1,000 x 12) passing messages signed by fresh keys creates about 720,000 entries an hour (about 100 B each: an estimate, not measured), and each flood check walks the map. The real ceiling is DHT inbound throughput (signature checks), not measured. Fix shape (not built): signer entries in a separately capped LRU, or pruned after the flood timespan, and never a series for a signer that is not connected.

**V20.6-3.** One complete frame and a 4-byte header announcing 8 MiB in one write, then silence: neither the first-frame nor the stall rule fires, and Story 20.12b's 300 s frame limit does not cover it (the idle half is the blind spot DW-456's reason names). New: the codec reserves the declared length on parsing the header, up to 8 MiB a session over up to 500 inbound connections; likely virtual, not resident. Not measured.

## Each hardening item of 12.5c and 12.5d at `ab2b0c03`

**12.5c.**
- Decode budget (Tari PR 8095): holds. Server requests budgeted by the generated code (`node/comms/rpc_macros/src/generator.rs:113`), client responses by `node/comms/core/src/protocol/rpc/client/mod.rs:170`, `:195`; the walker `node/comms/core/src/decode_budget.rs:184-255`; DHT bodies `node/comms/dht/src/inbound/decryption.rs:412`; `DhtEnvelope::decode` (`node/comms/dht/src/inbound/deserialize.rs:102`) unbudgeted but `DhtHeader` has no repeated or message field. DW-453 (the 16,384 default unaudited) stands.
- Handshakes off the accept loop: holds, with V20.6-1 as its gap. Spawned with a timeout (`server/mod.rs:943-1001`); capacity refusals spawned (`:733-760`); `decide_session` still awaits `classify_peer` in the loop (DW-1126, open).
- Yamux under back-pressure (PRs 8089, 8090): holds (`node/comms/core/src/multiplexing/yamux.rs:542`, `:734`, `:770`; `:67`, `:76`; watchdog `:260`, `:264`). DW-452 stands. Memory across connections is bounded only per connection (64 MiB x 500 inbound, in theory); no way found to pin unread data.
- RPC client's bound on what a sync peer makes it hold (PR 8108): holds (`client/mod.rs:96`, `:797`: 32 MiB of buffered responses a request plus one 6 MiB frame).
- Culled sessions free their slot (PR 8118): holds (`server/mod.rs:205`, `:210`, `:1091-1104`). Cull mode is off by default.
- DHT flood-ban metrics preallocation (PR 8110): holds as ported (`node/comms/dht/src/connectivity/metrics.rs:116-121`, lazy series); changed by Story 20.17 into per-signer entries (V20.6-2). DW-454 stands.

**12.5d.**
- Messaging queues (PR 8125): holds. Outbound per peer, node-wide and while dialling (`node/comms/core/src/protocol/messaging/protocol.rs:75-99`); inbound a shared channel of 64, 4 in flight a session (`extension.rs:45`, `inbound.rs:55`); an oversized frame is a 10 min ban on a free node id (`extension.rs:71`, `:117`; `protocol.rs:541`, `:620`).
- L-12 read timeout: holds (`inbound.rs:71-81`, `:350`: first frame 30 s, stall 30 s, total 300 s). The residual is V20.6-3.
- Listener admission and caps (PR 8119 and later stories): holds (`node/comms/core/src/connection_manager/listener.rs:251-295`, `:963-966`, `:1062-1075`). DW-1702, DW-1703 stand.
- Peer database (PR 8124): poisoned row partly holds: bulk queries skip it (`node/comms/core/src/peer_manager/storage/database.rs:1517-1530`), and the single lookup skips it too (`:1780`), so `add_or_update_peer_inner` (`:566`, `:575`) would meet the `UNIQUE (node_id)` constraint on every later write of that peer; no write path was found that lets an attacker plant such a row (info, not filed). Unbounded table: holds (source quota, `:108`; collection passes `:160-240`). Inbound evicting outbound: holds (`last_seen` marked only for outbound dials, `node/comms/core/src/peer_manager/manager.rs:403-415`).
- Dialer and peer-claimed `/dns4` (PR 8140): holds (one resolution, policy check, connect to that address: `node/comms/core/src/transports/tcp.rs:96-112`; policy `node/comms/core/src/net_address/dial_address_policy.rs:52-87`). Behind SOCKS the proxy decides, by design.
- Owner-only database files (PR 8107): holds (`node/common_sqlite/src/sqlite_connection_pool.rs:313`, `:413-439`, `:460`). DW-457 open.
- PR 8154: recorded as not applicable in the spec; not re-checked.

## The golden fixtures

- `node/comms/core/src/protocol/rpc/test/wire_golden.rs`: one commit, `97e844ac` (12.5c). `node/comms/core/src/protocol/messaging/golden.rs`: one commit, `e5b0f140` (12.5d). `node/comms/dht/src/proto/wire_golden.rs`: `97e844ac`, then `d49ee971` (12.5e appended tests; the 12.5c hex did not change). Never regenerated.
- Regenerating from `e8e191ca` would give the same bytes, by argument only (not run): `rpc.proto`, `identity.proto` and the core `envelope.proto` are untouched since, the DHT `envelope.proto` gained comments only, prost and tokio-util are pinned (prost 0.13.5, tokio-util 0.7.18).
- They pin prost encodings of fixed `RpcSession`, `RpcSessionReply`, `RpcRequest`, `RpcResponse`, `DhtEnvelope`, `PeerIdentityMsg`, `EnvelopeBody` values and constants (`SUPPORTED_RPC_VERSIONS`, `t/dht/1`, `MAX_FRAME_LENGTH`, `LIVENESS_WIRE_MODE`); one test pins emitted bytes (the messaging frame through `MessagingProtocol::framed`, `golden.rs:76-83`). They do not pin what the RPC client or server writes, multistream, yamux or noise bytes, any AGC sync message, or the DHT header as relays rebuild it. DW-460 stands for RPC and DHT.

## What was tried and found nothing

Every prost field shape against the decode-budget walker (maps with the wrong wire type, unpacked repeated scalars, unknown groups ahead of a flood, malformed input stopping the count); whether the unbudgeted `decode_part`/`map_decode` are still called (no); the cull arithmetic for a panic or over-removal; RPC rejections hanging on a peer that stops reading TCP (plausible, no concrete way found); pinning unread yamux data across connections; planting an undecodable peer row; `/dns4` resolving to a private address, NAT64, v4-mapped literals and DNS rebinding between check and connect; a peer setting `is_config_address`; database file modes and the symlink race.

## Not read

`node/comms/core/src/protocol/rpc/error.rs` and `handshake.rs` in full (their call sites only); `client/mod.rs` past line 1000; most of `dialer.rs` beyond the policy call site; most of `database.rs` (about 600 of 5,312 lines); `outbound.rs`; the pinned upstream diffs and upstream Tari since (DW-938); 12.5c's head-start extras (`nextest.toml`, presets, `.license.ignore`, `rpc_macros/tests/ui`); Windows paths. No memory was measured and no test was run.
