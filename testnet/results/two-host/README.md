# Attack legs between two machines (Story 27.6) `[CANDIDATE]`

Each folder is one session of `testnet/scripts/two_host_session.py`: `table.md` is the summary, `session.json` the whole record.

**20261225-174951.** The honest peer on a laptop, the node under attack and the attackers in containers on a server, one LAN between them, both at the same commit with the same `agc_node` binary. 8 of 8 runs passed: stream-pin and outbound-eviction, each on the LAN, HOME, THIN and FAR link profiles. The honest peer was never banned or boxed. The four gate-chaining runs are NOT RUN: that leg has no two-machine mode yet.

**What it does not show.** Both machines sat on one network with shaped links, not two internet connections; one run of each. It is not external review.
