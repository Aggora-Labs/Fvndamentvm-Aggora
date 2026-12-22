# Future ideas: deferred and open research

This file lists ideas for AGC that are still possible: work that was deferred with its reasons, and research that nobody has finished. AGC is a currency on its own proof-of-work chain in which held coins lose 0.5% a month to a city the holder chooses, and an outside contributor could pick up any entry below.

**How to read it.** "Deferred" means the idea was examined and set aside, normally with a trigger. "Open research" means the answer is not known. Measured figures came from running code; derived and estimated figures are arithmetic or judgement, and are marked. Dates give the decision or the last substantial record. Figures quoted for 6,920 B payments belong to a proof format replaced in November 2026. A payment is now 751 B with one input or 793 B with two, plus 800 B the first time one wallet pays another. "Internal AI-assisted review" is not external review. Nothing in AGC is audited, and no entry here is a commitment to build.

See [the project history](../history.md) for how the design reached its present form.

## Index

| ID | Idea | Status | Date | Reason in one line |
|---|---|---|---|---|
| FUT-1 | ASERT difficulty rule on top of the rise cap | Deferred | 2026-12-08 | Named successor to the current rule; failed three of six simulated tests |
| FUT-2 | Faster confirmation than a 60-second block | Open research | 2026-11-06 | 60 s was frozen; the stale window that would justify less was never measured |
| FUT-3 | Relaying double-spend notices for unconfirmed payments | Open research | 2026-11-06 | The wallet state exists; relaying proof of a conflict would be new work |
| FUT-4 | Note-tree rollover | Deferred | 2026-10-25 | Documented escape hatch; depth 40 lasts decades |
| FUT-5 | One-input, many-output payment | Deferred | 2026-09-27 | Candidate circuit for payroll and refunds; not scheduled |
| FUT-6 | Per-city social-layer pointers | Deferred | 2026-10-04 | A city could name its own social layer; three trust problems unsolved |
| FUT-7 | Dormant quantum emergency spend mode | Deferred | 2026-12-07 | Rules written before genesis, to be built after it |
| FUT-8 | Hash-based post-quantum payment or migration proof | Open research | 2026-12-05 | Two prototypes measured; both far too large for an ordinary block |
| FUT-9 | Hybrid key for each award | Deferred | 2026-12-05 | The short-lived award key stays classical until a stated threat level |
| FUT-10 | A smaller or stronger payment proof | Deferred | 2026-10-25 | A replacement route exists; no better candidate has been measured |
| FUT-11 | Batch verification of a block's proofs | Deferred | 2026-11-14 | Estimated 1.5 to 2 times faster; consensus-critical, so it waits for evidence |
| FUT-12 | Machine-checked proofs about the circuits | Open research | 2026-11-20 | A Lean extractor for gnark exists; the circuits have not been put through it |
| FUT-13 | Payment channels for everyday payments | Open research | 2026-09-27 | Demurrage permits them; channel privacy and safety are unsolved |
| FUT-14 | City-scoped netting pool | Open research | 2026-08-28 | A local settlement pool; custody unsolved and its first motive is gone |
| FUT-15 | One aggregated proof for each block | Open research | 2026-10-26 | The only idea that shrinks download and verification together; not practical yet |
| FUT-16 | Snapshot sync and a proof of history | Open research | 2026-10-25 | A new node could skip replaying the chain; not needed for launch |
| FUT-17 | Lean node | Deferred | 2026-09-27 | Decided in principle, never built; saves about 95% of storage |
| FUT-18 | Bounding the nullifier set | Open research | 2026-10-25 | Grows for ever by 32 B a spent note; affordable for decades |
| FUT-19 | Wallet that checks proof of work | Deferred | 2026-12-09 | A wallet trusts a node about work; three checking methods are costed |
| FUT-20 | Several addresses in one wallet | Deferred | 2026-12-07 | Independent addresses can come at any time; spending them together needs a new circuit |
| FUT-21 | Cheaper wallet scanning | Open research | 2026-11-15 | Phones cope to about 10 million wallets, not 100 million |
| FUT-22 | Proving on budget phones, iPhones and in the background | Open research | 2026-11-15 | One mid-range Android phone measured; the rest is unknown |
| FUT-23 | Hiding which node sent a payment | Deferred | 2026-12-07 | AGC gives no origin privacy; a stem phase was costed and not built |
| FUT-24 | Tor transport | Deferred | 2026-12-05 | Removed from the default build until it can be done properly |
| FUT-25 | Announce payments before sending them | Deferred | 2026-10-26 | Nodes send every payment whole to every peer; the cheapest large saving |
| FUT-26 | Hardware signing for authority keys | Deferred | 2026-11-25 | Authority signing uses a sealed file on an offline machine today |
| FUT-27 | Trimming inherited code before the consensus audit | Deferred | 2026-11-13 | Less code in scope means a cheaper audit |
| FUT-28 | Funding the external audits | Open research | 2026-10-09 | Mainnet requires outside audits; no funding is recorded |
| FUT-29 | Modelling the fee market with honest demand | Open research | 2026-12-11 | The attack cases are modelled; ordinary congestion is not |
| FUT-30 | Naming a limit for unspent city balances | Open research | 2026-10-04 | City balances never decay; no size is named at which that becomes a problem |

