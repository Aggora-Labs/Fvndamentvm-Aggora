# Story index (pre-publication)

Development before publication was organised in epics and stories, and code comments cite them (`Story 14.8`). This index, from source commit `b112ac868ad5`, tells you what a cited story was. It is a historical record: new work is tracked in issues and [improvement proposals](../../proposals/README.md), and the open work is summarised in [`ROADMAP.md`](../../ROADMAP.md).


## Epic 1: A frozen, attack-reviewed specification

| Story | Title | Status |
|---|---|---|
| 1.1 | Price forking Tari as AGC's node | done |
| 1.2 | Pin the toolchain by hash | done |
| 1.3 | Settle AGC's issuance under the zones | done |
| 1.4 | Make the economy final | done |
| 1.5 | Decide and generate the frozen `k` table | done |
| 1.6 | Choose the note-encryption scheme | done |
| 1.7 | Set the fee price and block cap | done |
| 1.8 | Settle block timing under merge-mining | done |
| 1.9 | Write the checkpoint retirement rule and the launch-miner plan | done |
| 1.11 | Decide whether a misclassified zone can be corrected | done |
| 1.12 | Freeze spec v1, after Jean's attack review | backlog |
| 1.13 | Decide city choice — per spend or per wallet (Q-C7) | not tracked |
| 1.17 | Freeze and commit the city roster with its sha256 | done |
| 1.18 | Realign `reference/phase1-math` with the final economy ✅ APPROVED 2026-09-22 | done |
| 1.19 | Set the transaction size budget and cut the proof padding ✅ APPROVED 2026-09-24 | done |
| 1.21 | Realign `reference/phase1-math` with D-45 and D-46 | done |
| 1.22 | Decide the checkpoint-link shape — pre-generated chain or signature per checkpoint | done |
| 1.23 | Sunset Mechanism 1 at year 100 (D-104) | done |
| 1.24 | The 28,414-city roster (D-808) and region-based zones with a 9 % country cap (D-809) on chain | done |
| 1.25 | The 60 s block target (D-805): every per-block figure re-derived, every per-year figure kept | done |
| 1.26 | The city amounts follow population, land and GDP (D-843): Rule B's cap and the Strong adjustment on chain | done |
| 1.27 | Every consensus rule is a genesis input (DW-1252, DW-1253) (D-919) | backlog |
| 1.28 | A freeze build refuses every placeholder key (DW-1660, DW-1676) (D-919) | done |

## Epic 2: Private payments that pay the chosen city, on one node

| Story | Title | Status |
|---|---|---|
| 2.1 | Fork Tari into an AGC node that starts its own chain | done |
| 2.2 | Mine blocks with Monero RandomX only | done |
| 2.3 | Pay miners AGC's block reward and fees | done |
| 2.4 | Build the AGC payment circuit | done |
| 2.5 | Store notes, roots and nullifiers | done |
| 2.6 | Validate payments in the node | done |
| 2.6a | Define AGC's block, transaction and genesis types | done |
| 2.6b | Apply blocks through the consensus state | done |
| 2.6c | Mempool, relay, view tags and the coinbase on the live path | done |
| 2.6d | Cut over to the AGC chain and delete Mimblewimble | done |
| 2.7 | Credit demurrage to city counters | done |
| 2.8 | Replay the rules and meet the throughput gate | done |
| 2.9 | Reject every known attack | done |

## Epic 3: A wallet that tells the truth

| Story | Title | Status |
|---|---|---|
| 3.0 | Specify the wallet UX before it is built | done |
| 3.1 | Create a wallet and keep its notes | done |
| 3.2 | Find payments sent to me | done |
| 3.3 | Pay someone | retired |
| 3.4 | Show what I really own | done |
| 3.5 | Choose my city | done |
| 3.6 | Prove a payment on a phone | done |
| 3.7 | The wallet scans and sends through a real node | done |

## Epic 4: Miners secure AGC by merge-mining with Monero

