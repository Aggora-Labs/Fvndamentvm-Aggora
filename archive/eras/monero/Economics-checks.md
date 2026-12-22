
> 🜁 **Aleo base change (2026-09-17):** read [`ALEO-BASE-CHANGE.md`](ALEO-BASE-CHANGE.md) before acting on anything here — it is the canonical register of what the move off Monero preserved and what it broke.
>
> ⚠️ **The method survives; every figure derived from a block reward is void.**

This is a growing documentation of different kinds of edge cases, to make the blockchain secure.


1. The demurrage effects should be applied to everyone. Even when a user close of his wallet for 3 years, and comes back 
   to exchange the AGC for another crypto, it should immediatedly transfer the demurraged value in last 3 years to its treasury.

2. In Python, integers can grow infinitely large automatically. In C++, integers have strict boundaries (like uint64_t, which maxes out at $2^{64}-1$). If you accidentally add $1$ to a maxed-out integer, it wraps around to $0$.
   In security-critical code, an integer underflow or overflow can allow an attacker to mint infinite coins out of thin air.Every math operation we write together will require strict, explicit checks to ensure bounds are never crossed.
   ⚠️ **A concrete instance of exactly this.** Each city's cumulative inflow and outflow counters only ever
   rise, and they are *flows*, not balances — the same coins pay demurrage every month forever, so a counter
   grows past the total money supply and keeps going. In `u64` it wraps: a city holding a tenth of all AGC
   after 172 years, half of it after 34. When it wraps, the published balance (inflow minus outflow)
   becomes meaningless, silently, with no error. Note also that the supply cap is not an economic decision at
   all — it is precisely what fits in a `u64`, which Monero reads as 18.4M at 12 decimals and AGC as 18.4B at
   9 (architecture.md §10.0). The same integer, and the same wrap horizons, either way: the counter's ceiling
   and the flow into it are both atomic-unit quantities, so redenominating moves neither. **Cumulative
   counters must be `u128`.** Amounts and outputs stay `u64`. (architecture.md §5.5, §14)
   📝 **Now written up as a policy — architecture.md §15, marked DRAFT** (it was corrected three times under
   review and has not been checked by anyone else, so read it with that in mind). The rule is: use 64 bits **only** where the
   protocol itself forbids anything bigger — that is, a single coin amount, because the range proof it
   carries mathematically cannot express a larger number. **Every total made by adding amounts up gets 128
   bits**: total supply, a city's balance, the cumulative counters.
   ⚠️ The tempting shortcut — *"a balance can't be bigger than all the money that exists, and all the money
   fits in 64 bits"* — **is false, and it is the trap.** Because the tail reward never stops, the number of
   coins passes that 64-bit ceiling and keeps rising forever: **in year 10** counting `X`, or year 18 if you
   look only at what miners are paid (was year 6 / year 11 before `EMISSION_SPEED_FACTOR_PER_MINUTE` was
   decided at 21 — architecture.md §10.5, 2026-08-20). (`X` is minted alongside mining and is not counted in the node's
   emission figure, so reading the emission table as "the supply" is wrong by eight years, not five, now.) A total has no
   ceiling at all, and "it looks small today" is not a reason to make it small. Three things here are easy to get
   wrong and expensive to fix later. First, a `u128` that is **stored or sent over the
   wire** must be written as two ordinary 64-bit halves using the code Monero already has for this, never as
   a raw 128-bit value — the compiler quietly refuses 128-bit integers in the existing write routine
   depending on which language-standard flag the build happens to use, and the type does not exist at all on
   Microsoft's compiler. A stored format also cannot be changed later without a migration, so it is worth
   settling before the first one is written to disk. Second, **widening a type breaks the safety checks
   written for the old width**: the
   block reward is computed as `MONEY_SUPPLY − already_generated_coins`, which would wrap to an enormous
   number if the second ever exceeded the first — a cap is what prevents it, and that cap must not be
   removed just because the type got bigger. That is this very item's failure, in the one place it would
   mint coins from nothing.

3. If a wallet has 0 AGC, nothing is transferred to the city treasury.

4. No Outsider can see, which wallets fund the demurrage to a particular city treasury.