---

**Area: Protocol**

## FUT-1: ASERT difficulty rule on top of the rise cap

**Status.** Deferred (2026-12-08).

**What it is.** An ASERT difficulty rule with a 4-hour time constant, combined with the per-block rise cap of 1.010. The chain today keeps its inherited LWMA rule and adds the cap alone.

**Why it is not in the design today.** Three separate internal AI-assisted readings of one simulation all recommended building the cap alone. The candidate failed materially on three of the six lines fixed before the run: back-dated timestamps, being nowhere worse than the cap alone, and the launch anchor, which hands the first block's timestamp too much influence over the whole schedule.

**What would trigger it.** A design with a bounded launch anchor and bounded timestamps, followed by a new measurement round with a finer grid of cases.

**What is already known.** All figures are simulated, not measured on a network. The candidate did better than the cap alone on several hash-rate scenarios, including miners who hop between chains.

**Where to start.** Read the room page and the results file, then add an anchor design to the simulator in `bench/difficulty_lab/` and rerun the same pass lines without moving them.

**Sources.** D-855, D-856, D-857, an internal planning record (not published), `bench/difficulty_lab/RESULTS.md`.

## FUT-2: Faster confirmation than a 60-second block

**Status.** Open research (2026-11-06).

**What it is.** Shorter blocks (30 s), or structures that confirm between blocks: block DAGs, weak blocks, or finality from a validator set.

**Why it is not in the design today.** The founder chose 60 seconds, frozen once (D-805). Against a 30% attacker with an assumed 10-second stale window, the wait for a 0.1% reversal risk is 61 minutes at 120 s, 41 at 60 s and 40 at 30 s, so 30 s bought almost nothing and lost about 28% of blocks. DAGs and weak blocks were judged too immature before genesis. Validator finality would add stake and reopen D-8.

**What would trigger it.** The record names none, and D-805 says the target is not reopened after the specification freeze. Any change would be a hard fork backed by new evidence.

**What is already known.** Derived, not measured: the median first block is 83 s, 42 s, 21 s and 7 s at targets of 120, 60, 30 and 10 s. With a 2-second stale window, 1.7%, 3.3%, 6.5% and 18.1% of blocks go stale.

**Where to start.** Measure the real stale window between separate hosts with a real mining pool. Every option depends on that number.

**Sources.** D-805, D-8, `archive/research/technical-faster-confirmation-for-agc-2026-11-06/research.md`.

## FUT-3: Relaying double-spend notices for unconfirmed payments

**Status.** Open research (2026-11-06).

**What it is.** If two valid payments spend the same note, both name the same nullifier. A node that sees both could relay the pair, so a merchant learns of the conflict within seconds instead of waiting for a block.

**Why it is not in the design today.** The wallet's "seen by the network" state was accepted and built without a consensus change (Story 16.22). The research priced relaying a conflict as an extra, "if built".

**What would trigger it.** The record names none. Merchant demand for accepting unconfirmed payments would be the natural one.

**What is already known.** Two conditions are already ruled: the comparison uses a payment's fields and never its proof bytes, and at most one conflict is relayed per nullifier. The state must never be worded as a confirmation, because a conflicting payment can be handed directly to a pool.

**Where to start.** Design the notice message and its bandwidth bound, then test it on the private ten-node network.

**Sources.** D-805 item 6, Story 16.22, `archive/research/technical-faster-confirmation-for-agc-2026-11-06/research.md`.

## FUT-4: Note-tree rollover

**Status.** Deferred (2026-10-25).

**What it is.** When the note tree fills, open a second tree. The old tree's final root stays valid for ever, so old notes remain spendable, and one nullifier set covers both trees.

