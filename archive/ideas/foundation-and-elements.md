# The Foundation and the element mechanisms: ideas not adopted

This file records the Monero-era mechanisms named after the four elements (Air, Water, Earth and Fire), the earlier designs of a Foundation, and the variants of today's Foundation and of its long-term powers that AggoraCoin (AGC) did not adopt. The element names are retired, and the documents that use them are dated records.

What stands today, defined in `docs/mechanisms.md` §6 and §3:

- The Foundation is a public account that holds coins. It is not a city.
- It receives 3,000,000 AGC a year from genesis and loses 0.5 % a month like any other holder.
- Each month's loss is divided equally among 300 cities, taken in an order fixed before genesis.
- It pays people for promoting AGC. The founder directs it, under a signer set that is one key today and can hold several.
- Once every 25 years it may change what cities receive, within a fixed yearly total. If it does nothing, the genesis schedule continues.

AGC is research-grade and unaudited. An "epoch" is about one month. Year figures from the Monero era were computed for that era's parameters and are not current.

| ID | Idea | Status | Date | Reason in one line |
|---|---|---|---|---|
| FDN-1 | Air: draining over-full city treasuries to miners | Removed | 2026-08-12 to 2026-10-04 | City funds must never shrink, and miners would have gained when cities did badly |
| AIR-1 | A rule that cities must spend 70 % of their income | Rejected | 2026-08 | It limits the speed of accumulation, never the amount |
| AIR-2 | Draining every city, including those that cannot spend | Rejected | 2026-08 | It turns frozen money into confiscated money |
| AIR-3 | Treating the drain's pool as a city | Rejected | 2026-08 | It would have drawn a city's income and been run by twenty people |
| AIR-4 | Sending drained money to other cities | Rejected | 2026-08 | One city's money must not become another's |
| FDN-2 | Water: demurrage from newly mined coins shared by all cities | Superseded | 2026-08-22 to 2026-09-17 | It worked for about a month per coin, and choosing a city does the same job |
| FDN-3 | Earth: the same new money for every city | Superseded | 2026-08-22 to 2026-09-18 | Replaced by amounts that depend on population |
| EARTH-1 | Taking back an inactive city's money above a three-year floor | Removed | 2026-08-22 | It took money from communities that had not organised yet |
| FND-1 | The first Foundation | Removed | 2026-08-20 to 2026-08-21 | It died three times: its ledger, its funding rule, and then the whole |
| FND-2 | Lessons kept from the first Foundation | Superseded | 2026-08-21 | The mechanism went; its analysis still applies |
| FND-3 | Five ways of sizing the first Foundation | Rejected | 2026-08-20 and 2026-08-21 | They were unbounded, tied to a removed subsidy, or too small |
| FND-4 | Doubling the miners' contribution to 20 % for the Foundation | Rejected | 2026-08-20 | It would have cost miners twice as much |
| FND-5 | Foundation demurrage paid into the miners' pool | Superseded | 2026-08-20 | A compulsory yearly payout already limited the balance |
| FDN-4 | Fire: a Foundation funded with 50 million AGC every five years | Superseded | 2026-08-22 to 2026-10-08 | Set aside with the move away from Monero, then replaced by a smaller yearly design |
| FDN-5 | Options refused inside Fire | Rejected | 2026-08-22 | Each added a key, a constant or a new target |
| FDN-6 | A compulsory yearly payout of 70 % | Not adopted | 2026-08-20 | It ended with the first Foundation and was never rejected itself |
| FDN-7 | A 10 million AGC base with gentler payout rules | Superseded | 2026-08-20 | Its balance would have kept growing for a thousand years |
| FDN-8 | Who should hold the first Foundation's keys | Superseded | 2026-08-20 to 2026-08-22 | Every arrangement traded loss of a key against its misuse |
| FDN-9 | Choosing the receiving cities at random each month | Rejected | 2026-10-08 | A miner could influence the draw |
| FDN-10 | 100, 200, 600 or all cities a month | Superseded | 2026-10-08 | 100 was too slow, and paying everyone gives dust |
| FDN-11 | Uneven shares: by zone, or a short last group | Rejected | 2026-10-08 | Every selected city should receive the same |
| FDN-12 | The Foundation as an ordinary private holder | Rejected | 2026-10-08 | The chain cannot take a share of a balance it cannot see |
| FDN-13 | A decay of exactly 6 % a year for the Foundation | Rejected | 2026-10-08 | The same rate applies to everyone |
| FDN-14 | Other ways to fund the present Foundation | Rejected | 2026-10-08 | Miners keep their whole reward, and one simple rule is safer to freeze |
| FDN-15 | Several signers, or a council, from the start | Deferred | 2026-10-08 to 2026-10-22 | The format allows it; the founder directs alone in the first version |
| FDN-16 | A monthly or yearly limit on Foundation payments | Rejected | 2026-10-21 | The director's ability to pay for work should not be restricted |
| FDN-17 | Ending the city deposits after 100 years | Superseded | 2026-10-14 to 2026-10-22 | Replaced by a decision every 25 years |
| FDN-18 | Ending the city deposits after 25 years | Superseded | 2026-10-22 | Adopted and replaced on the same day |
| FDN-19 | Term decisions that are final at once, or announced late | Rejected | 2026-10-22 | Cities need notice, and mistakes need a remedy |
| FDN-20 | Passing a removed city's monthly share to someone else | Rejected | 2026-10-22 | The order of cities stays exactly as fixed at genesis |
| FDN-21 | Looser limits on what a term decision may set | Rejected | 2026-10-23 and 2026-11-16 | A decision could have moved too much money to a few new cities |
| FDN-22 | A founder's power to delete or prune transactions | Rejected | 2026-11-14 | It would be a power of censorship, and spam cannot be told from use |
| FDN-23 | Names taken from the four elements | Superseded | 2026-09-17 | Two mechanisms cannot carry a scheme of four names |


