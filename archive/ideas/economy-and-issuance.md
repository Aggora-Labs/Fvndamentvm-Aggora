# Economy and issuance: ideas not adopted

This file records the ideas about coin creation, demurrage, fees and city allocation that AggoraCoin (AGC) considered and did not adopt, or adopted once and later removed. It covers the Monero-era design, the short Aleo-era design of September 2026 and the current chain, and it states what stands today so that each entry can be read alone.

What stands today, defined in `docs/mechanisms.md` §2 and explained in `docs/economy.md`:

- Miners receive the block reward, `(MONEY_SUPPLY - generated) >> 22` at a 60-second block, starting at 4,398 AGC and ending in a permanent tail of 300 AGC a block (157,680,000 AGC a year).
- Each of 28,414 roster cities has a yearly entitlement frozen at genesis, 236,732,605 AGC a year in total, and its coins are created only when the city pays someone.
- A Foundation account receives 3,000,000 AGC a year.
- Every coin loses 0.5 % a month (995/1000 per epoch) at every age, and the lost value goes to a city the holder chooses.
- Fees are paid in AGC, per byte, to miners.

AGC is research-grade and unaudited. "Measured" and "estimated" below repeat what the source says. The year figures of the Monero era were computed for that era's parameters and are not current. An "epoch" is about one month.