**Why it is not in the design today.** The tree was deepened from 32 to 40 levels before genesis instead (D-227). That costs no bytes in a payment and removes the need for a hard fork with a deadline at the moment the chain is largest.

**What would trigger it.** The tree approaching its capacity of 2^40 leaves. The switch must come before it fills, and at an epoch boundary.

**What is already known.** Derived: depth 40 lasts about 45 years at a billion wallets paying once a month, or 27 years at the full block ceiling assumed at the time. The rollover was estimated at 3 points of work. Its privacy argument assumed that a note's age is public. Since the private-note cutover it is not, so the argument must be redone.

**Where to start.** Re-derive what a spend reveals when it names one of two trees, then write the fork rule and a model test.

**Sources.** D-227, `docs/research/transaction-constraint-future.md` sections 2.7 and 2.8.

## FUT-5: One-input, many-output payment

**Status.** Deferred (2026-09-27).

**What it is.** A payment circuit that spends one note and pays many recipients with a single proof, for payroll, city payouts and refunds.

**Why it is not in the design today.** It needs a second verification key and a second audit. It was recorded as a candidate and not scheduled.

**What would trigger it.** The record gives none. A real payroll or bulk-payout user would be the natural one.

**What is already known.** Derived for the earlier UltraHonk format: about 37 KB for 200 outputs, against about 1.4 MB for 200 separate payments. Those figures are out of date, because a repeat payment is now 751 B. The saving must be recalculated, and first payments to a recipient carry an extra 800 B handshake.

**Where to start.** Count constraints for N outputs in the gnark circuits under `circuits/plonk/`, then compare bytes and proving time with N ordinary payments. A new payment type would enter the chain as a new body list (D-222).

**Sources.** D-36 item 5, D-222, `docs/design.md`.

## FUT-6: Per-city social-layer pointers

**Status.** Deferred (2026-10-04).

**What it is.** At launch every city uses one pointer to the social layer where work is discussed and approved. A city whose site is shut down could be pointed elsewhere. The pointer is a key plus untrusted transports, never a domain name.

**Why it is not in the design today.** It was deferred until after launch with three open problems. The chain cannot verify what "the people of the city" decided. No neutral third party exists to verify it. And it multiplies the places where attestations can be attacked by 28,414.

**What would trigger it.** After launch, a city that needs to move.

**What is already known.** Payout legitimacy already rests on each city's signing key, so re-pointing changes where a wallet fetches statements and does not move money. The standing recommendation is a global default that a city may opt out of, with slow and visible migration.

**Where to start.** Write a threat model for who may request a change of pointer and how others can contest it.

**Sources.** Q-C32 in `docs/decisions/open-questions.md`, D-45, `archive/eras/monero/architecture.md` section 9.2.

---

**Area: Cryptography**

## FUT-7: Dormant quantum emergency spend mode

**Status.** Deferred (2026-12-07).

**What it is.** A way to move coins with no elliptic curve and no proof. The holder first registers a sealed destination and, at least 1,441 blocks later, reveals the note and its key. It would be switched on only by a release, after a credible public warning.

**Why it is not in the design today.** The founder accepted writing the rules now and building them after genesis (D-900). Genesis reserves no byte or constant for it.

**What would trigger it.** The start of post-genesis work, or a public warning that a quantum computer able to break 256-bit curves is near.

**What is already known.** Derived: a registration is 114 B and a reveal 84 B a note. The mode gives no privacy, and the specification lists losses it cannot repair. If a break came before the mode is built, coins would stay their owners' but could not move. Nothing has been built or run.

**Where to start.** Model the rules in `reference/phase1-math/`: winner choice, derivation, supply cap, expiry and rewind. Read the specification's list of limits first.

**Sources.** D-847, D-848, D-849, D-900, `docs/security/quantum-emergency-mode.md`.

## FUT-8: Hash-based post-quantum payment or migration proof

**Status.** Open research (2026-12-05).

**What it is.** Replace the pairing-based payment proof with one that rests only on hash functions, either for a one-time migration or for everyday payments.

**Why it is not in the design today.** Size. An ordinary payment is under 1 KB. The prototypes are about 324 KB and 67 KB, and neither fits in a block while the chain is at its minimum block size.

**What would trigger it.** A credible public warning, never a detected theft: by the time a theft shows, the supply is already forged.

**What is already known.** Measured on one six-core desktop processor. Prototype A (small field, zero-knowledge as its library claims): about 324 KB, 7.3 s to prove on 12 threads, 3.2 GiB, 3.7 ms to verify. Prototype B (native field, not zero-knowledge, so it reveals the spend key): about 67 KB, 0.35 s, 9.4 ms. Both prove ownership only. A real migration proof must also publish the amount and bind the destination.

