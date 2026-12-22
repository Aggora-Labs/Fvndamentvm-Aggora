# Scaling and transactions: ideas not adopted

This file records the fee rules, block sizes, note-tree designs, storage plans, relay methods, transaction shapes and second-layer ideas that AggoraCoin (AGC) considered and did not adopt. For orientation, a repeat payment today is 751 B with one input or 793 B with two (D-904), and the older figures of 778 B (D-234) and 6,920 B (D-33) quoted below belong to the dates of the entries; nothing here has been externally audited.

| ID | Idea | Status | Date | Reason in one line |
|---|---|---|---|---|
| BSC-1 | A compressed fixed-width city index | Rejected | 2026-08-22 | It saves zero bytes, because the cost was a proof over all cities |
| BSC-2 | A mandatory demurrage output to a city's stealth address | Rejected | 2026-08-22 | Described in [privacy-and-anonymity.md](privacy-and-anonymity.md#bsc-2-paying-demurrage-to-a-citys-stealth-address) |
| BSC-3 | Raising the minimum city population to shrink transactions | Rejected | 2026-08-22 | Described in [economy-and-issuance.md](economy-and-issuance.md#bsc-3-a-higher-population-floor-to-make-deposits-cheaper) |
| BSC-4 | Hiding the destination city, and the long delay before giving it up | Superseded | 2026-08-28 | Publishing the city reduced a transaction from gigabytes to about 2.46 KB |
| BSC-5 | A plain city tag on every output | Rejected | 2026-08-28 | It weakened ring signatures to save about 200 bytes |
| BSC-6 | Separate classes for demurrage settlements and payments | Rejected | 2026-08-28 | It would have moved private payments into the smaller crowd |
| SCA-1 | A logarithmic-size proof that a deposit goes to one of the cities | Superseded | 2026-08-28 | It removed one large term and left a transaction of about 494 KB |
| SCA-2 | Settling hidden city deposits in batches by window | Superseded | 2026-08-28 | Nobody could be found to open the city totals without a new trusted holder |
| SCA-3 | A fixed large block size from the first block | Rejected | 2026-09-27 | A miner could fill its own blocks at no net cost and burden every node |
| SCA-4 | A small launch limit raised later by hard fork | Rejected | 2026-09-27 | Whoever schedules the fork would control the chain's throughput |
| SCA-5 | Monero's block-size rule copied without change | Superseded | 2026-09-27 | With an empty history, a majority miner could reach the ceiling on the first day |
| SCA-6 | Surge factors of 50 and 10 | Superseded | 2026-12-11 | A factor of 3 limits how far a majority can widen blocks quickly |
| SCA-7 | A shorter long-term window, or a tighter clamp | Not adopted | 2026-09-27 | One let blocks grow too fast; the other could not serve real growth |
| SCA-8 | Charging the block-size penalty against the block reward | Superseded | 2026-09-27 | With a fixed low fee, no rational miner would ever have widened a block |
| SCA-9 | A reward penalty measured against the long-term median | Not adopted | 2026-12-11 | It would price holding wide blocks but alter the validity and reward rules |
| SCA-10 | A floating or much higher fee floor | Not adopted | 2026-09-27 | It would have made a payment cost 0.16 to 2.3 AGC |
| SCA-11 | Other settings of the price per byte | Not adopted | 2026-09-27 | Ten percent was the chosen balance between low fees and the cost of spam |
| SCA-12 | Lowering fees because payments became smaller | Not adopted | 2026-11-06 | The saving was assigned to node operators |
| SCA-13 | Higher block-size ceilings | Not adopted | 2026-11-14 | The ceiling follows the payment size and block time, and larger limits raise the worst case |
| SCA-14 | Halving the penalty-free floor with the block time | Rejected | 2026-11-14 | Half the floor would not hold the space reserved for city payouts |
| SCA-15 | A limit on payments per wallet | Rejected | 2026-09-27 | The chain cannot see wallets, and enforcing it would need identification |
| SCA-16 | Fees weighted by permanent state | Not adopted | 2026-10-26 | It changes who pays, not how much is stored |
| SCA-17 | A note tree of depth 32 | Superseded | 2026-10-25 | It would fill in about 64 days at one billion wallets paying monthly |
| SCA-18 | A note tree deeper than 40 levels | Not adopted | 2026-10-25 | Other limits bind before a tree of depth 40 is full |
| SCA-19 | Rolling over to a second note tree | Deferred | 2026-10-25 | Depth 40 makes it unnecessary for decades |
| SCA-20 | Updating the note tree once per block | Deferred | 2026-10-25 | It matters only at loads far above the first release |
| SCA-21 | Validators that hold no nullifier set | Rejected | 2026-10-25 | Every payment would grow by 576 to 680 bytes |
| SCA-22 | Expiry of old notes to bound the nullifier set | Rejected | 2026-10-25 | It would confiscate money that still has more than half its value after ten years |
| SCA-23 | Storing only half of each nullifier | Deferred | 2026-10-25 | It halves one table and can be added later by soft fork |
| SCA-24 | Cryptographic accumulators for spent or unspent notes | Rejected | 2026-10-25 | They need new cryptography, and an unspent-set version reveals which note was spent |
| SCA-25 | Nullifiers that change each epoch, after Zcash Tachyon | Deferred | 2026-10-25 | It needs recursive proofs that AGC does not have |
| SCA-26 | A frozen snapshot of the nullifier set for each epoch | Retracted | 2026-10-25 | Old notes would have carried proofs that grow with age |
| SCA-27 | Dividing the nullifier set among nodes | Rejected | 2026-10-25 | Each node would have to trust others or receive larger payments |
| SCA-28 | One proof for a whole block | Deferred | 2026-10-26 | The provers examined were too slow, or had to see users' secrets |
| SCA-29 | Checking a block's proofs together in one batch | Deferred | 2026-11-14 | A faulty batch check could split the network, for a modest estimated gain |
| SCA-30 | Joining from a snapshot of the state | Deferred | 2026-10-26 | It is not needed at launch, and a trustless form needs another commitment |
| SCA-31 | A lean node | Deferred | 2026-09-27 | Decided in principle, but its user would need another node's help to spend |
| SCA-32 | Announcing payments before sending them | Deferred | 2026-10-26 | Sending whole payments is acceptable at early loads |
| SCA-33 | Reusing Tari's compact block relay | Rejected | 2026-10-20 | Its messages identify payments by a part AGC payments do not have |
| SCA-34 | Nullifiers or 6-byte values as short payment identifiers | Superseded | 2026-11-14 | One did not bind the proof; the other left too little room for collisions |
| SCA-35 | Learning of new blocks by polling, or by a second gossip system | Superseded | 2026-10-21 | Polling was slow, and a second transport was unnecessary |
| SCA-36 | Raising the message limit to carry very large blocks | Not adopted | 2026-11-14 | Pieces keep memory use bounded; one larger message does not |
| SCA-37 | Pruning to the 100-block root window | Rejected | 2026-10-25 | A pruned node could not have recovered from a refused reorganisation |
| SCA-38 | Other pruning policies | Not adopted | 2026-11-15 | Home nodes prune by default, by free choice, and archives are counted |
| SCA-39 | Deleting old blocks altogether | Deferred | 2026-10-25 | New nodes would have to trust a published hash or find an archive |
| SCA-40 | Adding a second input to every payment | Rejected | 2026-11-06 | Every payment would have paid for an uncommon need |
| SCA-41 | Leaving notes unable to merge | Superseded | 2026-11-06 | Holders could have enough money and still be unable to pay |
| SCA-42 | One payment with many recipients | Deferred | 2026-09-27 | It needs another circuit and review, and is not needed for launch |
| SCA-43 | A monthly refresh transaction for every note | Removed | 2026-09-18 | It would have been most of the chain's traffic |
| L2-1 | Payment channels | Deferred | 2026-09-27 | First thought impossible, later found compatible with flat demurrage; privacy is unsolved |
| L2-2 | A rollup | Deferred | 2026-08-28 | It needs a new consensus construct and an operator |
| L2-3 | A federated sidechain | Rejected | 2026-08-28 | It relies on named parties who hold the coins |
| L2-4 | A pool for each city that settles net to the chain | Superseded | 2026-09-18 | The upkeep it was designed to share no longer exists |
| L2-5 | A forced return from the second layer | Superseded | 2026-08-28 | No acceptable action existed when the deadline passed |
| L2-6 | Sending second-layer demurrage to miners | Rejected | 2026-08-28 | The more a city used the layer, the less income it would receive |
| L2-7 | Using the epoch boundary as the settlement deadline | Superseded | 2026-09-18 | It supported the city pool, which lost its purpose |
| L2-8 | An entry epoch for each balance in a pool | Superseded | 2026-09-18 | It answered how to divide a pool's demurrage, not who holds the money |
| L2-9 | A published commitment to a pool's balances | Superseded | 2026-09-18 | It makes theft detectable but not impossible |

## BSC-1: A compressed fixed-width city index

**Status.** Rejected (2026-08-22).

**What it was.** In the Monero-era design, map the roster of about 15,000 cities to an 8-bit or 16-bit integer and place it in the transaction's extra field.

**Why it was considered.** It was meant to replace long identifiers and shrink the transaction.

**Why it was not adopted.** The city was already an integer, and what the chain carried was a 32-byte commitment whose size does not depend on the value inside. The 937 KB membership proof was 2 x N x 32 bytes, where N is the number of cities. No term depended on the identifier's width. The general lesson was that the cost lay in proving something over a set, not in naming one member.

**What replaced it.** Declaring the destination city openly (BSC-4), which removed the proof over the set.

**What would reopen it.** Nothing. In the current format the city is a 2-byte public field.

**Sources.** BSC-1; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/Block-size-constraints.md` section 7A

## BSC-4: Hiding the destination city, and the long delay before giving it up

**Status.** Superseded (2026-08-28).

**What it was.** BSC-4 is the proposal to publish the destination city. It was adopted. The idea recorded here as abandoned is its opposite: keeping the city hidden inside each payment.

**Why it was considered.** A hidden city would prevent an observer from learning which city a holder supports.

**Why it was not adopted.** With hidden cities the design needed up to about 7.2 GB per transaction for consensus to count money it could not see. Publishing the city brought the computed size to about 2.46 KB. BSC-4 had been priced six days earlier but filed among rejected ideas, so the owner was not asked. The record keeps that as a process lesson.

**What replaced it.** A public city and public amount owed on each spend, described as an accepted disclosure in `docs/design.md`.

**What would reopen it.** The record gives no trigger. SCA-2 is the recorded fallback if the decision is ever reversed.

**Sources.** BSC-4; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/Block-size-constraints.md` section 7F, `archive/eras/monero/architecture.md` section 4.3.1

## BSC-5: A plain city tag on every output

**Status.** Rejected (2026-08-28).

**What it was.** Once the destination was public, also publish the city tag on every output rather than keep it in a commitment.

**Why it was considered.** It would have removed one part of the ring proof.

**Why it was not adopted.** Ring decoys were chosen by age, not city. An observer could discard the decoys whose tag did not match the declared city. Computed over a ring of 16, about 1.15 plausible members would remain for a very large city and 1.00 for a small town. The loss would also fall on other users, whose outputs serve as decoys. The benefit was about 200 bytes.

**What replaced it.** Only the spend declares a city. AGC no longer uses rings; a spend proves membership in the whole note tree.

**What would reopen it.** Nothing recorded. The original objection concerned rings, so a new proposal would need its own privacy analysis.

**Sources.** BSC-5; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/Block-size-constraints.md` section 7G

## BSC-6: Separate classes for demurrage settlements and payments

**Status.** Rejected (2026-08-28).

**What it was.** Put every demurrage settlement in a public group and every real payment in a fully private group.

**Why it was considered.** It was intended to keep the public city information away from ordinary payments.

**Why it was not adopted.** It broke the project's rule of one transaction shape for all. In that design every output had to be settled each month, so private coins would pass into the public class on a timer. Settlements were also the larger crowd, so separating them would leave real payments among fewer others. The review found that the two kinds were already distinguishable by having three and two outputs.

**What replaced it.** One shape for both, with a dummy output where needed. The monthly settlement itself was later removed (D-7).

**What would reopen it.** Nothing recorded. The present one-input and two-input payments are distinguishable, which is an accepted disclosure.

**Sources.** BSC-6, D-7, D-234; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/Block-size-constraints.md` section 7H

## SCA-1: A logarithmic-size proof that a deposit goes to one of the cities

**Status.** Superseded (2026-08-28).

**What it was.** Replace the linear membership proof over the roster with a one-of-many proof whose size grows with the logarithm of the number of cities.

**Why it was considered.** It addressed the largest inefficiency in the prototype while keeping the city hidden.

**Why it was not adopted.** It was necessary but not sufficient. The hidden deposit still needed a commitment for each city, about 480 KB, so a transaction would be about 494 KB, roughly 231 times a Monero transaction. This combined a measurement of the prototype with sizes taken from papers.

**What replaced it.** The public destination city (BSC-4), after which there was no such statement to prove.

**What would reopen it.** A decision to hide the city again. It would also need a way to credit a hidden city without a commitment for each one.

**Sources.** BSC-4; `archive/eras/monero/Block-size-constraints.md` section 7C

## SCA-2: Settling hidden city deposits in batches by window

**Status.** Superseded (2026-08-28).

**What it was.** Each city would have its own generator. Transactions would add one hidden contribution to a window total, and the per-city totals would be opened once per window.

**Why it was considered.** It cut the estimated transaction to about 5.1 to 13.8 KB while hiding the city. The arithmetic for closing a window was measured at 77.9 ms.

**Why it was not adopted.** The design did not say who could learn and publish the correct totals. A single party able to open them could also learn more than intended, and leaving them unopened meant that cities received nothing.

**What replaced it.** The public destination city (BSC-4).

**What would reopen it.** It is the recorded fallback if the decision to publish the city is ever reversed. The problem of who claims the totals would have to be solved first.

**Sources.** BSC-4; `archive/eras/monero/Block-size-constraints.md` section 7D

## SCA-3: A fixed large block size from the first block

**Status.** Rejected (2026-09-27).

**What it was.** Allow every block up to the hard ceiling, at that time 2^29 bytes (537 MB), with no working limit below it.

**Why it was considered.** It is the simplest rule, and full blocks would be paid for by the per-byte fee.

**Why it was not adopted.** The fee does not restrain a miner filling its own blocks, because it pays itself. A merge-miner with 25% of blocks could have forced about 1.2 TB a year of permanent state on every node (derived). That fails invariant I-10, under which node cost should grow only with real use.

**What replaced it.** A working width that follows the median of recent blocks, with the ceiling as an outer limit (D-25, D-30, D-34). The ceiling is now 2^25 bytes.

**What would reopen it.** Nothing recorded.

**Sources.** D-25, D-26; `docs/fees.md`

## SCA-4: A small launch limit raised later by hard fork

**Status.** Rejected (2026-09-27).

**What it was.** Launch with a low fixed block limit and increase it by agreement when needed.

**Why it was considered.** It gives strong protection while the chain is small and avoids a new consensus rule.

**Why it was not adopted.** The invariants stop the founder from moving money, but this would give the founder, or whoever coordinates releases, a valve on how many payments can be made. It would also require contentious upgrades exactly when the network is under load.

**What replaced it.** A median rule that widens gradually with use (D-25).

**What would reopen it.** Nothing recorded.

**Sources.** D-25; `docs/fees.md`

## SCA-5: Monero's block-size rule copied without change

**Status.** Superseded (2026-09-27).

**What it was.** Use Monero's rule and constants exactly: a floor of 300,000 bytes, windows of 100 and 100,000 blocks, a clamp of 1.7 and a surge factor of 50.

**Why it was considered.** It has run on Monero for years.

**Why it was not adopted.** Monero enabled the rule at a great height. AGC runs it from block 1, where the long window would contain only a few blocks. The model showed a majority miner reaching the 2^29-byte ceiling on day one, at about block 359. The surge factor of 50 also allowed blocks too large for a small network.

**What replaced it.** Windows filled at genesis with floor-sized blocks, a one-year long window (D-31), a lower surge factor, and a penalty charged in fees (D-34).

**What would reopen it.** Nothing recorded.

**Sources.** D-25, D-30, D-31, D-34; `docs/fees.md`

## SCA-6: Surge factors of 50 and 10

**Status.** Superseded (2026-12-11).

**What it was.** The surge factor limits the short-term block width to a multiple of the long-term median. Monero uses 50. AGC adopted 10, then changed it.

**Why it was considered.** A larger factor serves a sudden rise in real demand at once.

**Why it was not adopted.** At 10, the model has a miner with all blocks reaching a 272,300 B median in 401 blocks, burning 36.5 AGC. At 3 it reaches 81,690 B in 201 blocks, burning 7.4 AGC. Holding the width is free in both cases. The smaller figure matters more, because it is the largest cost that can be placed on every node without sustained use.

**What replaced it.** A factor of 3 (D-919, Story 17.28). The cost is that sudden real growth is served more slowly.

**What would reopen it.** The record gives no trigger. After genesis a change is a hard fork.

**Sources.** D-30, D-919, D-920; `docs/fees.md` section 4.4

## SCA-7: A shorter long-term window, or a tighter clamp

**Status.** Not adopted (2026-09-27).

**What it was.** Two alternatives for long-term growth: Monero's window of 100,000 blocks, or a one-year window with a limit of 1.2 times per step rather than 1.7.

**Why it was considered.** The first was proven. The second gave the strongest storage protection and was first choice of one internal AI-assisted review.

**Why it was not adopted.** In the model a sustained majority miner stores 3.1 TB by the end of year two with the 100,000-block window, against 0.29 TB with a one-year window. A clamp of 1.2 reduced it to 0.15 TB but would hold honest growth to about 40 million wallets by year five, because the rule cannot tell an attacker from new users.

**What replaced it.** A one-year window with the 1.7 clamp (D-31), now 525,600 blocks at 60 s (D-815).

**What would reopen it.** The record gives no trigger. After genesis a change is a hard fork.

**Sources.** D-30, D-31, D-815; `docs/fees.md`

## SCA-8: Charging the block-size penalty against the block reward

**Status.** Superseded (2026-09-27).

**What it was.** Monero's rule: a block above the median forfeits part of its reward.

**Why it was considered.** It was adopted with the rest of the median rule, and makes widening expensive.

**Why it was not adopted.** Monero's fee floats, so users can bid enough to cover the penalty. AGC's fee per byte is fixed. The first payment above the median would have cost its miner 500 times its fee during the tail emission and 7,300 times in the first year. Capacity would have stayed at 43 payments a block, with the sizes of that date.

**What replaced it.** The penalty is burned from the fees of the excess bytes and never touches the reward (D-34). It also keeps emission a function of height alone.

**What would reopen it.** See SCA-9 for a later variant.

**Sources.** D-30, D-34; `docs/fees.md` section 5

## SCA-9: A reward penalty measured against the long-term median

**Status.** Not adopted (2026-12-11).

**What it was.** A block above the long-term median, rather than the short-term one, would forfeit part of its reward.

**Why it was considered.** Under the adopted rule a majority miner that has widened the short-term median can hold it at no further cost. This was the only option examined that charges for holding: 432,000 AGC a day at the tail reward, by the model.

**Why it was not adopted.** The review chose the lower surge factor instead (D-919). That limits the size that can be reached, is a change to one constant, and leaves block rewards untouched. The variant would also restore a link between block size and emission that D-34 had removed.

**What replaced it.** A surge factor of 3 with the penalty taken from fees.

**What would reopen it.** The record gives no trigger. After genesis it needs a hard fork.

**Sources.** D-34, D-919; `docs/fees.md` section 4.4

## SCA-10: A floating or much higher fee floor

**Status.** Not adopted (2026-09-27).

**What it was.** Set the minimum fee by a formula like Monero's, linked to the block reward and median size, so that fees can pay for a reward-based penalty.

**Why it was considered.** It was one of the possible repairs for the problem in SCA-8.

**Why it was not adopted.** The resulting fee was calculated at 0.16 to 2.3 AGC a payment, against 0.000775 AGC under the fixed price. The project puts low cost to the user near the top of its priorities, and changing the penalty solved the problem without raising fees.

**What replaced it.** A constant price per byte with the penalty charged from fees (D-25, D-34). A sender may still pay more than the floor.

**What would reopen it.** The record gives no trigger.

**Sources.** D-25, D-34; `docs/fees.md` sections 5 and 7

## SCA-11: Other settings of the price per byte

**Status.** Not adopted (2026-09-27).

**What it was.** The price is set so that a full day of blocks at the ceiling costs a chosen share of that day's tail issuance. Shares of 1% and 100% were compared with 10%. At the sizes of that date these gave 11, 1,118 and 112 atomic units a byte.

**Why it was considered.** The lower price makes payments cheaper; the higher one makes filling blocks more expensive.

**Why it was not adopted.** The founder chose 10%. The lower setting reduced the cost of spam ten times to save a small absolute amount on each payment, and the higher one raised every user's fee ten times.

**What replaced it.** The 10% rule. With later block and ceiling sizes it gives 894 atomic units a byte (D-234, D-815).

**What would reopen it.** The constants freeze with the specification.

**Sources.** D-25, D-234, D-815; `docs/fees.md` section 2.2

## SCA-12: Lowering fees because payments became smaller

**Status.** Not adopted (2026-11-06).

**What it was.** When a payment fell from 6,920 B to 778 B, keep the old price per byte and let the fee per payment fall by about nine times.

**Why it was considered.** Smaller payments cost nodes less to carry, and low cost is a priority.

**Why it was not adopted.** The founder kept the formula instead of the price. The ceiling fell with the payment size, so the price per byte rose and a payment stayed at about 0.0007 AGC. This keeps the cost of a day of spam and gives the saving to those who run nodes, whose storage and bandwidth fall.

**What replaced it.** The formula of D-25 with recalculated constants (D-234, Story 14.2).

**What would reopen it.** The record gives no trigger.

**Sources.** D-25, D-234; `docs/fees.md` section 9

## SCA-13: Higher block-size ceilings

**Status.** Not adopted (2026-11-14).

**What it was.** The hard ceiling was 2^29 bytes with 6,920 B payments. A dissenting internal AI-assisted review proposed 2^31, to allow four times as many users before a fork.

**Why it was considered.** Raising the ceiling later needs a hard fork, so a generous value avoids one.

**Why it was not adopted.** The founder kept 2^29 (D-36), because the median rule gives years of warning before the ceiling binds, while 2^31 implied about 143 Mbit/s in the worst case. Smaller payments and 60 s blocks later allowed the ceiling to fall to 2^26 and then 2^25 while carrying the same design load.

**What replaced it.** 2^25 bytes, about 1.86 billion payments a month at 778 B (D-815).

**What would reopen it.** Sustained real use approaching the ceiling, handled by a planned fork.

**Sources.** D-25, D-36, D-234, D-815; `docs/fees.md`, `docs/design.md` section 9

## SCA-14: Halving the penalty-free floor with the block time

**Status.** Rejected (2026-11-14).

**What it was.** When the block target went from 120 s to 60 s, reduce the penalty-free block size from 27,230 B to 13,615 B as well.

**Why it was considered.** The general rule for that change halved every per-block quantity, to keep daily costs equal.

**Why it was not adopted.** The space reserved in each block for city payout items is 16,384 B, which cannot be greater than the penalty-free floor.

**What replaced it.** The floor stays at 27,230 B, a named exception (D-815). The stated cost is that a full day of penalty-free blocks doubles to about 37.6 MB of state, for about 35 AGC in fees.

**What would reopen it.** The record gives no trigger. After genesis a change is a hard fork.

**Sources.** D-805, D-815; `docs/fees.md`

## SCA-15: A limit on payments per wallet

**Status.** Rejected (2026-09-27).

**What it was.** Allow each wallet only a set number of payments in a period, to control growth and spam.

**Why it was considered.** The capacity estimates assumed one payment a month for each wallet, which raised the question whether that should be a rule.

**Why it was not adopted.** The chain sees one nullifier per spent note and cannot link it to a wallet. A person can create any number of wallets. A cap would restrict honest users and require a means of identifying people to be effective.

**What replaced it.** The fee per byte is the only limit on rate. Capacity is stated in payments, with a design range of about 4 to 10 on-chain payments a person a month (D-36).

**What would reopen it.** Nothing recorded; the decision says no per-wallet cap, ever.

**Sources.** D-36; `docs/fees.md`, `docs/design.md` section 9

## SCA-16: Fees weighted by permanent state

**Status.** Not adopted (2026-10-26).

**What it was.** Charge more for the parts of a transaction that every node keeps for ever, such as nullifiers and tree leaves, than for the proof, which can be pruned.

**Why it was considered.** A price per byte treats temporary and permanent data alike.

**Why it was not adopted.** The scaling study found that it barely helps. Every ordinary payment creates about the same permanent state, so weighting would change the distribution of cost slightly while leaving storage, download and verification unchanged. It would also complicate a consensus rule that is now one multiplication.

**What replaced it.** One price per byte.

**What would reopen it.** The record gives no trigger.

**Sources.** D-25; `docs/research/transaction-constraint-future.md` section 5A.7, `docs/fees.md`

## SCA-17: A note tree of depth 32

**Status.** Superseded (2026-10-25).

**What it was.** The note tree first had 32 levels and could hold about 2.15 billion payments, at two notes each.

**Why it was considered.** It matches established designs and keeps the circuit small.

**Why it was not adopted.** At one billion payments a month it fills in about 64 days (derived). At four payments a month, 300 million wallets fill it in about seven weeks. A full tree would force a hard fork. Extra levels were measured at about 78 gates each and no bytes on the wire with the proof system of that time.

**What replaced it.** Depth 40, which holds about 5.5 x 10^11 payments, about 45 years at one billion a month (D-227, Story 13.11).

**What would reopen it.** Nothing recorded.

**Sources.** D-227, DW-37; `docs/research/transaction-constraint-future.md` section 2, `bench/note_tree_depth/README.md`

## SCA-18: A note tree deeper than 40 levels

**Status.** Not adopted (2026-10-25).

**What it was.** Choose 48, 52 or more levels so that the question never returns.

**Why it was considered.** The added levels seemed nearly free, and depth cannot be changed without a new verification key.

**Why it was not adopted.** On the circuit of that date, depth 40 used 7,310 gates and left about 877 spare before the next circuit size. Depth 48 left 251, and depth 52 and beyond crossed the limit, adding 352 B to each proof. Beyond about 40 to 42 levels, nullifier storage and bandwidth become the limit first.

**What replaced it.** Depth 40 (D-227).

**What would reopen it.** The gate counts belong to the replaced proof system. Under the present PLONK circuit the proof does not grow, so the measurement would need repeating before the question is judged again.

**Sources.** D-227, D-233; `docs/research/transaction-constraint-future.md` section 2.3, `bench/note_tree_depth/README.md`

## SCA-19: Rolling over to a second note tree

**Status.** Deferred (2026-10-25).

**What it was.** When the note tree nears capacity, open a second one at an epoch boundary. The first tree's final root stays valid, and both share one nullifier set.

**Why it was considered.** It removes the capacity limit without a deeper circuit.

**Why it was not adopted.** It was first rejected on privacy grounds, because a spend would show which tree it used. That objection was withdrawn, since spends then published the note's age, which already revealed as much. With depth 40 accepted, the rollover was kept as a documented but unbuilt escape route.

**What replaced it.** Depth 40 (D-227).

**What would reopen it.** The projected time to fill falling below two years. The privacy analysis must then be redone, because a note's age became private in December 2026 (D-904), so the withdrawn objection may apply again.

**Sources.** D-224, D-227, DW-37, D-904; `docs/research/transaction-constraint-future.md` section 2.7

## SCA-20: Updating the note tree once per block

**Status.** Deferred (2026-10-25).

**What it was.** A node now updates the path to the root for every new leaf in turn. The idea is to collect a block's leaves and compute each affected tree node once.

**Why it was considered.** The sequential method was estimated at 119 to 267 s for a full block of 46,296 payments, longer than the block interval of that date, whatever the tree's depth.

**Why it was not adopted.** It is a local optimisation that changes no rule, and the first networks are far below that load. A faster path must give exactly the same roots, so it needs a differential test against the sequential one.

**What replaced it.** The sequential method.

**What would reopen it.** Any load test or public network at scale. The estimated work is small, and the expected cost falls from 80 hashes a payment to about 2 plus one path a block.

**Sources.** D-227, DW-647; `docs/research/transaction-constraint-future.md` section 3

## SCA-21: Validators that hold no nullifier set

**Status.** Rejected (2026-10-25).

**What it was.** Commit to the nullifier set as a tree in the block header, and attach to each payment a proof that its nullifier is new. Validators would keep only the root.

**Why it was considered.** The nullifier set grows for ever and every validating node must hold it.

**Why it was not adopted.** The witness was estimated at 576 to 680 B, 8% to 17% of a payment at that time and nearly its whole size today. AGC ranks small payments first. Block producers would still need the whole set.

**What replaced it.** Linear growth, stored compactly by each node.

**What would reopen it.** A trigger is recorded for this group of ideas: projected nullifier growth on a lean validator above an agreed disk budget, for example 1 TB within five years. A committed root alone remains a research item (R-N3).

**Sources.** D-222; `docs/research/transaction-constraint-future.md` section 4.4

## SCA-22: Expiry of old notes to bound the nullifier set

**Status.** Rejected (2026-10-25).

**What it was.** Close a note pool after a period, or require holders to move their notes regularly, so that old nullifiers can be discarded.

**Why it was considered.** It bounds the largest permanent table on a node.

**Why it was not adopted.** Demurrage reduces a note slowly: 94.2% of its value remains after one year, 74.0% after five, and 54.8% after ten. Expiry would therefore take real money from people who were away. A forced refresh would bring back the upkeep that D-7 removed.

**What replaced it.** Notes never expire.

**What would reopen it.** The study records a rule of fairness for any future proposal: an expiry may bind only notes created after it is announced.

**Sources.** D-7, D-221; `docs/research/transaction-constraint-future.md` section 4.4

## SCA-23: Storing only half of each nullifier

**Status.** Deferred (2026-10-25).

**What it was.** Keep the low 128 bits of each nullifier and refuse a payment whose stored half matches an earlier one.

**Why it was considered.** It halves the nullifier set. The chance of a false refusal was derived at about 3 x 10^-27 a spend.

**Why it was not adopted.** The saving is not needed at launch. The rule must be applied by every node together, because a node truncating on its own could disagree with the others about a deliberately constructed collision. The low bits must be used, since the high bits of a field element are biased.

**What replaced it.** Whole nullifiers.

**What would reopen it.** The nullifier-storage trigger in SCA-21.

**Sources.** `docs/research/transaction-constraint-future.md` section 4.4

## SCA-24: Cryptographic accumulators for spent or unspent notes

**Status.** Rejected (2026-10-25).

**What it was.** Replace the nullifier set by a short cryptographic summary, using RSA, class groups, pairings or a hash forest such as Utreexo.

**Why it was considered.** Validator state would become almost constant.

**Why it was not adopted.** RSA and pairing versions need a trusted setup, and class groups are slow. Every holder would have to keep updating a personal witness. An accumulator of unspent notes breaks privacy, because removing an entry shows which note was spent. Variants that avoid this cost more. All would add cryptography needing review before launch.

**What replaced it.** An ordinary nullifier set.

**What would reopen it.** The study rejects these for AGC. The general nullifier-storage trigger is in SCA-21.

**Sources.** `docs/research/transaction-constraint-future.md` section 4.4

## SCA-25: Nullifiers that change each epoch, after Zcash Tachyon

**Status.** Deferred (2026-10-25).

**What it was.** A note's nullifier would differ in each epoch. Validators would keep only the recent epoch, and an untrusted service would extend each note's proof that it had not been spent earlier.

**Why it was considered.** It bounds validator state without confiscating old notes.

**Why it was not adopted.** It needs recursion in every spend, new services and guarantees about data availability, and it changes the invariant that defines the nullifier. The source was a preprint. Adopting an epoch-dependent nullifier early, without the proof across epochs, would allow a note to be spent twice.

**What replaced it.** One permanent nullifier for each note. A future pool with a different rule can be added by fork.

**What would reopen it.** Research track R-N1: the storage trigger in SCA-21 and a mature published design.

**Sources.** D-222; `docs/research/transaction-constraint-future.md` sections 4.4 and 4.5

## SCA-26: A frozen snapshot of the nullifier set for each epoch

**Status.** Retracted (2026-10-25).

**What it was.** Freeze the set each epoch. A spend of an old note would prove that it is absent from every frozen epoch since it was created.

**Why it was considered.** Validators could keep only recent nullifiers.

**Why it was not adopted.** A ten-year-old note would carry about 120 KB of proofs, roughly 18 times a normal fee. The cost rises with age, so holders would refresh notes regularly to avoid it. That recreates the upkeep removed by D-7. The author withdrew the design after an internal AI-assisted review found this.

**What replaced it.** On paper, cumulative snapshots: each freezes the whole set, so an old note carries one proof of about 1.2 KB at any age. This is research track R-N2 and is not built.

**What would reopen it.** The storage trigger in SCA-21. Known weaknesses are that lean miners cannot include old notes, and lean relays cannot check them without the attached proof.

**Sources.** D-7; `docs/research/transaction-constraint-future.md` sections 4.4 and 4.5

## SCA-27: Dividing the nullifier set among nodes

**Status.** Rejected (2026-10-25).

**What it was.** Each validating node stores only a share of the nullifiers.

**Why it was considered.** It reduces storage in proportion to the number of groups.

**Why it was not adopted.** A node must then either trust the holders of the other shares, for example through a signed statement, or require a proof with each payment, which has the cost described in SCA-21. The first weakens the rule that every node verifies every payment for itself.

**What replaced it.** Every validating node keeps the whole set.

**What would reopen it.** The record rejects it for validators and gives no trigger.

**Sources.** `docs/research/transaction-constraint-future.md` section 4.4

## SCA-28: One proof for a whole block

**Status.** Deferred (2026-10-26).

**What it was.** A block would carry one proof covering all its payments, instead of a proof for each.

**Why it was considered.** Most bytes of a payment were proof at the time. The study estimated a 94% cut in download for a node that reads only blocks.

**Why it was not adopted.** Earlier measurements put the work at about 84 CPU-seconds per inner proof, or about 29,400 cores at 350 payments a second (D-22). Payments would still circulate with their own proofs before being mined. Folding methods are cheaper but need the users' private data, which contradicts D-8.

**What replaced it.** A proof for each payment. The PLONK change of November 2026 reduced a payment by nearly nine times.

**What would reopen it.** Research track R-S5: load above about 100 million wallets making four payments a month. It would need a new proof system, a proving market and external review.

**Sources.** D-8, D-22, D-222; `docs/research/transaction-constraint-future.md` sections 5A.7 and 5A.10

## SCA-29: Checking a block's proofs together in one batch

**Status.** Deferred (2026-11-14).

**What it was.** Combine the final pairing step of all PLONK proofs in a block, so that a node performs it once.

**Why it was considered.** It would shorten block verification.

**Why it was not adopted.** The gain was estimated, not measured, at 1.5 to 2 times. A batch check that accepted something the single check refuses would split nodes using it from those that do not, so it is consensus-critical even though it changes no format.

**What replaced it.** Each proof is checked once, and a block's proofs are checked in parallel (Story 14.12). A proof verifies in about 1.9 ms.

**What would reopen it.** Measurements showing that block verification time matters, followed by a review of the combined challenge, a differential test against the single check, and a measured gain.

**Sources.** D-815, DW-857; `docs/design.md` section 9

## SCA-30: Joining from a snapshot of the state

**Status.** Deferred (2026-10-26).

**What it was.** A new node would download a recent copy of the state instead of replaying the whole chain.

**Why it was considered.** At the study's largest load, 50 million people making 30 payments a month, a year of history is 125 TB, while the snapshot grows by about 0.6 to 0.7 TB for each year of nullifiers.

**Why it was not adopted.** A snapshot identified by a published hash asks new nodes to trust the publisher. A trustless one needs the nullifier set committed in the header, together with a proof of the history. A succinct proof of the chain combined with checkpoints was also noted, as research only.

**What replaced it.** A new node syncs from peers that keep full blocks and verifies every proof.

**What would reopen it.** Research track R-S4: a joining cost above an agreed budget.

**Sources.** D-224; `docs/research/transaction-constraint-future.md` sections 5A.5, 5A.7 and 5A.10, `docs/decisions/open-questions.md`

## SCA-31: A lean node

**Status.** Deferred (2026-09-27).

**What it was.** A node that verifies everything and keeps only the nullifier set, recent roots, the edge of the note tree, the city counters and its own wallet's notes.

**Why it was considered.** It would cut permanent storage to about 40 to 64 B a payment (estimated), against an assumed 748 B for a pruned node.

**Why it was not adopted.** The mode was accepted in principle (D-31) and not built. Its cost is privacy: a wallet that lacks data for its note's path must ask another node, which learns which note is of interest. Bandwidth and verification do not change.

**What replaced it.** Pruned nodes, which discard old proofs.

**What would reopen it.** Measured state above 100 GB a year on a home node, or a test-network operator reporting that disk space is the limit (DW-858).

**Sources.** D-31, D-815, DW-858; `docs/research/transaction-constraint-future.md` section 5A.6, `docs/design.md` section 9

## SCA-32: Announcing payments before sending them

**Status.** Deferred (2026-10-26).

**What it was.** A node sends a 32 B identifier, and peers request only the payments they lack, as Bitcoin does. Erlay, which reconciles sets of identifiers, was named as a later step.

**Why it was considered.** Nodes send each payment whole to every connected peer except its source, so a node receives an estimated 6 to 11 copies. At the study's largest load, announcing would reduce 62 to 114 TB a month to about 11 TB (derived).

**Why it was not adopted.** It is a local change that needs no fork. At launch volumes repeated copies are small, and the request step adds delay.

**What replaced it.** Sending whole payments, with compact announcements for blocks.

**What would reopen it.** Research track R-S1: before a public network exceeds about 20 million wallets paying monthly. The first step is to measure the real number of copies.

**Sources.** `docs/research/transaction-constraint-future.md` sections 5A.3, 5A.7 and 5A.10, `bench/hobby_node_sizing/README.md`

## SCA-33: Reusing Tari's compact block relay

**Status.** Rejected (2026-10-20).

**What it was.** The plan assumed that Tari's compact relay, which sends a block as a list of short identifiers, could be adapted by changing the identifier.

**Why it was considered.** It was described as existing functionality, which made the task look small.

**Why it was not adopted.** Tari's messages refer to transaction kernels, and an AGC payment has no kernel. When the premise was checked in the code, AGC's own compact relay had already been written separately but was not connected to any live path, and there was no push of new blocks at all.

**What replaced it.** AGC's own compact relay, connected to the live path in Story 4.7. A block announcement carries short identifiers, and peers fetch what they lack.

**What would reopen it.** Nothing recorded.

**Sources.** D-201, D-815; `docs/design.md`, `docs/research/relay-measurements.md`

## SCA-34: Nullifiers or 6-byte values as short payment identifiers

**Status.** Superseded (2026-11-14).

**What it was.** AGC's first compact relay named each payment by its nullifier. A 6-byte short identifier, as in Bitcoin's BIP 152, was also considered.

**Why it was considered.** The nullifier is already present and unique to a spend. Six bytes is the established size.

**Why it was not adopted.** Two versions of one payment can share a nullifier and carry different proofs, so a peer holding the other version would fail to rebuild the block. At a full memory pool of about 86,000 payments, the review preferred 8 bytes to 6 to make accidental collisions rarer.

**What replaced it.** An 8-byte identifier taken from the transaction id, which covers the proof, and salted for each announcement (D-815, Story 4.7).

**What would reopen it.** Nothing recorded. This is relay policy and can change without a fork.

**Sources.** D-815, DW-711; `docs/design.md`

## SCA-35: Learning of new blocks by polling, or by a second gossip system

**Status.** Superseded (2026-10-21).

**What it was.** Nodes first discovered blocks by asking each peer for its tip every two seconds. One proposed remedy was a separate gossip channel for blocks and payments.

**Why it was considered.** Polling needs no push logic. A gossip layer was available in the inherited network code.

**Why it was not adopted.** Polling took a measured 1.31 to 2.61 s to spread a block among ten local nodes, and each payment stayed at the node where it was submitted. A second transport would have duplicated limits and defences against abuse.

**What replaced it.** Pushes over the existing sync protocol, using small additive messages (D-136, D-138, D-139). Polling remains as a fallback. A full-block push came first, and compact announcements followed.

**What would reopen it.** Nothing recorded.

**Sources.** D-136, D-138, D-139; `docs/research/relay-measurements.md`, `docs/design.md`

## SCA-36: Raising the message limit to carry very large blocks

**Status.** Not adopted (2026-11-14).

**What it was.** A block near the ceiling exceeds the network's limit for one message. One option was to raise that limit. Another was to do nothing until shortly before the main network, because such blocks need about 350 million wallets.

**Why it was considered.** Both avoid a new protocol version.

**Why it was not adopted.** A larger limit would let any peer make a node allocate that much memory for one message. Waiting was a dissent in the review; the majority preferred to test the change on the public test network.

**What replaced it.** Large blocks are synced in pieces of at most 1 MiB, with the declared total checked before allocation and one block in flight for each peer (D-815, Story 16.25).

**What would reopen it.** Nothing recorded. It is node policy, not consensus.

**Sources.** D-815, DW-553; `docs/design.md`

## SCA-37: Pruning to the 100-block root window

**Status.** Rejected (2026-10-25).

**What it was.** A pruned node would discard proofs older than the 100 blocks for which a payment may name a note-tree root.

**Why it was considered.** The root window looked like the natural point after which a proof is not needed.

**Why it was not adopted.** A node that tries a heavier branch and then refuses it must restore its old branch, which requires the proofs of every block it undid. The correct limit is therefore the rewind cap, not the root window.

**What replaced it.** Proofs are kept to the rewind floor, now 1,440 blocks, and removed below it together with the undo records (D-224, D-815).

**What would reopen it.** Nothing recorded. Anyone changing the rewind cap must keep the pruning floor tied to it.

**Sources.** D-224, D-815; `docs/design.md` section 9

## SCA-38: Other pruning policies

**Status.** Not adopted (2026-11-15).

**What it was.** Alternatives were pruning that every operator must switch on, making it the default without counting full archives, refusing to prune when archives look scarce, and Monero's scheme in which each pruned node keeps one eighth of the old proofs.

**Why it was considered.** Each balances cheap home nodes against the continued availability of full history.

**Why it was not adopted.** Opt-in pruning leaves most home users storing data they do not need. A default without a count would hide a shortage of archives. A refusal takes the choice from the operator. The one-eighth scheme needs new network messages and was dropped from the first version.

**What replaced it.** The home-node preset prunes, seed and miner presets keep everything, and a node shows how many full archives it sees (D-815, D-820, Story 16.27).

**What would reopen it.** The one-eighth scheme was left to be revisited with the later pruning work. The record gives no trigger for the others.

**Sources.** D-224, D-815, D-820; `docs/design.md` section 9

## SCA-39: Deleting old blocks altogether

**Status.** Deferred (2026-10-25).

**What it was.** After about five years, ordinary nodes would drop whole old blocks, not only their proofs.

**Why it was considered.** It limits storage further, and a node is free to do so locally.

**Why it was not adopted.** A new node could no longer check the chain from genesis unless it found an archive. It would have to trust a hash published with a release. The public audit of city income also depends on old spends remaining available somewhere. The nullifier set, tree data and counters could not be dropped in any case.

**What replaced it.** Pruning of proofs only. The public part of every payment stays.

**What would reopen it.** It would be raised with a design for joining the network from a snapshot (SCA-30), and needs the founder's decision because it changes what a new user must trust.

**Sources.** D-18, D-224; `docs/design.md` section 9

## SCA-40: Adding a second input to every payment

**Status.** Rejected (2026-11-06).

**What it was.** Replace the one-input circuit with one that always takes two notes, using a zero-value padding note when only one is needed.

**Why it was considered.** With one input, notes could divide but never merge: a holder of five notes of 100 could not pay 150. One universal circuit also hides whether one or two notes were used.

**Why it was not adopted.** Measured on the proof system of that date, it needed 10,736 gates against 7,310, and was derived to add 426 B, or 6.2%, to every payment. A padding note would also add a nullifier that is never spent. The project ranks small ordinary payments first.

**What replaced it.** Two circuits. The one-input payment remains, and a separate two-input payment is used when no single note is enough (D-234). The accepted cost is that the two are distinguishable.

**What would reopen it.** Nothing recorded.

**Sources.** D-234, DW-133; `bench/note_merge_pricing/README.md`, an internal planning record (not published)

## SCA-41: Leaving notes unable to merge

**Status.** Superseded (2026-11-06).

**What it was.** Keep the single one-input circuit and record the limitation. A variant added a circuit used only to combine two notes into one.

**Why it was considered.** It avoided a second circuit, key and review scope, and was the first recommendation in the brief.

**Why it was not adopted.** Notes can only become smaller with use. Paying from several notes needed several transactions, each publishing its own city and amount. When PLONK was chosen, a second input cost only about 42 B, which removed the size argument. A consolidation-only circuit would need an extra transaction before the actual payment.

**What replaced it.** A two-input, two-output payment that merges while paying (D-234).

**What would reopen it.** Nothing recorded. Payments from more than two notes still need more than one transaction.

**Sources.** D-57, D-234, DW-133; an internal planning record (not published), `docs/design.md` section 3.3a

## SCA-42: One payment with many recipients

**Status.** Deferred (2026-09-27).

**What it was.** A circuit with one input and many outputs, for payroll, city payouts and refunds.

**Why it was considered.** At the sizes of that date, 200 recipients would need about 37 KB in one transaction instead of about 1.4 MB in separate ones (derived).

**Why it was not adopted.** It requires a further verification key and circuit to be reviewed, and no user need had been shown. The saving was calculated for a 6,920 B payment. A payment is now about 751 B, so the benefit is smaller.

**What replaced it.** One payment for each recipient, with change returned to the sender.

**What would reopen it.** The record gives no trigger. The format allows a new kind of transaction to be added by hard fork (D-222).

**Sources.** D-36, D-222; `docs/fees.md`, `docs/decisions/open-questions.md`

## SCA-43: A monthly refresh transaction for every note

**Status.** Removed (2026-09-18).

**What it was.** In the Monero-era design each holder had to resend every output once a month, so that demurrage could be collected and its proof stay small. Yearly and ten-yearly versions were studied.

**Why it was considered.** It produced a regular flow to cities and limited the number of months a proof had to cover.

**Why it was not adopted.** At one billion wallets the refresh alone required hundreds of transactions a second, before any commerce, and charged people a fee for doing nothing. A flat rate of decay makes it unnecessary: what is owed depends only on elapsed time and can be settled at the next spend.

**What replaced it.** Flat demurrage of 0.5% a month, settled when a note is spent, with no refresh (D-7).

**What would reopen it.** Nothing. A test checks that refreshing a note can never save more than its fee.

**Sources.** D-7; `docs/design.md` section 4, `docs/mechanisms.md`, `archive/eras/monero/Block-size-constraints.md`

## L2-1: Payment channels

**Status.** Deferred (2026-09-27).

**What it was.** Two parties lock coins on chain, exchange many payments privately, and settle once.

**Why it was considered.** Everyday spending of 40 to 60 payments a month exceeds the 4 to 10 a person that the chain is designed for (D-36).

**Why it was not adopted.** The first analysis rejected channels because a channel output has one city and could not perform the monthly refresh. D-7 removed the refresh, and under flat decay a channel open for three months owes what a note would, settled at closing to the city chosen then. What remains open is how to open and close channels without exposing the parties, how to limit locking up other people's funds, and who watches while a party is offline.

**What replaced it.** Nothing yet; all payments are on chain.

**What would reopen it.** A research track, not a story (Q-C31), for everyday small payments. The record sets no numeric trigger.

**Sources.** L2-1, D-7, D-36; `archive/eras/monero/L2-layer-considerations.md` section 5.1, `docs/decisions/open-questions.md`

## L2-2: A rollup

**Status.** Deferred (2026-08-28).

**What it was.** A second layer that executes many payments and posts a compact proof of the result to AGC.

**Why it was considered.** It was judged conceptually the closest fit, since AGC's consensus already keeps state that it does not attribute to people.

**Why it was not adopted.** The Monero base had no smart contracts, so the main chain would have needed new consensus code to check a rollup. The party ordering the payments would hold power over them. The study stressed that the first layer had to be completed first.

**What replaced it.** Nothing. The second layer remains a later phase, with no design chosen.

**What would reopen it.** The study placed it after release of the completed main chain. A new assessment should use the present base, since the original costs refer to Monero.

**Sources.** L2-2; `archive/eras/monero/L2-layer-considerations.md` section 5.2, `docs/decisions/open-questions.md`

## L2-3: A federated sidechain

**Status.** Rejected (2026-08-28).

**What it was.** A separate ledger run by a fixed group that holds the locked AGC and signs withdrawals.

**Why it was considered.** It is simple and well understood, and could carry any volume.

**Why it was not adopted.** The members of the group control the funds and can refuse or steal withdrawals. The study accepted this only if the trust were stated openly, and recorded the idea mainly so that it would not be presented again as new.

**What replaced it.** Nothing.

**What would reopen it.** The record gives no trigger.

**Sources.** L2-3; `archive/eras/monero/L2-layer-considerations.md` section 5.3

## L2-4: A pool for each city that settles net to the chain

**Status.** Superseded (2026-09-18).

**What it was.** Residents of a city would transact inside a common pool, which would settle its net result on the chain once an epoch and pay demurrage to that city.

**Why it was considered.** It was the strongest candidate in the study. A thousand users would share one monthly refresh, and the pool's money would belong to one city by construction.

**Why it was not adopted.** When D-7 removed the refresh, the main saving disappeared. A second layer now gains only by batching payments. Two problems had also remained open: the operator could take the pooled money, and users of a recognisable pool would be marked as such.

**What replaced it.** Nothing. L2-7, L2-8 and L2-9 were supporting ideas for this design.

**What would reopen it.** The record gives no trigger. A later study noted that second-layer work should now start from batching payments, not from the refresh.

**Sources.** L2-4, D-7; `archive/eras/monero/L2-layer-considerations.md` section 5.4, `archive/experiments/aleo-l2-cost/README.md`

## L2-5: A forced return from the second layer

**Status.** Superseded (2026-08-28).

**What it was.** Money on a second layer would have to return to the main chain within a fixed number of epochs.

**Why it was considered.** It stopped the second layer from becoming a permanent shelter from demurrage and limited how long users had to trust an operator.

**Why it was not adopted.** The rule needed a consequence. Destroying late money punishes users for their operator's delay. The chain cannot return it automatically, because it has no keys to sign with. A rule that restricts where a coin may be spent did not exist in the Monero base.

**What replaced it.** L2-7, which used the epoch boundary as a natural deadline.

**What would reopen it.** The record gives no trigger. The aim of bounding how long users must trust an operator remains useful.

**Sources.** L2-5; `archive/eras/monero/L2-layer-considerations.md` section 5.5

## L2-6: Sending second-layer demurrage to miners

**Status.** Rejected (2026-08-28).

**What it was.** Charge demurrage on second-layer balances and pay it to miners.

**Why it was considered.** It removed any advantage of holding money on the second layer.

**Why it was not adopted.** For a pool serving one city, income would move from the city to miners as adoption grew, although funding the community is the reason residents accept demurrage. The study kept it only as a possibility for pools that serve several cities, where no single city has a claim. It had not computed the effect on the Monero-era balance of miner income.

**What replaced it.** In the study, a city pool's demurrage goes to that city. In AGC today every holder's demurrage goes to the city they choose.

**What would reopen it.** The record gives no trigger.

**Sources.** L2-6; `archive/eras/monero/L2-layer-considerations.md` section 5.6

## L2-7: Using the epoch boundary as the settlement deadline

**Status.** Superseded (2026-09-18).

**What it was.** Demurrage is charged in whole epochs. Money that enters a pool and settles before the next boundary owes nothing, so the boundary itself is a deadline that needs no new rule.

**Why it was considered.** It replaced the forced return in L2-5 without any enforcement.

**Why it was not adopted.** Boundaries are the same for everyone, so the free period depends on the date of entry. Users would learn to deposit just after a boundary, creating a visible peak each month. No solution to that pattern was found. When D-7 removed the refresh, the pool design it served was set aside.

**What replaced it.** Nothing.

**What would reopen it.** A new second-layer design. The observation that a payment settled within an epoch owes nothing still holds.

**Sources.** L2-7, D-7; `archive/eras/monero/L2-layer-considerations.md` section 5.7

## L2-8: An entry epoch for each balance in a pool

**Status.** Superseded (2026-09-18).

**What it was.** A pool would record when each member's money arrived, and divide the demurrage charged to the pool accordingly.

**Why it was considered.** The chain sees one output with one age. Dividing the charge equally would favour members who joined late.

**Why it was not adopted.** The rule was sound but incomplete. A member could check the arithmetic, yet the operator still controlled the money. Publishing the entries to allow checking would expose each member's balance and timing. The pool design was then set aside.

**What replaced it.** Nothing.

**What would reopen it.** Any future pooled or custodial design would need this rule or an equivalent. L2-9 describes checking without publication.

**Sources.** L2-8, D-7; `archive/eras/monero/L2-layer-considerations.md` section 5.8

## L2-9: A published commitment to a pool's balances

**Status.** Superseded (2026-09-18).

**What it was.** Each epoch a pool would publish one 32-byte Merkle root over its members' balances and entry epochs. Each member could check their own entry without seeing the others.

**Why it was considered.** The cost on the chain does not depend on the number of members, and the total can be compared with the pool's public reserves. It follows published work on proofs of solvency for exchanges.

**Why it was not adopted.** It was a candidate that had not been evaluated for AGC. It does not prevent an operator from taking the funds. The study found no cryptographic answer to that, only the choice of an operator whom the community already trusts. The pool design was then set aside.

**What replaced it.** Nothing.

**What would reopen it.** A future second layer with an operator.

**Sources.** L2-9, D-7; `archive/eras/monero/L2-layer-considerations.md` section 5.9
