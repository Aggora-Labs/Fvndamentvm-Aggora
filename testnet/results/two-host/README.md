# Attack legs between two machines (Story 27.6) `[CANDIDATE]`

Each folder is one session of `testnet/scripts/two_host_session.py`: `table.md` is the summary, `session.json` the whole record.

**20261225-174951.** The honest peer on a laptop, the node under attack and the attackers in containers on a server, one LAN between them, both at the same commit with the same `agc_node` binary. 8 of 8 runs passed: stream-pin and outbound-eviction, each on the LAN, HOME, THIN and FAR link profiles. The honest peer was never banned or boxed. The four gate-chaining runs are NOT RUN: that leg had no two-machine mode then.

**20270102-070943.** The same two machines and the same arrangement, commit `427b7555`. 12 of 12 runs passed: stream-pin, gate-chaining and outbound-eviction, each on the LAN, HOME, THIN and FAR link profiles. The honest block arrived after 0.5 to 3.3 s (bounds 275 and 295 s), the honest peer was never banned or set aside, and the shaper counted bytes on every link.

The dry run on one machine the night before had failed: on the HOME and THIN links the node set its honest peer aside for 240 s, and the honest block took 264 s. The honest node had closed the connection between two requests of a sync. That was a fault of the node, and it was repaired (pull request 121) before this session. In the same dry run stream-pin was invalid, because its attackers no longer filled the places; the leg was repaired too (pull request 120).

**What they do not show.** Both machines sat on one network with shaped links, not two internet connections; one run of each. It is not external review.