| Story | Title | Status |
|---|---|---|
| 4.1 | Merge-mine AGC with Monero across many nodes | done |
| 4.2 | Mine AGC alongside Tari in one Monero coinbase | done |
| 4.3 | Guard the early chain with founder checkpoints | done |
| 4.4 | Retire checkpoints by rule | done |
| 4.5 | Relay large blocks fast enough | done |
| 4.6 | Stand up launch merge-mining | held |
| 4.7 | Compact relay runs on the live path, and a proof variant cannot stall it | done |
| 4.8 | Propagation, orphan rate and kept bytes are measured across two machines | done |

## Epic 5: A city pays a person for work, in stages

| Story | Title | Status |
|---|---|---|
| 5.2 | ~~Register an award signed by m judges~~ **Register an award signed by the city's key** | done |
| 5.3 | Release payment in stages | done |
| 5.4 | Mint the zone deposit at payout | done |
| 5.5 | Hold funds for approved work | done |
| 5.6 | Settle payout privacy | done |
| 5.7 | Cancel an award and release its encumbrance | done |

## Epic 6: A public testnet under real load

| Story | Title | Status |
|---|---|---|
| 6.0 | ~~Run both mechanisms~~ **Run ALL FOUR mechanisms** end to end on the private network | done |
| 6.1 | Open a public testnet | backlog |
| 6.2 | Hold a stated load for weeks | backlog |
| 6.3 | Price spam against the fee floor | backlog |
| 6.4 | Prune proofs and measure state | done |
| 6.5 | Give operators what they need to run nodes | backlog |
| 6.6 | Attack the public testnet | backlog |
| 6.7 | TestNet has city keys that someone holds | backlog |
| 6.7a | One city-key generator for TestNet and MainNet (D-921) | done |
| 6.8 | A social-layer stub issues codes and signs awards on TestNet | backlog |

## Epic 7: Audited launch with a frozen genesis

| Story | Title | Status |
|---|---|---|
| 7.1 | Audit the circuits | backlog |
| 7.2 | Audit the consensus code | backlog |
| 7.3 | Close the audit findings | backlog |
| 7.4 | Publish a reproducible genesis | backlog |

## Epic 9: Node follow-ups

| Story | Title | Status |
|---|---|---|

## Epic 10: The Foundation's term decision (D-208)

| Story | Title | Status |
|---|---|---|

## Epic 11: The plain 10 % cap, everywhere (D-209)

| Story | Title | Status |
|---|---|---|

## Epic 12: Hardening the Tari remnants (Vikram's first review)

| Story | Title | Status |
|---|---|---|

## Epic 14: The payment proof moves to PLONK (D-233)

| Story | Title | Status |
|---|---|---|
| 14.1 | Freeze what the new transaction carries | done |
| 14.2 | Re-derive the fee and width constants for the new size | done |
| 14.3 | Poseidon2 runs natively in the node and the wallet | done |
| 14.4 | The real circuit and a reproducible setup | done |
| 14.5 | A Rust verifier and a strict codec | done |
| 14.6 | The wallet proves with a pinned prover | done |
| 14.7 | The two-input circuit | done |
| 14.8 | The node cuts over and `bb` leaves | done |
| 14.8a | The two-input payment rides its own list | done |
| 14.9 | Ten nodes on the new proof | done |
| 14.10 | Attack the new stack | done |
| 14.11 | The documents and the audit scope say what is true | done |
| 14.12 | Each proof is checked once, and a block's proofs in parallel | done |

## Epic 15: The header stops carrying P2Pool's coinbase for ever (DW-107)

| Story | Title | Status |
|---|---|---|
| 15.1 | The header hash binds a hash of `pow_data` | done |
| 15.2 | A pruned node drops the coinbase prefix below the rewind floor | done |
| 15.3 | Serving history to a fresh node has a budget charged by work | done |
| 15.4 | Decide the default at the public testnet (Story 6.4b) | held |
| 15.5 | The record states the accepted I-10 bend | done |

