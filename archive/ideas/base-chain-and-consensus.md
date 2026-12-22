# Base chain and consensus: ideas not adopted

This file records the base chains, consensus rules, difficulty rules, checkpoint designs and launch models that AggoraCoin (AGC) tried, considered or proposed and did not adopt, and why each one ended. For orientation, AGC today is its own proof-of-work chain, forked from Tari v6.0.0, merge-mined with Monero, with a 60 s block target; nothing in it has been externally audited, and the simulations quoted here are simulations.

| ID | Idea | Status | Date | Reason in one line |
|---|---|---|---|---|
| CON-1 | A fork of Monero as the base chain | Removed | 2026-09-12 | Hiding the city among 15,000 cities inside each payment cost about 937 KB an output |
| CON-2 | The finding that changing the base chain offers nothing | Retracted | 2026-09-17 | It compared replacement chains only and missed the value of a different proof system |
| CON-3 | AGC as a program on Aleo, written in Leo | Superseded | 2026-09-18 | Every fee would be paid in Aleo's currency to Aleo's validators |
| CON-4 | A second layer on Aleo operated by AGC | Rejected | 2026-09-18 | Its operator would see every payment, and whoever holds the data could freeze users |
| CON-5 | AGC as a contract on Aztec | Not adopted | 2026-09-18 | Alpha software, too slow for the target, and fees paid in another currency |
| CON-6 | Noir alone as the base | Rejected | 2026-09-17 | Noir is a circuit language, not a chain |
| CON-7 | Writing the node from scratch | Not adopted | 2026-09-18 | About 53,000 lines would have to be rebuilt to reach what a fork already had |
| CON-8 | Forking the Tari commit used in the spike | Superseded | 2026-09-23 | The next release already contained a merged security fix |
| CON-9 | Following upstream Tari continuously | Rejected | 2026-09-18 | Tari changes daily and AGC replaces its core rules; rebases must be deliberate |
| CON-10 | Tari's other proof-of-work algorithms | Removed | 2026-09-18 | AGC takes its security from merge-mining with Monero and needs one algorithm |
| CON-11 | The Mimblewimble transaction model inherited from Tari | Removed | 2026-10-18 | AGC needs notes, nullifiers and a public city amount, which Mimblewimble does not provide |
| CON-12 | Tari's validator-node and template layer | Removed | 2026-09-23 | It serves Tari's own second layer, which AGC does not have |
| CON-13 | Validators or proof of stake instead of proof of work | Rejected | 2026-09-18 | They create identifiable, privileged holders and a stake that conflicts with demurrage |
| CON-14 | Standalone proof of work | Rejected | 2026-09-18 | A new chain alone would have little hashrate and be cheap to attack |
| CON-15 | Masternodes and ChainLocks | Deferred | 2026-08-28 | A collateral-backed class of nodes concentrates power and shelters coins from demurrage |
| CON-16 | Finality by voting, block graphs and weak blocks | Not adopted | 2026-11-06 | Each needs stake, a different chain model, or research-grade rules |
| CON-17 | A 120 s block target | Superseded | 2026-11-13 | It doubled the wait for a first confirmation |
| CON-18 | A 30 s or 10 s block target | Rejected | 2026-11-13 | Stale blocks cancel most of the gain and node cost doubles again |
| CON-19 | The assumption that merge-mining ties AGC's pace to Monero's | Retracted | 2026-09-24 | Measurement showed AGC's difficulty responds only to AGC's own blocks |
| CON-20 | Tuning the target so the mean interval is exact | Rejected | 2026-09-24 | The drift is small, harmless to the arithmetic and close to a calendar month |
| CON-21 | A consensus cap on the size of P2Pool's coinbase | Not adopted | 2026-11-06 | A useful cap would shut out the small-miner pools AGC wants |
| CON-22 | A rewind cap of 720 blocks after the move to 60 s | Rejected | 2026-11-14 | It would have halved the protected time from a day to half a day |
| CON-23 | No rewind cap, or a cap with no recovery path | Rejected | 2026-10-16 | One removes a safeguard; the other leaves operators without a remedy |
| CON-24 | Automatic resynchronisation past the rewind cap | Rejected | 2026-10-16 | It would undo the protection the cap gives |
| CON-25 | Using a founder checkpoint to move a node to another chain | Rejected | 2026-10-08 | A checkpoint may forbid leaving a chain, not order a node onto one |
| CON-26 | Monero's checkpoint model unchanged | Rejected | 2026-09-27 | It is warn-only by default and has no rule for ending |
| CON-27 | Other rules for retiring checkpoints | Rejected | 2026-09-28 | They could not be computed, could be reset, or had no deadline |
| CON-28 | Checkpoints that select a branch, or may only name old blocks | Superseded | 2026-09-28 | Limiting the power by block age did not price the abuse it was meant to stop |
| CON-29 | A checkpoint as a block list | Rejected | 2026-10-30 | It would refuse valid blocks instead of restricting reorganisation |
| CON-30 | An opt-in flag to enforce retired checkpoints, and an unverified waiting list | Removed | 2026-11-14 | One was never usable; the other stored data before checking it |
| CON-31 | A minimum-chain-work rule | Deferred | 2026-11-14 | No honest value can be set before real hashrate exists |
| CON-32 | A founder multisig, or a second key in consensus | Superseded | 2026-11-13 | The founder chose one key with a backup copy |
| CON-33 | Raising the difficulty rule's solve-time cap | Not adopted | 2026-12-08 | Faster recovery from a stop made blocks far too fast afterwards |
| CON-34 | Emergency difficulty cuts and late-block discounts | Not adopted | 2026-12-08 | None met every line of the simulation, and some depended on a stamp the miner chooses |
| CON-35 | ASERT difficulty with time constants of 30 min, 1 h and 4 h | Not adopted | 2026-12-08 | Accurate pace, but many extra blocks when mining power arrives suddenly |
| CON-36 | ASERT 4 h combined with the 1.010 rise cap | Not adopted | 2026-12-08 | It made the launch hour and sudden joins worse than the cap alone |
| CON-37 | Other sizes and additions to the difficulty rise cap | Not adopted | 2026-12-08 | Looser caps failed lines, and a second bound was costly at launch |
| CON-38 | Other limits on block time stamps in the future | Superseded | 2026-11-26 | 240 s was the largest value tried that met the pace line |
| CON-39 | A lower time bound to stop back-dating after a gap | Not adopted | 2026-12-07 | Later nodes cannot tell a back-dated header from an honest one |
| CON-40 | Limiting the number of RandomX keys in a window of blocks | Rejected | 2026-12-07 | One miner could use up a shared allowance and exclude honest miners |
| CON-41 | Refusing headers from a guessed Monero version | Superseded | 2026-12-07 | An unconfirmed number could have refused honest blocks |
| CON-42 | A private agreement with a large mining pool | Rejected | 2026-09-27 | It would hand the pool most early coins, a premine in effect |
| CON-43 | A consensus limit on each pool's share of blocks | Rejected | 2026-09-28 | A pool can appear as many identities |
| CON-44 | Launching without a readiness gate, in secret, or with a planned restart | Rejected | 2026-09-28 | Each weakens the claim that outsiders could mine from the start |
| CON-45 | Anchoring the genesis to a Bitcoin block | Superseded | 2026-09-28 | A Monero block serves the same purpose and AGC already depends on Monero |
| CON-46 | A rule binding the first block to a launch window | Rejected | 2026-12-09 | If no block arrived in the window, the chain could not start |
| CON-47 | A short payout address for P2Pool miners | Rejected | 2026-12-09 | A public short address cannot derive AGC's one-time keys |
| CON-48 | The claim that P2Pool shares AGC rewards among its miners | Retracted | 2026-12-11 | A run with the real software showed that it does not |
| CON-49 | City keys that can never be replaced | Superseded | 2026-11-14 | A lost or stolen key would have ended or endangered a city for ever |
| CON-50 | Other designs for replacing a city key | Rejected | 2026-11-14 | Each was slower in an emergency, easier to abuse, or harder to operate |
| CON-51 | Accepting that a payment could be valid on two networks | Rejected | 2026-11-19 | A distinguishing first leaf removes it at no cost in payment bytes |
| CON-52 | Earlier designs for the block body root | Superseded | 2026-10-25 | They left some block contents outside the header, or were more complex than needed |
| CON-53 | Tari's decreasing coinbase maturity | Rejected | 2026-09-28 | A falling maturity lets later blocks mature before earlier ones |
| CON-54 | A founder power to delete or prune other people's transactions | Rejected | 2026-11-14 | No party may remove data from other people's nodes |
| CON-55 | A deterministic network simulator | Not adopted | 2026-11-16 | The founder ruled it out when choosing small testing investments |

