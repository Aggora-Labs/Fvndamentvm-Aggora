# Changelog

Notable changes to AggoraCoin. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). There has been no release yet.

Mark each entry with its area. Changes to consensus rules are listed first, with their AIP number.

## [Unreleased]

### Changed
- Genesis: the genesis id now covers what the rules do, not only their constants. Each formula, check and wire format, and the order in which a block is applied, is run on fixed inputs and the result is part of the id (Stories 26.1 to 26.10). A program that calculates differently gets another id and is refused at the handshake. No rule and no constant changes. The id of all three networks changes, so start with an empty data directory. Approved by the founder before genesis, without an AIP. `[CANDIDATE]`.

### Added
- Key sittings (Story 26.4): the signing tool is now built in the pinned release image with `toolchain/build_agc_sign.sh <commit> OUTDIR`, so two machines cannot differ in system packages; a practice run by software, `toolchain/practice_sittings.py`, runs sittings 1 to 4 of the guide with throwaway keys and checks what each screen shows; and the guide opens with a one-page checklist. No rule of the chain changes. `[CANDIDATE]`.
- Starting again after a testnet reset (Story 28.9). A node whose data directory holds a chain of another genesis, or of another store format, says so and names one `mv` command that sets the old chain aside and keeps the identity and the settings. The wallet shows nothing recorded on such a chain and names one `rescan` command that keeps the seed and the keys. A node says on its console when a peer starts from another genesis. Nothing is deleted. It changes no rule of the chain.
- A problem report: `./agc-report.sh` in the release archive writes one text file to read before sending, with no key, address or amount, and sends nothing. `agc_node`, `agc_miner` and `agc-wallet` answer `--version` with their commit, and `agc_node --print-genesis-id` prints the genesis id (Story 28.7).
- Test network: `testnet/scripts/up.sh --network testnet` starts ten nodes on TestNet's own settings, on loopback only, with real mining; LocalNet-only tools refuse such a network by name (Story 26.8). No rule of the chain changes.
- Testnet: the results of the restart and poisoned-start legs, in `testnet/results/story-20-23/` (Story 25.5). The 15 restart legs passed; three attack tools inside them did not. A hostile chain from genesis still needs a resync by a human (DW-632, DW-1993). `[CANDIDATE]`.
- The public repository, exported from the project's development repository at commit `b112ac868ad5594b37e4785ff712760ac039ea25`. Earlier history is summarised in [`archive/history.md`](archive/history.md).
- Node: the alert `other_history`. A peer holds a chain that parts from ours deeper than this node can follow, while the node still reads `healthy` (DW-632). It changes no rule of the chain.
- Operations: one page for a seed operator, [`docs/operations/seed-operator.md`](docs/operations/seed-operator.md), and the node's service unit made ready to use with it: its own user, a named network and the archive's paths (Story 29.1). No testnet seed is named yet. `[CANDIDATE]`.
- Node: one address network (an IPv4 /16, an IPv6 /32) holds at most a quarter of the inbound places and of the handshake slots. Before, 16 to 30 addresses of one network could keep every newcomer out (DW-1768, DW-1769).
- Test scripts: a killed node counts as gone only when its last thread has ended. A node started too early was refused the data folder and the test run failed.
- Checking a download: [`docs/operations/verify-a-build.md`](docs/operations/verify-a-build.md) gives three checks and what each does not prove. On `main`, the `release build` workflow now records a GitHub build provenance attestation of the release files (no key of the project's), and `release_compare.py` reports a damaged archive as a difference instead of stopping with a traceback (Story 28.2). No release is published and nothing is signed by the project. `[CANDIDATE]`.
- Node: a long reorganisation no longer ends a healthy node. The chain-model watchdog now sees progress from each header and block checked, each block undone, staged and kept, and each payment offered back; before, only an applied block counted, and a 1,420-block reorg ran past 120 s without a sign (DW-2380, Story 25.4). It changes no rule of the chain. `[CANDIDATE]`.
- Node: the same network also holds at most a quarter of the request sessions that are not reserved, 17 of 70. Before, nine addresses of one network could take them all (DW-1769).
- Operations: the seed operator's page after its first walk-through: the reachability check, the crash test command, the order of the restore steps, and the `no_outbound` alert.
- Node: the alert `clock_wrong` and a `Clock` word on the status line when this computer's clock is more than two minutes behind the blocks that arrive, or about three minutes ahead of them (DW-1248). The node only says it. The getting-started page asks for time synchronisation.
- Node: unfinished session handshakes from strangers can no longer shut out the peers a node chose. A quarter of the slots is kept for those peers, and one network holds at most a quarter of the rest (DW-2045).
- Node: a peer the operator named in `pinned_peers` or `force_sync_peers`, or that the node dialled, draws on the share of RandomX key builds that a peer this node neither dialled nor named cannot spend as soon as it pushes a block. Dialled and named peers share it, and while any peer is named the last build of it is kept for named peers. With `force_sync_peers` set, only named peers draw on it. Before, a peer in `pinned_peers` that had dialled the node, or a chosen peer the sync poll had not yet reached, was refused while strangers kept the shared budget empty with blocks on new keys (DW-1485, Story 27.8). It changes no rule of the chain. `[CANDIDATE]`.
- Node: after a deep reorganisation the new tip is announced to peers. It was offered while the node could not yet answer for it, and was skipped (DW-2388).
- Node: when two nodes dial each other at once, a message is no longer lost because the older of two streams was taken for the newer.
- Node: a peer that quickly answers "retry later" is asked again after 30 s, not 240 s (DW-1770).
- Node: a data directory is held by one process at a time. A second node, or the repair command beside a running node, is refused by name (DW-1072).
- Node: the first contacts are a file, `seeds.toml`, beside the settings. The node reads it at each start, refuses a wrong one by name, and never writes or fetches it; the release archive carries an empty one. A seed that is no longer named stops being treated as a seed after a restart (not while `dns_seeds` is set). No seed is named yet (Story 29.2). `[CANDIDATE]`.
- Test network: a command that gives first test coins, `agc-tap`, from a wallet funded by mining, with a limit per address and per day, a record that survives a restart, and no listener; it refuses MainNet. How to ask and how to run it: [`docs/operations/test-coins.md`](docs/operations/test-coins.md) (Story 28.4). No rule of the chain changes. Not yet tried against a running network. `[CANDIDATE]`.
- Test scripts: `testnet/scripts/two_host_session.py` runs the attack legs between two machines with one command, refuses to start on a busy machine, and runs on one machine as a dry run (Story 27.6). The gate-chaining leg has no two-machine mode yet, and one two-machine session is recorded in `testnet/results/two-host/` (8 of 8 runs passed, one LAN with shaped links). `[CANDIDATE]`.

### Fixed
- Node: a warning at start when DHT forwarding or Join propagation is turned on; neither is safe to run yet.
- Node: a Join, Discovery or DiscoveryResponse message with a body over 32 KiB is dropped.
- Node: when `public_addresses` is configured, the node now advertises those addresses only, not also the ones its identity file holds from earlier starts. The configured address must therefore be right: a wrong one is no longer covered by an old one in the file.
- Node: a discovery round spends at most 30 seconds reading peers from any one peer.
- Node: peer discovery, the seed bootstrap, the old-seed cleanup and the unresponsive-peer check no longer close a connection that a block sync is using. A request on a connection that this node closes fails at once, and is not held against the peer.
- Node: the hourly budget of new peers from Join and Discovery messages is now shared by all neighbours in one address range (an IPv4 /16, an IPv6 /32). On a local network each neighbour keeps its own.
- Node: with forwarding and Join propagation off (the default), a message somebody else signed counts towards the flood limit of the peer that delivered it.
- Tests: the node's standing-file task test no longer fails at random. Its own read removed the temporary file the task was writing; it now reads a copy. No assertion changes and the node is not changed.
- Node: an identity file whose public key or node id does not match its secret key stops the node at start-up; a stored signature that does not verify is replaced (upstream Tari #8149).
- Node: what one neighbour can make the node store through Join and Discovery messages is bounded, and a first-contact peer sync ends after 30 seconds (upstream Tari #8266, #8342).
- Node: an honest neighbour is no longer flood-banned for copies of gossip, reconnecting no longer resets a flood count, a short burst is caught, and out-of-range flood settings are brought into range (upstream Tari #8322).
- Node: `get_peers` no longer returns wallets, even when asked (upstream Tari #8322).
- Node: unsigned Join and Discovery messages are refused (upstream Tari #8347).
- Node: a pinned (allow-listed) peer's connection is no longer closed when the node is over its inbound soft limit or reaps idle connections.
- Node: fixes from upstream Tari to discovery requests, repeated identity claims, the RPC read deadline, configuration names and overrides, and peer text in logs (#8225, #8261, #8314, #8316, #8321, #8337, #8339).
- Testnet: liveness check L6 reads the node's drop counters; it said `not available` in every run, so no leg could be green. Counters are the difference from the leg's start; only the attacking legs have a bound, on two block-push counters (Story 25.4, Story 16.31).
- Node: peer discovery, the seed bootstrap, the old-seed cleanup and the unresponsive-peer check no longer close a connection that a block sync is using. A request on a connection that this node closes fails at once, and does not get the peer banned.
- Testnet: liveness no longer fails a leg for the sync box a peer earns when the leg itself stops the node it was syncing from (Story 25.4, Story 16.31).
- Miner: `agc_miner` goes on when the node restarts, refuses a block or is silent, and when the Monero daemon does, with waits of 1 to 30 seconds; it drops its work when the tip moves. It still stops for a wrong network, a bad key or address, or a refused argument. `--fail-fast` stops at the first failure, and the test scripts use it (Story 25.10, DW-1393).
- Node: a flood of city items from strangers can no longer use up the budget of a peer that has brought valid ones: half of it is kept for those peers (DW-977).
- Node: one peer that relays messages signed by ever new identities can no longer make the flood counters grow without bound (DW-2268).
- Node: a node that starts on an empty chain, after a resync from scratch, no longer restores the peers it had proven before, so they are not asked first and do not lead it back to the branch it left. Bans, boxes, range penalties and anchors come back (DW-2364, Story 25.9). It changes no rule of the chain. `[CANDIDATE]`.
- Wallet: a receipt says that it does not show the coin can be spent (DW-2263), and a scan that finds blocks undone says when a scan from the start may find forgotten payers again (DW-2262).
- Node: a node keeps dialling its seed nodes until it has a connection to one that it made itself, however many peers have connected to it. Each seed is dialled on a doubling schedule with a random part, a seed that was down at start is asked for peers once it is reached, and the only outbound connection is no longer closed because it is a seed's (Story 27.3, DW-1316).
- Wallet: a payment that was refused or never answered is let go about an hour later than before (260 blocks after its root is replaced, not 200), so a short reorganisation can no longer mine it after its coin has paid again (DW-1508, D-919).