## Epic 16: A strong, stable AGC (the security benchmark, closed category by category)

| Story | Title | Status |
|---|---|---|
| 16.1 | The security target and the accepted limits are written down | done |
| 16.2 | The zero-knowledge and encryption arguments are written, and a failed entropy read refuses | done |
| 16.3 | The soundness-break tabletop: a turnstile over D-222's hook, step by step | done |
| 16.4 | The legitimate note-pool total is audited every block, across a reorg | done |
| 16.5 | Constants that depend on each other are tested together, and the state is differentially tested against the model | done |
| 16.6 | The wallet says whose word it is showing (D-803) | done |
| 16.7 | One tool signs every authority message, m-of-n runs in a ten-node block, and no signature crosses networks | done |
| 16.8 | Authority keys are written down, with the city-key replacement rule put to the founder | done |
| 16.9 | Wallet queries stop naming what the wallet wants | done |
| 16.10 | The prover that runs is the prover that was hashed, and the local threat model is written | done |
| 16.11 | Setup and prover reproduce on another machine | done |
| 16.12 | Storage survives real faults, and the restart leg repeats | done |
| 16.13 | A fuzzer on every decoder a peer can reach | done |
| 16.14 | Every reachable method is listed with its caller and budget, and the updater is gone | done |
| 16.15 | Local CI is seen green on a clean `main` head | done |
| 16.16 | Relay tripwires: the frame and the fetch path | done |
| 16.17 | Ten nodes under attack: the checkpoint door, a partition past the rewind cap, one honest peer among hostile ones | done |
| 16.18 | Incentives: each strategy's payoff, bound and rule | done |
| 16.19 | The social-layer contract is written (D-802) | done |
| 16.20 | AGC has its own `SECURITY.md`, an incident runbook and alerts that tell failures apart | done |
| 16.21 | The benchmark is re-run and scored by someone who built none of it | ready-for-dev |
| 16.22 | The wallet shows "seen by the network", never as a confirmation (D-805 §6) | done |
| 16.23 | The assurance jobs run what they claim | done |
| 16.24 | A lost or stolen city key is replaced by a two-key re-key (D-812) | done |
| 16.25 | A block too large for one message is synced in pieces (D-815) | done |
| 16.26 | A weekly chain-health digest any operator can run (D-817) | done |
| 16.27 | The home node prunes by default and shows the archives it sees (D-815 §5, D-820) | done |
| 16.29 | Time budgets are tested against the work they bound, on the slowest machine (D-823) (D-823) | done |
| 16.30 | Nothing is dropped in silence, and no tool reports success it did not see (D-823) (D-823) | done |
| 16.31 | Every ten-node leg ends on the same liveness checks and reads its numbers from the node (D-823) (D-823) | done |
| 16.32 | The harness runs at production size and on the slowest machine (D-823) (D-823) | done |
| 16.33 | After every merge the server runs the quick legs, and a red leg bisects itself (D-823) (D-823) | done |
| 16.34 | Fuzzers and node mutants run every night; a surviving mutant needs a killing test or a signed exception (D-823) (D-823) | awaiting-operator |
| 16.35 | A story names the tests its categories lack, and a story that changes peer-facing code gets an attacker''s read (D-823) (D-823) | done |
| 16.36 | Every resource budget keeps an honest peer served while an attacker fills it (D-823) (D-823) | done |
| 16.37 | A payment proved on one network is refused on every other (D-823) (D-823) | done |
| 16.38 | Each network's note tree starts from its own leaf (D-824) | done |
| 16.39 | A re-key's revision is the next one (D-825) | done |
| 16.40 | The sixth batch's reds are fixed (D-926) | done |

## Epic 17: Pre-freeze corrections from the external-audit assessments (gates Story 1.12)

