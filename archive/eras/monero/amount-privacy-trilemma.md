# The amount-privacy trilemma — why the demurrage amount cannot be hidden, public and unheld at once

> 🜁 **Aleo base change (2026-09-17):** read [`ALEO-BASE-CHANGE.md`](ALEO-BASE-CHANGE.md) before acting on anything here — it is the canonical register of what the move off Monero preserved and what it broke.
>
> ✅ **The trilemma is arithmetic, so it is base-independent.** Aleo's public `finalize` (amount and city visible) is **parity with the post-H-5 design, not a regression**.

> ⛔ **Ideas this document rejected live in [`rejected-ideas.md`](rejected-ideas.md)** — the reasoning that killed each one, so none is re-proposed without it.

> ### 📐 Written 2026-08-28 by the Professor, the Cryptographer and the Adversary, at the founder's request
>
> **Why this document exists.** Writing Phase 2's epics surfaced **H-5**: two rules that
> are each defensible and cannot both be true. ⛔ **The contradiction is not a bug in
> either rule — it is arithmetic**, and it will be re-discovered by anyone who tries to
> build the treasury counters. **This is the record so it is discovered once.**
>
> **Epistemic tags carry from [`Block-size-constraints.md`](Block-size-constraints.md).**
>
> **Last updated:** 2026-08-28

---

## 0. The answer in five lines

> ### 📐 THE FRAME, added 2026-08-28 after the trilemma was worked properly
>
> ⛔ **The trilemma is a THEOREM, not a puzzle.** The law (§7A) says the secret must live
> outside the published data; **in a permissionless chain where every term is published
> and verified, there is no "outside" — except a party.** ***It cannot be solved. It can
> only be paid.***
>
> ✅ **And AGC HAS paid it: today's design satisfies all three constraints** — amounts
> public, totals public, no holder.
>
> 📐 ***So the remaining problem is not the trilemma. A public amount, alone, is one
> unlinked output's value and is harmless. It only becomes a lifetime balance history
> because D-8 lets clusters form — and clustering has a NON-cryptographic fix (same-city
> decoys, measured at 16 of 16). What was left after that is ONE gap: a small city at
> launch cannot fill a ring.***
>
> ✅ **That gap now has a proposed answer: `architecture.md` §4.3.8 — pre-activation
> cities route to `WATER`.** ⬜ *Proposed, not adopted; three open items recorded with
> it.*

1. ⛔ **You may have any TWO of: hidden amounts · a publicly readable total · no
   keyholder.** **Never three.** It is one line of algebra (§2), not a limitation of any
   particular scheme.
2. ✅ **The founder ruled 2026-08-28: the total stays public, and there is no keyholder.**
   ***Therefore the amounts become public.*** §4.
3. ⛔ **A public amount is a balance readout:** one month's demurrage is 0.5%, so
   ***`balance = 200 × amount`***. §5.
4. 🔴 **How much that costs depends ENTIRELY on whether ring anonymity holds** — and that
   rests on `architecture.md` §4.3.7, which is **unbuilt and unmeasured.** ⛔ **Quantisation
   was examined as a softener and does not work (§7).**

---

## 1. What H-5 is

**Two rules, decided years and hours apart:**

| | |
|---|---|
| **The total must be public** | [`city-treasury.md`](city-treasury.md) §4 — *"a fund nobody can see is a fund nobody contributes to."* A city cannot plan, and **Air's 5×-income cap cannot be evaluated by anyone**, against a balance nobody knows |
| **The amounts must be hidden** | [`architecture.md`](architecture.md) §4.3.1, 2026-08-28 — a plaintext amount **reads the payer's balance** ([ARCH-8](rejected-ideas.md#arch-8)'s `V = 200 × accrued`) |

⛔ **The aggregate `Σ C = (Σa)·H + (Σr)·G` can only be opened by someone who knows `Σr`,
and no party does** — that is §5.1's keyless property, **and it is O-2's original
statement.**

> 🔴 ***O-2 was recorded as "dissolved" because the counters are published as public
> integers. But publishing them is the thing that requires the opening. O-2 was not
> dissolved — it was moved, and the move was not noticed.***

---

## 2. 📐 Why it is a trilemma — one line of arithmetic

**A hidden amount is not a metaphor. It is:**

```
C  =  a·H  +  r·G
```

`a` is the amount. **`r` is a random number only the payer knows.**

| | |
|---|---|
| **Hiding** | `r` is random and secret, so `C` reveals nothing about `a` |
| ⛔ **Therefore** | ***anyone who learns `r` computes `a` immediately***, because `a·H = C − r·G` |

