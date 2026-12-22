# Purpose — why AggoraCoin mints equally to every city

> 🜁 **Aleo base change (2026-09-17):** read [`ALEO-BASE-CHANGE.md`](ALEO-BASE-CHANGE.md) before acting on anything here — it is the canonical register of what the move off Monero preserved and what it broke.
>
> ✅ **Unaffected.** The purpose was never base-dependent.

> ⛔ **Ideas this document rejected live in [`rejected-ideas.md`](rejected-ideas.md)** — the reasoning that killed each one, so none is re-proposed without it.

> **Scope:** the intent behind the distribution rule, and what that intent commits
> the protocol to. This document states *why*; the mechanisms live in
> [`architecture.md`](architecture.md) §10.3–§10.4 and
> [`city-treasury.md`](city-treasury.md) §3.
> **Status:** binding as intent. It **changes** `city-treasury.md` §3.7, which
> previously named milestone-band allocation as the intended shape and explicitly
> set equal division aside.
> **Last updated:** 2026-08-11

---

## 0. The principle

**Every place on Earth is valued the same. The protocol therefore mints the same
amount to every qualifying city, and never ranks one against another.**

> ### ✅ 2026-08-28 — **the mechanics were made to agree with this sentence**
>
> ⛔ **Until today, `X` was a fixed pot divided by `N`, so admitting a new city DILUTED
> every existing one** — ***giving every city a direct financial reason to keep new places
> out, in a currency whose founding principle is inclusion.***
>
> ✅ **`X` is now PER-CITY: 10,512 AGC/yr, fixed, and `X_total = 10,512 × N`.**
> ***Admitting a city costs existing cities nothing.***
>
> 📐 ***A currency whose stated principle is inclusion, and whose mechanics penalise it,
> will resolve that contradiction in favour of the mechanics.*** **Canonical:**
> [`Earth-as-a-mechanism.md`](Earth-as-a-mechanism.md) §0A.

This is a statement about what AGC refuses to encode. A protocol that pays cities
in proportion to their economic throughput has decided that a wealthy district is
worth more than a poor one, and that a large city is worth more than a small one.
It would be reproducing, in consensus code, exactly the concentration that makes
the money supply useless to most places. AGC declines to hold that opinion.

> ### ✅ 2026-08-28 — **and as of today the claim is CHECKABLE, not merely asserted**
>
> The Adversary made this argument in the room the day the founder published the demurrage
> destination city (`architecture.md` §4.3.1), **and it runs the opposite way to how
> transparency usually scores in this project:**
>
> ⛔ **With hidden destinations, "every place on Earth is valued the same" is
> unfalsifiable** — 15,000 opaque counters and a promise. ✅ **With the destination
> declared, anyone can verify it from the chain: Lagos and Zürich, same tag, same
> treatment, no permission and no trust in Aggora.**
>
> 📐 **Transparency here is a purpose *feature*, not a purpose cost** — a rare case in
> this corpus, and the reason the Adversary withdrew his objection rather than merely
> being overruled. *(What the change does NOT touch: the payer stays hidden — stealth
> addresses, ring signatures and hidden amounts are all untouched.)*

The chain cannot see wealth, population, GDP, or importance — and it must not
acquire the ability to. What it can see is whether a city is *active*: whether
real demurrage is flowing from real holdings. That is a **threshold**, not a
ranking. A city is either participating or it is not, and every participating
city is worth the same.

> This sits directly on [`city-treasury.md`](city-treasury.md) §0's invariant —
> value raised by a city belongs to that city permanently. §0 says a city's *own*
> demurrage never leaves. This document says the *minted* stream never arrives
> unevenly. Together: what you raise is yours, and what the protocol creates is
> shared in equal parts.

---

## 1. What this means mechanically