| Story | Title | Status |
|---|---|---|
| 17.1 | A clean-tree CI record at HEAD, and a push that refuses a stale one (D-828) | done |
| 17.2 | The three red ten-node legs are explained, and each is green or ruled (D-828) | done |
| 17.3 | The ledger is made true, and the gate refuses an open entry whose owner is done (D-828) | done |
| 17.4 | The matrix, the road and the benchmark tell the truth (D-828) | done |
| 17.5 | A commit that moves a consensus file names its ruling (D-828) | done |
| 17.6 | Every consensus constant and every security argument in one register, with a test (D-828) | done |
| 17.7 | A treasury fuzzer on the reference model, with a thief among the actors (D-828) | done |
| 17.8 | The node judges the treasury fuzzer's scripts (D-828) | done |
| 17.9 | A difficulty laboratory on the real Rust LWMA (D-828) | done |
| 17.10 | H-8 re-run on the code's widening rule (D-828) | done |
| 17.11 | The documents the freeze reads say what the chain does (D-828) | done |
| 17.12 | An award's identity names its city, its expiry and its chain (D-828) | done |
| 17.13 | A voided award frees its funds at the switch, and the cap snapshot agrees with the specification (D-828) | done |
| 17.14 | A cancellation's fee is charged outside the monthly cap (D-828) | done |
| 17.15 | The RandomX seed age and the future-time limit fit a 60 s block (D-828) | done |
| 17.16 | The per-block item limits are re-derived per hour, with room kept for a re-key batch (D-828) | done |
| 17.17 | The header's real size is measured, and the template keeps a margin for it (D-828) | done |
| 17.18 | The header leaves the fee weight (D-828) | done |
| 17.19 | A term seal's revision is the next one, and a Foundation payment expires within a week (D-828) | done |
| 17.20 | `body_root` and the block codec read the list set of the header's version (D-828) | done |
| 17.21 | A test-only seventh list activates at a height on LocalNet (D-828) | done |
| 17.22 | An address names its network (D-828) | done |
| 17.23 | A relaunch must change a genesis input: the launch nonce (D-828) | done |
| 17.24 | Every consensus constant enters the genesis id (D-828) | done |
| 17.25 | A genesis stamped at the launch instant is safe, and the build checks the stamp against its anchor (D-828) | done |
| 17.26 | The circuits look `k` up in the frozen table, and the age leaves the statement (only if the founder answers yes to B2) (D-828) | done |
| 17.26a | The new payment circuits are written beside the running ones (D-904) | done |
| 17.27 | The node, the wallet and the genesis carry the age-free statement (only if the founder answers yes to B2) (D-828) | done |
| 17.28 | `SURGE_FACTOR` is lowered from 10 to 3 (B3 answered (b) by the room, D-919; questions answered by D-920) (D-828) | done |
| 17.29 | A human reads the consensus diff before the freeze tag (only if the founder answers yes to B4) (D-828) | backlog |
| 17.30 | The two authority keys' provenance is written down, or the keys are regenerated (as the founder answers B6) (D-828) | retired |

## Epic 18: Pre-testnet hardening from the external-audit assessments (gates Story 6.1)