Related files: [economy-and-issuance.md](economy-and-issuance.md) and [city-treasury-and-payouts.md](city-treasury-and-payouts.md).

## FDN-1: Air: draining over-full city treasuries to miners

**Status.** Removed, 2026-08-12 to 2026-10-04.

**What it was.** A city that was spending, but held more than five times its last twelve months' income, lost about 2 % a year of the excess (`99972/100000` per window of 3,600 blocks, 1.9961 % a year). The drained value was paid to miners, spread over a year.

**Why it was considered.** Treasuries paid no demurrage, so idle public money could grow without limit. Miners were the only recipient that was neither another city nor destruction.

**Why it was not adopted.** Its own document recorded the costs: miner income became unpredictable, it rose when cities spent badly, and it gave some people an interest in dysfunction. It did not solve capture of a treasury, which had prompted it. The move to Aleo in September 2026 left it without miners to pay. D-45 then ruled that city funds never decay.

**What replaced it.** Nothing. A city's funds wait without cost.

**What would reopen it.** D-45 says the drain must not be revived.

**Sources.** D-45; `archive/eras/monero/Air-as-a-mechanism.md`, `archive/eras/aleo/reset-2026-09-17.md`, `docs/decisions/open-questions.md` Q-C18.

## AIR-1: A rule that cities must spend 70 % of their income

**Status.** Rejected, 2026-08.

**What it was.** Drain any city that spent less than 70 % of its yearly income.

**Why it was considered.** It states the aim plainly: public money should be used.

**Why it was not adopted.** A city spending exactly 70 % passes the test forever and still accumulates; computed, it holds 18 years of income by year 60. The rule also hurts honest saving, since putting aside five years of income for a large project would take 16.7 years. The drain itself counted as spending, so it would have satisfied its own test. Yearly tests would also have caused a rush at each year end.

**What replaced it.** At the time, a cap of five years' income (FDN-1). Today there is no spending rule of any kind.

**What would reopen it.** The record says the intent is sound and will recur. Any successor must bound the level and not the flow, and would first have to overturn D-45.

**Sources.** AIR-1, D-45; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/Air-as-a-mechanism.md` §11.

## AIR-2: Draining every city, including those that cannot spend

**Status.** Rejected, 2026-08.

**What it was.** Apply the drain of FDN-1 without first checking that a city was able to pay anyone.

**Why it was considered.** The largest idle balances belonged to cities that had never organised.

**Why it was not adopted.** Those cities had no way of avoiding the loss. The rule would have expropriated communities for not having formed yet.

**What replaced it.** A test on the public spending counter: only a city that had paid someone recently could be drained. On 2026-08-22 "recently" replaced "ever", because a city that had paid once long ago could have lost the ability to pay again. The whole mechanism was later removed.

**What would reopen it.** The record names no trigger. The principle, frozen but never confiscated, was carried into D-45.

**Sources.** AIR-2, D-45; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/Air-as-a-mechanism.md` §2.

## AIR-3: Treating the drain's pool as a city

**Status.** Rejected, 2026-08.

**What it was.** Give the Air pool an entry on the city roster.

**Why it was considered.** The record gives no reason.

**Why it was not adopted.** As a roster entry it would have received an equal share of new coins beside a village. It would also have placed the largest pot in the system under a community quorum of twenty members.

**What replaced it.** A pool that belonged to the protocol, with no roster entry. The same rule was later written for the Foundation: it is not a city, has no zone, receives no city deposit and can never select itself.

**What would reopen it.** The record names no trigger.