5. If the social layer is banned, the chain must be able to follow it to a Telegram group, an onion site, or any
   other peer-to-peer mirror. This works only because the chain anchors the platform's *public key*, not its
   address: an attestation is trusted because it is signed, never because of where it was downloaded from.
   Seizing a domain, or Telegram banning a group, must cost nothing and require no vote — clients just use the
   next transport. Only replacing the platform key itself is slow and multisig-gated. (architecture.md §9.2)

6. Every city's treasury must be publicly auditable — anyone can read from the blockchain how much demurrage
   that city has collected, without asking permission and without trusting Aggora. But this is a *lifetime
   odometer of money raised*, never a spendable balance: it only goes up, and a payout never adjusts it.
   The moment a published number goes *down*, the amount of that payout is public — and since Aggora already
   announces who earned what, the two match up and the recipient is exposed. Outflow stays hidden forever, at
   any batch size. (architecture.md §5.5, docs/city-treasury.md)
   ⚠️ **REVISED — see item 8. Outflow IS now published.** The reasoning above is kept because it is still
   why the batching gate exists, but the conclusion "outflow stays hidden forever" no longer holds.

7. Value raised by one city never becomes value spendable by another. A resident only accepts demurrage because
   it funds *their* community; the moment it can leak to another city, it is just a tax. This is why the city
   treasury itself pays no demurrage — the honest version of "use it or lose it" would move a stagnant city's
   money to an active one, and that is forbidden. (docs/city-treasury.md §0, §6)
   ⚠️ Note: §8.2 small-city pooling currently breaks this rule and is unresolved (gate G13).

8. A city must be able to read from the blockchain alone both how much it has *raised* and how much is *left
   to spend* — without permission, without trusting Aggora, and still working if Aggora is gone forever. So
   the chain publishes two counters: cumulative in and cumulative out. The balance is their difference.
   The danger is not publishing the totals — it is publishing them *too often*. Neither counter may ever move
   on a single payout: inflow is published once per 5-day window, and outflow moves only when a global payout
   batch releases (§5.6). If a number moved per payout, subtracting two readings
   would give that payout's exact amount, and since Aggora already announces who earned what, the recipient
   would be exposed. **Aggregation is the protection; secrecy of the total is not.**
   This also removed the hardest cryptographic problem in the project: with both numbers public, consensus
   checks "is there enough left?" by comparing integers instead of proving it about a balance nobody can
   open. (architecture.md §5.5, docs/city-treasury.md §4)

9. Payouts from every city are released together in one chain-wide batch, never city by city. Whoever is paid
   alongside you is your anonymity set, and a city on its own may have only one person to hide among — so
   pooling every city protects the smallest communities most. No money crosses a city boundary; only the
   timing is shared. A batch releases once enough payouts have gathered *or* once a timeout expires, whichever
   comes first: without the timeout, one abandoned task would freeze everyone else's money indefinitely, which
   is an attack, not an inconvenience. A smaller batch is weaker privacy, but a frozen payout is worse.
   ⚠️ Because filling the batch faster releases your own money sooner, nobody may verify a task while they
   have a payout waiting in it — otherwise verifiers are paid to approve sloppy work.
   (architecture.md §7.6, docs/city-treasury.md §5.6)


10. Once a task is approved on Aggora, the recipient must have the full amount within seven days — capped as
    2.5 days waiting in the payout pool plus 4.5 days of streaming. But the city treasury is NOT debited at
    approval, even though that would keep the books instantly accurate: a balance that moved on every single
    approval would publish that payout's exact amount to anyone who subtracts two readings, and Aggora already
    announces who earned what. The money is debited when the batch releases; "already spoken for" is tracked by
    Aggora as committed-but-unpaid, and a city budgets against that figure rather than the raw balance.
    (architecture.md §7.6.3, docs/city-treasury.md §5.6.8)

