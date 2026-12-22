# City treasuries and payouts: ideas not adopted

This file records the ideas about how a city holds value, who authorises a payout, how a worker is paid and what the social layer (aggora.org) may do, where AggoraCoin (AGC) considered them and did not adopt them, or adopted and later removed them. Many come from the Monero-era design, whose hidden batches and city tags no longer exist, so each entry says what stands today.

What stands today, defined in `docs/mechanisms.md` §5 and explained in `docs/decisions/payout-design-statement.md`:

- A city holds no coins. Its treasury is a set of public counters, and coins are created when it pays someone. A treasury never loses value with time.
- An award for a task is signed once by the single key registered for that city. Its later checkpoints are links of a hash chain fixed in advance, so they need no further signature.
- The chain never contacts the social layer, and it cannot judge whether a payment was deserved.
- A city may commit at most 10 % of its available funds in an epoch (about one month). An award expires after at most six epochs, and a signed cancellation can end it earlier.

AGC is research-grade and unaudited. Entries marked "2026-08" come from the Monero-era records of that month where the source gives no exact day.

| ID | Idea | Status | Date | Reason in one line |
|---|---|---|---|---|
| CT-1 | Charging demurrage on treasuries and paying it to residents | Rejected | 2026-08 | The chain cannot know who lives in a city |
| CT-2 | A civic pension for older members | Rejected | 2026-08-12 | Age is an identity claim, and payments per head invite recruitment schemes |
| CT-3 | A live public balance that changes with every payout | Superseded | 2026-08, reversed by D-54 on 2026-10-05 | First refused because it reveals each payment; later accepted as unavoidable |
| CT-4 | Trusting the social layer to publish city balances | Rejected | 2026-08 | The figure people need for an audit would depend on the party being audited |
| CT-5 | Paying the three oldest pending payouts first | Rejected | 2026-08 | It told observers who was in the batch |
| CT-6 | Holding back payouts until other tasks are finished | Rejected | 2026-08 | It gave verifiers a reason to approve poor work |
| CT-7 | A hard limit on one city's share of a payout batch | Rejected | 2026-08 | It slowed honest cities and barely touched an attacker |
| CT-8 | Collecting less demurrage for a city whose fund is full | Rejected | 2026-08-12 | Everyone would name that city and pay nothing |
| CT-9 | Destroying a city's excess funds | Not adopted | 2026-08 | It contradicted the rule that no coins are destroyed |
| CT-10 | Giving an idle city's excess to active cities | Rejected | 2026-08 | Value raised by one city must never become another city's money |
| CT-11 | Publishing what a city receives but not what it spends | Superseded | 2026-08 | A city cannot govern a fund whose balance it cannot see |
| CT-12 | Naming the paying city on each release, or hiding it with a proof | Not adopted | 2026-08 | Described in [privacy-and-anonymity.md](privacy-and-anonymity.md#ct-12-two-ways-to-attribute-a-payout-to-a-city) |
| CT-13 | Not collecting for a city that cannot spend yet | Rejected | 2026-08 | Naming a dead city would have been a free exemption |
| CT-14 | The claim that people would abandon small cities for active ones | Retracted | 2026-08 | It confused where money goes with where a person may work |
| CT-15 | The claim that small cities were pooled for privacy | Retracted | 2026-08 | The real reason was computing cost |
| ARCH-3 | Consensus limits on changing the city a wallet names | Rejected | 2026-08 | The chain cannot tell a payment from a transfer to oneself |
| ARCH-4 | Five ways of handling the payout key | Rejected | 2026-08 | Each gave the platform or the public a power it must not have |
| ARCH-8 | A side chain recording demurrage paid by each wallet | Rejected | 2026-08 | A wallet identifier would be the deanonymisation itself |
| ARCH-9 | Consensus checking of a wallet's demurrage history | Rejected | 2026-08 | Described in [privacy-and-anonymity.md](privacy-and-anonymity.md#arch-9-a-demurrage-history-that-consensus-verifies) |
| ARCH-10 | The wallet gives its payout address to the platform | Removed | 2026-08-10 | Privacy depended on the operator keeping a promise |
| ARCH-11 | The claim that one-time keys alone make payouts private | Retracted | 2026-08-10 | True against chain observers, not against the platform |
| SOC-1 | Rewards for completion that run through verification | Rejected | 2026-08 | A verifier waiting for payment would approve anything |
| SOC-2 | A public list of rejected membership claims, with reasons | Rejected | 2026-08 | It would publish who was refused, and where they are |
| PAY-1 | Blind-signed credentials for payouts | Superseded | 2026-08-10 to 2026-10-04 | Replaced by a simpler scheme based on city keys |
| PAY-2 | Approval on the chain by drawn members or appointed judges | Removed | 2026-08-10 to 2026-10-04 | The founder found it unnecessary, and changing judges was the largest operational risk |
| PAY-3 | Payouts mixed in batches and streamed over days | Superseded | 2026-08 to 2026-10-04 | Built for hidden payments; the present design pays by public checkpoints |
| PAY-4 | Merging the funds of small cities with their neighbours | Superseded | 2026-08-12 | Each city's value must stay its own |
| PAY-5 | The chain asking the social layer whether to pay | Rejected | 2026-10-04 | Nodes that receive different answers would build different chains |
| PAY-6 | Proving a checkpoint by sending a key, or part of one | Rejected | 2026-10-04 | A key that is sent is no longer secret, and a partial key can be guessed |
| PAY-7 | A city signature for every checkpoint | Rejected | 2026-10-04 | If the city's site is seized, workers could not be paid for work in progress |
| PAY-8 | Other ways to bind the person who is paid | Rejected | 2026-10-19 | They cost more, or did not stop a miner who reads a waiting claim |
| PAY-9 | One shared signing key for all cities | Rejected | 2026-10-04 | One theft would reach every treasury |
| PAY-10 | Several signers for each city's key | Deferred | 2026-10-04 | Not needed for the first version; hardware custody was chosen instead |
| PAY-11 | Other rules for replacing a city's key | Rejected | 2026-11-13 and 2026-11-14 | Slower recovery, or exceptions that cannot be checked |
| PAY-12 | The lowest bid wins automatically | Rejected | 2026-10-04 | Anyone could win every task for almost nothing and never do the work |
| PAY-13 | A deposit, long membership or a task limit as conditions for bidding | Rejected | 2026-10-04 | A deposit shuts out people who have no money yet |
| PAY-14 | A minimum monthly allowance under the commitment cap | Removed | 2026-10-04 to 2026-10-22 | The founder chose one plain rule |
| PAY-15 | Saving up unused monthly allowance | Rejected | 2026-10-04 | It would enlarge the biggest possible theft as much as the biggest task |
| PAY-16 | Setting money aside only when it is claimed or paid | Superseded | 2026-10-04 to 2026-10-08 | Two awards could otherwise count on the same money |
| PAY-17 | Taking back or cancelling payments off the chain | Rejected | 2026-10-04 | An off-chain decision cannot free reserved money, and clawback is a power to seize |
| PAY-18 | Paying each stage as a separate fixed amount | Superseded | 2026-09 | Adding rounded parts loses value, and each stage would need its own replay protection |
| PAY-19 | Other ways to pay the fee of a city's transactions | Rejected | 2026-10-18 | The miner had no reason to include an award, or the worker or signer had to pay |
| PAY-20 | A scheduled sweep to expire old awards | Rejected | 2026-10-18 | It would make every node do work that no user caused |
| PAY-21 | Looser limits on awards | Rejected | 2026-10-18 | Stored state could have grown to many gigabytes |
| PAY-22 | Treasuries that lose value with time | Rejected | 2026-10-04 | A city holds no coins, so there is nothing to charge |
| PAY-23 | Removing a city only if it has spent nothing for a whole term | Superseded | 2026-10-22 | Replaced by a decision with a public reason |
| PAY-24 | A separate social-layer address for each city | Deferred | 2026-10-04 | Three problems are unsolved, and it was postponed until after launch |
| PAY-25 | One fixed city per wallet, or a choice at every spend | Rejected | 2026-10-04 | One forces extra wallets, the other makes every payment a decision |
| PAY-26 | Forbidding holders from naming a city they control | Rejected | 2026-10 | The chain does not know who controls a city |


Related files: [economy-and-issuance.md](economy-and-issuance.md) and [foundation-and-elements.md](foundation-and-elements.md).

## CT-1: Charging demurrage on treasuries and paying it to residents

**Status.** Rejected, 2026-08.

**What it was.** Let a treasury lose value like any other holding and pay the loss to the city's residents.

**Why it was considered.** It would have applied the holding cost to the largest pools of value and kept idle funds moving.

**Why it was not adopted.** Two independent failures. Paying residents means listing them, and the chain has no identities; the city a wallet names is a free choice that nobody verifies. Even with a list, wallets cost nothing, so one person could hold a thousand and collect a thousand shares, and everyone would name the richest city.

**What replaced it.** Treasuries are exempt. The accepted cost is that an inactive city accumulates value it does not use.

**What would reopen it.** A trustworthy count of residents, which the design excludes. D-45 has since fixed that treasuries never decay.

**Sources.** CT-1, D-45; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/city-treasury.md` §6.1.

## CT-2: A civic pension for older members

**Status.** Rejected, 2026-08-12.

**What it was.** Pay a city's older members from its demurrage, using the wallet's own record of demurrage paid as proof of lifetime contribution.

**Why it was considered.** It is close to what people expect a community fund to do, and the record says it is almost certain to be proposed again.

**Why it was not adopted.** Three independent obstacles. The wallet's record is produced by software its user controls, so it can be forged, and letting the chain verify it would expose holdings. Age has to be proved with documents, which is an identity layer. Payments per head are forbidden, because they turn membership into a recruitment scheme. Solving the first would not help with the other two.

**What replaced it.** Support for older people can be paid as work, through ordinary tasks the city approves.

**What would reopen it.** The record says not to spend effort on better proof of contribution, because that was never the binding obstacle.

**Sources.** CT-2; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/city-treasury.md` §6.1.1, `archive/eras/monero/Social_layer_Aggora_Requirements.md` N-6.

## CT-3: A live public balance that changes with every payout

**Status.** Rejected in the Monero era; superseded by D-54 on 2026-10-05, which accepts public outflow.

**What it was.** Publish a city's balance after every payment.

**Why it was considered.** Residents can then follow the fund as it is spent.

**Why it was not adopted.** Subtracting one reading from the next gives the amount of each payment. The Monero-era design therefore updated its counters only once per window.

**What replaced it.** The live design does what this entry refused. Awards and releases are public, so a city's outflow and each amount paid can be read. D-54 amended the privacy invariant to say that outflow is public by necessity and that the requirement lies on the recipient's side. The newer decision wins.

**What would reopen it.** Already reversed.

**Sources.** CT-3, D-54; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/city-treasury.md` §4, `docs/design.md` §10.

## CT-4: Trusting the social layer to publish city balances

**Status.** Rejected, 2026-08.

**What it was.** Let aggora.org publish each city's balance instead of deriving it from the chain.

**Why it was considered.** It needs no on-chain disclosure at all.

**Why it was not adopted.** It makes the one number residents need for checking the platform depend on the platform. It also fails whenever the platform is seized or offline, a case the design plans for.

**What replaced it.** Balances are derived from public counters that every node holds, so anyone can recompute them.

**What would reopen it.** The record names no trigger.

**Sources.** CT-4; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/city-treasury.md` §4.

## CT-5: Paying the three oldest pending payouts first

**Status.** Rejected, 2026-08.

**What it was.** The Monero-era design released payouts in mixed batches of at least seven. This rule would have put the three oldest in every batch and drawn the rest at random.

**Why it was considered.** It bounds how long anyone waits, without relying on a timeout.

**Why it was not adopted.** Approval times were public, so anyone could work out the three oldest. That removed the uncertainty about membership for three of seven entries, and it told an attacker when a given person would be paid.

**What replaced it.** A random draw weighted by age, with a timeout. Batching itself was later dropped (PAY-3), so the question no longer arises.

**What would reopen it.** Only a return to batched payouts.

**Sources.** CT-5; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/city-treasury.md` §5.6.

## CT-6: Holding back payouts until other tasks are finished

**Status.** Rejected, 2026-08.

**What it was.** Release payments only when a number of tasks had been approved, so that finished workers would press others to finish.

**Why it was considered.** To encourage completion.

**Why it was not adopted.** Tasks were approved by five of eight drawn members. A verifier waiting for their own payment would gain from every approval, including careless ones. A worker also has no means to make a stranger finish, others could hold payments hostage at no cost, and the first to finish would wait longest.

**What replaced it.** The rule that batching may serve privacy only, never behaviour. Today each award is independent and pays on its own checkpoints.

**What would reopen it.** The record says any completion incentive belongs in reputation or bidding eligibility on the social layer, never in approval. See SOC-1.

**Sources.** CT-6; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/city-treasury.md` §5.6.4.

## CT-7: A hard limit on one city's share of a payout batch

**Status.** Rejected, 2026-08.

**What it was.** No city could fill more than about 20 % of a payout batch.

**Why it was considered.** To stop one city's payouts, or an attacker's, from dominating a batch and weakening its privacy.

**Why it was not adopted.** In the smallest batch, seven payouts, 20 % means one per city, so a normal batch needed seven different cities at once. Honest payouts cluster in active cities, while an attacker can spread across the roster for free, so the limit fell on the wrong side. A city with 20 pending payouts would have kept its last recipient waiting about 100 days (computed).

**What replaced it.** A soft preference for diversity in the random draw, which never blocked a release. Batching has since been dropped (PAY-3).

**What would reopen it.** Only a return to batched payouts.

**Sources.** CT-7; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/city-treasury.md` §5.6.5a.

## CT-8: Collecting less demurrage for a city whose fund is full

**Status.** Rejected, 2026-08-12.

**What it was.** When a treasury exceeded a cap, stop collecting demurrage on coins that named it.

**Why it was considered.** The value never leaves the holders, so nothing has to be moved, burned or given to someone else.

**Why it was not adopted.** The city a wallet names is unverified and can be changed at any time. If a full city collects nothing, every holder names it, and demurrage ends for everybody.

**What replaced it.** Collection at one rate for every coin, whatever city it names. The entry leaves a general test: ask what a user gains by silently changing one setting.

**What would reopen it.** The record names no trigger. Verifying residence, the missing condition, is excluded by design.

**Sources.** CT-8, CT-13; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/city-treasury.md` §6.4.

## CT-9: Destroying a city's excess funds

**Status.** Not adopted, 2026-08.

**What it was.** Burn whatever a treasury held above a cap.

**Why it was considered.** Burning gives no city another city's money, so it keeps the boundary between cities.

**Why it was not adopted.** The design promised that demurrage redirects value and never destroys it. Burning would have needed its own decision, and none was sought because another destination, miners, was found (FDN-1).

**What replaced it.** First the drain to miners, later removed. Since D-45 there is no cap on a treasury and nothing to dispose of. An unspent yearly entitlement has not been minted, so it adds no coins.

**What would reopen it.** The record names no trigger.

**Sources.** CT-9, D-13, D-45; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/city-treasury.md` §6.4.

## CT-10: Giving an idle city's excess to active cities

**Status.** Rejected, 2026-08.

**What it was.** Move the unused funds of a stagnant city into the treasuries of active ones.

**Why it was considered.** It is the obvious way to put idle public money to work.

**Why it was not adopted.** It breaks a founding rule of the treasury design outright, and it would introduce ranking between cities: some would gain from the failure of others.

**What replaced it.** Funds stay with the city they belong to and wait. The one later exception is that a city removed by a Foundation term decision loses its unminted entitlement, which goes to nobody.

**What would reopen it.** The record rejects it outright, however it might be implemented.

**Sources.** CT-10, AIR-4, D-45, D-208; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/city-treasury.md` §0 and §6.4.

## CT-11: Publishing what a city receives but not what it spends

**Status.** Superseded; the record says the decision was reversed the same day it was made, without giving the date.

**What it was.** Show only the total a city had received, and keep its spending hidden.

**Why it was considered.** It hid payouts completely.

**Why it was not adopted.** What remained in the fund could be known only from the social layer's records, so a figure needed for governance depended on the platform. If the platform disappeared, the city lost its balance altogether. Hiding outflow also required an unsolved proof that a payment did not exceed a hidden balance.

**What replaced it.** Both counters public, compared as plain integers. This is still how a city's funds are checked.

**What would reopen it.** The record names no trigger. The privacy cost of the reversal is recorded as real.

**Sources.** CT-11, D-54; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/city-treasury.md` §4.6.

## CT-13: Not collecting for a city that cannot spend yet

**Status.** Rejected, 2026-08.

**What it was.** Collect no demurrage for a city whose spending counter had never moved.

**Why it was considered.** It seemed kinder than taking residents' value into a fund that nobody could use, and the test needed only public data.

**Why it was not adopted.** It fails for the same reason as CT-8. Any holder could name a permanently inactive city, unseen and at no cost, and never pay. The rule that every holder contributes would have collapsed. It was rejected on the day it was proposed.

**What replaced it.** Every city receives what is directed to it, and its balance waits until the city can spend.

**What would reopen it.** The record names no trigger.

**Sources.** CT-13, CT-8; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/city-treasury.md` §6.5.

## CT-14: The claim that people would abandon small cities for active ones

**Status.** Retracted, 2026-08.

**What it was.** An analysis claimed that naming an active city was always better than naming one's own inactive city, so small cities would be drained of support.

**Why it was considered.** It was offered as an objection to the design.

**Why it was not adopted.** It was wrong. The city a wallet names decides only where its demurrage goes. The right to do paid work comes from membership in a city's community on the social layer, and the two are not linked. The cost is the same 5.84 % a year either way, so naming a distant city gives money away for nothing.

**What replaced it.** The conclusion that naming one's own city is the sensible choice, even while its fund is still waiting.

**What would reopen it.** Nothing. It is kept because the mistake is easy to repeat.

**Sources.** CT-14; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/city-treasury.md` §6.5.2.

## CT-15: The claim that small cities were pooled for privacy

**Status.** Retracted, 2026-08.

**What it was.** An earlier text said that cities below a population threshold were merged with others to protect their residents.

**Why it was considered.** It explained a rule already present in the prototype.

**Why it was not adopted.** The threshold existed because the privacy method of the time touched every treasury at each deposit, at a cost growing with the square of their number. Reducing about 15,000 treasuries to about 4,400 cut the work roughly 12 times. Small cities were pooled because they had no treasury to be credited to. The mistaken explanation had led to four expensive proposals for a problem that was not there.

**What replaced it.** Every roster city has its own counters. See PAY-4, and BSC-3 in [economy-and-issuance.md](economy-and-issuance.md).

**What would reopen it.** Nothing. It is a correction, not a proposal.

**Sources.** CT-15, BSC-3; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/city-treasury.md` §2.1.

## ARCH-3: Consensus limits on changing the city a wallet names

**Status.** Rejected, 2026-08.

**What it was.** Require each new coin to carry the same city as the coin it came from, except at allowed intervals, so that a wallet could change its city only every six months.

**Why it was considered.** Wallet software already applied a six-month interval; this would have enforced it.

**Why it was not adopted.** Paying someone in another city legitimately creates a coin tagged with their city, so the rule would have rejected every such payment. An exception for payments is impossible, because payments and self-transfers look the same. In general, any rule about how one wallet's city changes over time requires linking that wallet's coins.

**What replaced it.** No consensus rule. The wallet holds a default city that can be changed for each spend (D-49).

**What would reopen it.** The record names no trigger.

**Sources.** ARCH-3, D-49; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/architecture.md` §6.1.

## ARCH-4: Five ways of handling the payout key

**Status.** Rejected, 2026-08.

**What it was.** Hand the payout address to the platform; let the platform generate the key pair; publish the private key on the chain to prove ownership; let nodes ask the platform who is entitled; register the worker's key at the moment a task is allotted.

**Why it was considered.** They were steps in the search for a way to pay a pseudonymous worker without exposing them.

**Why it was not adopted.** In order: the platform learns where each person's money goes; it could spend every payout; a published private key can be used by anyone; nodes that receive different answers would split the chain; and a registration coinciding with a public allotment links the two.

**What replaced it.** Blind-signed credentials (PAY-1), themselves later replaced. In the current design the worker signs with a key and never sends it, and nodes check only data already in the block. The city does generate the award's hash chain, and that trust is stated openly.

**What would reopen it.** The record names no trigger.

**Sources.** ARCH-4, D-44, D-132; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/architecture.md` §7.3.

## ARCH-8: A side chain recording demurrage paid by each wallet

**Status.** Rejected, 2026-08.

**What it was.** Send every demurrage payment to a second chain together with an identifier of the wallet that paid it.

**Why it was considered.** It promised an auditable record without changing AGC's own rules.

**Why it was not adopted.** AGC has no wallet identifier, and creating one would link all of a wallet's transactions. Demurrage also reveals wealth directly: at 0.5 % a month, a holding is 200 times one month's charge. If the records could be read they would expose people, if not they would prove nothing, and if only a few could read them they would be a surveillance system. Making it voluntary would mark those who declined.

**What replaced it.** A record kept only in the user's own wallet. Cities are audited through public totals.

**What would reopen it.** The general test: a proposal that needs a lasting wallet identifier, or a third party to check a per-wallet figure, fails wherever the data is kept.

**Sources.** ARCH-8; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/architecture.md` §3.4.

## ARCH-10: The wallet gives its payout address to the platform

**Status.** Removed, 2026-08-10.

**What it was.** The worker's wallet created a one-time address and passed it to aggora.org, which promised never to store it with the worker's name.

**Why it was considered.** It was simple and needed no new cryptography.

**Why it was not adopted.** The platform received, from a signed-in user, the exact address of that person's money. A compromised or compelled operator could record every pair without anyone noticing. Publishing the platform's source would not help, because readers cannot check what a server really runs, and more servers would mean more places to record it.

**What replaced it.** Blind-signed credentials (PAY-1), then the present scheme, in which the payee is named to the chain by the wallet's first claim and not to the platform.

**What would reopen it.** The record names no trigger.

**Sources.** ARCH-10, ARCH-4; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/architecture.md` §7.3.

## ARCH-11: The claim that one-time keys alone make payouts private

**Status.** Retracted when ARCH-10 was replaced; the record gives no separate date for this entry.

**What it was.** The original text argued that ordinary one-time keys were enough, because the recipient's address is fresh and never linked to a pseudonym.

**Why it was considered.** It justified leaving out a more complex credential scheme.

**Why it was not adopted.** The argument considered only people reading the chain. The platform received the key directly from a signed-in person, so for the platform "never linked" was a promise and not a property. The text had named the condition under which it should be reconsidered, and a later rule about verifiers' conflicts of interest met it.

**What replaced it.** See ARCH-10.

**What would reopen it.** Nothing. It is a correction. Its use today is as a reminder to name the observer when claiming privacy.

**Sources.** ARCH-11, ARCH-10; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/architecture.md` §7.4.

## SOC-1: Rewards for completion that run through verification

**Status.** Rejected, 2026-08.

**What it was.** On the social layer, make a person's payment depend on other people's tasks being completed.

**Why it was considered.** To encourage groups to finish what they start.

**Why it was not adopted.** It gives verifiers a financial reason to pass poor work. It is the same objection as CT-6, written as a requirement on aggora.org.

**What replaced it.** Incentives act through reputation: a member's ratio of tasks finished to tasks taken decides whether they may take more (D-46). The same rule treats people who obstruct tasks as a matter for governance and not for cryptography.

**What would reopen it.** The record names no trigger. Any new incentive should cost standing, and never affect an approval.

**Sources.** SOC-1, CT-6, D-46; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/Social_layer_Aggora_Requirements.md` §3.3.

## SOC-2: A public list of rejected membership claims, with reasons

**Status.** Rejected, 2026-08.

**What it was.** Publish who claimed to belong to a city, who was refused and why.

**Why it was considered.** To make decisions about membership open to review.

**Why it was not adopted.** Such a list is a public statement about where people are and about who was turned away. In some places that is dangerous for them.

**What replaced it.** The social layer may publish a count of refusals, or nothing at all.

**What would reopen it.** The record names no trigger.

**Sources.** SOC-2; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/Social_layer_Aggora_Requirements.md` §6.4.

## PAY-1: Blind-signed credentials for payouts

**Status.** Superseded, 2026-08-10 to 2026-10-04.

**What it was.** Workers registered hidden commitments in advance. On approval, the social layer signed one of them without seeing it, and the wallet later used the signature to claim payment on the chain.

**Why it was considered.** The platform could authorise a payout without learning which address received it.

**Why it was not adopted.** It was not shown to be wrong. The move away from the Monero base postponed the blind signature, and the payout was then rebuilt on the founder's own proposal, which needs no credential scheme.

**What replaced it.** An award signed by the city's key, a hash chain for its checkpoints, and a payee bound by a signature at the first claim (D-45, D-47, D-132). Release amounts and the paying city are public.

**What would reopen it.** The record names no trigger. A proposal would have to show what it hides that the present scheme does not, and what it costs in transaction size.

**Sources.** ARCH-4, D-45, D-132; `archive/eras/monero/architecture.md` §7.3, `archive/eras/aleo/reset-2026-09-17.md`.

## PAY-2: Approval on the chain by drawn members or appointed judges

**Status.** Removed, 2026-08-10 to 2026-10-04.

**What it was.** First, five of eight drawn community members approved each task. Later drafts registered a set of judge keys for each city on the chain and required several of them to sign, either a standing panel or one drawn by lot.

**Why it was considered.** Whoever authorises payment can pay themselves, so authority should be divided.

**Why it was not adopted.** The founder ruled that judge keys had never been part of the proposal and made it needlessly complex. The drafts had no good answer for replacing lost or changed judges across 34,100 cities, which the project's own list called the largest operational risk of that phase. A draw by lot would also have needed safe randomness.

**What replaced it.** One key per city, with the damage bounded by the 10 % monthly cap. People still check work on the social layer, but the chain does not see them.

**What would reopen it.** The record notes threshold signing for city keys as a later possibility (PAY-10).

**Sources.** D-44, D-45; `archive/eras/monero/architecture.md` §7.1, `archive/eras/aleo/phase-1.md` §6.8, `docs/decisions/payout-design-statement.md`, `docs/decisions/open-questions.md` Q-C10.

## PAY-3: Payouts mixed in batches and streamed over days

**Status.** Superseded, 2026-08 to 2026-10-04.

**What it was.** Pending payouts from all cities entered a pool. Batches of at least seven were released together, after at most 1,800 blocks (2.5 days), and each payout then streamed over 3,240 blocks (4.5 days). Counters were published only after enough activity.

**Why it was considered.** To hide which approval led to which payment, within seven days at most.

**Why it was not adopted.** The record gives no reason specific to batching. The mechanism belonged to the Monero-era privacy model and was not carried into the design of October 2026. Debiting a treasury at approval was refused within the old design, because it would have marked each payout.

**What replaced it.** Each award is public and pays at its own checkpoints, 33, 66 and 100 % in the founder's example. The recipient uses a fresh key for each award.

**What would reopen it.** The record names no trigger.

**Sources.** CT-5, CT-7, CT-12, D-45, D-54; `archive/eras/monero/architecture.md` §7.5 and §7.6, `archive/eras/monero/city-treasury.md` §5.

## PAY-4: Merging the funds of small cities with their neighbours

**Status.** Superseded, 2026-08-12.

**What it was.** Cities too small for their own treasury were credited to a shared or neighbouring one.

**Why it was considered.** The prototype kept treasuries only for larger cities, so the value from small ones had to go somewhere.

**Why it was not adopted.** It gave one community's money to another, which the treasury rules forbid, and it hid the smallest places from their own residents. The supposed privacy benefit was a misunderstanding (CT-15).

**What replaced it.** Every roster city has its own counters. A place that is not on the roster has none, and its residents name a roster city.

**What would reopen it.** The record names no trigger.

**Sources.** CT-15, CT-10; `archive/eras/monero/city-treasury.md` §2.1.

## PAY-5: The chain asking the social layer whether to pay

**Status.** Rejected, 2026-10-04.

**What it was.** On a claim, nodes would contact the city's web address, send the worker's key and release the money if the reply was positive. An oracle or bridge is the same idea in another form.

**Why it was considered.** It keeps the decision where the work is judged, and needs little on the chain.

**Why it was not adopted.** Three reasons, each sufficient. Validity would depend on a network reply, so nodes could disagree. Every node would call up to 34,100 sites, a cost that strangers could raise and that reveals node addresses. And the platform would become the payer, able to pay itself.

**What replaced it.** The wallet carries signed statements, and each node checks them alone. The chain contacts aggora.org zero times.

**What would reopen it.** The record names no trigger.

**Sources.** D-8, D-44, D-45; `docs/design.md` §6.1, `docs/decisions/payout-design-statement.md`, `docs/decisions/decision-record.md`.

## PAY-6: Proving a checkpoint by sending a key, or part of one

**Status.** Rejected, 2026-10-04.

**What it was.** The worker would send the private work key to the site as proof. In a variant, the site would release a growing part of one key as the work advanced, for example 66 % at the second checkpoint.

**Why it was considered.** Both describe staged payment in an easy way: more of the key means more of the money.

**Why it was not adopted.** Whoever receives a private key can do everything its owner can, as can anyone who reads their logs or backups. With 66 % of a 256-bit key revealed, only 88 bits remain to be guessed.

**What replaced it.** The worker signs and keeps the key. Each checkpoint reveals a complete new link of a hash chain, checked with one hash.

**What would reopen it.** Nothing recorded.

**Sources.** D-44, D-45; `docs/decisions/payout-design-statement.md`, `docs/decisions/decision-record.md`.

## PAY-7: A city signature for every checkpoint

**Status.** Rejected, 2026-10-04.

**What it was.** Instead of preparing all checkpoints in advance, the city would sign a new statement each time one was reached.

**Why it was considered.** The number and size of the stages could then change during the work.

**Why it was not adopted.** The city's key would be needed again and again, so it could not stay offline. If the social layer were seized halfway through a task, the remaining stages could never be paid.

**What replaced it.** A hash chain fixed when the award is signed. The accepted cost is that the number of checkpoints cannot change; a task that must change is cancelled and awarded again. The city must also keep the chain's secret safe until the task ends.

**What would reopen it.** The record names no trigger.

**Sources.** D-47; `docs/decisions/payout-design-statement.md` §2.4a, `docs/decisions/decision-record.md`.

## PAY-8: Other ways to bind the person who is paid

**Status.** Rejected, 2026-10-19.

**What it was.** Four alternatives for tying an award to its worker: name the recipient when the award is made; commit first and reveal later; have the city countersign a hidden payee; or keep waiting claims in a private pool.

**Why it was considered.** The first claim design let anyone who saw a waiting claim put their own address in it.

**Why it was not adopted.** Naming the recipient ends the bearer property, and a lost wallet leaves the award stuck until it is cancelled. Commit and reveal needs two steps in two blocks and allowed interference paid for by the city. A countersignature needs the city's offline key at every handover. A private pool does not stop the miner.

**What replaced it.** The award commits to a public key, and the first claim is signed by the matching private key, which is not sent. The extra cost was estimated at 64 bytes and one signature check. It does not protect against whoever generated the key, which is stated as the trust root.

**What would reopen it.** The record names no trigger.

**Sources.** D-132; `docs/mechanisms.md` §5, `docs/decisions/open-questions.md` Q-C13.

## PAY-9: One shared signing key for all cities

**Status.** Rejected, 2026-10-04.

**What it was.** Let aggora.org sign awards for every city with a single key.

**Why it was considered.** It is far easier to generate, store and back up than tens of thousands of keys.

**Why it was not adopted.** Its loss would stop every city, and its theft would reach every treasury at once. The chain sees no difference in cost between one key and many.

**What replaced it.** One distinct key for each city, 28,414 in total. To be exact about today's position, the project itself will generate and hold these keys until each city takes over its own.

**What would reopen it.** The record names no trigger.

**Sources.** D-45, D-812; `docs/authority-keys.md`, `docs/decisions/decision-record.md`.

## PAY-10: Several signers for each city's key

**Status.** Deferred, 2026-10-04.

**What it was.** Split each city's signing authority among several people, by threshold signing or a second required signature.

**Why it was considered.** One key per city means one theft or one dishonest holder can award that city's money.

**Why it was not adopted.** The record describes threshold signing for cities as "later, if ever", and prefers a hardware token that is never kept on the web server. When replacement of keys was designed, a juror's signature at every stage was set aside because it would undo the offline key and the prepared hash chain.

**What replaced it.** One key per city, a 10 % monthly cap on commitments, public awards, and a way to replace a key (PAY-11).

**What would reopen it.** One form is recorded as a later option for when cities hold their own keys: a second signature from the social layer at the time of the award only.

**Sources.** D-45, D-812; `docs/decisions/payout-design-statement.md`, `docs/authority-keys.md`, `docs/decisions/decision-record.md`.

## PAY-11: Other rules for replacing a city's key

**Status.** Rejected, 2026-11-13 and 2026-11-14.

**What it was.** Variants of the key-replacement rule: a delay of six epochs instead of three; a limit on the number of replacements in an epoch; an emergency exception to that limit; and stopping only new awards while a replacement is pending.

**Why it was considered.** A replacement is a strong power, so slowing or limiting it looked prudent.

**Why it was not adopted.** Six epochs was the first ruling, shortened to three by the founder the next day. A limit would slow recovery after a theft affecting many cities, and no emergency exception could be defined in a way nodes can check. Stopping only new awards would let a thief's existing awards keep paying for three months.

**What replaced it.** A replacement signed by two different keys, effective after three epochs. The city's awards are frozen from the seal, and open ones end at the switch. One internal AI-assisted reviewer dissented on the freeze, because honest workers wait too.

**What would reopen it.** The record names no trigger.

**Sources.** D-810, D-812, D-814; `docs/mechanisms.md` §5, `docs/authority-keys.md`, `docs/decisions/decision-record.md`.

## PAY-12: The lowest bid wins automatically

**Status.** Rejected, 2026-10-04.

**What it was.** Tasks would be offered to bidders and awarded to the lowest bid by rule.

**Why it was considered.** It is simple and mechanical, and it saves the city money.

**Why it was not adopted.** Someone bidding 1 AGC on everything would win everything, and each task would stay blocked until its award expired. The harm is to the city's ability to get work done more than to its funds, since an award sets aside only the bid amount.

**What replaced it.** The city chooses among bids, and members with too many unfinished tasks may not take more. Both rules belong to the social layer; the chain never sees a bid. The city can also cancel an award.

**What would reopen it.** The record names no trigger. It accepts that reputation makes abuse expensive and does not make it impossible.

**Sources.** D-45, D-46; `docs/decisions/open-questions.md` Q-C34, `docs/decisions/decision-record.md`.

## PAY-13: A deposit, long membership or a task limit as conditions for bidding

**Status.** Rejected, 2026-10-04.

**What it was.** Require a bidder to stake AGC, to have been a member for some time, or to hold only a limited number of open tasks.

**Why it was considered.** Each makes it harder to win tasks without meaning to do them.

**Why it was not adopted.** A worker would need AGC before earning any, although a city treasury exists for exactly those people. A membership period leaves a new city without eligible bidders on its first day. A task limit repeats what a person choosing among bids already does. One internal AI-assisted reviewer dissented on the stake, noting that it is the only measure that costs an abuser money.

**What replaced it.** The completion ratio and the city's own choice (PAY-12).

**What would reopen it.** The record names no trigger.

**Sources.** D-46; `docs/decisions/decision-record.md`.

## PAY-14: A minimum monthly allowance under the commitment cap

**Status.** Removed, 2026-10-04 to 2026-10-22.

**What it was.** A city could commit the larger of 10 % of its available funds or one twelfth of its yearly deposit.

**Why it was considered.** A young city has little saved, so 10 % is small. The minimum let it start useful tasks in its first months.

**Why it was not adopted.** It mattered only in months 1 to 10, because from then on 10 % of the savings is larger (derived). The founder removed it to keep the rule simple.

**What replaced it.** A plain 10 % of available funds in every epoch, with no minimum. The accepted cost is small early awards: a city of the smallest zone, unaffected by country adjustments, has a cap of 33.33 AGC at its first epoch, and one of the largest zone 500.

**What would reopen it.** The founder called the 10 % rule final. After genesis a change is a hard fork.

**Sources.** D-45, D-205, D-209; `docs/mechanisms.md` §2, `docs/decisions/decision-record.md`.

## PAY-15: Saving up unused monthly allowance

**Status.** Rejected, 2026-10-04.

**What it was.** Let a city that committed less than its cap in one month carry the remainder forward.

**Why it was considered.** The cap is also a limit on the size of a task. A city with 27,000 AGC available can start one of at most 2,700.

**Why it was not adopted.** Carrying the allowance forward raises the largest task and the largest loss from a stolen key by the same factor. The cap exists for the second.

**What replaced it.** A cap measured afresh at each epoch boundary. Large projects must be split. A second cap on releases was also refused: exposure is already limited at commitment, and it would only delay honest workers.

**What would reopen it.** The record names no trigger.

**Sources.** D-45; `docs/decisions/payout-design-statement.md`, `docs/decisions/decision-record.md`.

## PAY-16: Setting money aside only when it is claimed or paid

**Status.** Superseded, 2026-10-04 to 2026-10-08.

**What it was.** Possible moments for reserving an award's total: when work is released, when the worker first claims, or when the award is registered.

**Why it was considered.** Reserving late keeps a city's funds free for longer.

**Why it was not adopted.** With no reservation until release, a city could promise the same funds twice and a finished worker might not be paid. The decision of 2026-10-04 said the total is reserved at the first claim. A later correction (D-62) established that the implemented rule reserves it at registration.

**What replaced it.** `docs/mechanisms.md` §5 now states that funds are reserved at registration, under the monthly cap. The newer text wins over D-45's wording. Whatever is unpaid returns to the city on cancellation or expiry.

**What would reopen it.** The record names no trigger.

**Sources.** D-44, D-45, D-62; `docs/mechanisms.md` §5, `docs/design.md`, `docs/decisions/open-questions.md` Q-C11.

## PAY-17: Taking back or cancelling payments off the chain

**Status.** Rejected, 2026-10-04.

**What it was.** Two ideas: handle a failed task entirely on the social layer, or let a city lower the recorded progress and recover money already paid.

**Why it was considered.** Work is sometimes approved and then found wanting.

**Why it was not adopted.** Once an award's total is reserved on the chain, only the chain can release it; without that, the money would wait for the award to expire. Reducing progress would allow a city to take money from a worker who had been paid.

**What replaced it.** A cancellation signed by the city's key releases the unpaid part and pays nobody. Progress never goes backwards, and money already paid stays paid.

**What would reopen it.** The record names no trigger.

**Sources.** D-46, D-52; `docs/mechanisms.md` §5, `docs/decisions/open-questions.md` Q-C12.

## PAY-18: Paying each stage as a separate fixed amount

**Status.** Superseded, 2026-09.

**What it was.** Give every stage its own payment and a single-use code, so that the parts add up to the award.

**Why it was considered.** It is the direct way to describe payment in instalments.

**Why it was not adopted.** Rounding each part separately can lose a base unit per stage, and a system of codes needs a stored list of used ones.

**What replaced it.** Each stage states total progress, and the chain pays `total x progress / 10000 - already paid`. Progress must rise, so presenting an old stage again pays nothing, and the last stage pays exactly the remainder.

**What would reopen it.** Nothing recorded.

**Sources.** D-52; `archive/eras/aleo/phase-1.md` §6.5, `docs/mechanisms.md` §5.

## PAY-19: Other ways to pay the fee of a city's transactions

**Status.** Rejected, 2026-10-18.

**What it was.** Four options for the fee on awards, stages and cancellations: (A) the worker pays when money is released; (B) whoever submits it pays from their own coins; (C) the city's treasury pays; (D) no fee, only limits.

**Why it was considered.** These items take space in blocks, and every cost must be paid in AGC.

**Why it was not adopted.** Under A a miner earns nothing for including an award that may never pay. Under B a signer needs a funded wallet and a full payment proof, 6,920 bytes at that time, to carry a few hundred bytes. D ignores the rule that every cost is paid.

**What replaced it.** Option C, at the ordinary price per byte. The worker never pays to be paid. An award's fee counts against the monthly cap; fees for claims, releases and, since Story 17.14, cancellations do not.

**What would reopen it.** The record names no trigger.

**Sources.** D-128, D-205, D-829; `docs/mechanisms.md` §5, `docs/decisions/decision-record.md`.

## PAY-20: A scheduled sweep to expire old awards

**Status.** Rejected, 2026-10-18.

**What it was.** At fixed times, scan all awards and close the expired ones.

**Why it was considered.** Money reserved for abandoned work should return to its city, and old records should be deleted.

**Why it was not adopted.** A sweep is recurring work that grows with the number of stored awards, which the design avoids everywhere it can.

**What replaced it.** Expired awards simply cannot be claimed. Their records are cleaned up when a block next touches that city, at most 256 in a block, oldest first.

**What would reopen it.** The record names no trigger.

**Sources.** D-129, D-130, D-132; `docs/mechanisms.md` §5.

## PAY-21: Looser limits on awards

**Status.** Rejected, 2026-10-18.

**What it was.** No limits at all; or a first proposal of a 12-epoch expiry with a separate allowance of 256 stage items a block; or a 10 % share of each block instead of 5 %.

**Why it was considered.** Cities should not be prevented from doing business.

**Why it was not adopted.** Worst-case award records across the network were estimated at 137 GB with no limits and 4.56 GB under the first proposal. The founder asked for the discussion to put speed and small transactions first. On the 10 % share, the argument that prevailed was that a delayed award costs nobody, while a delayed payment costs the person paying.

**What replaced it.** At most 5 % of a block, 64 awards a block, 4 per city, a 6-epoch expiry and a 1 AGC minimum. The worst case was estimated at about 2.5 GB. These estimates predate the larger signatures adopted later (D-844).

**What would reopen it.** The record names no trigger.

**Sources.** D-130; `docs/mechanisms.md` §2, `docs/decisions/decision-record.md`.

## PAY-22: Treasuries that lose value with time

**Status.** Rejected, 2026-10-04.

**What it was.** Apply demurrage, or a slower drain, to the funds of cities.

**Why it was considered.** Funds of inactive cities can grow without limit, and unused money is what demurrage is meant to prevent.

**Why it was not adopted.** The value a holder loses is the value a city gains; a gain that evaporated would not be one. A treasury is a pair of counters and not a holding of coins, so the exemption is structural. An earlier draft also found no acceptable recipient for the loss.

**What replaced it.** Funds wait without cost. An inactive city is frozen and never confiscated. The accepted cost is unlimited accumulation, partly answered by the rule in PAY-23.

**What would reopen it.** The founder ruled that there is no decay on a treasury at any rate, ever. The Monero-era version (FDN-1) must not be revived.

**Sources.** D-45, FDN-1; `docs/design.md` §5.2, `docs/decisions/open-questions.md` Q-C18, `archive/eras/aleo/phase-1.md` §5.3.

## PAY-23: Removing a city only if it has spent nothing for a whole term

**Status.** Superseded, 2026-10-22.

**What it was.** The Foundation could remove a city from the yearly deposits only if the city had paid out nothing during an entire 25-year term. A minimum amount of spending was considered as the test and refused.

**Why it was considered.** It is an objective test that every node can check, and it protects any active city.

**Why it was not adopted.** The founder replaced it the same day with the Foundation's discretion, so that a city could also be closed for other reasons, described as suspicious, and not only for inactivity. An objective test could not cover those.

**What replaced it.** The Foundation may remove a city at the end of a term, with a public reason, only in the term's last two years and only if no award is open. The chain does not check that the reason is true; publicity is the control. The city's unminted entitlement is abandoned and goes to nobody. This knowingly amends the promise that an inactive city is never confiscated.

**What would reopen it.** The record names no trigger.

**Sources.** D-208, D-211; `docs/mechanisms.md` §3, `docs/decisions/decision-record.md`.

## PAY-24: A separate social-layer address for each city

**Status.** Deferred, 2026-10-04.

**What it was.** Let each city point its wallets to its own website instead of aggora.org.

**Why it was considered.** A city whose social layer is shut down by its government could be pointed at another one.

**Why it was not adopted.** The open question lists three unsolved problems. Residence cannot be verified, so it is unclear who may decide for a city. Every pointer is another trusted role. And the number of places from which statements can come would multiply.

**What replaced it.** One global pointer for all cities. The key registered for a city decides who can authorise its payments, whatever site a wallet reads. An earlier suggestion to use a plain domain name was rejected in favour of a signed pointer.

**What would reopen it.** It is planned for discussion after launch, with the global pointer as default and a city able to opt out.

**Sources.** D-44, D-45; `docs/decisions/open-questions.md` Q-C32, `archive/eras/monero/architecture.md` §9.

## PAY-25: One fixed city per wallet, or a choice at every spend

**Status.** Rejected, 2026-10-04.

**What it was.** Two rules for which city receives a holder's demurrage: a city fixed for the life of the wallet, or a question at each payment.

**Why it was considered.** A fixed city is simple. A choice each time gives full control.

**Why it was not adopted.** With a fixed city, someone who wants to support two places needs two wallets. A question at every payment is tiring. Proof of residence had been dropped earlier, so the choice is free in either case.

**What replaced it.** A default city for the wallet, which can be changed for any single payment (D-49). The city is public on each spend, so a constant choice helps an observer link payments, and the wallet must say so.

**What would reopen it.** The record names no trigger.

**Sources.** D-2, D-49; `docs/decisions/open-questions.md` Q-C7, `docs/decisions/decision-record.md`.

## PAY-26: Forbidding holders from naming a city they control

**Status.** Rejected with the rulings of D-204 and D-205; the entry records no separate vote.

**What it was.** Prevent the holder of a city's key from directing their own demurrage to that city.

**Why it was considered.** Such a person can route the demurrage to their own treasury and award it back, about ten months later, and so escape the charge.

**Why it was not adopted.** The chain acts on what is published and not on who people are. Such a rule would need to know who holds each key and which coins are theirs.

**What replaced it.** The consequence is accepted and stated openly: holders of city keys are in effect exempt from demurrage. The monthly cap slows the return and the awards are public.

**What would reopen it.** The record names no trigger.

**Sources.** D-204, D-205; `docs/mechanisms.md` §5, `docs/decisions/decision-record.md`.