**Sources.** AIR-3, D-66; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/Air-as-a-mechanism.md` §1, `docs/mechanisms.md` §6.

## AIR-4: Sending drained money to other cities

**Status.** Rejected, 2026-08.

**What it was.** Divide what was drained from over-full treasuries among the other cities.

**Why it was considered.** It would have kept public money public instead of giving it to miners.

**Why it was not adopted.** It breaks the treasury design's first rule directly, and it would rank cities, with some gaining from the losses of others. The same conclusion was reached separately in CT-10.

**What replaced it.** The drain went to miners until it was removed. No value moves between cities now. The Foundation's monthly share does reach cities, but it comes from the Foundation's own coins.

**What would reopen it.** The record names no trigger.

**Sources.** AIR-4, CT-10; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/city-treasury.md` §0.

## FDN-2: Water: demurrage from newly mined coins shared by all cities

**Status.** Superseded, 2026-08-22 to 2026-09-17.

**What it was.** A freshly mined coin has no holder who has chosen a city, so its demurrage would go to a common pool divided equally among about 15,000 cities. Only the collection side was settled; the distribution was never designed.

**Why it was considered.** Every coin should contribute, including those miners hold.

**Why it was not adopted.** Coins were refreshed about monthly, and a refreshed coin followed its owner's choice, so the rule was only a one-month default. Making it permanent would have required tracing each coin's ancestry, which the privacy design prevents. The amount was small: 53 AGC a year for each city after year 15 (computed). A private city choice on mined coins would have added 937 KB to every block.

**What replaced it.** Mechanism 2: whoever spends a coin names the city that receives its demurrage, miners included.

**What would reopen it.** The reset note says that it may be permanently unnecessary and not merely deferred.

**Sources.** ARCH-3, D-2; `archive/eras/monero/Water-as-a-mechanism.md`, `archive/eras/aleo/reset-2026-09-17.md`.

## FDN-3: Earth: the same new money for every city

**Status.** Superseded, 2026-08-22 to 2026-09-18.

**What it was.** Mint 10,512 AGC a year for each of about 15,000 roster cities, equally and without conditions. The name had earlier been used for other mechanisms, including the one in EARTH-1.

**Why it was considered.** It gave every community, however small, a reason to organise: a visible balance already waiting for it.

**Why it was not adopted.** The amount was derived from Monero's tail emission and lost its basis when the design left Monero. D-9 replaced it with zones.

**What replaced it.** Mechanism 1: a yearly entitlement for each city that needs no application and never expires, now set by regional population, land and GDP. The entitlement is unconditional, as before, but coins are created only when the city pays.

**What would reopen it.** The economy design is recorded as final (D-13), so only an explicit new decision by the founder reopens it; after genesis it would also be a hard fork.

**Sources.** D-9, D-13, D-843; `archive/eras/monero/Earth-as-a-mechanism.md`, `archive/eras/aleo/phase-1-open-questions.md` Q1. See also ECO-4 in [economy-and-issuance.md](economy-and-issuance.md).

## EARTH-1: Taking back an inactive city's money above a three-year floor

**Status.** Removed, 2026-08-22.

**What it was.** Everything above 31,536 AGC (three years of deposits) held by a city that was not spending would be reclaimed and paid to miners. It was decided and removed on the same day.

**Why it was considered.** It limited how much money could sit frozen.

**Why it was not adopted.** The founder removed it because the money belongs to those cities. An internal AI-assisted review had also found that the floor did not bound anything, since the reclaim itself made the city count as active; that the rule could reach residents' demurrage although its text said it could not; and that it left a way out of the drain in FDN-1.

**What replaced it.** Nothing. The accepted cost was estimated at the time: 14,000 inactive cities would hold 4.415 billion AGC by year 30, or 17.6 % of supply. Since D-13 such money is an unminted entitlement and adds no coins.

**What would reopen it.** The recorded lesson is that every attempt to solve inactivity inside the mint made something worse.

**Sources.** EARTH-1, D-13; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/Earth-as-a-mechanism.md`.

## FND-1: The first Foundation

**Status.** Removed, 2026-08-20 to 2026-08-21.

**What it was.** A fund paying people who organise communities under hostile governments, controlled by the project's two founders and publishing every payment with name, country and amount.

**Why it was considered.** Such people take real risks, and the protocol had no way to compensate them.

**Why it was not adopted.** First, a public list of named recipients is a target list for the governments they need protection from. Second, the funding rule (50 million AGC a year, plus 1 million for each 2 billion of supply) would have created 33.66 % of all AGC by year 1,000, as computed at the time. Third, the founder decided to remove the mechanism altogether.

**What replaced it.** Fire (FDN-4) the next day, and today's Foundation in October 2026. Today's payments show an amount, a time and a public purpose that names the work and never a person.

**What would reopen it.** Reopened twice with different funding. A public ledger of named recipients was not reconsidered.

**Sources.** FND-1, D-66; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/Foundation-as-a-mechanism.md`, `archive/eras/monero/architecture.md` §10.7.