**Where to start.** Reproduce `bench/pq-migration-proof/`, add the missing public values, and measure a hiding version of B.

**Sources.** D-845, Stories 24.2 and 24.3, `bench/pq-migration-proof/RESULTS.md`, `docs/security/quantum-playbook.md`.

## FUT-9: Hybrid key for each award

**Status.** Deferred (2026-12-05).

**What it is.** Every authority key was made hybrid, meaning Ed25519 and SLH-DSA together. The one-time key that belongs to a single award stayed Ed25519 only. This idea extends the hybrid scheme to it.

**Why it is not in the design today.** The key lives for one award. Changing it would move the award commitment, the first-release check and the social layer's protocol. One internal AI-assisted reviewer dissented.

**What would trigger it.** A public estimate that a machine able to break a 256-bit elliptic-curve key in under one hour exists or is within two years, or any other change to the award format.

**What is already known.** A hybrid signature is 7,920 B, against 64 B for Ed25519 alone, and a hybrid public key is 64 B. The action that carries this key's signature is 161 B today, so size is the main cost.

**Where to start.** Compare a hybrid signature with a purely hash-based one-time scheme for this key. Progress after the first stage already rests on a hash chain (D-45).

**Sources.** D-844, D-45, `docs/mechanisms.md` section 1.5.

## FUT-10: A smaller or stronger payment proof

**Status.** Deferred (2026-10-25).

**What it is.** Move to a later proof system that is smaller, faster or on a stronger curve.

**Why it is not in the design today.** The founder chose PLONK on BN254 with an existing universal setup (D-233). Groth16 was smaller but needs a new ceremony for every circuit change, which the project rules out.

**What would trigger it.** A proof system that is measurably smaller under a universal setup, or a loss of confidence in BN254, which gives about 100 bits of security.

**What is already known.** The 2026-11-06 comparison put a whole payment at 746 B with PLONK and 362 B with Groth16. An fflonk proof was estimated at about 608 B by hand arithmetic, larger than PLONK's and slower to produce. halo2 with KZG was not measured. BLS12-381 would grow each curve point from 32 to 48 B. A new proof system arrives as a new body list by hard fork, and existing notes stay spendable.

**Where to start.** Implement the one-input statement in halo2-KZG, or in gnark over BLS12-381, and compare it with `bench/plonk_spike/`.

**Sources.** D-221, D-222, D-233, `archive/research/technical-proof-system-choice-for-agc-payments-2026-11-06/research.md`.

## FUT-11: Batch verification of a block's proofs

**Status.** Deferred (2026-11-14).

**What it is.** Combine all payment proofs in a block into one final pairing check instead of one check for each proof.

**Why it is not in the design today.** A batch check that accepted something the single check refuses would split the network. The gain is modest because only the final pairing step is shared.

**What would trigger it.** A measurement showing that block verification time still matters now that proofs are checked once and in parallel (Story 14.12).

**What is already known.** One proof verifies in about 1.9 ms (measured). The batch gain is an estimate. It changes no format, so it can be added after genesis.

**Where to start.** Write the batch check beside the single verifier in `plonk-verifier/`, with a challenge that binds every proof and every public input, and a differential test on valid, malformed and forged proofs. The challenge needs its own cryptographic review.

**Sources.** D-815 item 4, `docs/design.md`.

## FUT-12: Machine-checked proofs about the circuits

**Status.** Open research (2026-11-20).

**What it is.** Extract the gnark payment circuits to the Lean proof assistant and prove that the public outputs are fully determined by the private inputs.

**Why it is not in the design today.** It was judged research that might yield little for its cost, and was kept as a note rather than planned work.

**What would trigger it.** A funded audit asking for it, or a change to the circuits. The circuits did change on 2026-12-09, and the record shows no extraction work since.

**What is already known.** The suggested first targets are the demurrage equation and the Merkle path. The circuits have had internal AI-assisted review only. Nothing is audited.

**Where to start.** Extract the one-input circuit in `circuits/plonk/payment/`, starting with the demurrage relation. The Rust arithmetic model in `reference/phase1-math/` states the expected result.

**Sources.** D-827, `circuits/plonk/README.md`.

---

**Area: Scaling**

## FUT-13: Payment channels for everyday payments

**Status.** Open research (2026-09-27).

**What it is.** Two parties lock coins, exchange many payments off chain and settle once.