## CON-1: A fork of Monero as the base chain

**Status.** Removed (2026-09-12).

**What it was.** The first AGC design was a fork of the Monero C++ node, using ring signatures and hidden amounts, with demurrage routed to a hidden city.

**Why it was considered.** Monero offered a proven private currency, its emission schedule and RandomX mining.

**Why it was not adopted.** Each payment had to prove it credited one of about 15,000 city treasuries without showing which one. The design priced this at 937 KB per output, and verification had a measured floor of about 75 ms per output. The cost came from work over the whole city roster inside each payment, not from Monero's block limits.

**What replaced it.** First a program on Aleo (CON-3), then AGC's own chain (D-8). The city is now declared openly, which removes the roster-wide proof.

**What would reopen it.** The record gives no trigger. Because the city is now public, part of the original objection no longer applies, and the base comparison should be repeated before the old figures are reused.

**Sources.** D-1, D-8; `archive/eras/monero/Monero-framework-limits.md`, `archive/eras/monero/Block-size-constraints.md`, `archive/eras/monero/ALEO-BASE-CHANGE.md`

## CON-2: The finding that changing the base chain offers nothing

**Status.** Retracted (2026-09-17).

**What it was.** An analysis of 2026-08-28 concluded that moving away from Monero would gain nothing.

**Why it was considered.** It was the project's first scored comparison of base chains, made while the size of a payment on the Monero design was still unsolved.

**Why it was not adopted.** The author withdrew it on 2026-09-17. The scorecard compared chains and did not weigh what a zero-knowledge proof on a new base would remove (the ring, decoy ages, and the proof over the roster), nor a whole class of new costs such as fees in a foreign currency.

**What replaced it.** The assessment in the base-change document, and later the decision to build AGC's own chain (D-8).

**What would reopen it.** Nothing. It is kept because the error is instructive: a comparison must score the mechanisms a base allows, not only the bases.

**Sources.** D-1; `archive/eras/monero/ALEO-BASE-CHANGE.md` section 4, `archive/eras/monero/Monero-framework-limits.md`

## CON-3: AGC as a program on Aleo, written in Leo

**Status.** Superseded (2026-09-18).

**What it was.** AGC as a smart contract on Aleo. Private records would hold coins, and Aleo's public on-chain state would hold the city counters.

**Why it was considered.** Aleo supplied private records, proofs and a running network, so AGC would not have to operate a chain. It was the chosen base from 2026-09-17 to 2026-09-18 (D-5).

**Why it was not adopted.** Users would need Aleo credits to spend AGC. A spend was measured at 2,139 microcredits, about 25.7 million credits a year for one billion wallets paying monthly. The 386 payments a second this needs is about 7.7 times the whole chain's cited capacity of about 50. The program's upgrade rule is permanent at deployment, about 25 to 33 identifiable validators could decline to include it, and the public randomness could be influenced by a block leader.

**What replaced it.** AGC's own chain with fees in AGC (D-8).

**What would reopen it.** The record names no trigger. The founder's first priority, that every cost is paid in AGC, would have to change.

**Sources.** D-5, D-8; `archive/eras/aleo/base-comparison.md`, `archive/eras/monero/ALEO-BASE-CHANGE.md`, `docs/decisions/decision-record.md`

## CON-4: A second layer on Aleo operated by AGC

**Status.** Rejected (2026-09-18).

**What it was.** AGC payments would be batched off chain by an AGC operator, which would post one proof per batch to Aleo.

**Why it was considered.** It was an attempt to keep the Aleo base while cutting its fees.

**Why it was not adopted.** Posting payment data on Aleo has a floor of 224 to 525 microcredits a payment. Keeping the data off chain was first claimed to reach 15 to 150 microcredits. That claim was corrected the same day: a layer written in Leo covers about 48 to 384 payments per check, giving about 390 to 920 microcredits, 2 to 5 times cheaper than Aleo directly. Proving was estimated at about 10 million dollars a year for one billion wallets. The operator would see every payment, and the party holding the data could stop users from withdrawing.

**What replaced it.** AGC's own chain, where each user proves their own payment and every node verifies it (D-8).

**What would reopen it.** The record gives no trigger. The operator's view of payments is the objection to answer.

**Sources.** D-8; `archive/experiments/aleo-l2-cost/README.md`

## CON-5: AGC as a contract on Aztec

**Status.** Not adopted (2026-09-18).

**What it was.** AGC as a private contract on the Aztec network, an Ethereum second layer.

**Why it was considered.** Aztec has private notes and a public state suited to city counters, and its proof stack was close to the one AGC then used.

**Why it was not adopted.** The review called it "a date, not a rejection". At that time Aztec's own documents said its circuits were still under-constrained and unaudited, and it had published a critical proving vulnerability in July 2026. Its throughput was about one transaction a second, with a stated Beta target above 10, against 386 needed for one billion monthly payers. A payment was measured by proxy at 1.72 to 1.85 AZTEC, roughly 0.026 to 0.028 dollars, paid in Aztec's currency.

**What replaced it.** AGC's own chain (D-8).

**What would reopen it.** The evaluation listed a Beta release, the proving fix, an audit, and ECDSA in public functions. The rule that all costs are paid in AGC (D-8) would remain an objection.

**Sources.** D-8; `archive/experiments/aztec-cost/README.md`, `archive/eras/aleo/base-comparison.md`

## CON-6: Noir alone as the base

**Status.** Rejected (2026-09-17).

**What it was.** Writing AGC only as circuits in the Noir language, without choosing a host network.

**Why it was considered.** Noir was compared beside Leo as a way to write the payment rules, since it was a general and well-supported language.

**Why it was not adopted.** A circuit language supplies no ordering of transactions, no public state and no network. Each access to shared state would also need about 14 hash levels inside the circuit, where Aleo's on-chain state was cheap. Something else would still have to provide the chain.