## FND-2: Lessons kept from the first Foundation

**Status.** The mechanism was removed on 2026-08-21. These results were kept on purpose.

**What it was.** Findings about funds in general, reached while examining FND-1.

**Why it was considered.** The record says they were costly to obtain and are not specific to that design.

**Why it was not adopted.** Not a proposal. The findings are these. A published figure that depends on a private event reveals that event. A slowly growing rule is not a bounded one. A rule tied to total supply compounds, because supply does. Hiding, custody and transparency each move a problem unless someone can say who holds the key and what they can see. A fund that must pay out a fixed share each year has a bounded balance.

**What replaced it.** The present design bounds the balance by ordinary decay instead of a compulsory payout: with 3,000,000 AGC a year and 0.5 % a month, it settles near 51.4 million AGC (computed).

**What would reopen it.** Apply these tests to any new funding proposal.

**Sources.** FND-2, D-66; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/Foundation-as-a-mechanism.md`.

## FND-3: Five ways of sizing the first Foundation

**Status.** Rejected, 2026-08-20 and 2026-08-21.

**What it was.** (A) A tenth of the bootstrap subsidy; (B) a flat 50 million AGC a year from year 10; (C) 50 million plus 1 million for each billion of supply; (D) exactly 0.001 % of supply each year; (E) 50 million plus 1 million for each 2 billion of supply.

**Why it was considered.** The fund had to be large enough to matter and small enough not to distort the currency.

**Why it was not adopted.** A fell with the subsidy (ARCH-7). B meant an eleven-fold jump in one year and was replaced by C. C and E are tied to supply, so they compound; E was approved, then closed the next day when its 33.66 % share by year 1,000 was computed. D gives 42,471 AGC in year one and 3.31 million in year 1,000, which was judged too little.

**What replaced it.** A fixed amount, bounded by decay: Fire's 50 million every five years, then 3,000,000 a year.

**What would reopen it.** The economy design is recorded as final (D-13), so only an explicit new decision by the founder reopens it; after genesis it would also be a hard fork.

**Sources.** FND-3, D-66; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/Foundation-as-a-mechanism.md` §4.

## FND-4: Doubling the miners' contribution to 20 % for the Foundation

**Status.** Rejected, 2026-08-20.

**What it was.** Raise the bootstrap subsidy, the share of each block reward sent to cities, from 10 % to 20 % and use the additional part for the Foundation.

**Why it was considered.** It would have funded the Foundation without creating more coins.

**Why it was not adopted.** The founder rejected it separately from the rest. The index entry gives no further reason. The subsidy itself was removed the next day because it reduced miners' income when the chain was weakest (ARCH-7).

**What replaced it.** The Foundation's coins are created beside the block reward. D-69 confirmed that miners do not fund it, and the block reward is the same with or without the Foundation.

**What would reopen it.** A decision to give up the rule that miners keep 100 % of the block reward.

**Sources.** FND-4, ARCH-7, D-69; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/Foundation-as-a-mechanism.md` §5.

## FND-5: Foundation demurrage paid into the miners' pool

**Status.** Superseded, 2026-08-20.

**What it was.** The first Foundation's holdings would lose 0.5 % a month like any other, and the loss would go to the pool in FDN-1.

**Why it was considered.** Nobody, including the Foundation, should be exempt from the charge for holding.

**Why it was not adopted.** The design of that day also required the fund to pay out 70 % of its balance every year. Both rules limit the same quantity, so the founder kept only the payout rule.

**What replaced it.** The opposite choice stands today. There is no compulsory payout, the ordinary 0.5 % a month applies, and the loss goes to cities. The newer decision (D-66) wins.

**What would reopen it.** Already reversed in substance by D-66.

**Sources.** FND-5, D-66; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/Foundation-as-a-mechanism.md` §6.1.

## FDN-4: Fire: a Foundation funded with 50 million AGC every five years

**Status.** Superseded, 2026-08-22 to 2026-10-08.

**What it was.** Mint 50 million AGC every five years, spread over the year. The balance would lose 0.5 % a month to miners, and an auditor would check payments privately.

**Why it was considered.** It answered both objections to FND-1. Decay bounds the balance (it settles near 142.5 million AGC and never exceeds about 181 million, computed), and no names were published. Its share of all AGC by year 1,000 was 2.93 % instead of 33.66 %.

