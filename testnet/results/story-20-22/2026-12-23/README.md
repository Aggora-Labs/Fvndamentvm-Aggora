# The three attacks that failed on 2026-12-07, run again on 2026-12-23

One machine, one operator, one attacking /16 network. This shows agreement, not propagation or independence. `[CANDIDATE]`; nothing here clears I-9.

| Attack | 2026-12-07 | 2026-12-23 | With no attack | Verdict |
|---|---|---|---|---|
| `listener-slow-fleet`: slow handshakes from 30 addresses | a newcomer did not sync within 200 s | synced in 8.1 s; 3 of 3 honest probes served | 7.9 s | pass |
| `listener-500`: 528 identities from 16 addresses | did not sync within 200 s; 0 of 3 probes served | synced in 8.0 s; 3 of 3 probes served | 7.9 s | pass |
| `serve-drain`: 16 unread streams from 4 addresses | fail | the pinned newcomer's first block after 53.9 s | 24.4, 49.8 and 50.2 s | **invalid** |

- **`listener-500` took two fixes.** With the first (one network holds at most a quarter of the inbound places), the attacker was held to 125 places and still took every session that is not reserved. The newcomer needed 46.5 s, and 0 of 3 probes were served (`listener-500.before-the-session-share.json`, verdict fail). With the second (at most a quarter of those sessions), the readings are the ones in the table.
- **`serve-drain` proves nothing either way.** Its comparison is a newcomer that is not pinned, which the attack must hold back. That one got its first block after 86.4 s, inside the leg's 104.6 s, so the attack is not shown to have bitten.
- **What a pass does not say.** The attacker had one network. The limits are a quarter each, so an attacker with addresses in several networks can still fill the places.

`repo_head` in the files names test-machine merges that are not in this repository. The node's code was that of `920cb748` for `listener-slow-fleet` and `listener-500.before-the-session-share`, and of `a4e4657c` for the other two.