**What replaced it.** Leo on Aleo for one day (D-5), then AGC's own chain with Noir circuits (D-8). Noir itself was replaced by PLONK on gnark on 2026-11-06 (D-233).

**What would reopen it.** Nothing for its use as a base. The choice of proof system is a separate question, covered in [proof-systems-and-cryptography.md](proof-systems-and-cryptography.md).

**Sources.** D-5, D-8, D-233; `archive/eras/aleo/base-comparison.md`

## CON-7: Writing the node from scratch

**Status.** Not adopted (2026-09-18).

**What it was.** A new node written for AGC, instead of a fork of an existing one.

**Why it was considered.** AGC's note model differs from that of every candidate fork, so much inherited code would have to be replaced.

**Why it was not adopted.** A spike counted roughly 53,000 lines of storage, sync, networking and merge-mining code that a new node would rebuild. The Tari node built in about 18 minutes, mined three blocks merged with Monero in a local test, and could verify payment proofs in process at 453 to 485 a second on a laptop with the earlier proof stack. The fork was estimated at one to two weeks to stand up and three to five months to a validating chain.

**What replaced it.** A fork of Tari (D-20), from which the unused transaction model was then removed.

**What would reopen it.** The record gives no trigger.

**Sources.** D-8, D-20; `docs/research/spike-tari.md`

## CON-8: Forking the Tari commit used in the spike

**Status.** Superseded (2026-09-23).

**What it was.** Basing AGC on commit `5e3d1d7`, the pre-release v5.7.0-pre.10 that the feasibility spike had built and measured.

**Why it was considered.** Every measurement in the spike had been made on that commit, so its behaviour was known.

**Why it was not adopted.** Tari v6.0.0 was three commits ahead of it. One of the three was a privately developed fix touching the Monero proof-of-work code, which AGC keeps, and header sync. Starting from the older commit would have meant porting that fix by hand. The difference touched nothing the spike had priced differently, so its findings carried over.

**What replaced it.** Tari v6.0.0, commit `97aa59ec` (D-20).

**What would reopen it.** Nothing. The general lesson is to take the newest release that contains known fixes and re-check the spike's assumptions against the difference.

**Sources.** D-20; `docs/research/spike-tari.md`

## CON-9: Following upstream Tari continuously

**Status.** Rejected (2026-09-18).

**What it was.** Keeping AGC as a thin set of patches and merging each Tari release as it appears.

**Why it was considered.** It would bring upstream fixes in at low cost.

**Why it was not adopted.** The spike recorded that Tari was moving fast, with commits daily on pre-release versions, and advised forking a tagged release and rebasing deliberately, never continuously. AGC also replaces Tari's transaction format, validation, block roots and wallet, the files that decide what a valid block is.

**What replaced it.** A pinned fork of v6.0.0 (D-20). A move to a newer Tari version is a deliberate, separate piece of work.

**What would reopen it.** The record gives no trigger.

**Sources.** D-20; `docs/research/spike-tari.md`

## CON-10: Tari's other proof-of-work algorithms

**Status.** Removed (2026-09-18).

**What it was.** Tari mines with several algorithms side by side (Sha3x, its own RandomX variant, Cuckaroo and Monero merge-mining), each with its own difficulty, plus a backoff rule that penalises long runs of one algorithm.

**Why it was considered.** It arrived with the fork, and several algorithms spread mining across kinds of hardware.

**Why it was not adopted.** D-8 chose merge-mining with Monero as the source of security. Extra algorithms would add independent difficulty rules and hardware assumptions, and the backoff has no meaning with one algorithm.

**What replaced it.** RandomX merge-mining alone, with the backoff disabled and one difficulty rule.

**What would reopen it.** The record gives no trigger.

**Sources.** D-8, D-21; `docs/research/spike-tari.md`, `docs/design.md`

## CON-11: The Mimblewimble transaction model inherited from Tari

**Status.** Removed (2026-10-18).

**What it was.** Tari's transactions use Mimblewimble: hidden amounts in commitments, kernels, and outputs that disappear when spent. AGC planned to run its note model beside it behind a flag.

**Why it was considered.** Keeping the old path would have let the fork keep building and running while the new model was added.

**Why it was not adopted.** AGC proves demurrage on a private note and publishes the city and amount owed. When the cutover was examined on 2026-10-09, the flag had no working second branch, and the change had been costed at 8 points although the spike had estimated 3 to 5 months. Two models in one node would also have doubled the consensus surface.

**What replaced it.** AGC's note model on every network (D-110), with the old code deleted from the outer modules inward (D-111). Named leftovers, such as parts of the genesis path and shared type definitions, are listed exceptions (D-125).

**What would reopen it.** Nothing recorded.

**Sources.** D-87, D-110, D-111, D-123, D-125; `docs/research/spike-tari.md`, `docs/design.md`

## CON-12: Tari's validator-node and template layer

**Status.** Removed (2026-09-23).

**What it was.** Tari's base chain registers validator nodes and code templates for its second layer, and its genesis carries pre-mined outputs.

**Why it was considered.** Both arrived with the fork.

**Why it was not adopted.** AGC has no smart-contract layer and no validators. Keeping the tables, the validator root in the header and the related messages would have left unused code on consensus and network paths. The pre-mine contradicts AGC's policy that nothing exists at genesis.

**What replaced it.** Both were deleted when the fork was stripped in Story 2.1. The pre-mine list is empty on every AGC network.

**What would reopen it.** The record gives no trigger for the validator layer. The absence of a premine is project policy.

**Sources.** D-20; `docs/research/spike-tari.md`, `docs/design.md`

## CON-13: Validators or proof of stake instead of proof of work

**Status.** Rejected (2026-09-18).

**What it was.** Securing AGC by a fixed set of validators, or by holders locking coins as stake.

**Why it was considered.** Both give fast finality at low energy cost and need no mining community.

**Why it was not adopted.** The design rejected a fixed set because a small group of named parties can be coerced or can censor. Stake gives influence in proportion to wealth. It also conflicts with AGC's purpose: coins lose value when held, so staked coins must either decay, which removes the reason to stake, or be exempt, which creates a shelter from demurrage for the largest holders.

**What replaced it.** Proof of work, merge-mined with Monero, with founder checkpoints in the early years (D-8).

**What would reopen it.** The record gives no trigger.

**Sources.** D-8; `docs/design.md` section 2.2, `archive/eras/monero/architecture.md` section 10.2

## CON-14: Standalone proof of work

**Status.** Rejected (2026-09-18).

**What it was.** Mining AGC by itself, without sharing work with any other chain.

**Why it was considered.** It is the simplest arrangement and leaves AGC's security independent of another project.

**Why it was not adopted.** A young coin attracts little hashrate, and general-purpose hardware for the same algorithm can be rented or moved onto it. Merge-mining lets Monero miners secure AGC with work they already perform, at almost no extra cost to them.

**What replaced it.** Merge-mining with Monero, with the same RandomX algorithm (D-8). The dependence it creates is described in `docs/security/launch-security.md`: participation has to be earned, and concentration in one pool remains a stated risk.

**What would reopen it.** The record gives no trigger.

**Sources.** D-8, D-28; `docs/design.md` section 2.2, `docs/security/launch-security.md`

## CON-15: Masternodes and ChainLocks

**Status.** Deferred (2026-08-28).

