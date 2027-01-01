# Eclipse runbook: what an operator can do (Story 20.16)

`[CANDIDATE]`. For Story 6.5's operator documents. **This page claims nothing about preventing an eclipse.** An eclipse is a node whose every connection is to one attacker's peers, so that it hears only what they say. The two settings below are something an operator can do today when they suspect one. They are local policy: no wire format, validity rule or consensus constant moves, and nothing here clears I-9. The measured record of the attack itself is an internal security record (not published); the alerts are `docs/operations/incident-runbook.md` section 1.

## 1. The signs

None is proof; each is a reason to look. Check them against a node you trust (yours, on another network path, or a friend's).

- **The tip is behind or on another chain.** `curl <your node>/get_agc_tip` and `curl <a node you trust>/get_agc_tip` give different hashes at the same height, or yours is stale for much longer than `ALERT_STALE_BLOCKS` blocks. The `stale`, `no_peers` and `cannot_follow` alerts (`GET /get_agc_alerts`) say the same in a log line, `AGC_ALERT raise <name>`.
- **Every connection is from one place.** In the node's console, `list-connections` shows each peer's address and direction. Many peers in one `/16` (IPv4) or one `/32` (IPv6), or no outbound peer at all, is the sign. A healthy node holds outbound peers in several address ranges (the pool caps one range at a few peers, Stories 18.9 and 20.3).
- **Peers you did not choose took the sync gate.** The log (`agc::peer_sync`) shows syncs from peers you do not know, or `no verified progress` lines for the same few peers.
- **The node is stuck on a branch.** `/get_agc_tip` health reads `stuck: ...`; see `docs/operations/incident-runbook.md` section 2.2.

## 2. The two settings

Both go under `[base_node]` in the node's config file, or on the command line as `-p base_node.pinned_peers=[...]`. Each entry is `<public key hex>::<multiaddr>`, the same string `force_sync_peers` and `peer_seeds` use. Both are empty and off by default: **a node with neither set behaves exactly as before.** A wrong entry stops the node at start-up and names the entry.

```toml
[base_node]
# Peers this node always keeps. At most 8.
pinned_peers = [
  "6a2f...64 hex characters...::/ip4/203.0.113.20/tcp/18189",
  "c41b...64 hex characters...::/ip4/198.51.100.7/tcp/18189",
]
# Talk to the pinned peers ALONE. Needs at least one pinned peer.
connect_only = false
```

**`pinned_peers`: always dialled and redialled, never trimmed, never banned, outside the twelve.**

- The node dials each pinned peer at start and again whenever it is not connected, for as long as it runs. A failed dial backs off (30 s, doubling to ten minutes) and is tried again; it is never given up.
- A pinned peer is not one of the pool's twelve outbound slots: the pool neither draws it nor counts it, so pinning does not shrink the node's other connections, and the pool's trimming, churn and reaper leave its connection alone.
- **A pinned peer is never banned at the CONNECTION layer, but AGC's own fault ledger still records a ban for it** (Story 20.16 read, DW-1463): a pinned or `force_sync_peers` peer that serves a bad block stays connected, may be refused by the RPC doors for the ban period, and is logged only at info (`BanPeer` on an allow-listed peer), not at the ERROR line below, which is the connection layer's. Watch the sync log for it. Connect-only also does not save handshake work: a stranger's connection is refused after the encrypted handshake, before the identity exchange.
- **A pinned peer is not banned by the connection layer.** If it earns a ban (a flood, a bad handshake, a sync fault), the node logs at ERROR `PINNED PEER <id> deserved a ban and was NOT banned (the operator pinned it): <reason>` and does nothing else. The operator decides: read the reason, and if the peer is hostile, remove it from `pinned_peers` and restart (then it can be banned like any peer; `ban-peer` in the console). A ban an earlier run left on a pinned peer is lifted at start.
- At most 8 are allowed (`MAX_PINNED_PEERS`), so the setting cannot be used to starve the pool. More is refused at start-up.
- **Range limits:** the node dials its pinned peers itself, so no range cap applies. The listener's per-address limit on INBOUND connections is judged before the handshake, by address only, so a pinned peer that dials you is still subject to it; list its address in `listener_per_ip_exempt_cidrs` if it must dial in.
- Pin peers you know and trust, preferably more than one and on different networks. **A pinned peer that is itself hostile is a hostile peer you always have.**

**`connect_only = true`: the pinned peers and nobody else.** No outbound connection to anyone else and no inbound connection from anyone else. The pool draws nothing, no feeler runs, the recovery dialer and discovery dial no stranger, and the listener ends a stranger's handshake before the identity exchange. The node refuses to start with `connect_only = true` and nothing pinned. Use it when you believe the open network is hostile and you have at least one peer you trust: you hear only that peer. If none of your pinned peers is honest, you hear nothing true. To leave the mode, set `connect_only = false` and restart; the pinned peers stay.

**`force_sync_peers` (older key) is folded in.** Every peer it names is also pinned (the node logs a note at start), so it keeps working and is now also protected at the connection layer. Its sync meaning is unchanged: while it is set the node syncs from those peers alone. The cap of 8 counts both lists together. To pin without restricting sync, use `pinned_peers` alone.

## 3. How to check

- **At start-up** the log (`c::bn::initialization`) says `connect_only is ON: this node dials and accepts only its N pinned peer(s)` when the mode is on, and `force_sync_peers names N peer(s) that are now also PINNED` when the old key is folded; the DHT actor (`comms::dht::connectivity`) says `Pinned peers: N named, connect-only ON|off`.
- **Connected?** `list-connections` in the console: each pinned peer appears with its direction `Outbound`. A pinned peer missing from it is being redialled; the log at debug level says `Dialling N pinned peer(s)`.
- **Banned?** `list-banned-peers` never lists a pinned peer. A ban that was refused is the ERROR line above (`comms::peer_manager`).
- **Connect-only working?** `list-connections` lists nothing but pinned peers. A stranger's attempt is refused with `Connect-only mode: the peer is not pinned, denying connection` in the connection manager's log at debug level.
- **The tip.** Compare `/get_agc_tip` with the node you trust.

## 4. The alerts and the operator's view (Story 20.25)

`[CANDIDATE]`. Read-only: node-local numbers, no new traffic, no wire format or rule moves. **None of these alerts proves an eclipse**; each is a reason to look, then to compare tips with a node you trust (section 1) and, if the doubt stays, to pin peers or connect to them alone (section 2).

**The view.** The console's `status` has a `Peers` field (`in 3 out 5 addr 7 ranges 5 seen 120 unseen 800`) and `list-connections` gains a `Dialled` column (`yes` when this node opened the connection), a `Range` column (the pool's own range: the IPv4 /16 or IPv6 /32, `onion` for every onion service, `proxied-name` for every proxied name; a loopback, exempt, name or memory address prints `unknown (...)`, never a guess) and an `Independence:` line with inbound against outbound, distinct addresses and ranges, and the seen (tried) against unseen (new) rows of the peer table. `drops` in `status` lists `sync.gate_busy=N` (polls the sync gate turned away) once it is non-zero.