11. Aggora must never learn which coin on the blockchain belongs to which member. It is not enough to promise
    not to write it down: the old design had the worker hand Aggora the very key the money would be paid to,
    and "don't store it" is a policy an operator can break, a hacker can bypass, and a court can override —
    and open-sourcing does not help, because you can audit published code but not the code a server actually
    runs. So the platform now signs a *blinded* credential: it approves the payment without ever seeing where
    it goes. The wallet registers destinations on the chain weeks in advance, mixed in with its ordinary
    monthly traffic, so nothing on-chain ever happens at the same moment as anything on Aggora.
    ⚠️ Two consequences to accept: the claim must prove ownership rather than reveal it, or anyone watching
    could copy it and redirect the money to themselves; and because nobody can trace an anonymous claim, a
    payout stolen via a hacked Aggora account can never be recovered. Tell users that plainly.
    ⚠️ Also: a stolen Aggora password must not be enough to steal a payout. At the moment a task is
    the worker *bids*, his wallet sends a work key with the bid and keeps the private half; the payout can
    only be requested by signing with it. And he must check the bound key really is his before he starts
    working. Someone with a stolen login can still win that binding and *block* the task — but blocking is
    not stealing: nothing moves, the binding cannot be overwritten, and the fix is for governance to re-allot
    the task once the account is recovered. Losing a week is survivable; losing the money is not.
    (architecture.md §7.3, §7.3.1, §13 Q16)

12. Payouts are released in batches so nobody can tell which coin is whose — but that only works if the batch
    contains *other people's* payouts. If an attacker manufactures six fake ones, the seventh is yours by
    subtraction, and Aggora already announces who was approved. Everyone being anonymous does not save you
    here; it is exactly what makes the elimination work.
    Manufacturing a fake payout is not free — it needs a task, a won bid, and three or four verifier
    approvals. But that is a cost paid *once*: an attacker keeps half-finished fake tasks ready and pushes
    them through when a target appears. It is hard in a lively city where honest members do the verifying,
    and easy in a quiet one the attacker has filled with sockpuppets — the same small communities that are
    already the weakest case.
    So verifiers must be drawn at random from people who have actually been part of that city for a while,
    never from anyone the worker chooses. Then filling a quiet city with fake accounts stops being free.
    (docs/city-treasury.md §5.6.7, gate G16)

13. A city's treasury starts collecting from day one, but cannot pay for anything until the city has 20
    members who have each been there at least three months. Below that it just sits and grows.
    The point is not the number, it is the crowd. With five members the same three people verify every task,
    and "pass mine and I'll pass yours" becomes the norm without anyone intending it — that is how honest
    work quietly stops mattering. Twenty people, drawn at random, cannot rely on each other that way.
    The three-month rule is what makes the number safe. Twenty accounts are free; twenty accounts that have
    each been around for a quarter of a year are not — an attacker would have to decide to attack three
    months in advance and keep up the pretence, and could never do it on demand when a target appears.
    ⚠️ Say it as a quorum ("Halle needs 20 active members before it can fund tasks"), never as a countdown
    to unlocking money. Same rule, and only one of the two survives being quoted by a hostile journalist.
    Note also that none of this touches the blockchain: the platform simply does not issue a payment
    credential for a city below quorum, so nothing can be released and no consensus rule is needed.
    (architecture.md §7.7, docs/city-treasury.md §5.7)

14. City treasuries are funded from three places, and they are deliberately different in kind.
    First, demurrage — money that already exists, moving from holders to their own city. That is the Wörgl
    bargain and it is the only one that funds a city from its own circulation.
    ~~Second, a share of the block reward in the early years (`s`).~~ ⛔ **`s` REMOVED 2026-08-21** — miners keep 100% of what they mine (`architecture.md` §10.3). A large share of all AGC — 22.2%, down from
    39.4% since `EMISSION_SPEED_FACTOR_PER_MINUTE` was decided at 21 (architecture.md §10.5, 2026-08-20) — is
    minted in year one, so this is large exactly when a new city has nothing — but it comes out of the miners'
    reward, and a young chain with thin hashrate is when a 51% attack is cheapest. So it **ends when the main
    emission curve does**, around year fifteen now (was year ten), rather than taxing security forever for a
    shrinking benefit.
    Third, `X` — an amount equal to the tail emission, minted fresh each year and given to cities, with miners
    keeping every coin of their own reward. From year fifteen the rule is one sentence: *cities collectively
    receive what miners receive.*
    ⚠️ Only `X` creates new money *(and since 2026-08-21 it is also the only protocol flow to cities — `s` was removed, so there is no redirect left to explain)*. And
    `X` is a fixed amount, not a percentage — so it shrinks as a share of the money supply over time, though
    less sharply than before the factor-21 decision (3.7% in year one, settling at exactly 50% of new supply
    every year from year fifteen on, since main emission and `X` are then both 157,680,000/yr) instead of
    compounding. A percentage-based mint would have grown the supply to 6.1 trillion in a century; this one
    reaches **48.23 billion** *(⚠️ 2026-08-22: includes Fire; 47.23B before it)* *(was 48.39B at factor 20; the doc previously read "six billion... 48 million" here —
    a pre-existing units error, corrected while updating for factor 21, not otherwise related to it)*.
    (architecture.md §10.3, §10.4)