**What it was.** Nodes that lock a large collateral would jointly sign each block, so that a signed block could not be reorganised, as Dash does.

**Why it was considered.** The Monero-era plan compared it with other defences against a majority miner on a small chain.

**Why it was not adopted.** It creates a privileged class defined by wealth. The collateral raises the same question as staking: if it decays, few will lock it; if it does not, it is a loophole in demurrage. The plan preferred temporary checkpoints that can expire.

**What replaced it.** Founder checkpoints that can only forbid leaving a chain a node already follows, with a retirement rule (D-27, D-42, D-814).

**What would reopen it.** The plan left it open once AGC has substantial hashrate and only if permanent finality is wanted, accepting the effects on privacy, power and demurrage deliberately. No number was set.

**Sources.** D-27, D-42; `archive/eras/monero/architecture.md` section 10.2

## CON-16: Finality by voting, block graphs and weak blocks

**Status.** Not adopted (2026-11-06).

**What it was.** Three routes to faster confirmation: a Byzantine-fault-tolerant voting layer, a block graph in the style of Kaspa, and weak blocks or parallel proofs of work in the style of Tailstorm.

**Why it was considered.** A research note asked how a payment could feel settled sooner than one or more proof-of-work blocks allow.

**Why it was not adopted.** Voting finality needs stake and a validator set, which D-8 had rejected. A block graph replaces the ordering, difficulty and reward rules throughout the node. Weak-block schemes were judged research-grade, with no production deployment and no merge-mined case found.

**What replaced it.** A 60 s block target (D-805), and a wallet that reports when the network has seen a payment, separately from confirmation.

**What would reopen it.** Voting finality would require D-8 to be reopened. The note sets no trigger for the other two.

**Sources.** D-8, D-805; `archive/research/technical-faster-confirmation-for-agc-2026-11-06/research.md`

## CON-17: A 120 s block target

**Status.** Superseded (2026-11-13).

**What it was.** AGC kept Monero's 120 s target, with 21,600 blocks in an epoch and a 600 AGC tail reward.

**Why it was considered.** It matched the parent chain and Monero's long operating record, and measurements under D-21 found no reason in merge-mining to change it.

**Why it was not adopted.** The median wait for a first confirmation is about 83 s at 120 s and about 42 s at 60 s (derived). For the same resistance to a 30% attacker, under an assumed 10 s stale window, the total wait was estimated at 61 and 41 minutes. The gain was judged worth twice as many headers for a chain that had not launched.

**What replaced it.** A 60 s target, 43,200 blocks an epoch and a 300 AGC tail, implemented on 2026-11-14 (D-805, Story 1.25).

**What would reopen it.** The target is decided once, before genesis, and is not to be reopened after the specification freeze.

**Sources.** D-21, D-805, D-815, D-816; `docs/research/spike-block-timing.md`, `archive/research/technical-faster-confirmation-for-agc-2026-11-06/research.md`

## CON-18: A 30 s or 10 s block target

**Status.** Rejected (2026-11-13).

**What it was.** Setting the block target below 60 s.

**Why it was considered.** A 30 s target would cut the median first confirmation to about 21 s.

**Why it was not adopted.** The estimates assume a 10 s stale window, which has never been measured. Under it, 30 s would lose about 28% of blocks, and the wait for equal security would fall only from 41 to 40 minutes. At 10 s about 63% of blocks would be lost. Each AGC header can carry Monero coinbase data: with a P2Pool sidechain header of about 28 KB, that is about 15 GB a year at 60 s and 30 GB at 30 s. Proving on a phone also takes a noticeable part of a very short interval.

**What replaced it.** 60 s (D-805).

**What would reopen it.** Nothing after the specification freeze. The stale window behind these estimates was never measured.

**Sources.** D-805, DW-107; `archive/research/technical-faster-confirmation-for-agc-2026-11-06/research.md`

## CON-19: The assumption that merge-mining ties AGC's pace to Monero's

**Status.** Retracted (2026-09-24).

**What it was.** An early concern held that a merge-mined chain could not have its own block interval, because its blocks are found while mining Monero.

**Why it was considered.** It would have constrained the block target and the monthly epoch.

**Why it was not adopted.** Two local runs of 5.11 hours changed Monero's pace 87-fold, from 6 s to 530 s a block. AGC's steady-state means were 121 s and 138 s against a 120 s target, with overlapping confidence intervals. The node's target difficulty was reproduced exactly for 290 of 290 blocks from AGC's headers alone. The runs were small: 151 and 139 blocks on one laptop.

**What replaced it.** AGC's own difficulty rule and block target (D-21, later D-805).

**What would reopen it.** Nothing recorded. A complete Monero stall was not tested.

**Sources.** D-21; `docs/research/spike-block-timing.md`, `bench/block_timing/README.md`

## CON-20: Tuning the target so the mean interval is exact

**Status.** Rejected (2026-09-24).

**What it was.** Lowering the nominal block target slightly, so that the average interval equals the published figure.

**Why it was considered.** The inherited difficulty rule runs a little slow. Simulation gave epochs about 1.7% long at 120 s, and 0.95% long at 60 s after the averaging window was changed.

**Why it was not adopted.** An epoch is a number of blocks, so demurrage is unaffected by its length in hours. At 120 s the drift happened to bring an epoch within 1.7 hours of a calendar month. A tuned constant would be harder to explain and would still move with changes in hashrate.

**What replaced it.** The plain target, with the drift documented (D-21, D-816).

**What would reopen it.** Nothing recorded. No rule in the chain reads a calendar.

**Sources.** D-21, D-816; `docs/research/spike-block-timing.md`, `bench/block_timing/README.md`

## CON-21: A consensus cap on the size of P2Pool's coinbase

**Status.** Not adopted (2026-11-06).

**What it was.** An AGC header proves its Monero work with a part of Monero's coinbase transaction. P2Pool pays every miner in that transaction, which makes the data large. The idea was to refuse coinbases above a set number of outputs.

**Why it was considered.** Header size is a cost every node pays without any AGC use, which conflicts with invariant I-10.

**Why it was not adopted.** A cap near 747 outputs saves only about 20% of the worst case. A cap near 100 excludes P2Pool's mini and nano sidechains, where small miners work, against the aim of encouraging them (D-28). The mix of pools that will adopt AGC is unknown.

**What replaced it.** The header hash binds a digest of the proof-of-work data, and pruning removes the data from nodes that choose it. The remaining cost is recorded as an accepted exception to I-10.

**What would reopen it.** The record gives no trigger. The mix of pools that will merge-mine AGC is the missing figure.

**Sources.** DW-107, D-26, D-28; `docs/design.md` section 9

## CON-22: A rewind cap of 720 blocks after the move to 60 s

**Status.** Rejected (2026-11-14).

**What it was.** A node refuses to undo more than a fixed number of blocks. The cap was 720, one day at 120 s. One proposal kept 720 when the block target became 60 s.

**Why it was considered.** A smaller cap bounds the undo data and limits how much history one reorganisation can replace. One internal AI-assisted review favoured it.

**Why it was not adopted.** The cap was meant to cover about a day, so that a network split or outage of several hours can heal without an operator's help. The majority in the review kept that meaning.

**What replaced it.** 1,440 blocks, about a day at 60 s (D-815). The lower value had appeared in D-810.

