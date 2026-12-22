# Water — miner demurrage, rained back on every city ⚠️ INFLOW DECIDED · ⬜ OUTFLOW NOT YET DESIGNED

> 🜁 **Aleo base change (2026-09-17):** read [`ALEO-BASE-CHANGE.md`](ALEO-BASE-CHANGE.md) before acting on anything here — it is the canonical register of what the move off Monero preserved and what it broke.
>
> 🔴 **The redistribution survives; its source does not.** There are no freshly-mined coins on Aleo.

> ### ✅ 2026-08-28 — **Water's INFLOW is now a consensus rule**
>
> **Coinbase outputs carry a reserved index `WATER`; their demurrage routes to the Water
> pool; a miner's change output stays `WATER`, because a miner is not a city.**
> Canonical: [`architecture.md`](architecture.md) **§4.3.6** — quote that, do not
> paraphrase.
>
> 📐 **This arrived from an unexpected direction.** It was raised as **H-3**, a gap in the
> *destination-city* decision — *"what city does a miner declare?"* ⛔ **The answer turned
> out to be that H-3 and Water are the same mechanism, and Water had been specified as an
> intent but never as a rule.** *The gap was here all along, in a document whose own
> header said NOT YET DESIGNED.*
>
> ⛔ **What remains open is everything below: how the pool is distributed.** §3 is
> untouched. **The pool now has a defined way in and no specified way out.**

> ⛔ **Ideas this document rejected live in [`rejected-ideas.md`](rejected-ideas.md)** — the reasoning that killed each one, so none is re-proposed without it.