**Why it was not adopted.** It was not refuted. It was deferred on 2026-09-17, because the base then chosen had no miners to receive the loss. Its own document noted that a slightly higher block reward would pay miners the same, so its real value was that the fund could not hoard.

**What replaced it.** Mechanism 4 (D-66): 3,000,000 AGC a year, with the loss going to cities and the balance public.

**What would reopen it.** The economy design is recorded as final (D-13), so only an explicit new decision by the founder reopens it; after genesis it would also be a hard fork.

**Sources.** D-66; `archive/eras/monero/Fire-as-a-mechanism-for-Foundation.md`, `archive/eras/aleo/reset-2026-09-17.md`.

## FDN-5: Options refused inside Fire

**Status.** Rejected, 2026-08-22.

**What it was.** Send the loss to cities instead of miners; pay through a constant-rate buffer; cap that buffer; round the published totals; publish after a timeout; build in a switch to end the Foundation; require two of three keys.

**Why it was considered.** Each answered a concern about privacy, accountability or capture.

**Why it was not adopted.** Sent to cities, the loss was 588 AGC a city each year, judged too small to matter. The buffer (about 11.7 million AGC) needed a second key and two more fixed rates, and capping it made public data depend on a private balance. Rounding and the timeout had no purpose once publication was delayed. A switch needs a holder, who becomes a target. With two founders, a third key would be neither independent nor free.

**What replaced it.** Publication of a delayed total, and ending by hard fork. Today the whole account is public, and its loss does go to cities, 300 at a time.

**What would reopen it.** The record names no trigger.

**Sources.** FND-2, D-66, D-74; `archive/eras/monero/Fire-as-a-mechanism-for-Foundation.md` §10.

## FDN-6: A compulsory yearly payout of 70 %

**Status.** Not adopted, 2026-08-20.

**What it was.** The Foundation would have to pay out at least 70 % of the balance it carried over from the previous year.

**Why it was considered.** It limits the balance by construction. With 50 million AGC a year it settles at 71.4 million within about 15 years, and with 40 million at 57.1 million (computed).

**Why it was not adopted.** It lapsed when FND-1 was removed. The record states that this rule was not rejected and calls it the half that worked.

**What replaced it.** Ordinary decay does the same job less forcefully. No rule obliges the Foundation to pay anyone: what the director does not spend flows to cities at 0.5 % a month.

**What would reopen it.** The record recommends pairing it with any funding rule that would otherwise grow without limit.

**Sources.** FND-2, FND-5; `archive/eras/monero/Foundation-as-a-mechanism.md` §4.5.

## FDN-7: A 10 million AGC base with gentler payout rules

**Status.** Left open on 2026-08-20 and never settled; superseded by later designs.

**What it was.** Mint 10 million AGC a year plus 1 million for each 2 billion of supply, apply ordinary demurrage and require a 10 % payout each year. A separate rule limited yearly growth in funding to 20 %.

**Why it was considered.** It tested a smaller fund that would not be forced to spend most of its money.

**Why it was not adopted.** Computed, the balance never levels off. It would be 104 million AGC at year 20, when its share of supply peaks at 0.465 %, and 1.29 billion at year 1,000. The 20 % growth limit never took effect in the first fifty years of the rule it was tested on.

**What replaced it.** A fixed yearly amount with ordinary decay, which does level off.

**What would reopen it.** The record names no trigger.

**Sources.** FND-3; `archive/eras/monero/Foundation-as-a-mechanism.md` §4.8 and §6.2.

## FDN-8: Who should hold the first Foundation's keys

**Status.** Superseded, 2026-08-20 to 2026-08-22.

**What it was.** Both founders must sign; either founder may sign alone; four of seven or five of nine holders in different countries; and gradual extension to administrators in each country.

**Why it was considered.** The fund was for people under pressure from governments, so its key holders could be under pressure too.

**Why it was not adopted.** Requiring both founders freezes the fund if one key is lost. Letting either sign alone means one key is enough to misuse it, and the chain cannot show which of them signed. Larger groups need independent and trusted members, whom the project did not have. For country administrators no reliable way of vetting was found.

**What replaced it.** A signer set whose size and threshold are fixed at genesis, one of one today, held by the founder. Protection rests on publicity, because every balance and payment can be seen.

**What would reopen it.** See FDN-15 for the later move to several signers.

**Sources.** FND-1, D-66, D-211; `archive/eras/monero/Foundation-as-a-mechanism.md` §3, `archive/eras/monero/Fire-as-a-mechanism-for-Foundation.md` §0.1.

## FDN-9: Choosing the receiving cities at random each month

**Status.** Rejected, 2026-10-08.

**What it was.** Each month, choose by lot the cities that share the Foundation's loss.

**Why it was considered.** It was the founder's first formulation, and it treats every city alike.