§10.4's `X` — a permanent stream equal to tail emission, the mechanism named
[**`Earth`**](Earth-as-a-mechanism.md) since 2026-08-22 — divides **equally among
all ~15,000 roster cities**, and since 2026-08-21 it is **the only protocol flow to
cities** (§10.3's `s` was removed; miners keep 100% of what they mine).
⛔ **Qualification was REMOVED entirely on 2026-08-22.** It once required recent
inflow above ~~`SUBSIDY_MIN_INFLOW`~~ and a treasury below ~~`SUBSIDY_CAP`~~; **both
constants are gone.** Earth mints to **every city on the ~15,000-city roster,
unconditionally** — nothing about eligibility is geographic, demographic,
discretionary, **or conditional at all.** Reasoning and costs:
[`Earth-as-a-mechanism.md`](Earth-as-a-mechanism.md) §2.

⛔ **§4.1 below was RETIRED on 2026-08-22** — it was the last condition on receiving,
and while it stood the word *"unconditionally"* was false. **Every roster city now
receives, always, and keeps it.** ⚠️ Its replacement, [the removed **Earth reclaim**](rejected-ideas.md#earth-1),
was **removed the same day**: AGC tried withholding the mint and then reclaiming it, and
**kept neither.** A dormant city's share accumulates in its own treasury indefinitely.

> ### 🜃 **10,512 AGC per city, per year, forever** — `157,680,000 ÷ 15,000`
> Every roster city. **One number, because `N` is the roster and the roster is fixed.**

⛔ **The table below is HISTORICAL twice over** — `s` was removed 2026-08-21, and
qualification was removed 2026-08-22, so there is no longer a *qualifying set* whose
size the per-city figure depends on. Kept because `N`-dependent figures are cited
across the corpus and a reader needs to know where they came from:

| ~~Qualifying cities~~ | ~~`X` per city/yr~~ | ~~Year one, `s` + `X`~~ |
|---|---|---|
| ~~100~~ | ~~1,576,800~~ | ~~5,666,192~~ |
| ~~1,000~~ | ~~157,680~~ | ~~566,619~~ |
| ~~10,000~~ | ~~15,768~~ | ~~56,662~~ |
| **15,000** *(the roster — now the only case)* | **10,512** ✅ | ~~37,775~~ |

> **What survives is simpler than any of it:** a city receives the same amount in year
> one as in year five hundred, and the same amount as every other city. **No taper, no
> qualification, and no dependence on how many others have organised.**

*(Updated 2026-08-20 for the factor-21 decision — `architecture.md` §10.5. `X` alone is unaffected, since `X` isn't tied to the curve; the combined column shrinks, since year-one main emission fell from 7,272,224,111 to 4,089,391,979. Own derivation, cross-checked against §10.5's published table.)*

The pool stays **fixed** — the total is `X`, divided N ways, never a fixed rate
per city *(`s` was removed 2026-08-21; the pool is now `X` alone)*. That property is load-bearing and is discussed
in §4.

### 1.1 Miners are not part of this split

Three flows exist, and conflating them is the easiest mistake to make here:

| Flow | Goes to | City attribution |
|---|---|---|
| **Block reward** (mined) | the **individual miner** | **none** — a miner may belong to any city; the reward is theirs personally and is never routed to a city treasury |
| **`X`** (minted) | **city treasuries** | divided **equally** among all qualifying cities |
| **Demurrage** | the payer's **own** city | via the city tag ([`city-treasury.md`](city-treasury.md) §0) |

**Miners get what they mined, wherever they live.** `X` is an *equivalent, separate*
amount minted alongside the block reward — not carved out of it — which is why
`X` costs miners nothing. A miner's city is irrelevant and unknowable to the
protocol, and must stay that way: letting miners declare a city would be free to
fake, would tie mining to geography where mining is IP-visible, and would reward
hashrate rather than community (`architecture.md` §10.3, *"It is not geographic"*).

> ✅ **RESOLVED 2026-08-21 — `s` was removed, exactly as this note proposed.**
> It read: *"if 'miners get what they mined' is meant as an invariant rather than
> a description of `X`, then `s` should be dropped and `X` left as the sole city
> funding."* The founder chose the invariant. **`X` is now the sole protocol flow to
> cities, and "miners keep 100% of what they mine" is a promise with nothing to
> explain.** Decision record: `architecture.md` §10.3.

---

## 2. The per-capita gradient — why this favours smaller cities and hometowns

Equal minting per *city* is emphatically not equal minting per *person*. Because
the numerator is fixed and the denominator is the city's population, the value of
belonging to a city rises sharply as the city gets smaller.

At the fixed roster figure — **10,512 AGC per city per year**:

| | Population | Per person / yr | vs. a 10M megacity |
|---|---|---|---|
| Village | 1,000 | **10.512 AGC** | **10,000×** |
| Small town | 10,000 | 1.051 AGC | 1,000× |
| Small city | 100,000 | 0.105 AGC | 100× |
| Large city | 1,000,000 | 0.0105 AGC | 10× |
| Megacity | 10,000,000 | 0.00105 AGC | 1× |

A 1,000-person village's treasury receives **10.512 AGC per resident per year**; a
million-person city receives **0.0105 AGC per resident** — a thousandfold difference
in what the commons is worth to each participant, **and it holds every year, not just
year one.**

> 📐 **The gradient is unchanged by any of the revisions — only its scale moves.** The
> ratios are fixed by arithmetic: the numerator is the same for every city, so the
> per-person value is exactly inverse to population. **Every re-derivation below
> changed the absolute figures and left the 10,000× / 1,000× / 100× / 10× column
> untouched**, which is the column the argument actually rests on.

*(Re-derived three times. **2026-08-21** from 884.90/0.88 — the factor-20 figures §1's
table had already left behind. **Again 2026-08-21** when `s` was removed: 566.62/0.57
while `s` ran. **Again 2026-08-22** when qualification was removed and `N` became the
fixed roster — the earlier figures assumed 1,000 qualifying cities, a quantity that no
longer exists. Derived from §1: 10,512 ÷ residents.)*

**This is the intended pressure, and it points the right way.** The prevailing
gradient everywhere else runs toward the metropolis: capital, work, and
opportunity concentrate, and people follow. AGC's commons runs the other
direction. The smaller the place, the more the shared fund is worth to each person
in it, and the more a single person's participation moves it. Returning to a
hometown stops being a sacrifice of economic access and becomes the position of
greatest leverage over a real, spendable community fund.

It is worth being precise about what this does and does not claim. It will not
outweigh employment, housing, or family — those dominate migration and always
will. What it does is remove a **penalty**. Today, choosing the smaller place
means accepting thinner shared resources. Under equal minting, the smaller place
carries the thicker per-person commons, and the choice is no longer made against
the grain of the money.

### 2.1 You do not have to live there — the diaspora can fund a hometown

**A wallet's city tag says where your demurrage goes. It does not say where you
live, and nothing requires the two to match** — `architecture.md` §6 never verifies
residence and §14 forbids ever doing so. That is normally described as a
limitation. It is also what makes this section's argument far stronger than it
first appears.

**You do not need to earn from a city for your contribution to it to matter.** The
value funds tasks that friends, family and neighbours there take up. So someone who
has moved away, moves often, lives abroad, or has no single fixed city can keep
their **hometown** tag indefinitely — not as a compromise, but as the sensible
choice.

The leverage §2 describes therefore **does not require returning**:

| A non-resident who keeps a hometown tag | Effect on that city |
|---|---|
| Pays demurrage into its treasury | funded by everyone who ever came from it, not only those who stayed |
| May join its Orbit — membership is pseudonymous, no residence check | counts toward §7.7's 20-member quorum |
| May bid on tasks not requiring presence | can draw on the fund without living there |

Set against §2's table, this is a large multiplier for exactly the places the
gradient favours. A village of 1,000 residents may have several times that number
of people who were born there, left, and would still choose to fund it. **The
smaller the place, the larger its diaspora relative to its population** — so the
mechanism that already pays 10,000× more per resident is also the one whose
supporting population most exceeds its resident count.

It also answers the obvious objection to §6.1's six-month floor on changing city:
for most people the floor never binds, because there is no reason to re-tag at all.

> ⚠️ **Whether a city counts its diaspora is the city's own decision — and it is
> not guaranteed.** [`Social_layer_Aggora_Requirements.md`](Social_layer_Aggora_Requirements.md)
> §6.4 lets a city's members vote to remove *"a member who does not belong."* A
> long-absent hometown member is exactly who a resident majority might vote out.
>
> **This document does not settle that**, and should not: the chain has no notion of
> membership and must never acquire one (N-9, §14), so belonging is decided by
> people. A village whose diaspora outnumbers its residents and a city being farmed
> by sockpuppets will reasonably answer it differently. **Dictating one answer would
> be this document holding an opinion about a city's own people — the governance
> form of the ranking §0 refuses.**
>
> What §2.1 therefore describes is **a possibility each city can choose to realise,
> not a property the protocol supplies.** The one thing that must not happen is the
> choice being made *unknowingly*: **N-9 means an expelled member's demurrage keeps
> arriving**, so a city can end up removing a funder's voice while still collecting
> their money. Legitimate as a decision; not legitimate as an accident. See
> `Social_layer` §6.5a.

---

## 3. What it paces — inter-city dynamics over time

Three consequences follow, and they compound:

**Cities become comparable.** Every city's treasury grows from the same minted
floor, so differences between them reflect what each community actually did —
demurrage raised, work commissioned, quorum reached — rather than what the
protocol handed them. Two cities of very different size can be read against each
other honestly, because the minted term is identical and cancels.

**No city is ever hopeless.** Under a proportional split, a small or new city
receives approximately nothing and can never bootstrap; the mechanism would fund
those who least need it. Under milestone bands, it starts in the bottom band and
must climb. Under equal division it starts level, and §7.7's quorum — 20 members
at three months' tenure — is reachable in a village on the same terms as in a
metropolis. The binding constraint becomes *organising*, which is the thing the
system actually wants to reward.

> ✅ **Challenged and UPHELD (2026-08-12).** This claim was briefly marked contested
> on the argument that free re-declaration makes declaring a village "strictly
> dominated," draining its demurrage to established cities. **That argument was
> wrong and is withdrawn** ([`city-treasury.md`](city-treasury.md) §6.5.2).
>
> It assumed that declaring a city lets you earn from it. It does not. Payouts fund
> **local tasks in that city's Orbit**, and Orbit membership is a *social-layer*
> fact entirely separate from a wallet's city tag — that separation **is** the §1.2
> wall. So re-tagging to Berlin gives you no access to Berlin's tasks; it only
> hands Berlin your demurrage.
>
> The incentive therefore runs the way this section describes: declaring a city you
> cannot earn in is giving money away for nothing, while declaring your own keeps
> the value in a fund you will be able to draw on once quorum arrives. **§7.7's
> locked-but-growing balance works as intended, and a village is not disadvantaged
> by the tag being free to change.**

> ⛔ **WITHDRAWN 2026-08-22 — qualification was removed, so `N` is a constant.**
> There is no longer a qualifying set that grows, no thinning as cities join, and
> therefore no self-damping: **every roster city receives 10,512 AGC/yr from day one
> and forever, whether one city has organised or all fifteen thousand.** The paragraph
> is kept per §14 because the *shape* it describes — participation damping itself —
> was a real property that this change deliberately gave up in exchange for a share no
> attacker can move ([`Earth-as-a-mechanism.md`](Earth-as-a-mechanism.md) §2.1).

~~**The pace self-regulates.** As more cities qualify, each share thins. Growth in
participation is therefore self-damping rather than explosive, and because a
treasury passing `SUBSIDY_CAP` drops out of the split, mature cities exit and
release their share to those still bootstrapping. The mechanism continuously
redirects itself toward wherever the frontier currently is, with nobody deciding
that.~~

> **It is anti-recruitment, which matters.** `Social_layer_Aggora_Requirements`
> **N-6** forbids per-capita payouts, because any per-head distribution converts
> §7.7's quorum into a recruitment scheme. Equal *per-city* minting is the
> strongest possible form of that rule: a city's mint does not rise by one atomic
> unit when it adds a member. There is no roll to inflate and no reason to
> Sybil the membership. A population-proportional rule would have created exactly
> the incentive N-6 exists to prevent.

---

## 4. The cost, stated plainly

> ⛔ **DISSOLVED 2026-08-22 — read this before the section.** The attack below worked
> by an attacker **qualifying** junk cities to inflate `N` and thin everyone's share.
> **Qualification was removed entirely**, so every roster city is already in the split
> and there is nothing to inflate: **`N` is pinned at ~15,000 and no actor can move
> it.** An honest city's 10,512 AGC/yr is un-thinnable.
>
> **The section is kept in full per §14** — it is the reasoning that justifies the
> removal, and it must not be re-proposed without it. **Read every "defence" below as
> historical**, except where noted: `k_in` is unaffected, the release quorum is
> unaffected. ⛔ **The harvest attack is now neither prevented nor bounded** — §4.1's
> gate and [the removed **Earth reclaim**](rejected-ideas.md#earth-1)'s floor were both removed 2026-08-22.
> **What stands against it is the social layer: §7.7's quorum and G16's draw.**

Equal division **sharpened the dilution attack** (`architecture.md` §10.3), and
this must not be discovered later.

The pool is fixed and split N ways, so an attacker who qualifies junk cities
thins everyone's share without collecting anything. That attack already existed.
What equal division changes is the *payoff per junk city*: under milestone bands,
a barely-active fake city lands in the lowest band and draws a small fraction;
under equal division it draws **a full share, identical to a thriving city**. The
worst case in §10.3's dilution table stops being a worst case and becomes the
ordinary case.

| Honest cities | Fake cities qualified | Honest city receives |
|---|---|---|
| 100 | 0 | 100% |
| 100 | 900 | 10% |
| 100 | 9,900 | **1%** |

**This is an accepted cost, not an overlooked one**, and it shifts weight onto
defences that already exist:

1. ⛔ ~~**`SUBSIDY_MIN_INFLOW` becomes the primary defence**~~ — **the constant was
   REMOVED 2026-08-22.** It was being asked to carry the whole load precisely because
   defence 2 below had collapsed, and it was an unsized genesis-frozen value that had
   to be calibrated against a payoff where the attacker's cost is *recoverable* — a
   number nobody had. **AGC traded an un-sizeable parameter for a structural
   impossibility.** Historical text: ~~must now be sized
   against a *full* share rather than a fractional one. Under banding, a cheap
   qualification bought a small share; here it buys an average one. This raises
   the required floor and is the main parameter consequence of this document.~~
2. **Recent-period eligibility** still converts a one-time purchase into a
   subscription — the attacker pays demurrage in every fake city, every period,
   forever, while an honest city pays only what it owed anyway.
   > 🔴 **This defence does not hold as written (2026-08-15, adversarial review).**
   > The demurrage the attacker pays **lands in the treasury of the city they are
   > farming**, so it never leaves them. It is a deposit, not a subscription.
   >
   > Defences 2 and 4 are in tension and never bite together. If 4 holds, the
   > attacker's own money is locked in a pot only they are tagged to — deferred,
   > not spent. If they seat the 20 tenured sockpuppets (nothing verifies identity
   > or residence, §6/§14), 4 falls and the demurrage flows back out through tasks
   > their own drawn verifiers approve; 2 falls with it.
   >
   > Time also runs the wrong way: a below-quorum city still collects
   > (`architecture.md` §7.7), so `X` accumulates while the attacker waits. Qualify
   > cheaply, let a full equal share pile up for years, seat the quorum once,
   > harvest. Air never intervenes — a harvesting city never holds 5 years of
   > income, and a below-quorum city is exempt.
   >
   > **Real costs are only:** time-value of locked capital, one sockpuppet cohort
   > per city, and `k_in` real outputs. Demurrage is not among them.
   >
   > ⛔ **Consequence for G3:** `SUBSIDY_MIN_INFLOW` must be sized against a payoff
   > where the attacker's demurrage is **recoverable**, not spent. That is a
   > materially higher floor than this section implies, and G3 is genesis-frozen
   > (`roadmap.md` §4) — a wrong value here cannot be corrected later.
   >
   > **Rests on:** demurrage from a wallet tagged to city C crediting C's own
   > treasury. If that is ever untrue, this note dissolves.
   >
   > ⛔ **NOT addressed as of 2026-08-22.** §4.1's gate stopped this accumulation and
   > [the removed **Earth reclaim**](rejected-ideas.md#earth-1) capped it; **both were removed the same day.**
   > **The accumulation this describes now runs unbounded**, and the tension between
   > defences 2 and 4 is untouched. ⬜ **This is G13 and G16's, not consensus's.**
3. **`k_in`** still requires that many deposits before a city publishes anything,
   so qualification costs multiple real outputs per city.
4. **Funds land locked below quorum** (§7.7), so a farmed treasury cannot be
   spent without 20 tenured members and G16-eligible verifiers — the community
   the attacker was avoiding building.

> ⚠️ **Two of these four are not enforced by consensus, and the list must say so.**
> The chain has no notion of membership and must not (`architecture.md` §1.2, §14).
>
> | Defence | Enforced by |
> |---|---|
> | 1. `SUBSIDY_MIN_INFLOW` | **consensus** — a published integer threshold |
> | 2. Recent-period eligibility | **consensus** — same |
> | 3. `k_in` | **consensus** — a published deposit count |
> | 4. Release quorum (20 members) | ⚠️ **the platform** — Aggora declines to issue credentials (`architecture.md` §7.7, line 912). Consensus is *entirely unaware* of the rule. |
>
> Defence 4 is a social-layer control, not a protocol one. It is real — a hostile
> platform can already forge approvals (§9.3), so it adds no exposure — but it is a
> policy that can be changed by whoever runs the credential issuer, and it should not
> be counted alongside the three that a hard fork would be needed to alter.

The trade is deliberate: **banding buys attack resistance by ranking cities, and
ranking cities is the one thing this document refuses.** We keep the principle and
pay for it in parameter sizing.

> ⛔ **CLOSED 2026-08-22 — all three were REMOVED, not settled.** Earth mints to every
> roster city unconditionally, so there is nothing left to size and G3 lost its Earth
> parameters entirely ([`Earth-as-a-mechanism.md`](Earth-as-a-mechanism.md) §8).
>
> ~~⚠️ **Open, and now more consequential — G3.** `SUBSIDY_MIN_INFLOW`,
> `SUBSIDY_CAP`, and the "recent period" length were already open. Equal division
> makes their sizing the load-bearing defence rather than one of several, so they
> should be settled against a full-share payoff before mainnet. G19's bucket
> machinery is **no longer required** for `X` distribution, which removes that
> dependency and its boundary cliffs.~~

---

## 4.1 ⛔ RETIRED 2026-08-22 — and its replacement was removed the same day

> ⛔ **THIS GATE NO LONGER EXISTS, AND NEITHER DOES ITS REPLACEMENT.**
> [`Earth`](Earth-as-a-mechanism.md) mints to **every** roster city, unconditionally, and
> **nothing takes it back.** A city that has never paid anyone receives its full share
> and keeps it, accumulating indefinitely.
>
> **Why it was retired** *(founder, 2026-08-22)*: **it made Earth do two jobs** — mint *and*
> decide who deserved it. It was replaced by [the removed **Earth reclaim**](rejected-ideas.md#earth-1), which
> minted first and reclaimed after — ⛔ **and Earth was removed hours later**, because
> reclaiming still took money from cities that had not organised yet
> ([EARTH-1](rejected-ideas.md#earth-1)).
>
> **What it cost while it stood, and this is what settled it:**
> - ⛔ **Every city was starved at launch.** Passing the gate needs a payout; a payout
>   needs §7.7's twenty tenured members. **At genesis no city has paid anyone, so
>   100% of Earth — 157,680,000/yr — minted to miners** while cities bootstrapped on local
>   demurrage alone.
> - ⛔ **It deleted `architecture.md` §7.7's own recruitment argument** — *"a visible,
>   on-chain-verifiable balance waiting on a quorum is a far more credible call to
>   action than any marketing claim."* There was nothing to see and nothing to organise
>   toward. ✅ **Restored, and without a ceiling — the balance grows for as long as it
>   takes.**
> - ⚠️ **The money now reaches the city and stays.** A city organising in year ten finds
>   **ten years of Earth waiting**; under §4.1 it found nothing, and under Earth only three
>   years' worth.
>
> ⚠️ **Its principle does NOT survive, and that is the honest reading.** *"Value that
> sits still is the disease this chain exists to treat"* was §4.1's justification and
> then [the removed **Earth reclaim**](rejected-ideas.md#earth-1)'s; **with both removed, a dormant city's Earth
> sits still indefinitely.** ✅ **What replaces the principle is a different one:** the
> share is **that city's**, it is not destroyed, and a growing visible balance is what
> §7.7 says recruits a community.
>
> ⛔ **The harvest attack, which this gate also defended against, is now neither
> prevented nor bounded** — [the removed **Earth reclaim**](rejected-ideas.md#earth-1) was removed the same day
> it was written. **A dormant city's pile grows at 10,512/yr without limit.** ⬜ What
> stands against it is **G16's verifier draw**, which is open.
>
> **Everything below is the retired record, kept per `architecture.md` §14 so it is not
> re-proposed without the reasoning.**

### ⛔ RETIRED — A city that has never paid anyone does not draw a share

**Decision (2026-08-15, the founder; amended 2026-08-22).** A city's share of `X` is minted on
schedule and paid to **miners**, not to the city, **unless that city's cumulative
outflow counter has moved within the last `CITY_ACTIVITY_WINDOW`.** Demurrage is
unaffected and always credits the payer's own city.

> ### ✅ AMENDED 2026-08-22 — the gate was cumulative, and the Adversary verified the hole
>
> **It read *"until the counter has moved"* — and the counter is monotonically
> non-decreasing** ([`city-treasury.md`](city-treasury.md) §4), so **once moved, moved
> forever.** A city past the gate accrued a full share while dormant, indefinitely.
>
> ⚔️ **Verified by Jean, with the price corrected.** *"The finding holds. It is not
> priced at one transaction — to move the counter you must make a payout, and a payout
> needs §7.7's twenty tenured members. **Both the original attack and this variant pay
> the quorum cost exactly once**; the cumulative gate merely reorders it from
> pay-at-the-end to pay-at-the-start. That is a real improvement — capital at risk
> longer, detected sooner — **and it is not the closure my sentence claimed.**"*
>
> ✅ **The windowed form is what actually recurs.** The attacker must keep making
> payouts to stay in scope, which is `architecture.md`'s own principle — **make the
> attacker's cost recur while the honest user's does not.** ⚔️ *Jean: "this is the
> version defence 2 was supposed to be. I killed that one because the attacker's
> demurrage was a deposit, not a cost. **A payout genuinely leaves.**"*
>
> ✅ **It also fixes an honest case nobody raised: a city that dies keeps drawing a full
> share forever** under the cumulative rule, when this section's whole intent is that an
> unclaimed share goes to miners.
>
> 📐 **One constant, not two.** [`Air`](Air-as-a-mechanism.md) §2 was amended the same
> day with the identical repair. **Both ask the same question — *has this city been
> active recently?* — so they share `CITY_ACTIVITY_WINDOW`**, one number to size and one
> to freeze. *(Air's draft named it `AIR_ACTIVITY_WINDOW`; renamed here so the concept
> has a single name.)* ⛔ **Consensus rule — freezes at genesis.**

> ### ⛔ UNRESOLVED 2026-08-22 — this gate is cumulative, and that may reopen the
> harvest attack it was built to close
>
> **The same defect was found and fixed in [`Air`](Air-as-a-mechanism.md) §2 on
> 2026-08-22**, and it applies here word for word. The outflow counter is
> **monotonically non-decreasing**, so *"until the counter has moved"* means **once
> moved, moved forever.**
>
> ⚠️ **"What this fixes" below claims that under this gate *"waiting accrues
> nothing."*** That holds only against an attacker who never spends. **An attacker who
> spends once — paying themselves, at the cost of one payout — is past the gate
> permanently and accrues a full share from then on, while dormant.** The cost of
> defeating this defence is therefore **one transaction, once**, not an ongoing one.
>
> 📐 **The candidate fix is the one Air took:** read the counter **differenced over a
> recent window** rather than compared to zero, so a city that stops paying anyone falls
> back out of scope by itself. It needs no new data and no membership on chain.
>
> ⛔ **NOT applied here.** Air's amendment was made because the founder asked for that gate
> specifically; **this is a different mechanism deciding a different thing — where a
> city's own minted share goes — and changing it is his call, not a consistency edit.**
> ⚠️ **It also belongs to the Adversary**: the harvest attack is Jean's finding
> ([FND-1](rejected-ideas.md#fnd-1) / F-8), the *"waiting accrues nothing"* claim is his
> defence, and **he has not been shown this hole.**

### Why the share moves rather than pausing

The alternative considered was to simply not mint a dormant city's share. **It was
rejected on principle:** value that sits still is the disease this chain exists to
treat, and `X` is *new supply that would not otherwise exist* (`architecture.md`
§10.4). Full record, including the supply-curve objection:
[PURP-1](rejected-ideas.md#purp-1).

So the money is always created and always moves. The only question is to whom, and
in a period where nobody in a town has claimed the share, the miners are who did
that period's work.

### Why the gate is *outflow*, not *quorum*

The obvious formulation — *"a city below quorum does not draw a share"* — **cannot be
built.** `architecture.md` §7.7 (line 912):

> Membership is social-layer data; the chain has no notion of it, and must not
> (§1.2). The quorum is therefore enforced by **Aggora simply not issuing credentials
> for a city below it**. No credential means no valid claim, so nothing is ever
> released — the treasury accumulates untouched while **consensus remains entirely
> unaware of the rule**.

That unawareness is the feature; §7.7 line 914 notes it is why the quorum *"requires
no consensus change at all."* A minting rule conditioned on member count would have to
ask consensus a question §1.2 and §14 forbid it to answer. It would be an identity
layer, not a parameter.

The precedent for the fix is already in this repo. `architecture.md` §10.3's
low-treasury subsidy faced the identical problem and resolved it the same way (line
1388):

> Note it deliberately does **not** say "cities below quorum" — that would require
> Aggora to tell the chain something. *"Treasury below a cap"* is the same intent
> expressed **in a quantity the chain can already see**.

**Cumulative outflow is that quantity here.** It is a published per-city integer
(`city-treasury.md` §4.1), monotonically non-decreasing, and it is *already* the gate
Air uses (`Air-as-a-mechanism.md` §2: *"A city is drained only once its cumulative
outflow counter has moved. Never paid anyone → never drained."*). Same machinery, no
new per-city state, no membership on chain, no hard fork.

### Why demurrage stays local

Only the minted share moves. Demurrage continues to credit the payer's own city even
while that city has never spent, for two reasons:

1. **It is the recruitment mechanism.** §7.7 line 902: *"it gives the community a
   reason to grow — a visible, on-chain-verifiable balance waiting on a quorum is a
   far more credible call to action than any marketing claim."* A town at twelve
   members needs to see the pot growing as it recruits. Zeroing the balance deletes
   the incentive this whole section is trying to create.
2. **It is residents' own money.** `Air-as-a-mechanism.md` §2 established the
   principle for exactly this case — *"a city that has never spent is not hoarding, it
   is locked"*, and *"an ungated drain converts frozen into confiscated."* That
   applies to demurrage; it does not apply to a mint share nobody has claimed.

Security is not weakened by this. An attacker who recovers only their own demurrage,
minus years of time-value, is not running a profitable attack. The free share was
always the prize.

### What this fixes

§4's defence-2 note above. The engine of that finding was that **waiting pays**: a
dormant city accumulated a full equal share indefinitely, so the optimal attack was
to qualify a real but dormant roster city cheaply, let years of share pile up, seat
twenty sockpuppets once, and harvest.

⚠️ **Stated precisely — the earlier wording overclaimed.** It read *"under the outflow
gate, waiting accrues nothing."* **Under a *cumulative* gate that was false**: waiting
accrues nothing only *until the city has spent*, and spending requires a seated quorum —
a one-time cost, after which waiting pays again. ✅ **Under the windowed gate above it is
true as written**, because staying in scope requires paying someone *repeatedly*.

It also removes the retroactive cliff. Today, crossing quorum in year eight unlocks
eight years of back-pay; under this rule it is worth an ordinary forward share.

### ⛔ What this does not fix, and must not be read as fixing

1. **The sockpuppet quorum itself.** Twenty unverified accounts remain cheap —
   `roadmap.md` §335: *"tenure is bought with calendar, not money, and calendar is the
   one input acquired in bulk at zero marginal cost."* An attacker who seats them and
   spends once flips the outflow bit and collects from then on. This rule shrinks the
   prize; it does not close the door. Nothing chain-side can, while **N-8** rules out
   the identifiers a Sybil detector would need (`roadmap.md` §348).
2. **⚠️ `Air-as-a-mechanism.md` §9.1's bound is no longer satisfied, and nobody has
   re-sized it.** §9.1 accepted three costs — unpredictable miner income, security
   inversely correlated with civic health, and *"a constituency that profits from
   civic dysfunction"* — explicitly **because at 2% each is bounded to roughly tail
   emission, "which is the main reason for that rate."** The below-quorum share of `X`
   is not bounded that way: `roadmap.md` §343 states below-quorum is *"the expected
   state of most of the roster."* **§9.1's acceptance is currently being claimed for a
   magnitude it was never granted for.** This needs a fresh decision, not an inherited
   one.
3. **Attacker-as-miner.** Once a large fraction of `X` flows to hashpower, the
   cheapest strategy stops being *farm cities* and becomes *acquire hashrate, and
   benefit from towns not organising*. It is cheaper than a sockpuppet cohort and
   indistinguishable from legitimate mining. Item 2's sizing is what bounds this.
4. **The re-tagging drain, which this makes stronger.** `city-treasury.md` §6.5.2
   already records that residents *"can silently re-tag to a quorum-met city, which
   drains the small city's future demurrage and inverts §3's 'no city is ever
   hopeless'."* Keeping demurrage local (above) is what holds the line here; if that
   ever changes, this becomes acute.
5. **The `ROSTER_MIN_POPULATION` interaction — ✅ the floor is FIXED, ⬜ the consequence is
   not measured.** W0 moved the roster floor from 100,000 to 40,000 (`roadmap.md` §W2),
   and **the founder fixed it there on 2026-08-22 as a hard number** — it is now on the §4
   genesis freeze list under G3, because with Earth and Water both unqualified the roster
   *is* the recipient set. Smaller towns are less likely to reach twenty organisers, so
   the floor chosen enlarges precisely the population whose share flows to miners under
   this section's gate. ⬜ **Still unmeasured: how much of the roster sits below quorum.**
   *(Item 2's sizing no longer depends on it — `SUBSIDY_MIN_INFLOW` was removed
   2026-08-22 — but G13 and [`Water`](Water-as-a-mechanism.md) §2.1 both do.)*

### Rests on

- Cumulative outflow staying a public, per-city, monotonically non-decreasing integer
  (`city-treasury.md` §4.1). If it becomes private or resettable, this gate dissolves.
- Demurrage from a wallet tagged to city C continuing to credit C's own treasury
  (`city-treasury.md` §101).
- The social layer actually forming — real people, meeting in person, verifying each
  other — in enough cities that below-quorum is a transient state. `roadmap.md` §343
  currently asserts the opposite. **That tension is unresolved and is the assumption
  this entire section is most exposed to.**

---

## 5. Where the principle points next — a social layer per city

Refusing to rank cities has an endpoint beyond money: **cities sovereign over
their own social layer, rather than tenants of one.** The possibility exists that
the chain listens on ~15,000 pointers rather than one, and that a city's own people
could vote to move theirs.

**This is not the launch design.** At start there is a single pointer, and
`aggora.org` is the central point. It is recorded because `architecture.md` §9.2's
structure already permits it — the pointer is `{key, transports}`, and a map of
`city → {key, transports}` is the same object indexed — and because a regulator
seizing one domain should not be able to take the network.

It is gated as **G20**, and the first obstacle is a wall rather than a difficulty:
**the chain cannot verify who lives in a city, by deliberate design** (§6, §14).
So "the people of the city decided" is not a statement consensus can check, and
the only chain-visible authority is §7.7's quorum. The full analysis — including
why per-city trust anchors would convert §10.3's subsidy-dilution attack into
**forged attestations** — is in `architecture.md` §9.2.

---

## 6. What this does not change

- **No identity layer** (§14). Equal division needs no population count, no
  residence check, and no membership proof. It needs only the count of qualifying
  cities, which is already public. Had this been per-capita, it would have
  required exactly the identity infrastructure AGC forbids.
- **The §0 invariant.** Minting equally to all cities moves nothing *between*
  cities. Each city's own demurrage remains permanently its own.
- **Miners.** Distribution is a protocol-level split; a miner's location stays
  irrelevant and unknowable (§10.3, "It is not geographic").
- **Supply.** `s` is a redirect; `X` is a supply addition and — ⚠️ *since 2026-08-22* —
  so is [`Fire`](Fire-as-a-mechanism-for-Foundation.md).
  How the pool is divided changes no total, so §10.4's trajectory — **48.23B** at year
  100 *(47.23B before Fire)* — is untouched **by the division decision**, as is **G9**'s
  disclosure obligation.
  *(Corrected 2026-08-21: this read "48.39B … untouched". The figure was touched — by the
  separate factor-21 decision, `architecture.md` §10.5, which moved it from 48.39B to
  47.23B. Only the equal-division decision leaves it alone.)*