| Story | Title | Status |
|---|---|---|
| 18.1 | The wallet refuses a scheme it cannot honour, and escapes what a node says (D-828) | done |
| 18.2 | The wallet reports a payment as the chain holds it: spent by another, pending, and how deep (D-828) | done |
| 18.3 | A retry re-offers the same bytes (D-828) | done |
| 18.4 | A rescan command, the spends of recovered notes learned, and a tip too high for the clock refused (D-828) | done |
| 18.5 | One process holds a wallet store, and a payment never mined can be let go (D-828) | done |
| 18.6 | Dust cannot grow a wallet without bound (D-828) | done |
| 18.7 | The peer-RPC session pool keeps room for peers we chose, capped per address range (D-828) | done |
| 18.8 | Free ids cannot pin the streams or the sync gate (D-828) | done |
| 18.9 | The steady outbound pool spreads across address ranges (D-828) | done |
| 18.10 | A scripted hostile peer that speaks the real wire (D-828) | done |
| 18.11 | The hostile peer's scripts run in the ten-node tier (D-828) | done |
| 18.12 | Checks before proof of work cost what they should: the RandomX build budget and the coinbase extra field (D-828) | done |
| 18.13 | A stuck node says so (D-828) | done |
| 18.14 | The supply audit follows the node's rule and runs from blocks alone (D-828) | done |
| 18.15 | A testnet build stops on a supply difference (D-828) | done |
| 18.16 | The messaging and DHT surface is in the interface inventory (D-828) | done |
| 18.17 | Verify speed on a quiet hobbyist machine, and the junk charge stated against it (D-828) | done |
| 18.18 | A list activated at a height runs on ten nodes (D-828) | done |
| 18.19 | A re-key batch is signed in two halves, with no clear seed on disk (D-828) | done |
| 18.20 | Every constraint of the payment circuits is shown to bite, and every honest payment to prove (founder, 2026-11-25, D-831) | done |
| 18.21 | The Rust verifier is held by a second oracle, a known trapdoor and real proofs on the node's path (founder, 2026-11-25, D-831) | done |
| 18.22 | agc_prover's witness reader takes one text for each number (DW-2235, D-915) | done |

## Epic 19: AGC is really mined: merge mining, difficulty and timestamps proven (category AGC-07)

| Story | Title | Status |
|---|---|---|
| 19.1 | The difficulty laboratory gains the strategies a real network meets (D-834) | done |
| 19.2 | The room and the founder rule on a pool that leaves and on back-dating after a gap (D-834) | done |
| 19.2b | Candidate rules for a pool that leaves are measured, and the founder rules (D-905) | done |
| 19.2c | A Monero version number nobody has confirmed refuses no block (D-905) | done |
| 19.2d | A second round of named rules, and today's rule under DW-1912, are measured (D-908) | done |
| 19.2e | The rise cap of D-855 is measured before it is built (DW-1916) | done |
| 19.2f | A third round measures ASERT with a 4 h time constant plus the 1.010 cap on one fixed integer form (D-856, DW-1926) | done |
| 19.3 | The liveness rule the founder ruled is built (only if Story 19.2 rules for one) (D-834) | done |
| 19.4 | How many RandomX keys a chain can make a node build is measured (D-834) | done |
| 19.4b | A bound on RandomX key churn is built (only if Story 19.2 rules for one) (D-834) | retired |
| 19.4c | Key churn on a competing branch delays no reorg, and a key cycle is measured (D-905) | done |
| 19.5 | A fresh node's first sync cannot be starved of a RandomX build (D-834) | done |
| 19.6 | The coinbase proof is tested at the shapes real Monero blocks have (D-834) | done |
| 19.7 | A test can set the clock, and the timestamp limits are tested to the second (D-834) | done |
| 19.8 | The merge-mining data has fuzz targets (D-834) | done |
| 19.9 | Replays and Monero's version-raise day are tested, and the dead merge-mining paths go (D-834) | done |
| 19.10 | The proof-of-work code joins the night mutation suite (D-834) | backlog |
| 19.11 | `agc_miner` solves for real (D-834) | done |
| 19.11b | The template tells a miner what it needs, and the node reports its hashrate (D-834) | done |
| 19.12 | A header mined at TestNet's floor, and RandomX's own vectors, are committed fixtures (D-834) | done |
| 19.13 | Fork choice is tested on branches whose difficulty really differs, in process (D-834) | done |
| 19.13b | A test-only network profile whose difficulty is free to move (D-834) | done |
| 19.14 | The node answers P2Pool's first two merge-mining calls (D-834) | done |
| 19.15 | The node accepts a solution from P2Pool (D-834) | done |
| 19.16 | Real P2Pool mines AGC and Monero together, once (D-834) | done |
| 19.17 | Ten nodes run the difficulty algorithm with real hashing (D-834) | not tracked |
| 19.18 | Two hosts mine at TestNet constants through hashpower that comes and goes, a Monero stall and two seed rotations (D-834) | backlog |
| 19.19 | The hostile peer plays a fresh RandomX key per block and the oversized coinbase field (D-834) | done |
| 19.20 | The cost of attacking AGC by merge mining is computed (D-834) | done |
| 19.21 | The procedure for a change in Monero or P2Pool is written (only once the founder names who watches) (D-834) | done |
| 19.22 | The category's record is made true (D-834) | backlog |