**Why it was not adopted.** Randomness taken from block data is chosen by the miner of that block, who can try again until a preferred city is selected. Avoiding that needs a randomness beacon or new cryptography.

**What replaced it.** One shuffled order of all cities, produced before genesis from the hash of the roster file and pinned by its own hash. The chain walks through it 300 cities at a time. Every city is chosen exactly once in each lap, and anyone can check the list. The order is public, so cities can know in advance when their turn comes.

**What would reopen it.** The record names no trigger. Unpredictability was judged not to be a requirement.

**Sources.** D-66, D-74; `docs/mechanisms.md` §6.4, `docs/decisions/decision-record.md`.

## FDN-10: 100, 200, 600 or all cities a month

**Status.** Superseded, 2026-10-08.

**What it was.** How many cities share the Foundation's loss each month. The first rule said 100; 200, 600 and the whole roster were compared with it.

**Why it was considered.** More cities means a shorter wait and a smaller payment. The total does not change.

**Why it was not adopted.** With 100 cities a full lap of the roster of that time took 28.4 years. Paying all cities gives about 7.5 AGC each a month even at the steady state. The figures for 300 are 50 AGC a city in the first month and 856.5 at the steady state, which takes about 17 years to approach. All are computed.

**What replaced it.** 300 cities a month (D-74). On today's roster of 28,414 a lap takes about 7.9 years.

**What would reopen it.** The economy design is recorded as final (D-13), so only an explicit new decision by the founder reopens it; after genesis it would also be a hard fork.

**Sources.** D-66, D-73, D-74; `docs/mechanisms.md` §6.4, `docs/decisions/open-questions.md` Q-C35.

## FDN-11: Uneven shares: by zone, or a short last group

**Status.** Rejected, 2026-10-08.

**What it was.** Weight each city's share by its population zone, or let the last group of each lap contain only the cities that remain.

**Why it was considered.** Zones already set the yearly deposits, and a short last group is the simplest way to walk a list that does not divide evenly.

**Why it was not adopted.** The founder chose equal shares, noting that the monthly amount is small. A short group would break that: at the time the last one would have held 200 cities, each receiving more than the others.

**What replaced it.** Equal shares and a circular walk that continues from the end of the list to its beginning, so each group has exactly 300. The remainder of the division stays with the Foundation. "Equal" means equal within one month, because the amount shared changes as the balance does.

**What would reopen it.** The economy design is recorded as final (D-13), so only an explicit new decision by the founder reopens it; after genesis it would also be a hard fork.

**Sources.** D-66, D-74, D-205; `docs/mechanisms.md` §6.4, `docs/decisions/decision-record.md`.

## FDN-12: The Foundation as an ordinary private holder

**Status.** Rejected, 2026-10-08.

**What it was.** Let the Foundation hold coins like anyone else and send the month's loss to the selected cities by an ordinary transaction.

**Why it was considered.** It needs no new machinery, and it would have kept the Foundation's finances private.

**Why it was not adopted.** Consensus cannot read a private balance, so the monthly share would depend on the director acting every month. After six idle months, one group of cities would receive what six groups should have shared.

**What replaced it.** A public account that holds coins, settled by every node at each epoch boundary. It still holds coins, which is why it decays and a city's counters do not. The Foundation's own privacy is given up on purpose. This is the only scheduled action of its kind, and its cost is fixed.

**What would reopen it.** The record names no trigger.

**Sources.** D-66; `docs/mechanisms.md` §6, `docs/design.md` §4.4 and §6a, `docs/decisions/decision-record.md`.

## FDN-13: A decay of exactly 6 % a year for the Foundation

**Status.** Rejected, 2026-10-08.

**What it was.** The founder's statement gave two figures as if they were equal: 6 % a year, or the existing 0.5 % a month.

**Why it was considered.** Six per cent is the round number used in conversation.

**Why it was not adopted.** They differ. A monthly step of 995/1000 comes to 5.8377 % over twelve months. A true 6 % would need a second frozen decay table, used by one holder only. The founder ruled that the existing rate applies to everyone, "even the foundation".

**What replaced it.** The ordinary 995/1000 per epoch. No separate arithmetic exists for the Foundation.

**What would reopen it.** The economy design is recorded as final (D-13), so only an explicit new decision by the founder reopens it; after genesis it would also be a hard fork.

**Sources.** D-66, D-6; `docs/mechanisms.md` §6.3, `docs/decisions/decision-record.md`. See also ECO-20 in [economy-and-issuance.md](economy-and-issuance.md).

## FDN-14: Other ways to fund the present Foundation

**Status.** Rejected, 2026-10-08.

**What it was.** Take the 3,000,000 AGC out of the miners' emission curve; or reduce the first year's amount if the chain starts partway through a calendar year.