**Commitments add — which is the only reason a treasury can accumulate at all:**

```
C₁ + C₂  =  (a₁+a₂)·H  +  (r₁+r₂)·G
```

✅ **The sum of sealed values is a sealed value holding the sum.** ⛔ **And it is still
sealed. To READ the total you need `Σr`.**

> 🔴 ***To read the total you need Σr. To keep amounts hidden nobody may know any r.
> And Σr is made of exactly those r's.***
>
> ***You cannot know a sum of secrets without someone knowing secrets.***

### Three people in Berlin, one window

| | pays | secret `r` |
|---|---:|---|
| Alice | 5 | `88214…` |
| Bob | 12 | `41067…` |
| Carol | 3 | `95530…` |

Consensus holds `20·H + (Σr)·G`. **The total is 20 and nobody can show it.** Only three
things can happen:

| | Total | Amounts |
|---|---|---|
| **All three publish `r`** | ✅ readable | ⛔ **all three amounts readable** |
| **Nobody publishes** | ⛔ unknowable forever | ✅ safe |
| **A trustee collects `r` privately, publishes `Σr`** | ✅ | ✅ — ⛔ **but the trustee saw all three, and can be compelled** |

📐 ***Three people, three outcomes, no fourth. It does not improve with 15,000.***

### 🗳️ And it is not a blockchain problem

**A sealed-ballot election wants the same three things:** my vote is secret · the total is
public and checkable · nobody is trusted to count.

⛔ **Every real democracy gives up the third**, and constrains it by making the counters
**adversarial to each other** — scrutineers from opposing parties.

> 📐 ***The world's answer to this trilemma is "name a holder and make the holders
> enemies." A blockchain cannot summon scrutineers.***

---

## 3. ⬜ A fourth option was searched for and not found

**Publish the blindings and let consensus do the arithmetic.** Each deposit publishes
`C_k` **and** `K_k = r_k·G`; consensus subtracts and brute-forces the small per-window
delta out of `(Σa)·H`.

⛔ **It fails immediately: `C_k − K_k = a_k·H`, and the same search reads every individual
amount.** *It is option 1 with extra steps.*

⚠️ **Not a proof that no fourth exists.** The shape of one would be an **aggregatable or
threshold opening**, which is **R8-adjacent** — already the hardest item in G7.
`[the Cryptographer's search, 2026-08-28 — NOT exhaustive]`

---

## 4. ✅ The decision — the founder, 2026-08-28

| Property | Ruling |
|---|---|
| **The total is public** | ✅ **KEPT.** *"For a city we don't know how much money is inside them. All the Air mechanism and other things would not make sense to the people. They don't know how much money they can fund with."* |
| **No keyholder** | ✅ **KEPT.** §5.1, §14, and the Adversary's standing objection |
| **Hidden amounts** | ⛔ **GIVEN UP.** *"I think we can only do something about one."* |

📐 **It is the same shape as the morning's decision.** *AGC gave up hiding the destination
to make routing affordable; it now gives up hiding the amount to make the treasury
countable.* ⛔ **Both times the alternative was naming a holder, and both times that was
refused.**

---

## 5. 🔴 What a public amount actually reveals — and what it does NOT

**Sam settles. The chain records `5.00 AGC → Berlin`.** One division: **`200 × 5 = 1,000 AGC`.**

### ⛔ What it does NOT reveal — and this is most of it

| | |
|---|---|
| **Sam's name** | ⛔ **Nothing on the chain says "Sam."** There is no account, no address, no wallet object |
| **Which output** | ⛔ hidden by the ring |
| **Who received anything** | ⛔ hidden by stealth addresses |
| **That it is the same person as last month** | ⛔ **hidden — *IF* rings hold. §6 is entirely about that "if"** |

> ✅ ***The chain never identifies anyone. The founder is right about that, and it is the single
> most important sentence in this document.***

### ⚠️ What it DOES reveal

**A wealth distribution, unattributed.** *"Berlin, this window: 0.01, 0.20, 5.00, 143.00…"*
⛔ **From which: "somebody in this town holds 28,600 AGC."** *Not who.*

---

## 6. 🔴 So how could Sam ever be reached? — the honest chain of inference

**Three steps, and only the first two are on the chain.**

### Step 1 — an amount becomes a balance
`5.00` → **1,000 AGC.** ⛔ Attached to nobody.

### Step 2 — balances become a HISTORY, *if and only if outputs link*
⚠️ **This is the whole hinge.**

