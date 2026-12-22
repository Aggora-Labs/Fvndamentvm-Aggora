# Deanonymization review — leaks not covered by §8.1

> 🜁 **Aleo base change (2026-09-17):** read [`ALEO-BASE-CHANGE.md`](ALEO-BASE-CHANGE.md) before acting on anything here — it is the canonical register of what the move off Monero preserved and what it broke.
>
> ⚠️ **D-1…D-8 must be re-rated against Aleo's leak surface** — public function names, long-lived addresses with no stealth addresses, and a delegated prover that sees the inputs.

> ⛔ **Ideas this document rejected live in [`rejected-ideas.md`](rejected-ideas.md)** — the reasoning that killed each one, so none is re-proposed without it.

> **Scope:** ways a user can be identified that the architecture's own leak-vector
> table (`architecture.md` §8.1, vectors 1–10) does not cover.
> **Method:** traced against the spec as written, not against intent. Each finding
> names the mechanism and the line it follows from.
> **Date:** 2026-08-10. **Status:** none of D-1…D-6 are mitigated in the spec yet.
> ⚠️ **Amended 2026-08-28:** **D-1 re-rated `HIGH` → `LOW`** (the stack it protected was
> removed), and **D-8 added — raised `CRITICAL`, checked, ✅ ruled `MEDIUM` and accepted
> by the founder the same day.** Plus **H-3**, a consensus gap found while checking it.
> **Audience:** whoever builds F2/FW and R8; the G7 cryptographer; the G11 review.

---

## Summary

| # | Finding | Severity | Fix cost |
|---|---|---|---|
| **D-1** | Treasury-counter RPC queries reveal the user's city | **HIGH** | **Low** — fetch all counters |
| **D-2** | Mandatory refresh is a behavioural fingerprint (timezone, wealth) | **HIGH** | Medium — wallet scheduling |
| **D-3** | Social-layer connection links pseudonym ↔ IP | **HIGH** | Low — onion by default |
| **D-4** | Universal refresh distorts the decoy age distribution | **MED-HIGH** | Hard — interacts with ring selection |
| **D-5** | One blinding-reuse bug deanonymizes the chain retroactively | **MEDIUM** | Low — but must be a stated invariant |
| **D-6** | Payout-output consolidation clusters a wallet | **MEDIUM** | Low — wallet policy |
| ~~D-7~~ | ~~Verifier-conflict table retains payout state~~ | **INFO** | resolved in passing — see below |
| **D-8** | **The declared city leaks ~82% of output tags, and that filters the ring** | ✅ **MEDIUM** — *raised CRITICAL, checked, ruled by the founder 2026-08-28* | ✅ **Ring collapse FIXED 2026-08-28** — decoy groups, `architecture.md` §4.3.7, **zero bytes**. ⚠️ *Headcount remains, accepted* |
| ✅ **H-3** | ~~No rule for what city a MINER declares when spending a coinbase output~~ | ✅ **RESOLVED 2026-08-28** — the reserved index `WATER`, `architecture.md` §4.3.6 | *It was Water's missing inflow rule, not a new problem* |
| ⛔ **H-4** | **No rule for what city tag a PAYOUT output carries** — and the platform cannot supply one (§7.3) | ⛔ **Consensus gap** — `architecture.md` §12, Phase 3 | ⚠️ **The tag must ride inside the blinded credential, which ENLARGES R8** |
| ✅ **H-5** | ~~§4.3.1 commits the deposit amount; §5.5 publishes cumulative inflow as a public integer~~ | ✅ **RESOLVED 2026-08-28 — the amounts become public.** [`amount-privacy-trilemma.md`](amount-privacy-trilemma.md) | 🔴 **But it invalidates D-8's premise — see below** |