## Epic 20: A node that free identities cannot eclipse (category AGC-09)

| Story | Title | Status |
|---|---|---|
| 20.1 | Only peers the node dialled enter its outbound pool (D-834) | done |
| 20.2 | "Seen" means the node dialled it and it answered, and peer rows are bounded by source (D-834) | done |
| 20.3 | The address-range cap counts what will be dialled (D-834) | done |
| 20.4 | Only authenticated work counts at the sync gate, and every exit judges the claim (D-834) | done |
| 20.5 | "Proven" means a sync that finished (D-834) | done |
| 20.6 | The category's record is made true, and the two stories never attacked are attacked (D-834) | done |
| 20.7 | A test network whose nodes have real, distinct addresses (D-834) | done |
| 20.8 | The hostile peer serves, lies and judges itself (D-834) | done |
| 20.9 | The hostile peer's remaining scripts (D-834) | done |
| 20.10 | A fair sync gate (D-834) | done |
| 20.11 | The gate's ceiling fits the job (D-834) | done |
| 20.12a | Push slots keep room for the peers the node chose (D-834) | done |
| 20.12b | Streams that must move, with room kept for the peers the node chose (D-834) | done |
| 20.13 | A slow honest peer is not punished (D-834) | done |
| 20.14 | Standing, bans and boxes survive a restart (D-834) | done |
| 20.15a | Anchors: the peers that served a node are dialled first after a restart (D-834) | done |
| 20.15b | A tried and a new table (D-834) | done |
| 20.15c | A fresh network's seed enters the tables (D-927) | done |
| 20.16 | An operator can pin peers, and can talk to named peers alone (D-834) | done |
| 20.17 | The inherited messages AGC does not need are closed or bounded (D-834) | done |
| 20.18 | Inbound connections: a rate per source, wider groups and a fair reaper (D-834) | done |
| 20.19 | A penalty that follows the address range (D-834) | done |
| 20.20 | The gate, the sync wire and the gossip handlers are fuzzed (D-834) | done |
| 20.21 | The peer defences join the night mutation suite (D-834) | done |
| 20.22a | The gate and stream attacks run against one honest peer, and the deadline is measured (D-834) | done |
| 20.22b | The connection attacks run against one honest peer (D-834) | done |
| 20.23 | The same after a restart, from a poisoned start, and with one honest archive (D-834) | done |
| 20.24 | The main legs run over a real link between two hosts (D-834) | backlog |
| 20.25 | The operator can see an eclipse coming (D-834) | done |
| 20.26 | The peer policy, and what a node depends on, are written (D-834) | done |
| 20.27a | DNS seeds are verified, and a node survives one hostile seed (D-834) | done |
| 20.27b | Seed nodes are named (only once the founder names the operators) (D-834) | backlog |
| 20.28 | An inbound peer through Tor is not exempt from every address limit (D-834) | done |
| 20.29 | Upstream Tari's comms and DHT fixes are ported (DW-938, D-915) | backlog |

## Epic 21: A wallet that believes only what it can check, and says whose word the rest is (category AGC-16)