**Why it was considered.** The first keeps total issuance lower. The second avoids paying for months in which the chain did not exist.

**Why it was not adopted.** The founder ruled that miners do not fund the Foundation. The partial first year was accepted for a few hours and then withdrawn, because it needed two more constants fixed at genesis, a calendar date built into the rules and a special case in every test. The amount at stake was about 0.13 % of one year's block rewards.

**What replaced it.** 3,000,000 AGC at genesis and at every twelfth epoch, separate from the block reward. A year means twelve epochs, not a calendar year. The earlier promise of "no founder reward" was amended openly (D-67).

**What would reopen it.** The economy design is recorded as final (D-13), so only an explicit new decision by the founder reopens it; after genesis it would also be a hard fork.

**Sources.** D-67, D-69, D-70; `docs/mechanisms.md` §6.2, `docs/economy.md`, `docs/decisions/decision-record.md`.

## FDN-15: Several signers, or a council, from the start

**Status.** Deferred, 2026-10-08 to 2026-10-22.

**What it was.** Let a council, eventually with members from many countries, approve the Foundation's payments instead of one person.

**Why it was considered.** The chain sees only a valid signature and cannot tell a proper payment from an improper one. One key can also be lost.

**Why it was not adopted.** No such body exists yet. The founder is director for the first version. A test with two of three signers on a live network was considered and not run; several signers are covered by a unit test only.

**What replaced it.** A signer set with a threshold, set to one of one. If a wider council existed before genesis, the set could name it without a change of format. No rule changes the set after genesis, so a later move would need a new rule.

**What would reopen it.** The founder has said the Foundation will move to several signers later. No date or condition is recorded.

**Sources.** D-66, D-206, D-211; `docs/mechanisms.md` §6.1, `docs/authority-keys.md`, `docs/decisions/decision-record.md`.

## FDN-16: A monthly or yearly limit on Foundation payments

**Status.** Rejected, 2026-10-21.

**What it was.** Limit what the Foundation may pay in a month, as cities are limited to 10 % of their funds.

**Why it was considered.** The account has one key, and the limit is what makes a city's single key tolerable.

**Why it was not adopted.** The founder asked for no limit on the number of payments in a month. The recorded principle is that a city is protected by a cap and the Foundation by being watched. Copying the city rule was described as an error of category, because the Foundation is not a city.

**What replaced it.** Every payment is public and states a purpose. The minimum is 1 AGC and there is at most one payment in a block (two until Story 17.16 adapted the limit to 60-second blocks). These limits protect block space and not the balance: a saved balance may be paid out at once.

**What would reopen it.** The record names no trigger.

**Sources.** D-66, D-206, D-829; `docs/mechanisms.md` §2 and §6, `docs/authority-keys.md` §3.5.

## FDN-17: Ending the city deposits after 100 years

**Status.** Superseded, 2026-10-14 to 2026-10-22.

**What it was.** City deposits would stop accruing after epoch 1,200. What had accrued could still be claimed. Whether anything followed was left to people a century later.

**Why it was considered.** It bounded this source of new coins at 30.79 billion AGC and avoided deciding for the distant future.

**Why it was not adopted.** The founder replaced it, first with an earlier end (FDN-18) and then with no end. Ending deposits would have left cities with only demurrage and the Foundation's monthly share. A stricter version, in which unclaimed entitlement would also vanish, was refused because it punishes a city for waiting. A flat 10,000 AGC for each city at year 100 was also considered; the record gives no reason against it.

**What replaced it.** No end date. Terms of 25 years, with the genesis schedule as the default (D-208).

**What would reopen it.** The economy design is recorded as final (D-13), so only an explicit new decision by the founder reopens it; after genesis it would also be a hard fork.

**Sources.** D-104, D-207, D-208; `docs/economy.md`, `docs/mechanisms.md` §3, `docs/decisions/decision-record.md`.

## FDN-18: Ending the city deposits after 25 years

**Status.** Superseded, 2026-10-22.

**What it was.** Move the end of city deposits from year 100 to year 25.

**Why it was considered.** The record gives only the founder's instruction to try 25 years first. The calculation showed a cap of 7.70 billion AGC for cities and a supply of 37.6 billion at year 100 instead of 60.7 billion.

**Why it was not adopted.** The same calculation showed that cities' share of all coins would peak at 30 % in year 25 and fall to 4 % by year 1,000, with no new entitlement after that year. Later the same day the founder kept the 25-year mark as a point of decision instead of an end.

**What replaced it.** D-208: at each 25-year boundary the Foundation may set the amounts for the next term, within a yearly ceiling. If it does nothing, the genesis schedule continues.

**What would reopen it.** The economy design is recorded as final (D-13), so only an explicit new decision by the founder reopens it; after genesis it would also be a hard fork.