> ### 🔴 D-8 MUST BE RE-MEASURED — its premise changed the same day it was ruled
>
> ⛔ **D-8 was ruled `MEDIUM` on the explicit ground that *amounts stay hidden*.** The
> Adversary withdrew in those words. ⛔ **H-5's resolution makes amounts PUBLIC.**
>
> ⚠️ **This is not a re-argument and not a reversal.** The ruling stands until measured
> against the thing that actually decides it:
>
> | ✅ **If `architecture.md` §4.3.7's decoy groups hold** | a public amount is an **unattributed wealth distribution.** *A targeting signal; no identification. Materially better than any bank available in the same place* |
> |---|---|
> | ⛔ **If they do not** | a public amount is **permanent, retroactive wealth surveillance of a tracked entity.** *Not survivable* |
>
> ### 🔴 MEASURED 2026-08-28 — and the fix was wrong
>
> ⛔ **Grouping does not work** (2.04 of 16) — **the attacker filters by CITY, not by
> group.** ✅ **Same-city decoys do** (16.00 of 16).
> ⛔ **But the smallest roster city cannot form a ring at all below ~0.2 wallets/1,000**,
> so ***the exposure is concentrated at LAUNCH, where §8.1 already says users cannot
> avoid transacting.*** **Harness:
> `reference/city-dataset/examples/decoy_group_anonymity.rs`.**
>
> ⬜ **D-8's re-rating now has a number to be re-rated against, and the answer depends on
> adoption rather than on cryptography.**
| 🔴 **J-8** | **`WATER` is a purchasable opt-out — rent one block's hashrate, buy the best decoy pool and opt out of your city** | 🔴 **HIGH** | ✅ **Low — make `WATER` transit-only** |
| ⚠️ **J-9** | The `WATER` pool inverts to miners-only late in the chain's life | ⚠️ MEDIUM | ⬜ |
| ⚠️ **J-10** | Same-city decoys upgrade D-8's inference from 82% to **certainty** | ⚠️ MEDIUM | ⬜ *inherent* |
| **J-11** | Wallet/attacker inference agreement is luck; a better-informed attacker cuts 16 → ~13 | LOW | ⬜ |
| 🔴 **J-12** | **Activation retroactively deanonymizes the waiting cohort** | 🔴 **HIGH** | ⚠️ *fix conflicts with J-8's* |
| 🔴 **J-13** | **Sybil-forced activation** — the attacker chooses when a town loses its crowd, and supplies the crowd | 🔴 **HIGH** | ⛔ **NONE PROPOSED** |
| ⚠️ **J-14** | The activation threshold is stated in wallets, which the chain cannot count | ⚠️ MED-HIGH | ⬜ J-4 verbatim |
| 🔴 **J-15** | **The demurrage amount sequence is a fingerprint — `payment_{n+1}/payment_n = 0.995`. PERFECT RINGS DO NOT STOP IT** | 🔴 **HIGH** | ✅ **quantisation, [ATP-1](rejected-ideas.md#atp-1) partially reversed** |
| ⚠️ **J-16** | **A congested chain fines users for its own congestion** — a refresh that cannot be mined still runs §3.5's clock | ⚠️ MED-HIGH | ✅ **mitigated 2026-08-28: window 3 → 6 epochs** |
| ⚠️ **D-8 → G14** | **A batch output's recipient declares their city at first spend** — D-8 reaching the OUTFLOW side | ⚠️ **Not visible when D-8 was ruled** | ⬜ **G14 must be re-costed** |

> ### ✅ D-8 was raised, checked and RULED inside one day
>
> **A finding against `architecture.md` §4.3.1, the design adopted that morning.**
> Raised `CRITICAL` by the Adversary in answer to a direct question from the founder,
> **arithmetic checked by the Cryptographer** (three amendments — one of them, **H-3**,
> a separate consensus gap), and ✅ **ruled `MEDIUM` and accepted by the founder**, who is not
> seeking a 100% guarantee.
>
> 📐 **Recorded at full severity while it was still unverified, so it could not be lost
> while it was being checked. That sequence is the point.**

Two earlier findings from the same review are **already closed**: the platform
learning the recipient's on-chain key (now §7.3 blind credentials) and the
consequence that all payout batching protected only third parties rather than
the platform. Their closure is what downgraded D-6 and retired D-7.

---

## D-1 — Treasury-counter RPC queries reveal the user's city `HIGH`

**Mechanism.** `city-treasury.md` §4.4 specifies node RPCs returning per-city
counters, so a wallet or site can show "your city's fund." A wallet that queries
**its own city** tells the node operator — and any observer of that connection —
exactly which city the user belongs to.

**Why §8.1 misses it.** Vector 8 covers IP metadata for *transaction propagation*
via Dandelion++. An RPC query is not a transaction and is not covered by it.

**Why it matters.** ~~The user's city is precisely what the blinded city tag (§4.2), `city-tag/membership.rs` and O-1's `O(n²)` oblivious credit all exist to hide. Leaking it over a query undoes that entire stack for the cost of one lookup.~~

> ### ⚠️ RE-RATED 2026-08-28 — **`HIGH` → `LOW`**, because the stack it protected is gone
>
> **The founder published the destination city** (`architecture.md` §4.3.1). O-1 is removed and
> the roster membership proof is off the inflow path, so **D-1 no longer "undoes an
> entire stack" — there is no stack left to undo on this axis.**
>
> ⚠️ **It is not zero.** A settlement declares the *output's* city; an RPC query still
> reveals **the querying user's** city to a specific node operator at a specific moment,
> which is a **live-presence signal** the chain does not provide. **The fix below is
> unchanged, still cheap, and should still ship.**
>
> ⛔ **And the residual concentrates exactly where the Adversary said it would:
> small cities.** See `architecture.md` §4.3.1's pooling condition.

**Fix — and it is cheap here.** Fetch **all** counters, not the one of interest.
~15,000 cities × ~16 bytes ≈ **240 KB**: a one-time sync, trivially cached and
incrementally updatable. The fixed roster works *for* the design at this layer,
unlike O-1 where it works against it.

Failing that: own-node-only, stated as a requirement rather than a suggestion —
because a privacy feature most users do not enable protects the ones who do
*less*, by making its use the signal.

**Status:** unmitigated. Cheapest high-value fix on this list.

---

## D-2 — Mandatory refresh is a behavioural fingerprint `HIGH`

**Mechanism.** §3.2(3) has the wallet automatically self-send every output about
once per epoch, and claims *"to observers, a refresh is indistinguishable from
any other transaction."* Structurally true; behaviourally false in three ways.

**(a) Timing → timezone → location.** Refresh runs when the wallet is online.
Across many transactions, timestamps cluster in the user's waking hours. This is
the classic diurnal-pattern attack, and AGC **mandates** recurring traffic where
Monero lets users be dormant. Dandelion++ hides the relay hop, not the pattern
across months of transactions.

**(b) Volume → wealth.** Refresh count per epoch tracks the number of outputs
held. Aggregate traffic from one source becomes a holdings-scale proxy.

**(c) Opt-out is conspicuous.** If nearly everyone auto-refreshes, a user who
disables it holds abnormally old outputs and is marked out precisely by being
careful.

**Interaction with §7.3 — this got heavier, not lighter.** Pre-registration of
credential commitments deliberately hides *inside* refresh traffic. That is sound,
but it makes refresh traffic load-bearing for two mechanisms instead of one: any
fingerprint on refresh is now inherited by pre-registration.

**Fix.** Randomise refresh scheduling across the whole epoch with a wallet-local
offset; decouple broadcast from client-online time (queue locally, broadcast
opportunistically); cap refreshes per session so volume does not track holdings.

**Status:** unmitigated. Belongs in the **F2** wallet scope.

---

## D-3 — The social layer sees pseudonym ↔ IP `HIGH`

**Mechanism.** @nightowl authenticates to Aggora over an ordinary connection,
repeatedly, for years. The platform observes a pseudonym arriving from an IP
address every session — a durable location link held entirely outside the chain.

**Why §8.1 misses it.** The threat model covers the *value layer*'s network
metadata and says nothing about the *social layer*'s.

**Why it still matters after §7.3.** Blind credentials stop the platform learning
*which coin* is @nightowl's. They do nothing about it learning *where he is*. And
a platform that can geolocate a pseudonym can correlate it with a city — the same
fact §4.2 protects cryptographically on the chain side.

**Fix.** Onion access to the social layer, **by default rather than opt-in**, for
the reason in D-1: an opt-in privacy path makes its users conspicuous. This
composes with §9.2, whose transport set already carries an `.onion` entry.

**Note:** §7.3's claim step already requires a *fresh onion circuit*, distinct
from the issuance session. That requirement is pointless if the issuance session
itself was clearnet — the two halves must both be onion or the separation is
cosmetic.

**Status:** unmitigated, and cheap.

---

## D-4 — Universal refresh distorts the decoy age distribution `MED-HIGH`

> ### ⚠️ SHARPENED 2026-08-28 — **a bimodal distribution is worse than a distorted one**
>
> **The founder set the cadence: monthly recommended, six months permitted** (`architecture.md`
> §3.2(3)). ⛔ **If most wallets refresh at one epoch and some use the slack, the refresh
> age distribution becomes BIMODAL** — and an output's age is **public** via its epoch tag.
>
> ⛔ **The stragglers stand out, and D-4's distortion gets a second peak to hide the
> distortion in.** ✅ **The answer is the same as F-6's: make the cadence a REQUIREMENT
> rather than a recommendation**, so there is one peak and no stragglers.
>
> ⬜ **And randomise the PHASE within the month** — a monthly rhythm with a per-wallet
> random offset keeps the stamp and removes D-2's timezone signal. **Not specified.**

**Mechanism.** Monero's decoy selection samples ring members by output age
against an assumed spend-age distribution. If refresh keeps nearly every output
younger than one epoch, that distribution compresses — and any genuinely old
output (cold storage, lost keys, deliberate opt-out) has a very small plausible
decoy set. Spending one later is highly identifiable.

**Compounding it:** the F1.3 spend proof requires a **public decay factor per ring
member**, so every ring member's epoch is visible by construction. Ring
composition by age is fully in the clear, which makes an anomalous ring trivial
to spot.

**Why §8.1 misses it.** §3.2(1) asserts the epoch tag "reveals nothing — millions
of outputs share an epoch." That holds only at scale *and* only while the age
distribution stays broad. Neither is true at launch, and (c) in D-2 means the
distribution may never broaden.

**Fix.** Not obvious. Decoy selection must be re-derived for AGC's actual output
age distribution rather than inherited from Monero's, and the interaction with
per-member decay factors needs the cryptographer.

**Status:** unmitigated. **Needs G7**, and should be raised alongside F1.3 rather
than after it.

---

## D-5 — One blinding-reuse bug deanonymizes the chain retroactively `MEDIUM`

**Mechanism.** Every output carries a city tag `C = v·H + r·G`. Hiding depends
entirely on `r` being fresh and unpredictable **per tag**. If `r` is ever reused,
derived from a weak nonce, or recomputed deterministically from a shared seed,
then two tags for the same city become equal or related — and both the linkage
*and* the committed city fall out.

**Why it is worth its own entry.** This is not a design flaw but a **blast-radius**
observation: the city tag is on *every output ever created*, so a single
wallet-side RNG defect is retroactive and chain-wide, not incident-local. §7.3
adds a second blinding surface (credential issuance) with the same property.

**Fix.** State it as an invariant with a test, not merely as correct code: fresh
`r` per tag from a CSPRNG, never derived from a reused nonce, never shared across
outputs or across the two blinding surfaces.

**Status:** unmitigated as a *stated* requirement.

---

## D-6 — Payout-output consolidation clusters a wallet `MEDIUM`

**Mechanism.** A payout arrives at a one-time key. If the wallet later spends it
**in the same transaction as other outputs**, all inputs of that transaction
belong to one owner by construction. Ring signatures hide which ring member is
real; they do not hide that the transaction's inputs share an owner.

**Downgraded by §7.3.** The original form of this finding assumed the platform
knew the destination key, which made the cluster immediately attributable to a
pseudonym. Blind credentials remove that premise, so this is now general
wallet-hygiene rather than a direct deanonymization path — it matters only to an
adversary who learns the destination by some other means.

**Fix.** The wallet should treat payout outputs as a segregated account: never
co-spend one with ordinary funds; churn it separately first.

**Status:** unmitigated. Cheap wallet policy, belongs with **F2**.

---

## ~~D-7~~ — Verifier-conflict table retains payout state `INFO — resolved in passing`

§7.6.1 requires Aggora to hold live `pseudonym → has-pending-payout` state to
enforce the verifier conflict-of-interest rule. The concern was that this table
would become the natural place to also keep the recipient's on-chain key.

**Resolved by §7.3:** the platform never receives a destination key at all, so
there is nothing dangerous for the table to accumulate. Recorded here only so the
constraint is not reintroduced by someone adding a "payout history" feature.

---

## D-8 — The declared city leaks ~82% of output tags, and that filters the ring ✅ `MEDIUM — accepted by the founder`

> ### ✅ RULED **MEDIUM** by the founder, 2026-08-28 — accepted deliberately, and **it must be monitored**
>
> **His decision, and his reasoning, recorded because the reasoning is the point:**
> *"I am not thinking of preventing this blockchain from hundred percent protection…
> a hundred percent guarantee is not required. But the concerns you are raising are very,
> very important and have to be monitored."*
>
> ⛔ **This is an ACCEPTANCE, not a dismissal.** `CRITICAL` (raised) → `HIGH` (the
> Adversary, after his own check) → ✅ **`MEDIUM` (the founder's ruling).** The finding is
> unchanged; **what changed is the threat model it is scored against.**
>
> **Consistent with standing precedent:** The founder overruled **F-3** on the same
> distinction — *"a targeting list, not a deanonymization."* **His standard has been the
> same for months: does it name a person?** D-8 does not, and **amounts stay hidden**, so
> a resolved cluster still reveals no holdings.
>
> ⚠️ **What "monitored" binds us to, and it is not nothing:** ⛔ **both mitigations remain
> required work** — **city-aware decoy selection**, and the **small-city pooling rule
> specified rather than promised** — and **H-3 (the miner/coinbase city rule) is a
> consensus gap that must be closed regardless of severity.**
>
> ⛔ **Not re-raisable on:** disliking the outcome, or a new severity framing. **Only if
> the model changes** — chiefly if the `R/(R+P)` refresh share is ever *measured* and
> comes out far above the assumed range.

> **Raised 2026-08-28 by the Adversary, in answer to the founder's direct question
> *"are you sure the user's privacy is not compromised?"*** ⛔ **The honest answer was
> no, and this is why.**

**Mechanism — three facts already in the design, and the damage is only in their
composition:**

1. **A spend declares the city of the output it spends.** That is exactly what the CLSAG
   third statement proves (`architecture.md` §4.3.4).
2. **A refresh is a self-send, so BOTH its outputs belong to the sender** and both carry
   the sender's city tag.
3. ⛔ **Refreshes are the large majority of all transactions** — mandatory, monthly, per
   wallet.

**Therefore, for any transaction that declares city `c`:**

| | Probability | Outputs tagged `c` |
|---|---:|---|
| it is a refresh | **~0.71** | ✅ **both** |
| it is a payment | ~0.29 | change: yes · recipient: no |

> ⛔ **P(a given output carries its creating transaction's declared city) ≈ 0.71 +
> 0.29 × 0.5 = 0.855.**
>
> ***~85% of every output on the chain has a publicly guessable city tag*** — not
> proven, simply read off the transaction that created it.

**What that does to the ring.** A transaction declares Munich; the real ring member is
Munich-tagged **by construction**. ⛔ **Decoys are selected by AGE, never by city**
(D-4's own subject), so each decoy is Munich with probability ≈ Munich's share of
outputs. Filter the ring by inferred city:

| The city's share of outputs | Expected surviving decoys | Anonymity set |
|---:|---:|---:|
| 1% *(a very large city)* | 0.15 | **≈ 1.15 of 16** |
| 0.1% | 0.015 | **≈ 1.02** |

⛔ **~85% of transactions collapse to a single candidate. The remaining ~15% fail only
because the inference was wrong.**

### 📐 Why this is the finding that matters most

**These are the same numbers as [BSC-5](rejected-ideas.md#bsc-5) — the "Version 1"
design rejected on 2026-08-28 for exactly this reason.**

> ⛔ ***AGC refused to publish a tag on every output, and then published something from
> which ~85% of them can be inferred.*** **The rejected attack arrives anyway,
> statistically, through the back door.**

⛔ **And it removes the ground the decision stood on.** The Adversary withdrew his
targeting objection that morning on the stated grounds that *"rings are intact."*
**On this reasoning they are not.**

### What is NOT claimed

- ✅ **The payer is still not named.** No wallet object, no balance, no identity, no IP.
  **RingCT and stealth addresses are untouched.**
- ⛔ **What breaks is ring anonymity** — the link between one output and the next, which
  is what keeps the transaction graph untraceable. **That was the pillar.**

### ✅ THE FIX — specified 2026-08-28, `architecture.md` §4.3.7

**Select ring decoys by GROUP as well as by age.** A Munich spend draws its ring from
Munich's group, so filtering by inferred city removes nothing. ⛔ **The ring collapse is
fixed. The headcount is not, and stays accepted at `MEDIUM`.**

> ✅ **Both objections below were answered by grouping for DECOY SELECTION only, never
> for the declaration.** The declared index stays the **exact city**, so consensus credits
> correctly, §0 is untouched, and it costs **zero bytes**. ⛔ **And it is NOT
> genesis-frozen** — decoy selection is standardised *wallet* policy, not a consensus
> constant.
>
> ∎ **Acceptance criterion, checkable in a test:** ***no transaction's ring may contain a
> member outside its declared group.***

*The original statement, kept because the reasoning is why the fix has the shape it has:*

~~**Select ring decoys by city as well as by age.** If a Munich spend draws its ring from
Munich-inferred outputs, the filter has nothing to remove.~~

1. ⛔ It makes decoy selection depend on a **public attribute**, and **D-4 already
   records that mandatory refresh distorts the age distribution.** Distorted on two axes
   is a research problem, not a tuning problem.
2. ⛔ **A small city has too few outputs to supply 15 decoys — so small cities cannot
   form rings at all** unless they are **pooled into groups large enough to be a decoy
   set.**

> 📐 **Which reframes the small-city pooling condition entirely.** It was accepted on
> 2026-08-28 as protection for towns of 40,000. ⛔ **It may instead be the mechanism that
> lets rings exist at all — and its rule is still unspecified.**

### ∎ CRYPTOGRAPHER'S CHECK — same day. **The finding survives. Three amendments.**

**H-1 ⚠️ The number is 0.819, not 0.855 — and the correction is my own stale figure.**
The 0.71 refresh share divided by **82,080 tx/day**, which came from the superseded
2.4–3.5 KB estimate. At the derived **2,356 B → 127 tx/block → 91,440 tx/day**:

> refresh share **0.638**, so **P(inference correct) = 0.638 + 0.362 × 0.5 = 0.819.**

**Full outcome distribution of the filter** `[COMPUTED]`, `q` = the city's share of outputs:

| `q` | clean deanonymisation | no result *(inference failed)* | expected surviving decoys |
|---:|---:|---:|---:|
| 1% *(very large city)* | **70.4%** | 15.6% | 0.150 |
| 0.1% | **80.7%** | 17.8% | 0.015 |

⛔ **The correction moves the headline from ~85% to ~70–81%. It does not change the
conclusion.**

**H-2 🔴 The framing is wrong in a way that makes it WORSE — the attack peaks at LAUNCH.**
**The refresh share is not a constant. It is `R / (R + P)`** — refresh traffic over
refresh plus payment demand. ⛔ **`R` is FORCED** (every wallet, every month, no choice);
**`P` is VOLUNTARY.** In a young currency with little commerce, **`P → 0` and the share
→ 1**, so:

> ⛔ ***P(inference correct) → 100% at cold start, and falls as real commerce grows.***
> **The attack is strongest exactly when the chain is youngest and the user base
> smallest.**

⛔ **And it compounds with a finding already on file.**
[`FCMP-and-launch-anonymity.md`](FCMP-and-launch-anonymity.md) §8.1: **AGC deletes
Monero's free cold-start defence** — *"you cannot avoid transacting during cold start"*,
because refresh is mandatory. **So early users are forced to transact, and their
transactions are the most inferable that will ever exist.** *Two findings that were
independent are now one.*

**H-3 ⛔ A hole neither of you named: what city does a MINER declare?**
Every step of D-8 assumes an output has a **creating transaction that declared a city**.
⛔ **Coinbase outputs do not.** And `architecture.md` §10.3 keeps **miners' location
unknowable** — *miners have no city.*

> ⛔ **So `architecture.md` §4.3.1 has no rule for spending a mined coin.** The CLSAG
> binding proves the declared index equals the real ring member's committed tag — **a
> coinbase output has no such tag, or a null one.** **This is unspecified and it is on
> the consensus path.**

⚠️ *As a D-8 mitigation it is worth nothing* — one coinbase output per block against
~182,000 outputs/day is **~0.4% of the decoy pool.** `[COMPUTED]` **But it is a live gap
in the adopted design, found while checking something else.**

**H-4 ⚠️ And the user-side mitigation is a defection that defunds the user's own city.**
City membership is **self-declared and unverified** (`city-treasury.md` §6.5.2), so a
privacy-conscious wallet could **randomise its tags** to poison the inference. ⛔ **Their
demurrage would then fund cities they do not live in.** *Privacy pressure pushing users
to misdeclare, and misdeclaration defunding the civic bargain, is a perverse incentive
with no answer proposed.*

### ⬜ Status

| | |
|---|---|
| Raised | 2026-08-28, by the Adversary |
| Arithmetic checked | ✅ **Same day, by the Cryptographer. Survives; headline corrected 85% → ~70–81%** |
| Still unverified | ⛔ **The `R/(R+P)` model, and everything downstream of it, is `[COMPUTED from ASSUMED demand]`. Nothing here is measured** |
| ⛔ **Not reviewed** | **The adopted design has never had an Adversary session.** D-8 came out of a single question, not a review |
| Blocks | ✅ **Nothing. Accepted at `MEDIUM` by the founder 2026-08-28.** ⛔ *Both mitigations and H-3 remain required work* |
| New work it created | ⛔ **H-3 — the coinbase/miner city rule is unspecified and on the consensus path** |

---

## Design tension — refresh batching pulls three ways, and F2 will settle it by accident

Not a finding, but a decision nobody has made and everyone's work depends on.

A wallet's monthly refresh (§3.2(3)) can settle its outputs **in one transaction
with many inputs**, or in **one transaction per output**. Same 0.5%, same money —
but very different consequences:

| | Batch (one tx, N inputs) | Separate (N txs) |
|---|---|---|
| Transaction fees | **low** | N× higher |
| **D-2** timing fingerprint | a monthly **burst** per wallet | spreadable across the epoch |
| **D-6** clustering | inputs provably share an owner | no co-spend signal |
| Deposit count seen by consensus | **1 per wallet** | **1 per output** |

**On the clustering risk, precisely.** Batching does *not* directly link specific
outputs: each input carries its own ring, so an observer learns "one owner spent
N outputs, each hidden among 16" — not which N. The danger is conditional: if any
single input's real member is identified by other means, co-spending implicates
the rest. That is why **D-6 is stated for payout outputs specifically** — there
the adversary may already know one input (the payout destination), which converts
a weak signal into a strong one. For ordinary outputs with nothing known, batching
is a *weaker* concern than D-6 implies.

**The likely right answer**, though it needs deciding rather than assuming:
batch ordinary refreshes (cheap, and the clustering risk is conditional), **never**
batch a payout output with anything (D-6), and **spread the batches across the
epoch** rather than firing them all on one day (D-2).

**Why it must be written down.** The deposit count that §4.2.2's buckets measure —
and anything built on it — means *"active wallets"* under batching and *"outputs
held"* under separate refresh. Those are different quantities, and if refresh
policy is left to wallet implementers it will differ between wallets and drift
over releases, making any count-based mechanism's behaviour unstable for reasons
nobody can see.

**Owner: F2** (wallet auto-refresh), currently unspecified.

## The two patterns underneath

**D-1, D-3 — the map is protected, the query is not.** Considerable cryptography
hides the user's city *in chain data*, and then it leaks through the channels
used to *read* that data or to reach the social layer. Any new read path should
be checked against this before it ships.

**D-2, D-4 — demurrage forces behaviour, and behaviour is a fingerprint.**
Monero's privacy partly rests on users being free to do nothing. AGC removes that
freedom by design: every holder must generate periodic traffic, forever, in
proportion to what they hold. That is a category of exposure the base chain does
not have, and §8.1 does not model it.

## Suggested order

1. **D-1** — smallest change, largest immediate return; fold into the F3 RPC spec
   before it is written rather than after
2. **D-3** — a deployment decision, not a code change
3. **D-5** — one invariant and one test, while both blinding surfaces are still
   being built
4. **D-6** — wallet policy, cheap, belongs in F2 alongside D-2
5. **D-2** — needs real scheduling design
6. **D-4** — needs G7 and should ride with F1.3

---

## ⚔️ J-8 … J-14 — the 2026-08-28 adversarial session on `WATER`, decoy groups and city activation

> **Three mechanisms written on 2026-08-28 (`architecture.md` §4.3.6, §4.3.7, §4.3.8),
> attacked the same day at the founder's instruction** — *"reviewed by the people who proposed
> them. That is how D-8 happened."*

### 🔴 J-8 — `WATER` is a purchasable opt-out, and mining is permissionless `HIGH`

**§4.3.6 says a miner's change output stays `WATER` forever. Anyone can be a miner.**

**Attack:** a wealthy holder **rents hashrate for one block**, obtains a `WATER`-tagged
output, and moves their holdings through it. From then on their demurrage funds **all
cities equally and never their own**, and their ring draws from **the largest, oldest
decoy pool on the chain.**

> ⛔ ***A rich user buys the best anonymity set on the chain and opts out of the civic
> bargain, for the price of one block.***

⚠️ **Redirection, not avoidance** — the demurrage is still paid. **That is the only reason
this is `HIGH` and not `CRITICAL`.**

✅ **FIX — cheap:** ***`WATER` may be RECEIVED but not RETAINED.*** A spend of a
`WATER`-tagged output must declare a **roster** city — self-declared and unverified like
everyone's. **`WATER` becomes a one-hop transit tag, not a residence.** §10.3 survives:
self-declaration reveals a *choice*, not a *location*.

### ⚠️ J-9 — the `WATER` pool inverts over the chain's life `MEDIUM`

At launch `WATER` holds coinbase **plus every pre-activation user** — a large crowd.
**As cities activate, users leave.** ⛔ **Late in life it is miners only — ~720 outputs a
day, an extremely regular population** — and **the last pre-activation towns hide among
miners alone, conspicuously.**

### ⚠️ J-10 — same-city decoys make the attack they fix MORE accurate `MEDIUM`

**Every ring is now, by construction, 16 outputs of one declared city** — so **a ring is a
100%-accurate city label for 16 outputs at once**, and outputs appear in many rings.

> ⛔ ***D-8's inference goes from 82% to CERTAINTY for any output that has ever been a
> decoy.***

✅ **The ring is unharmed** — the filter still removes nothing, so 16-of-16 holds.
⛔ **But everything that rested on 82% now rests on 100%: the per-city headcount becomes
exact, and so does the per-city wealth distribution.**

### J-11 — wallet and attacker share an inference by luck, not by design `LOW`

The wallet picks decoys it *infers* are same-city; the attacker filters on the same
inference from the same data. ✅ **They agree, so nothing is filtered.** ⚠️ **But ~18% of
ring members are not actually the declared city, and a BETTER-informed attacker filters
exactly those** — a ring of 16 becomes ~13 against them. *Recorded, not alarming.*

### 🔴 J-12 — activation retroactively deanonymizes everyone who was waiting `HIGH`

**To switch from `WATER` to declaring a city, a user must spend a `WATER` output and
create a city-tagged one.** ⛔ ***That transaction IS the link.***

> ⛔ ***Activation does not begin a user's city history — it JOINS it to their WATER
> history. Their pre-activation anonymity was borrowed, and the switch spends it,
> retroactively, for the whole town, at roughly the same moment.***

✅ **FIX:** **pre-activation outputs stay `WATER` for life; only NEW outputs carry the city
tag.** ⚠️ **Cost: a permanent tail of `WATER` outputs** — ⛔ **and this CONFLICTS with
J-8's fix.**

### 🔴 J-13 — Sybil-forced activation `HIGH` ⬜ **no fix proposed**

**Wallets are free and membership is self-declared.** An attacker creates **100 wallets in
a town of twelve** → the threshold trips → activation fires. ⛔ **The twelve are exposed in
a cohort of 112, of which the attacker controls 100.**

> ⛔ ***The attacker chooses when a town loses its crowd, and supplies the crowd himself.***

⚠️ **F-1's shape again: a defence keyed on a count the attacker can inflate for free.**

### ⚠️ J-14 — the threshold is stated in units the chain cannot count `MED-HIGH`

*"~100 wallets."* ⛔ **There are no wallets on the chain.** You would count **outputs** or
**deposits** — ⚠️ **J-4 verbatim: *`k_in` counts deposits, not payers.*** ***The threshold
means different things under different wallet refresh policies, and F2 has not fixed
one.***

### ∎ Verdict

| | |
|---|---|
| **§4.3.6 `WATER`** | ⚠️ **survives with one change** (J-8's transit-only rule) |
| **§4.3.7 same-city decoys** | ⚠️ **survives, weakened** (J-10, J-11) |
| **§4.3.8 city activation** | ⛔ **DOES NOT SURVIVE AS WRITTEN** — J-12, J-13, J-14 |

⛔ **And J-8's fix conflicts with J-12's** — one requires `WATER` to convert on spend, the
other requires it never to. ***Whoever resolves §4.3.8 must hold both.***

---

## 🔴 J-15 — **The demurrage amount sequence is a fingerprint. Perfect rings do not stop it.** `HIGH`

> **Found 2026-08-28 by the founder, by refusing to accept the hand-waving** — *"How is Sam
> exposed? It's just a demurrage going from his wallet to the wallet of Weimar."*
> ⛔ **He was right that a single transaction reveals nothing. The exposure is elsewhere,
> and it is not where the Adversary had been looking all day.**

### The mechanism — one division, no cryptanalysis

**A passive holder's demurrage payments are a geometric sequence with ratio `0.995`:**

| Month | Holder of 1,000 AGC pays |
|---:|---:|
| 1 | **5.0000** |
| 2 | **4.9750** |
| 3 | **4.9501** |
| 4 | **4.9254** |

> 🔴 ***`payment_{n+1} / payment_n = 0.995`, every time. That sequence is a fingerprint, and
> it is written on the chain in the clear.***

⛔ **Sort a city's public payments and look for chains where each is 0.995× the last.** In
a town with four users, **four curves fall out at a glance** — and each gives that
holder's **balance at every point** (`200 × payment`) and their **whole history**.

### ⛔ Why this is worse than everything else found today

| | |
|---|---|
| ⛔ **It does not need a broken ring** | *the link is arithmetic, not cryptographic* |
| ⛔ **Same-city decoys (§4.3.7) do not fix it** | the link is not through the ring |
| ⛔ **City activation (§4.3.8) does not fix it** | ditto |
| ⛔ **Deferring the destination does not fix it** | *holding the money changes who receives it, not what was written down* |
| ⚠️ **It breaks only if the balance changes unpredictably** | i.e. **if you transact** |

> ⛔ ***It therefore targets PASSIVE HOLDERS precisely — exactly the people demurrage exists
> to push, and exactly the people most likely to be wealthy.***

⚠️ **It is verifiable with one division.** *No cryptanalysis, no clustering model, no
assumption about adoption. That is what makes it serious.*

### 🔴 And it is an argument against the H-5 ruling itself

**The founder accepted public amounts on the stated understanding that a public amount is *one
unlinked output's value*.** ⛔ ***It is not. A SEQUENCE of them is a signature.***

⚠️ **Not a reversal — the trilemma is still a theorem and the other two legs are still
refused.** ⬜ **But the leg that was given up costs more than it was costed at.**

### ✅ [ATP-1](rejected-ideas.md#atp-1) is PARTIALLY REVERSED — quantisation works here

**ATP-1 killed quantisation because it cannot blunt *targeting*** — *"roughly 1,000 AGC"
ranks as well as "1,000 AGC."* ✅ **That reasoning was correct and stands.**

⛔ **But the fingerprint is a different attack, and quantisation defeats it.** At
`Q = 0.1 AGC`:

| Month | Exact | Quantised |
|---:|---:|---:|
| 1 | 5.0000 | **5.0** |
| 2 | 4.9750 | **5.0** |
| 3 | 4.9501 | **5.0** |
| 4 | 4.9254 | **4.9** |

> ✅ ***Every holder between 1,000 and 1,020 AGC produces the identical staircase. The
> 0.995 test returns nothing. The thread breaks.***

📐 ***Quantisation's value is not against targeting. It is against LINKING — it merges
holders into indistinguishable bands. We dismissed it for failing at a job it was never
good at, and never tested it at the one it is.***

⚠️ **Its costs from ATP-1 still stand in full:** a flat quantum is **regressive** — a 1 AGC
holder owes `0.005` and pays `0.1`. ⛔ **And the same limit as everything else today: in a
four-person town the four holders land in four different bands anyway. It works with a
crowd and not without one.**

### ⬜ Status

| | |
|---|---|
| Found | **2026-08-28, by the founder** |
| Verified | ✅ arithmetic checked; ⛔ **not measured against a real chain, which does not exist** |
| Severity | 🔴 **HIGH** — ⬜ *not yet ruled on by the founder* |
| Fix on the table | ✅ **quantisation, as an anti-linking measure** — ⛔ **regressive, and needs a band design ATP-1 did not attempt** |

---

## ⚠️ J-16 — **A congested chain fines users for its own congestion** `MED-HIGH` · ✅ **mitigated 2026-08-28**

> **Found while answering the founder's question *"what does 1.29M wallets mean?"*** — ⛔ *the
> throughput cap and the dormancy surcharge were designed in different documents four
> months apart, and nobody had multiplied them together.*

### The mechanism

**The chain supports ~1.29M actively-refreshing wallets** (T-2). Beyond that, blocks fill
and **refreshes compete with payments for space.**

⛔ **But §3.5 runs a clock: refresh within the window, or your rate quadruples to
2%/month.**

> 🔴 ***A user whose refresh cannot get mined — because the chain is full — is surcharged
> 4× for a network condition they do not control. They tried. The chain was full. They pay
> anyway.***

### ⛔ And it is regressive twice over

**A congested chain fills with whoever pays most.** ⛔ **The refreshes crowded out are the
smallest holders'** — *their demurrage is small, so a fee is large relative to it* — ⛔
***and the surcharge then takes 4× from exactly those people.***

⚠️ **F-5's incidence argument, arriving in a different mechanism.**

### ✅ MITIGATED 2026-08-28 — **the founder widened the window from 3 to 6 epochs**

**Congestion must now persist for half a year to fine anyone.** ⛔ **Not eliminated** — a
sustainedly congested chain still does it — **but the exposure doubles.**

⚠️ **And it softens the surcharge's own purpose**, which the founder adopted over adversarial
objection on 2026-08-15. *Recorded as a deliberate softening, not a reversal.*

### ⬜ Answers not taken

**Exempt an output from the surcharge if the chain was above some fullness during its
window** · **make the clock count available block space rather than epochs** · **or size
the chain so it never happens.** ⛔ *None costed.*