| ID | Idea | Status | Date | Reason in one line |
|---|---|---|---|---|
| ARCH-1 | Growth bonus for a record inflow | Removed | 2026-08-10 | Paid a large city 1,000 times more than a small one for the same relative growth |
| ARCH-2 | Cumulative inflow milestones | Removed | 2026-08-10 | Needed vesting state and four tuned constants for at most 5,550,000 AGC a city |
| ARCH-5 | Four subsidies that need to count people | Rejected | 2026-08 | The chain has no identity layer, so it cannot count people honestly |
| ARCH-6 | Issuance as a percentage of supply | Not adopted | 2026-08-12, reaffirmed 2026-08-20 | It compounds without limit, and a fixed amount can still be raised later |
| ECO-1 | Growth peg of 0.78 % a year after year 100 | Rejected | 2026-09-18 | Compounds to 65.7 trillion AGC by year 1,000 and moves value from holders and cities to miners |
| ARCH-7 | Bootstrap subsidy: a tenth of the block reward redirected to cities | Removed | 2026-08-21 | It took most from miners in the first years, when the chain is weakest |
| ECO-2 | Eligibility tests for receiving the city mint | Removed | 2026-08-22 | At genesis no city could pass, so all of the money would have gone to miners |
| ARCH-12 | Sharing the city mint by lifetime-inflow bands | Rejected | 2026-08-11 | It ranked cities by throughput |
| PURP-1 | Not creating a dormant city's share at all | Superseded | 2026-08-15, superseded 2026-09-18 | First rejected as making supply unpredictable; later adopted in another form |
| PURP-2 | Withholding the mint until a city has a member quorum | Rejected | 2026-08-15 | Consensus cannot read a membership count |
| ECO-3 | One yearly pot divided by the number of cities | Superseded | 2026-08-28 | Every new city would have cut the income of all the others |
| ECO-4 | The same flat deposit for every city | Superseded | 2026-09-18 | Replaced by five population zones |
| ECO-5 | Zones by each city's own population, on 34,100 cities | Superseded | 2026-09-18 to 2026-11-13 | The source populations were uneven, and a later roster measured every city on one grid |
| ECO-6 | The roster of 28,536 cities | Superseded | 2026-11-13 | 122 entries were duplicates or parts of another city |
| BSC-3 | A higher population floor to make deposits cheaper | Rejected | 2026-08-22 | It removed cities and still left 620 MB a transaction |
| ECO-7 | Splitting the mint between countries by population and land area | Rejected | 2026-09-19 | It moved money towards territory rather than people |
| ECO-8 | A flat 9 % cap on any country's share | Superseded | 2026-11-13 to 2026-11-28 | Judged still unfair, because it looked at population alone |
| ECO-9 | Other zone and cap rules weighed with D-809 | Rejected | 2026-11-13 | They used mixed sources, or raised small zones only by redistributing the capped excess |
| ECO-10 | Other country adjustments weighed with D-843 | Not adopted | 2026-11-28 | One cut 187 of 210 countries and one blocked increases; no reason is recorded for the others |
| ECO-11 | Correcting or updating a city's zone after genesis | Rejected | 2026-09-19 | Permanence was chosen over correctability |
| ECO-12 | A rounded monthly deposit rate | Rejected | 2026-09-18 | It would lose a few base units for each city every year, forever |
| ECO-13 | Creating each city's deposit as coins when it accrues | Rejected | 2026-09-18 | It would inflate supply for money no city has spent |
| ECO-14 | Miners paid by fees only | Superseded | 2026-09-18 | No coin could have existed until a city's first payout |
| ECO-15 | Premine, genesis endowment or airdrop | Rejected | 2026-08 to 2026-09-18 | It would break a fair launch, and an airdrop needs identity |
| ECO-16 | Faster emission: factors 20 and 21 | Superseded | 2026-08-20 and 2026-09-18 | They put more of the supply into the first years |
| ECO-17 | A 120-second block with a 600 AGC tail | Superseded | 2026-11-13 | A 60-second block halves the wait at the same yearly issuance |
| ECO-18 | Twelve decimal places | Superseded | 2026-08-11 | Ordinary balances would have been small fractions of a coin |
| ECO-19 | Coins that expire | Superseded | before 2026-08-28 | Losing everything at a missed deadline was judged cruel |
| ECO-20 | A yearly loss of exactly 6 % | Rejected | before 2026-08-28; confirmed 2026-10-08 | The rounder monthly step was preferred, and a second rate needs a second table |
| ECO-21 | A floor under demurrage at half of face value | Not adopted | open in 2026-08; closed by the flat rule of 2026-09-18 | The adopted table decays to zero |
| ECO-22 | Dormancy surcharge: 2 % a month for coins left untouched | Removed | 2026-08-15 to 2026-09-18 | A rising rate pays people to send coins to themselves |
| ECO-23 | Monthly refresh transactions | Removed | 2026-09-18 | A billion wallets would need 386 transactions a second only to stand still |
| ECO-24 | Computing the decay factor step by step at run time | Superseded | 2026-09-18 | The oldest coins would have cost most to settle, up to 7,909 steps |
| ECO-25 | A faster formula for the decay factor | Rejected | 2026-09-18 | It gives different numbers, and a different number is a fork |
| ECO-26 | Floating-point decay | Rejected | throughout | Results differ between processors and compilers |
| ARCH-13 | Proving the decay loop inside an arithmetic circuit | Rejected | 2026-08-28 | Described in [proof-systems-and-cryptography.md](proof-systems-and-cryptography.md#arch-13-the-integer-decay-loop-proved-in-an-arithmetic-circuit) |
| ECO-27 | Transaction costs paid in another chain's coin | Rejected | 2026-09-18 | AGC users would have had to hold and pay a foreign currency |
| ECO-28 | A block width fixed at the maximum, or raised later by fork | Rejected | 2026-09-27 | One lets a miner impose storage on everyone; the other gives someone a valve on throughput |
| ECO-29 | Charging block growth against the block reward | Superseded | 2026-09-27 | With a fixed fee per byte, no miner would ever have widened a block |
| ECO-30 | Monero's floating minimum fee | Not adopted | 2026-09-27 | A payment would have cost 0.16 to 2.34 AGC, most at launch |
| ECO-31 | Letting the block width surge 50 or 10 times | Superseded | 2026-09-27 and 2026-12-11 | A smaller surge lowers the worst cost that can be put on a node |
| ECO-32 | Refusing any fee above the minimum | Rejected | 2026-12-11 | A higher fee is the only way to ask for priority when blocks are full |


Related files: [city-treasury-and-payouts.md](city-treasury-and-payouts.md) and [foundation-and-elements.md](foundation-and-elements.md).

## ARCH-1: Growth bonus for a record inflow

**Status.** Removed, 2026-08-10.

**What it was.** When a city's demurrage inflow in an epoch exceeded its own previous record, 5 % of the excess was to be minted into its treasury.

**Why it was considered.** It was meant to reward cities whose economies were growing.

**Why it was not adopted.** It rewarded absolute growth. A city going from 10 to 20 AGC an epoch earned 0.5 AGC, and a city going from 10,000 to 20,000 earned 500. The yield was also small: simulated over the first 1,000,000 AGC of inflow it paid 0.025 % for a flat path, 0.150 % for a linear one and 1.261 % for an exponential one, with a ceiling of 5 % if everything arrived in one epoch. The total minted was about 5 % of the peak epoch, so it rewarded settling in bulk.

**What replaced it.** Cumulative milestones (ARCH-2), which were removed the same day. Cities now receive a fixed yearly entitlement.

**What would reopen it.** The record names no trigger. Its lesson for any successor is to reward a cumulative total, never a rate.

**Sources.** ARCH-1; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/architecture.md` §5.7.

## ARCH-2: Cumulative inflow milestones

**Status.** Removed, 2026-08-10.

**What it was.** When a city's lifetime demurrage inflow crossed 1, 10 or 100 million AGC, 5 % of that milestone was to be minted into its treasury and to vest two years later.

**Why it was considered.** It repaired ARCH-1's unfairness. In simulation every city that reached 100 million received the same 5,550,000 AGC, whether that took 0.2 years or 166.

**Why it was not adopted.** The record lists what it carried rather than one deciding reason: vesting state for each city, a recorded crossing height for each milestone, a balance split into vested and unvested parts, and four tuned constants, all for a lifetime maximum of 5,550,000 AGC a city.

**What replaced it.** Nothing directly. Its analysis was kept: judge a subsidy as a yearly rate (this one was at most 0.324 % of supply a year, against 0.857 % for the tail of that time), and note that a mint bounded by the flow it rewards cannot run away.

**What would reopen it.** The record names no trigger.

**Sources.** ARCH-2; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/architecture.md` §5.8.

## ARCH-5: Four subsidies that need to count people

**Status.** Rejected during the bootstrap-subsidy design of August 2026; the entry carries no exact date.

**What it was.** Four ways to help young cities: match a new user's deposit; give each city an endowment at genesis (for example 1,000,000 AGC for each of 15,000 cities); mint according to membership; mint according to the number of depositors.

**Why it was considered.** A new city's fund was too small to attract anyone. Five members holding 10,000 AGC between them produce about 50 AGC of demurrage a month.

**Why it was not adopted.** The chain cannot see balances or recognise a new wallet, and wallets are free. The endowment would have been 15 billion AGC, comparable to the whole mined supply, and a premine. A membership count would be attested by the people who profit from inflating it. A depositor count counts outputs, which anyone can multiply for the price of the fees.

**What replaced it.** First the bootstrap subsidy (ARCH-7, later removed), then an unconditional yearly entitlement for every roster city.

**What would reopen it.** An honest on-chain count of people, which the design rules out. The general test is whether a mechanism uses only data the chain already publishes.

**Sources.** ARCH-5; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/architecture.md` §10.3.

## ARCH-6: Issuance as a percentage of supply

**Status.** Not adopted, 2026-08-12, reaffirmed 2026-08-20.

**What it was.** From year 13, replace the fixed yearly amounts with new coins worth 1.50 % of supply a year, split between miners and cities. A later variant fixed the city stream alone at 0.50 % or 0.33 % of supply from year 50.

**Why it was considered.** To dilute hoarded or lost coins, and to stop city income and mining income shrinking relative to supply.

**Why it was not adopted.** It works slowly. A lost pile of 7.2 billion AGC would be 31.0 % of supply at year 20 against 31.1 % under the fixed rule, and 9.4 % against 14.9 % at year 100. Supply would reach 339 billion by year 200 against 79.9 billion. The decisive argument was optionality: a percentage is a permanent commitment, while a fixed amount can be raised by a later fork with better evidence. The 2026-08-20 variants were refused on principle, because they compound. The figures are modelled and use a guessed loss rate of 0.2 % a year.

**What replaced it.** Fixed yearly amounts, so the growth rate of supply falls every year.

**What would reopen it.** The record named evidence that city income is too thin, or a security decision to pay miners a percentage. It excludes a repeat of the hoarding argument. D-12 and D-13 have since confirmed fixed issuance.

**Sources.** ARCH-6, D-12, D-13; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/architecture.md` §10.6.

## ECO-1: Growth peg of 0.78 % a year after year 100

**Status.** Rejected, 2026-09-18.

**What it was.** Hold the growth of total supply at 0.78 % a year after year 100 and give the extra coins to miners.

**Why it was considered.** Under fixed issuance the growth rate, and with it the relative security budget, keeps falling.

**Why it was not adopted.** At 0.78 % supply doubles every 89 years. It would reach 65.7 trillion AGC by year 1,000 against 479 billion under the fixed rule as it stood then, and the share of all AGC created through cities would fall from 64 % to 0.5 %. The figures are computed, not measured.

**What replaced it.** Linear issuance: the 157,680,000 AGC yearly tail, the city entitlements and the Foundation's 3,000,000 AGC.

**What would reopen it.** The economy design is recorded as final (D-13), so only an explicit new decision by the founder reopens it; after genesis it would also be a hard fork.

**Sources.** D-12, D-13; `docs/economy.md` §8, `docs/decisions/decision-record.md`.

## ARCH-7: Bootstrap subsidy: a tenth of the block reward redirected to cities

**Status.** Removed, 2026-08-21.

**What it was.** A share `s` of every block reward, about 10 %, was to be paid into a pool divided among qualifying cities. It would have ended with the main emission curve, around year 15. A permanent version and a decaying one were also weighed.

**Why it was considered.** Young cities have almost no demurrage income, and front-loaded emission gives most in the years when a bootstrap is needed.

**Why it was not adopted.** It was the only flow that reduced miners' pay. It would have taken 408,939,198 AGC in year one, when hashrate is thinnest and a rented-hashrate attack is most plausible. Removing it allowed the plain statement that miners keep everything they mine. The accepted cost was a 72 % cut in a city's first-year funding, from 566,619 to 157,680 AGC at 1,000 qualifying cities. The figures are computed.

**What replaced it.** City coins are created beside the block reward, never taken out of it.

**What would reopen it.** A decision to give up the rule that miners keep 100 % of the block reward. Any such proposal must be sized against year-one emission: sizing this one against the tail had understated it 26 times.

**Sources.** ARCH-7; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/architecture.md` §10.3.

## ECO-2: Eligibility tests for receiving the city mint

**Status.** Removed, 2026-08-22.

**What it was.** Several conditions on receiving the yearly mint: a minimum recent inflow and a cap on the subsidy (`SUBSIDY_MIN_INFLOW`, `SUBSIDY_CAP`), and later a rule that a city which had not recently paid anyone lost its share to miners.

**Why it was considered.** To keep new coins away from dormant cities and to stop an attacker thinning everyone's share by activating empty ones.

**Why it was not adopted.** Passing the payment test needed a payout, and a payout needed twenty members with three months' standing. At genesis nobody has that, so all 157,680,000 AGC a year would have gone to miners. The gate also gave one mechanism two jobs, creating money and deciding who deserved it, and removed the visible waiting balance meant to encourage a community to organise. Once every city was paid without conditions, the dilution attack had nothing left to act on.

**What replaced it.** Unconditional entitlement for every roster city.

**What would reopen it.** The record names no trigger. Its lesson is that solving dormancy inside the mint made something worse each time; see EARTH-1.

**Sources.** ARCH-7, EARTH-1; `archive/eras/monero/Purpose.md` §4.1, `archive/eras/monero/Earth-as-a-mechanism.md` §2, `archive/eras/monero/rejected-ideas.md`.

## ARCH-12: Sharing the city mint by lifetime-inflow bands

**Status.** Rejected, 2026-08-11.

**What it was.** Group cities by the demurrage they had collected over their lifetime and give each band a different fraction of the yearly mint.

**Why it was considered.** Banding compresses the gap between large and small cities compared with a proportional split, which gives a new city nothing.

**Why it was not adopted.** It still ranked cities by economic throughput, which the founding principle of the time refused. Equal division also removed the cliffs at the band edges and the constants that set them.

**What replaced it.** Equal division, then a fixed equal amount for each city (ECO-4), then population zones from 2026-09-18 (D-9). Today's amounts therefore do differ between cities, by regional population, land and GDP, but never by how much money moves through the city.

**What would reopen it.** The economy design is recorded as final (D-13), so only an explicit new decision by the founder reopens it; after genesis it would also be a hard fork.

**Sources.** ARCH-12, D-9, D-843; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/architecture.md` §10.4.

## PURP-1: Not creating a dormant city's share at all

**Status.** Rejected on 2026-08-15 and superseded by D-13 on 2026-09-18, which reached a similar result by a different route.

**What it was.** Simply not mint the yearly share of a city that has not organised.

**Why it was considered.** It avoids coins sitting unused in a treasury that nobody can spend.

**Why it was not adopted.** At the time the share was meant to be created in every case. Declining to mint it would have made the monetary schedule depend on how many towns had organised twenty people, a supply curve nobody could forecast.

**What replaced it.** Since D-13 the entitlement accrues to every city by formula, and coins are created only when the city pays someone. An unspent entitlement therefore creates no coins, but it is never lost or given to anyone else. Published supply figures are ceilings for that reason. The newer decision wins over the 2026-08-15 reasoning.

**What would reopen it.** Nothing further is proposed.

**Sources.** PURP-1, D-13; `archive/eras/monero/rejected-ideas.md`, `docs/economy.md`, `docs/decisions/open-questions.md` Q-C21.

## PURP-2: Withholding the mint until a city has a member quorum

**Status.** Rejected as impossible to build. The entry gives no separate date; the section it belongs to was decided on 2026-08-15 and retired on 2026-08-22.

**What it was.** Give no share to a city whose social-layer community had fewer than twenty established members.

**Why it was considered.** It is the direct way to say that only organised cities should receive money.

**Why it was not adopted.** Membership exists only on the social layer. Consensus must not learn it, both for privacy and because every node must reach the same answer from the block alone.

**What replaced it.** A test on the public outflow counter, which was removed in turn (ECO-2). There is no condition today.

**What would reopen it.** The record names no trigger. The obstacle is structural: it would need membership data in consensus.

**Sources.** PURP-2, ARCH-5; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/Purpose.md` §4.1, `archive/eras/monero/architecture.md` §7.7.

## ECO-3: One yearly pot divided by the number of cities

**Status.** Superseded, 2026-08-28.

**What it was.** The city stream was a fixed total, 157,680,000 AGC a year (one year of the tail emission of that time), divided equally among the roster cities.

**Why it was considered.** It gave a simple rule: together, cities receive what miners receive.

**Why it was not adopted.** Admitting a city diluted every existing one. At 20,000 cities instead of 15,000 each would have received 7,884 AGC instead of 10,512, a cut of 25 %. A currency meant to include every place would have given existing cities a reason to keep new ones out.

**What replaced it.** A fixed amount for each city, 10,512 AGC a year (ECO-4), and later the zones. Today a city added by a Foundation term decision must fit under a fixed yearly ceiling for all cities, so the trade-off exists again in that narrow case.

**What would reopen it.** The economy design is recorded as final (D-13), so only an explicit new decision by the founder reopens it; after genesis it would also be a hard fork.

**Sources.** D-9, D-208; `archive/eras/monero/Earth-as-a-mechanism.md` §0A, `archive/eras/monero/architecture.md` §10.4.

## ECO-4: The same flat deposit for every city

**Status.** Superseded, 2026-09-18.

**What it was.** Every roster city received 10,512 AGC a year regardless of size.

**Why it was considered.** The Monero-era principle was equal division and no ranking of cities.

**Why it was not adopted.** The figure came from one year of Monero-style tail emission divided by 15,000 cities. When the design left Monero for Aleo, which had no block reward for AGC, that derivation no longer meant anything. D-9 replaced the flat amount with zones. It names the new amounts but gives no independent derivation for them, and says so.

**What replaced it.** Zones by population. The equal treatment that remains is of method: every city is measured the same way, and its amount is frozen at genesis.

**What would reopen it.** The economy design is recorded as final (D-13), so only an explicit new decision by the founder reopens it; after genesis it would also be a hard fork.

**Sources.** D-9, D-13; `archive/eras/aleo/phase-1-open-questions.md` Q1, `archive/eras/aleo/phase-1.md` §3.1, `archive/eras/monero/Earth-as-a-mechanism.md`.

## ECO-5: Zones by each city's own population, on 34,100 cities

**Status.** Superseded, 2026-09-18 to 2026-11-13.

**What it was.** Five zones by a city's own population in a GeoNames snapshot, with a floor of 15,000 people and a total of 307,896,000 AGC a year. The zones held 573, 637, 5,067, 8,851 and 18,972 cities, at 60,000, 40,000, 20,000, 8,000 and 4,000 AGC each.

**Why it was considered.** It replaced the flat amount with one that follows population and brought smaller towns onto the roster.

**Why it was not adopted.** The data were not equally reliable. Measured on the file, 64 cities sat exactly on a zone boundary, and 6.0 % of the smallest zone's rows dated from before 2015 against 0.2 % of the largest zone's. GeoNames also listed districts and suburbs as separate places.

**What replaced it.** A roster built first from UN city definitions (D-806, then D-808), with zones set by the population of the region each city serves (D-809). The five amounts were kept as starting amounts.

**What would reopen it.** The economy design is recorded as final (D-13), so only an explicit new decision by the founder reopens it; after genesis it would also be a hard fork.

**Sources.** D-9, D-806, D-808, D-809; `docs/decisions/decision-record.md`, `docs/decisions/open-questions.md` Q-C23.

## ECO-6: The roster of 28,536 cities

**Status.** Superseded, 2026-11-13.

**What it was.** The first UN-based roster: every UN World Urbanization Prospects 2025 city, plus every GeoNames place above 15,000 people that is not part of one. At the zone amounts of the time it totalled 289,100,000 AGC a year.

**Why it was considered.** It replaced the GeoNames list, in which one metropolis could appear as dozens of neighbourhoods.

**Why it was not adopted.** An audit the same day found no exact duplicate but real conflicts, such as nearby UN centres with the same name and towns whose dense core runs into a neighbouring city. A country-by-country pass absorbed 122 entries.

**What replaced it.** 28,414 cities in 210 countries, with unchanged coverage: 92.45 % of world population within 30 km of a roster city, computed on the source grid.

**What would reopen it.** The roster is frozen at genesis. After that only a Foundation term decision, once every 25 years, can add or remove a city.

**Sources.** D-806, D-808, D-208; `docs/decisions/decision-record.md`, `docs/mechanisms.md` §2.

## BSC-3: A higher population floor to make deposits cheaper

**Status.** Rejected as "not a fix"; the neighbouring entries of the same analysis are dated 2026-08-22.

**What it was.** Raise the population floor of the roster from 40,000 to 100,000 people, cutting it from about 15,000 to about 4,400 cities.

**Why it was considered.** The privacy method of the time touched every city's treasury on each deposit, so its size grew with the square of the number of cities.

**Why it was not adopted.** The work fell about 12 times but a transaction would still have needed about 620 MB, and thousands of towns would have lost their place. It reduced a cost that had to disappear.

**What replaced it.** The paying city is declared in the clear, so no proof grows with the roster. The floor could then fall to 15,000 people.

**What would reopen it.** The record names no trigger. The cost it addressed no longer exists.

**Sources.** BSC-3, BSC-4, D-2, D-9; `archive/eras/monero/rejected-ideas.md`, `archive/eras/monero/Block-size-constraints.md` §7.

## ECO-7: Splitting the mint between countries by population and land area

**Status.** Rejected, 2026-09-19.

**What it was.** Share 310 million AGC a year among countries by `w` times population share plus `1 - w` times land share, then divide each country's part among its cities.

**Why it was considered.** To consider land as well as people when dividing the mint between countries.

**Why it was not adopted.** Values of `w` of 0, 0.4, 0.6, 0.7, 0.8 and 0.9 were computed. At 0.4 a resident of Mongolia received 43 times what a resident of Hong Kong did, against 19 times under the zones of that date; at 0 the gap was 4,166 times. The zones already behaved like `w` of about 0.58.

**What replaced it.** The zones stood unchanged at that time. The idea was partly reopened later: since D-843 (2026-11-28) each country's amount is adjusted by population, land and GDP together, with limits on both cuts and increases. The newer decision wins.

**What would reopen it.** Already partly reopened by D-843. The economy design is recorded as final (D-13), so only an explicit new decision by the founder reopens it; after genesis it would also be a hard fork.

**Sources.** D-15, D-843; `docs/decisions/decision-record.md`.

## ECO-8: A flat 9 % cap on any country's share

**Status.** Superseded, 2026-11-13 to 2026-11-28.

**What it was.** No country could receive more than 9 % of the yearly mint, and the excess was not created. Only China (scaled by 0.472401) and India (0.453869) were affected. The total was 229,836,200 AGC a year.

**Why it was considered.** Without a cap the two most populous countries would have taken about a third of the mint.

**Why it was not adopted.** Two weeks later the founder judged a flat cap unfair, since it ignored land and economic output and did nothing between capped and uncapped countries.

**What replaced it.** D-843: a score from land and GDP per person moves a country's amount by between 0.5 and 1.5 times, a cut never reaches a country's first 2,000,000 AGC, and the ceiling itself is `9 % x min(1, 1/2 + L/(2P))`, where `L` and `P` are the country's shares of world land and population. The excess is still not created. The total is 236,732,605 AGC a year.

**What would reopen it.** The economy design is recorded as final (D-13), so only an explicit new decision by the founder reopens it; after genesis it would also be a hard fork.

**Sources.** D-809, D-843; `docs/mechanisms.md` §2, `docs/decisions/decision-record.md`.

## ECO-9: Other zone and cap rules weighed with D-809

**Status.** Rejected, 2026-11-13.

**What it was.** Zones on each city's own population; zones on a wider population given to the nearest or the largest city; amounts by square root or by the largest exponent the budget allowed; a 9 % cap with the excess shared among other countries; a 10 % cap; a total cap of 300 million AGC.

**Why it was considered.** They were the candidates for a rule that favours small cities per person while limiting the largest countries.

**Why it was not adopted.** Own population mixed figures from different sources. Sharing the excess would have raised the two smallest zones everywhere else, whose amounts were meant to stay fixed. The 10 % cap was considered and refused in favour of 9 %. The 300 million cap was met by the chosen total. For the remaining rules the record lists them as rejected and gives no separate reason.

**What replaced it.** The region-population ladder of 3,000,000, 1,000,000, 300,000 and 100,000 people, with fixed amounts per zone.

**What would reopen it.** The economy design is recorded as final (D-13), so only an explicit new decision by the founder reopens it; after genesis it would also be a hard fork.

**Sources.** D-809; `docs/decisions/decision-record.md`.

## ECO-10: Other country adjustments weighed with D-843

**Status.** Not adopted, 2026-11-28.

**What it was.** Four alternatives: a ceiling of half the average of population share and land share for every country; the same formula for India and China only; a "gentle" version with only a quarter adjustment; and a protection of the first 2,000,000 AGC that blocked increases as well as cuts.

**Why it was considered.** To find a rule that lowers the largest shares without punishing most countries.

**Why it was not adopted.** The first formula summed to 47.3 % of the mint and cut 187 of 210 countries. The last denied any increase to 84 countries above the average. The record gives no separate reason against the two-country rule or the gentle version.

**What replaced it.** The adjustment described in ECO-8. It raises 95 countries, lowers 17 and leaves 98 unchanged, computed exactly from World Bank data frozen on 2026-11-28.

**What would reopen it.** The economy design is recorded as final (D-13), so only an explicit new decision by the founder reopens it; after genesis it would also be a hard fork.

**Sources.** D-843; `docs/decisions/decision-record.md`, `docs/mechanisms.md` §2.

## ECO-11: Correcting or updating a city's zone after genesis

**Status.** Rejected, 2026-09-19.

**What it was.** Re-tier cities as their populations change, read population from a live source, or at least correct a zone later shown to be wrong.

**Why it was considered.** A snapshot taken once ages, and some of its figures are known to be weak.

**Why it was not adopted.** D-9 fixed both the roster and the zones from one named snapshot, with no live population source. D-16 then ruled that a wrong classification is an accepted cost of permanence, and that no correction process exists.

**What replaced it.** Amounts frozen at genesis. There is one later exception: under D-208 the Foundation may set different amounts for a 25-year term, within a fixed total, and with no decision the genesis schedule applies again.

**What would reopen it.** Only a term decision at a 25-year boundary, or a hard fork.

**Sources.** D-9, D-16, D-208; `docs/decisions/open-questions.md` Q-C23, Q-C9, `docs/mechanisms.md` §3.

## ECO-12: A rounded monthly deposit rate

**Status.** Rejected, 2026-09-18.

**What it was.** Store each zone's deposit as a monthly figure and multiply it by the number of epochs elapsed.

**Why it was considered.** Epochs are monthly, so a monthly rate looks natural.

**Why it was not adopted.** Four of the five zone amounts do not divide by twelve, even at nine decimals. Rounding the rate once would repeat the error every month for the life of the chain.

**What replaced it.** The entitlement is computed from the yearly amount and rounded once: `floor(epochs x yearly amount / 12)`. It is exact at every whole year and never accumulates an error.

**What would reopen it.** Nothing. The adopted form is as cheap and is exact.

**Sources.** D-14; `docs/decisions/decision-record.md`, `docs/mechanisms.md` §3.

## ECO-13: Creating each city's deposit as coins when it accrues

**Status.** Rejected, 2026-09-18.

**What it was.** Mint a city's deposit when it falls due, either through a claim transaction for each city or by a scheduled credit.

**Why it was considered.** It makes total supply equal to the sum of what cities are owed, which is easy to state. The first Aleo draft used a claim transaction and a "last claimed" record for each city.

**Why it was not adopted.** The amount owed is a formula of the current epoch, so nothing needs to be claimed, swept or stored. Creating coins on accrual would inflate supply with money nobody has used.

**What replaced it.** Coins are created at payout. Two public figures exist as a result, coins in existence and entitlements outstanding, and any supply statement must say which it means.

**What would reopen it.** The economy design is recorded as final (D-13), so only an explicit new decision by the founder reopens it; after genesis it would also be a hard fork.

**Sources.** D-13; `archive/eras/aleo/phase-1.md` §3.3 and §3.5, `archive/eras/aleo/phase-1-open-questions.md` Q15, `docs/decisions/open-questions.md` Q-C21.

## ECO-14: Miners paid by fees only

**Status.** Superseded, 2026-09-18.

**What it was.** When AGC became its own chain, the first version of that decision (D-8) gave miners no new coins.

**Why it was considered.** Every coin created for miners dilutes every holder, including the value of each city's deposit.

**Why it was not adopted.** With no genesis supply and no block reward, the first coin would have appeared only when a city first paid a worker. There would have been no fees for miners before that, and the first payout could not have paid its own fee.

**What replaced it.** The Monero-style block reward was restored on the same day. The first coins belong to the first miner. The dilution warning is kept on the record as an accepted cost.

**What would reopen it.** The economy design is recorded as final (D-13), so only an explicit new decision by the founder reopens it; after genesis it would also be a hard fork.

**Sources.** D-8, D-10, D-13; `docs/decisions/open-questions.md` Q-C26.

## ECO-15: Premine, genesis endowment or airdrop

**Status.** Rejected, 2026-08 to 2026-09-18.

**What it was.** Give some holders coins at genesis: an allocation to the project, a starting balance for each city (ARCH-5), or an airdrop.

**Why it was considered.** It would have given the chain spendable coins on the first day when miners were to receive none (ECO-14).

**Why it was not adopted.** A premine breaks the fair-launch commitment. An airdrop has to tell people apart, which the design refuses to do.

**What replaced it.** Nothing exists at genesis. The related promise of "no founder reward" was amended on 2026-10-08, because the Foundation mints 3,000,000 AGC a year under the founder's direction. The project states that openly; see [foundation-and-elements.md](foundation-and-elements.md).

**What would reopen it.** The economy design is recorded as final (D-13), so only an explicit new decision by the founder reopens it; after genesis it would also be a hard fork.

**Sources.** D-10, D-13, D-67, ARCH-5; `docs/decisions/open-questions.md` Q-C26, `docs/economy.md`.

## ECO-16: Faster emission: factors 20 and 21

**Status.** Superseded, 2026-08-20 and 2026-09-18.

**What it was.** The emission speed factor sets what part of the unminted supply each block creates. Monero's default of 20 was replaced by 21 on 2026-08-20, and 21 by 22 on 2026-09-18.

**Why it was considered.** Factor 20 was inherited. Factor 21 ended the main curve in year 15, when cities and miners were to begin receiving equal amounts.

**Why it was not adopted.** Faster curves favour whoever is present first. Computed block by block, year one creates 7.27 billion AGC at factor 20, 4.09 billion at 21 and 2.17 billion at 22, and the main curve ends in year 10, 15 or 23. The founder chose 22 so that the tail starts later. The accepted cost is a longer period in which the chain is young.

**What replaced it.** Factor 22. The factor moves only in steps that double or halve the clock.

**What would reopen it.** The economy design is recorded as final (D-13), so only an explicit new decision by the founder reopens it; after genesis it would also be a hard fork.

**Sources.** D-10, D-11; `archive/eras/monero/architecture.md` §10.5, `docs/economy.md` §2.

## ECO-17: A 120-second block with a 600 AGC tail

**Status.** Superseded, 2026-11-13.

**What it was.** Blocks every two minutes, starting at 8,796 AGC and ending in a tail of 600 AGC.

**Why it was considered.** It is Monero's block time, inherited with its emission rule. A 30-second block was considered too.

**Why it was not adopted.** At 60 seconds a typical first confirmation falls from about 83 to about 42 seconds. Thirty seconds gained almost nothing against a 30 % attacker (40 minutes against 41 for a 0.1 % reversal risk) and was estimated to lose about 28 % of blocks. These are model figures; the stale window has not been measured.

**What replaced it.** 60 seconds and a 300 AGC tail, with every yearly amount unchanged (D-805, D-815).

**What would reopen it.** The decision says the target is not reopened once the specification is frozen.

**Sources.** D-805, D-815; `docs/decisions/decision-record.md`, `docs/mechanisms.md` §2.

## ECO-18: Twelve decimal places

**Status.** Superseded, 2026-08-11.

**What it was.** Keep Monero's 12 decimals, so the same integer supply reads as about 18.4 million coins.

**Why it was considered.** It was the inherited setting and needed no change.

**Why it was not adopted.** A typical holder would have owned thousandths of a coin. With 9 decimals the supply curve reads as 18.4 billion, and the mean first-year holding with a billion users would be about 7 AGC (computed on the emission of that time). The integer amounts, and therefore issuance and overflow limits, do not change.

**What replaced it.** 9 decimal places, with one inherited constant for fee rounding adjusted so that its effect stayed the same.

**What would reopen it.** The record names no trigger. The number of decimals is part of the genesis definition.

**Sources.** `archive/eras/monero/architecture.md` §10.0, `docs/economy.md`.

## ECO-19: Coins that expire

**Status.** Superseded early in the Monero-era design; the record gives no exact date.

**What it was.** A coin not renewed before a deadline would have been lost entirely.

**Why it was considered.** The record gives no reason beyond the general aim of keeping money in circulation.

**Why it was not adopted.** The document that replaced it calls the deadline cruel: one missed date cost the holder everything. A small steady loss does the same work without a cliff.

**What replaced it.** Demurrage in the style of the 1932 Wörgl stamp notes: 0.5 % a month, with the value going to a city instead of being destroyed. No coin expires.

**What would reopen it.** The record names no trigger.

**Sources.** `archive/eras/monero/architecture.md` §3.0 and §3.2.

## ECO-20: A yearly loss of exactly 6 %

**Status.** Rejected in the Monero-era design without a date, and confirmed for the Foundation on 2026-10-08 (D-66).

**What it was.** Set the monthly step to 0.5143 % so that twelve steps come to exactly 6.00 % a year.

**Why it was considered.** "6 % a year" was the headline, while 0.5 % a month compounds to only 5.84 %.

**Why it was not adopted.** The simple monthly step was preferred. Later, when 6 % was mentioned for the Foundation, the same choice was confirmed: a different rate would need a second frozen table of decay factors, for no benefit.

**What replaced it.** 995/1000 per epoch for everyone, including the Foundation. Any "6 % a year" is an approximation.

**What would reopen it.** The economy design is recorded as final (D-13), so only an explicit new decision by the founder reopens it; after genesis it would also be a hard fork.

**Sources.** D-66; `archive/eras/monero/architecture.md` §3.1, `docs/decisions/decision-record.md`.

## ECO-21: A floor under demurrage at half of face value

**Status.** Not adopted. It stayed an open question (G2) through the Monero era. The rule frozen on 2026-09-18 contains no floor, and the record gives no separate ruling.

**What it was.** Stop charging demurrage once a coin has fallen to about 50 % of its original amount.

**Why it was considered.** To protect a person who loses a key and recovers it many years later.

**Why it was not adopted.** The record gives no reason. The adopted decay table simply continues to zero, which it reaches after 7,909 epochs, about 659 years. Demurrage is only collected when a coin moves, so an untouched coin is not consumed step by step on the chain.

**What replaced it.** The flat rate with no floor. After 10 years a coin keeps 54.80 % of its value and after 30 years 16.46 % (computed).

**What would reopen it.** The economy design is recorded as final (D-13), so only an explicit new decision by the founder reopens it; after genesis it would also be a hard fork.

**Sources.** D-6, D-7; `archive/eras/monero/architecture.md` §3.3, `archive/eras/monero/roadmap.md`, `archive/eras/aleo/phase-1.md` §0.1.

## ECO-22: Dormancy surcharge: 2 % a month for coins left untouched

**Status.** Removed, 2026-08-15 to 2026-09-18.

**What it was.** A coin not refreshed for more than three months (six from 2026-08-28) lost 2 % a month instead of 0.5 %.

**Why it was considered.** To push idle money back into circulation. It was adopted against the advice of an internal AI-assisted review, with its privacy and cold-storage costs accepted.

**Why it was not adopted.** Any rate that rises with age rewards resetting the age, and a transfer to oneself resets it. Such a transfer cannot be told apart from a payment, so it cannot be forbidden. Computed over a year, a holder who waited owed 14.04 % and one who sent the coins to themselves once, after six months, owed 5.84 %. Every wallet would have automated it.

**What replaced it.** A flat 0.5 % a month at every age. The accepted loss is a weaker push: a year's holding costs about 5.8 % instead of 14 %. A model test, `a_refresh_never_saves_more_than_the_fee_floor`, fails if the surcharge returns.

**What would reopen it.** A way to tell a real payment from a transfer to oneself without damaging privacy. The record regards none as possible.

**Sources.** D-7; `archive/eras/monero/architecture.md` §3.5, `archive/eras/aleo/phase-1.md` §4.2, `docs/design.md` §4.

## ECO-23: Monthly refresh transactions

**Status.** Removed, 2026-09-18.

**What it was.** Each wallet would automatically send its coins to itself about once a month, settling the demurrage owed and restarting the coin's age.

**Why it was considered.** It kept the age small, which kept the arithmetic cheap, and it gave cities a steady income like the monthly stamp on a Wörgl note.

**Why it was not adopted.** It created traffic without use. A billion wallets need 386 transactions a second for upkeep, computed as 7.7 times the whole capacity of Aleo, the base under study at the time, and each one costs the holder a fee merely to keep holding.

**What replaced it.** Demurrage is settled when a coin next moves. Cities receive it in lumps, the exact amount owed is unchanged, and a coin whose key is lost never pays.

**What would reopen it.** Nothing recorded. Under a flat rate a refresh gains the holder nothing, so there is no reason to add one.

**Sources.** D-7; `archive/eras/monero/architecture.md` §3.2, `archive/eras/aleo/phase-1.md` §4.2.

## ECO-24: Computing the decay factor step by step at run time

**Status.** Superseded, 2026-09-18.

**What it was.** Compute the decay factor by multiplying and rounding down once for each month of a coin's age, whenever the coin is spent. A variant capped the number of steps.

**Why it was considered.** It is the literal definition of the rule and needs no stored data.

**Why it was not adopted.** The cost grows with age, so it is highest for exactly the coins the mechanism wants to move. Measured on a local Aleo chain, a settlement with a 2,036-step loop (the longest under the surcharge of ECO-22) cost 164,922 microcredits against 2,139 for a table read, 77 times more, and the flat rate makes the longest loop about four times longer. A full loop inside a circuit ran out of memory. A cap would have kept a worst case of hundreds of steps and added another frozen constant.

**What replaced it.** A frozen table of 7,910 entries (`reference/phase1-math/k_table.bin`, 126,560 bytes), pinned by its sha256 and tested against the step-by-step rule at every entry.

**What would reopen it.** Nothing. The table contains the same numbers.

**Sources.** D-6; `archive/eras/aleo/phase-1.md` §0, `archive/experiments/aleo-upkeep/RESULTS.md`, `docs/decisions/decision-record.md`.

## ECO-25: A faster formula for the decay factor

**Status.** Rejected, 2026-09-18.

**What it was.** Compute `995^n / 1000^n` by repeated squaring and round once at the end, or carry more precision between steps.

**Why it was considered.** It needs far fewer multiplications than the step-by-step rule.

**Why it was not adopted.** Rounding at every step is not the same as rounding once. Computed with exact integers, the results differ by 7 units in 2^64 at 12 months and by 69 at 240 months. The difference is worthless as money but decisive for consensus, because two nodes that disagree by one unit disagree about whether a transaction is valid. The exact form also needs integers of about 79,000 bits for the oldest coins.

**What replaced it.** The frozen table (ECO-24), generated only by the step-by-step rule.

**What would reopen it.** Nothing after genesis short of a hard fork. The table may never be regenerated by another method.

**Sources.** D-6; `archive/eras/aleo/phase-1.md` §0.2 and §0.3, `docs/design.md` §4.

## ECO-26: Floating-point decay

**Status.** Rejected in every version of the design; the record gives no single date.

**What it was.** Evaluate `0.995^n` with an ordinary floating-point power function.

**Why it was considered.** It is the obvious one-line implementation and the way the rule is usually explained.

**Why it was not adopted.** Library power functions differ across processors, compilers and optimisation levels. A difference of one base unit would split the chain.

**What replaced it.** Integer arithmetic only, at scale 2^64, rounding down at every step. The expression `0.995^n` is used for explanation and never in consensus. A wallet or explorer may use it for a rough display, but not to build or check a payment.

**What would reopen it.** Nothing.

**Sources.** D-6, D-7; `archive/eras/monero/architecture.md` §3, `archive/eras/monero/How-to-implement-demurrage-to-the-cities.md`, `archive/eras/aleo/phase-1.md` §4.1.

## ECO-27: Transaction costs paid in another chain's coin

**Status.** Rejected, 2026-09-18.

**What it was.** Run AGC as a program on an existing network such as Aleo, or as a layer above one, and pay that network's fees.

**Why it was considered.** It would have borrowed an existing chain's security and tools.

**Why it was not adopted.** The founder's first priority is that every transaction cost is paid in AGC and to nobody outside AGC; low cost comes second. Measured against the alternatives studied, only a chain of its own passed the first test.

**What replaced it.** AGC's own chain, merge-mined with Monero, with fees in AGC. The accepted costs include dependence on Monero's roadmap and the usual exposure of a young merge-mined chain to large pools.

**What would reopen it.** A change of that first priority. The record names no other trigger.

**Sources.** D-8; `docs/decisions/decision-record.md`, `archive/experiments/aleo-upkeep/RESULTS.md`, `archive/eras/aleo/base-comparison.md`.

## ECO-28: A block width fixed at the maximum, or raised later by fork

**Status.** Rejected, 2026-09-27.

**What it was.** Two alternatives for block size: allow the full ceiling (then 537 MB) from the first block, or start with a small cap and raise it by hard fork.

**Why it was considered.** The first serves any demand at once. The second protects small nodes at launch.

**Why it was not adopted.** A miner pays itself the fees in its own blocks, so fees do not restrain it from filling them. With the ceiling open from the start, a 25 % miner could have imposed an estimated 1.2 TB a year of permanent data on every node. With a scheduled fork, whoever schedules it can slow the chain.

**What replaced it.** A working width that follows the median of recent blocks, as in Monero, below a hard ceiling (now 2^25 bytes).

**What would reopen it.** The record names no trigger. Any proposal must answer the project's rule that node cost may grow only with real use (D-26, invariant I-10).

**Sources.** D-25, D-26, D-815; `docs/fees.md`, `docs/decisions/decision-record.md`.

## ECO-29: Charging block growth against the block reward

**Status.** Superseded, 2026-09-27.

**What it was.** Monero's rule: a block larger than the recent median loses part of its reward, `R x ((W - M)/M)^2`.

**Why it was considered.** It was copied with the rest of the median rule, and it makes needless growth expensive.

**Why it was not adopted.** Monero's fee floats and AGC's is fixed per byte, so the first payment beyond the median would have cost its miner about 500 times its fee at the tail and 7,300 times in year one (derived). The chain would have stayed at 43 payments a block until a hard fork.

**What replaced it.** The penalty is taken from fees, `P = C1 x (W - M)^2 / M`, where `C1` is the fee per byte, and is not paid to anyone. The block reward is never reduced. The accepted loss is that deliberate widening by a majority miner is no longer charged against the reward.

**What would reopen it.** The record notes that a fee market with honest demand has still not been modelled. A reward penalty above the long-term median was priced again in December 2026 and not chosen (D-919).

**Sources.** D-30, D-34, D-919; `docs/fees.md` §4.4, §5.3 and §7.

## ECO-30: Monero's floating minimum fee

**Status.** Not adopted, 2026-09-27.

**What it was.** Enforce Monero's formula, in which the minimum fee per byte rises with the block reward and falls with the square of the block width.

**Why it was considered.** It makes widening a block worthwhile for the miner, so it was one answer to ECO-29.

**Why it was not adopted.** At a 300 KB width a payment would have cost 0.159 AGC at the tail and 2.34 AGC in year one, highest at launch. It adds consensus arithmetic to review. A fee that moves can also rise between the moment a wallet makes its proof and the moment a node checks it. A higher starting width, the other option, would have let anyone impose more storage from the first day.

**What replaced it.** A fixed price for each byte, 894 base units today, and ECO-29's penalty taken from fees.

**What would reopen it.** The record names no trigger.

**Sources.** D-25, D-34; `docs/fees.md` §5.3 and §7.

## ECO-31: Letting the block width surge 50 or 10 times

**Status.** Superseded, 2026-09-27 and 2026-12-11.

**What it was.** How far the short-term width may rise above the long-term median. Monero uses 50. AGC chose 10 in September 2026 and 3 in December.

**Why it was considered.** A larger factor serves a sudden rise in real demand sooner. At 10 the estimate was about 8 million wallets served at once, against about 39 million at 50.

**Why it was not adopted.** The same room can be used without real demand. Going from 10 to 3 cuts the worst-case widening 3.3 times. The accepted cost is slower honest growth.

**What replaced it.** A factor of 3, with a one-year long-term window whose entries move at most 1.7 times. A stricter clamp of 1.2 was rejected because it would have held real growth to about 40 million wallets by year five.

**What would reopen it.** Evidence of real demand held back by the limit, tested against invariant I-10. After genesis it is a hard fork.

**Sources.** D-30, D-31, D-35, D-919, D-920; `docs/fees.md` §1 and §4.4.

## ECO-32: Refusing any fee above the minimum

**Status.** Rejected, 2026-12-11.

**What it was.** Make every payment carry exactly the minimum fee and treat a higher one as invalid.

**Why it was considered.** An unusual fee marks a payment. If every payment paid the same, that small signal would disappear.

**Why it was not adopted.** A higher fee is the only congestion priority, and it is what pays a miner to widen a block beyond about 1.5 times the median. Removing it would reopen the problem that ECO-29 closed.

**What replaced it.** Fees above the minimum stay valid, while the standard wallet pays exactly the minimum and offers no other choice.

**What would reopen it.** The decision was delegated to an internal AI-assisted review, and the founder kept the right to review it before the specification is frozen.

**Sources.** D-923, D-837, D-34; `docs/design.md`, `docs/decisions/decision-record.md`.