**Why it is not in the design today.** The chain is designed for 4 to 10 payments a person a month. Everyday use, at a recalled 40 to 60 a month, belongs on a second layer that is a research track, not a launch feature.

**What would trigger it.** The founder scheduling the research, or real use approaching the block ceiling.

**What is already known.** The decay rate is flat and memoryless, so a channel open for three months owes exactly what a note held for three months owes. It settles once at close, to the city chosen then. An older Monero-era document judged channels "very likely dead"; the later decision wins, because the monthly refresh that shaped that analysis was removed (D-7). Open problems: the privacy of opens and closes, liquidity griefing, watchtowers, and races to close when blocks are full.

**Where to start.** Specify an open and a close with the existing note format, and list what each reveals.

**Sources.** D-36 item 4, D-7, Q-C31 in `docs/decisions/open-questions.md`, `archive/eras/monero/L2-layer-considerations.md`.

## FUT-14: City-scoped netting pool

**Status.** Open research (2026-08-28).

**What it is.** One off-chain pool for each city. Residents pay each other inside it, and it settles net to the chain once an epoch, publishing a 32-byte Merkle root so that users can check their share.

**Why it is not in the design today.** It comes from the Monero-era design, where every wallet had to refresh its coins monthly. That duty was removed on 2026-09-18 (D-7), and with it the pool's main saving. Someone must also hold the pooled coins: theft would be detectable, not impossible.

**What would trigger it.** The record names none under the current design. Demand for cheap local payments would be the natural one.

**What is already known.** Nothing was built or measured. The document also covers entry dates for each user, deposit spikes at epoch boundaries, and the fact that pool users are publicly marked as such. A rollup and a federated sidechain were considered there too.

**Where to start.** Re-derive the case for the pool without the refresh requirement, and compare it with FUT-13.

**Sources.** D-7, `archive/eras/monero/L2-layer-considerations.md` sections 5.4 to 7.

## FUT-15: One aggregated proof for each block

**Status.** Open research (2026-10-26).

**What it is.** A producer combines all payment proofs in a block into a single recursive proof, so other nodes download and check one.

**Why it is not in the design today.** It was ruled out for the provers of 2026-09 (D-22): about 84 CPU-seconds for each inner proof, or roughly 29,400 cores at 350 payments a second. Folding schemes would need users' private data. A proving market could also concentrate block production.

**What would trigger it.** Load above about 100 million wallets paying four times a month, or adoption of a design target of 50 million people paying 30 times a month.

**What is already known.** Derived for the old 6,920 B payment: a 94% cut in block download. Payments are now about nine times smaller, so both the cost and the benefit must be recalculated. Users would still send full proofs to the mempool.

**Where to start.** Measure the in-circuit cost of verifying one of today's PLONK proofs.

**Sources.** D-22 section 5, D-36, Q-C31, `docs/research/transaction-constraint-future.md` sections 5A.7 and 5A.10.

## FUT-16: Snapshot sync and a proof of history

**Status.** Open research (2026-10-25).

**What it is.** A new node loads a recent snapshot of the state instead of replaying every payment. The first form pins a snapshot hash. The stronger form attaches a succinct proof that the whole chain up to that height was valid.

**Why it is not in the design today.** The founder ruled it not needed for the first version. The strong form needs recursion, and also a nullifier root committed in the chain.

**What would trigger it.** The cost of joining the network rising above an agreed budget.

**What is already known.** Derived for the old payment size: at 50 million people paying 30 times a month, one year of chain was 125 TB and took 107 days to verify on eight cores. Payments are now far smaller, so those figures are upper bounds. The transaction id was split before genesis (D-225) so that this stays possible.

**Where to start.** Define the snapshot's contents and measure its size on the private network. Then specify a nullifier root as a later fork.

**Sources.** D-224, D-225, Q-C31, `docs/research/transaction-constraint-future.md` section 5A.

## FUT-17: Lean node

**Status.** Deferred (2026-09-27).

**What it is.** A node that verifies every payment but keeps only what the next block needs: spent nullifiers, recent roots, the edge of the note tree, the city counters and its own notes.

**Why it is not in the design today.** It is a local storage choice that changes no consensus rule, so it can wait until after genesis. Its cost is privacy: a wallet must ask another node for its note's path. It also could not serve FUT-7, which reads old leaves by index.

**What would trigger it.** Measured storage above 100 GB a year on a home node, or test-network operators reporting that disk is their limit.