15. Founding a city early is worth materially more than founding one later, and that must be said out loud.
    Because the emission curve is steep — 22.2% of all AGC in year one (was 39%, before the factor-21 decision,
    architecture.md §10.5) — the early subsidy is large and fades fast: at 1,000,000 qualifying cities a city
    gets about 567 AGC in year one and **157.68** from year fifteen onward, a **3.6x** difference *(⚠️ corrected 2026-08-22: this read "173 … a 3.3x difference". 173 is not reproducible from any published table — year 15+ is `X` alone, 157,680,000 ÷ 1,000,000)*. ⛔ **And with `s` removed 2026-08-21 this whole comparison is HISTORICAL: `X` is flat forever, so a city receives 157.68 in year one and 157.68 in year five hundred — the funding fade is 1.0x, not 3.6x** *(architecture.md §13
    Q9 found and corrected two pre-existing errors here — a caption that said 1,000 cities when the arithmetic
    was always 1,000,000, and a comparison that mixed `s`+`X` against `X` alone; this is the corrected,
    like-for-like figure)*. Measured over the first fifteen years of a city's own life, one founded in year ten
    collects roughly 64% of what a year-one city collected (was 57%). It compounds too: an early city reaches
    the 20-member quorum sooner and starts spending sooner.
    This is defensible — people who join an unproven chain carry the risk, and every emission curve rewards
    them for it. It is not defensible if a city founded in 2035 has to work it out for themselves.
    (architecture.md §13 Q9, §10.0)

16. The launch date must be announced publicly *before* the chain starts, and the genesis block must contain
    something from the outside world that nobody could have known in advance — a recent Bitcoin block hash,
    for example.
    The reason is that whoever mines first, alone, wins everything. Difficulty simply drops until it matches
    however little computing power is present, so a single ordinary laptop mining by itself takes 25 million
    AGC in a day, 745 million in a month — **4% of every AGC that will ever exist.** No wealthy attacker is
    needed. The most likely way it happens is the founder testing the chain and keeping coins that were never
    meant to be a stake.
    Announcing the date fixes who *knows*, and that is the fairness part. But an announcement on its own is
    only a promise: the timestamps inside blocks are written by whoever mined them and can say anything. So
    the chain cannot prove its own age. Embedding something unpredictable from the outside world can —
    "this chain did not exist before Bitcoin block N" is a fact anyone can check, forever.
    ⚠️ It has to go in when the genesis block is created. There is no way to add it later.
    ⚠️ And be honest about what it does not do: it does not stop someone with more computing power from
    winning more coins on day one. That is just mining working correctly. It makes everyone start from the
    same information — not from the same result. (architecture.md §10.5, §13 Q9)

