# Proposed ultimate solution — the founder's two cases, as stated

> **Author of the proposal:** The founder, 2026-10-04, in two cases.
> **Written up by:** Ege, same day. **Corrected the same day** after the founder's objection that the
> first write-up had imported a mechanism he had not proposed. See §0.1.
>
> **What this document is:** The founder's proposal, structured and worked through with his own
> examples. **Part A is the proposal. Part B is the list of things the room has not yet
> tested.** Nothing in Part A is marked decided, because it has not been decided.
>
> ⛔ **This document is not the design, and it does not amend one.** [`design.md`](../design.md) is
> the authority for what AGC currently is; this is a proposal to change part of it.
>
> ⚠️ **Nothing here is audited.** Invariant **I-9** stands.

---

## 0.1 ⚠️ What was wrong with the first version of this document

The first write-up put **judge keys** into CASE 2 — `m` signatures from a city's on-chain judge
registry — and built its flow, its worked example and its status table on them.

🔴 **the founder did not propose judges.** He proposed authorization **by possession of a key pair
issued at the social layer**. Ege imported the judge model from [`design.md`](../design.md) §6.2
because that is where the live design puts authorization, did not say he was doing it, and then
reasoned from it as though it were the proposal. **That is this document's error, not the
proposal's.** The judge model is `[RECOMMENDED]` in §6.3 and has never been decided, so there is
no baseline the proposal has to justify itself against.

**This version states the proposal as the founder gave it.** Where the room has an unanswered question
about it, the question is in **Part B**, as a question — not as a correction already applied.

---

## 0.2 The two cases in one sentence each

| | What it says |
|---|---|
| **CASE 1** | Every city points at a social layer. At launch all 28,414 point at aggora.org. A city whose layer is shut down can be re-pointed at a different one — **one entry in a list** — after consultation, governed by the founder for the MVP and by a wider group later. |
| **CASE 2** | A worker approved for a task is **issued a key pair**. Possession of the private key, presented by whatever wallet the worker chooses, is what releases the money — in stages, from a **Work In Progress Fund** the award was moved into when the worker took it on. |

---

# PART A — The proposal

# CASE 1 — Each city points at its own social layer

## 1.1 In the founder's words