**Sources.** D-207, D-208; `docs/economy.md`, `docs/decisions/decision-record.md`.

## FDN-19: Term decisions that are final at once, or announced late

**Status.** Rejected, 2026-10-22.

**What it was.** Variants for how a term decision takes effect: without a long notice period; final from the moment it is signed; or with its data published in pieces before the signature.

**Why it was considered.** Each is simpler or faster than the rule chosen.

**Why it was not adopted.** The recorded choice was a year's notice, with nothing final until the cutoff, so that an error, including the removal of a city, can still be corrected. Unsigned pieces sent before a signature could be crowded out by worthless ones.

**What replaced it.** A decision must be sealed at least 12 epochs before the boundary. The last seal before that cutoff wins. The signed seal comes first and the data follow, checked against it.

**What would reopen it.** The record names no trigger.

**Sources.** D-208, D-211, D-215; `docs/mechanisms.md` §3, `docs/decisions/decision-record.md`.

## FDN-20: Passing a removed city's monthly share to someone else

**Status.** Rejected, 2026-10-22.

**What it was.** When a term decision removes a city, divide its place in the Foundation's monthly round among the other cities, or let the Foundation keep the money. In the same way, give newly added cities a place in the round.

**Why it was considered.** Otherwise value is abandoned, and added cities are worse off than original ones.

**Why it was not adopted.** The founder accepted the recommendation to keep the places fixed. The record states the cost: added cities never receive the monthly share, about 856.50 AGC a turn at the steady state.

**What replaced it.** A removed city's place remains and its share is abandoned. An added city has no place in the round.

**What would reopen it.** The record names no trigger. After genesis a change is a hard fork.

**Sources.** D-211; `docs/mechanisms.md` §3 and §6, `docs/decisions/open-questions.md` Q-C38, `docs/decisions/decision-record.md`.

## FDN-21: Looser limits on what a term decision may set

**Status.** Rejected, 2026-10-23 and 2026-11-16.

**What it was.** Alternatives for the limits: a rate of zero for a listed city; a minimum of 1,000 AGC a year; a maximum of 120,000; the same maximum for added cities as for original ones; at most 256 additions; a default income for added cities; and a total ceiling of 300 million AGC.

**Why it was considered.** They would give the Foundation more freedom in 25 years' time.

**Why it was not adopted.** With one maximum for all, 1,024 new cities could have received 61.4 million AGC a year, about 27 % of the ceiling of that time. A default income for added cities would break the ceiling in a term without a decision. A higher ceiling would let the Foundation raise issuance.

**What replaced it.** Between 1,815 and 60,000 AGC a year for a city, at most 4,000 for an added one, at most 1,024 additions in a decision, and zero for added cities in an undecided term.

**What would reopen it.** The founder put off the higher ceiling and noted that it would take a hard fork.

**Sources.** D-215, D-821; `docs/mechanisms.md` §2 and §3, `docs/decisions/decision-record.md`.

## FDN-22: A founder's power to delete or prune transactions

**Status.** Rejected, 2026-11-14.

**What it was.** If someone filled the chain with worthless payments, the founder could be warned and remove them.

**Why it was considered.** Extra data makes a node more expensive for a person running it at home.

**Why it was not adopted.** A valid payment sent only to take up space looks the same as a real one. Deleting it would need a new consensus rule and would put a power to censor on one key, which would then be the most valuable key to steal or coerce. Payments with invalid proofs are already refused by every node.

**What replaced it.** A weekly report that any operator can run on their own node, which only reads data and holds no key. A home node may also discard old data locally, which changes nothing for others.

**What would reopen it.** The record names no trigger.

**Sources.** D-817; `docs/decisions/decision-record.md`.

## FDN-23: Names taken from the four elements

**Status.** Superseded in use. The September 2026 note recommends retiring the names; no formal ruling was found, and the current documents use mechanism numbers.

**What it was.** Call the four mechanisms Air (drain to miners), Water (from miners to cities), Earth (new money for cities) and Fire (the Foundation).

**Why it was considered.** The set was easy to remember and described flows between miners, cities and the Foundation.

**Why it was not adopted.** When the design was reset, three of the four were set aside, so one name was left pointing at a scheme that no longer existed. "Earth" had already meant four different things at different times.

**What replaced it.** Numbers: Mechanism 1 (city deposits), 2 (demurrage to a chosen city), 3 (staged payout) and 4 (the Foundation).

**What would reopen it.** Nothing recorded. Readers of `archive/eras/monero/` need this entry as a key.

**Sources.** `archive/eras/aleo/phase-1-open-questions.md` Q6, `docs/decisions/open-questions.md` Q-C17, `docs/mechanisms.md`.