**What is already known.** Derived for the payment format of 2026-11: about 40 to 64 B kept a payment, against about 748 B on a pruned node. Two smaller steps are recorded: skip the scan indexes on nodes that serve no wallet, and stop storing 128 B a payment twice.

**Where to start.** Build the tree edge (40 hashes) beside the full tree and test that both give the same root on random blocks.

**Sources.** D-31, D-815 item 7, `docs/fees.md`, `docs/research/transaction-constraint-future.md` section 5A.6.

## FUT-18: Bounding the nullifier set

**Status.** Open research (2026-10-25).

**What it is.** Every spent note leaves a 32-byte nullifier that nodes keep for ever. The candidates are evolving nullifiers (the Tachyon proposal for Zcash), cumulative snapshots with short witnesses, a committed nullifier root, and storing only the low 128 bits.

**Why it is not in the design today.** Linear growth is affordable, and nothing had to be decided before genesis. Expiring old notes was rejected because it confiscates coins. Snapshots for each epoch were rejected because their cost would rise with a note's age.

**What would trigger it.** Projected growth above an agreed disk budget, for example 1 TB within five years (about 300 million wallets paying four times a month).

**What is already known.** Estimated: about 384 GB and 81 US dollars of disk a year at a billion payments a month. The survey assumed a note's age is public. It has been private since 2026-12-09, which breaks some of its arguments.

**Where to start.** Repeat the survey under the private age, starting with cumulative snapshots. The 128-bit rule must apply to all nodes at once, as a soft fork.

**Sources.** D-7, D-221, `docs/research/transaction-constraint-future.md` section 4.

---

**Area: Wallet**

## FUT-19: Wallet that checks proof of work

**Status.** Deferred (2026-12-09).

**What it is.** Today the wallet checks the links between block headers and a founder checkpoint's signature, but not the proof of work. It could check all headers, a random sample, or only those after a checkpoint.

**Why it is not in the design today.** The founder ruled that a wallet trusts its own node, with a second node of the user's choice (D-803). A checker would be about 2,500 lines of consensus code written twice, plus a parser of untrusted data on a phone.

**What would trigger it.** Any of: a phone benchmark with a median RandomX hash of 50 ms or less; the wallet being offered to people without their own node; a new ruling; or a node caught serving an invented chain.

**What is already known.** Measured on a desktop: 12 ms a hash with just-in-time compilation, 253 ms without. Derived: a year of headers takes 105 minutes, and a month since a checkpoint 8.6 minutes. No phone has been measured.

**Where to start.** Run `bench/randomx_verify/` on a phone and publish the result. That alone settles one trigger.

**Sources.** D-803, Stories 21.27 and 21.31, `docs/research/wallet-checks-headers-and-work-research-note.md`.

## FUT-20: Several addresses in one wallet

**Status.** Deferred (2026-12-07).

**What it is.** Give each payer a different address, so that two payers cannot tell they paid the same wallet.

**Why it is not in the design today.** It was not needed for the first version. Scanning cost would grow with the number of addresses. Coins under different addresses could not be spent in one payment, because the two-input circuit takes a single spend key.

**What would trigger it.** A holder, merchant, payroll or city asking for it; scanning for several keys being built for another reason; or any new payment circuit being designed.

**What is already known.** Independent keys derived from the seed need only wallet work and can be added after genesis. The form whose coins can be spent together needs a new circuit, and so a new body list by hard fork. Two separate wallets already give two addresses today. Nothing was measured.

**Where to start.** Prototype indexed keys in the wallet, keep index 0 unchanged, and measure scanning time for each added address.

**Sources.** D-906, Story 22.16, `docs/research/address-research-note.md`.

## FUT-21: Cheaper wallet scanning

**Status.** Open research (2026-11-15).

**What it is.** A wallet tries to decrypt every output on the chain to find its own. The candidates are detection keys, oblivious message retrieval, delivery outside the chain, or a scan delegated to a server without giving it the viewing key.

**Why it is not in the design today.** At launch volumes a full scan is affordable, and it hides from the node which outputs belong to the wallet. That privacy was kept deliberately (D-837, D-923).

**What would trigger it.** One wallet's scan passing 1 GB a month, which is about 4.5 million repeat payments a month or about one million first payments (derived).

**What is already known.** Measured on a Galaxy A36: 166 microseconds an output on fast cores, 787 on slow ones, for the payment format of 2026-11. Derived at 100 million wallets: about 19 minutes and 830 MB a day, against a budget of 2 minutes and 120 MB. The time budget holds to about 10 million wallets. The pair-key payment has changed scanning since, so the time must be measured again.