These alerts go through the same channel as the others, each of which has a row in `docs/operations/incident-runbook.md` section 1 (`GET /get_agc_alerts`, the log line `AGC_ALERT raise <name>` and `AGC_ALERT clear <name>`), and each clears when its condition clears.

| Alert | Raised when | What to do |
|---|---|---|
| `no_outbound` | connections exist but this node dialled none for `ALERT_NO_OUTBOUND_SECS` (120 s, counted from the first sample, so a node that has just started is not judged for two minutes); silent while `no_peers` holds | Everything you hear dialled you. Check the network and `peer_seeds`; pin peers you trust (`pinned_peers`) or set `connect_only` (section 2). |
| `range_concentrated` | at least 2 outbound peers and one address range holds MORE than half of them (the range function is the pool's; loopback and exempt ranges are not judged; every onion service is one range) | Read `list-connections` (`Range` column). Pin peers in other networks (section 2). |
| `work_not_arriving` | a peer claimed more work than this node has within the last 120 s, a whole window has been watched, and the tip gained fewer than 5 blocks in the last `ALERT_RATE_WINDOW_BLOCKS` = 20 target intervals (1,200 s at the 60 s target; a quarter of the 20 expected: an honest chain gains fewer than 5 in 20 intervals about 2 times in 100,000: P(X<=4) is 1.7e-5 for a Poisson mean of 20, and block arrival is only approximately Poisson). It is RATE-based, so one block dripped every 600 s does not silence it (DW-1058: `stale` stays silent then) | Compare `/get_agc_tip` with a node you trust. If it is ahead, the peers you hold are not giving you its blocks: pin an honest peer (section 2). |
| `gate_held` | the sync gate has turned polls away (`sync.gate_busy` rising, no pause over 30 s) for at least `ALERT_GATE_HELD_SECS` = 300 s (5 target intervals) while the tip gained fewer than a quarter of a block per target interval over the run (the same rate rule as `work_not_arriving`, so one dripped block does not silence it). A poll is also turned away when the gate is free but it is not that peer's turn, so the alert says the gate delivers little, not that a named peer holds it | Read the `agc::peer_sync` log for who holds it; pin an honest peer or use `connect_only`. |
| `other_history` (DW-632) | a peer served a chain, its proof of work checked, that parts from this node's deeper than it can rewind (`MAX_REWIND_DEPTH`, `docs/mechanisms.md` §2), and the engine did not judge that chain heavier (else `cannot_follow` is raised instead). It is raised at the first meeting and clears `ALERT_OTHER_HISTORY_SECS` = 300 s after the last one. A tip that moves does not clear it: a node on a false chain is fed blocks too. The node downloads no block of that chain and asks the peer again after 240 s (not a ban). It hides no other alert | One of the two chains is not the network's, and this node cannot tell which. Compare `/get_agc_tip` with a node you trust. If yours differs, stop the node and resync it from scratch, naming that node in `force_sync_peers` ([`incident-runbook.md`](incident-runbook.md) §2.2): it will not leave the wrong chain by itself. If yours agrees, the peer is on another chain: ban it if it returns. |
| `blocks_slow` | the tip gained fewer than 7 blocks in the last `ALERT_SLOW_WINDOW_BLOCKS` = 27 target intervals (1,620 s at the 60 s target; a quarter of the 27 expected), once a whole window has been watched above the genesis. No peer has to claim anything. An honest network at its normal rate raises it about once in two years (blocks arrive about as a Poisson process). Silent while `no_peers`, `stale`, `cannot_follow`, `work_not_arriving` or `gate_held` holds. A real loss of most of the network's hash rate raises it too: that is correct | Compare `/get_agc_tip` with a node you trust. If it is ahead, the peers you hold are not giving you its blocks: pin an honest peer (section 2). If it agrees, the network is slow. |
| `other_chain_claimed`, and `no_way_back_soon` from 1,080 blocks past the parting | a peer this node dialled, or its operator named, says it is on another chain than the one this node follows, and claims more work for it than the peer this node syncs from. The claim is not proven. The text names the peer, the block where the chains part and the blocks left before this node cannot go back (1,440). It clears 600 s after the last such answer | Compare the hash of the block after the parting with a node you trust, then follow [`incident-runbook.md`](incident-runbook.md) §2.5. |

**What these alerts do not see (Vikram's read).** (1) `work_not_arriving` needs a peer that CLAIMS more work than this node has (any peer's unverified claim counts, a boxed liar's too): an attacker who holds every connection and claims no more work than yours raises nothing, so it covers the partial eclipse, not the total one. For that there are `stale`, `blocks_slow` and a comparison with a node you trust. (2) An attacker that feeds 5 blocks in a 1,200 s window keeps `work_not_arriving` silent, and one that feeds 7 blocks in a 1,620 s window keeps `blocks_slow` silent too. (3) A restart blinds `work_not_arriving` for one window (1,200 s) and `blocks_slow` for one of its own (1,620 s). (4) `range_concentrated` measures range diversity, not independence: half the outbound peers in each of two ranges raises nothing; and two dialled peers that are both seeds in one range raise it. (5) Short-lived dials to other ranges count in the outbound total and dilute the share. (6) `status` and `list-connections` count wallet and client connections with the rest, and the alerts' connection feed includes them too; they connect in, so they are never outbound and do not move `no_outbound` or `range_concentrated`, but they do count among the inbound peers, the distinct addresses and ranges shown.

Tests: `story_20_25_*` in `agc_node` (`alerts.rs`, with the `alerts_blocks_slow_*` tests: each alert raised, cleared, and the honest cases raising none, and the DW-1058 test shown red with the rate check removed; `eclipse_view.rs`; `agc_peer_sync.rs`: the counter) and `tari_comms` (the range's text). Not measured live: the ten-node legs are later stories of Epic 20; on loopback every address is exempt from ranges.

## 5. What this was tested against

Unit tests `story_20_16_*` in `agc_node` (the settings and their refusals), `tari_comms` (a pinned peer cannot be banned; connect-only refuses a stranger dialling out and dialling in, and serves a pinned peer) and `tari_comms_dht` (dialled at start, redialled after a drop and after twenty failures, outside the twelve, survives trimming, connect-only draws nothing else). The ten-node passive eclipse leg, re-run with a pinned honest peer (`agc_live.py eclipse --legs-eclipse a4`): `testnet/results/story-20-16/`. Loopback proves agreement under one operator, not propagation across independent operators.

**Behind a Tor daemon (Story 20.28):** a local Tor daemon connects from loopback, which every per-address limit exempts, so by default its onion peers are counted by no limit. On a node put behind Tor on this host (a non-default build, or by hand), set `tor_forwarder_loopback = true` under the p2p section: loopback inbound is then ONE group (8 connections, 2 handshakes, 8 RPC sessions, the onion pool group). Default off; never set it where other peers connect over loopback (a test network). `docs/research/tor-research-note.md`, "Tor inbound and the address limits (Story 20.28)".

**Restart and poisoned-start legs (Story 20.23; results in `testnet/results/story-20-23/`) `[CANDIDATE]`.** Each row is in `docs/operations/private-testnet.md` section 7h and `testnet/scripts/restart_poison_legs.py --plan`: a node SIGKILLed under each 20.22 attack, a poisoned seed, a poisoned peer database, a hostile chain from genesis (expected red: the 181 s silence), one honest archive among seven hostile, and the passive eclipse leg (manual). On 2026-12-24 the 15 restart legs passed, though three attack tools inside them did not (see that folder's `README.md`). The poisoned-seed, poisoned-peer-database and one-honest-archive legs passed, and the hostile chain from genesis failed as expected. The passive eclipse leg was not run. Loopback proves agreement under one operator, not propagation.

## 6. Seeds: adding one, retiring one, and what DNSSEC does and does not protect (Story 20.27a)

`[CANDIDATE]`. For Story 6.5's operator documents. **AGC names no seed.** Both lists are empty in every build and preset; who runs a seed is not decided (Story 20.27b, DW-1069). Nothing here moves a wire format, a rule or a constant.

A seed is the first contact of a node that knows nobody. It can say which peers exist, so whoever controls what a fresh node hears from its seeds can eclipse it from the start.

### 6.1 The keys

Under `[p2p.seeds]`, or `[<network>.p2p.seeds]` for one network:

| Key | Default | Meaning |
|---|---|---|
| `peer_seeds` | `[]` | peers named directly, `<public key hex>::<multiaddr>`. A wrong entry stops the node at start. |
| `dns_seeds` | `[]` | host names whose TXT records each hold one such string. |
| `dns_seed_name_servers` | `1.1.1.1:853/cloudflare-dns.com`, `8.8.8.8:853/dns.google`, `9.9.9.9:853/dns.quad9.net` | in order of preference. `system` is the operating system's resolver. |
| `dns_seeds_use_dnssec` | `true` | refuse a DNS answer that DNSSEC does not prove. |

**The name servers.** The system resolver is not in the default list: it is usually plain DNS to a router or provider, which anyone on that path can read and alter. **Only the first entry that can be set up is used.** Setting one up contacts nobody, so a later entry is not a fallback: if the first cannot be reached (many networks block port 853), the node gets no DNS seed peers (DW-1714). Put a reachable server first, or name `system`. A port written in an entry is not used: DNS-over-TLS goes to 853, and with DNSSEC off a named server is asked over plain UDP on port 53 (DW-1715).

**Turning DNSSEC off** is possible, and the node then logs at start, at WARN: `dns_seeds_use_dnssec is OFF: DNS seed answers are NOT verified, ...`.

### 6.2 Adding a seed

1. For a DNS seed, the zone must be signed with DNSSEC and its parent must hold the DS record. An unsigned zone yields no peers. Each peer is one TXT record on the name itself (or at the end of a CNAME chain from it). Check from another machine with `dig +dnssec TXT <name>` before you rely on it. **Put no wildcard record in a seed zone** (DW-1718).
2. Add the name to `dns_seeds`, or the peer to `peer_seeds`. A peer can also go in `seeds.toml` beside the settings file (Story 29.2; [`seed-operator.md`](seed-operator.md#first-contacts)). Name more than one, run by different people on different networks.
3. Restart the node. Seeds are read at start only.

### 6.3 Retiring a seed

1. Remove it from `dns_seeds`, `peer_seeds` and `seeds.toml`, and for a DNS seed remove the peer's TXT record from the zone. A signed record that was already handed out stays valid until its signature expires, so use signature lifetimes you can wait out.
2. Restart.
3. **Removing it does not make a node forget it.** With `dns_seeds` empty, the start takes the seed mark off every stored peer that `peer_seeds` and `seeds.toml` no longer name (Story 29.2). With a name in `dns_seeds`, the marks stay. In both cases the peer stays in the peer database (`<base dir>/<network>/peer_db/`) and the node may still call it as an ordinary peer. If the seed is hostile, run `ban-peer <public key>` in the console, or stop the node, delete the `peer_db` directory and start again (this forgets every peer you have learnt).

**When a seed disappears** the node logs it and goes on with the other seeds and the peers it already has. If no seed answers and it has no other peer, it stays alone: the `no_peers` alert is raised. A node that starts with seed peers only makes its first connection about two minutes after start (DW-1717).

### 6.4 Which seed served the node

In `log/base_node/network.log`:

| Line | Means |
|---|---|
| `Resolving DNS seeds (DNSSEC is enabled: ..., name servers: ..., addresses: ...)` | what is about to be asked (DEBUG) |
| `Connecting to DNS name server: <server>` | the server used |
| `Found N peer(s) from `<name>` in ...` | that DNS seed answered |
| `DNS seed `<name>` failed to resolve: ...` | refused or unreachable, and no peer was taken from it. A DNSSEC refusal says `DNSSEC validation failed for ...`. A record for another name beside the right one says `... a name that was not asked for`; an answer holding only another name's record reads as no records found. |
| `Adding seed peer [...]` | each peer taken from either list, with its public key and address (DEBUG) |
| `SeedStrap: Received N total peer entries from seed peer '<node id>'` | that seed gave its peer list |
| `SeedStrap: Failed to dial seed peer '<node id>'`, `SeedStrap: Attempt i/n: Failed to fetch peers from seed peer '<node id>'` | that seed gave nothing |
| `SeedStrap: discover_peers_via_seeds finished. Attempted to contact: a/b. Successfully synced from: c. ...` | the round's total |

The log does not say which DNS name a given peer came from, only how many each name gave.

### 6.5 What DNSSEC protects, and what it does not

The node checks the signatures itself, from the root keys built into the resolver library down to the seed's zone. It does not take a resolver's word. This holds on the system resolver too.

**It protects against** a resolver or a machine on the path that changes a TXT record, adds one, signs with its own key, answers an unsigned record for a signed zone, or answers with a record of another name (the node requires the name it asked for). One case is not covered, found by reading and not run: in a zone that has a wildcard record, a resolver on the path may be able to pass the zone's own signed wildcard data off under another name of that zone (DW-1718).

**It does not protect against:**
- **Withholding.** A resolver that strips signatures, answers nothing or lies makes the node refuse the answer. It then has no DNS peers: it cannot be fooled this way, but it can be starved.
- **Replay.** An old answer verifies until its signature expires, so a retired peer list can be served again until then. Expiry is judged by the node's own clock.
- **The zone itself.** Whoever holds the seed zone's keys, or can change its DS record at the parent (the registrar), can name any peers. DNSSEC proves who published a list, not that the peers are honest.
- **Privacy.** DNSSEC hides nothing. On a plain-DNS path the query is visible.
- **`peer_seeds`.** They are not looked up in DNS (except a `/dns4/` name inside an address, which is resolved without DNSSEC at dial time; the peer's public key still has to match).

None of this prevents an eclipse by seeds that are all hostile. Section 2 is what an operator can do then.

### 6.6 What was tested

Unit tests `story_20_27a_*` in `tari_p2p`: a throw-away signed zone on a loopback name server (signed accepted; bad signature, another key, expired, unsigned and wrong-name refused), the defaults and the preset, the warning. Not tested: the real public resolvers, and no real seed zone exists. The leg `testnet/scripts/seed_leg.py` (a fresh node with seed PEERS, not DNS) on the ten-node address network, results in `testnet/results/story-20-27a/seed-leg.json`, one sample a case:

Three samples of each case (`testnet/results/story-20-27a/seed-leg.json`; the criterion was fixed by the room before the samples were taken: the node reaches the tip within the window and dials at least 8 distinct honest nodes over it, and with all three seeds hostile it does NOT reach the tip; the links held at once are recorded and not judged):

| Case | Honest nodes dialled at once (3 samples) | In all, per sample | Reached the tip after (s) |
|---|---|---|---|
| baseline: a silent address and one honest seed | 2, 2, 9 | 10, 10, 10 | 235, 199, 159 |
| one hostile (stalls) beside those two | 2, 2, 4 | 10, 10, 10 | 144, 227, 186 |
| control: three hostile seeds | 0, 0, 0 | 0, 0, 0 | never |

**With one hostile seed the node found the network and synced in all three samples, and with every seed hostile it never did: all nine cases are green under that criterion.** The two EARLIER runs are history and stand: run 1 demanded 4 honest nodes at once and read 2 (the criterion was unattainable: the baseline itself reached 3); run 2 compared the links held at once with the baseline (2 against 3 on one sample) and read red, which is within the spread the three samples show (the baseline itself reads 2, 2 and 9). The node holds far fewer outbound connections at once than its pool asks for (ten nodes cannot fill a pool of 12; the node closes links it opens: DW-1719): do not read the leg as "a hostile seed costs nothing"; it shows a hostile seed did not stop the node reaching the network.