| Story | Title | Status |
|---|---|---|
| 21.1 | A node cannot make the wallet miss its own note under the true root (D-835) | done |
| 21.2 | A node cannot roll a checked wallet back further than the chain can reorganise (D-835) | done |
| 21.3 | The offer path and "Paid" read who spent the note (D-835) | done |
| 21.4 | The depth of a payment is measured from the wallet's own scanned tip (D-835) | done |
| 21.5 | A node's claim about a city is its word, and the user may override it (D-835) | done |
| 21.6 | A call to a node ends, whatever the node does (D-835) | done |
| 21.7 | The category's record is made true, and the wallet's hostile tests run on every wallet change (D-835) | done |
| 21.8 | A pruning home node can confirm a payment (D-835) | done |
| 21.9 | A payment's inclusion is a fact of the chain the wallet scanned (D-835) | done |
| 21.10 | A refusal is one node's word, and a false one cannot cost a second payment (D-835) | done |
| 21.11 | The archive keeps what the node said, and can be compared with a second node without sending it the payment (D-835) | done |
| 21.12 | A scripted hostile node drives the real wallet, its real store and its words (D-835) | done |
| 21.13 | A real `agc_node` can be made to lie to wallets (D-835) | done |
| 21.14 | A rewriter on the wire between wallet and node (D-835) | done |
| 21.15 | The node's wallet routes are tested against pruning, syncing, a restart and a reorg (D-835) | done |
| 21.16 | The wallet's decoders and its payment state machine are fuzzed (D-835) | done |
| 21.17 | The wallet's trust code joins the mutation suite (D-835) | done |
| 21.18 | The wallet checks that the blocks it scanned form a chain from its network's genesis (D-835) | done |
| 21.19 | The wallet learns its notes' spends from the chain (D-835) | done |
| 21.20 | A node says when it is not the chain (D-835) | done |
| 21.21 | Every sentence about money names its source, and received money is shown as arriving until it is deep (D-835) | done |
| 21.22 | The store is bounded for every note size (D-835) | done |
| 21.23 | Two nodes means two, as far as a wallet can tell (D-835) | done |
| 21.24a | The supported way to reach one's own node from another device is a tunnel, written and tested (D-835) | done |
| 21.24b | The wallet speaks TLS to its node, with the node's certificate pinned (D-835) | done |
| 21.25 | The home preset carries a door for the owner's wallet (D-835) | done |
| 21.26a | The wallet keeps a record of what it sent, and a restore says what it brings back (D-835) | done |
| 21.26b | A payer can hand over a receipt, and anyone can check it (D-835) | done |
| 21.27 | The research note D-803 names is written (D-835) | done |
| 21.28 | The real wallet binary meets a live network (D-835) | done |
| 21.29 | The real wallet against a real node made hostile (D-835) | done |
| 21.30 | The wallet on one host, its node on the other, and someone in between (D-835) | backlog |
| 21.31 | A wallet checks a founder checkpoint (only if the founder says yes) (D-835) | done |
| 21.32 | A user can choose a second node that is really someone else's (D-835) | done |
| 21.33 | The trust model is said where a user meets it (D-835) | done |
| 21.34 | An attacker reads the wallet and its node routes after this epic (D-835) | done |
| 21.35 | The root window's length reaches the wallet from its one definition (D-835) | done |

## Epic 22: A payment reveals only what is measured and said (category AGC-17)

