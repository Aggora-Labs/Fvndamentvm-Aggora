# Story 20.7: the hostile-peer legs on a network with real, distinct addresses (D-834)

Machine: `server` (Linux 7.0.0-38-generic, x86_64), 2026-12-06. Commit at launch: `1541d78501f103756765ffdb0773603001b20ad5` (uncommitted: this story's files). Docker 29.9.3, image `agc-l0:1`.
**SCOPE: ten containers on one machine, one kernel, one bridge, one operator; IPv4 p2p. The per-address limits are live; this is not propagation and not independence. `[CANDIDATE]`, nothing clears I-9.**

Network: `testnet/scripts/up.sh --mode addr --nodes 10` (`addr_net.py`): five IPv4 /16 ranges (10.240 to 10.244), three IPv6 /32 ranges (fd20:7a00 to fd20:7a02), one address a node. Checks (a) no loopback, (b) planned ranges, run at start and again after the legs: all green (`addr-legs.json`, `checks_before`, `checks_after`). Check (c) after `down.sh --mode addr`: `docker ps -a --filter label=org.agc.addr=1` empty.
Legs: `python3 testnet/scripts/addr_net.py legs --script all --fleets 1,4` (victim node 9, miner node 0, 12 blocks of history, the verdict function of Story 18.11, `agc_attack.hostile_leg_verdict`, unchanged). Loopback comparison, re-run the same day because the last recorded one (`story-18-11`, 2026-11-22) predates the node-policy changes of Epic 20: `python3 testnet/scripts/agc_live.py hostile-peer --script all` on `up.sh` (ten nodes on 127.0.0.1) -> `loopback-legs.json`.

## What differs

| leg | loopback (limits OFF) | addr mode (limits LIVE) |
|---|---|---|
| session-fill, hostile sessions held | **66** of 70 allowed (pool 100 - reserved 30); 10 ids, one (exempt) address | from **one address, 10 ids: 8** (the per-address cap bites, `rpc_max_sessions_per_address`); from **four addresses in one /16, 40 ids: 32** (4 x 8) |
| session-fill, the tool's own honest stranger | refused (Story 18.7's price) | refused |
| session-fill, a second honest peer on another address, while open | not measured | served: median 82.9 ms, 0 failures of 20 (both runs) |
| stream-pin, hostile streams held | **16** of 16 | **8** of 16 (the per-address session cap again) |
| stream-pin, the tool's honest probe | served while pinned (`stranger_served_while_pinned: true`), median 83.0 ms | **refused: "no more RPC server sessions available: session limit reached"**: the tool's honest peer shares the attacker's address, so the per-address cap refuses it too |
| stream-pin, a second honest peer on another address, while open | not measured | served: median 83.0 ms, 0 failures of 20 |
| chosen peers: node 9 reaches the tip node 0 mined | within the bound | within the bound (19.04 s) in all three legs |
| verdict | session-fill GREEN, stream-pin GREEN | session-fill (1 and 4 addresses) GREEN; **stream-pin RED by the unmodified verdict function, for one reason (see 1)** |

## Findings

1. **The stream-pin red is the harness, not the node.** `agc_hostile_peer`'s honest probe lives in the attacker's own process and listens on its address (`--listen-ip`); on loopback the per-address cap is exempt so that never mattered. With the cap live, the attacker holds 8 sessions and the probe from the same address is refused. The second honest peer on another address (this story's reading, `honest_other_address_while_open`) is served at the control median. The tool needs a separate honest address (a flag in the Rust example: not done here, the story forbids any `node/` change): **DW-1478**. The red is reported as it came out; the function was not changed to turn it green.
2. **A /16 holds no session limit of its own.** Four addresses in one /16 hold four times one address's sessions (32 against 8); the sessions an attacker can hold grow with the addresses it has in a range, up to pool minus the reserve (70). Story 18.7's reserve still holds (32 <= 70) and the chosen-peer reading is green. Whether the sessions should be capped per range is for the room: **DW-1479**.
3. **The outbound pool's range rule is visible in the mesh.** Of ten nodes in five ranges, nodes 5 to 9 (each shares a /16 with an earlier node) and node 4 hold only 4 or 5 peers, one in each range (Story 18.9's pool-group rule, as read from the connection lists); nodes 0 to 3 hold 9. Loopback never showed this (`addrnet.json`, `checks.no_loopback.peers_seen_by`).

## Not run here
The legs that need a hostile identity from a spoofed or NAT-shared address; an IPv6 p2p transport (no node listens on IPv6); real latency. See `docs/operations/private-testnet.md` section 7c.