**What would reopen it.** The record gives no trigger. The cap is a frozen parameter once the specification is frozen.

**Sources.** D-810, D-815; `docs/design.md`

## CON-23: No rewind cap, or a cap with no recovery path

**Status.** Rejected (2026-10-16).

**What it was.** When the note model went live, two of the options were to remove the limit on how many blocks a node may undo, or to accept the limit without giving a stranded operator any tool.

**Why it was considered.** A capped node on the losing side of a split longer than a day cannot return to the heaviest chain by itself. Removing the cap avoids that; accepting it costs no work.

**Why it was not adopted.** Without a cap, a sufficiently powerful miner could make nodes replace unlimited history. A cap without a remedy would leave operators with a stopped node and no documented action.

**What replaced it.** The founder chose to build an operator command first (D-108): the node says that it is stuck, and a person decides to resynchronise it.

**What would reopen it.** Nothing recorded.

**Sources.** D-62, D-108; `docs/design.md`

## CON-24: Automatic resynchronisation past the rewind cap

**Status.** Rejected (2026-10-16).

**What it was.** A node that finds a heavier chain forking deeper than its cap would discard its state and follow that chain without asking.

**Why it was considered.** It would spare operators a manual step after a long network split.

**Why it was not adopted.** The cap exists so that history older than about a day cannot be replaced by hashrate alone. A node that resynchronises by itself would accept the replacement anyway, only more slowly. The decision needs a person who can find out which side of a split is genuine.

**What replaced it.** The node stays on its chain, reports loudly that it cannot follow the heaviest one, and offers an explicit operator command (D-108).

**What would reopen it.** The record gives no trigger.

**Sources.** D-62, D-108; `docs/design.md`

## CON-25: Using a founder checkpoint to move a node to another chain

**Status.** Rejected (2026-10-08).

**What it was.** A node stranded beyond its rewind cap would accept a signed founder checkpoint as authority to switch branches.

**Why it was considered.** It looked like a ready remedy for a long split, and an open item had listed it as an option.

**Why it was not adopted.** The review found that the checkpoint rule does not do this. Under D-42 a checkpoint forbids reorganising away from a chain the node already follows, and only when that branch carries at least 50% of the heaviest known branch's work since the fork. Extending it would let the founder key choose history, a much larger power than the one accepted in invariant I-8.

**What replaced it.** The operator's resynchronisation command (D-108).

**What would reopen it.** Nothing recorded. It would change I-8.

**Sources.** D-42, D-62, D-108, D-231; `docs/design.md` sections 2.3 and 10

## CON-26: Monero's checkpoint model unchanged

**Status.** Rejected (2026-09-27).

**What it was.** Publishing checkpoints as Monero does, where a node warns by default and enforces only if its operator chooses.

**Why it was considered.** It is an existing design with a long record.

**Why it was not adopted.** A young chain needs checkpoints that bind, and a binding power needs an end. Monero's has no retirement rule, because by default it does not bind. The decision noted that after Monero's 18-block reorganisation of September 2025, proposed rolling checkpoints were left to its developers' judgement without an exit.

**What replaced it.** Checkpoints that bind until a rule in the chain retires them, and are advisory afterwards (D-27, D-814). The retirement point is the earlier of a sustained difficulty threshold and a fixed height.

**What would reopen it.** The record gives no trigger. After retirement AGC's checkpoints become advisory, which is close to Monero's model.

**Sources.** D-27, D-42, D-814; `docs/security/launch-security.md` part A

## CON-27: Other rules for retiring checkpoints

**Status.** Rejected (2026-09-28).

**What it was.** The alternatives were a live percentage of Monero's hashrate, a run of consecutive epochs above a threshold, a threshold without a deadline, the founder's judgement, and the lower median.

**Why it was considered.** Each tried to end founder power once AGC's own mining was strong enough.

**Why it was not adopted.** A node cannot see Monero's live hashrate without running Monero. A consecutive run can be reset by one weak epoch. A threshold alone could leave the power in place for ever. Human judgement is not a rule. The lower median does not mean that at least 12 of 24 epochs met the bar.

**What replaced it.** The upper median of 24 epochs against a value fixed at genesis, or a fixed height, whichever comes first (D-27, D-29, D-42). The present values are a quarter of Monero's difficulty at a chosen block, and height 7,650,100, about 14.6 years.

**What would reopen it.** Nothing recorded; the values freeze with the specification.

**Sources.** D-27, D-29, D-42, D-814, D-816; `docs/security/launch-security.md` part A

## CON-28: Checkpoints that select a branch, or may only name old blocks

**Status.** Superseded (2026-09-28).

**What it was.** Early designs let a binding checkpoint decide between branches permanently, limited only by a rule that it must name a block at least one epoch below the tip.

**Why it was considered.** The age rule was meant to prevent a coerced founder from steering recent history.

**Why it was not adopted.** An internal AI-assisted review found that the age rule only forced a rewrite to be long, and that a long branch with little work could be cheap. A permanent selecting power would also have been more than a safeguard.

**What replaced it.** Finality semantics: a checkpoint only forbids leaving a chain the node already follows. It is honoured only if the named branch has at least 50% of the heaviest known branch's work since the fork (D-42).

**What would reopen it.** Nothing recorded.

**Sources.** D-27, D-42; `docs/security/launch-security.md`, `docs/design.md` section 2.3

## CON-29: A checkpoint as a block list

**Status.** Rejected (2026-10-30).

**What it was.** A checkpoint would be delivered as a list of blocks that nodes accept or refuse, instead of as a statement that limits reorganisation.

**Why it was considered.** It was one of four delivery options compared when the checkpoint route was decided. The record gives no further reason.

**Why it was not adopted.** It turns a hint about finality into a rule about block validity, which conflicts with invariant I-8, and it would freeze another format before genesis. A conflicting branch can consist of valid blocks; the dispute is about which chain to follow, not about a fault in a block.

**What replaced it.** The checkpoint is evaluated when a node considers a reorganisation, and nowhere else (D-231).

**What would reopen it.** Nothing recorded.

**Sources.** D-42, D-231; `docs/design.md` section 2.3

## CON-30: An opt-in flag to enforce retired checkpoints, and an unverified waiting list

**Status.** Removed (2026-11-14).

**What it was.** Two parts of the checkpoint door. A start-up flag would let an operator keep enforcing checkpoints after retirement. A waiting list would hold a checkpoint for a block not yet downloaded without first verifying its signature.

**Why it was considered.** The flag came from D-27's opt-in clause. The list let checkpoints arrive before their blocks.

**Why it was not adopted.** The flag refused to start in every build and suggested a protection that did not exist. A waiting list should hold only entries whose signature has been checked.

**What replaced it.** The flag was withdrawn. A checkpoint is verified on admission, and one naming a height more than an epoch ahead is refused (D-814).

**What would reopen it.** The record gives no trigger for the flag.

**Sources.** D-27, D-231, D-814; `docs/design.md` section 2.3

## CON-31: A minimum-chain-work rule

**Status.** Deferred (2026-11-14).

**What it was.** A release would carry a minimum amount of total work. A node still syncing would not treat a chain below that amount as settled.

**Why it was considered.** Bitcoin nodes use such a value to help new nodes recognise an incomplete or low-work history.