| Story | Title | Status |
|---|---|---|
| 22.1 | An observer that reads blocks alone measures what a payment gives away (D-836) | done |
| 22.2 | The founder rules the statement's three open questions on one page (D-836) | done |
| 22.3 | The change output is not labelled (only if the founder rules yes) (D-836) | done |
| 22.4 | A coinbase is stamped with the epoch that appends its leaf (only if the founder rules yes) (D-836) | retired |
| 22.5 | What a fee and the free public bytes reveal is stated (D-836) | done |
| 22.6 | The privacy sentences Story 17.11 does not reach are made true now (D-836) | done |
| 22.7 | The category's record is made true (D-836) | done |
| 22.8 | The wallet tells the truth about age and city, and hides the city where it credits nothing (D-836) | done |
| 22.9 | The wallet's first requests and its retries do not name it (D-836) | done |
| 22.10 | The time a scan takes does not show what the wallet found (D-836) | done |
| 22.11 | `status` names a payment to a node only when the scan cannot decide (D-836) | done |
| 22.12 | Miners and Foundation payees are paid to one-time keys (D-836) | done |
| 22.13 | A payout is not found by a lookup (D-836) | done |
| 22.14 | What lies on disk does not tell a passer-by what was spent (D-836) | done |
| 22.15 | A payment the sender hid can be recovered, and discovery is not promised (D-836) | done |
| 22.16 | Whether a wallet has more than one address is decided (D-836) | done |
| 22.17 | A node's pool is not a public index (D-836) | done |
| 22.18 | Tor is honest or absent (D-836) | done |
| 22.19 | The node's fingerprint, its logs and its relay order give away less (D-836) | done |
| 22.20 | Traffic that looks like people (D-836) | done |
| 22.21 | Every wallet command's requests are recorded and compared across wallets (D-836) | done |
| 22.22 | A spy peer measures where payments come from (D-836) | done |
| 22.23 | Owner and stranger behave alike under any answer, and the privacy code is mutated (D-836) | done |
| 22.24 | Linkage is measured at three volumes (D-836) | done |
| 22.25 | Where payments come from is measured on a network with real addresses (D-836) | done |
| 22.26a | The room rules on relay origin cover, on the measured figure (D-836) | done |
| 22.26b | A stem phase hides a payment's origin (only if the room rules to build it) (D-836) | retired |
| 22.27 | Origin timing over a real link (D-836) | backlog |
| 22.28 | What the social layer reaches beyond its design is measured (D-836) | done |
| 22.29 | The privacy statement carries the measured figures (D-836) | done |
| 22.29a | The privacy statement is written now, from the code (D-836) | done |
| 22.30 | The founder's second privacy page: K-2 in words, I-7's guarantee, the fee, the scan's cost and a reader (D-836) | done |
| 22.31 | Jean reads the design for deanonymisation, and Vikram the node changes (D-836) | done |

## Epic 23: Every authority key survives a quantum computer (D-844)

| Story | Title | Status |
|---|---|---|
| 23.1 | The hybrid authority signature is defined once and modelled (D-844) | done |
| 23.2 | The node has one hybrid verifier, and it checks the cheap half first (D-844) | done |
| 23.3 | The 28,414 city keys are hybrid (D-844) | done |
| 23.4 | The Foundation signer is hybrid (D-844) | done |
| 23.5 | The founder checkpoint key and both halves of a re-key are hybrid (D-844) | done |
| 23.6 | The signing tools make and keep hybrid keys (D-844) | done |
| 23.6a | The key ceremony can be checked and rehearsed (D-844) | done |
| 23.7 | Ten processes run every authority item signed hybrid (D-844) | done |
| 23.8 | The founder makes the MainNet and TestNet hybrid keys (D-844) | backlog |
| 23.9 | The founder makes the MainNet city keys (DW-705) (D-919) | backlog |

## Epic 24: A quantum break does not end AGC (D-845)

| Story | Title | Status |
|---|---|---|
| 24.1 | The quantum-break playbook is written (D-845) | done |
| 24.2 | A hash-based migration proof is measured (D-845) | done |
| 24.3 | D-222's hook carries a proof of the measured size (D-845) | done |
| 24.4 | The founder's page on the note encryption after D-844 (D-845) | done |
| 24.5 | The founder rules the two red items (D-847) | done |
| 24.6 | The quantum emergency mode is specified and built dormant (only if the founder rules yes) (D-847) | done |
| 24.7 | Notes are encrypted under a per-pair key after a hybrid handshake (only if the founder rules yes) (D-847) | done |
| 24.7a | The circuits and the node cut over to the pair-key payment and the new nullifier (D-848, D-900) | done |
| 24.7b | A restored wallet never reuses a tag, and the costs are measured (D-848) | done |
| 24.7c | Every multi-site wire of the new circuits has its mutant and attack case, the prove harness is committed, and the cutover documents are written (D-909) | done |