| | One external link buys… |
|---|---|
| ✅ **Rings hold** (§4.3.7 works) | ***one transaction.*** You learn that Sam made *that* payment. **You cannot go backwards or forwards. This is why Monero is not Bitcoin** |
| ⛔ **Rings broken** ([D-8](deanonymization-review.md)) | ***a lifetime.*** The cluster resolves — **every settlement, every balance, back to genesis, permanently** |

### Step 3 — the link to a person comes from OFF the chain, always

⛔ **None of these are new, and none are caused by AGC.** They exist for Bitcoin and Monero
users today:

| | |
|---|---|
| **A merchant** | Sam buys bread. The baker knows Sam and holds the receiving output |
| **An exchange** | Sam converts to local currency somewhere with KYC |
| **A seized device** | Sam's phone is taken at a checkpoint; his wallet identifies its own outputs |
| **Aggora** | Sam does a task. §7.3's blind credentials exist to stop the platform learning his on-chain key — **that is what they are for, and it is why they matter** |
| **Being the only one** | In a town with 47 users, *"the one everybody knows has money"* needs no cryptography at all |

> 📐 ***The chain never says "Sam." A person outside the chain says "that cluster is Sam" —
> and the chain then tells them everything that cluster ever did.***
>
> ⛔ ***That is the entire difference between Monero and Bitcoin, and it is what §4.3.7
> either preserves or destroys.***

### ⚔️ And the version that does not need Sam's name at all

**A hostile authority does not need to identify anyone. It needs to decide whether to
send someone.**

> **Public amounts answer that question:** *"47 users in this town, one holds 28,600."*
> ⛔ ***The chain does not identify. It ranks.*** **The door, the phone and the informant
> do the identifying.**

⚠️ **Stated fairly, because the comparison matters:** a bank in the same country holds
strictly more and hands it over on request. ***AGC's bar is not "perfect" — it is "better
than what that person can otherwise use."*** **On that bar, Case A passes comfortably and
Case B does not.**

---

## 7. ⛔ Quantisation was examined as a softener. **It does not work.**

**Proposed** (founder, 2026-08-28): publish amounts exactly for small payers, and quantise
above a threshold — *"be considerate for the poor."*

### ⚠️ First, the instinct is backwards on privacy, and that is worth seeing

**Exactness is the leak.** ⛔ **Exact-for-the-poor and quantised-for-the-rich gives
precision-leakage to the poor and privacy to the rich** — the opposite of the intent.

✅ *The fairness instinct behind it is right: a flat rounding quantum IS regressive.* A
holder of 1 AGC owes `0.005` and would pay `0.1` — ***twenty times their due.*** **Fairness
says do not round the poor; privacy says do not be exact with anyone. They point opposite
ways.**

### ✅ The fair version — and then the arithmetic that kills it

**Quantise RELATIVELY, not absolutely** — round up to the next rung of a geometric ladder,
so everyone's overpayment and everyone's revealed band are the *same ratio*.

| Band width | Overpayment | What the chain reveals |
|---|---:|---|
| **10%** | ≤10% of demurrage — **6% → 6.6% a year.** Affordable | *balance within 10%* ⛔ **useless against targeting — "roughly 1,000 AGC" ranks exactly as well as "1,000 AGC"** |
| **3×** | ⛔ **up to 200%** | genuinely coarse — ⛔ **and nobody will pay 3× their demurrage** |
| **10×** | ⛔ **up to 900%** | ⛔ absurd |

> 🔴 ***Quantisation fine enough to be affordable does not blunt targeting, and coarse
> enough to blunt targeting is unaffordable. There is no band that does both.***
>
> 📐 **Because targeting needs an ORDER OF MAGNITUDE, and demurrage is only 0.5% — so any
> tolerable rounding is far finer than the attacker's resolution.**