**Where to start.** Rerun `wallet/benches/scan_cost.rs` on the current format, then compare schemes by bytes for each output.

**Sources.** Q-C28, D-815, D-837 item 5, D-923, `docs/research/phone-proving.md`.

## FUT-22: Proving on budget phones, iPhones and in the background

**Status.** Open research (2026-11-15).

**What it is.** Measure payment proving on cheaper and older Android phones, on iPhones, and inside a wallet app running in the background.

**Why it is not in the design today.** The project had one phone and no Apple hardware. The founder accepted the measured mid-range phone as the reference device.

**What would trigger it.** Access to such a device, or any promise of an iOS or background-capable wallet.

**What is already known.** Measured on a Galaxy A36 with the circuits of 2026-11: 2.5 s for one input and 4.8 s for two on all cores, using 167 MB and 360 MB. Pinned to its slow cores, which stand in for a budget phone, it took 14.1 s and 27.8 s and missed the 10-second target. Sixty proofs in a row while charging showed no slowdown. The circuits have changed since, so new runs are needed anyway.

**Where to start.** Build the prover for arm64, follow the method in the source document and report the device, cores, time and peak memory. No protocol knowledge is needed.

**Sources.** D-18, Q-C6, Story 3.6, `docs/research/phone-proving.md`.

---

**Area: Network**

## FUT-23: Hiding which node sent a payment

**Status.** Deferred (2026-12-07).

**What it is.** In a Dandelion-style relay, a new payment first travels along a short private path (the stem) and only then spreads to everyone.

**Why it is not in the design today.** It is node behaviour, not consensus, so it can come after genesis. Its cover is a crowd of honest nodes, which will be small at launch. It was estimated at 8 points of work, adds delay, and does not help against someone watching the sender's own connection.

**What would trigger it.** Evidence of spying or harm; any text or product that would promise network privacy; a request from an outside privacy reviewer; at least 100 independent nodes in 25 address ranges with wallets submitting through their own node; or a measurement showing material gain.

**What is already known.** On a test network of ten nodes on one machine, with no network latency, a spy connected to all ten named the sending node of 351 of 360 payments. This says nothing about a real network or about a spy that reaches only some nodes.

**Where to start.** Repeat the measurement with a spy that sees only some nodes, then test a one-hop stem and a full stem side by side.

**Sources.** D-906, Stories 22.25 and 22.26a, `docs/research/relay-origin-research-note.md`.

## FUT-24: Tor transport

**Status.** Deferred (2026-12-05).

**What it is.** Let a node connect and accept connections over Tor, so that peers do not learn its network address.

**Why it is not in the design today.** The inherited Tor option reused the node's ordinary identity and addresses. A setup that looks private while it leaks was judged worse than none, so the default build has no Tor and refuses Tor settings at start.

**What would trigger it.** Someone asking for it.

**What is already known.** The research note lists seven requirements: a separate identity, no clear address advertised, no traffic bypassing the proxy, a check of the other interfaces, inbound limits (a setting for these exists), a real run watched by a recording peer, and a figure for resistance to being surrounded by hostile peers. No test has ever run the Tor path.

**Where to start.** Take the seven requirements as acceptance tests and begin with the separate identity.

**Sources.** D-853, Stories 22.18 and 20.28, `docs/research/tor-research-note.md`.

## FUT-25: Announce payments before sending them

**Status.** Deferred (2026-10-26).

**What it is.** A node would announce a payment's 32-byte id and send the payment only to peers that ask, as Bitcoin does. Set reconciliation (Erlay) could follow.

**Why it is not in the design today.** It is a local change that alters no consensus rule. At launch volumes the repeated bytes are small.

**What would trigger it.** Before any public network above about 20 million wallets paying once a month. That figure assumed the old payment size and should be recalculated.

**What is already known.** Derived from the code, never measured: each payment is downloaded about 6 to 11 times. Payments have shrunk from 6,920 B to under 1 KB since, so the absolute cost has fallen while the repetition has not. Published figures for Erlay give an 84% cut in announcement bandwidth. Compact relay of whole blocks has already been built (Story 4.7).

**Where to start.** Add a counter of copies received for each payment on the ten-node test network. Measure first, then design.

**Sources.** `docs/research/transaction-constraint-future.md` sections 5A.3 and 5A.10, `docs/design.md` section 9.

---

**Area: Operations**

## FUT-26: Hardware signing for authority keys

**Status.** Deferred (2026-11-25).