17. Your wallet should tell you how much demurrage you have paid — a running total, and which city it went to.
    Wörgl worked partly because you *watched yourself* buy the stamp every month. AGC does the same thing
    invisibly in the background, so the money leaves and nobody ever sees it go. Showing the total puts the
    stamp back. It also completes the picture: the chain already publishes what a city *raised*, but not what
    *you* put in. And people will need the number for tax.
    Nothing new has to be built into the blockchain for this. The wallet already works the figure out every
    time it pays demurrage, and it can rebuild the whole history from the seed alone if the wallet is lost.
    ⚠️ But it must stay a number you show *yourself*, and never one that earns you anything. It is produced
    by software you control, so anyone can make it say whatever they want. That is harmless while nothing
    depends on it — and the moment it buys standing, reputation, or a vote, it becomes worth faking and costs
    nothing to fake.
    ⚠️ The blockchain must never check it either, and that is not a limitation but a protection. To prove
    what you paid, you would have to point at all the coins that were yours — which is exactly the link the
    whole design exists to break. And anything the chain checks is public, so the number would become a
    permanent public statement of how much you hold and how long you have held it.
    ⚠️ For the same reason, never build a "share your contribution" feature. Individual figures add up to the
    city total, and in a small city publishing a few of them tells an observer what the rest must be.
    (architecture.md §3.4, §14)

18. A pension for the city's older members, paid out of its demurrage, is **not possible** — and it is worth
    knowing why, because it is the first thing most people will ask a community fund to do.
    The obvious way to decide who qualifies is the wallet's own record of demurrage paid (item 17). That does
    not work: the wallet is software you control, so the number can say anything, and the blockchain cannot
    check it without linking all your coins together and publishing how much you hold.
    But fixing that would not help, and this is the part worth remembering. Two other walls stand behind it,
    each on its own enough. First, a pension needs to know **who is old** — and that is an identity document,
    which this project refuses to ever hold. A stolen list of privacy-coin users is bad; the same list with
    everyone's date of birth attached is far worse. Second, paying people simply for *being* someone — rather
    than for doing something — turns the 20-member quorum into a recruitment drive, and since wallets are free
    and cost nothing to create, per-person payments are farmed by whoever makes the most of them.
    So do not go looking for a better way to prove contribution. Contribution was never the thing standing in
    the way.
    ✅ **What does work:** money reaches people through tasks, so a city can simply decide that the tasks it
    funds include ones its elders can do — teaching, mentoring, advising, keeping the local history, running
    the community itself. And for someone genuinely unable to work, the city can make the *care* the task:
    "look in on Mrs Schmidt every week" pays the person doing the looking-in. The money still gets to where it
    is needed, and the chain never learns anyone's age.
    ⚠️ Be honest about what this loses. A pension would pay automatically; this only happens if the city
    chooses to make it happen, and it ties income to standing in the community — so the isolated person, who
    is exactly who a pension was for, may still get nothing. That cannot be fixed in the protocol.
    (docs/city-treasury.md §6.1.1, architecture.md §3.4, §14, N-6)

19. A second, parallel blockchain that records "this wallet paid this much demurrage" is **not possible**, and
    the problem is not the second chain — it is the words *this wallet*.
    There is no such thing as a wallet identifier here. Every payment lands on a brand-new one-time address,
    so nothing ties your transactions to one another. That absence is the foundation the whole coin stands on.
    To write down "wallet W paid X" you first have to *invent* W and stamp it on your transactions — and from
    that moment everything you ever do is tied together. The second chain is beside the point; the identifier
    is the entire cost.
    And demurrage does not merely hint at how much you hold, it gives the exact number. One month's demurrage
    is half a percent of your balance, so multiplying it by two hundred *is* your balance. Publishing the one
    publishes the other. It also reaches backwards: because every coin gets touched about once a month, within
    a few weeks your whole balance has passed through a stamped transaction.
    There is no clever middle version either. If the records can be read, they expose everything. If they
    cannot be read, nobody can check them, so it is just the wallet's own private note-keeping with an entire
    blockchain bolted on. And if only certain officials can read them, that is the surveillance list this
    project exists to never hold.
    ⚠️ Remember too that a blockchain is the worst place to put a mistake. A bad database row can be deleted;
    a bad blockchain record is permanent, copied everywhere, and applies to everyone already in it.
    ✅ **The general test, worth applying before designing anything:** does this need a lasting name for a
    wallet, or someone else to confirm a per-wallet number? Then it cannot work here, no matter where the data
    is kept or how it is encoded. What *does* exist: the chain already publishes what each city has collected
    in total (item 8), and your own wallet can tell you what you personally paid (item 17). The only missing
    piece is proving your number to someone else — and that is deliberate, not an oversight.
    (architecture.md §3.4.1, §3.4.2, §14)

