# Air — the continuous treasury drain

> 🜁 **Aleo base change (2026-09-17):** read [`ALEO-BASE-CHANGE.md`](ALEO-BASE-CHANGE.md) before acting on anything here — it is the canonical register of what the move off Monero preserved and what it broke.
>
> 🔴 **The drain survives; its destination does not.** "→ miners" has no referent on Aleo.

> ⛔ **Ideas this document rejected live in [`rejected-ideas.md`](rejected-ideas.md)** — the reasoning that killed each one, so none is re-proposed without it.

> ### 🔀 Renamed 2026-08-22 — this mechanism has been called **Earth**, **Flow**, and **Movement**
>
> **`Earth` → `Flow` → `Movement` → `Air`, all on 2026-08-22. The mechanism itself
> never changed** — not one rule, threshold, or number in this document moved with
> any of the three renames.
>
> `Flow` lasted two commits and was dropped because it collided with the ordinary
> word: these documents use "flow" constantly for money in motion, and sentences
> like *"a second, much larger flow down Flow's pipe"* were the result. `Movement`
> replaced it, then was itself superseded by `Air` — and `Air` is not a third
> attempt at avoiding a collision. It is the first name chosen *for what the
> mechanism does*.
>
> **Why `Air`: the money evaporates.** Value standing above the level a city
> actually circulates does not persist. Nothing seizes it and no one decides to
> take it — it thins continuously into the atmosphere and returns to the miners
> who secure the chain. That is evaporation, and evaporation is Air's.
>
> ⚠️ **The metaphor has one edge, and getting it backwards inverts the
> mechanism.** Evaporation here is **not** "a city that isn't spending loses its
> money." A city that has never paid anyone is **exempt entirely** (§2): below
> quorum it *cannot* pay out, so its balance is **frozen, not hoarded**, and
> draining it would convert a lock into a confiscation. What evaporates is the
> surplus of a city that has **demonstrated it can spend** and is holding more
> than **5× what flows through it** (§0). **Only water that is standing evaporates
> — water that is dammed is not standing, it is trapped.**
>
> 🜁 **This is the first of a deliberate elemental scheme.** AGC's mechanisms are
> being restructured onto **Air, Earth, Water, Fire, and Ether (Earth)**, because a
> currency whose whole premise is that held value decays should be named after
> the processes it is imitating. The design mirrors how nature already behaves;
> the names should say so, and a reader who knows the element should be able to
> guess the direction of travel before reading a line of the specification.
>
> ⬜ **Three elements are assigned so far.** `Air` (this document, the drain),
> `Water` ([`Water-as-a-mechanism.md`](Water-as-a-mechanism.md) — miner demurrage
> rained back on the whole roster) and `Earth`
> ([`Earth-as-a-mechanism.md`](Earth-as-a-mechanism.md), the permanent equal mint `X`).
> **Four elements are live (2026-08-22):** `Earth` (mint to cities), `Water` (miner
> demurrage to cities), `Air` (this document — drain a **hoarding** city) and
> [`Fire`](Fire-as-a-mechanism-for-Foundation.md) (the Foundation).
> ⛔ **`Earth` was assigned and REMOVED the same day** —
> [`rejected-ideas.md` EARTH-1](rejected-ideas.md#earth-1) kept as the record. **`Earth` is
> unassigned; do not infer a mapping for it.**
>
> **`Air` does not collide.** It appears elsewhere in the corpus only as lowercase
> *"air-gapped"* (hardware-wallet sense) and the idiom *"out of thin air"* — never
> as a noun in the economic sense, so no sentence can confuse the mechanism with
> the word. **If you find a reference to `Earth`, `Flow`, or `Movement` as the
> cities → miners drain anywhere, it means this document.** ⚠️ **`Earth` is the
> reference that misleads**: it named this drain until 2026-08-22, then briefly
> named the opposite mechanism (now [`Water`](Water-as-a-mechanism.md)), and now
> names nothing. Date it before you trust it —
> [`Water-as-a-mechanism.md`](Water-as-a-mechanism.md) carries the full table.
>
> **The opposite mechanism is [`Water`](Water-as-a-mechanism.md)** — miner demurrage
> rained back on the whole roster, not yet designed. *(It held the name `Earth` for
> part of 2026-08-22; `Earth` now names the **permanent equal mint**, from 2026-08-22 —
> see [`Water`](Water-as-a-mechanism.md)'s header for the full disambiguation.)* Air and Water are the two halves
> of one cycle, and are deliberately separate so their pots can never mix:
>
> | | Direction | Source | Destination |
> |---|---|---|---|
> | **Air** *(this document)* | cities → miners | drained stagnant treasuries | miners |
> | **Water** *(reserved)* | miners → cities | demurrage on mined coins | **all ~15,000 roster cities** |
>
> ⛔ **They must never share an accumulator.** If drained city money and miner
> demurrage sat in one pot paying out both ways, value raised by city A could
> arrive in city B's treasury — which [`city-treasury.md`](city-treasury.md) §0
> forbids outright and [AIR-4](rejected-ideas.md#air-4) already rejected. **Two
> mechanisms, two balances, one direction each.**

> **Scope:** the complete specification and reasoning for **Air**, the mechanism
> that drains stagnant city treasuries and pays the proceeds to miners. This
> document is authoritative; [`architecture.md`](architecture.md) §5.9 and
> [`city-treasury.md`](city-treasury.md) §6.6 each carry a single pointer here and
> nothing more.
> **Status:** binding. **Resolves gate G12.** No code exists yet — this is a
> specification precise enough to build from.
> **Last updated:** 2026-08-22 *(renamed Earth → Flow → Movement → Air; mechanism unchanged)*
>
> 📊 The drain in context: [economy diagram](economy-design-diagram.md) — figure 1
> places Air in the whole circuit, figure 2 shows the two gates a treasury must
> pass before anything leaves it.

---

## 0. The decision

**A city that has *demonstrated it can spend* has its treasury balance *above a cap*
drained continuously at ~2%/year to Air, a keyless protocol mechanism that pays
it out to miners at a smoothed rate. A city that has never paid anyone is exempt
entirely. Air is not a city.**

| | |
|---|---|
| Rate | **~2%/yr**, applied per publication window — `DRAIN_NUM/DRAIN_DEN = 99972/100000` |
| Gate | only cities whose **cumulative outflow counter has moved** |
| Cap | **5 × trailing-12-epoch income**, where income = demurrage + `X` *(⛔ `s` removed 2026-08-21, `architecture.md` §10.3)* |
| Destination | **miners**, smoothed over ~1 year via Air |
| Supply effect | **none** — existing coins move; nothing is minted or destroyed |

---

## 1. Air is a mechanism, not a city — this is load-bearing

| Air has | |
|---|---|
| a roster entry | ❌ **no** — not in the ~15,000-city list; `membership.rs` rejects a tag claiming it |
| a share of `X` ~~or `s`~~ | ❌ **no** — [`Purpose.md`](Purpose.md) divides those among *qualifying cities*, and Air is not one |
| a §7.7 quorum, members, an Orbit, governance | ❌ **no** — nothing to vote on, nobody to capture |
| a key | ❌ **no** — keyless like a treasury (`architecture.md` §5.1); a protocol accumulator, not a holder |
| a demurrage destination | ❌ **no** — no wallet may tag to Air |

**Making Air a city would be a serious error, and it is the obvious mistake.** As a
roster entry it would draw an equal share of `X` alongside a village, and hand the
largest pot in the system to a 20-member quorum with every G21 capture risk
attached. **It is a pipe, not a place.**

---

## 2. The gate — the most important part, and it was added last

> **A city is drained only while its cumulative outflow counter has moved *recently* —
> within the last `CITY_ACTIVITY_WINDOW`.**
> Never paid anyone → never drained. **Stopped paying anyone → drained no longer.**

> ### ⚠️ AMENDED 2026-08-22 — the gate was historical and had to become current
>
> **It previously read *"once its cumulative outflow counter has moved"* — cumulative,
> and therefore permanent.** The counter is **monotonically non-decreasing**
> ([`city-treasury.md`](city-treasury.md) §4), so **passing the gate once passed it
> forever.**
>
> ⛔ **That reopened this section's own hole from the other side.** A city reaches
> quorum in year 3, approves one payout, and the counter moves. In year 6 the community
> thins below twenty — it is now **unable to spend** (`architecture.md` §7.7) and
> **permanently past the gate.** Above the cap it would be drained *while locked*:
> **frozen converted into confiscated**, exactly what this section exists to prevent,
> arriving through the back door because **the gate tested history and the lock is a
> state.**
>
> 📐 **AGC had already learned this, on the other side of the ledger.**
> `architecture.md` §10.3, on the inflow condition:
>
> > ⚠️ **The first condition must be RECENT and ABOVE A THRESHOLD, not "nonzero
> > cumulative".** Cumulative inflow is monotonic, so a single deposit would qualify a
> > city **permanently.**
>
> **That is this gate with one word changed.** The inflow side got the fix; the outflow
> side never did.
>
> ✅ **The repair needs no new data and no new published quantity** — it reads the same
> counter, **differenced over a window** instead of compared to zero. **No membership on
> chain, no oracle, no identity layer**, and it satisfies §10.3's heuristic exactly as
> the original did.
>
> ⚠️ **What it deliberately does NOT do: test quorum.** Quorum is social-layer data and
> consensus must remain unaware of it ([`Purpose.md`](Purpose.md) §4.1, `architecture.md`
> §1.2, §14). **Recent outflow is the chain-visible proxy** — a city below quorum cannot
> pay out, so its counter stops moving on its own. *(A public register of which cities
> meet quorum is being published by Aggora — [`Social_layer_Aggora_Requirements.md`](Social_layer_Aggora_Requirements.md)
> §7.5 — and* ⛔ **consensus must never read it**, per that document's N-2.)*

The rule was first drafted without this, and that draft was wrong. `architecture.md`
§7.7 makes a below-quorum city **unable** to pay out, so the absorption described in
[`city-treasury.md`](city-treasury.md) §6.5.1 is **a lock, not hoarding**. Draining a
locked treasury returns nothing to its residents — it exports their money to miners,
permanently:

| A village of 1,000 AGC, permanently below quorum | People | Treasury | Miners |
|---|---|---|---|
| No drain | 0 | **1,000** — frozen, but still the city's if quorum ever arrives | 0 |
| **Ungated** drain | 0 | 0 | **1,000** — gone for good |

**An ungated drain converts "frozen" into "confiscated."**

The counter test separates the two cases using only [`city-treasury.md`](city-treasury.md)
§4.1's already-published data, needs no new information, and satisfies
`architecture.md` §10.3's heuristic that mechanisms keyed on what the chain already
publishes are the ones that survive.

> **A city that has never spent is not hoarding — it is locked.** Only a city that
> has proved it *can* spend, and still sits on years of income, is hoarding.

> ### ⚔️ E-4 — stop spending and Air can never touch you `MEDIUM` *(Jean, 2026-08-22)*
>
> ⚠️ **The 2026-08-22 windowed amendment created an exit, and I approved it without
> seeing this.** The old cumulative gate made Air's scope **permanent** once entered;
> the windowed gate makes it **escapable**.
>
> ⛔ **A city sitting on ten million simply stops spending.** After
> `CITY_ACTIVITY_WINDOW` it leaves Air's scope and **nothing else reaches it** —
> [the removed **Earth reclaim**](rejected-ideas.md#earth-1) was **removed 2026-08-22**, so there is no second
> mechanism at all. **The hoard is untouchable.**
>
> ✅ **It is self-limiting**, which is why this is not a kill: the city has frozen its
> own money to dodge a 2%/yr drain, and the moment it spends anything it is back in
> scope for a full window. **There is no cycling — one payout re-arms the window.**
>
> ⬜ **But it must be stated rather than discovered.** *"Stop spending and Air can never
> touch you"* is a true sentence about this design, and a reader deserves it here.

---

## 3. The mechanism

```
per publication window (3600 blocks, city-treasury.md §4.1):
    if city.cumulative_outflow == 0:  skip entirely        ← the gate
    excess  = max(0, balance − CAP)                        balance = inflow − outflow, public
    drained = excess − (excess × DRAIN_NUM / DRAIN_DEN)
    city.cumulative_outflow += drained                     existing counter; no new per-city state
    movement.balance           += drained

per block:
    payout = movement.balance / BLOCKS_PER_YEAR               integer division, floor
    movement.balance -= payout                                remainder rolls forward; never empties
    → paid to the block's miner
```

| Constant | Value | Note |
|---|---|---|
| `DRAIN_NUM` / `DRAIN_DEN` | **99972 / 100000** per publication window | applied once per 3600 blocks |
| effective annual drain | **1.9961%** over 72 windows (12 epochs) | **the integer ratio is the definition, not the 2%** |
| `BLOCKS_PER_YEAR` | 262,800 | Air's payout divisor |
| `CAP` | **5 × trailing-12-epoch income** | see §4 |

> **The ratio, not the percentage, is normative.** Iterating
> `factor = factor × 99972 / 100000` at `FACTOR_SCALE = 1e18` for 72 windows yields
> **`980039087482234559`** — 1.9961% per year. That integer result **is** the rule.
> This mirrors `architecture.md` §3.1's demurrage decision exactly and for the same
> reason: `powf` differs across CPUs, compilers and optimisation levels, and a
> one-atomic-unit disagreement forks the chain.

**Why continuous, not annual.** An end-of-year snapshot would create a December
cliff: cities dumping spending to dodge the levy, then eleven quiet months. That is
gaming, but worse it is a **privacy failure** — `architecture.md` §7.6's batching and
[`city-treasury.md`](city-treasury.md) §5.6.9's membership ambiguity both assume
steady release, and a seasonal flood collapses the anonymity set. The drain therefore
applies once per publication window, on the grid §4.1 already establishes.

---

## 4. The cap — `CAP` = 5 × trailing-12-epoch income

**`income` = demurrage inflow + `X`** — everything the treasury actually
receives. Basing the cap on demurrage alone would give an artificially small cap to a
city funded mostly by `X`, which describes most young cities (`architecture.md` §10.4).

> ⛔ **Updated 2026-08-21: the bootstrap subsidy `s` was removed** (`architecture.md`
> §10.3) and has been dropped from this definition. `income` is now **demurrage + `X`**.
>
> ### ✅ Re-derived 2026-08-21 — and the timing does not move at all
>
> ⚠️ **This corrects an earlier note of mine that said the drain would "engage sooner"
> and that §5's tables "should be recomputed." Both were wrong, and the reason is worth
> keeping.**
>
> **The cap is a *multiple of income*, so scaling income scales the cap identically.**
> A hoarding city takes the same number of years to accumulate past 5× its own income
> **no matter how large that income is.** Re-derived at both funding levels:
>
> | | Income (yr 1, 1,000 cities, minted only) | Cap = 5× | First drain |
> |---|---:|---:|---|
> | Old: `s`(10%) + `X` | 566,619 | 2,833,096 | **year 6** |
> | New: `X` alone | 157,680 | 788,400 | **year 6** |
>
> **A self-referential threshold is invariant under scaling of the thing it
> references.** Air's *timing* behaviour is therefore independent of city funding
> levels entirely, and removing `s` did not perturb it.
>
> ### ✅ §5's worked table is PARAMETRIC and needs no change
>
> It assumes *"a city with 100,000/yr income"* as a **given** and never derives that
> figure from `s` or `X`. All four published rows were re-derived and match exactly:
> yr 6 → 598,000 / 2,000 · yr 9 → 880,396 / 7,763 · yr 12 → 1,146,185 / 13,187 ·
> yr 15 → 1,396,343 / 18,293. **The arithmetic never depended on `s`.**
>
> ### What genuinely changed
>
> 1. **A real city's income falls by up to 72%** (566,619 → 157,680 in year one),
>    so the cap falls with it and **absolute amounts drained fall by the same 72%** —
>    2% of a smaller excess.
> 2. **The cap is now FLAT rather than decaying.** Under `s` it started near 2.83M and
>    shrank toward 867K as `s` tapered, so a hoarding city faced a threshold *moving
>    down beneath it*. It is now **788,400, constant from day one forever** — simpler,
>    and with no moving line to be caught by.
>
> ✅ **Symbol collision — RESOLVED 2026-08-21.** §4 below once wrote a city's
> *spend fraction* as `s`, the same letter as the removed bootstrap subsidy. The
> two were always unrelated, which was harmless while both were obvious from
> context and dangerous the moment one of them died: a reader meeting a bare `s`
> could no longer tell live mathematics from a deleted mechanism. **The live one
> was renamed — the spend fraction is `σ` throughout** — because `σ` is what R6
> and G12 implementers use, while the subsidy's `s` survives only inside records
> already marked removed. Definitions: [`city-treasury.md`](city-treasury.md)
> §6's *Symbol table — read this before the formula* (`T`, `H`, `d`, `σ`). **Anywhere a bare `s` still appears
> in these documents it is the removed subsidy, never the spend rate.**

**The cap is a threshold on *how many years of income a city may sit on*.** That
framing is what makes the number choosable, because a city spending fraction `σ` of
its treasury per year naturally settles holding `1/σ` years of income *(`σ` is the
city's annual spend rate — [`city-treasury.md`](city-treasury.md) §6)*:

| City spends | Naturally holds | k = 3 | **k = 5** | k = 10 |
|---|---|---|---|---|
| 100%/yr | 1.0 yr | exempt | **exempt** | exempt |
| 50% | 2.0 yr | exempt | **exempt** | exempt |
| 25% | 4.0 yr | 1.9% of income | **exempt** | exempt |
| 20% | 5.0 yr | 3.6% | **exempt** | exempt |
| 10% | 10.0 yr | 11.7% | **8.3%** | exempt |
| 5% | 20.0 yr | 24.3% | **21.4%** | 14.3% |

> ⚠️ **The binding constraint, and it is not obvious: the cap must sit BELOW what a
> healthy city naturally holds, or the mechanism never bites at all.** At `k = 10` a
> city spending 10%/yr is exempt outright and the rule does nothing. This is why `k`
> cannot be set to whatever sounds generous.

**`k = 5`** leaves any city spending ≥20% of its treasury per year completely
untouched, and the cost rises smoothly below that. `k = 3` takes from a city spending
a quarter of its treasury annually, which is plainly healthy behaviour.

**Trailing *12 epochs*, not "recent".** A single window is noisy, and for a city whose
residents have been depleted it approaches zero — the collapse defect that made an
earlier recommendation unusable. A full year also rides over §4.2's `k_in`
publication gating, since a quiet city's deltas roll forward and land inside the year.

---

## 5. When the drain actually starts, and who it reaches

**Nothing is taken unless the city has *ever* paid someone (§2) AND holds more than
five years of income (§4).** If either fails, nothing is taken at all.

Worst case, to show how fast it can possibly begin — a city with 100,000/yr income
that makes one payout in year 1 and then stops spending entirely:

| Year | Treasury | = years of income | Cap | Taken that year |
|---|---|---|---|---|
| 1–5 | up to 500,000 | up to 5.0 | 500,000 | **0 — under the cap** |
| **6** | 598,000 | 6.0 | 500,000 | **2,000** ← first drain |
| 9 | 880,396 | 8.8 | 500,000 | 7,763 |
| 12 | 1,146,185 | 11.5 | 500,000 | 13,187 |
| 15 | 1,396,343 | 14.0 | 500,000 | 18,293 |

**Six years of deliberate hoarding before a single unit is taken**, and even after
fifteen the city loses ~18% of one year's income annually while still holding
fourteen years of it.

**Who is ever affected:**

| City | Touched? |
|---|---|
| Spends everything it receives | **never** |
| Spends 25% of its treasury per year | **never** — naturally holds 4 years, under the cap |
| Spends 20% per year | **never** — naturally holds exactly 5 years |
| Spends 10% per year | yes — 8.3% of income |
| Spends 5% per year | yes — 21.4% of income |
| Below quorum, has never paid anyone | **never** — the gate is shut |

The rule reaches only a city that **can** spend, **has** spent at least once, and is
sitting on **more than five years of its own income**.

---

## 6. Why 2% — the rate fell as the design got more honest

The proposal began at 20%, was cut to 5%, and settled at 2% as the gate was added.

| Rate | Miner income vs tail emission | Share of a city's demurrage income lost | Half a stagnant pot gone in |
|---|---|---|---|
| 20% (original) | 3.4×–6.6× | — | 3.1 yr |
| 5% | 1.2×–2.1× | 23.3% | 13.5 yr |
| **2% (adopted)** | **0.5×–1.0×** | **11.7%** | 34.3 yr |

**2% is the only rate that keeps the drain at or below tail emission.** That matters
because the drain becomes miner income, and `architecture.md` §10.2 needs a
predictable security budget to judge when checkpointing can retire.

The rate also had to fall once the gate went in: with the largest case exempt (§8),
the remaining benefit is modest, so an aggressive rate would have bought little at
linearly increasing cost.

---

## 7. The cliff at first payout — accepted deliberately

The gate is permanent once opened, so a city locked for fifteen years begins draining
the moment it finally pays someone. **Worked at 2%** — a village of 1,000 AGC, fifteen
years below quorum, then spending 10%/yr:

| | |
|---|---|
| At year 15 | residents 405.7, treasury **594.3** — nothing drained, gate closed throughout |
| First-year drain | **10.47** — 44% of one year's inflow, but only **15.5% of what the city itself spends that year** |
| Year 20 | 6.67 drained against 47.5 spent — **14%** |
| Year 40 | 3.76 drained against 32.2 spent — **11.7%** |

**At 2% the city's own spending dominates the drain from the first year onward**, so
the cliff behaves as a slope in practice.

⚠️ The theoretical risk is recorded: a city could delay its first payout to keep the
gate shut. Judged small — the pot is unusable while the gate is shut, so declining to
spend in order to protect money you are declining to spend is self-defeating — **but
it is a reason the rate must stay low**, and it would become real at 5% or 20%.

---

## 8. What this does NOT do

### 8.1 ⛔ It does not solve treasury capture — which is what prompted it

The proposal came from a real fear: **a political faction of verifiers capturing a
treasury and holding it to ransom.** It does not solve that:

- **A captor who can spend** controls the verifier pool, so they approve payouts to
  themselves. A drain merely makes them extract faster.
- **A captor who wants to deny** — withholding funds as leverage — is *helped*. The
  city loses the money either way, and sooner. **The hostage dies faster.**
- **The drain falls on the city, not the captors.**

Its only anti-capture effect is a deterrent on *acquiring* control: a pot decaying at
2%/yr is worth slightly less to capture. **Capture's real answer is G16 — verifier
eligibility — exactly as [`city-treasury.md`](city-treasury.md) §5.6.7 concluded:**
*"the lever worth pulling is verifier eligibility, and it is governance, not
cryptography."*

### 8.2 ⚠️ It does not fix §6.5.1's below-quorum absorption

Stated plainly, because an earlier draft of this rule overstated it:

**[`city-treasury.md`](city-treasury.md) §6.5.1's headline case — a below-quorum city
absorbing 100% of residents' holdings — is now exempt by design, so the drain does not
address it.** That was the strongest argument for draining at all, and it has been
deliberately given up in exchange for not expropriating cities that never had a
choice (§2).

What remains is the milder problem, an active city holding too much:

| A city that spends | No drain | **2% drain** |
|---|---|---|
| 5%/yr | 53.9% of live value | **45.5%** |
| 10%/yr | 36.9% | **32.7%** |
| 25%/yr | 18.9% | **17.8%** |

**The drain is therefore a gentle anti-stagnation pressure, not a structural fix**,
and it is sized accordingly. **§6.5.1's case returns to G13, unsolved.**

> ⛔ **NOT addressed as of 2026-08-22.** `Purpose.md` §4.1 stopped a never-spending
> city's minted accumulation and [the removed **Earth reclaim**](rejected-ideas.md#earth-1) capped it; **both
> were removed the same day.** A never-spending city's minted share now accumulates
> without limit; it does not touch the
> demurrage absorption §6.5.1 describes, which remains G13's and is deliberately left
> local (§2's frozen-not-confiscated principle applies to residents' own money).
>
> ⚠️ **This puts a second, much larger flow down Air's pipe, and §9.1 has not been
> re-sized for it.** §9.1's three accepted costs are accepted *because at 2% they are
> bounded to roughly tail emission*. The below-quorum share of `X` is not bounded that
> way — [`roadmap.md`](roadmap.md) §343 calls below-quorum *"the expected state of most
> of the roster."* **Do not treat §9.1 as covering it.**

---

## 9. What it costs

### 9.1 It rewrites part of the security budget

The drain becomes miner income, varying with how much cities hoard. At 2% this is
0.5×–1.0× tail emission. ⚠️ Three consequences carry forward regardless of rate,
recorded as accepted costs rather than solved:

1. The figure is **unpredictable**, which `architecture.md` §10.2 dislikes when
   judging whether checkpointing can retire.
2. **Security becomes inversely correlated with civic health** — it shrinks as cities
   get better at spending.
3. It creates a constituency that **profits from civic dysfunction**.

At 2% each is bounded to roughly the size of tail emission itself, which is the main
reason for that rate.

### 9.2 ⚠️ It narrows §0 — an amendment, not a compatibility

[`city-treasury.md`](city-treasury.md) §0 states that value raised by one city never
becomes value spendable by another, because *"a resident's incentive to accept
demurrage at all is that it funds their community."*

**Miners are not a city** (`architecture.md` §10.3 keeps their location irrelevant and
unknowable), so no city gains at another's expense and the ranking
[`Purpose.md`](Purpose.md) §0 refuses is not reintroduced. **But value does leave a
city permanently, and calling that compatible would be false.**

| | Before | After |
|---|---|---|
| Invariant | no value may ever leave a city | **no city's value may become another city's value** |
| Strength | absolute | strictly weaker |

**Accepted deliberately**, because every alternative in
[`city-treasury.md`](city-treasury.md) §6.4 is blocked: routing to other treasuries
breaks §0 outright; burning contradicts `architecture.md` §3's *"no coins are ever
destroyed"*; returning to depositors requires identity (§14); and suppressing
collection at source is a **free opt-out** via re-declaration (§6.5.2). **Miners were
the only destination left that is neither a city nor destruction.**

### 9.3 What it does not change

- **Supply.** Existing coins moving, not minted. `architecture.md` §10.4's trajectory
  is untouched.
- **Demurrage exemption.** Treasuries still pay no demurrage
  ([`city-treasury.md`](city-treasury.md) §6); this is a separate mechanism with a
  separate justification. ⚠️ *Exempt from demurrage* is not the same as *untouched*.
- **[`Purpose.md`](Purpose.md).** The drain is uniform and Air takes no share of `X`
  ~~or `s`~~, so no city is ranked against another *(`s` removed 2026-08-21)*.

---

## 10. ⚠️ Consensus implementation notes

**Air's payout must NOT flow through the emission path.** These are *existing* coins
being moved, not new ones:

- `already_generated_coins` must **not** increase by the payout — that field is what
  `architecture.md` §10.0's reward curve is computed *from*, so counting the payout as
  emission would corrupt the supply schedule.
- The coinbase transaction may therefore exceed `base_reward + fees` by exactly
  `payout`, so `validate_miner_transaction` needs an **explicit allowance** verified
  against Air's public balance and the formula in §3 — **not** a relaxation of the
  existing check.
- **Supply is unchanged.** This is a transfer, like demurrage itself.

**Integer discipline.** Per `architecture.md` §15's policy: the drain factor is
computed by repeated integer multiply-and-floor at `FACTOR_SCALE = 1e18`, never by
floating point; `movement.balance` is a **sum of amounts** and therefore `u128`; and any
stored `u128` is written as two `u64` halves through Monero's existing
varint/`SWAP64LE` machinery.

---

## 11. Rejected alternatives

**Full records, with the reasoning that killed each one:
[`rejected-ideas.md`](rejected-ideas.md#movement-as-a-mechanismmd).** Read them before
re-proposing any of these — §11.1 in particular *will* recur, and its intent is sound.

| § | Idea | Verdict | Record |
|---|---|---|---|
| 11.1 | A percent-of-income spend rule ("spend 70% or be drained") | ⛔ a flow test does not bound the stock; the cap already contains it in a stronger form | [AIR-1](rejected-ideas.md#air-1) |
| 11.2 | An ungated drain | ⛔ converts *frozen* into *confiscated* — see §2 | [AIR-2](rejected-ideas.md#air-2) |
| 11.3 | Air as a city | ⛔ hands the largest pot in the system to a 20-member quorum — see §1 | [AIR-3](rejected-ideas.md#air-3) |
| 11.4 | Routing the drain to other city treasuries | ⛔ breaks [`city-treasury.md`](city-treasury.md) §0, the one destination it forbids by name | [AIR-4](rejected-ideas.md#air-4) |

---

## 12. Open

✅ **CLOSED 2026-08-22 — ~~`SUBSIDY_MIN_INFLOW` interaction~~.** The drain advances the
outflow counter and so moved the public balance that eligibility read. **Earth's
qualification was removed entirely** ([`Earth-as-a-mechanism.md`](Earth-as-a-mechanism.md)
§2), so there is no eligibility for the drain to perturb. *(⚠️ The drain does still
advance the outflow counter. *(That counter was also read by `Purpose.md` §4.1's gate
and by `Earth`'s — ⛔ both removed 2026-08-22, so **Air is now its only consumer**.)* — but that gate only decides where a city's **own** share goes, so Air cannot
disadvantage any other city through it.)*

⬜ **Size `CITY_ACTIVITY_WINDOW`** (§2) — **new, and the last gate parameter.**
⚠️ **Air is now its only user.** *(It was briefly shared with `Purpose.md` §4.1 and
then with `Earth` §0 — both removed 2026-08-22, so the name's `CITY_` prefix is a
leftover. Renaming it `AIR_ACTIVITY_WINDOW` is owed if Air stays its only consumer.)* How long after its final payout does a city stay in scope? ⚠️ **Too short** and a city that
simply had a quiet year is released from the drain while genuinely hoarding — the
mechanism stops biting. ⚠️ **Too long** and a city that lost quorum is drained while
locked, which is the defect the window exists to close. 📐 *Shape guidance: it must
exceed the longest plausible gap between payouts in a healthy city, since the healthy
case is the one that must never be released by accident. The trailing-12-epoch income
measure §4 already uses is the natural candidate to align it with.* ⛔ **Consensus rule
— freezes at genesis.**

⬜ **A possible absolute floor under `CAP`** for a brand-new city with almost no
income. Probably unnecessary — such a city is exempt anyway while its outflow counter
is zero — but worth confirming.

⬜ **No implementation exists.** This is post-R6 on the roadmap and depends on
[`city-treasury.md`](city-treasury.md) §4's integer counters, which are F3 work and do
not exist yet (`reference/treasury/src/treasury.rs:19` holds a `RistrettoPoint`, not
an integer). Build in the Rust reference first, with the compile-time bound and
conservation tests that `demurrage-core` already establishes as the standard, then
mirror bit-for-bit into C++.