**Why it was not adopted.** The value must come from a real chain. Before launch any number would be invented: too low has no effect and too high could stop honest nodes.

**What replaced it.** Checkpoints for nodes already following a chain, and the ordinary most-work rule.

**What would reopen it.** Measured hashrate on a running network, during the public testnet or after launch.

**Sources.** D-814, DW-632; `docs/security/launch-security.md`

## CON-32: A founder multisig, or a second key in consensus

**Status.** Superseded (2026-11-13).

**What it was.** Checkpoints signed by m of n founder keys, or by one key with a separate backup key also recognised by the chain.

**Why it was considered.** Several signers reduce the harm from one stolen or lost key, and the earliest plans assumed a multisig.

**Why it was not adopted.** The founder ruled for one key with a backup copy (D-801). The project had one operator, so several keys would not have represented several independent people.

**What replaced it.** One checkpoint key, now hybrid: each signature needs an Ed25519 half and an SLH-DSA half (D-844). The accepted cost is that a change after genesis is a hard fork, and losing the key ends founder checkpoints and city re-keying.

**What would reopen it.** The record gives no trigger. After genesis, any change needs a hard fork.

**Sources.** D-801, D-231, D-844; `docs/authority-keys.md`, `docs/design.md` section 2.3

## CON-33: Raising the difficulty rule's solve-time cap

**Status.** Not adopted (2026-12-08).

**What it was.** AGC's difficulty rule (a linearly weighted moving average, LWMA) limits how much one slow block counts, to 6 target intervals. Candidates A and B raised the limit to 24 and 60.

**Why it was considered.** A higher limit lets difficulty fall faster when much mining power leaves.

**Why it was not adopted.** In simulation the candidates passed neither all recovery lines nor the pace line. After a stop they made blocks 19% and 39% too fast. These are laboratory results from a model, not from a live network.

**What replaced it.** The limit of 6 stays. The adopted change is a cap on how fast difficulty may rise (CON-37).

**What would reopen it.** The record names no trigger for this candidate. The wider question of abrupt changes in mining power is tracked in the project's open items.

**Sources.** D-905, D-908, D-855; `bench/difficulty_lab/README.md`, `bench/difficulty_lab/RESULTS.md`

## CON-34: Emergency difficulty cuts and late-block discounts

**Status.** Not adopted (2026-12-08).

**What it was.** Candidate C copied Bitcoin Cash's 2017 emergency cut. Candidates D and E lowered the required work when a block's own time was 6 or 30 minutes late. Later variants anchored the discount to a median, limited it to a factor of 2, added a lower clamp, or allowed it for one block.

**Why it was considered.** A rule that reads only past blocks cannot shorten the first block after mining power leaves. Only a rule that reads the new block's own time can.

**Why it was not adopted.** No candidate passed all the acceptance lines over two rounds. A discount also gives weight to a time stamp written by the miner who benefits from it.

**What replaced it.** No late-block rule. The adopted change is the 1.010 rise cap (CON-37).

**What would reopen it.** The record names no trigger. A new rule would have to pass every line, including those on false time stamps.

**Sources.** D-905, D-908, D-855; `bench/difficulty_lab/README.md`, `bench/difficulty_lab/RESULTS.md`

## CON-35: ASERT difficulty with time constants of 30 min, 1 h and 4 h

**Status.** Not adopted (2026-12-08).

**What it was.** ASERT sets difficulty from the total time since a fixed anchor block, rather than from a window of recent blocks. Three time constants were tried.

**Why it was considered.** It is used by Bitcoin Cash, has no window effects, and kept the simulated average at 60.0 s in the test with false time stamps.

**Why it was not adopted.** It failed other lines. When a large amount of mining power joined, the simulated chain produced up to 3,350 blocks more than its schedule, which brings forward issuance. No time constant passed every line.

**What replaced it.** The existing LWMA rule with a cap on its rise (CON-37).

**What would reopen it.** ASERT with a rise cap is the named successor if the present rule is replaced; CON-36 gives the conditions.

**Sources.** D-855, D-856; `bench/difficulty_lab/README.md`, `bench/difficulty_lab/RESULTS.md`

## CON-36: ASERT 4 h combined with the 1.010 rise cap

**Status.** Not adopted (2026-12-08).

**What it was.** The fourth simulation round combined ASERT, at a 4-hour time constant, with a limit of 1% on the rise of difficulty per block.

**Why it was considered.** It was expected to join ASERT's accurate pace to the cap's control of sudden joins.

**Why it was not adopted.** It failed the lines on time stamps set in the past, on being no worse than the old rule, and on the launch anchor. In the simulated first hour it produced 1,822 blocks, against 643 for the cap alone. After a 1,000-fold join it ran 2,152 blocks over schedule, against 564. The first block's time stamp would also fix the schedule for the life of the chain.

**What replaced it.** The cap alone (CON-37).

**What would reopen it.** It is recorded as the named successor. It returns only with a bounded launch anchor, a bound on how far stamps may lag, a fix for the recorded failing case, and a denser simulation grid.

**Sources.** D-856, D-857; `bench/difficulty_lab/README.md`, `bench/difficulty_lab/RESULTS.md`

## CON-37: Other sizes and additions to the difficulty rise cap

**Status.** Not adopted (2026-12-08).

**What it was.** Per-block limits on the rise of difficulty of 1.05, 1.02 and 1.012, and a second bound relating difficulty to its value 1,440 blocks earlier by a factor of 2, 4, 16 or 64.

**Why it was considered.** Limiting the rise reduces how far a short visit by a large miner can push difficulty for those who remain. The second bound was meant to limit the total over a day.

**Why it was not adopted.** The 1.05 and 1.02 caps did not pass all lines. The second bound made launch and genuine growth much more costly, because an honest large increase looks the same as a temporary one.

**What replaced it.** A cap of 1.010 per block, alone (D-857), implemented in Story 19.3. The alternative of accepting the old behaviour with no rule was also not taken.

**What would reopen it.** The record gives no trigger. The rule would change only before the specification freeze or by hard fork.

**Sources.** D-855, D-856, D-857, D-908, D-911; `bench/difficulty_lab/README.md`, `bench/difficulty_lab/RESULTS.md`

## CON-38: Other limits on block time stamps in the future

**Status.** Superseded (2026-11-26).

**What it was.** A block's time may be ahead of a node's clock by only so much. AGC used 540 s (D-816), then accepted 300 s (D-829). A limit of 180 s, or a looser acceptance line, were the other choices.

**Why it was considered.** A generous limit tolerates poor clocks. A tight one limits how far false stamps can influence difficulty.

**Why it was not adopted.** The acceptance line asks that a 10% share of blocks stamped at the limit keep the mean interval at or below 61.2 s. In simulation 300 s gave 62.04 to 62.11 s and 240 s gave 61.14 to 61.18 s. A limit of 180 s gave 60.79 s but leaves less room for a wrong clock. The founder declined to loosen the line.

**What replaced it.** 240 s, four block intervals (D-833).

**What would reopen it.** The margin is only 0.02 to 0.06 s, so a change to the difficulty rule requires the figure to be checked again.

**Sources.** D-816, D-829, D-833, DW-1230; `bench/difficulty_lab/README.md`

## CON-39: A lower time bound to stop back-dating after a gap

**Status.** Not adopted (2026-12-07).

