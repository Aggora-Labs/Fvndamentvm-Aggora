# Tor: not in AGC's default build (research note, D-853, Story 22.18)

`[CANDIDATE]`. Written from reading the code, 2026-12-05. **The Tor path has never been run by any AGC test or network
leg.** Nothing here is external review (I-9).

## What is true today

- **Plain TCP is the only supported transport, and it gives no IP privacy.** A peer, and anyone watching the link, sees
  a node's address. The payment proof says nothing about a network address, and nothing else hides it.
- `agc_node`'s default build has no Tor. `libtor` is an opt-in cargo feature, kept and **unsupported**.
- The node refuses to start, naming the setting and this note (`config::refuse_tor_settings`):
  - in every build: `base_node.p2p.transport.tcp.tor_socks_address` or `tcp.tor_socks_auth` set (nothing reads them);
  - in a build without `libtor`: `transport.type` = `tor`, `tor_tcp` or `tcp_tor`; `use_libtor = true`; any
    `base_node.p2p.transport.tor.*` key; `base_node.tor_identity_file`; `-z` / `--libtor-data-dir`; an onion entry in
    `base_node.p2p.public_addresses` with `type = "tcp"`.
- `use_libtor = false` is accepted: it says what the default build does anyway.

## For an operator who had set any of these

This is a hard break: the node that started yesterday refuses today. Remove the settings and use `type = "tcp"`. The
node then shows its address, as plain TCP always does. Nobody has checked whether a deployed configuration sets one of
these; the repository's presets and scripts do not.

**If the node ran over Tor before, its identity key was used there.** Starting it on `tcp` with the same identity file
keeps the same key and node id, drops the onion address and advertises the clear one, so a peer that knew the onion
address can tie it to the real IP. Before the first `tcp` start, move the node's identity files aside (`identity_file` and
`tor_identity_file`; by default `config/base_node_id.json` and
`config/base_node_tor_id.json` under the base path), so a new identity is made. This removes
the shared key only: it has not been shown to remove every other link (the peer database, the host, the timing). The
node does not detect a reused identity.

## Not refused

`transport.type = "socks5"` and `"memory"` are generic and are not refused, in any build. **A `socks5` proxy address that
happens to be a Tor daemon gets no guarantee at all**: the same identity key, and the clear addresses the node
advertises, stay (DW-1407).

A build WITH `libtor` is refused only the two dead keys. With `type = "tcp"` it still ignores `use_libtor`, `tor.*` and
`tor_identity_file` without a word.

## Why it left (finding L20)

An operator who switched to Tor kept the same identity key and the clear addresses already in the identity file, and by
default still dialled TCP peers directly (`proxy_bypass_for_outbound_tcp: true`,
`node/base_layer/p2p/src/transport.rs`). One handshake could therefore show the hidden address and the real one. A
setup that looks private while it leaks is worse than none.

## What a Tor node needs before AGC offers it

A story of its own, only if someone asks. At least:

1. **Its own identity.** A node key and identity file never used over clear TCP, and a start that refuses a reused one.
2. **No clear address advertised.** `public_addresses`, the addresses stored in the identity file
   (`minotari_app_utilities/src/identity_management.rs` keeps TCP addresses for the Tor transports), the auxiliary TCP
   listener and the listener overrides.
3. **Nothing bypassed by default.** `proxy_bypass_for_outbound_tcp = false`, no bypass addresses, and name lookups
   (DNS seeds) that do not go around the proxy.
4. **The other doors checked.** What the HTTP wallet service, gRPC and the logs say about the node.
5. **Inbound limits.** Tor inbound arrives over loopback, which the per-address limits exempt: Story 20.28 added `tor_forwarder_loopback` (below).
6. **A real run** against a real Tor daemon, watched by a peer that records what it is told.
7. **Eclipse.** An onion-only node is cheap to surround; the pool caps need a figure for it.

## Building the opt-in feature

From `node/`: `cargo build --release -p agc_node --features libtor`. It builds Tor and OpenSSL from C source and needs autotools
(on server, `source ~/toolchains/autotools/env.sh` first). `minotari_peer_sync`, a separate tool, still has `libtor` in
its own default features; it does not put Tor into `agc_node`.

## Tor inbound and the address limits (Story 20.28)

2026-12-06. `[CANDIDATE]`. From reading the code; no Tor daemon was run.

**The trace, and the answer: yes.** A local Tor daemon forwards an onion service's connections to the node's TCP listen port, from 127.0.0.1.

- The listener accepts the socket and takes `peer_addr` from the transport (`connection_manager/listener.rs`, `spawn_listen_task` -> `try_admit_inbound`); for a forwarded connection that is `/ip4/127.0.0.1/...`, never the onion address.
- `try_admit_inbound` calls `per_source_key` (listener.rs, about line 249), which returns None for a loopback source: so the per-source established cap (`max_inbound_connections_per_ip`) and handshake cap (`max_inbound_handshakes_per_ip`) in `InboundCounts::try_admit` are skipped. Only the global `max_inbound_connections` applies.
- The RPC server's `classify_peer` (`protocol/rpc/server/mod.rs`) reads the same connection address: `per_source_key` gives None, so the per-address session cap is skipped; `pool_address_group` (listener.rs, `ip_pool_group`, about line 278) gives None for loopback, so the proven-peers-per-range cap (Story 20.5) does not count the peer and the peer is priority unlimited.
- The outbound pool's group cap (Story 18.9, 20.3) is not reached by an inbound peer (Story 20.1: inbound peers do not enter the outbound pool).
- The sync gate's range turn (20.10) and the range penalty (20.19) read `pool_address_group`, so they too see no range for it.

So an inbound peer through a local Tor daemon is exempt from every address-keyed inbound limit, with every free onion identity sharing 127.0.0.1.

**The fix (a node-local setting, default off).** `p2p.tor_forwarder_loopback = true` marks the node as behind a Tor forwarder on this host. Loopback INBOUND connections are then one group: 8 connections and 2 handshakes at the listener (`TOR_GROUP_MAX_INBOUND_CONNECTIONS`, `TOR_GROUP_MAX_INBOUND_HANDSHAKES`), 8 RPC sessions (`TOR_GROUP_MAX_SESSIONS`), and one place in the existing onion range for the proven-peer cap (`PoolAddressGroup::Onion`; no second group). All are `[ESTIMATE]`. Unset, loopback stays exempt exactly as before (the ten-node network runs on 127.0.0.1). A connection the node dialled is never put in the group.

**Why no refusal on a build without Tor.** The case is also a node put behind a Tor daemon by hand on a default build over plain `tcp`, which the setting is for; refusing it would remove the only protection that node can have. The setting says it is for loopback forwarding and must not be set on a test network.

**Not done.** The gate's range turn and the range penalty (`pool_address_group(.., &[])` in `agc_sync_gate.rs`, `agc_range_penalty.rs`) and the operator's view (`connection_pool_group`) still read a loopback peer as having no range; extending them is a follow-up if Tor inbound is ever offered. A remote Tor forwarder (non-loopback address) is already counted as one source and is listed in `listener_per_ip_exempt_cidrs` only if the operator exempts it.