⛔ **Recorded as examined and rejected:** [ATP-1](rejected-ideas.md#atp-1).

---

## 7A. ⛔ The one escape from the trilemma, and why it is not available today

**Candidate D** ([`Block-size-constraints.md`](Block-size-constraints.md) §7D) hides the
city again — one accumulator, no declared destination, cities separating themselves at
window close by point addition.

> ✅ **It would dissolve this entire document.** Amounts stay hidden **and** the counter
> still publishes, because the counter comes from `δ_c` at window close and no individual
> `a_k` ever appears. ✅ **And with no declared city there is no D-8, no crowd cap, and no
> launch problem.**

⛔ **It is blocked on D.4a — and D.4a is THIS TRILEMMA, one level up.** `R = Σ r_k` is a
sum of secrets. **Four routes were searched and closed on 2026-08-28**
([`Block-size-constraints.md`](Block-size-constraints.md) §7D.4a).

> 📐 ***One statement, three costumes: O-2 opens the balance, H-5 opens the inflow total,
> D.4a opens the accumulator. Candidate D does not escape the trilemma — it relocates
> it.***

### 📐 The sharpened law — **use this to test the next idea in one minute**

> ### ⛔ Aggregate openability implies individual openability.
>
> **When every term is published individually, anything that opens the sum opens the
> terms** — consensus computes the sum **term-by-term from published data**, so ***any
> recipe for the whole is a recipe for each part.***
>
> ⛔ **So an aggregate is openable only if someone holds a secret that is NOT in the
> published data — and that someone is a holder.**

⛔ **This forecloses the entire "make the blindings cancel" family in advance**, including
publishing `−r_k·G` per deposit, deterministic `r_k`, Mimblewimble-style per-deposit
kernels, and **publishing the window's global total.** ⚠️ *Four people attacked this from
four directions on 2026-08-28 and arrived at the same point.* **Full record:
[`Block-size-constraints.md`](Block-size-constraints.md) §7D.4a.**

⬜ **Not proved impossible.** The promising shape is a **non-interactive aggregate
signature whose challenge is fixed at contribution time** — **R8-adjacent, and a named
G7 question rather than a footnote.**

---

## 7B. 🔴 J-15 — **the leg you gave up costs more than it was costed at**

⛔ **§4 gave up hidden amounts on the stated understanding that a public amount is *one
unlinked output's value.*** ⛔ ***It is not. A SEQUENCE of them is a signature.***

**A passive holder pays `5.0000`, `4.9750`, `4.9501`, `4.9254`** — a geometric sequence
with ratio **`0.995`**, testable with **one division.** ⛔ **It needs no broken ring, so
§4.3.7 and §4.3.8 do not touch it**, and it **targets passive holders specifically.**

⚠️ **Not a reversal of §4** — the trilemma is still a theorem and the other two legs are
still refused. ⬜ **But the price was understated, and the only fix on the table is
quantisation** ([ATP-1](rejected-ideas.md#atp-1), **partially reversed** — it fails
against targeting and works against linking). **Full finding:
[`deanonymization-review.md`](deanonymization-review.md) J-15.**

---

## 8. ⬜ What actually decides this, and it is not a cryptographic choice

> ### 🔴 BUILT AND MEASURED, 2026-08-28 — **and §4.3.7 was wrong**
>
> **`reference/city-dataset/examples/decoy_group_anonymity.rs`** `[COMPUTED]`
>
> ⛔ **Grouping does not work: the attacker filters by CITY, not by GROUP** — worst
> anonymity set **2.04 of 16.** ✅ **Same-city decoys do work: 16.00 of 16, the filter
> removes nothing.**
>
> 📐 ***And the ceiling: publishing the city caps every user's anonymity set at their own
> city's user count.***
>
> 🔴 **The risk is LAUNCH, not city size.** The smallest roster city needs **≥0.2
> wallets/1,000 to form a ring at all** and **≥2.0 for the decoys to stop repeating.**
> ⛔ **In year one it cannot form a ring — and §8.1 says AGC deletes the "wait for the
> chain to mature" defence.** ***Users are forced to transact exactly when their city
> cannot protect them.***
>
> **Full result: [`architecture.md`](architecture.md) §4.3.7.**

> 🔴 **Everything above reduces to one unbuilt mechanism: `architecture.md` §4.3.7, decoy
> groups.**
>
> ✅ **If rings hold, a public amount is an unattributed wealth distribution** — a
> targeting signal, no identification, and materially better than any bank available in
> the same place.
> ⛔ **If rings do not hold, a public amount is permanent, retroactive wealth surveillance
> of a tracked entity** — and that is not survivable.

**Therefore, and this is the actionable statement:**

| ⛔ | **§4.3.7 stops being a privacy nicety and becomes the load-bearing mechanism of the whole design.** It must be **built, standardised and MEASURED** — *"no transaction's ring contains a member outside its declared group"* is testable, and **the anonymity it actually delivers is not yet measured at all.** |
|---|---|
| ⛔ | **[D-8](deanonymization-review.md)'s `MEDIUM` ruling was made on the ground that amounts stay hidden. That premise is now false.** ⬜ **D-8 must be re-rated against §4.3.7's measured result — not re-argued, re-measured.** |

⚠️ **Neither of these is a reason to reverse the decision in §4.  They are the conditions
under which it is safe**, and they were not visible when it was taken.