> **Status: a named intent, and two decisions. There is no specification here yet;
> everything in §3 is still open.**
>
> ### 🜄 Named `Water` 2026-08-22 — and ⚠️ **`Earth` is the most reused name in this corpus**
>
> **`Earth` has pointed at four different things. Read any `Earth` reference by its
> date — a bare `Earth` is never self-explanatory here.**
>
> | If you find `Earth`… | written | it means |
> |---|---|---|
> | as the **permanent equal mint**, protocol → all cities | **from 2026-08-22** | ✅ **[`Earth`](Earth-as-a-mechanism.md)** — the live mechanism *(was `Sun` for part of that day)* |
> | as the **dormant-city reclaim**, cities → miners | on 2026-08-22 only | ⛔ **removed** — [`rejected-ideas.md` EARTH-1](rejected-ideas.md#earth-1) |
> | as the **drain**, cities → miners | before 2026-08-22 | **[`Air`](Air-as-a-mechanism.md)** |
> | as **miner demurrage** → cities | on 2026-08-22 only | **`Water`** *(this document)* |
> | in `ada18c2`'s commit message, or *"every place on Earth"* | any date | ⛔ **neither — leave it alone.** Those are a verbatim git quotation and the planet |
>
> 🜄 **Why `Water`: this is the other half of a cycle, and `Air` is the first
> half.** [Air](Air-as-a-mechanism.md) lifts value **up** out of treasuries that sit
> too long and carries it to miners — evaporation. Water brings it **back down on
> everyone**: freshly mined coins pay demurrage, and that demurrage rains across the
> whole roster rather than falling anywhere in particular.
>
> 🜁 **The elemental scheme — four elements, no fifth.** AGC's mechanisms are named
> **Air, Earth, Water, Fire**, because the design mirrors how nature behaves and the
> names should say so. **All four are now assigned:**
>
> | | | |
> |---|---|---|
> | 🜁 **[`Air`](Air-as-a-mechanism.md)** | cities → miners | evaporation of a hoarded surplus |
> | 🜃 **[`Earth`](Earth-as-a-mechanism.md)** | protocol → all cities | the permanent equal mint `X` — ⚠️ *one of two* supply-creating mechanisms |
> | 🜄 **`Water`** *(this document)* | miners → all cities | freshly mined coins pay demurrage, redistributed equally |
> | 🜂 **[`Fire`](Fire-as-a-mechanism-for-Foundation.md)** | protocol → Foundation → miners | the second supply-creating mechanism |
>
> ⚠️ **`Sun`/`Ether` no longer name anything.** The scheme was `Air, Earth, Water, Fire,
> Ether (Sun)` until 2026-08-22, when the founder replaced `Sun` with `Earth` for four-element
> consistency. **Nothing about any design changed with the rename.**
> **Last updated:** 2026-08-22 *(named `Water`; recipients decided; mechanism otherwise unchanged)*

---

## 0. The intent

**Coins pay demurrage to the city their holder chose. A freshly mined coin has no
holder who has chosen yet — so its demurrage goes to Water, and Water rains it back
on every city in the roster equally.**

| | |
|---|---|
| Direction | **miners → cities** (Air is the reverse: cities → miners) |
| Source | demurrage charged on mined coins that have not yet been spent |
| Rate | **0.5% per month, flat** — the ordinary demurrage step (`architecture.md` §3.1). ⚠️ *"6%/year" is the nominal headline; the effective rate is ~5.84%/yr, and the consensus path is integer-only — never `0.995^months`* |
| Destination | ⚠️ **ALL ~15,000 roster cities** (`ROSTER_MIN_POPULATION` ≥ 40,000), divided equally — **not** only qualifying ones. *Decided 2026-08-22; see §2.1 for what it costs* |
| Supply effect | **none** — existing coins move; nothing is minted or destroyed |

> ⚠️ **This is the one place Water deliberately parts from [Earth](Earth-as-a-mechanism.md).**
> ✅ **RESOLVED 2026-08-22 — Earth followed Water here.** This once read that Earth mints
> only to *qualifying* cities while Water pays the whole roster. **Earth's qualification
> was then removed entirely**, so both streams are now unconditional and reach the same
> ~15,000 roster cities. *The divergence this paragraph warned about no longer exists.*

---

## 1. Why this shape, and why it is cheap

**A city tag must be hidden** — it says which of ~15,000 cities a coin points at,
without revealing which. That hiding is the most expensive thing in the design:
`reference/city-tag/examples/roster_cost.rs` measures the 1-of-N membership proof at
**937 KB and 1.8 s per output** at N = 15,000 *(⛔ historical — that proof is off the inflow path as of 2026-08-28; the measurement stands, the cost is no longer paid)*. The proof carries one 64-byte piece
per city, and verifying it means checking all 15,000.

**Water needs no such proof, because there is only one Water.** Nothing to hide
among 15,000 options, so there is nothing to store and nothing to check.

> ### ✅ 2026-08-28 — **this document's own law was applied to demurrage, and it held**
>
> *"Public destinations are free; private ones are expensive"* was written here about
> **Water**. On 2026-08-28 the founder applied the same reasoning to the **demurrage inflow
> path** and published the destination city there too — **7.2 GB → ~2.46 KB**
> (`architecture.md` §4.3.1). ⛔ **Water is unchanged; it never needed a tag.**
> 📐 *A law derived for the cheap mechanism turned out to price the expensive one.*

> 📐 **The result worth keeping: public destinations are free; private ones are
> expensive.** This is why the alternative — giving each mined coin a real city tag
> chosen by the miner — is not merely costly but very likely unbuildable: it would
> add 937 KB to **every block**, roughly **235 GB/year** with no user transactions at
> all, and a new node would need **5.5 days of CPU per year of chain** just to verify
> mined-coin proofs. A chain nobody can join does not work.

---

## 2. ⚠️ The known limitation — this is a default, not a rule

**Mined coins stop being Water's after about a month.** Outputs must be refreshed
roughly once per epoch (`architecture.md` §3.2(3)), and a refreshed coin is an
ordinary coin carrying an ordinary city tag of the miner's choosing.

So the effect is: **mine and do nothing → your demurrage funds every city; move the
coins → it funds the city you picked.**

⛔ **Making it permanent is a known dead end.** It would require consensus to track
that a coin descends from a coinbase across every hand it passes through — and
consensus cannot distinguish a payment from a self-send, because stealth addresses
exist to make those identical. That is
[ARCH-3](rejected-ideas.md#arch-3)'s wall verbatim.

**Whether a one-month default is worth the mechanism is the open question.**

---

### 2.1 Why the whole roster — and what it costs

> 🜄 **The reasoning, in the founder's words: *"rain happens everywhere."*** Water is not a
> reward for participating, the way [Earth](Earth-as-a-mechanism.md) is a stream a city
> qualifies for. **It is weather.** It falls on a city because the city is there, not
> because it earned it — so asking a city to pass a test first would be asking the
> rain to check who has been active. **The mechanism keeps the metaphor's logic
> rather than the neighbouring mechanism's rulebook, and that is deliberate.**

**Decided 2026-08-22: Water pays all ~15,000 roster cities equally, with no
qualification test.** The reach is the point — every city with 40,000 people
receives a share whether or not it has ever been active.

> 📐 **The asymmetry with Earth is principled, not an inconsistency — state it that way
> if challenged.** Earth **mints**: a fixed pool, so every recipient added takes from
> everyone else, and who qualifies is a distributive decision with a dilution attack
> attached. Water **redistributes demurrage that was already charged**: the pool is
> whatever mined coins happened to pay, so it is *variable*, and adding a recipient
> does not thin a fixed share the way it does under Earth. **A created stream can afford
> to be selective; weather cannot, and does not need to be.**

> ⚠️ **The metaphor's edge, bounded here so it is not stretched later.** Rain does
> fall everywhere — on villages of 500 and on the ocean. **Water does not.** It
> reaches the ~15,000 cities on the roster, because `ROSTER_MIN_POPULATION` = 40,000 is the
> floor by which the canonical list is compiled and **the chain cannot pay a place it
> cannot enumerate** ([`city-treasury.md`](city-treasury.md) §2). The cutoff is a
> limit of what consensus can see, **not** a judgement that a town of 20,000 deserves
> less — which matters, because [`Purpose.md`](Purpose.md) §2's whole argument is that
> the commons is worth *most* to the smallest places.
>
> ✅ **And the floor is now fixed, so Water's reach cannot drift.** `ROSTER_MIN_POPULATION` =
> **40,000, a hard number** (founder, 2026-08-22), on [`roadmap.md`](roadmap.md) §4's
> genesis freeze list under **G3**. ⚠️ **The compiled roster must be frozen with it** —
> the threshold alone does not pin `N`, the dataset does too
> ([`Earth-as-a-mechanism.md`](Earth-as-a-mechanism.md) §2.3).

**The costs are real, and are recorded here so the decision is not re-litigated
from a summary:**

1. ⚠️ **Value lands where it cannot be spent — G13, at roster scale.** A city below
   `architecture.md` §7.7's 20-member quorum **cannot pay anyone**. Water's share
   arrives anyway and sits. ⛔ **Nothing reclaims it.** AGC tried twice — `Purpose.md` §4.1 and
   [the removed **Earth reclaim**](rejected-ideas.md#earth-1) — and **removed both on 2026-08-22**. So Water's
   share, like Earth's, accumulates in locked pots indefinitely. ⚠️ *Water's part is small
   — 53 AGC/yr per city after year 15 — and Earth's 10,512 dominates it.*
   ⬜ **This is G13, unmitigated**, and nobody has a figure for how much of the roster
   sits below quorum.
2. ✅ **The dilution concern is GONE as of 2026-08-22 — Earth dropped its gate too.**
   This item read that Water weakens a defence Earth still had. **Earth no longer has
   it:** qualification was removed from AGC entirely, `N` is pinned to the roster,
   and nobody can inflate either stream's recipient set
   ([`Earth-as-a-mechanism.md`](Earth-as-a-mechanism.md) §2.1). **Both streams now reach
   the same fixed ~15,000 cities and neither can be thinned by an attacker.**
3. ⚠️ **It cannot be undone quietly.** Widening the recipient set later is easy;
   narrowing it takes a share away from cities that had it.

⬜ **The open question this leaves is not "who receives it" — that is decided — but
whether §7.7's quorum should gate *release* rather than *receipt*,** so a locked
city accrues its share and can claim it once it reaches quorum. **That is G13's
shape and it is not solved here.**

---

## 3. ⬜ Open — everything

⬜ **Is the one-month default worth building at all**, given §2?
⬜ **Does a mined coin carry an explicit Water tag, or is it inferred?** Coinbase
outputs are already identifiable (`txin_gen` input; already special-cased for the
lock period), so the routing may need **zero bytes on chain**. Confirm against
`construct_miner_tx` (`cryptonote_tx_utils.cpp:115`), which already sets AGC's
`out.epoch` field on coinbase outputs — the precedent for tagging at mint time.
⬜ **The distribution half.** Dividing a pool equally among qualifying cities is the
same operation `X` already needs (`architecture.md` §10.4). Reuse it rather than
building a second path.
✅ **RESOLVED 2026-08-22 — who receives it.** This read *"probably yes, for
consistency"* with `Purpose.md` §4.1's gate *(since retired into
[the removed **Earth reclaim**](rejected-ideas.md#earth-1))*. **Decided the other way:
Water pays every roster city, with no qualification test** (§0). ⬜ **What that opens
is now the work** — see §2.1.
⬜ **Two accumulators, never one.** See the Air header: mixing the pots would let
city A's drained value reach city B's treasury.
⬜ **No implementation exists**, and none should start before §2 is settled.