20. A city treasury must not become a hoarding ground either. So a slice of it — everything above a certain
    size — is drained away slowly, about **2% a year**, and handed to miners through a mechanism called
    **Air**.
    ⚠️ **But only from a city that has actually paid someone at some point.** This turned out to be the most
    important part of the whole rule, and it was nearly missed. A city below the 20-member quorum *cannot*
    pay anyone — that is the design. So its treasury filling up is not greed, it is a **locked door**.
    Draining a locked city does not give its residents their money back; it sends it to miners and it is gone
    forever. Run the village to the end and the difference is stark: without a drain, 1000 AGC sits frozen in
    the treasury, still the city's if the door ever opens. With an ungated drain, all 1000 has left the
    village permanently. **A drain without the gate turns "frozen" into "confiscated."**
    So the test is simply: *has this city's spending counter ever moved?* Never paid anyone → never drained.
    That question can be answered from what the chain already publishes (item 8), so it needs nothing new.
    ⚠️ Be honest about the price of the gate: the worst case — the locked city swallowing everything — is now
    deliberately left alone, so the drain no longer fixes it. What it does fix is the milder case of a city
    that *can* spend but sits on years of income.
    ⚠️ And it does **not** rescue a treasury captured by a faction. Someone who can already spend just spends
    faster; someone holding it hostage is *helped*, because the hostage dies sooner. Stopping capture is about
    who is allowed to be a verifier, and that lives on the social layer.
    Why 2% and not the 20% first suggested: this money becomes miners' income. At 20% it would have been three
    to six times the tail reward — the security budget would have depended mostly on how badly cities behaved.
    At 2% it stays at or below the tail reward, and costs a city about an eighth of what it raises.
    A city locked for fifteen years starts draining the moment it makes its first payment. At 2% that first
    year's drain is about a sixth of what the city itself spends that year, so it is a slope rather than a
    cliff — but it is a real reason the rate must stay small.
    ⚠️ **Air is not a city.** No members, no vote, no share of the yearly minting, and nobody can send
    demurrage to it. It is a pipe, not a place.
    **How much may a city hold before the drain starts?** Five years of its own income — counting everything
    it receives, demurrage plus the yearly minting. Think of the cap as answering "how many years of income
    are you sitting on?" rather than as an amount of money, because that is the only version that works for
    both a village and a metropolis.
    ⚠️ The non-obvious part: **the cap has to be lower than what a healthy city naturally keeps, or the rule
    never does anything.** A city that spends a tenth of its treasury each year naturally ends up holding ten
    years of income — so a ten-year cap would exempt it completely. At five years, any city spending a fifth
    of its treasury annually is untouched, and the cost only appears below that.
    ⛔ **We considered a simpler-sounding rule — "spend at least 70% of your income each year or be drained" —
    and rejected it.** It sounds stricter and is actually weaker: a rule about how fast money piles up never
    puts a ceiling on the pile. The cap does the same job better — to stay under five years of income you must
    spend a fifth of your treasury a year, which in the long run means spending everything you receive.
    Full record: docs/rejected-ideas.md → AIR-1.
    (architecture.md §5.9, §14; docs/city-treasury.md §6.6)


    **When does Air actually start taking anything?** Only when *both* things are true: the city has paid
    someone at least once in its life, and it is holding more than five years of its own income. If either is
    false, nothing is taken at all.
    Take the worst case — a city with 100,000 a year of income that makes one payment in its first year and
    then stops spending completely. Nothing is taken for five years. In year six it loses 2,000. By year
    fifteen it is losing about 18,000 a year — while still sitting on fourteen years of income.
    So: a city that spends what it receives is never touched. A city spending a fifth of its treasury each
    year is never touched. A city that has never been able to pay anyone is never touched. Only a city that
    *can* spend, *has* spent, and is sitting on more than five years of income ever loses anything — and then
    only 2% of the part above five years.

> ⛔ **Ideas this document rejected live in [`rejected-ideas.md`](rejected-ideas.md)** — the reasoning that killed each one, so none is re-proposed without it.