**What it was.** After a long gap between blocks, a miner may stamp new blocks as if they had been found on schedule. The idea was a rule that refuses such stamps.

**Why it was considered.** The simulation showed that a strong returning miner could then produce blocks faster than intended for a time, bringing forward issuance, though never above the emission curve.

**Why it was not adopted.** A back-dated header has the same bytes as one mined on time. A node that syncs later has no other evidence, so a rule based on the headers cannot separate them, and one based on real time would make old and new nodes disagree.

**What replaced it.** The behaviour is accepted in writing (D-905). The rise cap (CON-37) also slows the difficulty's reaction.

**What would reopen it.** The review requires any new rule for departing mining power to be tested against this case again.

**Sources.** D-905, D-911; `bench/difficulty_lab/README.md`, `docs/security/launch-security.md`

## CON-40: Limiting the number of RandomX keys in a window of blocks

**Status.** Rejected (2026-12-07).

**What it was.** Each new RandomX key costs a syncing node a 256 MiB cache build. The proposal allowed at most a set number of different keys in a window of blocks, or one change in a set number.

**Why it was considered.** Building the cache was measured at 0.349 s on a server, and a miner choosing new keys can impose that cost without real use of AGC, against invariant I-10.

**Why it was not adopted.** The allowance would be shared by all miners. A minority could spend it, after which honest merge-miners, whose key comes from Monero, would be refused and could not choose another.

**What replaced it.** The cost is accepted as a written exception to I-10, with node-side handling instead of a validity rule (D-905).

**What would reopen it.** The review asks for it to return if node policy proves unable to handle the cost.

**Sources.** D-905; `docs/design.md` sections 9 and 10

## CON-41: Refusing headers from a guessed Monero version

**Status.** Superseded (2026-12-07).

**What it was.** The code refused any merge-mined header whose Monero version was 17 or higher, on the guess that this version would introduce a new RandomX variant.

**Why it was considered.** It was meant to stop AGC accepting work of a kind it could not verify.

**Why it was not adopted.** The number was not taken from released Monero code. If the version rose without a change of algorithm, honest blocks would be refused. The constant was also part of the genesis identity, so correcting it later would have changed that identity.

**What replaced it.** No header is refused for its version while no change is scheduled; the work itself is always verified. A later release may set a version for a given height, using Monero's released code only, and nodes warn about unknown versions (D-905, built in Story 19.2c).

**What would reopen it.** The release of a Monero upgrade that changes the proof of work, which needs an AGC release and verifier.

**Sources.** D-905, D-912; `docs/security/launch-security.md`, `docs/design.md`

## CON-42: A private agreement with a large mining pool

**Status.** Rejected (2026-09-27).

**What it was.** Arranging before launch for a Monero pool to merge-mine AGC from the first block.

**Why it was considered.** It would supply strong security immediately.

**Why it was not adopted.** About 2.17 billion AGC are mined in the first year, roughly one eighth of the main curve. A privately arranged launch would give much of that to one party, against the policy of no premine, and would place control of the young chain with it. Paying a pool in anything other than AGC would also break the rule that all costs are paid in AGC.

**What replaced it.** A public launch with advance notice, documentation for any pool, encouragement of P2Pool, a published watch on concentration, and checkpoints (D-28, D-42).

**What would reopen it.** Nothing recorded. The objection is to privacy and exclusivity; public invitations to all pools are part of the adopted plan.

**Sources.** D-8, D-28, D-42; `docs/security/launch-security.md` part B

## CON-43: A consensus limit on each pool's share of blocks

**Status.** Rejected (2026-09-28).

**What it was.** The chain would refuse blocks from any pool that had mined more than a fixed share.

**Why it was considered.** Concentration in one pool is the main risk of merge-mining for a small chain.

**Why it was not adopted.** The chain sees a payment address, not an organisation. A pool can use several addresses, so a limit would burden honest pools and not restrain a determined one. Reliable identification would need registration, which AGC does not want.

**What replaced it.** A public share report with a watch line of 25% and action above 27%, and a five-step response plan (D-42). The documentation says plainly that attribution is best effort and that nothing enforces the spread.

**What would reopen it.** The record gives no trigger.

**Sources.** D-28, D-42; `docs/security/launch-security.md` part B

## CON-44: Launching without a readiness gate, in secret, or with a planned restart

**Status.** Rejected (2026-09-28).

**What it was.** Three launch models: start on a fixed date whatever the state of preparation; launch quietly and announce later; or launch and restart the genesis if mining proves too concentrated.

**Why it was considered.** They avoid delay, or give a second chance after a poor start.

**Why it was not adopted.** A quiet launch gives the first coins to those who knew. A restart discards coins that people mined in good faith, and the review judged it worse than waiting. A fixed date would accept a launch that no outsider had been able to follow.

**What replaced it.** A readiness gate and advance announcement (D-42), with at least three named external operators attesting that they followed the public instructions. The gate measures readiness, not independence.

**What would reopen it.** Launching without the gate would need its own recorded decision.

**Sources.** D-28, D-42; `docs/security/launch-security.md` part B

## CON-45: Anchoring the genesis to a Bitcoin block

**Status.** Superseded (2026-09-28).

**What it was.** Including a recent Bitcoin block hash in the genesis block, to show that it was not made earlier.

**Why it was considered.** It is a known defence against hidden early mining by the founder.

**Why it was not adopted.** The idea was sound, but AGC is merge-mined with Monero, so Monero's chain is the natural reference and introduces no additional dependency.

**What replaced it.** The genesis carries the hash of a Monero block, and the launch procedure requires the genesis time to be consistent with that block and the announcement (D-42, item P-9). The small remaining head start, at most about 16 blocks, is accepted.

**What would reopen it.** Nothing recorded.

**Sources.** D-42; `archive/eras/monero/architecture.md` section 10.5, `docs/security/launch-security.md`

## CON-46: A rule binding the first block to a launch window

**Status.** Rejected (2026-12-09).

**What it was.** A validity rule requiring block 1 to carry a time close to the announced launch.

**Why it was considered.** The first block's stamp influences the first difficulty calculations, so a bounded stamp would remove one free choice of the first miner.

**Why it was not adopted.** A launch can slip, and a chain whose first block must fall in a window can fail to begin at all. The review considered that worse than the effect the rule would remove. The starting difficulty likewise only delays fast early blocks and is not a defence by itself.

**What replaced it.** An operator procedure for launch, checked by people (D-911), together with the difficulty rise cap.

**What would reopen it.** A return of ASERT (CON-36) would need a bounded launch anchor and so would raise the question again.

**Sources.** D-857, D-911; `docs/security/launch-security.md` part E

## CON-47: A short payout address for P2Pool miners

**Status.** Rejected (2026-12-09).

**What it was.** P2Pool passes a payout address of at most about 763 characters, and an AGC pair address has about 1,187. The ideas were a short public root from which a node derives each reward key, or a request that P2Pool enlarge its limit.

**Why it was considered.** Either would let a miner configure P2Pool with a single text.

**Why it was not adopted.** An AGC public key is a hash of a secret key. A hash has no structure that would let a public root produce new public keys, so a short root would need a new key scheme and circuit. It would also let anyone holding it list that miner's blocks. A larger upstream limit only moves the constraint and depends on another project.