**What it is.** Sign with keys held in a hardware token for the project's authority keys, meaning the Foundation, founder checkpoint and city keys.

**Why it is not in the design today.** A token needs a device and driver that the automated tests cannot have. The current tool signs offline from a passphrase-sealed file.

**What would trigger it.** The launch key ceremony.

**What is already known.** The city-key policy already asks for a hardware token or an isolated machine (D-45). Since 2026-12-05 every authority signature has two halves, Ed25519 and SLH-DSA-SHA2-128s, and a token would have to support both or be paired with an offline signer for the second. The record contains no survey of tokens.

**Where to start.** Survey which devices support SLH-DSA, then add a token-backed signer for the Ed25519 half behind the existing offline tool.

**Sources.** D-45, D-844, Story 18.19, `docs/authority-keys.md`.

## FUT-27: Trimming inherited code before the consensus audit

**Status.** Deferred (2026-11-13).

**What it is.** Remove the parts of the Tari codebase that the node builds but does not need.

**Why it is not in the design today.** It pays off only once an audit is being bought, so it was kept as a note with a trigger.

**What would trigger it.** The choice of an audit route.

**What is already known.** Measured in 2026-11: about 288,000 lines of Rust in the node's build workspace, about 89,000 of them the peer-to-peer and DHT layers, and a further 146,000 lines in the tree outside the build. Some code has changed since, so count again.

**Where to start.** List which crates and methods are reachable from the running node, and propose deletions one crate at a time with the build kept green.

**Sources.** D-810, Story 16.14, `docs/audit-funding.md`.

## FUT-28: Funding the external audits

**Status.** Open research (2026-10-09).

**What it is.** Find a route to two outside audits: one of the payment circuits, one of the consensus code. The routes on record are grants, academic review, a public bug bounty and, later, a paid engagement.

**Why it is not in the design today.** The 2026-10-09 record states that there was no funding. A public test network does not need the audits. Mainnet does (invariant I-9), and no internal review substitutes.

**What would trigger it.** The specification freeze, because an unfrozen design cannot be priced reliably and any later circuit change must be audited again.

**What is already known.** The price ranges in the source are vendors' marketing figures, not quotes. No open grant programme was confirmed at that date. Academic review was judged useful for finding bugs but not a substitute for an accountable auditor.

**Where to start.** Researchers can propose a review or thesis on demurrage inside a zero-knowledge payment circuit, which the record considers publishable.

**Sources.** I-9 in `docs/design.md` section 10, `docs/audit-funding.md`.

---

**Area: Economics**

## FUT-29: Modelling the fee market with honest demand

**Status.** Open research (2026-12-11).

**What it is.** Simulate how block size, waiting time and fees behave when honest demand rises, including users who pay above the minimum fee and miners who follow the most profitable policy.

**Why it is not in the design today.** The original question, whether blocks widen at all for real demand, was closed by a rule change (D-34). The wider model remains listed as open.

**What would trigger it.** The fee document marks it as owed before the specification freeze.

**What is already known.** The price is fixed at 894 base units a byte, so a 751 B payment costs about 0.0007 AGC. A block may widen above its median by paying a penalty in fees. The surge factor was lowered from 10 to 3 on 2026-12-11 (D-919) after the cost of forcing wide blocks was worked out. The stock wallet pays exactly the minimum.

**Where to start.** Extend `bench/fee_model/` with an honest demand curve and a mixed set of fees, and report waiting times.

**Sources.** D-25, D-34, D-919, D-923, `docs/fees.md`.

## FUT-30: Naming a limit for unspent city balances

**Status.** Open research (2026-10-04).

**What it is.** State in advance how large an idle city's unspent entitlement may grow before the project treats it as a problem, and which response is acceptable.

**Why it is not in the design today.** City treasuries never decay, by design: a city holds counters and not coins, and coins are minted only when a payout is made (D-13, D-45). Unlimited accumulation is the accepted cost.

**What would trigger it.** The record names none. The first 25-year term boundary is the natural review date, because rates can change and an idle city can be removed only there (D-208, D-211).

**What is already known.** All cities together accrue at most 236,732,605 AGC a year, and a city can commit at most 10% of its available balance a month, so a large balance cannot be paid out at once.

**Where to start.** Use the arithmetic in `reference/phase1-math/` to project balances after 5, 10 and 25 years for several activity levels.

**Sources.** Q-C18 in `docs/decisions/open-questions.md`, D-45, D-208, D-211, D-843, `docs/mechanisms.md`.