*(the founder's words of 2026-10-04, kept verbatim: the 34,100 in them is the roster of that day. Since D-806 the roster was 28,536 cities, and since D-808 (landed with Story 1.24) it is 28,414.)*

> *"For every city out of 34,100, the blockchain is listening to something outside the chain.
> At the launch of AGC, each of the 34,100 cities is pointing at only one social layer,
> aggora.org (and yes, we maintain this linking in a separate file), but in future, to keep the
> use of the blockchain resilient, if a government decides to close the social layer, say
> aggora.org, people from that city can contact me (or developers on the blockchain later), to
> change this address to point to a new website (or even a Telegram protocol) for that city.*
>
> *For example, City 101 wants to no longer use aggora.org, and wants the blockchain to point at
> `www.city101.de`. After getting in touch with several people from City 101, I (or future
> developers later) would now point the AGC blockchain for City 101 to listen at
> `www.city101.de`, and all other cities are still pointing at the old social layer,
> aggora.org. So whenever a request would come to change the social layer for a city, after
> consultation, by just changing one URL in the list, a city can have a very different social
> layer.*
>
> *This changing of the list would first be governed only by me (for the first MVP), but later
> would become more resilient by bringing people from various regions together, who could decide
> this."*
>
> *[Editor's note, 2026-11-13: The founder's words above are kept verbatim. The roster he refers to was 28,536 cities under D-806 and is 28,414 since D-808 (landed with Story 1.24, 2026-11-13); everything below uses 28,414.]*

## 1.2 The goal

**A state can destroy a website. It must not be able to destroy a city's access to its own
treasury.** One city's escape must not require every other city to move, and must not require
a change to the chain itself.

## 1.3 The mechanism, as proposed

| | |
|---|---|
| **The object** | A list: one entry per city, each naming that city's social layer |
| **At genesis** | All 28,414 entries name **aggora.org** |
| **The list lives** | In a separate file, maintained alongside the chain |
| **To change one entry** | A city's people make a request → consultation → **one entry is edited** |
| **Who may edit it** | **The founder alone** for the MVP; later a group drawn from several regions |
| **Blast radius of a change** | **Exactly one city.** The other 28,535 entries are untouched |
| **Changes needed on-chain** | None. No fork, no new rule, no consensus change |

## 1.4 Worked example — City 101

City 101 is a **Z3** city: 100,000–499,999 people at genesis, 20,000 AGC/year.

| Step | What happens |
|---|---|
| 1 | The German authorities move against the social layer City 101 uses. |
| 2 | People from City 101 get in touch with the founder. |
| 3 | **Consultation** — the founder speaks with several people from that city. |
| 4 | **One entry changes:** City 101's line now reads `www.city101.de`. |
| 5 | City 101's users carry on. Their tasks, awards and payouts run through the new layer. |
| 6 | **Every other city is unaffected.** Their entries still read aggora.org. |
| 7 | City 101's treasury counters are **unchanged throughout** — the list says where the city's social layer *is*, never how much money it has. |

## 1.5 Why it is resilient

- The failure a government can cause is **local**. Shutting down one layer removes one city's
  layer, not the network's.
- The repair is **cheap**: one line, not a protocol change.
- The exit always exists. A city is never trapped on a dead layer, which means **no government
  can make AGC unusable for its own citizens by removing a single target.**
- The governance **starts simple and gets harder to capture**: one person for the MVP, a group
  spread across regions afterwards.

---

# CASE 2 — How a worker gets paid

## 2.1 In the founder's words

> *"At the pointed social layer, currently aggora.org (or Telegram, or other sources later), for
> a particular city, a user submits a task (and or picks up a proposed task) for his city. When
> he is approved for work, he gets something like a private key personally, and a simultaneous
> public key is allotted for the task. He gets locked for the task. When he completes 33% of the
> work, another public-private key pair is released for him. He puts this private key in a wallet
> of his choosing, and clicks sync with blockchain… the money is released to the wallet.*
>
> *Few small but important caveats are these. When first time, this public-private key is
> released, and the private key is added to wallet… the money is moved from the city's treasury
> to Work in Progress fund (WIPF). When 33% of work is complete, 33% fund is released from the
> WIP fund earmarked for this task."*

**Expanded by the founder at the round table, 2026-10-04:**

> *"The working goes always in two directions. Either a user proposes a task, or the task has
> been proposed by the city and the users bid to take it and how much money will let them do the
> task, and **the lowest bid wins**. Whatever would be the case — when a task is accepted or the
> user wins the bid — when these two events happen, a public-private key pair is generated. **The
> private key is only shown to the user who has secured the task**, and then he puts this private
> key **along with the city** in his wallet… he clicks the button sync with the blockchain… and
> the user is logged for this particular task.*
>
> *When 33% of the task is complete… **aggora.org has a checkpoint for that task and the
> checkpoint is achieved**, so there's a **tick sign** showing on that particular task… and an
> associated key pair is again generated, **keeping the old key pair in mind**… the blockchain is
> getting two informations: one, that the key pair was really the true key pair and it is
> correct; second, the amount to be released…*
>
> *A task has at max **six months** to finish. **When the task is not completed within the six
> months time frame, the money from the WIP goes back to the city treasury.**"*

## 2.2 The idea in one line

**The key is the entitlement.** The social layer decides who has earned what — that is its job,
and the chain has no view into it. It expresses that decision by **issuing a key**. Whoever holds
the key is paid, through any wallet they choose. ⛔ **No registry of signers, no quorum, no
`m`-of-`n`, and no judges.**

## 2.3 How a task comes to exist — the two directions

| | Route A | Route B |
|---|---|---|
| **Who starts it** | a user proposes a task for his city | the **city** proposes it |
| **How it is taken** | it is accepted | users **bid** — *how much money will let them do it* |
| **Who gets it** | the proposer | ⭐ **the lowest bid wins** |
| **What sets the amount** | the accepted proposal | ⭐ **the winning bid itself** |

📐 **The amount is never set by a committee. It is the number the worker named to win the work.**

## 2.4 The keys

✅ **aggora.org generates them.** One chain of four, one link per checkpoint:

| link | released when | what it does |
|---|---|---|
| `k₁` | the task is secured | locks the task, moves the money to the WIPF. **Releases 0%** |
| `k₂` | the **33% checkpoint** is ticked | releases the 33% tranche |
| `k₃` | the **66% checkpoint** is ticked | releases the 66% tranche |
| `k₄` | the task is **complete** | releases the remainder |

**Each link is tied to the one before it** — the founder's *"keeping the old key pair in mind"*. The
chain verifies a link by hashing it and comparing against the previous one:

```
award:      publish  C = H(k₁)                    ← once, in the signed award
sync (0%):  reveal k₁   →  H(k₁) = C   ?   ✓      lock the task, money → WIPF
33%:        reveal k₂   →  H(k₂) = k₁  ?   ✓      release 1,999.8 AGC
66%:        reveal k₃   →  H(k₃) = k₂  ?   ✓      release 1,999.8 AGC
100%:       reveal k₄   →  H(k₄) = k₃  ?   ✓      release 2,000.4 AGC
```

⛔ **A link carries no information, and that is why it is safe.** It is 32 random bytes proving
one thing: *whoever submits this reached that checkpoint.* A value that says nothing cannot be
forged into saying something else. ⛔ **Holding `k₂` reveals nothing about `k₃`.**

⛔ **Never release a fraction of one key.** Handing over 66% of a 256-bit key leaves 88 bits to
brute-force, and the "100% key" was already the holder's at the 66% mark. **Fractions of one
secret fail; links of a chain do not.** *(Heiko, at the table.)*

### 2.4a ✅ DECIDED — the links are pre-generated (shape A). D-47, the founder, 2026-10-04

✅ **ADDED 2026-10-08 — D-61 §5, and it is the generator's one constraint:** `code` and every `kᵢ`
are **BN254 field elements**, so the social layer samples them **strictly below the field modulus**
(254 bits, not 256). The hash the chain uses is Poseidon2 and the pinned prover **refuses** a
32-byte value at or above the modulus, so a value sampled over the full 256 bits is, with tiny but
nonzero probability, an award nobody can ever claim. ⛔ **Consensus gains no rule from this** — a
value that cannot be hashed cannot match a commitment, and an unmatched commitment is already
refused. **It is the generator's job, and this is where it is written down.**

The founder: *"these keys are generated when those checkpoints are achieved."* **A hash chain cannot
work that way** — it is built backwards (`k₄` first, then `k₃ = H(k₄)` …) so that `H(k₁)` can be
published at award time. Two valid shapes, both of which avoid any consultation:

| | **(A) hash chain** | **(B) signed checkpoint** |
|---|---|---|
| generated | all four **at award**; *released* at each tick | ⭐ **at the checkpoint**, as stated |
| each stage costs | **32 bytes**, one hash | a signature, ~64–96 bytes |
| layer's key needed | **once**, at award | **at every checkpoint** |
| layer seized mid-task | ✅ worker can still finish — links already issued | 🔴 **remaining stages dead** |
| consults aggora.org | **never** | **never** |

✅ **DECIDED: (A).** *"A as accepted"* — the founder, 2026-10-04, **D-47**. The seizure row decided it:
**(A) is the only shape in which a worker can finish a task after their city's layer has been seized**,
which is what CASE 1 exists for. The city's key is also needed **once**, at award, so it stays offline
longer.

⚠️ **Two consequences of choosing (A), recorded now rather than found at implementation:**

1. ⛔ **The number of checkpoints is fixed at award time, for ever.** The chain's length is baked into
   `C`, so **a checkpoint cannot be added to a task in flight.** Re-staging means **cancel and
   re-award** with a fresh chain — the path Q-C12 already set, and the reason cancellation had to exist
   before this choice was safe.
2. ⚠️ **The social layer must keep the chain (or its seed) for the life of the task.** ⛔ Lose it and the
   remaining tranches can never be released; only cancellation recovers the money, and the worker is
   unpaid for work done. 🔴 **And a leaked link is equivalent to certifying that checkpoint** — anyone
   holding `kᵢ` can submit it and the chain pays that tranche **to the bound payee** (so not theft, but
   the city pays for work that may not be done). Blast radius: one tranche of one task, further bounded
   by the 10% cap. **Links are secrets until released.**

## 2.5 What the chain is told, and how often

**Once, at award:**

```
Award {  code,                        // ⭐ 32 B, picked at pre-generation (D-59); binds every link to THIS award
         city,                        // the city the worker carries in his wallet
         total,                       // ⭐ the winning bid
         schedule  [3333, 6666, 10000],   // per-award DATA, not a constant — an example, not the shape
         C = H(TAG_AWARD_COMMIT, code, k₁),   // the head of the chain; tagged since D-59
         expiry    = +6 months  }
      + ONE signature, from the key the city's entry in the list names
```

✅ **`code` ADDED 2026-10-08 (D-59).** This block predated D-54 and asserted the bare, untagged
`C = H(k₁)`. `code` is a signed 32-byte label the social layer picks at pre-generation; it is absorbed
by **both** the commitment tag and the link tag (`kᵢ₋₁ = H(TAG_PROGRESS_LINK, code, kᵢ)`) — ⛔ **`H` is
POSEIDON2** (D-52 item 5, corrected into D-59 by D-60) — which is what
binds a link to its own award **by construction** rather than resting on the layer never reusing a
secret. ⛔ **`code` is not an identity and carries no uniqueness rule** — `C` remains the award's
identity, and a duplicate `C` is already rejected. `design.md` §6.4.

**After that, never again.** Each checkpoint is 32 bytes and one hash. ⛔ **The chain does not
consult aggora.org less often — it consults it zero times, ever.**

✅ **Three consequences worth naming:**

1. **aggora.org never touches the chain.** No node, no address, no AGC, no fees. It signs; the
   worker's wallet carries the signature in. *The social layer could be one person with a laptop
   and a Telegram channel.*
2. ✅ **The authorizing key is the key the city's entry already names.** **CASE 1 and CASE 2 are
   one mechanism** — re-pointing a city *is* rotating its authorizing key.
3. **The payee is bound at the first sync.** aggora.org knows all four links and could submit them
   itself, so **the wallet that presents `k₁` is recorded as the payee and every later release
   pays that wallet only.** The founder's stage-0 sync already does this.

`[DERIVED, not measured]` the award is on the order of **~120 bytes once**, each checkpoint
**32 bytes** — against a 6,920-byte payment, the whole payout mechanism is noise.

## 2.6 The flow, end to end

| # | Where | What happens |
|---|---|---|
| 1 | social layer | Task proposed by a user, **or** by the city with users bidding — **lowest bid wins** |
| 2 | social layer | Worker secures it. **The private key is shown only to him.** The signed award is issued |
| 3 | wallet | He puts the **private key + the city** into a wallet of his choosing |
| 4 | wallet → chain | **Sync.** The chain checks the award's signature and `H(k₁) = C` |
| 5 | chain | **He is logged for this task.** The payee is bound. ⭐ **The money moves to the WIPF** |
| 6 | worker | Works. At 33%, **aggora.org's checkpoint is achieved — a tick appears on the task** |
| 7 | social layer | `k₂` is released to him |
| 8 | wallet → chain | He adds it and syncs. Chain checks `H(k₂) = k₁` and **releases the 33% tranche** |
| 9 | — | Repeat at 66% and 100% |
| 10 | chain | ⏳ **Six months, unfinished → the money in the WIPF returns to the city treasury** |

## 2.7 The WIPF

**Why the money moves at claim time, not at completion:** once a worker has taken on a task, the
city **cannot spend that money on anything else**. The worker is not racing the rest of the city
for a treasury that may be empty by the time the work is done.

| | |
|---|---|
| **In** | the full award, when the worker first syncs |
| **Out** | each tranche, as its checkpoint is verified |
| **Earmarked** | per task — one task's fund cannot pay another's |
| **On the city** | spendable balance drops **once**, at the claim |
| ⏳ **At six months** | ✅ **the money still in the WIPF returns to the treasury.** Tranches already paid **stay paid** |

> **Worked:** a worker who reached 66% and stopped keeps their **3,999.6 AGC**; City 101 gets
> **2,000.4 AGC** back at the deadline.

## 2.8 Worked example — City 101 pays for a 6,000 AGC task, in thirds

City 101, **Z3**, 20,000 AGC/year. Three years in, 12,000 AGC of residents' demurrage routed to
it, 45,000 AGC already paid out on earlier work. **A worker wins the task with a bid of 6,000.**

**Before**

```
deposit_in   = floor(36 epochs × 20,000 / 12)   = 60,000 AGC
demurrage_in                                     = 12,000 AGC
─────────────────────────────────────────────────────────────
total received                                   = 72,000 AGC
already paid out                                 = 45,000 AGC
the city can spend                               = 27,000 AGC
```

**He syncs** — 6,000 AGC moves into the WIPF, earmarked:

```
in the WIPF for this task                        =  6,000 AGC
the city can spend                               = 21,000 AGC   ← drops once, here
```

**The three tranches.** Each is worked out from the **task total**, never by adding up thirds:

| checkpoint | link | share | cumulative | already paid | **released** |
|---|---|---|---|---|---|
| 33% | `k₂` | 3333/10000 | 1,999.8 | 0 | **1,999.8 AGC** |
| 66% | `k₃` | 6666/10000 | 3,999.6 | 1,999.8 | **1,999.8 AGC** |
| 100% | `k₄` | 10000/10000 | 6,000.0 | 3,999.6 | **2,000.4 AGC** |

📐 **The last tranche is the largest, and that is correct.** Three equal thirds of 6,000 strand
dust for ever; computing each stage from the total pays **exactly 6,000.000000000 AGC**.
`[VERIFIED — integer arithmetic at 9 decimals]`

**After the first tranche:**

```
paid to the worker                               =  1,999.8 AGC
still earmarked in the WIPF                      =  4,000.2 AGC
the city can spend                               = 21,000 AGC   ← unchanged
```

✅ **A release does not change what the city can spend.** It converts earmarked money into paid
money. The balance moved **once**, at the claim — exactly the promise the WIPF makes.

---

# ⛔ CITY FUNDS NEVER DECAY — an invariant of this proposal

`[DECIDED 2026-10-04 — the founder]` **A city's treasury experiences no demurrage at all. Not a reduced
rate, not an exemption applied case by case — none, ever, by construction.**

## D.1 Why it is structural, not a carve-out

| | |
|---|---|
| Demurrage is charged on **a note**, when it moves, from how long it was held | `design.md` §4, the `(city, owed, age)` publication |
| ⛔ **A city holds no notes.** It has **two counters, not a balance** | `design.md` §5.2 |
| ⛔ **The coins do not exist yet.** They are **minted at payout** | D-13, Q-C21 |

> **There is no object to charge.** A city is an entry in a ledger of totals received and totals
> paid. Demurrage has nothing to bite.

⛔ **This is not an exemption that could be forgotten, mis-implemented or argued away. There is
nothing there to decay.**

## D.2 Why it must be this way, not merely why it is

**Demurrage exists to move value *to* cities.** Charging the destination would spend the
mechanism against itself: value would leak back out of the very treasuries Mechanism 2 exists to
fill, and a city that had organised nothing yet would be punished for the delay.

**The asymmetry is deliberate and should be stated in public in these words:**

> ⭐ **A person's coins lose value if held. A city's funds do not.** That is the entire point —
> the holder's loss *is* the city's gain, and a gain that evaporated would not be a gain.

## D.3 What follows from it, and is relied on elsewhere in this document

1. ✅ **A treasury's value is preserved indefinitely.** A city that has organised nothing, or is
   under a government that has shut its social layer, **loses nothing while it waits.**
2. ✅ **`available(city)` only ever rises when nobody spends** — which is what makes a city's
   month-by-month funds an exact, closed-form number, and any spending cap computable from it.
   ✅ *The cap is decided — see §S.*
3. ✅ **No demurrage-shelter attack exists.** A fake task that parks money in the WIPF to dodge
   decay shelters nothing, because there was no decay to dodge.
4. ✅ **A dormant city is frozen, never confiscated.** Waiting is free.

## D.4 ⛔ What must never be re-proposed

The Monero-era design had **Air** — a mechanism that drained a city's unspent surplus to miners
at ~2%/yr (`archive/eras/monero/Air-as-a-mechanism.md`). ⛔ **It is archived and it is not live.** It was
built for a chain with a different counterparty and it contradicts this invariant outright.
**Any future proposal to tax, drain, cap or decay an idle treasury reopens D.2, and D.2 is
the founder's, decided.**

⚠️ **Related open question, unchanged by this:** **Q-C18** — a treasury can accumulate without
limit. **That is the accepted cost of this invariant**, not an oversight. The recommendation
there is to accept it for Phase 1 and write down the size at which it would stop being
acceptable.

---

# ✅ THE MONTHLY COMMITMENT CAP — 10%, floored at one month's deposit

`[DECIDED 2026-10-04 — the founder, FINAL]`

> **In any month, a city may move at most 10% of its available funds from its treasury into the
> WIPF — floored at one month's zone deposit.**

```
cap(city, month) = max( 10% of available(city) ,  ANNUAL_DEPOSIT[zone] / 12 )
```

It governs the **claim** (treasury → WIPF). Money already committed pays out on its checkpoints
without further limit.

## S.1 Why the floor is not a patch

**10% of available equals one month's income at exactly month 10 — identically for every zone:**

```
0.10 × (m × A/12)  ≥  A/12      ⟺      m ≥ 10
```

⛔ **Before month 10 the percentage alone is smaller than what the city earns that month.** A new
city could not spend its own income. ✅ **The floor binds months 1–10 and the percentage takes over
after** — no gap, no overlap, and no new constant, since `ANNUAL_DEPOSIT` is genesis-frozen (D-9).

## S.2 What it does to a thief holding `d`

| month | takes | cumulative | still safe |
|---|---|---|---|
| 1 | 2,700 | 2,700 | 24,300 |
| 3 | 2,187 | 7,317 | 19,683 |
| 6 | 1,594 | 12,650 | 14,350 |

*(City 101, 27,000 available)* `[DERIVED]`

- **Two minutes becomes years.** Unbounded instant theft becomes a public, geometric drain.
- ⭐ **It never reaches zero.** After ten years: 26,991 taken, **9 AGC still there.**
- ⭐ **During the floor period the cap equals the city's monthly income**, so a thief at maximum
  take **steals the stream and never touches the savings.**

## S.3 The accepted cost — it is a maximum task size

An award encumbers in full at claim, so **a city cannot start a task larger than its monthly cap.**

| month | Z1 | Z2 | Z3 | Z4 | Z5 |
|---|---|---|---|---|---|
| 1–10 | 5,000 | 3,333 | 1,667 | 667 | 333 |
| 24 | 12,000 | 8,000 | 4,000 | 1,600 | 800 |
| 60 | 30,000 | 20,000 | 10,000 | 4,000 | 2,000 |

**First month a 6,000 AGC task becomes possible, on deposits alone:** Z1 month 12 · Z2 18 ·
**Z3 36** · **Z4 90** · **Z5 180**. ⚠️ **Accepted deliberately: a city that has received 27,000 in
its life should not commit 6,000 to one job.**

⛔ **Rejected: letting unused allowance accumulate.** A ceiling of `N` months raises the biggest
task a city may start **and the biggest single theft by the same factor** — they are the same
number, and a dormant city's full allowance is precisely the thief's prize.

## S.4 Two implementation points

1. **The base subtracts the encumbrance.** Money already committed is not available to commit
   again. ⚠️ *(This reverses an earlier caution: that caution was about capping **releases**, where
   subtracting encumbrance would have let encumbering freeze a city. For a cap on **commitments**
   it is the rule working.)*
2. **Measured at the epoch boundary and frozen for the epoch**, so two claims in one block cannot
   disagree about the base.

## S.5 ✅ Confirmed: the cap is on one flow only

`[CONFIRMED 2026-10-04 — the founder]` *"Only 10% can move from a city's treasury to city WIP per month."*

```
treasury ──── capped at max(10% of available, 1 month's deposit) per month ────► WIPF
WIPF     ──── NOT capped: each tranche pays on its checkpoint ──────────────────► worker
```

⛔ **Releases are not capped, and must not be.** The exposure is already bounded at the commitment:
a thief who commits his 10% and releases it all the same day still takes 10% that month, so a second
cap on releases **buys nothing against an attacker** — it would only strand an honest worker whose
money is already set aside for them. **Capping the money twice protects the city once.**

---

# THE TRUST ROOT — where CASE 1 and CASE 2 turn out to be one thing

**Worked out at the round table, 2026-10-04.** CASE 1 was presented as resilience plumbing and
CASE 2 as a payment flow. They are not two proposals. **The list is the trust root, and the
claim path is what it authorises.**

## T.1 How the chain knows an award is genuine, without asking anybody

**A bank signature card.**

| | |
|---|---|
| the **card** the bank keeps on file | **`Q`** — the city's public key, in the list. Not secret; it could be pinned to a wall |
| your **hand** | **`d`** — the private key. Only the social layer has it |
| a signed **cheque** | the **award** |

When a cheque arrives, the bank **compares the signature to the card.** Match → genuine.
⛔ **The bank never needs your hand.**

At genesis AGC files a signature card for every city. Every award arrives signed. AGC compares,
locally, in microseconds. ⛔ **Nothing ever transmits `d`. Not once, not to anyone, ever.**

### It beats a real signature card in one way

A forger can trace a real signature off an old cheque. ⛔ **This one cannot be traced**, because
the signature is computed *from the words on the cheque*:

| the attempt | result |
|---|---|
| copy the signature from a 6,000 AGC award onto a 60,000 AGC award | ⛔ **doesn't match** |
| invent a new award and scribble something | ⛔ **doesn't match** |
| submit the same genuine award twice | ⛔ **the commitment is already used** |
| find a *different* private key that works | ⛔ **there isn't one.** One `Q`, exactly one `d` |

⭐ **Infinitely many valid signatures exist. Exactly one key can produce them.**

## T.2 ⚠️ Two different secrets, which must never be confused

The word "key" was doing two jobs at this table, and the confusion is worth freezing in writing:

| | **`d` — the city's signing key** | **`k₁…k₄` — the task's chain links** |
|---|---|---|
| held by | the social layer | handed to the worker |
| lifetime | years — every task in that city | one checkpoint, then dead |
| **ever transmitted?** | ⛔ **NEVER** | ✅ **yes — that is its whole job** |
| proves | *"the social layer authored this award"* | *"this checkpoint was ticked"* |
| if stolen | 🔴 **the attacker becomes the city's authority** | one task's next tranche |

**What the worker pastes into his wallet is a chain link, never `d`.**

## T.3 🔴 Therefore the social layer holding `d` is the single point of attack

**Everything else on this table is arithmetic an attacker cannot argue with. `d` is a file on a
computer owned by people who can be robbed, raided, bribed or coerced.**

**The holder of `d` does not break in — they *become* the valid source**, and the chain agrees
with them, correctly, every time:

- author an award for a task nobody did, payable to a wallet they control
- set the amount to whatever the treasury holds
- hand themselves all four links at once and take **100%** immediately

**They cannot** mint AGC, touch anyone's personal coins, or pay out more than the city has
received (**R-14**). **And they cannot be quiet** — the counters are public. ⚠️ **Visible is not
prevented.**

## T.4 🔴 One key for all 28,414 cities, or one key each? — decide before genesis

The founder's description has every city pointing at aggora.org at launch. **If that means all 28,414
entries hold the same `Q`:**

> ⛔ **One stolen `d` is every city. All 28,414 treasuries, at once.**

✅ **Avoidable at zero cost.** The list already has 28,414 separate entries; put **28,414
distinct keys** in them, all generated and operated by aggora.org at launch.

| | one shared key | **28,414 distinct keys** |
|---|---|---|
| operator at launch | aggora.org | aggora.org — **identical** |
| the worker's experience | same | **same** |
| a stolen key costs | 🔴 **every city** | **one city** |
| re-pointing one city | awkward — the entry was never its own | ✅ **natural** |

📐 **Recommended, and the cheapest decision on the table.** It also makes CASE 1 work from day
one rather than someday: re-pointing is only a one-entry operation if the entry was ever its own
thing. **The founder's call.**

## T.5 What can be done about `d` — the honest list

| | |
|---|---|
| **Shrink the blast radius** | per-city keys (T.4). **Cheap** |
| **Make theft hard** | `d` never on an internet-facing machine; signing on a dedicated device |
| **Make theft loud** | ✅ already true — the city's counters are public |
| **Make theft recoverable** | ✅ **this is what CASE 1 is for.** Re-point the city to a fresh key; awards already issued keep working, because the chain still holds their commitments |
| **Bound theft by a rule** | a consensus limit on how fast one city may pay out, so even a valid signer cannot empty a treasury in one block — ⚔️ **a rule, not a person** |
| **Split the key** | threshold signing, `m`-of-`n` holders. **Powerful, and it is complexity.** Later, if ever |

## T.6 ⚠️ Say it out loud: AGC is not trustless

`archive/eras/monero/architecture.md` §9.4. **A trust root is declared, never proved.** AGC's is declared at
genesis, and it is this list. Users trust that the holders of `d` are not all compromised at
once. **Do not market this as trustless or unstoppable** — the signature check is unbreakable;
**key custody is a human problem.**

---

# PART L — THE DECISION LEDGER, 2026-10-04

**Every decision taken today, grouped by what it means for the build.** Source of truth for the
stories and tickets. Each row carries its decision-record item and where the rule now lives.
⚠️ **This ledger is a record, not a licence: `design.md` is still the authority.**

## L.1 ✅ Chain-side — consensus work AGC must build

| # | Decision | Ref | Lives in |
|---|---|---|---|
| **C1** | ⛔ **No judges.** No registry, no quorum, no `m`-of-`n`. §6.2/§6.3 superseded | D-45.1 | `design.md` §6.2 |
| **C2** | An award carries **one signature**, from the single key the city's list entry names | D-45.1 | §6.1a, §T |
| **C3** | **A hash chain of checkpoint keys** (PayWord). The chain verifies a link with one hash | D-45.2 | §2.4 |
| **C4** | ⛔ **Never release a fraction of a key.** Links of a chain, never bits of one secret | D-45.2 | §2.4 |
| **C5** | ⛔ **The chain never contacts the social layer — zero consultations, ever** | D-45.3 | §2.5, §6.1a |
| **C6** | The **award object**: `{city, total, schedule, C = H(k₁), expiry}` + one signature, published **once** | D-45.3 | §2.5 |
| **C7** | ⭐ **The payee binds at the first sync.** Every later release pays that wallet only | D-45.3 | §2.5 |
| **C8** | **The trust root is the per-city list.** `pointer[city].key` **is** the authorizing key | D-45.4 | §T.1 |
| **C9** | ⭐ **Re-pointing a city = rotating its authorizing key.** CASE 1 and CASE 2 are one mechanism | D-45.4 | §T.1 |
| **C10** | 🔴 **28,414 distinct keys at genesis, not one shared key** | D-45.4 | §T.4 |
| **C11** | ⛔ **City treasuries NEVER decay** — structural, not an exemption | D-45.5 | §D, `design.md` §5.2, `economy.md`, `AGENTS.md` |
| **C12** | ✅ **The WIPF: encumber at claim**, as a **monotonic pair** (`encumbered_total` / `disencumbered_total`) | D-45.6 | `design.md` §5.2 |
| **C13** | ⏳ **Six-month expiry:** the WIPF remainder returns to the treasury; **tranches already paid stay paid** | D-45.6 | §2.7 |
| **C14** | ✅ **`cap = max(10% of available, ANNUAL_DEPOSIT[zone]/12)` per epoch** — **FINAL** | D-45.6 | `design.md` §5.2a |
| **C15** | The cap governs **treasury → WIPF only**. ⛔ **Releases are uncapped** | D-45.6 | §S.5 |
| **C16** | The cap is **measured at the epoch boundary and frozen** for that epoch | D-45.6 | `design.md` §5.2a |
| **C17** | The cap's base **subtracts the encumbrance** (committed money is not available to commit again) | D-45.6 | §S.4 |
| **C18** | ⭐ **A signed cancellation releases an award's remaining encumbrance** | D-46.4 | `design.md` §6.5a |
| **C19** | ⛔ **The ratchet stands; no clawback.** `progress` never walks back; paid money is gone | D-46.5 | §6.5, §6.5a |
| **C20** | ✅ **The links are PRE-GENERATED at award (shape A)** — ⛔ not minted at each checkpoint | D-47 | §2.4a |
| **C21** | ⛔ **The checkpoint count is fixed at award time for ever.** Re-staging = cancel + re-award | D-47.3 | §2.4a |

## L.2 ✅ Social-layer requirements — NOT AGC consensus work

| # | Decision | Ref |
|---|---|---|
| **S1** | **Two task routes:** a user proposes, or the city proposes and users bid | D-45 |
| **S2** | **The award's amount is the winning bid** | D-45 |
| **S3** | ⛔ **Automatic lowest-bid-wins is dead. The city selects among bids** | D-46.2 |
| **S4** | ✅ **A per-user completion ratio** (applied vs finished). A pile of unfinished work **bars you from bidding** | D-46.2 |
| **S5** | **aggora.org generates the key chain**, and shows the private link only to the worker | D-45.2 |
| **S6** | The worker's wallet holds **the private key *and* the city** | D-45 |
| **S7** | **Key custody for the MVP: a hardware token, never on the machine serving the website.** Threshold later, if ever | D-45.4 |
| **S8** | ⚠️ **Say publicly: AGC is resilient and distributed, NOT trustless** | D-45.4 |

## L.3 ⛔ Rejected today — do not re-propose without reopening the decision

| # | Rejected | Why | Ref |
|---|---|---|---|
| **R1** | Judge keys / a judge registry | Unnecessary complexity; the key is the entitlement | D-45.1 |
| **R2** | The chain calling a URL to validate | Forks consensus (N-2); fails I-10; makes the layer the payer | D-45.3 |
| **R3** | Sending a private key to a website | Sending a secret ends you having it. **Sign, don't send** | D-45.3 |
| **R4** | Fractions of one key per checkpoint | 66% of 256 bits leaves 88 to brute-force | D-45.2 |
| **R5** | Accumulating unused commitment allowance | Raises the biggest task **and the biggest theft** by the same factor | D-45.6 |
| **R6** | Tenure required to bid | Redundant given S3; charges every new city a bootstrap cost | D-46.3 |
| **R7** | A cap on concurrent open tasks | Encodes what a human selector does anyway | D-46.3 |
| **R8** | ⛔ **A stake posted with the bid** | **A wealth gate** — the worker would need AGC before earning any. ⚔️ **Jean dissents: it is the only measure that costs the attacker money** | D-46.3 |
| **R9** | Reviving **Air** (the treasury drain) | Archived, and contradicts C11 outright | D-45.5 |

## L.4 🔴 Accepted costs and residual risks — named, so they are never a surprise

| # | Accepted | Ref |
|---|---|---|
| **A1** | ⚔️ **The patient attacker.** Completes three small tasks honestly, earns a clean ratio, **then** captures the pump. *Reputation does not stop patience; it prices it.* The price: he must burn real civic work to buy one act of sabotage | D-46.6 |
| **A2** | **The cap is a maximum task size.** 27,000 available → largest task 2,700. A Z3 city reaches a 6,000 AGC task at month 36, Z4 at 90, Z5 at 180 | D-45.6 |
| **A3** | **Unbounded treasury accumulation** is the accepted cost of C11 (**Q-C18**) | D-45.5 |
| **A4** | **Theft of a city's key is unstoppable by mathematics.** The cap makes it slow, public and never complete; it does not prevent it | D-45.4 |
| **A5** | **Petty theft within the cap survives** — the rule kills the smash-and-grab, not the slow skim | D-45.6 |

## L.5 ⬜ Still open after today

| # | Open | Owner |
|---|---|---|
| ~~**O1**~~ | ✅ **CLOSED — D-47: (A), the pre-generated chain.** ⚠️ It fixes the checkpoint count at award time for ever | — |
| **O2** | **Q-C33** — the WIPF publishes an award's full size at claim, against **I-7**. Take it to Jean **with Q-C15** | Jean |
| **O3** | **Who may edit the per-city list after the MVP** — "a group from several regions" is not yet a rule. 🔴 Load-bearing: it decides who can mint awards | The founder — B.5 |
| **O4** | **`reference/phase1-math` models none of C12, C14 or C18.** Spec and model disagree, **and the spec is right** | a dev story |

## L.6 ⚠️ Superseded during today — do not build these

| Earlier in the session | Replaced by |
|---|---|
| D-44 in full (the judge-based flow) | ⛔ **D-45** |
| *"A delay on large awards"* (accepted, then outgrown) | ✅ **C14's monthly cap.** ⚠️ **Build the cap only — not both** |
| *"A rate cap of 10% of inflow"* | ✅ **C14: 10% of *available*, floored** |
| *"8% of available"* | ✅ **C14: 10%**, which puts the crossover on exactly month 10 |
| Q-C12's *"handle cancellation off-chain"* | ✅ **C18**, because the WIPF made it an on-chain quantity |

---

# PART B — Settled at the table, and still open

**Round table, 2026-10-04 — the founder chairing, with Heiko (∎), Jean (⚔️) and Ege (📐).**

## B.0 ✅ Closed at the table

| # | Question | Answer |
|---|---|---|
| **B.1** | What is the key bound to? | The signed award: **city, total (the winning bid), schedule, `C = H(k₁)`, expiry.** The links themselves carry nothing |
| **B.3** | Is the layer's authorizing key the same key the pointer names? | ✅ **Yes.** CASE 1 and CASE 2 are one mechanism; re-pointing **is** key rotation |
| **B.4** | Can the chain call a website? | ⛔ **No, and it does not need to.** The award is published once and every checkpoint verifies offline with one hash |
| **B.5** | Must the secret travel? | ✅ **Harmless here.** A link is one-time evidence, not a reusable credential; once spent it is public and worthless |
| **—** | Who generates the keys? | ✅ **aggora.org.** It knows all four, which is why the payee binds at the first sync |
| **—** | At six months, does *all* the money go back? | ✅ **The money still in the WIPF returns. Tranches already paid stay paid** — the founder's own words, *"the money from the WIP"* |
| **—** | Is `d` ever submitted to the chain? | ⛔ **Never.** A *signature* is submitted and checked against `Q`. See **T.1–T.2** |
| **—** | Can a second valid `d` exist for one `Q`? | ⛔ **No.** One `Q`, exactly one `d`. Many signatures, one key |

## B.1 ✅ RESOLVED by D-46 — the bid *(was: "a worthless bid freezes a treasury" — mis-stated; see below)*

⚔️ **Jean, put three times at the table and not yet answered:**

> *"I bid 1 AGC on every task in City 101. I win every one, because I am always lowest. I press
> sync — the step you just made cryptographically perfect — and your WIPF locks the money. I
> never reveal `k₂`. I never will. Six months later the money goes back. Correct. **And I bid
> again.**"*

**For six months City 101 cannot fund a single real piece of work.** The attacker spends nothing —
never finishing means never paying. Repeat across 28,414 cities.

∎ **Heiko, as the invariant:** **winning a bid costs nothing and freezes a treasury, and nothing
in that path requires real work.** That is **D-26 / I-10** in a different costume.

🔴 **The hole is not in the cryptography.** Everything from the moment a bid is won survived the
table intact. **It is in the auction**, which is governance, not cryptography — **the founder's lane.**

**Known shapes, none chosen:**

1. **A bid costs something** — a stake posted with the bid, forfeited on default.
2. **Only established members may bid** — tenure, completed tasks. *(Mirrors `archive/eras/monero/Social_layer_Aggora_Requirements.md` §4.2's sockpuppet defence.)*
3. **A cap on how many tasks one worker may hold open at once.**
4. **Lowest bid does not automatically win** — the city chooses among the bids.

### ✅ How it resolved, 2026-10-04 — D-46

⚠️ **First, the attack was mis-stated — by the room, not by the founder.** The award's amount **is the winning
bid**, so a 1 AGC bid encumbers 1 AGC. **It is task capture, not a treasury freeze:** the attacker wins the
work and never does it, and the pump goes unrepaired.

⛔ **And it was never a consensus question. The chain never sees a bid** — it sees one signed award and some
hashes. *"A rule, not a person"* is a rule for consensus; task creation, approval and the tick are already
human acts. **It stops blocking genesis and becomes a social-layer launch requirement.**

✅ **The founder's two measures:** a **per-user completion ratio** (applied vs finished; a pile of unfinished work
bars you from bidding) and **the city selects among bids**. ⛔ Automatic lowest-bid-wins is dead. *The ratio
punishes the known defaulter; the selector stops the unknown one — a fresh account has no ratio and could
otherwise sweep every open task at once.*

⭐ **One chain-side addition: a signed cancellation releases the encumbrance.** It grants no new power (the
layer can already withhold `k₂`), turns six months of deadlock into days, and **is what makes the completion
ratio fast enough to matter.** ⚠️ **It also repairs Q-C12**, whose *"handle it off-chain"* answer the WIPF
had silently broken.

⛔ **Rejected as not lean:** tenure to bid · caps on concurrent open tasks · **a stake** *(a wealth gate — the
worker would need AGC before earning any, when AGC's first coins are meant to come from civic work)*.

🔴 **Accepted residual, named:** ⚔️ **the patient attacker** completes three small tasks honestly, earns a
clean ratio, then captures the pump. **Reputation does not stop patience; it prices it.** The price is that
he must burn real civic work to buy one act of sabotage — **the most expensive attack on the board.**

## B.2 ⬜ When are the links generated? — see §2.4a

Shape **(A)** pre-generated chain, or **(B)** per-stage signature. **Recommended (A)**; the founder's call.

## B.3 🔴 THE OTHER OPEN ONE — who holds `d`, and how many `d`s are there?

**Worked out at the table; see §T.3–T.5.** The holder of a city's private key **is** that city's
authority. They do not break in — the chain agrees with them, correctly, every time.

**Three decisions, none taken, all before genesis:**

1. 🔴 **One key for all 28,414 cities, or one each?** (T.4) **One shared key means one theft takes
   every treasury.** Per-city keys cost nothing and change nothing for any user. **Recommended.**
2. ⬜ **How is `d` custodied?** Offline signing, dedicated device, and — later, if ever —
   threshold splitting.
3. ⬜ **Is there a consensus-level payout rate limit**, so that even a valid signer cannot empty a
   treasury in one block? ⚔️ *A rule, not a person.*

✅ **The remedy already exists and it is CASE 1**: re-point the city to a fresh key. Awards
already issued keep working, because the chain still holds their commitments. 🔴 **Which makes
B.5 — who may edit the list — load-bearing rather than administrative.**

## B.4 ⬜ What does the WIPF publish?

A per-task earmark moving at claim time shows in the city's public accounts: an award appears at
**full size before any work is done**, then drains in stages. **I-7** forbids a published quantity
advancing on a single payout, and `outflow` already breaks it (**Q-C15**). **To be sized by Jean,
with Q-C15, not assumed tolerable.**

## B.5 ⬜ Who may edit the list after the MVP?

§1.3 says *"a group drawn from several regions."* How are they chosen, how many must agree, and
what stops a request being refused — or granted to people who do not live there? **The chain
cannot check residence (I-2)**, so *"people from that city"* is not verifiable on-chain.

---

## Status

| | |
|---|---|
| **CASE 1** | ⬜ Proposed. Prior work: `archive/eras/monero/architecture.md` §9.2 `[G20]`. Tracked as **Q-C32** |
| **CASE 2 — the mechanism** | ✅ **Survived the table**: key chain, zero consultation, payee binding, six-month return. **Not yet recorded as a decision** |
| **CASE 2 — the auction** | ✅ **Resolved — D-46.** The social layer's; one chain-side addition |
| **The trust root** | ✅ **Identified: the list is it.** CASE 1 and CASE 2 are one mechanism (§T) |
| **Key custody** | 🔴 **Open and blocking.** B.3 — starting with one key or 28,414 (T.4) |
| **Link generation timing** | ✅ **DECIDED — (A) pre-generated. D-47** |
| ⚠️ **`decision-record.md` D-44** | 🔴 **Held under a correction banner.** It records a judge-based flow the founder never proposed. **To be rewritten to this document once B.1 is answered** |
| **Everything** | ⚠️ unaudited — **I-9** |

📐 **Nothing here is in the decision record yet, deliberately.** A half-answered design was
recorded this morning and needed a correction banner by lunchtime. **The round is not finished
while B.1 and B.3 are open.**

⚔️ **Both open items are human problems, not cryptographic ones.** The bid, and the key. *The
cryptography settled at this table; these two are rules the founder writes.*