**What replaced it.** The miner's wallet makes a file of one-time reward keys in advance, and the AGC node uses them (D-858).

**What would reopen it.** A pool that cannot prepare keys in advance, or a new key scheme adopted for other reasons.

**Sources.** D-858; `docs/security/launch-security.md` section B.2

## CON-48: The claim that P2Pool shares AGC rewards among its miners

**Status.** Retracted (2026-12-11).

**What it was.** Planning text assumed that P2Pool, which divides Monero's reward among many miners, would divide AGC's reward in the same way.

**Why it was considered.** It supported the argument that promoting P2Pool would spread the first coins widely.

**Why it was not adopted.** P2Pool does not split the reward of a merge-mined chain. The AGC reward goes to the miner who finds the AGC block. This was confirmed in a local run with the released P2Pool. That run was on one machine, with a small relay to satisfy P2Pool's network check, and is recorded as partial evidence only.

**What replaced it.** Corrected text. P2Pool still helps because each miner runs its own node and is paid directly, but a small miner's AGC income is irregular.

**What would reopen it.** Nothing recorded. It describes the P2Pool version that was tested.

**Sources.** D-28, D-924; `docs/security/launch-security.md` section B.2, `testnet/results/story-19-16/`

## CON-49: City keys that can never be replaced

**Status.** Superseded (2026-11-14).

**What it was.** Each city's signing key was fixed at genesis with no means of replacement.

**Why it was considered.** It is the simplest rule and gives nobody power over a city's key (D-45).

**Why it was not adopted.** With 28,414 city keys, some will be lost or stolen over decades. A lost key would freeze a city's funds permanently, and a stolen one would let a thief sign awards indefinitely within the monthly cap.

**What replaced it.** A re-key signed by both the Foundation key and the founder checkpoint key, published three epochs ahead. New awards by that city are frozen from publication (D-812, built in Story 16.24).

**What would reopen it.** Nothing recorded. The accepted cost is that two central keys, acting together, can replace a city's key in public view.

**Sources.** D-45, D-812; `docs/authority-keys.md`, `docs/mechanisms.md`

## CON-50: Other designs for replacing a city key

**Status.** Rejected (2026-11-14).

**What it was.** Variants included a six-epoch delay, no freeze during the delay, a limit of 64 replacements an epoch, one Foundation signature, an emergency exception, a dedicated second key, and a veto by the old key.

**Why it was considered.** Each balances quick recovery against abuse by whoever controls the replacement.

**Why it was not adopted.** Six epochs leaves a city waiting half a year. Without a freeze, a stolen key can keep signing awards. A per-epoch limit would slow recovery from a mass theft, so the founder rejected it. One signature makes a single key sufficient. A veto by the old key would hand it to the thief.

**What replaced it.** Three epochs, a freeze from publication, two signatures and no limit (D-812). A replacement must carry the next revision number, so neither side can end the exchange with a very high one (D-825).

**What would reopen it.** A second signature at award time was recorded as a later option, once cities hold their own keys.

**Sources.** D-810, D-812, D-825; `docs/authority-keys.md`, `docs/mechanisms.md`

## CON-51: Accepting that a payment could be valid on two networks

**Status.** Rejected (2026-11-19).

**What it was.** Tests showed that a payment proved on one AGC network could be accepted on another while their note trees were identical in the first blocks. One option was to document this and change nothing.

**Why it was considered.** It needs no change to the genesis, and it matters mainly to someone who uses one key on a test network and the main network.

**Why it was not adopted.** The remedy adds no byte to a payment, no verification cost and no change to the circuit, and could be made freely before the format is frozen.

**What replaced it.** Each network's note tree begins with its own unspendable leaf, placed in the genesis tree (D-824, D-825). The alternative of inserting it with block 1 was not chosen, because every rewind and rebuild would have needed a special case. Addresses also name their network (D-829).

**What would reopen it.** Nothing recorded.

**Sources.** D-824, D-825, D-829; `circuits/plonk/REGISTRY.md`, `docs/design.md`

## CON-52: Earlier designs for the block body root

**Status.** Superseded (2026-10-25).

**What it was.** The header first committed to the coinbase alone. Other variants kept proof bytes outside the header hash, added a separate proof root, used one unsplit transaction id, or enforced a proof-version byte.

**Why it was considered.** Each was a smaller change to the header or codec at the time.

**Why it was not adopted.** If proof bytes are not bound, two blocks with one hash can carry different proofs, and a node cannot safely remember that hash as bad. A separate root would add a header field for something the existing chain of transaction ids can cover. An unsplit id prevents proofs from being pruned separately. The version byte became unnecessary once each list defined its own format.

**What replaced it.** One body root over the coinbase and every item's transaction id, covering the proof bytes (D-86), with the id split into parts (D-225) and the root's rules tied to the header version (D-829).

**What would reopen it.** Nothing before a future hard fork.

**Sources.** D-41, D-82, D-86, D-222, D-225, D-829; `docs/design.md` section 2.6

## CON-53: Tari's decreasing coinbase maturity

**Status.** Rejected (2026-09-28).

**What it was.** Tari's rules shorten the number of blocks a miner must wait before spending a reward, in steps of 720, 540, 360 and 180.

**Why it was considered.** It arrived with the fork.

**Why it was not adopted.** When the maturity falls, later blocks mature before earlier ones: under Tari's figures block 5,039 matures at 5,759 but block 5,041 at 5,581. That creates an out-of-order queue in consensus code, where an off-by-one error could split the chain, for a benefit limited to the launch weeks.

**What replaced it.** One maturity constant for each network, fixed in the specification (D-41). On the main network the longest value, 720 blocks, was chosen and is held for the chain's life. The cost is that miners wait longer to spend.

**What would reopen it.** The record gives no trigger.

**Sources.** D-41; `docs/design.md`, `docs/mechanisms.md`

## CON-54: A founder power to delete or prune other people's transactions

**Status.** Rejected (2026-11-14).

**What it was.** A signed founder message would have told nodes to delete selected transactions or old data.

**Why it was considered.** The founder raised it while looking for ways to limit storage and unwanted data for small nodes.

**Why it was not adopted.** It would give one key power over history held by others, contrary to the narrow role of the founder key under invariant I-8, and would become a target for coercion. Each operator can already discard old data without anyone's permission.

**What replaced it.** Local pruning, which is the default in the home-node settings, and a weekly digest of network growth for the founder (D-817, D-820). A digest every day was reduced to one every week.

**What would reopen it.** Nothing recorded.

**Sources.** D-815, D-817, D-820; `docs/design.md` section 10

## CON-55: A deterministic network simulator

**Status.** Not adopted (2026-11-16).

**What it was.** A simulator running many nodes in one process with a controlled clock and network, so that rare orderings of messages could be reproduced exactly.

**Why it was considered.** Consensus faults can depend on timing that ordinary tests seldom produce.

**Why it was not adopted.** The founder ruled it out when the review was asked for small investments that could actually be implemented and finished (D-823). The record gives no other reason.

**What replaced it.** Local networks of ten real node processes with partitions and restarts, unit and property tests, fuzzing, and separate mathematical models for difficulty and fees. Loopback tests show agreement between nodes, not behaviour over the internet.

**What would reopen it.** The record gives no trigger.

**Sources.** D-823; `docs/operations/private-testnet.md`
