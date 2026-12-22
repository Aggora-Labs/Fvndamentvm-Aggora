# AggoraCoin (AGC) — Architecture & Design Specification

> 🜁 **Aleo base change (2026-09-17):** read [`ALEO-BASE-CHANGE.md`](ALEO-BASE-CHANGE.md) before acting on anything here — it is the canonical register of what the move off Monero preserved and what it broke.
>
> ⚠️ **The design travels; the base beneath it does not** — ~140 references here name Monero. Phase 5's external-audit requirement is unchanged by the move.

> ⛔ **Ideas this document rejected live in [`rejected-ideas.md`](rejected-ideas.md)** — the reasoning that killed each one, so none is re-proposed without it.

> **Status:** Design specification (pre-implementation)
> **Base:** Fork of Monero (`github.com/monero-project/monero`)
> **Purpose:** This document is the authoritative architectural reference for building AggoraCoin. It is written to be used as a working context file during development (e.g. with Claude Code in a terminal). It captures *what* to build and *why*, flags which parts are standard vs. research-grade, and records the threat model so security decisions are not silently undone.

> 📊 **Visual overview — [the economy in one diagram](economy-design-diagram.md)**.
> Every value flow on one canvas — emission to miners and cities, demurrage from
> holders to their own city, payouts to workers, the Air drain, fees, and coins
> lost to dead keys — plus the gates a city treasury must pass before anything
> leaves it. Colour distinguishes the three flows that **create** supply from the
> ones that only **move** it, which §10.3 calls the easiest mistake to make here.
> Start there for orientation; this document remains authoritative for detail.

> **⚠️ IMPORTANT — Read before building:** Several components below (demurrage consensus rules, autonomous on-chain treasury, demurrage inflow privacy) are **research-grade cryptography**, not assembly of existing parts. They MUST receive professional cryptographic review and audit before mainnet. This document marks each such section with `[RESEARCH-GRADE]`. Do not ship these to mainnet on the strength of this document alone.

> **⚠️ Legal note:** AGC is a privacy coin. Privacy coins face active regulatory pressure (EU MiCA high-risk classification, planned EU privacy-coin service ban ~2027, exchange delistings in multiple jurisdictions). Consult a crypto-literate lawyer about incorporation, jurisdiction, and marketing language **before** significant build-out. Do not market AGC as "trustless" or "unstoppable" — the trust model below is an honest, *distributed-but-not-trustless* design.

---

## 1. Project Overview

### 1.1 What AGC is

AggoraCoin (AGC) is a privacy-preserving cryptocurrency with a **demurrage** mechanism (coins lose value if held dormant) where the demurraged value flows to a **city treasury** — a local community fund. The currency is paired with, but cryptographically separated from, **Aggora.org**, a pseudonymous Reddit-style social platform organized by city ("Orbits").

Cities use their treasury to fund local tasks. Members propose tasks, bid on them, complete them, and are paid from the treasury after verification — all without linking the recipient's real-world or pseudonymous identity to their on-chain wallet.

### 1.2 The two layers (and the wall between them)

```
┌─────────────────────────────┐         ┌─────────────────────────────┐
│      SOCIAL LAYER           │         │       VALUE LAYER           │
│       (Aggora.org)          │         │        (AGC chain)          │
│                             │         │                             │
│ - Pseudonymous accounts     │   NO    │ - Monero-fork wallets       │
│ - City "Orbits"             │ DIRECT  │ - Demurrage + city tags     │
│ - Task proposals/bidding    │  LINK   │ - Autonomous city treasury  │
│ - 4-verifier approval       │ ◄─────► │ - One-time-key payouts      │
│ - Governance/discussion     │         │ - RingCT hidden amounts     │
└─────────────────────────────┘         └─────────────────────────────┘
```

**The wall is the core privacy guarantee.** Aggora pseudonyms and AGC wallets are **deliberately kept separate**. Aggora never learns which wallet belongs to which pseudonym, and the chain never learns which pseudonym or city a wallet belongs to. Every design decision below preserves this wall.

### 1.3 Naming glossary

| Term | Meaning |
|---|---|
| **AGC** | AggoraCoin, the currency / chain |
| **Aggora.org** | The social platform (Reddit-clone), pseudonymous |
| **Orbit** | A city / geographic community on Aggora |
| **City node / City treasury** | Autonomous on-chain state holding a city's demurrage funds |
| **Demurrage** | Value lost by dormant coins, routed to the holder's city treasury |
| **Refresh / re-mint** | Wallet auto-spending a coin to itself; settles accrued demurrage and resets its epoch (the "stamp") |
| **Epoch** | Time/block window used to age outputs for demurrage |
| **Verified tick** | The event when all task verifiers approve, triggering a payout |
| **City tag** | Blinded data on an output indicating its destination city treasury |

---

## 2. Why Monero (fork decision)

> ⬜ **Scaling beyond the L1 — [`L2-layer-considerations.md`](L2-layer-considerations.md) (2026-08-28).** Exploratory only; **nothing there is a decision**, and the L1 must ship first. ⛔ **The one item it raises that is NOT deferrable:** the genesis freeze list should be checked once against *"could a city-scoped settlement layer be added later without a hard fork?"* — frozen parameters cannot be revisited.
>
> ⚠️ **Read alongside [`Monero-framework-limits.md`](Monero-framework-limits.md) (2026-08-27)** — what this decision turned out to cost, measured, and which of AGC's walls are **not** Monero's and would follow the design to any base chain. ⬜ **It decides nothing and does not supersede this section.** Its companion, [`AGC-core-requirements.md`](AGC-core-requirements.md), states AGC's requirements framework-independently.

**Decision: Fork Monero, not Firo / Zcash / others.**

Rationale specific to AGC:

1. **No stored balances.** Monero has no account balances. A "balance" is computed locally by the wallet via its view key by scanning for owned outputs. The chain can only see *that* an output was spent (its key image appears), never the amount, owner, or remaining balance.
2. **Demurrage-on-dormancy fits Monero's grain.** Because you cannot decay a balance the protocol cannot see, AGC uses *demurrage-on-dormancy* (did this output get touched within N epochs?) rather than *demurrage-on-balance*. Spending is the one observable act, so "an output that has never produced a key image is dormant" is natural to detect.
3. **Privacy primitives already present.** RingCT (hidden amounts), stealth addresses (one-time recipient keys), Dandelion++ (IP obfuscation), ring signatures / FCMP++ roadmap (sender ambiguity) — all reusable.
4. **Firo was rejected** because its Bitcoin-derived transparent-base architecture and burn-and-redeem model do not hide application-layer routing (the city-tag seam) as cleanly, and its privacy is not mandatory-by-default at the base layer.

**Inherited for free from Monero:** stealth addresses, RingCT, ring signatures, Dandelion++, RandomX (CPU mining), the UTXO/output model, key images for double-spend prevention.

**Net-new to build on top:** epoch tags, demurrage accrual consensus rules (stepped, 0.5%/mo), demurrage routing, blinded city tags, autonomous city treasury, verifier-authorized payouts, founder-multisig platform pointer.

---

## 3. Core Concept: Demurrage — Stepped (Wörgl-Style), 6%/year

### 3.0 Model decision

AGC uses **Blend 2 (Wörgl-style stepped demurrage) with Option A (active users pay)**. The target is a **6% annual** demurrage applied as a flat **monthly step of 0.5%** (nominal). Each elapsed epoch (month) reduces a coin's value by 0.5% of its then-current value; with monthly compounding this works out to **~5.84% effective per year** — this nominal reading is the fixed design choice (see §3.1). Every holder contributes continuously; activity does *not* let a user escape the fee — it only carries the coin forward, exactly as buying a monthly stamp kept a Wörgl note valid.

**This replaces the earlier "expiry window / lose-everything-on-deadline" model.** Coins do NOT expire or get destroyed. They simply step down 0.5% per month, forever, with the stepped-off value flowing to the city treasury. The cruel "miss the deadline, lose it all" timer is gone.

#### The historical analogy (build a cryptographic Wörgl)

| Wörgl (Austria, 1932–33) | AggoraCoin |
|---|---|
| A banknote | An output (coin) |
| One month | One **epoch** (= 1 month) |
| Buying & sticking a stamp | The wallet's **refresh** (self-send) |
| Stamp revenue → town | Demurrage → **city treasury** |
| Un-stamped note loses 1%/mo | Un-refreshed coin accrues 0.5%/mo owed |
| Activity keeps note valid but still costs a stamp | **Option A:** refresh still pays the accrued demurrage |

Wörgl is the one demurrage system in history that demonstrably worked (faster circulation, lower unemployment) until shut down by the central bank. AGC is, deliberately, its cryptographic descendant.

### 3.1 The output lifecycle

Every AGC output carries an **epoch tag** = the epoch it was minted in. Demurrage accrues at **0.5% per elapsed epoch (month)** against the output's value. The accrued demurrage is settled (peeled off to the city treasury) whenever the output is next spent or refreshed; the remainder continues as a fresh output with a new epoch tag.

```
   ┌──────────────┐
   │ Output minted│  ← epoch tag E, value V, blinded city tag attached
   │  (epoch E)   │
   └──────┬───────┘
          │  time passes; each elapsed month accrues 0.5% owed
          ▼
   ┌─────────────────────────────────────────────┐
   │ accrued_demurrage = V × (1 − 0.995^months)   │   months = current_epoch − E
   │ spendable_value   = V × 0.995^months         │
   └──────┬──────────────────────────────────────┘
          │  on next spend OR refresh:
          ▼
   ┌────────────────────────────┐     ┌──────────────────────────────┐
   │ peel off accrued_demurrage │────►│ → city treasury (blinded,    │
   │ to city treasury           │     │   hidden amount, stealth addr)│
   └──────┬─────────────────────┘     └──────────────────────────────┘
          │  remainder
          ▼
   ┌────────────────────────────┐
   │ fresh output, new epoch tag│ ── loops (or is the payment to a payee)
   └────────────────────────────┘
```

**Worked numbers (100 AGC minted at epoch 0, never spent until shown; nominal 0.5%/mo compounding, value = 100 × 0.995^months):**

| Months held | Spendable value | Cumulative to city |
|---|---|---|
| 1 | 99.50 | 0.50 |
| 6 | ~97.04 | ~2.96 |
| 12 | ~94.17 | ~5.83 *(~5.84% effective/yr)* |
| 24 | ~88.67 | ~11.33 |

> **RESOLVED — nominal:** "6%" means **nominal monthly 0.5%**. With monthly compounding this is `0.995^12 ≈ 0.9416`, i.e. **~5.84% effective per year**. This is the chosen, fixed interpretation: a flat 0.5% step per elapsed epoch, no adjustment. (The alternative — forcing exactly 6.00% effective via a 0.5143%/mo step — was considered and rejected in favor of the cleaner, rounder 0.5%/month step.)

### 3.2 The four mechanisms

**(1) Epoch tag at output creation — `[STANDARD]`, cheap.**
One public field per output: the epoch it was minted in. Reveals nothing — millions of outputs share an epoch; no amount or owner. Anonymity set preserved. Epoch length is fixed by consensus at **1 month** (expressed as a block count, e.g. ~30 days of blocks).

**(2) Demurrage accrual as a consensus rule — `[NEW CONSENSUS LOGIC]`.**

> ### 📌 CANONICAL — ✅ **REDEFINED 2026-08-28 (founder). Quote this block, do not paraphrase it.**
>
> **The consensus rule is an INEQUALITY over an exact integer bound, not the output of a
> floor loop.**
>
> ```
> n = current_epoch − output.epoch_tag          the output's own age, PUBLIC
>
> k(n) = ⌊ (995/1000)^min(n,6) · (980/1000)^max(n−6,0) · 2^64 ⌋
>                                          repeated integer multiply-and-shift
>                                          — NEVER a float
>
> RULE:  owed · 2^64  ≥  a · (2^64 − k(n))
> ```
>
> where `a` is the spent output's committed amount and **`k` is a public scalar the
> verifier derives from the public epoch tag.**
>
> ⛔ **`k` is PIECEWISE, because §3.5's dormancy surcharge is a decided mechanism**
> (the founder's final order, 2026-08-15): **epochs 1–6 at `995/1000`, epochs 7+ at
> `980/1000`** — ⚠️ **the boundary moved from 3 to 6 on 2026-08-28 (§3.5), so this
> formula changed the same day it was written. Twice.** ⚠️ **CORRECTED 2026-08-28, the same day this block was
> written — the first version quoted a single rate and silently dropped the surcharge.**
>
> ✅ **The two rates do NOT break linearity, and this was checked rather than assumed.**
> `n` is public, so `k(n)` is still **one public scalar per ring member** — the formula
> is piecewise, the statement is not. **`[COMPUTED]`** *(`SPEC-agc-phase-1` NFR5 calls
> accrual "path-dependent"; that is true across refreshes, because refreshing resets `n`.
> **Within a single spend the owed amount is a function of the output's own public age,
> which is all the proof needs.**)*
>
> ⛔ **Why it was changed — this is the whole reason:** *Pedersen commitments are
> homomorphic under addition and scalar multiplication. **They are not homomorphic under
> integer floor division.*** The previous rule — an `O(months)` loop with a floor at
> every step — **cannot be expressed in the algebra CLSAG and RingCT live in**, so the
> spend proof (F1.3) could not be built without an arithmetic circuit. **The inequality
> form is linear, so it folds into CLSAG.** Construction: **§4.3.5.**
>
> | | |
> |---|---|
> | Discrepancy vs the old loop | ⛔ **≤ `months` atomic units — ≤12 nano-AGC at monthly refresh**, and it lands **in the treasury's favour** |
> | **C-1** (never a float) | ✅ **PRESERVED and strengthened** — `k` is pure integer arithmetic and is a *single published scalar*, not a loop each node re-runs |
> | **C-4** (treasury rounds up) | ✅ **PRESERVED — the inequality *is* rounding up.** The rule was already phrased *"route **at least** the accrued amount"* |
> | **C-5** (`O(months)`) | ✅ **IMPROVED** — computing `k` is verifier-side on public data, **outside any proof** |
> | ⛔ **Cost** | **The 9,929 cross-implementation test vectors must be regenerated**, and Rust/C++ bit-for-bit agreement re-established against the new definition |
>
> ⛔ **`slack = owed·2^64 − a·(2^64 − k)` MUST be deterministic — always the minimum.**
> A prover free to choose how much to overpay makes the chosen value a **covert channel
> and a wallet-vendor fingerprint.** *Mandated at the same level as C-4's rounding
> direction.*
>
> ⛔ **The alternative was rejected: [ARCH-13](rejected-ideas.md#arch-13) — keep the loop
> and prove it in an arithmetic circuit.**

Spending an output requires settling its accrued demurrage. Consensus computes `accrued = V × (1 − step^months)` deterministically from the output's epoch tag and the current epoch, and **requires** the transaction to route at least that much to the output's city treasury. Monero has no notion of value changing with age, so this is genuinely new verification logic. The arithmetic is deterministic and cheap; the hard part is doing it over *hidden* amounts (see §4, §5.4) — `[RESEARCH-GRADE]`.

> There is **no expiry / no destruction**. An unspent coin just keeps accruing. Optionally apply a **floor** (Blend 4) so a permanently-lost wallet never grinds below, say, 50% of face — protects against irreversibly lost keys. **OPEN DECISION — see §3.3.**


> ### ✅ CADENCE DECIDED 2026-08-28 (founder) — **monthly is the standard; six months is slack, not a schedule**
>
> ***"The monthly refresh is the standard that we have to also project to the public and
> the users. Six months is the standard deadline… the monthly refresh is the standard
> guideline we would recommend."***
>
> | | |
> |---|---|
> | **Wallet default and public guidance** | ✅ **monthly** |
> | **§3.5's 6-epoch boundary** | ⚠️ **a safety margin against congestion ([J-16](deanonymization-review.md)) — NOT a target** |
>
> ⛔ **The ~6.4M capacity lever is therefore DECLINED, deliberately.** *A 5-epoch cadence
> would have given ~5× the wallets, and it is refused because* **§3.2(3)'s second reason
> for refresh survives the rule change: the monthly rhythm IS the Wörgl stamp, and it is
> what makes demurrage reach treasuries steadily rather than in lumps.**
>
> #### ⛔ AND THE CADENCE MUST BE A REQUIREMENT, NOT A SUGGESTION
>
> ⚠️ **A gap between "recommended" and "permitted" is a privacy surface.** If 99% of
> wallets refresh monthly and a few use the slack, ⛔ **those few are conspicuous** —
> **D-1's lesson: an opt-in path makes its users the signal.** ⚠️ *And a fee-optimising
> wallet author will read "surcharge after 6 months" and build a 6-month wallet.*
>
> > ⛔ **F-6 applies: one shape, unconditionally. The cadence is part of the shape.**
>
> ✅ **And the phase must be RANDOMISED within the month** — every wallet refreshing at its
> own habitual local hour **is D-2's timezone fingerprint.** *A monthly cadence with a
> random offset has the rhythm without the signal.* ⬜ **Not currently specified.**

**(3) Refresh = re-mint, and it PAYS (Option A) — `[WALLET ENGINEERING]`.**
To keep coins fresh (small epoch gap, simpler proofs, and to realize the "stamp" rhythm), the wallet **automatically** self-sends each output periodically. Under **Option A**, a refresh is a normal spend: it **settles the accrued demurrage to the city** and emits a fresh output (new epoch tag) for the remainder. To observers, a refresh is indistinguishable from any other transaction. **The wallet does this in the background; the user does nothing.** Active users therefore pay 6%/yr smoothly as they go — activity keeps coins fresh but does *not* dodge the fee.

> Why refresh at all if spending already settles demurrage? Two reasons: (a) it bounds `months` so accrual math and range proofs stay small/bounded, and (b) it realizes the periodic "stamp" rhythm so demurrage reaches city treasuries steadily rather than only when a user happens to spend. Refresh cadence ≈ once per epoch.

**(4) Demurrage routing to treasury — `[RESEARCH-GRADE]` — the hard part.**
The peeled-off demurrage goes to the output's city treasury as part of the same transaction: blinded city tag, RingCT hidden amount, stealth-address receipt. Because the **wallet** constructs this (and may see its own amounts via view key), the protocol does not need to reach into hidden outputs to *compute* the amount — but consensus must still *verify* the correct amount was routed without seeing it (commitments + range proofs; see §5.4). ~~Residual risk: an observer telling a tx is a demurrage payment to a specific city — mitigated by hidden amounts + hidden treasury + stealth addresses + batching (§4, §8).~~

> ⚠️ **AMENDED 2026-08-28 — §4.3.1.** The "residual risk" above is **no longer a risk; it
> is the design.** A settlement **declares its destination city in the clear**, and the
> peel-off is a **consensus-state credit rather than a stealth output** (§4.3.2).
> **The amount stays hidden, the per-output city tag stays committed, and the ring is
> untouched.** ⛔ *This sentence is the clearest example of the pattern §4.3 records: a
> privacy property asserted before it was costed, and it cost 7.2 GB per transaction.*

### 3.3 Key parameters (now mostly fixed by Blend 2)

| Parameter | Value / Decision | Notes |
|---|---|---|
| Demurrage model | **Blend 2 + Option A** | Wörgl-style, universal, active users pay |
| Annual rate | **6%/year** | target |
| Epoch length | **1 month** (in blocks) | the Wörgl "stamp" rhythm |
| Per-epoch step | **0.5%/month (nominal)** — RESOLVED | flat 0.5% per elapsed epoch → ~5.84% effective/yr (§3.1) |
| Refresh cadence | ~once per epoch (automatic) | bounds accrual math; realizes stamp rhythm |
| Expiry | **None** — coins never destroyed | replaces old expiry-window model |
| Floor (optional) | e.g. 50% of face | **OPEN: protect lost-key wallets? (Blend 4)** |
| `ROSTER_MIN_POPULATION` | **the minimum population for a city to be official on the roster — its only job; gates nothing** | **40,000 people** ⛔ *hard number, fixed 2026-08-22; genesis-frozen under G3* — the floor by which the ~15,000-city list is compiled, so every inhabited part of Earth can participate. Every roster city is a full member with its own treasury and receives Earth and Water unconditionally. **Canonical statement:** [`city-treasury.md`](city-treasury.md) §2 |
| Publication window | **3600 blocks (5 days)** = `BLOCKS_PER_PUBLICATION_WINDOW`; `BLOCKS_PER_EPOCH` = 6 × it | treasury inflow odometer cadence (§5.5) |
| **Demurrage on city treasuries** | **NONE — treasuries are exempt (§5.6)** | value in a treasury does not decay; the one deliberate exception to "everyone pays" |

> **Scope of "everyone pays" (§3.0).** The universality claim covers **holders' outputs**, not the city treasury itself. A treasury's balance does not decay — see **§5.6** for the decision and the two reasons the alternative is unbuildable.

### 3.4 The wallet's demurrage ledger — local, private, and never a credential

**Decision: the wallet shows the user how much demurrage they have paid, cumulatively and by destination city. It is computed locally, is never verified by consensus, and must never become an input to any other mechanism.**

#### It needs no protocol change, and survives a restore

The wallet already has everything required. It scans its own outputs with the view key, reads each one's public epoch tag, and at every spend or refresh computes `accrued = value − spendable` in order to route it (§3.2(2), §4.1). Summing those is bookkeeping, not new machinery.

**It is also reconstructible from the seed alone** — amounts recover via the view key, epoch tags are public, and spend heights are public — so a restored wallet can rebuild its full history from the chain. Nothing extra to back up, nothing to lose.

#### Why it is worth building

- **It restores what made Wörgl legible.** §3.0's analogy is the stamp, and the stamp's force was that you *saw yourself buying it*, every month. §3.2(3) replaced that with invisible background refresh: identical economics, no visibility. A running total puts it back.
- **It closes the loop with the public counters.** §5.5 publishes what a city *raised*; a user can see Halle's total but not their own share of it. *"You have contributed 340 AGC to Halle"* makes [`city-treasury.md`](city-treasury.md) §0's bargain concrete in a way an aggregate cannot.
- **It is the disclosure [`city-treasury.md`](city-treasury.md) §6.5.1 needs.** A user in a below-quorum city is watching their holdings migrate into a fund that has never paid anything out, and today that is invisible. §9.4's honesty requirement applies directly.
- **Users will need it for tax.** Demurrage is plausibly a deductible expense or a disposal event depending on jurisdiction — **G6**.

#### ⚠️ It is trivially forgeable — which is safe ONLY because nothing depends on it

The figure is produced by software the user controls, so anyone can display any number they like. That is harmless while it is something a user shows **themselves**, with no counterparty relying on it.

> **Non-goal, stated now because scope creep here is the failure mode:** this figure must **never** become an input to reputation, city standing, verifier or bidding eligibility, quorum, subsidy qualification, or anything on-chain. The moment it confers entitlement it becomes a claim worth forging, forgeable at zero cost by recompiling.

This is the shape §10.3 already rejected once — *"mint on membership count: requires an attestation reaching consensus, signed by people who profit from inflating it."* A self-reported number is safe as **information** and unsafe as **entitlement**.

> **Worked example 1, and it arrived within a day of this rule being written** — a **civic pension** for a city's elderly, with the ledger as proof of lifetime contribution. It is compelling and it is what a community fund intuitively seems for. It fails on this non-goal, and then fails **twice more independently**: age is an identity claim (§14, and a *government-issued* one, so worse than the phone verification §14 already rejects), and a pension is a per-capita payout (**N-6**). ⚠️ **The important consequence: repairing the ledger would not have helped**, because contribution was never the binding constraint — so proposals of the form *"find a better way to prove contribution"* lead nowhere. Full record, including the task-based elder support that **does** work: [`city-treasury.md`](city-treasury.md) §6.1.1.

#### 3.4.1 ⛔ Worked example 2 — a parallel chain recording `(wallet id, demurrage paid)`

**Proposed:** relay each demurrage settlement to a second chain recording how much flowed and from which wallet — auditability without touching AGC's consensus.

**The blocker is not the second chain. It is the phrase "wallet id."** There is no wallet identifier in AGC, and inventing one *is* the deanonymization. And demurrage is a direct readout of wealth: `accrued = 0.005 × V` for one month, so publishing it publishes **exact holdings**.

**Full record, including the three-way dichotomy that closes it: [`rejected-ideas.md`](rejected-ideas.md) → [ARCH-8](rejected-ideas.md#arch-8).**

#### 3.4.2 The general test — apply it before designing, not after

Three variants of this idea appeared in quick succession: the ledger as proof ([ARCH-9](rejected-ideas.md#arch-9)), a pension keyed on it ([CT-2](rejected-ideas.md#ct-2)), and a side chain recording it ([ARCH-8](rejected-ideas.md#arch-8)). They share one shape, so the test is cheap to apply:

> **Does the proposal require a persistent identifier for a wallet, or a third party to verify a per-wallet quantity? If either, it has already lost — regardless of where the data is stored or how it is encoded.**

What the design *does* provide, and it covers every legitimate goal behind these proposals:

| Goal | Provided by |
|---|---|
| *"How much demurrage has flowed?"* — public, auditable, permissionless | **§5.5's per-city cumulative inflow counter**, which survives the social layer's death |
| *"How much have I paid?"* — for the user themselves | **§3.4's local ledger**, reconstructible from the seed |
| *"Prove to a third party how much I paid"* | **structurally excluded** — see §6.1.1 for why chasing it leads nowhere |

The aggregate answer exists and the private answer exists. **The middle one is the single thing this design cannot have**, and that is a deliberate consequence of the §1.2 wall rather than a gap to be filled.

#### ⛔ Consensus cannot verify it, and must not — two independent blockers

This is the standing repair proposed whenever someone notices the ledger is forgeable, and it cannot be built: **verification requires linking your outputs to one another** (the linkage stealth addresses exist to prevent), and **anything consensus validates in the clear is thereby public** — a chain-verified per-wallet total is a permanent, exact `holdings × time` wealth disclosure. A third blocker is easy to miss: it would **defeat `k_in`**.

> **Aggora cannot attest it either** — **N-1** forbids the platform ever learning which on-chain outputs belong to whom ([`Social_layer_Aggora_Requirements.md`](Social_layer_Aggora_Requirements.md)).

**Full record: [`rejected-ideas.md`](rejected-ideas.md) → [ARCH-9](rejected-ideas.md#arch-9).**

#### What to build (F2 scope)

- Cumulative demurrage paid, optionally split by destination city. Local display only.
- **A signed self-export for tax** — the same standing as a self-generated transaction report: useful for self-assessment, explicitly *not* third-party-verifiable. Do not describe it as proof.
- ⚠️ **A UI caution.** Users publishing their own contribution figures would erode `k_in`'s protection in small cities, since contributions sum toward a published total. *"Share your contribution"* is a feature that would quietly attack §5.5's gate, and it should not be built.

---

### 3.5 Dormancy surcharge — 2%/month after ~~3~~ **6** unrefreshed months `DECIDED 2026-08-15` · ⚠️ **WINDOW WIDENED 2026-08-28**

> ### ✅ 3 → 6 MONTHS. **The founder, 2026-08-28.**
>
> ⛔ **Reason: [J-16](deanonymization-review.md) — a congested chain fines users for its own
> congestion.** A refresh that cannot get mined still runs the surcharge clock, so **a user
> who tried is surcharged 4× for a network condition they do not control.** ⚠️ **Six epochs
> of slack means congestion must persist for half a year to fine anyone.**
>
> ⚠️ **It softens the mechanism's own purpose** — pushing dormant value into circulation —
> **and the founder adopted that mechanism over adversarial objection on 2026-08-15.** *Recorded
> as a deliberate softening, not a reversal.*
>
> ⛔ **Consequences that MUST follow:** `k(n)`'s piecewise boundary moves from **3 to 6**
> (§3.2(2), canonical), and **the 9,929 cross-implementation vectors change again** — ✅
> *fortunately they were already being regenerated for the inequality, so one pass covers
> both.*
>
> ### 🔴 AND A CONSEQUENCE NOBODY ASKED FOR — **it may be worth ~6× the chain's capacity**
>
> §3.2(3)'s refresh cadence was *"≈ once per epoch"* for **two** reasons: to bound `months`
> in the decay loop, and to keep the stamp rhythm. ⛔ **The first reason largely died on
> 2026-08-28**: under §3.2(2)'s inequality, `k(n)` is a **public scalar the verifier
> computes outside any proof**, so a large `n` costs almost nothing.
>
> ✅ **So with a 6-epoch surcharge boundary, a wallet could refresh every 5 epochs instead
> of every one** — and **refresh is ~50% of all chain traffic:**
>
> | Refresh cadence | Wallets at 1 payment/month |
> |---|---:|
> | every epoch *(today)* | **1.29M** |
> | **every 5 epochs** | ⚠️ **~6.4M** |
>
> ✅ **Verification load drops with it** (4.2% → ~0.9% of budget), ✅ **and D-2's timing
> fingerprint weakens — 6× fewer observations.** ⚠️ **Economics unchanged:** `0.995⁶` over
> six months is identical to six monthly steps.
>
> ⛔ **NOT ADOPTED — flagged.** *It is a wallet-policy change with a real cost: treasuries
> fund lumpily per wallet, though staggered schedules smooth it across a city.* ⬜ **It
> should be decided deliberately, not discovered.**

**Decision: an output that has not been refreshed for more than ~~3~~ **6** months accrues demurrage at 2%/month instead of 0.5%/month.** *(Window widened 3 → 6 by the founder, 2026-08-28 — see the banner above.)* The intent is to push dormant value into circulation rather than letting it sit.

**Decided by the founder on 2026-08-15 as a final order, against adversarial review.** The costs below were argued in full before the decision, not discovered after it. They are recorded as **accepted costs, not oversights** — the same standing as [`Purpose.md`](Purpose.md) §4's dilution trade. Anyone reading this later should treat them as priced-in, and should re-open the decision only if the assumption under §3.5.6 changes.

#### §3.5.1 The rule, precisely

Let `n = current_epoch − mint_epoch` — the number of whole epochs an output has existed without being re-minted.

```
epochs 1 … 6     →  ×995/1000  per epoch     ⚠️ boundary widened 3 → 6 on 2026-08-28
epochs 7 … n     →  ×980/1000  per epoch
```

**The clock is the output's own age, and it resets because refresh re-mints.** §3.1's lifecycle already replaces a refreshed output with a new one carrying a new epoch tag, so `n` restarts at zero automatically. **No `last_refreshed` field is needed and none should be added** — the epoch tag already answers the question, and a second stored field would be a second hard-fork surface for no gain.

**The reset takes effect from the next accrual, not retroactively.** An epoch the holder was dormant *through* is charged at the rate that applied during it. Refreshing does not forgive a surcharge already earned.

##### Worked example — 100 AGC, wallet opened in month 6

| Epoch | Rate | Why |
|---|---|---|
| 1–3 | `0.5%` | within the grace window |
| 4–5 | `2%` | dormant past 3 epochs |
| 6 | `2%` | dormant *through* this epoch; the refresh lands at its end |
| 7 onward | `0.5%` | new output, `n` restarts at 0 |

Balance after epoch 6: **92.71 spendable, 7.29 to the city.** A holder who refreshed monthly over the same six epochs pays **2.96**, so the dormant holder pays **2.5×**.

> A holder who opens their wallet at least once every **six** epochs *(widened from three, 2026-08-28)* never pays the surcharge at all. That is the intended behaviour: the rule targets the inattentive, not the infrequent spender.

#### ⛔ 1. It ends path-independence

[`economy-design-diagram.md`](economy-design-diagram.md) §3 states the property outright: *"spending daily and holding for a year cost exactly the same, so activity does not dodge the fee, it only carries the coin forward."* §3.1's lifecycle depends on accrual being a function of elapsed epochs alone.

A surcharge keyed on refresh frequency makes the total owed depend on **how often the holder acted**, which is the definition of path-dependence. Two holders with identical balances held for identical durations would owe different amounts. That is not a tuning change to demurrage; it is a different mechanism wearing the same name, and every claim resting on path-independence has to be re-derived.

#### 🔴 2. It converts a known HIGH privacy finding into a compulsory one

[`roadmap.md`](roadmap.md) §2.4 rates **D-2** — *mandatory refresh is a timezone and wealth fingerprint* — **HIGH and unmitigated**, and **D-4** — *universal refresh distorts the decoy age distribution* — MED-HIGH.

Today refresh is economically optional, so those findings describe a soft behavioural signal. This proposal makes refreshing **economically compulsory on a ≤3-month clock**: pay 4× or refresh. That forces every holder onto the same cycle, hardening D-2 from a tendency into a reliable fingerprint, and clustering output ages in exactly the way D-4 warns damages the ring-signature anonymity set AGC inherits from Monero.

This is the pattern §2.4 names as recurring: *demurrage forces behaviour, and behaviour is a fingerprint.* The surcharge is the strongest instance of it yet proposed.

#### ⚠️ 3. It makes correct cold storage impossible

An air-gapped wallet cannot refresh quarterly without defeating the reason it is air-gapped. Under this rule, the security-conscious holder pays 4× the rate of one who leaves a hot wallet running — and sophisticated users automate refresh while everyone else absorbs the surcharge. The burden lands inversely to sophistication, which is the opposite of the intended target.

#### ⚠️ 4. It punishes lost keys, and they cannot respond

§3.2 collects demurrage only *when a coin moves*, so a lost-key output pays nothing either way while it stays lost. But a seed recovered years later returns to a balance decayed at 4× — and *"a coin is never destroyed; there is no expiry, no deadline"* (§3.1, [`economy-design-diagram.md`](economy-design-diagram.md) §3) becomes materially untrue for exactly the holder those words were written to reassure.

#### What would have to change to adopt it

- **A refresh timestamp per output must become consensus-visible**, so validators can tell a 3-month-dormant output from a fresh one. That is a second stored format on top of the epoch tag — another hard-fork surface, and another fact the chain learns about holder *behaviour* rather than about coins. §10.3's companion test applies: *every mechanism needing the chain to learn something about people has failed.*
- **`demurrage-core` and the C++ port both change**, and the §3.1 worked-number table with them. `roadmap.md` §1.7's tested mirror would need re-deriving against the new schedule.
- **G2's floor decision** now applies to two rates rather than one.

#### §3.5.2 The epoch tag's wire format `G22 — DECIDED 2026-08-15, GENESIS-FROZEN`

**A fixed-width 32-bit unsigned integer. Never a varint.**

32 bits covers ~350,000 years at 21,600 blocks per epoch, so the range is not the interesting part. The encoding is.

⚠️ **The rationale freezes with the value.** A varint's *length* varies with its *value*, so the byte size of the field would leak a coarse mint-age bucket to anyone measuring the transaction — no decoding required. Transaction size would then carry two signals (output count, output ages) where it previously carried one. **A field's size must never carry meaning**; that is the same rule behind Monero's padding, and this chain inherits it. Fixed width also avoids data-dependent branching in consensus parsing, which cannot be hardened later once the format is frozen.

Four bytes per output is negligible beside a ring signature. Anyone proposing a varint to reclaim them is trading a permanent privacy property for three bytes.

#### §3.5.3 Tag validity — consensus must check the tag against reality

**A transaction is invalid if any output's epoch tag does not equal the epoch of the block that mines it.**

Without this rule the tag is self-asserted, and a self-asserted age is free money: an output claiming a *later* epoch than it was actually created in is younger, so it owes less demurrage. Claiming 200 epochs into the future buys 200 epochs of holding at no cost, and at §3.5's surcharge rate that is a 4× saving on an unbounded amount.

The check is cheap — the miner already knows the height — but it must be a consensus rule and not a wallet convention, because the attacker builds their own transactions.

- A tag ahead of the mining block's epoch: **reject**.
- A tag behind it: **reject**. There is no legitimate reason to mint an output already aged, and permitting it would let a sender inflict demurrage on a recipient.
- Equal: accept.

#### §3.5.4 Fork activation — what happens to outputs minted before the tag existed

Every output in existence at the fork height carries no epoch tag, and consensus cannot invent one for them.

**Rule: outputs created before the activation height are treated as having been minted *at* the activation height.** Their age starts from the fork, not from their real creation, so no holder is retroactively charged for a period during which the rule did not exist.

This is the conservative direction, and it is deliberate: the alternative — treating untagged outputs as epoch 0 — would present every pre-fork holder with a maximum demurrage bill the instant the fork lands, including the §3.5 surcharge, for dormancy they had no way to avoid. That is confiscation by changelog.

- Untagged outputs remain spendable indefinitely; they are not swept and not invalidated (`§3.1`, *a coin is never destroyed*).
- The activation height itself is genesis-frozen alongside the format (**G22**).

#### §3.5.5 Three further costs, from adversarial review

Raised by `agc-agent-adversary` on 2026-08-15, argued, and accepted.

- **A public targeting filter.** The surcharge makes dormancy expensive, so dormancy becomes rare. The outputs still dormant then self-select for lost keys and **cold storage** — holders with enough at stake to air-gap. The chain would publish, permanently, a filter returning "outputs likely belonging to large, security-conscious holders." That is not deanonymization; it is a prioritisation list for extortion, coercion, or which addresses to subpoena first.
- **A derivable deadline shrinks the anonymity set.** Every output is *due* by mint-epoch + 3. Ring members can then be scored by whether they were plausibly due, and downweighted if not. §2.4's **D-4** stops being a distortion of the decoy age distribution and becomes a **schedule**, which is computable.
- **It is regressive against the diaspora.** [`Purpose.md`](Purpose.md) §2.1 rests the equal-mint case on non-residents keeping a hometown tag, calling it *"not a compromise, but the sensible choice."* Those holders transact least. The surcharge charges them 4× what an engaged local pays, inverting the gradient §2.1 exists to create.

> **The objection in one line, recorded because it will recur:** the rule does not tax hoarding, it taxes not-clicking. A whale moving coins daily pays 0.5%; a holder checking in yearly pays 2%. RingCT hides balances by construction, so hoarding is not observable — every proxy that *is* observable is a proxy for behaviour, and §2.4's second pattern is that behaviour is a fingerprint.

#### §3.5.6 The assumption this all rests on

Every privacy cost above follows from one requirement: **enforcement needs consensus-visible refresh timing.** If an enforcement path is found that does not expose when a person last touched their wallet, the targeting filter and the derivable deadline both dissolve. The regressive-incidence cost survives regardless, being an argument about who pays rather than about what leaks.

That is the condition under which this decision should be re-opened. Disliking the outcome is not.

---

## 4. Demurrage Inflow: Wallet → City Treasury `[RESEARCH-GRADE]`

### 4.1 How it works

The **wallet arranges demurrage**. The wallet knows:
- its own city (user-entered at setup, from a built-in offline list — see §6),
- which of its outputs are being spent/refreshed and how many epochs they have accrued,
- their amounts (via view key), hence the accrued demurrage to peel off.

On every spend or refresh, the wallet peels the accrued 0.5%/month (Blend 2 + Option A, §3) off the output and routes it to the city treasury as part of the **same hidden transaction**: RingCT hidden amount, sent to the treasury via a **stealth address**. Because the wallet is allowed to see its own data, it can *compute* the amount without protocol-level homomorphic aggregation — the key simplification on the inflow path. Consensus still *verifies* the routed amount is correct without seeing it (§5.4).

### 4.2 The blinded city tag ⚠️ **AMENDED 2026-08-28 — the tag stays committed; the settlement's destination is declared**

Each output carries an **encrypted commitment to its destination city** ("city tag"):
- The **public chain** sees only random-looking data — cannot distinguish Berlin from Tokyo, nor tell two Berlin outputs are both Berlin.
- The **treasury routing process** can use the tag to direct value to the correct city's autonomous treasury state.

> ✅ **STILL TRUE, and load-bearing — see §4.3.1.** The per-output tag remains a
> commitment. **What changed on 2026-08-28 is only that a settlement transaction
> additionally *declares* its own destination city as a plaintext integer**, and proves
> that integer equals **the real ring member's** committed tag.
>
> ⛔ **Do NOT read the 2026-08-28 decision as "city tags are now plaintext."** Publishing
> the tag on *every output* is a different design (**Version 1**) and it was
> **rejected the same day**: ring decoys are selected by **age, never by city**, so a
> plaintext tag on all outputs lets an observer read the sixteen tags and pick the one
> matching the declared destination. **Expected anonymity set 1.0–1.15 of 16**
> `[COMPUTED]`. See §4.3.1 and [`rejected-ideas.md`](rejected-ideas.md) BSC-5.

> `[RESEARCH-GRADE]` The exact construction of the city tag — what it commits to, who/what can read it, and how it interacts with the autonomous treasury (§5) — needs formal design and audit. Building blocks (Pedersen commitments, homomorphic addition) exist in Monero's codebase, but their composition here is novel.

### 4.3 Privacy properties required of inflow ⚠️ **AMENDED 2026-08-28 — two of three withdrawn**

| | Property as originally required | Status |
|---|---|---|
| 1 | An observer must NOT be able to tell that a given transaction is a demurrage payment | ⛔ **WITHDRAWN 2026-08-28** — falls with 2; a transaction that declares a treasury destination is visibly a settlement |
| 2 | An observer must NOT be able to tell **which city** a demurrage payment is destined for | ⛔ **WITHDRAWN 2026-08-28** — §4.3.1 |
| 3 | The treasury must receive via **stealth addresses** | ⚠️ **SUPERSEDED, not withdrawn** — §4.3.2 |

**These two requirements were written before anything was costed, and they cost
`32·(n²+2n)` = 7.201 GB per transaction.** `[MEASURED]` They are withdrawn deliberately,
by the founder, with the price of withdrawal stated in §4.3.1.

#### 4.3.1 ✅ DECISION (2026-08-28, the founder): the destination city is PUBLIC

> ### 🚀 SHIPPING DECISION — **the founder, 2026-08-28**
>
> ***"I accept AGC as is today. At least we have somewhere to get started, and I accept
> it."***
>
> ✅ **The design of 2026-08-28 is the one AGC ships**, against the costed alternative of
> candidate D (**~5,100 B, 59 tx/block, 38% of the verification budget, 635k wallets, and
> two unsolved research questions**). **Today's: 2,516 B, 119 tx/block, 4.2% of budget,
> 1.29M wallets, and nothing unsolved on the critical path.**
>
> ⛔ **Accepted knowingly, with the price named:** *privacy is **municipal, not global** —
> excellent in a city, thin in a small town* — and **[J-15](deanonymization-review.md) is
> open at `HIGH`.**
>
> 📐 ***The trade in one line: a chain you can build that protects city-dwellers well and
> small-town users badly, over a chain that protects everyone equally and nobody can
> currently build.***

> ### 📌 CANONICAL — quote this block, do not paraphrase it
>
> **A settlement transaction declares its destination city as a plaintext roster index.
> Consensus credits that city's treasury directly. Three things stay hidden and one
> becomes public:**
>
> | | |
> |---|---|
> | **Destination city** of the settlement | ✅ **PUBLIC** — a plaintext integer, checked as `c ∈ roster` |
> | **The demurrage amount** | ⛔ **HIDDEN** — the credit is a Pedersen commitment added to the treasury's `balance: RistrettoPoint`, never a plaintext integer |
> | **The per-output city tag** | ⛔ **HIDDEN** — still a commitment on every output (§4.2) |
> | **Which ring member was spent** | ⛔ **HIDDEN** — ring signatures unaffected. ⚠️ **QUALIFIED: [D-8](deanonymization-review.md) — `MEDIUM`, accepted** |
>
> ✅ **RESOLVED 2026-08-28 — §4.3.6.** *(Raised the same day as H-3: a coinbase output
> has no creating spend and therefore no committed city tag, and §10.3 keeps miners'
> location unknowable.)* **Coinbase outputs carry the reserved index `WATER`.**
>
> **The transaction must prove the declared index equals the *real* ring member's
> committed tag** — a statement over the **ring (16)**, not the roster (15,000).
> ✅ **The construction is settled (§4.3.4, 2026-08-28): it folds into CLSAG as a third
> aggregated statement, for `+32 B per input`.** ⛔ **Its security proof is NOT settled
> and is a G7 item.**


> ### ⚠️ QUALIFIED 2026-08-28 — **[D-8](deanonymization-review.md) attacks the "rings intact" claim**
>
> ⛔ **The Adversary derived, eight hours after this decision, that a spend's declared
> city lets an observer infer ~85% of output tags — because a refresh's BOTH outputs
> carry the sender's city and refreshes are most of the traffic. Filtering a ring by
> inferred city collapses it to ≈1 of 16.**
>
> ⛔ **That is [BSC-5](rejected-ideas.md#bsc-5)'s attack arriving statistically.**
> `[UNVERIFIED — one pass, not checked, not measured]`
> ✅ **Ruled `MEDIUM` and ACCEPTED by the founder 2026-08-28.** ⛔ *Two mitigations remain required: city-aware decoy selection, and the small-city pooling rule specified.*

**Rationale, in one sentence.** *Hiding the destination never protected the city — it
protected the payer, and the two were welded together in this section.* The city is a
**public institution** whose existence, balance and counters §5.5 publishes **by design**;
the payer is protected by stealth addresses, ring signatures and hidden amounts, **all
of which survive this change untouched.**

**What it costs, stated at the same volume as what it saves:**

| | Hidden destination | ✅ Declared destination |
|---|---:|---:|
| Per transaction | **7.201 GB** `[MEASURED]` | **~2.46 KB** — *`[COMPUTED]` floor plus an unmeasured ring binding;* [`Block-size-constraints.md`](Block-size-constraints.md) **§7F.1.** ⛔ *Earlier drafts said "~2.2 KB, Monero parity" — that was a stale estimate for a differently-specified option* |
| Verify | ~6–8 h | milliseconds |
| Marginal information leaked | — | ⚠️ **timing granularity only** — per-transaction rather than per-5-day-window. §5.5 already publishes per-city inflow every window |

⚠️ **Two conditions, both binding, both cheap:**

1. ✅ **SPECIFIED 2026-08-28 — §4.3.7. Cities are grouped for DECOY SELECTION only,
   never for the declaration.** The declared index stays the **exact city**, so consensus
   credits correctly and §0 is untouched; **ring decoys are drawn from the city's group**,
   so a town of 47 users draws from a pool of thousands. **Zero bytes on the wire, and it
   is NOT a genesis-frozen constant.** *(Adversary's condition, accepted 2026-08-28,
   then split — see §4.3.7 for why only half of it was structural.)*
2. **One uniform transaction shape — always three outputs.** ⛔ **A payment carries three
   outputs (recipient, change, peel-off); a refresh carries two, so the two classes are
   already distinguishable by counting, today, with no cryptography.** A refresh must
   emit a **dummy recipient**. This is **F-6**'s standing ruling — *never ship a
   shortcut path* — and the design did not obey it. §4.3.3.

📐 **The transferable statement, and it is the sentence the whole cost was buying:**
***7.2 GB was never the price of the payer's privacy — Monero provides that for free and
still does. It was the price of consensus being forbidden to say which row it touched.***

⛔ **REJECTED the same day — "Version 1", plaintext tags on every output.** Decoys are
selected by **age, never by city**, so a plaintext per-output tag collapses every ring on
the chain to an expected **1.0–1.15 of 16** `[COMPUTED]` — and because decoys are *other
people's* outputs, it degrades the anonymity of users who never touched the city in
question. **Its entire benefit over the decision above is roughly 200 bytes.**
[`rejected-ideas.md`](rejected-ideas.md) BSC-5.

⛔ **REJECTED the same day — two transaction classes** (settlements grouped separately
from payments). It reverses **F-6**; the classes cannot hold, because **every payment
output must be refreshed by a settlement each epoch**, so the private class drains into
the public one on a timer; and settlements are **most of the traffic**, so splitting them
off leaves real commerce hiding in the smaller crowd.
[`rejected-ideas.md`](rejected-ideas.md) BSC-6.

#### 4.3.2 ⚠️ Stealth-address receipt is superseded, and that closes a trilemma

Requirement 3 assumed the peel-off is an **output paid to the treasury**. Under §4.3.1
the peel-off is a **consensus-state credit** — a commitment added to
`CityTreasury::balance` (`reference/treasury/src/treasury.rs`) — **not an output anyone
must detect.**

✅ **That is a gain, not a loss.** Stealth receipt requires *detection*, detection
requires a **view key**, and a view key requires a **holder** — the **view-key trilemma**
(J-1) that killed Option B ([`Block-size-constraints.md`](Block-size-constraints.md) §7B).
**A state credit needs no key at all, so the trilemma never arises**, and §5.1's keyless
treasury is honoured rather than strained.

✅ **REVIEWED AND DECIDED 2026-08-28 (founder, on the Cryptographer's recommendation).**
The peel-off **is a consensus-state credit, not an output** — recorded here as the
binding reading, because §4.3.3 originally contradicted it.

⛔ **The deciding argument is J-2, not cost.** If the peel-off were an output, it would
be value sitting in an output **nobody holds a key to** — and §3.2(3) requires every
output to refresh, which needs a **spend** key. Consensus would have to exempt treasury
outputs, therefore recognise them, and §5.4 says *anything consensus must identify, an
observer can identify.* **That is the finding that killed Option B, arriving through a
different door.**

#### 4.3.3 ⛔ Uniform transaction shape — **exactly two outputs**

> ⚠️ **CORRECTED the same day it was adopted.** This section first said *"three outputs
> — recipient, change, peel-off."* **§4.3.2 says the peel-off is not an output**, so
> there was no third output to mandate. **The defect existed only in the pair**; each
> section was defensible alone.

**Adopted 2026-08-28.** Every transaction emits **exactly two tagged outputs** —
recipient and change — **including a refresh, whose "recipient" is a second
self-output.** The demurrage peel-off is **not** among them (§4.3.2).

**Why it is not optional:** without it the chain publishes, by simple counting, which
transactions are settlements and which are payments. A payment would carry two outputs
and a refresh one. That is the two-class split §4.3.1 rejected, arriving for free
through the back door. **F-6: one shape, unconditionally.**

#### 4.3.4 ✅ The ring-scoped city binding — construction settled, proof open

> **Derived 2026-08-28 by the Cryptographer, from Monero's own implementation** —
> `CLSAG_Gen` / `CLSAG_Ver` in `src/ringct/rctSigs.cpp` and `struct clsag` in
> `src/ringct/rctTypes.h`. *(Symbols, not line numbers — a line citation in this
> repository has gone stale three times.)*

**The obligation.** The declared index `c` must equal **the real ring member's**
committed city tag, or a Berlin holder declares Smallville. The tag is
`T_i = t_i·H + r_i·G`, so for the real index `l` the statement is:

> **`T[l] − c·H = r·G`**

📐 **That is a commitment to zero over base `G` — the *same species* as the statement
CLSAG already aggregates.** CLSAG folds exactly two: `P[l] = p·G` (the output key) and
`C[l] − C_offset = z·G` (the amount commitment to zero). **AGC's city statement is a
third of the same kind**, which is why this composes naturally rather than by force.

#### The construction

Add a third domain-separated aggregation coefficient `mu_T` (alongside
`HASH_KEY_CLSAG_AGG_0/1`) and a third auxiliary key image `D_T = r·H(P_l)`. The ring
loop gains one term on each side:

```
L_i = s_i·G      + c_p·P[i] + c_c·C[i] + c_t·(T[i] − c·H)
R_i = s_i·H(P_i) + c_p·I    + c_c·D    + c_t·D_T
```

✅ **Cost: `+32 B per input`, and ZERO additional responses.** CLSAG's concision is that
the `n` scalars `s_i` cover *every* aggregated statement — adding a statement adds one
point, not a response per ring member. `struct clsag` serializes `s[16] + c1 + D` =
**576 B/input**; this makes it **608 B/input**, so **+64 B on a 2-input transaction**.
`[COMPUTED]` Verification gains one scalar-mult per ring member per side — **~+33% on
the CLSAG multiexp**, single-digit milliseconds.

#### ⛔ Three implementation requirements, and the second is chain-breaking if missed

1. ⛔ **Every hash must bind the new data.** `mu_P` and `mu_C` are currently hashed over
   `(domain, P[], C[], I, D, C_offset)`. **All three coefficients must also cover `T[]`
   and the declared index `c`**, and so must the round hash — otherwise an adversary
   varies the tags without moving the coefficients. ⚠️ **This is the exact error this
   project found in R9: a shared challenge that does not cover every conjunct binds
   nothing.**
2. ⛔ **`D_T` must be cofactor-cleared exactly as `D` is** — transmitted as `D_T/8` and
   multiplied by 8 on receipt, to kill small-subgroup attacks. **CLSAG's own paper is
   titled *"…and Forgery Against Adversarial Keys."* This is the single most likely
   place an implementation breaks consensus.**
3. ⛔ **Fresh blinding per output, mandated.** `D_T = r·H(P_l)`. **If a wallet ever
   reuses `r` across two outputs, `D_T` becomes a linking oracle.**

#### ⬜ Status — and the honest split

| | |
|---|---|
| **The construction** | ✅ **Settled.** Natural, cheap, and derived from Monero's own code |
| **The cost** | ✅ **`+64 B` per transaction** `[COMPUTED]` |
| **The security proof** | ⛔ **NOT settled.** CLSAG's unforgeability and linkability are proved for the **two**-component aggregation (Goodell, Noether, Blue, 2019). The random-linear-combination argument *should* extend to three — ***"should extend" is not a proof.*** **G7 item, not an afternoon** |

#### 4.3.5 ✅ The spend proof — "linear plus one". **Adopted 2026-08-28**

> **F1.3 has been `[RESEARCH-GRADE]` since the project began.** ✅ **Under §3.2(2)'s
> redefined rule it decomposes into two pieces that already exist**, and the decomposition
> is the result: ***the part that needs the ring is linear; the part that needs a range
> proof does not need the ring.*** **Nobody had separated them, which is why R9 was hard.**

**Publish `C_slack`, a commitment to `slack`. Then two statements:**

| | Statement | Where it goes | Cost |
|---|---|---|---|
| **1. Exact, ring-dependent** | `2⁶⁴·C_dem − (2⁶⁴−k_i)·C_i − C_slack = 0·H + (…)·G` | ✅ **a commitment to zero over `G` → a FOURTH aggregated CLSAG statement** (§4.3.4's boundary rule) | **+32 B/input** |
| **2. Range, ring-INdependent** | `slack ∈ [0, 2⁶⁴)` | ✅ **an ordinary Bulletproofs+ range proof on a PUBLIC commitment — no ring involvement** | **+64 B** aggregated into the transaction's existing BP+ *(+576 B if kept standalone)* |
| **3. The commitment itself** | `C_slack` on the wire | — | **+32 B** |

`k_i` is computed **per ring member** by the verifier from **output i's public epoch
tag**. They differ across the ring, which is correct: **the statement holds only at π**,
and the ring hides which that is.

> ✅ **Total: +160 B.** Transaction **2,516 B = 1.15× Monero, ≈119 tx/block.**
> **No new cryptographic primitive** — CLSAG aggregation and BP+ range proofs both ship
> in Monero today.

**Measured impact** `[COMPUTED @ 5 µs/term]`:

| | Monero | **AGC with linear-plus-one** |
|---|---:|---:|
| Transaction | 2,185 B | **2,516 B — 1.15×** |
| Verify per transaction | 2.31 ms | **4.24 ms** |
| Verify per block | 317 ms | **506 ms — 1.59×**, against a **12,000 ms** budget *(4.2%)* |
| Transactions per block | 137 | **119** |
| Wallets at 1 payment/month | — | **1.29M** (T-2) |

✅ **Miners are unaffected** — block reward and per-weight fees are identical; a block is
300 KB whatever it carries. ✅ **Privacy is unaffected** — `C_slack` is a commitment and
`k_i` derives from already-public epoch tags — **provided `slack` is deterministic
(§3.2(2)).**

⬜ **Open, and inherited from §4.3.4:** this makes **four** aggregated CLSAG statements.
**CLSAG is proved for two.** ⛔ **The three-and-four-component aggregation proof is one
G7 item, not two** — the same argument covers both.

⚠️ **Implementation choice worth 20 tx/block:** aggregating `slack` into the transaction's
existing Bulletproof costs **+64 B**; a standalone proof costs **+576 B** and drops the
block to **~99 tx**. ⛔ *It requires changing how Monero constructs BP+ over `outPk`.
Worth doing.*

#### 4.3.6 ⚠️ `WATER` — the reserved index for coinbase outputs. **Decided 2026-08-28, attacked the same day**

> ### ⚔️ ADVERSARIAL SESSION 2026-08-28 — §4.3.6, §4.3.7 and §4.3.8 attacked
>
> **The founder's instruction, and it is the right one: *"Three mechanisms, one day, reviewed by
> the people who proposed them. That is how D-8 happened."*** ⛔ **Seven findings,
> **J-8…J-14**, recorded in [`deanonymization-review.md`](deanonymization-review.md).**
>
> | | Verdict |
> |---|---|
> | **§4.3.6 `WATER`** | ⚠️ **survives with ONE change** (J-8) |
> | **§4.3.7 same-city decoys** | ⚠️ **survives, weakened** (J-10, J-11) |
> | **§4.3.8 city activation** | ⛔ **DOES NOT SURVIVE AS WRITTEN** — two `HIGH`s, and **J-13 has no fix on the table** |
>
> ⚠️ **And J-8's fix CONFLICTS with J-12's** — one requires `WATER` to convert on spend,
> the other requires it never to. ***Whoever resolves §4.3.8 must hold both.***

> 📐 **This was never a new question. It is 🜄 [`Water`](Water-as-a-mechanism.md)'s inflow
> path** — a mechanism specified as an *intent* (*"miners → all cities: freshly mined
> coins pay demurrage, redistributed equally"*) and **never as a consensus rule.**
> **H-3 is exactly the rule it was missing.**

| | |
|---|---|
| **Coinbase outputs carry a reserved tag, `WATER`** — outside the roster | Consensus checks `c ∈ roster ∪ {WATER}` |
| **Their demurrage routes to the Water pool**, never to a city | Already the design; this makes it a rule |
| ⛔ **A miner's CHANGE output stays `WATER`** | ***A miner is not a city.*** §10.3's *"miners' location unknowable"* is preserved **because they never declare one** |
| **When a miner PAYS someone**, the recipient's output carries **the recipient's** city | ✅ The tag enters the roster at the point value reaches a person in a place |

📐 **Consequence, and it is correct rather than a side effect:** *a miner who holds
forever pays demurrage to Water forever* — **which is precisely what Water says miners
do.**

⚠️ **The trap, and it is the reason §4.3.7 is a prerequisite rather than a companion.**
A `WATER`-declaring spend has its ring filtered to **coinbase outputs**, which are
**~0.4% of the output set** — ⛔ **that collapses every miner's ring instantly, D-8 in
its sharpest form.** ✅ **Fixed by §4.3.7 unchanged: `WATER` is simply one more decoy
group.** There are ~720 coinbase outputs a day — **262,800 a year, ample for a 15-decoy
ring.** `[COMPUTED]`

⬜ **What this does NOT close:** [`Water`](Water-as-a-mechanism.md) is still
`NOT YET DESIGNED` on its **outflow** side. **The pool now has a defined way in and no
specified way out.**

#### 4.3.7 ✅ Decoy groups — the pooling rule, **specified 2026-08-28**

> 📐 **The Adversary's condition bundled two problems, and only one of them was
> structural. Splitting them is the whole content of this decision.**

| | |
|---|---|
| **(a) A small city cannot supply 15 ring decoys** | ⛔ **STRUCTURAL. Rings do not form. Blocking, and this section fixes it** |
| **(b) A small city's user count is countable from the graph** | ⚠️ **INFORMATIONAL — it is [D-8](deanonymization-review.md)'s headcount, ruled `MEDIUM` and accepted** |

⛔ **And pooling the *declaration* could not have fixed (b) anyway** without reintroducing
an oblivious credit **inside** the group — a small O-1 at ~640 B/tx — and it would make
small-city transactions a **different shape**, violating **F-6**. *Not worth paying for a
leak already accepted.*

**The rule:**

| | |
|---|---|
| The **declared index** | ✅ **stays the EXACT city.** Consensus credits correctly; §0 untouched; **no oblivious credit anywhere in AGC** |
| **Ring decoys** | **drawn from the city's GROUP**, not from the whole chain and not from the city alone |
| Groups | formed so each holds **enough outputs to supply rings at all times**. Geographic neighbours are the natural unit and **leak nothing new — the city is already public** |
| `WATER` (§4.3.6) | **is a group** |
| Cost on the wire | ✅ **zero** |

✅ **Effect on D-8's ring collapse: FIXED.** All 16 members are in the declared group, so
filtering by inferred city removes nothing. ⛔ **Effect on D-8's headcount: none** — and
it remains accepted at `MEDIUM`.

> ### ⛔ AND IT IS NOT GENESIS-FROZEN — this is the planning consequence
>
> **Decoy selection is wallet-side, exactly as Monero's gamma age-distribution is. A node
> choosing decoys badly harms only its own privacy; it cannot break validation.**
> ⚠️ **So it must be a *standardised* policy — one implementation, no variants, or the
> ones who differ are marked (D-1's lesson)** — **but it is not a frozen consensus
> constant, and the group threshold can be sized later.**
>
> ✅ **It therefore comes OFF [`roadmap.md`](roadmap.md) §4's genesis freeze list.**

∎ **Acceptance criterion for whichever story implements this, checkable in a test:**
⛔ ***no transaction's ring may contain a member outside its declared*** ~~group~~
⚠️ ***CITY*** — amended by the measurement below.

> ### 🔴 BUILT AND MEASURED 2026-08-28 — **§4.3.7 AS WRITTEN IS WRONG**
>
> **Harness: `reference/city-dataset/examples/decoy_group_anonymity.rs`.** `[COMPUTED
> over a stated model — every assumption is a named constant and is printed with the
> results.]`
>
> #### ⛔ The correction, and it is a whole mechanism
>
> ***The attacker filters by CITY, not by GROUP.*** A decoy drawn from a **neighbouring
> city in the same group** is inferred to be **that neighbour** and is **discarded like
> any other.** ⛔ **Grouping does not help. Only SAME-CITY decoys survive the filter.**
>
> | Decoy source | Worst anonymity set, of 16 |
> |---|---:|
> | **A — chain-wide** *(today's Monero behaviour)* | ⛔ **0.82** — D-8 confirmed by simulation |
> | **B — the city's GROUP**, as §4.3.7 said | ⛔ **2.04** — *does not work* |
> | ✅ **C — the SAME CITY** | ✅ **16.00** — the filter removes nothing |
>
> #### 📐 And the ceiling no selection rule can beat
>
> > ⛔ ***Publishing the city caps every user's anonymity set at their OWN CITY'S user
> > count. Decoy selection cannot exceed that — it can only fail to reach it.***
>
> #### 🔴 The deciding sweep: **the risk is LAUNCH, not city size**
>
> The smallest roster city — **40,000 people** — at 2 outputs per wallet:
>
> | Adoption per 1,000 | Outputs | Verdict |
> |---:|---:|---|
> | 0.05 · 0.10 | 4 · 8 | ⛔ **CANNOT FORM A RING AT ALL** |
> | 0.20 – 1.00 | 16 – 80 | ⚠️ fills a ring **from a pool so small the decoys repeat** |
> | **≥ 2.00** | ≥160 | ✅ **a real anonymity set** |
>
> ⛔ **A 40,000-person town is fine at mature adoption and CANNOT FORM A RING in year
> one.** ⚠️ **And it compounds with a finding already on file:**
> [`FCMP-and-launch-anonymity.md`](FCMP-and-launch-anonymity.md) §8.1 records that **AGC
> DELETES Monero's "wait for the chain to mature" defence, because refresh is
> mandatory.** ***Users are forced to transact exactly when their city cannot protect
> them.***
>
> #### ✅ What replaces §4.3.7
>
> **Draw decoys from the SAME CITY, not from a group.** ⬜ **And the open question is no
> longer cryptographic — it is: *what does a city do before it has enough users to form a
> ring?*** *That is a launch-sequencing question, and it has no answer yet.*


⬜ **Not yet reviewed by the Adversary.** He accepted the split; he has not attacked
either §4.3.6 or §4.3.7.


#### ✅ 4.3.8 — **City activation: pre-activation cities route to `WATER`.** Proposed 2026-08-28

> ⬜ **PROPOSED, not adopted.** It answers the launch gap the §4.3.7 measurement opened,
> and it is the last unresolved item in the 2026-08-28 chain of decisions.

**A city becomes ACTIVE only when it has enough users to form real rings. Until then its
residents' settlements declare `WATER`** — the reserved index that already exists (§4.3.6).

| | |
|---|---|
| **Their ring draws from the `WATER` pool** | ✅ **populated from block one by coinbase outputs — ~262,800/yr** `[COMPUTED]`. *A twelve-user town hides among the miners* |
| **Their demurrage goes to the Water pool** | ✅ rained back on **all cities equally — including their own** |
| **On activation they switch to declaring their city** | a **city-level** event, not a person-level one |

#### ⛔ Why this is a correction rather than a compromise

> **A city below quorum CANNOT SPEND ITS TREASURY** — §7.7 requires **twenty tenured
> members** to authorise a payout.
>
> ⛔ ***So a twelve-user town's treasury is frozen money. Accumulating into it does
> nothing.*** ✅ **Routing it to Water means it funds something — including that town,
> when Water rains.**

⚠️ **And it echoes a decision already taken:** 🜁 [`Air`](Air-as-a-mechanism.md) exempts
non-spending cities because *"draining a lock is a confiscation."* ✅ ***Here the lock is
never created.***

#### The activation threshold — one parameter, two bars

| | |
|---|---:|
| **Ring viability** *(measured 2026-08-28, `decoy_group_anonymity.rs`)* | ≥ 2 wallets/1,000 → **~80 wallets** for a pool 10× the ring |
| **§7.7's spending quorum** | **20 tenured members** |

> ✅ **~100 wallets is defensible. It is a parameter, not a mechanism.**
> ⚠️ **It is NOT genesis-frozen** — activation is observable from chain state, so the
> threshold can be a consensus constant set later, or derived.

#### ⬜ Three open items, recorded with it

1. ⚠️ **The activation event is publicly visible.** The moment a city's users begin
   declaring it, everyone sees the city activate. **City-level, so probably acceptable —
   but it IS a leak and is written here as one.**
2. ⬜ **The `WATER` pool's age distribution is UNMEASURED.** Coinbase outputs arrive at
   **exactly one per block** — a very regular age profile — and **D-4 already warns that
   decoy age distributions matter.** *(Cryptographer's flag.)*
3. ⚠️ **A pre-activation user's demurrage funds every city except, disproportionately,
   their own.** ⛔ *The people asked to bootstrap a city are the ones whose money leaves
   it.* **Not a security objection — a RECRUITMENT one, and §7.7 already depends on
   recruitment.** *(Adversary's flag.)*

#### 📐 The boundary rule this produced — apply it to every future statement

> ✅ **Only *commitment-to-zero-over-`G`* statements can fold into CLSAG's aggregation.**
> **The city binding is one, so it is in the cheap class.**
> ⛔ **R9's range proof is NOT** — it cannot become a fourth `mu` term and still needs
> the shared-challenge Sigma composition built for it.

*This is the rule that decides how everything else in the inflow path composes, and it
is why the city binding costs 64 bytes while the range proof does not.*

⛔ **Everything unproved here lives behind ONE gate — the G7 seam, §11.1.** `AGC_RING_BINDING`, one flag, in-tree, at `verRctCLSAGSimple`. ***Nothing above that seam is gated, and nothing above it is rewritten when the proof lands.***

#### ✅ And the uniform shape costs nothing, because Monero already enforces it

`node/monero/src/cryptonote_core/blockchain.cpp:3263` — **verified in the source, not
assumed:**

```cpp
if (hf_version >= HF_VERSION_MIN_2_OUTPUTS)
  if (tx.version >= 2)
    if (tx.vout.size() < 2) { ...; tvc.m_too_few_outputs = true; return false; }
```

⛔ **Monero already rejects any transaction with fewer than two outputs, and the wallet
already pads.** ✅ **So AGC's obligation is not to build anything — it is to NOT disable
this rule, and to specify the shape as *exactly* two.** **Zero bytes, zero computation.**

📐 *A defect Jean found by reasoning about transaction classes turned out to have its fix
already sitting in the inherited consensus code. Check the base chain before designing
the patch.*

---

## 5. The City Treasury (Autonomous On-Chain State) `[RESEARCH-GRADE]`

### 5.1 Design constraint

**The treasury lives strictly on the blockchain. No person or server holds its key.** Funds accumulate as autonomous chain state. Money leaves ONLY when the protocol's own rules say so (a verified-tick payout, §7). This means:

- There is **no private key** that signs payouts → payout authorization must come from **consensus rules**, not a key-holder's signature.
- Consequently, the chain must be able to verify the trigger ("4 verifiers approved task X on Aggora") — an **oracle problem** (see §7.2).

### 5.2 City node creation

City nodes are created **on demand**: when a user joins AGC and their (user-entered) city has no existing treasury, one is created; otherwise they attach to the existing one. City matching uses the same canonical city dataset that Aggora's geo-finder uses (shared vocabulary, see §6), so names don't fragment ("Berlin" vs "berlin" vs "Berlin, DE").

> **Leak to contain:** if creating a new city node is a *visible* on-chain event, the first user from a small town is publicly marked as "the creator of Smalltown node." Mitigate by hiding city node identity (§5.3) and/or making creation indistinguishable from normal activity.

### 5.3 ~~Hidden treasury identity~~ ⛔ **WITHDRAWN 2026-08-28 — treasury identity is PUBLIC**

> ⛔ **This section stated the requirement that §4.3.1 withdrew.** Kept per §14 because
> the reasoning is reusable and because the *outflow* half of it is still open.

~~The city node's on-chain identity is **hidden**. An observer should not be able to tell *which* city a treasury belongs to, nor that a given piece of state *is* a treasury. Combined with hidden amounts (RingCT) and stealth-address receipt, this means treasury inflows and outflows do not visibly cluster by city.~~

**What replaces it (2026-08-28):**

- ✅ **A treasury's identity is public.** Which city it belongs to, that it *is* a
  treasury, its cumulative inflow and outflow — all public, all already published on the
  §5.5 grid. *The founder's framing: "everyone sees these treasuries exist on the blockchain,
  but no one can access them; only the community can."*
- ✅ **This is a purpose property, not merely a concession.** [`Purpose.md`](Purpose.md)
  claims every place on Earth is valued the same. **With hidden destinations that claim
  is unfalsifiable; with public ones it is checkable by anyone.**
- ⛔ **Inflow clustering by city is now visible** — that is the accepted cost, bounded by
  §4.3.1's two conditions (small-city pooling, uniform three-output shape).
- ⬜ **The OUTFLOW half is NOT decided by this.** *Which treasury a given payout debited*
  remains **gate G14** (§5.5, §7.6). §4.3.1 covers the inflow path only. **Do not read
  this section's withdrawal as closing G14.**

### 5.4 The tension: autonomous + hidden amounts

If the treasury is keyless and the protocol must release the correct amount, consensus needs to validate the release amount — but amounts are hidden (RingCT). These are reconciled the way Monero already reconciles "valid amount without revealing amount": **commitments + range proofs** prove the released value is valid/sufficient without exposing it. `[RESEARCH-GRADE]` — this is exactly the kind of consensus-enforced release of committed value that needs careful design and audit.

> **✅ RESOLVED for the sufficiency check (2026-08-10).** The §5.5 decision publishes cumulative inflow *and* outflow as public integers, so `cumulative_outflow + release ≤ cumulative_inflow` becomes an integer comparison. The research-grade problem here — proving a range statement about a balance commitment **nobody can open**, tracked as O-2 in [`r5-open-questions.md`](r5-open-questions.md) and previously the live blocker before R6 — **no longer exists.**
>
> The general lesson, learned by getting it wrong first: **anything consensus validates in the clear is thereby public.** "Consensus compares integers" and "payout amounts are hidden" are the same statement negated. O-2 could not have dissolved while outflow stayed hidden; it dissolves *because* outflow is published, and the recipient privacy is bought back by window-batching (§5.5), not by hiding the total.
>
> Still research-grade here: hiding **which** treasury a given release debited (gate G14, §5.5), which is independent of sufficiency.

### 5.5 Treasury transparency — two public counters

**Decision: each city publishes TWO monotonic counters — cumulative demurrage inflow and cumulative outflow. Their difference is the spendable balance, and it is public.** Full record, superseded alternatives and reasoning: [`city-treasury.md`](city-treasury.md) §4.

A fund nobody can see is a fund nobody contributes to; a fund whose *remaining* balance nobody can see is one a city cannot govern. Both questions — "has my city raised money?" and "how much is left?" — are answerable directly from the chain, with no permission, no trust in Aggora, and **both survive the social layer's permanent loss**.

| | |
|---|---|
| **Published** | per-city cumulative **inflow** and cumulative **outflow**; public integers, both monotonically non-decreasing |
| **Derived** | spendable balance = `inflow − outflow`, public |
| **Cadence** | one 5-day window = `BLOCKS_PER_PUBLICATION_WINDOW` = 3600 blocks; `BLOCKS_PER_EPOCH` = 6 × that |
| **Gates** | inflow publishes only with `≥ k_in` deposits, else rolls forward; sub-§8.2-threshold cities publish as their pool, never individually. **The depositor count is committed and published only as a coarse bucket, never exactly** — a cleartext count would announce how few wallets each city has, a sharper signal than the amount the gate protects. One range proof discharges both the bucket and the `≥ k_in` gate. Bucket boundaries and hysteresis are open (**G19**); see [`city-treasury.md`](city-treasury.md) §4.2.2. **Outflow cannot be gated** — consensus needs the true figure to check sufficiency, and anything consensus validates is public ([`city-treasury.md`](city-treasury.md) §4.2.1). Its protection is the §7.6 global batch instead |
| **Still never published** | **individual** payout amounts; which output belongs to which recipient |
| **Read path** | node RPCs returning `(city, cumulative_in/out, last_published_window_height)` ([`city-treasury.md`](city-treasury.md) §4.4) |

> **⚠️ Cumulative counters MUST be `u128`, never `u64`.** `MONEY_SUPPLY = (uint64_t)(-1)` means the supply is **the u64 ceiling in atomic units, not an economic choice** — AGC reads it as 18,446,744,073 at 9 decimals (§10.0), Monero as 18,446,744 at 12. Same integer either way; that is the point.
>
> But a cumulative counter is a **flow, not a stock**: the same coins are demurraged every month forever, so it exceeds total supply and keeps climbing.
>
> Annual flow on a held balance is `1 − 0.995¹² = 0.058377` (§3.1), against a u64 counter ceiling of 18,446,744,073 AGC:
>
> | City holds | Demurrage/yr | Years to overflow u64 |
> |---|---|---|
> | 1% of supply | 10,768,691 | 1,713 |
> | 10% of supply | 107,686,914 | **171** |
> | 50% of supply | 538,434,570 | **34** |
>
> A dominant city wraps a u64 counter in **34 years**. Note the years are **unchanged by §10.0's redenomination** — both the counter's ceiling and the flow into it are atomic-unit quantities, so their ratio is invariant and only the AGC column moves. A wrapped counter would make the published balance (`inflow − outflow`) meaningless, in consensus, with no error. This is exactly `Economics-checks` item 2.
>
> `u128` raises the ceiling to 3.4×10²⁶ AGC — no practical limit at any supply. **Only the counters need it**: the balance (`inflow − outflow`) stays bounded by real holdings, so amounts, outputs and commitments remain `u64` and **RingCT is untouched**. The type is already established here — `agc_demurrage.h` uses `unsigned __int128` for `FACTOR_SCALE`, as does the Rust reference.

**Granularity is the whole defence.** A payout advances the *outflow* counter rather than reducing the inflow counter, so both stay monotonic. Publishing cumulative outflow is safe **only** because the counter moves once per gated window over a batch. If it advanced once per payout, differencing two consecutive readings would give that payout's exact amount, and Aggora's public payee list would supply the name. The batch is not a refinement of this decision — it *is* the decision.

> ⚠️ **The privacy cost is real.** Aggora publishes the payee list in the clear, so a published window outflow *confirms* which named people that batch paid; only "which on-chain output is whose" stays hidden. See [`city-treasury.md`](city-treasury.md) §5.4 for the full cost statement. **The mitigation is §7.6:** payouts release from one global pool, so a recipient's anonymity set is the whole batch rather than their own city's payout count, and no output is ever attributed to a treasury. What remains visible is each city's window *total* — which Aggora's public payee list already discloses — never which output is whose.

**Consequence for §5.4: O-2 is dissolved.** With all three terms public integers, consensus compares numbers instead of proving `cumulative_outflow + release ≤ inflow` over a commitment nobody can open. The hardest open problem on the treasury track is removed, not mitigated — and that is what pays for the privacy cost above.

### 5.6 The treasury itself never demurrages

**Decision: city treasuries are demurrage-exempt.** Full record: [`city-treasury.md`](city-treasury.md) §6.

> ⚠️ **The exemption covers city treasuries specifically — it is not a rule about protocol-level holders in general.** Since 2026-08-22 AGC has a second non-city holder, **the Foundation** ([`Fire`](Fire-as-a-mechanism-for-Foundation.md)), and **it is not exempt: it pays ordinary demurrage, and that decay is the whole mechanism.** When this section says *"the one deliberate exception to 'everyone pays'"*, it means **the city treasury** and no other entity.

> ⚠️ **AMENDED 2026-08-12 — this section previously read "Value held in a treasury does not decay." That is no longer true.** Treasuries remain exempt from **demurrage**, which is what this section decides and why: demurrage is attributed to a *holder's* city (§4.1) and a treasury has no holder. But the **Air drain does remove value from a treasury** — balance above a cap, ~2%/yr, and only once the city has demonstrated it can spend ([`Air-as-a-mechanism.md`](Air-as-a-mechanism.md)). The two are different mechanisms with different justifications, and only the first is what "exempt" refers to. **The correct summary is now: a treasury pays no demurrage, but it is not a place where value sits untouched forever** — which was the accepted cost §6.3 recorded and §5.9 now addresses.

Demurrage applies to **holders' outputs** (§3). It does not apply to the treasury those outputs pay into. This is the one deliberate exception to §3.0's "every holder contributes," and it is stated here — in the treasury's own section — so it cannot be missed by someone reading §5 alone.

**The alternative was decaying the treasury and distributing to residents. It is blocked twice over, either failure sufficient:**

1. **The chain cannot enumerate residents.** §6 has the user pick their city from an offline wallet dropdown, blinded into the city tag; the chain never learns which wallet belongs to which city (§5.3, leak vector 2). Paying residents requires enumerating them, which requires breaking the §1.2 wall. The ZK route fails too: the membership proof establishes a tag commits to *some* roster city, deliberately not *which* — claiming a specific city's dividend would mean proving "mine commits to **Berlin**," revealing the claimant's city on-chain.
2. **Even with identity, it is Sybil-farmable.** City membership is self-declared and unverified by design (§6 — a local dropdown, no attestation). Everyone would claim the richest city, and since shares would be per-wallet and wallets are free, one person spins up a thousand tagged wallets. AGC has **no identity layer anywhere** to divide anything per-person, and adding one would demolish the wall.

**Why exemption is safe.** The obvious objection — the treasury becomes the one place value doesn't decay, so people park funds there — does not apply. Deposits are **one-way** (§5.1): value leaves only by verified-tick payout, so nothing can be parked and retrieved. There is no exploit to defend against.

**Accepted cost, stated plainly.** A city with no active governance accumulates forever and funds nothing — dead capital, which is the disease demurrage exists to cure, reappearing at the treasury layer. Exemption does not solve this; it accepts it. A future *use-it-or-lose-it* rule is gate **G12**, and it is bounded by the no-cross-city invariant (§13.15): routing a stagnant treasury's excess to active cities is forbidden, however keylessly it could be built.

### 5.7 Growth bonus — ❌ REMOVED (2026-08-10)

**Removed before implementation.** It minted 5% of the excess whenever a city's epoch demurrage inflow beat its own record. It rewards **absolute** growth, so identical relative achievement paid a large city 1,000× a small one — and it yielded 0.025%–5% of cumulative inflow depending entirely on growth path, because the `5%` was a rate applied to a *rate*.

**Full record, including the yield simulation: [`rejected-ideas.md`](rejected-ideas.md) → [ARCH-1](rejected-ideas.md#arch-1).**

### 5.8 Cumulative milestones — ❌ REMOVED (2026-08-10)

**Removed before implementation**, as §5.7 was. It minted 5% of each power-of-ten cumulative-inflow milestone, vesting two years later. It fixed §5.7's fairness defect — size-neutral and path-independent — but by the end carried per-city vesting state, four tuned parameters, and a split balance, for a lifetime maximum of 5,550,000 AGC per city.

**Its analysis outlived it, and three results are reused across the design:** reward the *total*, not the *rate*; measure supply impact as an annual rate, never a lifetime total; a mint bounded by the flow it rewards cannot run away.

**Full record, including all three derivations: [`rejected-ideas.md`](rejected-ideas.md) → [ARCH-2](rejected-ideas.md#arch-2).**

> `u128` cumulative counters (§5.5, §14) are **still required**. The reason is no longer the milestone ladder resetting; it is simply that the published inflow and outflow counters are unbounded flows, and a wrapped counter makes the public balance meaningless.

### 5.9 Air — the continuous treasury drain `[DECIDED 2026-08-12, resolves G12]`

**Decision: a city that has *demonstrated it can spend* has its treasury balance *above a cap* drained continuously at ~2%/year to **Air**, a keyless protocol mechanism that pays it to miners at a smoothed rate. A city that has never paid anyone is exempt entirely. Air is NOT a city.**

| | |
|---|---|
| Rate | ~2%/yr — `DRAIN_NUM/DRAIN_DEN = 99972/100000` per publication window, integer-only |
| Gate | only cities whose **cumulative outflow counter has moved** |
| Cap | **5 × trailing-12-epoch income** (demurrage + `X`) *(⛔ `s` removed 2026-08-21, §10.3. ✅ Re-derived: the drain still first bites in **year 6**, unchanged — the cap is a *multiple* of income, so scaling income scales the cap identically. Absolute amounts drained fall ~72%; the cap is now flat rather than decaying. `Air-as-a-mechanism.md` §4)* |
| Destination | **miners**, smoothed over ~1 year |
| Supply effect | **none** — existing coins move; nothing minted or destroyed |

> 📄 **The complete mechanism, constants, reasoning, costs, rejected alternatives and open items are in [`Air-as-a-mechanism.md`](Air-as-a-mechanism.md), which is authoritative.** This section is a pointer and must not be expanded — three things in particular are specified there and are easy to get wrong from the summary above: the **gate** (an ungated drain converts *frozen* into *confiscated*), the fact that **Air's payout must never touch `already_generated_coins`**, and that this **does not solve treasury capture** (that is G16) nor [`city-treasury.md`](city-treasury.md) §6.5.1's below-quorum absorption (that returns to G13).

---

## 6. City Source: User-Entered, No Aggora Link

**Decision: the user enters their city directly into the wallet at setup (Option B / "wallet carries a city tag, but nothing else").**

- The wallet ships with a **built-in, offline canonical city list** (a standard geographic dataset baked into the app). The user picks from a dropdown/autocomplete — a *local* selection, not a query to Aggora.
- The wallet blinds the chosen city into the city tag on every output.
- **Aggora is never involved in money routing.** No live lookup, no "who's asking," no authenticated call. The wall between pseudonym and wallet stays intact.
- Aggora's geo-finder **reuses the same public dataset** so city names match across the two systems — *same vocabulary, zero linkage*.

**Anti-pattern (do NOT do):** wallet calls Aggora live, authenticated as a pseudonym, to ask "what city am I?" — this rebuilds the pseudonym↔wallet link and destroys the wall.

### 6.1 Changing city — a 6-month minimum, enforced by the wallet

**Decision (2026-08-12): the wallet does not permit a city change within 6 months of the previous one.** This answers the free-re-declaration problem recorded in [`city-treasury.md`](city-treasury.md) §6.5.2, where an instantly-switchable city tag defeats three separate mechanisms and inverts [`Purpose.md`](Purpose.md) §3.

> ⚠️ **The rationale first given for this rule was withdrawn the same day.** It was justified as preventing a *stampede* — a drift of declarations toward quorum-met cities. **There is no such stampede.** Payouts fund local tasks in a city's Orbit, and Orbit membership is separate from the wallet's city tag by the §1.2 wall, so re-declaring gives a holder no ability to earn anywhere new — it only hands their demurrage to strangers. Declaring your own city is the rational choice even while it is locked. Full retraction: [`city-treasury.md`](city-treasury.md) §6.5.2.
>
> The rule is retained as a **deliberate decision**, but on the narrower grounds below. It should not be described as solving a migration problem, because there is none.

**What it actually defends against.** Three residual cases, all real but none of them the mass-behaviour argument originally given:

1. **Target-switching by a flooding attacker** (§8.1 vector 10, `city-treasury.md` §5.6.7). An attacker adopting a *real but low-activity* city can currently move on the moment a target city becomes inconvenient. A 6-month floor makes each adopted city a six-month commitment, which composes with the tenure-based defences G16 relies on.
2. ⛔ ~~**Subsidy-eligibility gaming** (§10.3)~~ — **GONE 2026-08-22: qualification was removed, so there is no eligibility line to steer value toward.** This reason for the floor no longer applies; reasons 1 and 3 stand on their own. Historical: ~~Qualification reads *recent inflow*, so freely-movable tags let value be steered into whichever cities are near the `SUBSIDY_MIN_INFLOW` line. A floor makes that steering slow and costly, reinforcing the "make the attacker's cost recur" shape every other defence here uses.
3. **Insurance against any future collect/don't-collect rule.** If a rule of that kind were ever adopted, instant re-declaration would make it a free opt-out (§6.5.2). None is adopted, so this is precautionary only.

**None of these needs 6 months specifically**, which is worth saying plainly — see the costs below.

#### ⚠️ It is wallet policy, not architecture — classify it correctly

**Consensus cannot enforce this, and it is important not to imply otherwise.** The membership proof deliberately establishes that a tag commits to *some* roster city and never *which* (§4.2, §5.3, `membership.rs`), so consensus has nothing to compare a "previous" city against. Enforcement therefore lives in the wallet, and a wallet is software the user controls: whoever would exploit re-declaration is exactly the person who will patch the dropdown or use a modified build.

This puts it in the category §7.3 examined at length and **rejected** for Version B — *"protection is operator policy, not architecture"* — and §8.3's rule applies verbatim: *"open-source is accountability, not enforcement. It lets people audit the published code, not the code a server actually runs."* The same is true of wallets. **State it as a default that shapes ordinary behaviour, never as a guarantee.**

#### ⛔ The consensus-enforced version does not work

There is an attractive-looking construction built on `prove_same_city`, and it fails immediately on ordinary payments: consensus **cannot distinguish a payment from a self-send**, because stealth addresses exist precisely to make those indistinguishable (§1.2, §3.2(3)).

> The general form, which applies to the whole family: **any consensus rule about how a wallet's *own* city tag evolves requires linking that wallet's outputs over time, which is the linkage the design exists to prevent.**

**Full record: [`rejected-ideas.md`](rejected-ideas.md) → [ARCH-3](rejected-ideas.md#arch-3).**

#### Accepted costs

- **A genuine mover is locked for up to 6 months**, paying demurrage to a city they have left — but **this cost is much smaller than it first appears**, and the reason is worth stating because it is also a design intent (§6.2 below): a relocation is normally planned months ahead, and someone who moves *often* has no reason to re-tag at all. Keeping the hometown tag is a coherent, arguably preferred choice, so for most people the floor never binds.
- **It does not rescue the G13 or G12 candidates.** A six-month opt-out is still an opt-out (`city-treasury.md` §6.5.2), so both remain dead and G13 remains open.
- ⚠️ **The 6-month figure is not derived.** It is longer than §7.7's 3-month tenure, which is a sensible relationship, but nothing ties it to a modelled quantity — and with the stampede rationale withdrawn, **nothing now argues for 6 rather than 3 or 12.** If the rule is kept, the length should be set against the flooding and subsidy-gaming cases above, which are the only live justifications.

### 6.2 You are not required to re-tag when you move — and often should not

**A wallet's city tag says where your demurrage goes. It does not say where you live, and nothing requires the two to match** (§6 never verifies residence, and §14 forbids ever doing so). That is usually presented as a limitation; it is also a feature, and the intended pattern deserves stating because it changes who the §6.1 floor actually affects.

**Keeping your hometown tag is a coherent choice, not a failure to update one.** You do not need to earn from a city for your contribution to it to matter — the value funds tasks that **friends, family and neighbours there** take up. For someone who moves frequently, or lives abroad, or has no single fixed city, tagging the hometown is the sensible default rather than a compromise.

This makes the **diaspora a resource for a small city rather than a loss**, and it compounds three ways:

| A non-resident with a hometown tag | Effect |
|---|---|
| Funds the treasury via demurrage | Value flows in from people who left, not only from those who stayed |
| May join that Orbit — membership is pseudonymous, with no residence check | Counts toward §7.7's 20-member quorum |
| May bid on tasks that do not require presence | Draws on the fund without living there |

**It strengthens [`Purpose.md`](Purpose.md) §2 rather than qualifying it.** That section argues a smaller city is worth more per person, so returning to a hometown becomes "the position of greatest leverage." The pattern here says the leverage does not even require returning — a village can be funded by everyone who ever came from it, which is a far larger set than its residents.

> ⚠️ **Whether a city counts its diaspora is that city's decision, and this pattern is a possibility rather than a guarantee.** [`Social_layer_Aggora_Requirements.md`](Social_layer_Aggora_Requirements.md) §6.4 lets a city's members vote to remove someone who *"does not belong"*, and a long-absent hometown member is exactly who a resident majority might vote out. **Consensus cannot and must not settle this** — the chain has no notion of membership (N-9, §14), so it is decided by people, and different cities will reasonably answer differently. The one thing that must not happen is the choice being made *unknowingly*: **N-9 means the expelled member's demurrage keeps arriving**, so a city can remove a funder's voice while still collecting their money. See `Social_layer` §6.5a.

---

## 7. Payout Air: City Treasury → Recipient

> **⚠️ Much of this section is implemented on Aggora, not on the chain.** Entitlement can only be decided where identity exists, so load-bearing privacy and integrity properties now live in the social layer — which has no roadmap track and is treated elsewhere in this document as an external given. It no longer is: **several of AGC's privacy guarantees fail if Aggora is built naively.** The consolidated brief is [`Social_layer_Aggora_Requirements.md`](Social_layer_Aggora_Requirements.md).


### 7.1 The governance flow (on Aggora, pseudonymous)

```
Task proposed → user bids → user allotted task → user completes →
8 verifiers drawn → 5 of 8 approve → "verified tick" →
approval issues a blind credential → wallet claims on-chain (§7.3) → funds stream over 4.5 days
```

All of the above, up to the tick, is **pseudonymous on Aggora**. "@nightowl earned 10 AGC for restoring the park" is public — but @nightowl is a pseudonym, not a real identity.

### 7.2 Authorization: how the chain learns of the verified tick `[RESEARCH-GRADE / TRUST DECISION]`

Because the treasury is keyless (§5.1), the chain must learn that the verified tick happened.

**Decision (G5, RESOLVED 2026-08-10): the verifiers sign, not the platform.** The **8 members drawn to review the work** each hold their own signing key, and their **5-of-8 threshold signature** is what authorizes a payout. The platform never holds money authority.

The reasoning is simply that the people who verified the work are the people whose word is being relied on — routing their judgment through a platform key adds a party without adding assurance.

| | Platform attests (superseded) | **Verifiers sign (chosen)** |
|---|---|---|
| Who can authorize a payout | the platform, alone | a threshold of the assigned verifiers |
| Seize / replace / subpoena the platform | **can forge payouts** | **gets nothing** |
| Trust required | "the operator will not cheat" | "a threshold of randomly-drawn established members will not collude" |

This is consistent with what §9.3 already required — *"verifiers identified by their own keys, not whoever the current platform says"* — and it discharges the hardening path this section previously deferred.

> **⚠️ It also raises the stakes on G16 enormously.** Under platform-signing, a sockpuppet verifier could approve fake work but the platform still had to sign it, and could in principle refuse. Under verifier-signing there is **no such backstop**: verifiers *are* the authority, so an attacker who controls a threshold of a city's verifier pool can sign money directly. **Verifier eligibility (G16) is now the thing standing between sockpuppets and the treasury**, not merely an anti-flooding measure. Losing that weak platform-side safety net is the honest cost of this decision.

> **Consequences for R8.** The credential is *blind* (§7.3), so verifier-threshold issuance means a **threshold blind signature** — several parties jointly signing something none of them can read. That is a materially harder construction than single-signer blinding, `[RESEARCH-GRADE]`, and it must be designed in from the start: R8 built for one signer would have to be rebuilt.

**The threshold is 5-of-8 (decided).** Every task draws **8 verifiers simultaneously**; the signature completes as soon as **5 have approved**. Three can be absent, unresponsive or lost without blocking the payout — which removes the all-of-N fragility, where a single missing verifier would strand a worker's money permanently — and 5 is a clear majority, so there is no split outcome.

> **Non-interactive partial signatures — REQUIRED.** Under G5 "approve" no longer means clicking a button; it means **emitting a signature share**. Each verifier must be able to produce their share **independently and asynchronously**, with a combiner aggregating once 5 have arrived. Schemes requiring signers to interact in rounds are ruled out on liveness grounds: needing five specific people online together for every payout would make the payout path fail routinely for ordinary human reasons.
>
> The platform may safely act as combiner. It holds **no share**, so it still cannot forge, and the value being combined is blinded, so it still learns nothing (§7.3). This is a **constraint on which construction G7 selects**, not an implementation detail to settle later.

> **Still open (G18):** verifier key registration, loss and rotation — the same problem class as §9.6's keyholder design, now applied to a rotating pool of ordinary members rather than a fixed founder set.

**How authorization reaches the chain.** The chain never passively receives anything — it is submitted as a transaction. Trust comes from the *signature*, so the transport is irrelevant: it may arrive by clearnet, onion, or Telegram (§9.2). Because **any** party can relay it, there is no privileged submitter to coerce or censor.

> **⚠️ Amended by §7.3.** Authorization is no longer an attestation naming a destination key. It is a **blind-signed credential** issued to the worker at approval; the worker later presents it on-chain with a zero-knowledge proof binding their own destination. The platform therefore signs *entitlement*, never *destination*. Read §7.2.1 in that light: the one-shot record is the credential's **nullifier**, not a stored attestation id.

#### 7.2.1 Replay protection — REQUIRED

**An authorization MUST be one-shot.** A reusable one drains the treasury — replayed *n* times it authorizes *n* payouts, and neither the signature check nor the §5.4 sufficiency proof rejects a second submission on its own.

Under §7.3 this is the credential's **nullifier**: revealed at claim time, recorded by consensus, and rejected on any second appearance — mechanically identical to a Monero key image, and pleasingly the same machinery that already prevents double-spending.

Requirements:
- The credential **binds a task id** at issuance, so a second issuance for the same task is refused by the platform.
- Consensus **records the nullifier as consumed** on first use and rejects any later claim bearing it.
- The record must be part of consensus state, not the platform's — a replaced or seized platform (§9.5) must not be able to un-consume an authorization.
- The destination must be **bound into the presentation proof** (§7.3), or the claim is front-runnable by any mempool observer even though it is single-use.

> This is not research-grade; it is a known construction with a known solution. It is called out explicitly because it is the **most likely way to get the outflow path wrong**: everything else in §5–§7 can be correct and the treasury still drains if an authorization is replayable.

### 7.3 Recipient privacy: blind credentials over pre-registered commitments `[RESEARCH-GRADE]`

**Decision (2026-08-10, supersedes "Version B — fresh one-time keypair"): the social layer never learns the recipient's on-chain key.** Entitlement is carried by a **blind-signed credential**; the destination is a **commitment the wallet registered on-chain long beforehand**; the claim is a **zero-knowledge presentation** that binds the destination and cannot be re-targeted.

#### Why the previous design was replaced

Version B had the wallet generate `Q` and **hand it to Aggora** transiently, under a rule that it never be stored. `Q` is the on-chain output key — so the platform received, from an authenticated pseudonym, the exact chain identifier of that pseudonym's money, and §1.2's core claim was enforced by **operator policy, not architecture**.

**Full record: [`rejected-ideas.md`](rejected-ideas.md) → [ARCH-10](rejected-ideas.md#arch-10).**

#### The three phases

```
PRE-REGISTRATION — continuous background activity, unrelated to any task
  Wallet registers commitments C₁…Cₙ on-chain during ordinary refresh traffic
  (§3.2(3)). Nothing is told to Aggora. Registrations predate any allotment by
  an arbitrary margin, so no on-chain event ever coincides with a social-layer one.

BID — W travels WITH the bid, not after allotment
  1. Wallet generates a fresh WORK KEY W and includes its public part in
     @nightowl's bid on task 42. W never touches the chain and is never the
     destination — it is purely an authenticator the platform cannot forge.
  2. On allotment the platform binds the WINNING BID's W to the task,
     IMMUTABLY. There is no separate registration step and therefore no
     window between allotment and binding for anyone to slip into. (§7.3.1)
  3. Wallet CONFIRMS the bound W is its own before @nightowl begins work.

ISSUANCE — at approval
  3. Wallet picks an unused registered commitment and generates blinding locally
  4. Wallet sends the BLINDED credential request + task id, SIGNED BY W
  5. Platform verifies task 42 is approved, the signature verifies under the W
     recorded at allotment, and it is not yet issued → signs blindly → marks
     the task issued
  6. Wallet unblinds, obtaining a platform signature over values the platform
     has never seen

CLAIM — later, over a fresh onion circuit
  5. Wallet submits: nullifier, destination Q, and a ZK proof of
       "I hold a platform-signed credential for an approved task, and the opening
        of a commitment registered before that task's allotment"
       with Q BOUND INTO THE PROOF
  6. Consensus verifies the proof against the platform key anchored in §9.2,
     checks the nullifier is unused, records it, and pays Q
```

#### What each party learns

| Party | Learns |
|---|---|
| Aggora / any instance | that @nightowl was issued a credential for task 42. **Not** the commitment, **not** `Q`, **not** which on-chain claim is his |
| Chain observers | a valid claim occurred and a nullifier was consumed. **Not** which pseudonym, **not** which registration |
| Consensus | the signature verifies, the nullifier is fresh, the city's balance suffices |

The unlinkability is **structural**: the platform holds an association to a *blinded* value, and what appears on-chain is the *unblinded* one. No amount of logging, compromise, or subpoena bridges them.

#### Non-malleability — the claim is a proof, never a reveal

⚠️ A naive claim that simply publishes the credential and its signature is **front-runnable by anyone watching the mempool**:

```
@nightowl broadcasts  (credential, signature, Q_nightowl)
Zoe copies both, rebroadcasts with Q_zoe and a higher fee
Miner takes Zoe's. The nullifier burns. @nightowl gets nothing.
```

Zoe needs no account access for this — only a mempool connection. **Therefore the credential must commit to a secret known only to the holder, and `Q` must be bound into the presentation proof.** Changing `Q` invalidates the proof; constructing a fresh one requires the secret. This is the same non-malleability Monero obtains by binding the destination into the signed transaction.

It also rules out plain blind signatures as sufficient — presentation proofs (BBS+ / CL-style anonymous credentials) are required, which independently suits the amount and city needs below.

#### Why anonymous credentials rather than plain blind signatures

Three requirements converge on the same primitive:

| Requirement | Why plain blinding fails |
|---|---|
| Non-malleability | a bearer token in the clear is re-targetable (above) |
| Hidden amount | with plain blinding the denomination is public via the signing key, reintroducing §8.1 vector 1 |
| City attribution | consensus must debit the right treasury without pinning a city to an output (§7.6.2) |

Anonymous credentials sign **committed attributes** (amount, city, epoch) and permit selective disclosure in zero knowledge — the amount stays committed, the city feeds the per-city debit sum without being attached to an output.

#### 7.3.1 Impersonation — stopped at issuance, never on the chain

**The chain never verifies who did the work.** It cannot: it has no notion of identity. It verifies a signature and a nullifier. All entitlement logic happens once, at issuance, in the only place where identity exists — which is why that check has to be strong.

| Attack | Outcome |
|---|---|
| Zoe requests task 42's credential as **@zoe** | refused — the task is not hers |
| Zoe **steals @nightowl's session or password** | ❌ **not sufficient.** She can read and post as him, but cannot sign the issuance request: `W`'s private key is in his wallet and was never sent to the platform |
| Zoe compromises the account and **bids as @nightowl** with her own `W` | detected — the wallet sees a bid it never made, **before any work exists to lose**. Binding at bid time is what moves detection this early |
| Zoe wins the binding and **blocks** @nightowl | ⚠️ denial of service, not theft — see below |
| Zoe **bids and wins legitimately** | not an attack. That is the governance process; abandonment afterwards is a reputation problem, not a cryptographic one |
| Zoe compromises **the wallet itself** | ⚠️ **succeeds.** She holds `W`, the commitments and the keys. Unavoidable, and true of any coin |

#### The chain has no role here

`W` is deliberately never on-chain, and consensus has no notion of identity — that is the §1.2 wall. **The chain cannot green-light @nightowl and refuse Zoe**, and must not be asked to: doing so would require it to know who they are. Allotment and binding are arbitrated entirely by the social layer's account control. The chain only ever sees a valid credential and pays it.

#### Blocking: theft is deliberately downgraded to denial of service

If Zoe does win the binding, @nightowl's wallet detects it and he does not start — so no money is lost, but the task is **poisoned** and he is blocked. That degradation is intentional:

| Design | Outcome of account compromise |
|---|---|
| No work key | Zoe collects. **Irreversible** — anonymous claim, no clawback, no forensic trail |
| Work key + pre-work check | Zoe blocks. **Recoverable** — nothing moves |

Two rules make the recovery real:

- **The binding is immutable once set.** If it could be overwritten, an attacker simply goes last and wins the race. First write is final.
- **Re-allotment is the recovery path.** Because the binding cannot be edited, a poisoned task is fixed by governance *re-allotting* it — which opens a fresh binding slot — once the account is recovered. Never by amending the binding.

Without the second rule the first one strands the task permanently, so they must ship together.

**Without the work key, account authentication is the whole of the defence** — and since the claim is anonymous and untraceable by design, a credential obtained by a stolen login is stolen irrecoverably. `W` raises the bar from "whoever can log in" to "whoever holds the wallet."

> **Why the pre-work check matters.** It converts a silent theft into a detectable one at the only moment when nothing has yet been lost. It is also the concrete form of *"do not begin until it is verified"*: the thing to verify is the platform's record, not the chain, because `W` is deliberately never on-chain.
>
> **Wallet requirement:** registering `W` for a task must require explicit user confirmation. A silent background process that auto-registers could be tricked into accepting tasks the user never took on — and with no clawback, that error is permanent.

#### 7.3.2 Deferred hardening — a long-term account key `A` (NOT needed now)

Blocking (§7.3.1) currently requires only **account compromise** — a stolen password or session, i.e. whatever Aggora's login is worth. That bar could be raised with a long-term **account key `A`**: generated by the wallet at signup, public part registered with the platform, private part never leaving the wallet, and **required to sign every bid**. A stolen password would then be insufficient to bid, so blocking would require **wallet** compromise — which is already the unavoidable game-over case, so the attack would stop being distinct.

Like `W`, `A` would never touch the chain and never be a destination, so it adds no linkage. The two are complementary rather than redundant: `A` authenticates *the actor* across an account's lifetime; `W` binds *one task*, freshly, so compromising one does not cascade.

**Deliberately not built now.** Three reasons, recorded so this is a decision rather than an oversight:

1. **It hardens a flow that does not exist yet.** `A` is social-layer authentication; Aggora has no roadmap track, and R8 has not started. This would be designing a login defence before the login.
2. **The harm it prevents is nuisance-tier.** Blocking costs a worker time and the task is re-allotted. No money moves, and it is already detected and recovered. Every currently-open item in §13 and [`deanonymization-review.md`](deanonymization-review.md) either costs money, breaks privacy, or invalidates work already built.
3. **It is cheap to retrofit** — authentication, not consensus; no hard fork.

> **⚠️ The one part that is NOT cheap to retrofit: recovery.** If the platform can reset `A`, that reset path becomes the new attack surface and nothing has been gained. If it cannot, a user who loses their wallet permanently loses the ability to bid under that pseudonym — and pseudonyms carry reputation, so that is a real loss. Options are all imperfect: a wallet-held recovery key, social recovery among established members, or accepting that a lost wallet means a new pseudonym. **Whoever designs `A` must answer recovery in the same pass**, because retrofitting a recovery scheme onto an existing user base means migrating everyone.

**Trigger to revisit:** when Aggora's account system is actually designed — not before, and not as a follow-up to it.

#### Rejected alternatives

Five custody variants were considered and rejected on the way here — handing `Q` to Aggora (old Version B), platform-generated keypairs, proving ownership by publishing the private key, consensus querying the platform, and registering the commitment at allotment.

**Full record with each verdict: [`rejected-ideas.md`](rejected-ideas.md) → [ARCH-4](rejected-ideas.md#arch-4).** The first row's verdict — *"protection is operator policy, not architecture"* — is the category test §6.1 appeals to.

#### Costs, stated plainly

- **`[RESEARCH-GRADE]`, needs G7.** BBS+/CL over ed25519 is well studied; composing it with RingCT amounts, per-city debits and the §7.6 batch is novel. Build it in a reference crate first (**R8**) — never first in C++ consensus.
- **Unlinkability implies irreversibility.** A credential obtained by an attacker produces an anonymous, untraceable claim *by design*: no clawback, no fraud reversal, no forensic trail. Version B carried the same theft exposure, but recovery was at least conceivable. The work key (§7.3.1) narrows the exposure from *account* compromise to *wallet* compromise, which is the strongest available bound given AGC has no identity layer by design (§6). **This must be disclosed to users** alongside §9.4.
- **The claim must not share a network identity with the issuance session.** Fresh onion circuit; clearnet claiming re-links what the blinding separated.
- **Pool management.** A wallet with no unused registered commitment cannot accept a task. Rejected work wastes an earmark.
- **Registration is chain state** — users register commitments they may never use, so a fee or a per-wallet-per-epoch cap is needed against bloat (**G15**).

#### What this does *not* change

The **timing budget is untouched.** Pre-registration supplies the issuance↔claim decorrelation from the natural, variable gap between allotment and approval — the duration of the work itself — rather than from an artificial delay. The 7-day cap of §7.6.3 stands as specified.

### 7.4 Why plain one-time keys were not enough

The original §7.4 argued plain keypairs sufficed because the recipient address is a one-time key never linked to the pseudonym. **That addressed chain observers, for whom it is correct; it did not address the platform**, which receives `Q` directly from an authenticated pseudonym. Its own escape clause — *revisit blind-signature credentials if Aggora must hold durable per-pseudonym payout state* — was exercised by §7.6.1, and §7.3 is the result.

**Full record: [`rejected-ideas.md`](rejected-ideas.md) → [ARCH-11](rejected-ideas.md#arch-11).**

### 7.5 Payout timing: streamed over 4.5 days

The payout is **released in small amounts across many blocks over `3240` blocks (4.5 days)**, not as one lump sum. This defeats timing correlation (no single on-chain event lines up with the verified-tick moment) and blends with the background refresh churn the wallet already generates.

> **Revised from ~7 days (2026-08-10)** to fit the end-to-end budget of §7.6.3. The stream was cut rather than the pool wait because **batching now performs much of what streaming was for**: the global pool already decouples release from approval, and the age-weighted draw makes release time non-deterministic (§7.6). Streaming's marginal contribution is lower than when it was the only timing defence, whereas batch size is now the *primary* anonymity parameter and must not be shrunk.

#### 7.5.1 Shape-identical streaming — REQUIRED once payouts are batched

Because §7.6 releases every city's payouts in one global batch, recipients hide inside that batch. But *n* payouts of different totals produce *n* differently-shaped streams — different per-block increments, possibly different durations. **Amounts are hidden; shape is not an amount.** Stream shape can separate recipients within a batch and drop the effective anonymity set below `PAYOUT_BATCH_MIN`, defeating the batch.

Streams released in the same batch must therefore be **shape-identical**: same increment count, same schedule, padded so the pattern carries no information about the total. Not yet designed — tracked in [`city-treasury.md`](city-treasury.md) §5.4.1.

### 7.6 The global payout pool — all cities release together

**Decision: payouts are not released per city. Every approved payout, from every city treasury, waits in one chain-wide pool. When the pool is large enough, a *randomly selected subset* of at least `PAYOUT_BATCH_MIN = 7` payouts is released in a single simultaneous batch; the rest stay pending. Any payout reaching `PAYOUT_BATCH_TIMEOUT` in age is force-released regardless, even if the batch is under-sized.**

Full record: [`city-treasury.md`](city-treasury.md) §5.6.

| Parameter | Job | Value |
|---|---|---|
| `PAYOUT_BATCH_MIN` | floor on batch size, normal path | **7** (decided) |
| `PAYOUT_POOL_MIN` | pool occupancy needed before a normal release — must **exceed** `PAYOUT_BATCH_MIN`, else the draw flushes the pool and subset selection buys nothing | open, G14 |
| `PAYOUT_BATCH_TIMEOUT` | max age of a pending payout; bounds stragglers *and* repeated non-selection | **1800 blocks (2.5 days)** — decided by the §7.6.3 budget |

#### Random subset selection — randomise membership, not timing

A release does not flush the pool; it draws a random subset and leaves the rest pending. **The draw is age-weighted** — older pending payouts carry a higher selection probability, so the queue drains oldest-first *in expectation*, but no entry's inclusion is ever certain. `PAYOUT_BATCH_TIMEOUT` remains the hard bound underneath.

**The curve is deliberately flat**, preferring privacy over drain speed. Because Aggora publishes approval times, the gradient is publicly computable, so the leak is bounded by bounding the probability ratio: `weight ∝ 1 + α·(age / PAYOUT_BATCH_TIMEOUT)`, with `α = 1` suggested — a payout at maximum age is **at most twice** as likely to be drawn as one just submitted. That ratio *is* the privacy statement. **Accepted cost:** a longer, higher-variance wait, with `PAYOUT_BATCH_TIMEOUT` rather than the weighting as the effective bound.

> **⚠️ A max-age trigger fires a release *event*, not a solo release.** A flat curve makes timeouts common rather than exceptional, so this rule is load-bearing: the triggered release still draws a full batch of `≥ PAYOUT_BATCH_MIN` under the normal weighted rules, with the aged-out entry included by force. An under-sized batch occurs **only** when the pool genuinely holds fewer than `PAYOUT_BATCH_MIN` payouts. Without this, flattening would buy gradient hiding at the price of a flood of tiny batches — the weakest privacy case in the design (§8.4) — and be self-defeating.

> **Rejected: a deterministic head** ("always take the 3 oldest, fill the rest at random"). The scheduling instinct is sound, but Aggora publishes approval times, so "the three oldest" is a set any observer can compute — those three would be *known* to be in the batch, discarding for 3 of 7 entries exactly the ambiguity this mechanism exists to provide. It also tells an attacker precisely when the victim reaches the head, so a flood can be timed with certainty rather than retried. Age-weighting keeps the scheduling benefit without either cost. Full reasoning: [`city-treasury.md`](city-treasury.md) §5.6.2a.

The anonymity set is **batch membership, not release time**. Randomising *when* a batch fires still leaves every payout in exactly one identifiable batch — an observer who knows from Aggora when @zoe was approved knows which batch is hers. Randomising *membership* removes that certainty: they cannot tell whether her payout is **in this batch or still waiting**, so her effective set becomes the pool across several rounds. It also preserves the floor, where a probabilistic release *time* would have replaced "at least `PAYOUT_BATCH_MIN`" with "usually about that many" — degrading precisely in the thin periods where the guarantee matters most.

> **⚠️ Consensus randomness is miner-influenceable.** All nodes must agree which subset was drawn, so the selection must derive deterministically from chain state, not local entropy. A miner can grind candidate blocks to bias the draw, and one colluding with an attacker could aim for a subset holding the victim and few honest payouts. **Needs G7**, and argues for entropy committed well before the release height rather than the releasing block's own hash.

#### Why global rather than per-city

A recipient's anonymity set is *"the payouts released alongside mine."* If batches are per-city, that set is the city's own payout count in that window — five cities paying 3, 10, 7, 4 and 1 people give sets of 3, 10, 7, 4 and **1**, the last fully exposed. Pooling all cities makes the set **25** for everyone, and it protects the smallest communities most, which is exactly where §8.2 says the anonymity crowd is thinnest.

Two consequences worth stating explicitly:

1. **No value crosses a city boundary.** Each payout is still funded by its own city's treasury; only the *timing and packaging* are shared. This satisfies §13.15 and is the same "pool the anonymity set, not the value" principle offered as the clean resolution to **G13**.
2. **It resolves G14 without new cryptography.** The batch simply does not publish which output came from which treasury. Consensus verifies that the sum of per-city debits equals the sum of the batch's output commitments — a homomorphic check Monero already supports — and that each city's debit is within its public balance (§5.5). Attribution stays hidden because it is never recorded, not because it is proven hidden. The research-grade one-of-many construction that Case 2 would have required is unnecessary.

#### Why the timeout is mandatory

A pure count threshold lets one straggler freeze everyone. With `PAYOUT_BATCH_MIN` alone:

- an abandoned or slow task holds every other pending payout hostage indefinitely
- a griefer can stall payouts at near-zero cost by taking work and never finishing
- quiet periods punish the diligent — whoever finished first waits longest

The timeout bounds all three — and, with subset selection, a fourth: a payout repeatedly *not drawn* would otherwise be deferred indefinitely.

**The honest trade:** a force-released batch can be smaller than `PAYOUT_BATCH_MIN`, giving a weaker anonymity set. A small batch is worse than a large one, but a frozen payout is worse than both, and an indefinite freeze is a denial-of-service vector. Timeout wins — so **7 is a floor on the normal path, not a guarantee**, and must be described that way to users.

> **⚠️ What a floor of 7 does not buy.** An attacker needs only **6 manufactured payouts** to isolate one victim in a batch — the classic *n−1* flooding attack, which works by **elimination**: they know their own six, so the seventh is the victim. Universal anonymity does not help here; it is the condition that makes elimination decisive.
>
> **Cities cannot be fabricated**, and the roster is what prevents it: the wallet ships a fixed canonical list of ~15,000 cities (§6), and `city-tag/membership.rs` proves a tag commits to a city *on that roster*, rejecting anything else with `RouteError::InvalidMembershipProof`. A 15,001st city does not exist.
>
> **What is not verified is city *membership*.** §6 deliberately never checks that a user lives where they claim — the pick is a local dropdown, with no Aggora lookup, precisely because verifying residence would rebuild the pseudonym↔wallet link the §1.2 wall exists to prevent. So an attacker does not need a fake city: they adopt a **real but low-activity** one from the roster, which is if anything better for them — a genuine treasury and Orbit, with little honest traffic to dilute the flood. They populate it with sockpuppets who bid on and verify each other's tasks, route their own demurrage in, and pay it back to themselves. **Net cost is roughly fees, since the demurrage was owed anyway.**
>
> Subset selection and the §7.6.2 diversity preference *mitigate* this; neither fixes it, and raising `PAYOUT_BATCH_MIN` raises the attacker's cost only linearly. **No mechanism in this spec currently addresses flooding** — see §8.1 vector 10 and §7.6.2's closing note.

> **⚠️ Rejected: withholding payouts as a behavioural lever.** The idea of making payment conditional on *N tasks being approved*, to pressure workers into ensuring others finish, was considered and rejected. It **corrupts the verifiers**: §7.1 draws 8 verifiers per task with a 5-of-8 threshold, and a verifier with a payout pending in the same pool has a direct financial incentive to wave work through, because each approval brings their own release closer. That points the strongest incentive in the system at laxity, in exactly the role that must stay independent. It also gives a worker no actual lever over strangers' tasks, and penalises whoever finishes first. Batching is retained **solely as a privacy mechanism**, never as a social one.

#### 7.6.1 Verifier conflict of interest — REQUIRED

Batching alone creates the conflict described above, independently of any behavioural intent: filling the pool faster releases a pending verifier's own money sooner.

**A user MUST NOT verify a task while holding a payout pending in the current pool.** Enforced on Aggora at verifier assignment. Without this rule, global batching silently weakens the verification independence that §7.1 and §9.1 depend on.

#### 7.6.2 City diversity in the draw — a soft preference, not a hard cap

**Decision: the subset draw is biased toward city diversity, targeting no more than ~20% of a batch from any one city. This is a preference the draw optimises for, never a constraint that blocks a release.** Full reasoning: [`city-treasury.md`](city-treasury.md) §5.6.5a.

The hard-cap version was considered and rejected on four grounds:

1. **At `PAYOUT_BATCH_MIN = 7`, a 20% cap means one payout per city** (20% of 7 = 1.4). A normal batch would need seven distinct cities with payouts pending at once — and the cap binds hardest when batches are smallest, i.e. at launch.
2. **It is anti-correlated with the threat** — the decisive objection. Honest payouts *cluster* by city, because real communities are lumpy; attacker payouts *spread* at zero cost across a ~15,000-city roster. A per-city cap therefore constrains the naturally-concentrated honest traffic and barely touches the arbitrarily-distributable hostile traffic.
3. **The liveness cost is systematic.** A city with 20 pending payouts admitted one per batch drains at one per batch — roughly 100 days at a 5-day cadence. That is the steady state for any above-average city, not an edge case.
4. **It collides with the timeout.** If a force-release must honour the cap, §7.6's availability guarantee breaks; if it overrides the cap, the cap evaporates exactly when flooding is easiest.

The soft form still defeats casual single-city flooding, never blocks a release, and composes naturally with a draw that is already random.

> **It does not stop a determined attacker**, who spreads across six roster cities at negligible cost. The real defence against flooding is economic — see §8.1 vector 10.

> **⚠️ No selection rule can fix flooding — state this once, because the family of proposals is large.** Flooding is an attack on pool **composition**, not on **selection**. If an attacker controls 50 of the 51 entries in the pool, *any* subset containing the victim is otherwise entirely attacker-controlled. A selection algorithm decides **which batch** the victim lands in; it can never decide **who else is in it**, because there is nobody else. Age-weighting, deterministic heads, timestamp ordering, diversity preferences and larger batches all operate on selection and none reduces the attacker's *share of the pool* — the only quantity that matters. Evaluate any "order or shuffle the pending payouts differently" proposal against this first. Full argument: [`city-treasury.md`](city-treasury.md) §5.6.7.

#### 7.6.3 The end-to-end budget — 7 days, and when the treasury is actually debited

**Requirement: no more than 7 days may pass between a task being approved on Aggora and the recipient holding the full amount.**

```
PAYOUT_BATCH_TIMEOUT   1800 blocks  =  2.5 days   (worst-case pool wait)
payout stream (§7.5)   3240 blocks  =  4.5 days
                       ─────────────────────────
                       5040 blocks  =  7 days exactly
```

`1800` divides the `3600`-block publication window exactly twice, so releases still land on the counter grid — and two release opportunities per window is strictly better than one for the ambiguity property in §7.6.4.

**The treasury is debited at RELEASE, not at approval.** It is tempting to move the money out of the city the moment Aggora approves, so the books are instantly accurate. That cannot be done:

| | Counter behaviour | Consequence |
|---|---|---|
| Debit at approval, public counter | advances **once per payout** | violates §14 — two readings give that payout's exact amount, and Aggora's payee list names the recipient |
| Debit at approval, hidden counter | ZK running balance | **O-2 returns** and R6 is blocked again (§5.4) |
| **Debit at release** ✅ | advances once per batch | privacy holds, O-2 stays dissolved |

The intent behind immediate debiting — *the money is spoken for the moment the task is approved* — is served without touching the chain, by the **committed-but-unpaid** figure of §5.5 tracked on Aggora. The treasury balance lags reality by at most the pool wait; governance budgets against the committed figure, not the raw balance.

#### 7.6.4 ⚠️ Membership ambiguity depends on release *frequency*, not just batch size

§7.6's subset draw is meant to leave an observer unsure whether a given payout is in this batch or still pending. That property has a precondition that is easy to miss:

> @zoe is in *some* batch between her approval and her `PAYOUT_BATCH_TIMEOUT` deadline. If the chain produces **several** release events in that window, which one is genuinely uncertain. If it produces **one**, she is certainly in it and the ambiguity is **zero**.

| Releases per timeout window | Ambiguity |
|---|---|
| Many (busy chain) | genuine |
| One (launch) | **none** |

At launch, low volume means releases are rare — so this weakness and the thin-batch weakness of §8.4 peak at the same moment, for the same reason. The mitigation is not a parameter but a rule: **release whenever `PAYOUT_POOL_MIN` is reached, not only when something ages out**, so several batches occur per timeout window. That makes `PAYOUT_POOL_MIN` the parameter controlling ambiguity, and it should be set low enough that releases are frequent relative to the 2.5-day timeout.

### 7.7 Release quorum — a city cannot spend until it is a community

**Decision: a city treasury accumulates from the start but cannot fund any payout until the city's Orbit has at least 20 members, each with at least 3 months' tenure.** Equivalently: the **20th-longest-tenured member must have ≥ 3 months**. Below that the treasury simply collects and sits.

`3 months = 3 epochs = 64,800 blocks`, so the tenure test lands on the same grid as everything else in §3.3.

#### Why

**Anti-collusion — the primary reason.** With five members the same three people verify everything, and reciprocal approval becomes the natural equilibrium: *"pass mine, I'll pass yours."* It needs no bad intent, only a repeated game among the same faces, and it is the quiet way task quality dies. At twenty, random verifier draws make reciprocity unreliable — you cannot count on the person you waved through reviewing you next.

**Sybil lead time — why the tenure clause carries the weight.** Twenty accounts are free. Twenty accounts that have each existed and participated for three months are not: the attacker must decide to attack a **quarter of a year in advance** and sustain the pretence throughout. Crucially it cannot be done *on demand*, which is what an opportunistic attacker needs.

This is the same qualification the flooding defence needs (**G16**), and both should use one definition of tenure rather than two.

**It measures the right thing.** `ROSTER_MIN_POPULATION` (§8.2) counts a city's *real inhabitants* from the dataset — a poor proxy, since Berlin passes with 3.5 million residents while possibly having four AGC users. The anonymity crowd is made of *participants*. A membership quorum measures that directly, and may be the better instrument for **G13**.

**And it gives the community a reason to grow** — a visible, on-chain-verifiable balance waiting on a quorum is a far more credible call to action than any marketing claim, because §5.5's counter lets anyone check the money is really there.

> **Frame it as a quorum, never as a recruitment target.** *"Halle needs 20 active members before it can fund tasks"* is the same rule as *"6 more people and 4,200 AGC unlocks"* — and only the first survives contact with a regulator already hostile to privacy coins (§0). §9.4's honesty requirement applies here directly.

#### Why a threshold is safe here, when normally it would not be

A cliff normally creates a honeypot: if the 20th account unlocks the whole accumulated fund, that account is worth the entire treasury, and the bounty *grows the longer the city waits*. **The tenure clause is what defuses it** — the 20th member cannot be conjured when the pot looks attractive, because they needed to be there three months ago. Without tenure this rule would reward exactly the behaviour it exists to prevent.

#### Enforcement is on Aggora, not in consensus — and this needs no chain changes

Membership is social-layer data; the chain has no notion of it, and must not (§1.2). The quorum is therefore enforced by **Aggora simply not issuing credentials for a city below it** (§7.3). No credential means no valid claim, so nothing is ever released — the treasury accumulates untouched while consensus remains entirely unaware of the rule.

That is deliberate, and it is consistent with §7.3.1: entitlement is decided in the one place identity exists. **It also means this feature requires no consensus change at all** — no new rule, no hard fork, no migration. A hostile platform could ignore the quorum, but a hostile platform can already forge approvals (§9.3), so this adds no exposure.

> ⛔ **This paragraph is a hard constraint on anything that tries to key consensus behaviour off the quorum, and it has already caught one proposal.** A rule of the form *"a city below quorum does not draw its share of `X`"* cannot be built: consensus would have to ask how many members a city has, which §1.2 and §14 forbid it to know. The intent must instead be expressed in a quantity the chain already publishes — the same move §10.3's low-treasury subsidy makes when it deliberately says *"treasury below a cap"* rather than *"below quorum"*. See [`Purpose.md`](Purpose.md) §4.1, which gates on **cumulative outflow** for exactly this reason.
>
> Note also that the accumulation this paragraph describes — *"the treasury accumulates untouched"* — is now **only true of demurrage**. ⚠️ *(Amended 2026-08-22: from 2026-08-15 the minted share stopped accruing at all; under [the removed **Earth reclaim**](rejected-ideas.md#earth-1) it now accrues up to a **three-year floor** and is reclaimed above it.)* The minted share stops accruing to a city that has never paid anyone (`Purpose.md` §4.1), which is what removes the retroactive honeypot §7.7 opens with: crossing quorum in year eight no longer unlocks eight years of back-paid `X`. Demurrage is deliberately left accumulating, because §7.7's own recruitment argument below depends on the balance being visibly there.

#### ⚠️ The residual: tenure is slow, not scarce `QUORUM-SCALING ACCEPTED 2026-08-15 · RATE CAP PROPOSED`

The Sybil-lead-time argument above defeats the **opportunistic** attacker, who needs the quorum on demand. It does not defeat the **patient** one, and the difference matters more than it first appears.

Tenure is not bought with money; it is bought with calendar. Calendar is the one input an attacker acquires in bulk at zero marginal cost. Register 18,000 accounts across 900 dormant cities on day one, do nothing, wait three months, and the whole cohort is tenured — paid for once, in patience, and ageing free thereafter. "Decide to attack a quarter of a year in advance" is a schedule, not a price.

The exposed case is not the empty city but the **dormant-but-tagged** one: people tagged a hometown from the diaspora and pay demurrage every month, while nobody ever built the Orbit. Their money accumulates with no social presence to defend it. Given that tagging is one click and building a community is not, this is the expected state of most of the roster, not an edge case.

**The defect stated once:** value enters a treasury through an expensive door — real demurrage, from real capital, over months — and leaves through a cheap one: twenty accounts and a calendar. The quorum is a **constant** while the treasury is not, so a city holding 10 AGC and a city holding 10,000,000 cost the same to capture. Detection cannot close this (§8 and the social layer's **N-8** rule out the identifiers a Sybil detector would need, and a fully-farmed city has no honest core to reason from). Pricing can.

Two mitigations follow. Both measure a city **against its own pot only**, never against another city, so [`Purpose.md`](Purpose.md)'s refusal to rank cities is untouched.

- **Quorum scales with the balance.** ✅ **Accepted 2026-08-15**; the bracket values remain open. Brackets rather than a curve — the present 20 up to a modest treasury, more above it, more again above that. A fat dormant treasury then demands a proportionally fatter cohort, every member of which must still age. The prize sets the price of taking it.
- **Release rate is capped per epoch.** Today approval-to-paid is ≤ 7 days (§7.5) with no ceiling on the *total*, so years of accumulation can leave in a week. A cap at a few percent of balance per epoch converts capture from a theft into a slow bleed: the attacker's capital stays locked for years, the city is visibly paying out the whole time, and tagged holders who notice can re-tag away and stop feeding it. That window is what the recruitment argument above needs in order to work at all.

⚠️ **Neither is a parameter yet.** The brackets and the rate must be sized against a simulated attacker before they mean anything, which is `demurrage-sim` work — and [`roadmap.md`](roadmap.md) §1.5 records that `demurrage-sim` cannot currently answer a live economic question. Sizing is therefore blocked on **W3**.

⚠️ **Known cost, unresolved.** Quorum-scaling penalises success: a city that thrives needs more members before it may spend its own money. Whether that is acceptable is an open question, not a settled trade.

⚠️ **What this does not claim.** Neither mitigation makes capture impossible. A patient, well-capitalised attacker can still take a dormant city. They drive the return on that capital down toward not-worth-doing, which is the achievable goal; "impossible" is not on the table while membership is self-declared (§6, §14).

#### Open

- **Re-locking.** If a city drops below quorum, new allotments should stop — but **already-approved payouts must still settle**, or workers are stranded mid-task through no fault of their own.
- **What counts as a member.** Must share one definition with G16's verifier eligibility.
- **Cities that never qualify.** Residents pay compulsory demurrage into a fund nobody can ever use. This is **G13** arriving from the membership side rather than the population side, and it needs the same answer — suppress, escrow, or pool.
  > ⚠️ **Quantified — [`city-treasury.md`](city-treasury.md) §6.5.1 (2026-08-12).** Below quorum the spend rate is **exactly zero**, so the steady state `T/(T+H) = d/(s+d)` returns **100%**. **Nothing is destroyed and nothing leaves:** §5.7's rule holds exactly as written — the treasury *collects and sits*. What happens is that residents' holdings **migrate into it** at 5.84%/yr and stay there, unspendable: **half within 11.5 years**, 90% within 38.3. **This is the default state of every city at launch**, not an edge case, which makes G13 urgent rather than deferred.
  >
  > ⛔ **The obvious fix does not work.** "Suppress collection while a city cannot spend" was proposed and killed the same day ([`city-treasury.md`](city-treasury.md) §6.5.2): city membership is self-declared and unverified (§6, §14), so declaring a permanently-dead city would become a **free universal demurrage opt-out**. The same property means residents are **not trapped** — they can silently re-tag to a quorum-met city, which drains the small city's future demurrage and **inverts [`Purpose.md`](Purpose.md) §3's "no city is ever hopeless"**. Escrow is *already* what happens; the unsolved part is what **releases** the value if quorum never arrives, and §13.15, §3 and §14 each block one of the obvious answers.
  >
  > It also enlarges the §9.4 disclosure: the honest converse of *"reach quorum and it unlocks"* is *"if you never do, your holdings move into a fund nobody can spend, and stay there."*

---

## 8. Threat Model & Privacy Defenses

### 8.1 The leak vectors and their defenses

| # | Leak vector | Defense | Status |
|---|---|---|---|
| 1 | Amount match (e.g. "10 earned" ↔ "10 paid") | RingCT hidden amounts (treasury payouts hide amounts) | Inherited from Monero |
| 2 | Which city **received** demurrage (inflow) | ⛔ **PUBLIC as of 2026-08-28 (§4.3.1).** ~~O-1 oblivious credit during the window; then published **only in aggregate**, gated on `≥ k_in` deposits per 5-day window (§5.5)~~ — the destination is **declared per transaction**; the `≥ k_in` window gate still governs what the *counters* publish, and small cities publish **as a pool** | ⛔ **Deliberately abandoned, not relaxed** |
| 2b | Which city **paid** a payout (outflow) | City *totals* published in aggregate per 5-day window (§5.5) — already disclosed by Aggora's payee list. A **single release is never attributed to a treasury**: payouts leave from one global pool (§7.6), so the mapping output→city is never recorded | Design — deliberately relaxed in aggregate only |
| 9 | **Treasury releases are inherently identifiable as such** | None, and none possible. The treasury is keyless (§5.1), so a release cannot be an ordinary signed spend — consensus must recognise it to validate the attestation and sufficiency, and anything consensus must identify, an observer can identify. **Consequence:** a recipient's baseline anonymity set is "all treasury payouts chain-wide in that window," never "any output on the chain." Bounded by total payout volume, which is small at launch | **Accepted, structural** |
| 10 | **Payout-batch flooding (*n−1* attack)** | **None yet.** An attacker manufacturing `PAYOUT_BATCH_MIN − 1` payouts isolates a victim by **elimination** — they know their own 6, so the 7th is the victim, and Aggora publicly names who was approved. Universal anonymity is what makes elimination decisive. Each fake payout costs a full task lifecycle including 5 approvals from 8 drawn verifiers, but that is a **setup** cost, not per-attack: a warm stock of near-complete tasks lets the attacker aim on demand. Hard in an active city, easy in a quiet one they have populated — the same population as §8.2. **Candidate defence: verifier eligibility** — draw verifiers randomly from a city's *established* members, never from anyone the worker picks. Governance, not cryptography | ⚠️ **OPEN — the only item in the payout path with no defence at all** |
| 3 | Timing (approval ↔ claim) | Global pool + age-weighted subset draw (§7.6); payout then streamed over 4.5 days (§7.5) | Design |
| 4 | Credential / OTP match | Blind-signed credential + pre-registered commitment (§7.3): the platform signs a value it never sees, so nothing it holds matches anything on-chain | `[RESEARCH-GRADE]` |
| 5 | Pseudonym ↔ wallet link | Hard wall: separate systems, no live link, user-entered city. **Strengthened by §7.3** — the platform no longer receives the recipient's on-chain key at all, so the wall is structural rather than policy-enforced | Design |
| 6 | Small-city anonymity collapse | **Min population threshold per Orbit**; pool tiny cities with neighbors or delay routing until enough accumulate | **MUST IMPLEMENT** |
| 7 | City-node creation event | Hide node identity; make creation indistinguishable | `[RESEARCH-GRADE]` |
| 8 | IP-level metadata | Dandelion++ (inherited from Monero) | Inherited |

> **⚠️ This table is not exhaustive.** A review against the spec as written found six further identification paths it does not model — treasury-counter RPC queries revealing the user's city, refresh behaviour as a timezone and wealth fingerprint, the social layer's pseudonym↔IP link, decoy age-distribution distortion, city-tag blinding blast radius, and payout-output consolidation clustering. **None are mitigated yet.** See [`deanonymization-review.md`](deanonymization-review.md), and fold it into the **G11** threat-model review.
>
> Two recurring blind spots it identifies: the design protects the *map* but not the *query* (§4.2 hides the user's city in chain data, which then leaks through the channels used to read it), and **demurrage forces behaviour, which is itself a fingerprint** — Monero's privacy partly rests on users being free to do nothing, and AGC removes that freedom by design.

### 8.2 The small-city problem (most important)

Privacy from a crowd requires a crowd. If only a handful of wallets route to or claim from a small city's treasury, the anonymity set collapses regardless of cryptography. **Non-negotiable mitigations:**
- ~~**Minimum population threshold below which routing is suppressed, delayed, or pooled with neighbouring cities.**~~ ⚠️ **SUPERSEDED 2026-08-12 — [`city-treasury.md`](city-treasury.md) §2.1.** There is no population tier. **Every roster city hosts its own treasury**, value is never routed elsewhere, and §0 holds without exception. `ROSTER_MIN_POPULATION` sizes the **roster** — which places exist on the chain at all — and gates nothing downstream. ~~The crowd a small city needs is supplied by **O-1** (a deposit's destination is hidden across the whole roster), **`k_in`** (a quiet city publishes nothing until it has real deposits) and the **§7.6 global batch** (recipient anonymity is chain-wide).~~ ⚠️ **AMENDED 2026-08-28: O-1 IS GONE (§4.3.1), so one of the three legs of a small city's crowd has been removed.** What remains is **`k_in`** and the **§7.6 global batch** — plus the **new** condition §4.3.1 adds precisely to replace the lost leg: **small cities publish their routing tag as a pool**, the same grouping §5.5 already applies to their counters. ⛔ *This is the site where dropping O-1 does real damage, and it is why the pooling condition is binding rather than advisory.* None of these move value, and none needs a geographic neighbour.
- **Aggregation/batching** so no single expiry or payout is individually visible in timing or amount.

### 8.3 The worked example (park restoration)

> Task 42 "restore the park", @nightowl earns 10 AGC.
> - Aggora (public): "@nightowl earned 10 AGC" — a *pseudonym*, no real identity.
> - Chain: amount hidden (RingCT), city node hidden, recipient is one-time key Q, payout released in a global batch and streamed over 4.5 days.
> - Result: no thread connects "@nightowl earned 10" to "Q received a hidden amount." **Untraceable — not even pseudonym→wallet.**
> - This holds IFF: amount hidden ✓, city node hidden ✓, Q one-time & unlinked ✓, timing streamed ✓. Two of four leaves a crack.

> **Re-run against §5.5 + §7.6 (2026-08-10).** The conclusion still holds, but it now rests on different machinery: "city node hidden" is relaxed **in aggregate** (each city's window total is public) and preserved **per release** (the global batch never records which output came from which treasury). Individual amounts, one-time `Q`, and streamed timing are unchanged. See §8.4.

### 8.4 The hardest case — a city with exactly one payout

Halle has one approved payout, `X`, to @zoe for task 42. The global batch it lands in (§7.6) contains `PAYOUT_BATCH_MIN` payouts from cities across the chain. Full record: [`city-treasury.md`](city-treasury.md) §5.6.6.

**The funds come from Halle's own treasury**, always — §13.15 guarantees no other city ever funds a Halle payout.

**Halle's cumulative outflow counter advances by exactly `X`** — one payout, one amount, fully visible. No gate prevents this and **none can**: consensus needs the true cumulative outflow to check sufficiency (§5.4), and anything consensus validates in the clear is public ([`city-treasury.md`](city-treasury.md) §4.2.1).

| | |
|---|---|
| **Exposed** | Halle spent exactly `X` in that window |
| **New information?** | **No** — Aggora already publishes "@zoe earned `X` for task 42" in Halle's Orbit. The counter *confirms* an already-public fact |
| **Protected** | *Which* of the batch's outputs is @zoe's — the batch records no output→treasury mapping, so @zoe sits among **at least 7** outputs drawn from every city. With subset selection (§7.6), an observer additionally cannot tell whether her payout is in this batch **or still pending** |

**The division of labour:** the counter leaks the *amount*, which was already public; the global pool protects the *location*, which is what would otherwise breach the §1.2 wall. Neither substitutes for the other — which is why §7.6 is load-bearing, not an optimisation.

> **⚠️ The real risk is a thin batch, not the counter.** `PAYOUT_BATCH_MIN = 7` is a floor on the *normal* path only: if `PAYOUT_BATCH_TIMEOUT` force-releases in a quiet period with two payouts pooled, @zoe is 1-of-2 no matter how correct everything else is. **At launch, with low chain-wide payout volume, this is the common case rather than the edge case.** It argues for a deliberately generous timeout early, tightened as volume grows, and is the strongest practical constraint on choosing `PAYOUT_BATCH_TIMEOUT` under G14. A deliberate flood (§8.1 vector 10) produces the same isolation on purpose, for the price of six manufactured payouts.

---

## 9. Trust Model & Censorship Resistance

### 9.1 Two powers, deliberately separated

| Power | Held by | Can it move treasury funds? |
|---|---|---|
| Keep the platform alive (re-point chain to new Aggora instance) | **Founder multisig** | **NO** |
| Release treasury funds (per task) | **Verifier approvals** (via §7.2) | YES, only via verified tick |

**Neither group can become a thief.** Founders can't spend; verifiers can't re-point. An attacker would need to compromise *both* systems to do real damage.

### 9.2 The founder multisig (platform pointer only)

- A multisig held by the founder + co-founders (e.g. **3-of-5** or **4-of-7**; decide explicitly).
- Its ONLY power: update where the chain looks for the social layer (switch to a new instance if censored).
- It **cannot** touch treasury money. Even full founder collusion cannot drain a city treasury.

#### What the pointer actually is — key + transports, NOT a domain name

**Decision: the pointer is a platform _public key_ plus an unordered set of _transports_. The key is the trust anchor; transports are untrusted discovery hints.**

A DNS name must never be the pointer. Seizing a domain is the cheapest move available to the adversary this whole section exists to survive, and re-pointing `aggora.org → aggora2.org` just re-arms the same vulnerability behind an M-of-N ceremony and a mandatory delay — the regulator can burn domains faster than jurisdictionally-spread keyholders can rotate them.

```
platform_pointer := {
  key:        <platform signing pubkey>          // the trust anchor
  transports: [ https://aggora.org,              // convenient, seizable
                http://<56-char>.onion,          // censorship-resistant
                tg://aggora_official,            // bulletin board, bannable
                ipns://<hash>, ... ]             // any number, any kind
}
```

Rules:
1. **Attestations are only ever trusted if signed by `key`** — regardless of which transport served them. A verified-tick attestation fetched from a Telegram group is exactly as valid as one from the onion site, and one served by a seized `aggora.org` under new management is worthless.
2. **Transports are tried in any order; any one working is enough.** Losing a transport costs nothing — no vote, no delay, no chain change. This is why a centralized, bannable service like Telegram is *safe to include*: it cannot forge, and its loss is free.
3. **Adding/removing a transport is a low-risk operation** (same key, new location). It can be fast, and does not need the full §9.3 delay.
4. **Rotating `key` is the high-risk operation** — it changes *who says what's verified*. Full M-of-N + the mandatory public delay of §9.3 applies here and only here.

This split is the point: a ban campaign attacks transports, and transport loss is cheap to route around. The expensive, delayed, heavily-guarded path is reserved for the one change that actually moves trust.

#### Future path — per-city pointers `[G20, NOT for launch]`

**The possibility exists that the chain listens on ~15,000 pointers rather than one — a social layer per city, which a city's own people could vote to move.** For launch this is explicitly *not* the design: there is **one** pointer, and `aggora.org` (plus its transports) is the central point.

It is recorded because the structure above already permits it. Nothing in the pointer model is inherently singular — `platform_pointer` is `{key, transports}`, and a map `city → {key, transports}` is the same object indexed. A city that outgrew or distrusted the global instance could run its own, and a regulator seizing `aggora.org` would take one instance rather than the network. It is also the logical extension of [`Purpose.md`](Purpose.md) §0: if the protocol refuses to rank cities, the endpoint is cities sovereign over their own social layer, not tenants of one.

**Three problems must be solved first, and the first is a wall, not a difficulty:**

1. **"The people living in the city decide" is not a thing the chain can verify.** §6 deliberately never checks that a user lives where they claim — the pick is a local dropdown with no Aggora lookup — and `membership.rs` proves *some* roster city, never *which*. Residence verification would rebuild the pseudonym↔wallet link the §1.2 wall exists to prevent, and §14 forbids an identity layer outright. **The only chain-visible proxy for "this city's people" that already exists is §7.7's quorum** — 20 members at three months' tenure. If a city may move its own pointer, quorum is the realistic authority; a residence vote is not available and must not be built.
2. **"Verified by a third party" names a trust role that does not exist yet.** It cannot be the platform, or a captured platform could veto every city's escape and the mechanism would be worthless exactly when needed. Reusing §7.6.1's verifier set (5-of-8, non-interactive partial signatures) is the plausible route; inventing a fresh trusted party is not free and would need its own §9.4 disclosure.
3. **⚠️ It multiplies the attestation attack surface by ~15,000, and the guard is known to be farmable.** Today one platform key says what is verified, and it is heavily guarded — full M-of-N plus §9.3's mandatory public delay. Per-city keys mean ~15,000 trust anchors each guarded by a city quorum, and §10.3's dilution analysis already establishes that an attacker can adopt a **real but low-activity** city and populate it with sockpuppets. Under a single pointer that buys a diluted subsidy share; under per-city pointers it would buy **the power to issue attestations for that city** — forging verification rather than thinning a subsidy. That is a categorical escalation, and any design here must answer it before anything else.

**Sensible shape, if it is ever built:** the global pointer stays the default, and a city opts *out* of it by quorum — never ~15,000 mandatory instances, since almost no city will run infrastructure. Migration should be slow and visible in the §9.3 sense, and a city must always be able to fall back to the global instance.

**Multisig parameters to decide:**
1. **Threshold (M-of-N):** higher = safer vs. compromise, harder to act in a crisis. Avoid 2-of-3 (too easy to pressure two people).
2. **Jurisdictional spread:** keyholders MUST be in different jurisdictions. If all founders are in one country, that country can coerce all of them and the multisig gives little protection against your most likely adversary.
3. **Narrow powers:** re-point only; never fund-spending. (This is the §9.1 separation.)
4. **Recovery/rotation & keyholder loss:** how to remove a departed/hostile/lost keyholder and add a new one, and how many keyholders you can lose before the system freezes. **This is the most important operational design — see §9.6 (Keyholder Loss & Recovery).** Design in from the start.

### 9.3 The residual risk of re-pointing (contain it)

Re-pointing changes *who says what's verified*. A compromised multisig could rotate the pointer's `key` to a **malicious Aggora copy that approves fake tasks** → fake payouts. So "re-point only" is one step removed from funds, not fully powerless. **Containment:**
- **Slow, visible key rotation:** mandatory public time-delay before a new platform *key* becomes authoritative, so a malicious switch can be seen and reacted to before fake payouts clear (synergizes with the pooled, streamed payout path of §7.5–§7.6). Per §9.2, this delay applies to **key rotation only** — adding or dropping a transport carries no trust change and must not be slowed, or a ban campaign wins by attrition.
- **Verifier set anchored to its own keys:** verifiers identified by *their own keys*, not "whoever the current platform says," so re-pointing the front-end does not let a new platform invent new verifiers.

> **✅ Substantially reduced by G5 (§7.2).** Now that verifiers sign payouts themselves, a compromised multisig re-pointing at a **malicious Aggora copy cannot forge approvals at all** — the copy holds no verifier keys. The residual risk of re-pointing drops from "one step removed from funds" to "can disrupt the front-end but cannot move money." The delay and anchoring above remain worthwhile against disruption and against a hostile copy manipulating *which* verifiers get assigned.

### 9.4 Honesty requirement

AGC is **resilient and distributed, but NOT trustless.** Users trust that a threshold of named, jurisdictionally-spread founders won't collude/all-be-coerced, and that verifiers act honestly. **Be upfront with users about this trust model and who the founders are.** Do not market as "trustless" or "unstoppable."

### 9.5 Censorship-resistance flow

**Case A — transport seized (the common case, cheap to survive).**
1. Authorities seize `aggora.org` (or Telegram bans the group, or an ISP blocks the clearnet host).
2. **Nothing breaks.** The platform key is unchanged, so clients fall through to the next transport — onion, Telegram, IPNS — and keep accepting the same signed attestations.
3. A replacement transport is published; no multisig ceremony, no delay, no consensus change.
4. Treasuries untouched, payouts uninterrupted. Users may not even notice.

**Case B — platform key compromised or the operator is gone (rare, expensive, guarded).**
1. Founder stands up a new instance under a **new platform key**, announces via public channel.
2. Founder multisig (threshold) signs the key rotation; after the mandatory §9.3 delay, the chain treats the new key as the social source.
3. Community migrates. Treasuries are untouched throughout (multisig can't spend). Verifier keys unchanged, so approvals remain valid.

The design goal is that a censorship campaign only ever produces Case A.

### 9.6 Keyholder Loss & Recovery — ⚠️ MOST IMPORTANT OPERATIONAL DESIGN

> This is the load-bearing survival design for AGC against its primary threat (regulation/state pressure removing founders). If this is wrong, a determined adversary can **permanently freeze** the platform pointer — stranding AGC on a dead social layer with no way to ever re-point. Decide these parameters **before** choosing the founder group.

#### 9.6.1 Three distinct loss scenarios (they need different defenses)

| Scenario | What happens | Primary defense |
|---|---|---|
| **(a) Keyholder removed** (jailed/killed/disappears/refuses) | A signer is simply gone; their key no longer participates | **Threshold redundancy + rotation** (§9.6.2–9.6.4) |
| **(b) Key seized** (adversary now holds a working key) | Adversary holds 1 (or more) valid keys | **Large N−M gap + jurisdictional spread** so adversary can't reach M (§9.6.3) |
| **(c) Keyholder coerced** (forced to sign maliciously) | A signer is compelled to sign a bad re-point | **Slow/visible re-point (§9.3) + need M coerced, not 1** |

The question "if some multisig holders are killed, can we still re-point?" is scenario **(a)**, and the answer is: **yes — if and only if enough keyholders survive to meet the threshold, AND the group can heal afterward.**

#### 9.6.2 Threshold survivability math (the core parameter)

An **M-of-N** multisig keeps working as long as **at least M of the N keyholders survive**. The number you can lose and still function is **`N − M`**.

| Setup | Can lose & still act | Attacker needs (to forge) | Verdict vs. state actor |
|---|---|---|---|
| 2-of-3 | 1 | 2 keys | ❌ Too fragile — lose 2 founders = frozen |
| 3-of-5 | 2 | 3 keys | ⚠️ Reasonable middle |
| 4-of-7 | 3 | 4 keys | ✅ Good survivability |
| 5-of-9 | 4 | 5 keys | ✅✅ Strong survivability, more coordination |

**The tension:** a *larger* `N−M` gap survives more losses (good vs. scenario a), but a *lower* M means an attacker needs *fewer* stolen keys to forge (bad vs. scenario b). You are balancing **survivability** against **forgeability**. For AGC's threat profile ("a government takes out several founders"), lean toward **4-of-7 or 5-of-9** — enough redundancy to lose 3–4 people without freezing.

**RECOMMENDED DEFAULT: 4-of-7** (lose up to 3, attacker needs 4), revisit toward 5-of-9 if founder count and coordination allow.

#### 9.6.3 Jurisdictional spread (makes survivability *real*, not theoretical)

Threshold math only protects you if **no single adversary can reach M keyholders.** If all 7 keyholders live in one country, that country can remove all 7 and no threshold helps. Therefore:

- Keyholders **MUST** be distributed across **multiple jurisdictions that will not cooperate** to seize/coerce everyone at once.
- Treat "how many keyholders a single adversary can plausibly reach" as the *real* security parameter — it must be **less than M**.
- Prefer jurisdictions with poor mutual legal-assistance cooperation with your primary adversary, and avoid clustering keyholders where one legal action covers several.

> Your survivability is only as strong as the *independence* of your keyholders. A 5-of-9 where 6 holders are in one country is effectively weaker than a 3-of-5 spread across five non-cooperating jurisdictions.

#### 9.6.4 Key rotation / membership recovery (prevents slow death)

If a keyholder is lost and nothing is done, effective **N silently drops**. Repeated losses eventually push you below M → permanent freeze. To prevent this bleed-out:

- The multisig **MUST** support a **membership-update operation**: the *surviving threshold* (M-of-current-N) can sign a transaction that **removes a lost/compromised key and adds a fresh one**.
- This lets the group **heal back to full N** after each loss, instead of ratcheting toward freeze.
- **The same M-of-N threshold authorizes both re-pointing AND membership updates** — so as long as you stay ≥ M, you can both move the platform and repair the keyholder set.
- **Design this in from day one.** It is the difference between surviving *one* wave of pressure and surviving an *ongoing campaign*.

#### 9.6.5 Pre-positioned successors (makes recovery fast)

The dangerous window is between "keyholders removed" and "surviving threshold rotates in replacements." If that window is slow, a second wave can push you below M before you heal. Therefore:

- Identify and vet **successor keyholders in advance**, in safe/independent jurisdictions, ready to receive a rotated-in key within days.
- Keep a documented, rehearsed runbook so the surviving threshold can rotate + re-point quickly under pressure — not improvise during a crisis.

#### 9.6.6 Survival flow (the worked scenario you asked about)

```
1. Adversary removes 2 of 7 keyholders (4-of-7 multisig).
2. 5 keyholders remain  →  still ≥ M (4).  System OPERABLE.
3. Surviving ≥M sign, in order:
   a. MEMBERSHIP UPDATE — remove the 2 lost keys, add 2 fresh keys held by
      pre-positioned successors in safe jurisdictions.  Back to N=7, full redundancy.
   b. RE-POINT — switch aggora.org → aggora2.org; announce publicly; after the
      mandatory delay (§9.3) the chain follows the new social layer.
4. Community migrates.  Treasuries untouched throughout (multisig CANNOT spend, §9.1).
   Verifier keys unchanged (§9.3), so existing approvals remain valid.
5. Project survives the wave and is restored to full N with redundancy intact.
```

Key insight: **re-pointing and healing use the SAME threshold.** Stay ≥ M and you can do both; drop below M and you can do neither.

#### 9.6.7 The failure mode this does NOT survive (be honest)

If an adversary removes **enough keyholders to drop you below M *faster* than you can rotate in successors**, the platform pointer **freezes permanently** — AGC is stranded on its last social layer and can never re-point. There is no way to make this *impossible*; you can only make it progressively harder:
- large `N−M` gap (§9.6.2),
- wide jurisdictional spread so no single adversary can reach M (§9.6.3),
- fast rotation via pre-positioned successors (§9.6.4–9.6.5).

This is the honest ceiling of the trust model and a core reason for the §9.4 "not trustless — here's who and where the founders are" disclosure. **Treasuries are never at risk in this scenario** (multisig can't spend, §9.1); what is at risk is the *ability to migrate the social layer*. Document this limit openly.

---

## 10. Mining & Consensus

- **PoW algorithm:** RandomX (inherited from Monero) — CPU-friendly, ASIC-resistant. Keeps mining accessible (consistent with fair-distribution goals).
- **Emission:** decide explicitly. Monero uses main emission + tail emission (0.6 XMR/block). For AGC, the demurrage mechanism *itself* recirculates value, so model the interaction between emission and demurrage carefully (demurrage is effectively a second, redistributive "sink/source").
- **Fair launch (strongly recommended):** no premine, no instamine, no founder block-reward cut. Monero's durable trust came substantially from a fair launch. A premine would undercut the "legit, community-first" positioning and the §9.4 honesty stance.
  > **"No instamine" is a mechanism, not a promise — see §10.5.** The genesis time is announced publicly in advance, and the genesis block embeds an unpredictable public value postdating that announcement, so "the chain did not exist earlier" is checkable rather than asserted. Without it the commitment is unenforceable and unfalsifiable: one laptop mining alone for a month takes **4.04% of all AGC**.
  > **What Monero actually did**, since AGC's positioning invites the comparison: all 18.13M of main emission was issued **block-by-block to miners** — 0% premine, 0% ICO or token sale, and **0% protocol-level developer cut**. Development is funded by the Community Crowdfunding System, proposal by proposal from voluntary donations, not by a block-reward share. That last point is the one most often assumed wrong, and it is the strictest part of the model.
  >
  > ⚠️ **AGC departs from it in one respect — see §10.3** — and inherits **no development funding mechanism at all**, since CCS is not part of the protocol. Both should be decided rather than defaulted into (G9).
- **Block time / dynamic block size:** inherited from Monero; revisit if demurrage-driven refresh volume materially raises throughput needs.

### 10.0 The inherited emission curve — and why it is front-loaded

AGC inherits Monero's emission mechanism unchanged (F0 is a rebrand): `MONEY_SUPPLY = (uint64_t)(-1)` at `DIFFICULTY_TARGET_V2 = 120`s blocks. The one constant F0 inherited but did not keep is `EMISSION_SPEED_FACTOR_PER_MINUTE`, Monero's default of **20** — §10.5 decides it at **21** (2026-08-20), and everything below reflects that decision. Everything in §10.3 and §10.4 is sized against it, so it is set out explicitly.

> ⚠️ **Not yet in code.** `cryptonote_config.h:55` still reads `20` — this is a genesis-frozen constant (roadmap.md §4) applied in the eventual genesis-regeneration pass, not yet done. Treat this section as the decided design, not the current binary.

**The rule is not a fixed reward.** Every block mints **1/2²⁰ = 1/1,048,576 of whatever has not been minted yet** — `(MONEY_SUPPLY − already_generated) >> 20`. The reward therefore starts high and decays a little with every block. *(At the inherited default of 20, this would be a shift of 19 — 1/524,288 per block; that is the curve AGC is not using, see the factor comparison in §10.5.)*

```
MONEY_SUPPLY      18,446,744,073 AGC     = 2⁶⁴−1 atomic units at 9 decimals
first block reward     17,592.18 AGC     = 18,446,744,073 ÷ 1,048,576   (factor 21, §10.5)
blocks per year          262,800         = 720/day at 120s
tail emission floor       600.00 AGC/block
```
*(At the inherited factor 20, this would read `35,184.37 AGC = ÷ 524,288` — shown for comparison in §10.5, not the decided value.)*

> ### ⚠️ `MONEY_SUPPLY` is the ceiling the curve AIMS AT — **not what the curve mints**
>
> **Recorded 2026-08-21 because this number appeared in no document and is easy to misremember.** The `18,446,744,073` above is quoted everywhere as "the supply ceiling," which is correct — and it is **not** the main curve's lifetime output.
>
> | | AGC | |
> |---|---:|---|
> | `MONEY_SUPPLY` — the ceiling | **18,446,744,074** | what the curve asymptotically approaches |
> | **Main curve's ACTUAL lifetime output** | **17,817,599,005** | **96.59% of the ceiling — then it stops forever** |
> | Never minted *by the curve* | **629,145,600** | **3.41%** — minted later, by the tail |
>
> **Why the gap exists.** `base_reward = (MONEY_SUPPLY − already_generated) >> 20` is a geometric decay that approaches the ceiling without reaching it, but the **flat 600 AGC/block floor intercepts it partway**. The floor binds as soon as the un-minted remainder falls below `600 × 2²⁰ = 629,145,600 AGC`. From that block onward emission is entirely tail, and the curve's contribution is frozen at 17,817,599,005 permanently.
>
> **Derived two independent ways, agreeing to one block's rounding:** closed form `MONEY_SUPPLY − (TAIL × 2²⁰)` = 17,817,598,474; block-by-block simulation of the shipped formula = 17,817,599,005 after 3,542,383 blocks. The 531 AGC difference is the final partial block.
>
> ⛔ **Do not read "the main curve emits 18.4B."** It emits 17.82B and hands the remaining 3.41% to the tail. Long-run supply composition: [`economy-design-diagram.md`](economy-design-diagram.md) §2.1.

> Note that `MONEY_SUPPLY` is **the u64 ceiling, not an economic choice**: `(uint64_t)(-1)` is the whole numeric range, and where the decimal point sits decides whether that reads as 18.4 million or 18.4 billion. Monero spends 100% of its range this way; Bitcoin, by contrast, uses `int64` with 8 decimals and a 21M cap — **0.023% of its range** — so Bitcoin's supply is a deliberate economic figure while Monero's is a type artifact. AGC keeps the artifact and redenominates it (below). See §5.5 on why cumulative counters must therefore be `u128`.

#### ✅ Decided (2026-08-11): redenominate to 9 decimals — supply reads 18.4 billion

**9 decimals. `MONEY_SUPPLY = (uint64_t)(-1)` and `FINAL_SUBSIDY_PER_MINUTE = 3e11` are inherited *unchanged*.** Supply reads **18,446,744,073 AGC** and the tail floor reads **600 AGC/block**.

**It is very nearly a pure display change** — with exactly one exception, called out below. Both emission constants are denominated in **atomic units**, so moving the decimal point does not touch them:

| | Atomic units | Reads at 12 dec | Reads at 9 dec |
|---|---|---|---|
| `MONEY_SUPPLY` | 18,446,744,073,709,551,615 | 18,446,744 | **18,446,744,073** |
| tail floor (per block) | 600,000,000,000 | 0.6 | **600** |
| tail as % of supply/yr | — | 0.855% | **0.855%** |

**Emission, supply and the counters are exactly invariant.** The emission curve, the tail's share of supply, the year the main curve exhausts, and §5.5's counter-overflow horizons are all ratios between atomic-unit quantities, so redenominating moves none of them.

> ⚠️ **But "display-only" is not literally true, and the exception matters.** One constant in the Monero codebase reads the display point and turns it into a number the node acts on:
>
> ```
> Blockchain::get_fee_quantization_mask()          // blockchain.h:653
>   = 10 ^ (CRYPTONOTE_DISPLAY_DECIMAL_POINT − PER_KB_FEE_QUANTIZATION_DECIMALS)
> ```
>
> At 12−8 that is **10,000 atomic units**; left alone at 9−8 it would become **10**, making mempool fee rounding 1000× finer than Monero's. It reaches the node through `tx_pool.cpp` → `Blockchain::check_fee`, so it is **mempool relay policy, not block validation** — a wrong value would not split consensus, but it would silently change which transactions this node admits. **AGC therefore pairs the change: `PER_KB_FEE_QUANTIZATION_DECIMALS 8 → 5`,** restoring the mask to exactly 10,000.
>
> The audit that found it also cleared the rest: `is_valid_decomposed_amount` (consensus, `blockchain.cpp:1342` and `:2992`), `DYNAMIC_FEE_PER_KB_BASE_BLOCK_REWARD`, `FEE_PER_KB`, and `BLOCK_REWARD_OVERESTIMATE` are all **atomic-unit** quantities compared against other atomic-unit quantities, and are invariant. One wallet-side value does move by design: `DEFAULT_MIN_OUTPUT_VALUE = 2*COIN` (`wallet2.cpp:147`) goes from 2e12 to 2e9 atomic units — it means "2 coins," and an AGC coin is now 1/1000 of the value it denoted, so the wallet's output-splitting floor drops with it. Wallet policy only, no consensus effect.

**Five constants move in total** — `COIN`, `CRYPTONOTE_DISPLAY_DECIMAL_POINT` and `PER_KB_FEE_QUANTIZATION_DECIMALS` in `cryptonote_config.h` (all applied via `node/rebrand.py`, which is the durable path since `node/monero/` is gitignored), plus `ATOMIC_UNITS_PER_COIN` in `agc_demurrage.h` and `params.rs`.

#### Overflow: the redenomination changes no bound

Asked directly, because it is the obvious worry when a supply figure grows 1000×: **no integer bound anywhere moves.** Every quantity on the consensus path — output amounts, `MONEY_SUPPLY`, the tail, cumulative counters, the demurrage factor — is expressed in **atomic units**, and the atomic values are untouched. Total supply is `2⁶⁴−1` atomic before and after. Only the rendering of those integers changes.

| Bound | Worst case | Limit | Headroom |
|---|---|---|---|
| `value × factor` (`accrue`) | `UINT64_MAX × FACTOR_SCALE` = 1.845×10³⁷ | `u128` = 3.403×10³⁸ | **18.45×** |
| `factor × STEP_NUM` (`decay_factor`) | 1×10¹⁸ × 995 = 9.95×10²⁰ | `u128` | 3.4×10¹⁷× |
| `decay_factor` loop | terminates at **7,327** steps | `u32` months | bounded |

Both bounds are enforced at **compile time**, not by comment — `static_assert(FACTOR_SCALE <= ((unsigned __int128)-1) / STEP_NUM)` in `agc_demurrage.cpp` and `const _: () = assert!(FACTOR_SCALE <= u128::MAX / STEP_NUM)` in `demurrage.rs`. `accrue` additionally clamps before the narrowing cast to `u64`, so `accrued = value − spendable` cannot underflow even if `decay_factor` were later changed. Verified by running the compiled implementation: `accrue(UINT64_MAX, 12)` and `accrue(UINT64_MAX, UINT32_MAX)` both conserve value exactly.

> **The one real overflow hazard is unrelated to decimals and remains fully in force:** §5.5's cumulative counters are *flows*, not stocks, and overflow `u64` in ~34 years for a dominant city. That is a **§14 non-negotiable** (`u128`, always) and it is driven by atomic-unit arithmetic, so it is neither created nor relieved by this decision. Do not let "the supply number got bigger" be read as a new overflow risk, or "it's the same integers" be read as licence to narrow the counters.

**Why 9 and not 12.** At 12 decimals a typical user holds fractions of an AGC and everyday amounts get quoted in thousandths — the Bitcoin unit problem without Bitcoin's store-of-value framing to excuse it. At 9, the mean holding is legible across the whole plausible adoption range:

| Users | AGC/user, yr 1 | yr 10 | yr 100 |
|---|---|---|---|
| 10M | 743 | 2,001 | 4,839 |
| 100M | 74.30 | 200.05 | 483.87 |
| **1B** | **7.43** | **20.01** | **48.39** |
| 10B | 0.74 | 2.00 | 4.84 |

> Real holdings are skewed, so a **median** wallet runs ~4× below these means, and at any moment city treasuries hold a stock that is not in user hands — deposits are one-way (§5.1) and treasuries are demurrage-exempt (§13.14), so the stock only ever leaves via §7.6 payouts. Read the table as an upper bound on the typical wallet. Even so, a billion users leaves the median wallet near 2 AGC in year one — comfortably legible.

> 🔒 **Hard constraint: only 12 and 9 were ever available.** `set_default_decimal_point` (`cryptonote_format_utils.cpp`) is a **whitelist** — `12, 9, 6, 3, 0` — and anything else hits `ASSERT_MES_AND_THROW("Invalid decimal point specification")`. It is reached from `wallet2.cpp:5062` with `CRYPTONOTE_DISPLAY_DECIMAL_POINT`, so an unlisted value throws in the wallet at runtime, not at compile time.
>
> `simplewallet.cpp:2716` tightens it further: the unit suffixes are derived as `DISPLAY_DECIMAL_POINT` minus 0/3/6/9, so **every one of those four must also be on the whitelist**:
>
> | Decimals | Unit suffixes | Result |
> |---|---|---|
> | **12** | 12, 9, 6, 3 | valid |
> | 11 | 11, 8, 5, 2 | throws |
> | 10 | 10, 7, 4, 1 | throws |
> | **9** *(chosen)* | 9, 6, 3, 0 | valid |
> | 8 | 8, 5, 2, **−1** | throws — and −1 on `unsigned int` wraps to 4294967295 |
> | 7 | 7, 4, 1, −2 | throws |
>
> So the real option space was **12 or 9**, and 6 or below is far too coarse. Alternatives at 8, 10 and 11 decimals were considered during the decision and are **not viable without patching Monero's wallet code** — a fact worth recording, because they look perfectly reasonable on a supply-ceiling table and fail only at runtime.

> ⚠️ **The trap here is the opposite of what it looks like — do NOT "scale the tail to match."** An earlier draft of this section warned that changing decimals was a two-constant change requiring `tail 0.6 → 600` alongside `COIN`. That is wrong, and following it would cause the very damage it warns about. `FINAL_SUBSIDY_PER_MINUTE` is stored as `3e11` **atomic units**, never as "0.6 coins," so its ratio to `MONEY_SUPPLY` — which is what fixes the tail at 0.855% of supply per year — is already invariant under any `COIN` change. Editing it to "keep pace" is the one action that would actually rewrite the perpetual security budget. **Change `COIN`, the display point, and `PER_KB_FEE_QUANTIZATION_DECIMALS` (which must track the display point, above); leave both emission constants alone.**

**Accepted cost:** the supply figure is still an inherited type artifact rather than a number anyone chose, so **G9**'s disclosure must say so plainly rather than let 18.4 billion read as a designed cap. It also remains true that AGC spends 100% of its numeric range, which is why §5.5's `u128` requirement is not optional.

#### ✅ Validated on a live chain (2026-08-11)

Built and run, not just reasoned about — `monerod` + `monero-wallet-cli` compiled clean and `node/run-testnet.sh` was executed against a private regtest chain:

| Check | Result |
|---|---|
| Daemon boots on AGC genesis | `nettype=fakechain`, height 100 |
| **Wallet initialises** | address generated — `set_default_decimal_point(9)` does **not** throw, confirming the whitelist above at runtime |
| Address prefix | `8` (Monero mainnet is `4`) |
| **Fee quantization mask** | `get_fee_estimate` → **`quantization_mask: 10000`**, identical to Monero. Left unpaired it would have reported `10` |
| **Emission** | `get_coinbase_tx_sum(0,100)` → **3,500,516,176,236,892 atomic**, matching theory *to the atomic unit* |
| Decimal rendering | `3500516.176236892 AGC` — 9 places, as intended |

> The emission figure reconciles exactly as **genesis + 99 mined blocks**, not 100: height 100 spans blocks 0–99, and block 0 carries Monero's `GENESIS_TX` coinbase of **17,592,186,044,415 atomic** (17,592.186044415 AGC at 9 decimals), confirmed directly via `get_last_block_header`. AGC still uses Monero's genesis coinbase — see `node/params.md`, "regenerate a real AGC one" — so this figure changes when that is regenerated, and any future emission cross-check must account for it.
>
> The **`rebrand.py` path is likewise proven, not assumed:** reverse-applying all 27 EDITS from the working tree reconstructs a file whose SHA256 is exactly the pinned Monero v0.18.5.0 hash, and re-running `rebrand.py` on that reconstruction reproduces the working tree byte-for-byte. A clean `setup.sh` therefore yields exactly this configuration.

#### Through year one

At the decided factor 21 (genesis reward halved relative to factor 20's 35,184.37, since one more shift is one more halving):

| Block | Point in year | Reward then | Minted so far |
|---|---|---|---|
| 1 | 0% | 17,592.18 | 17,592 |
| 65,700 | 25% | 16,523.76 | 1,120,342,348 |
| 131,400 | 50% | 15,520.21 | 2,172,641,958 |
| 197,100 | 75% | 14,577.61 | 3,161,031,330 |
| 262,800 | 100% | **13,692.25** | **4,089,391,979** |

**That is 22.2% of everything the main curve will ever produce, in the first twelve months** — down from 39.4% at the inherited factor 20 (own derivation, block-by-block simulation of the formula above; cross-checked against §10.5's published year-one figure, exact match). The curve is still steep for the same structural reason — the reward is a fraction of the *un-minted remainder*, and at genesis nothing has been minted — factor 21 only stretches the time axis, not the shape.

#### The full trajectory

| Year | Reward/block | Emitted that year | Total supply |
|---|---|---|---|
| 1 | 13,692.25 | 4,089,391,979 | 4.09B |
| 2 | 10,656.87 | 3,182,829,461 | 7.27B |
| 3 | 8,294.38 | 2,477,239,509 | 9.75B |
| 5 | 5,024.51 | 1,500,642,544 | 13.18B |
| 9 | 1,843.79 | 550,675,518 | 16.51B |
| **15** | **600** | — | **18.06B** — main curve exhausted, tail begins |
| 20+ | 600 | 157,680,000 | growing linearly |

*(Own derivation — block-by-block simulation of the formula above at shift 20, years 1–5 and 9 cross-checked exactly against §10.5's published Factor-21 column; year 15's crossover and the cumulative figures are this section's own extension of that table.)*

#### Why this shapes everything downstream

- **§10.3's `s` is large early and worthless late** — 10% of emission is 408,939,198 in year one and 15,768,000 once the tail is reached. That is why `s` is a *bootstrap* mechanism and why it terminates with the curve — now at year 15, not year 9.
- **§10.4's `X` is negligible early and significant late** — fixed at the tail value, it is 3.9% of year-one emission (was 2.2% at factor 20 — `X` is unchanged, the denominator shrank) but equals the whole miner reward from year 15.
- **Any parameter sized against the 600/block figure is wrong for the first 14 years**, which is most of the span these mechanisms exist to serve.
- **The security trade is worst at the start** (§10.2), and stays that way for longer now: the largest rewards, and therefore the largest cost of redirecting any of them, coincide with the thinnest hashrate, for six more years than under factor 20.

---

### 10.1 FCMP++ forking decision

**Decision: fork Monero's CURRENT stable (pre-FCMP++) codebase. Treat FCMP++ as a planned upstream merge once it ships and is audited on Monero mainnet.**

As of mid-2026, FCMP++ (Full-Chain Membership Proofs) is **not yet live on Monero mainnet** — Monero's own GitHub milestone shows it well under half complete with critical PRs still "Draft (not ready)"; MRL's tentative target was "mid-2026," likely slipping. Many third-party blogs wrongly claim it already activated; trust the repository, not the blogs.

AGC's design does **not** depend on FCMP++. Everything AGC needs is in the current stable base: RingCT (hidden amounts), stealth addresses (the one-time payout keys of §7.3), ring signatures (sender ambiguity), Dandelion++ (IP privacy), RandomX (CPU mining). Fork the proven code now; do not build AGC's foundation on code Monero itself marks unready. When FCMP++ is live, stable, and audited on Monero, pull it in as an AGC upgrade — it would raise the sender-anonymity floor (ring of 16 → ~150M-output membership) that AGC's privacy sits on, a pure bonus.

#### ⚠️ 2026-08-22 — the independence claim is under tension, and it is W1's doing

**The sentence above — *"AGC's design does not depend on FCMP++"* — is true of the
consensus design and is becoming untrue of the *cryptography*.**

**W1's leading candidate is Curve Trees** (an internal planning record (not published)),
whose one named blocker is that it **needs a 2-cycle of elliptic curves and Ristretto
has no partner curve.** ⚠️ **But FCMP++ is itself a Curve-Trees construction** — §1 of
[`FCMP-and-launch-anonymity.md`](FCMP-and-launch-anonymity.md) already speaks of
*"inflating **Curve Tree** depth"* — **so Monero must construct that cycle in order to
ship FCMP++, and AGC would inherit it with this section's planned merge.**
`[from the literature; NOT verified against Monero's source. This repository names no curves.]`

**That is a genuine reduction in W1's cost — and it changes what AGC is standing on:**

| Path | What it costs |
|---|---|
| **Build the cycle in AGC** | An integration cost **you control**. A second curve in a stack that is otherwise entirely curve25519, designed and reviewed by AGC |
| **Wait for FCMP++ and inherit it** | **No integration cost** — Monero builds, reviews and audits it. ⛔ **But G7 becomes blocked on Monero's timeline**, which this section records as *"well under half complete, with critical PRs still Draft"* |

⛔ **The second path makes the sentence above false.** *An integration cost you control,
traded for a dependency you do not — a different risk, not obviously a smaller one.*

⬜ **NOT DECIDED. This is recorded so it is chosen deliberately rather than discovered
later**, which is the only reason it is written here rather than left in a note. **Three
things are unchanged by either path** and should not be read as solved:
Curve Trees' proof size and verify time at N = 15,000 are **unmeasured**; the curve cycle
is the *setting*, not the city-tag proof itself; and **the UTXO cap is untouched** *(⚠️ as a principle — its NUMBER was re-derived 2026-08-28, see T-2)*,
because it comes from the per-epoch refresh rather than from the proof system
([`Block-size-constraints.md`](Block-size-constraints.md)).

📐 **Method note worth keeping: two documents in this repository each held half of this
and never met.** The W1 note named the 2-cycle as a blocker; `FCMP-and-launch-anonymity.md`
already assumed Curve Trees. **When a note names a blocker, search the repository for
that blocker before believing it.**

### 10.2 51% Attack Defense — Checkpointing (launch), with a long-term path

**Decision: defend against 51% attacks with founder-multisig CHECKPOINTING at launch (NOT masternodes / ChainLocks). Retire checkpointing as hashrate matures.**

**The threat:** A brand-new chain has very low hashrate, and RandomX (CPU) hashrate can be rented. So a young AGC is genuinely vulnerable to a rented-hashrate 51% reorg in its first months — Monero is safe only because it is huge; a newborn fork is not.

**Why checkpointing (not Firo-style masternodes):**
- No privileged, collateralized, semi-identifiable masternode class grafted onto a privacy coin (Monero deliberately has none; adding one creates privacy tension + plutocracy + a demurrage/collateral loophole — all avoided here).
- **Reuses the existing founder multisig** (§9.2) — the same group that can re-point the platform periodically signs checkpoints. No new trust layer; just another application of the trust already disclosed in §9.4.
- **Removable** — retire it once organic hashrate is high enough to make a 51% reorg uneconomic.
- Keeps AGC philosophically close to Monero (pure Nakamoto consensus + a temporary training-wheel).

**How it works:**
- Periodically, the founder multisig (threshold, §9.2) signs a checkpoint asserting "block N is canonical."
- Nodes reject any reorg that would rewrite history at or before the latest signed checkpoint. A 51% miner therefore cannot deep-reorg past a checkpoint, regardless of hashrate.
- Checkpoints are public and verifiable; a dishonest checkpoint would be visible (consistent with the §9.3 "slow, visible" containment philosophy).

**Trust cost (be honest with users):** during the checkpoint period, users trust that the founder threshold will not sign a dishonest chain history. This is the *same* distributed-but-not-trustless posture as §9.4 — disclose it plainly; do not market as "trustless" during this period.

**Separation preserved:** checkpointing protects *block history only*. It does **not** touch treasury logic, demurrage, or payouts. The founder multisig still **cannot spend treasury funds** (§9.1) — checkpointing adds "vouch for chain history," not "move money." Two powers (keep-chain-honest, release-funds) remain separate, just as platform-pointer and fund-release are.

**Long-term path (decide later):** once AGC has substantial hashrate, either (a) retire checkpointing and rely on raw RandomX hashrate cost like Monero, or (b) if permanent Firo-grade finality is wanted, revisit ChainLocks+masternodes then — accepting the privacy/plutocracy/demurrage-interaction tradeoffs deliberately rather than by default. Masternodes were considered and deferred; they are NOT needed for launch-stage 51% defense.

### 10.3 Bootstrap subsidy `s` — ⛔ REMOVED FROM AGC, 2026-08-21 `[G3 — CLOSED]`

> ## ⛔ DECIDED: `s` DOES NOT EXIST. Miners keep 100% of what they mine.
>
> **The founder, 2026-08-21: *"Remove `s` completely."*** No share of the block reward is
> redirected to cities, in any year. **`X` (§10.4) is now the only protocol flow to
> city treasuries, and it costs miners nothing** because it is minted alongside the
> block reward rather than carved out of it.
>
> **Why, in one line:** `s` was the only flow that reduced miner reward, and it took
> most in years 1–5 — exactly when miners are scarcest and a rented-hashrate 51% reorg
> is most plausible (§10.2). **It took from the guards during the only period the
> warehouse was genuinely easy to rob.**
>
> **⛔ Full record — the deciding frame, the rejected double-counting objection, what
> the removal cost cities, and the front-loaded-emission lesson that outlives it:
> [`rejected-ideas.md`](rejected-ideas.md) → [ARCH-7](rejected-ideas.md#arch-7).**

#### ⛔ What survived `s` — and was itself REMOVED on 2026-08-22

> ⛔ **`SUBSIDY_MIN_INFLOW` and `SUBSIDY_CAP` are removed from AGC entirely (founder,
> 2026-08-22).** `X` — the [**Earth**](Earth-as-a-mechanism.md) mechanism — now mints to
> **every roster city unconditionally**: `157,680,000 ÷ 15,000` = **10,512 AGC/city/yr**,
> a constant. There is no qualification test of any kind.
>
> **Why, in one line: it dissolved the dilution attack rather than pricing it.** The
> attack worked by inflating the qualifying set; with every roster city already in the
> split there is nothing to inflate, and `N` is pinned to a fixed canonical list.
> Adversarial review had already shown the constant could not do the job it was being
> asked to do. **Full reasoning, and the costs: [`Earth-as-a-mechanism.md`](Earth-as-a-mechanism.md) §2 and §5.**
>
> ⚠️ **`Purpose.md` §4.1's outflow gate was ALSO retired on 2026-08-22**, and its
> replacement — [the removed **Earth reclaim**](rejected-ideas.md#earth-1) — was **removed the same day.**
> ✅ **Earth mints to every roster city unconditionally and nothing reclaims it.** A
> dormant city's share accumulates in its own treasury indefinitely. ⛔ **AGC tried
> withholding the mint and then reclaiming it, and kept neither**
> ([`Earth-as-a-mechanism.md`](Earth-as-a-mechanism.md) §2.2).

**Kept per §14, because the reasoning is what stops it being re-proposed —** the block
below is the pre-2026-08-22 statement:

> ~~**`SUBSIDY_MIN_INFLOW` and `SUBSIDY_CAP` REMAIN.** They are the *qualification*
> rules and **`X` uses them too** — a city must show recent real demurrage inflow and
> sit below the cap to qualify. Their names say "subsidy" and will mislead every future
> reader; **renaming them is owed.** Sizing them against `s` is moot; sizing them
> against a full equal share of `X` is not, and remains open under G3.~~

#### ⛔ HISTORICAL — eligibility reads only already-published data `[qualification REMOVED 2026-08-22]`

| Condition | Source |
|---|---|
| Inflow **in the recent period** ≥ `SUBSIDY_MIN_INFLOW` | §5.5's public inflow counter, differenced |
| City's **treasury below `SUBSIDY_CAP`** | `inflow − outflow`, public per §4.3.1 |

**No attestation, no membership signal, no new trusted input, no per-user event.** Note it deliberately does *not* say "cities below quorum" — that would require Aggora to tell the chain something. *"Treasury below a cap"* is the same intent expressed in a quantity the chain can already see.

> **⚠️ The first condition must be RECENT and ABOVE A THRESHOLD, not "nonzero cumulative".** Cumulative inflow is monotonic, so a single deposit would qualify a city **permanently** — which opens the dilution attack below. Recent-period inflow above a floor makes qualifying a *recurring* cost, and lets a dormant city fall out on its own.

#### ⚠️ The dilution attack — griefing, not theft

The pool is **fixed** and divided among qualifying cities, so an attacker who qualifies junk cities **thins everyone's share** without needing to collect anything:

| Honest cities | Fake cities qualified | Honest city receives |
|---|---|---|
| 100 | 0 | 100% of its share |
| 100 | 900 | 10% |
| 100 | 9,900 | **1%** |

They gain nothing — the stream still lands in treasuries locked below quorum (§7.7), so extracting it would still require 20 tenured accounts and G16-eligible verifiers per city. **They simply make the mechanism worthless for everyone**, and the ~15,000-entry roster is a ready-made target list.

**Three things blunt it, and all three are needed:**

1. **Recent-period eligibility** turns a one-time purchase into a subscription — the attacker must keep paying demurrage in every fake city, in every period, forever, while an honest city pays only what it was going to pay anyway.
2. **`SUBSIDY_MIN_INFLOW`** raises the bar above dust: qualifying costs *real* demurrage, not a token deposit.
3. **`k_in`** (§5.5) already requires `k_in` deposits before a city publishes anything at all — so qualifying costs at least that many outputs per city rather than one. That is `k_in` doing useful work beyond its original purpose.

This is the same shape as every other defence here: **make the attacker's cost recur while the honest user's does not.**

**A qualifying city drops out by itself.** Once a treasury passes the cap the city leaves the split until it spends back below it. By then it has real demurrage income.

> ⚠️ **This paragraph originally read *"it terminates by itself… the subsidy targets the bootstrapping phase and stops"*, which was true of `s` and is NOT true of `X`.** §10.4 is explicit that `X` is **a permanent stream, not a bootstrap mechanism** — the cap makes a city's participation intermittent, never terminal. Flagged rather than silently rewritten: **whether the cap should behave differently now that it gates a permanent stream is an open G3 question.**

#### It is not geographic, and must not become so

The stream is a protocol-level split. **A miner's location is irrelevant and unknowable** — miners carry no city tag and need not hold AGC at all. Letting them declare a city would be free to fake (tag your hashrate to whichever city you control), would link mining to geography where mining is IP-visible in ways transactions are not, and would reward hashrate rather than community, which is not the goal.

| | Source | Attributed to |
|---|---|---|
| **Demurrage** | a specific holder's outputs | **their** city, via the city tag (§0's bargain) |
| **`X` (§10.4)** | the protocol | **no one** — cities qualify by published condition |

#### Why farming it does not pay

The stream lands in a treasury **locked below quorum** (§7.7). An attacker generating token activity across many cities to qualify them ends up with pots they cannot spend without 20 members at 3 months' tenure each — the community they were avoiding building. Qualifying is not free either: it requires nonzero demurrage, which means actually holding value and paying 0.5%/month on it.

#### Open (G3)

~~`SUBSIDY_CAP`, `SUBSIDY_MIN_INFLOW`, and the length of the "recent period"~~ ⛔ **all three REMOVED 2026-08-22 — nothing left to size** *(the text below is the historical statement)* — ~~**now sized against `X` alone**~~ (a full equal share, 157,680,000 ÷ N per year, flat forever), not against an emission-linked figure. ⚠️ **Their names mislead now that no subsidy exists; a rename is owed.**

> **Note on the pool being fixed.** `X` divides a **fixed pool** rather than paying a fixed rate *per city*: the total is then bounded regardless of how many cities qualify, instead of scaling with a number nobody controls. It is also what makes dilution a griefing attack rather than an inflation one. ⛔ This property was inherited from `s` — see [ARCH-7](rejected-ideas.md#arch-7).

#### Alternatives considered and rejected

Four shapes lost to `s`: matching a new user's deposit, a per-city genesis endowment, minting on membership count, and minting on depositor count. **`s` itself was then removed too — but these four remain rejected on their own merits, and their shared heuristic is the most reused result in the design:**

> Every mechanism keyed on something the chain **already publishes** worked; every mechanism needing the chain to learn something about **people** failed. AGC has no identity layer by design (§14), so "how many users" is not a quantity consensus can ever obtain honestly. **Apply this test before designing the next subsidy.**

**Full record with each verdict: [`rejected-ideas.md`](rejected-ideas.md) → [ARCH-5](rejected-ideas.md#arch-5).**

### 10.4 `X` — a permanent city stream, minted alongside emission `[G3]`

> 🜃 **This mechanism is named [`Earth`](Earth-as-a-mechanism.md) as of 2026-08-22.** [`Earth-as-a-mechanism.md`](Earth-as-a-mechanism.md) is the consolidated statement — it gathers this section's tables together with §10.3's qualification rules, [`Purpose.md`](Purpose.md)'s equal-division principle, and the adversarial findings, which were spread across four files. **`X` remains the symbol for the amount; no formula changed.** This section is retained in full rather than reduced to a pointer — `ada18c2` did that refactor for Earth and silently deleted 15 §14 non-negotiables, so the consolidation is a separate, careful pass.

**Decision (2026-08-11): each year, an amount `X` equal in value to tail emission is minted and allocated across city treasuries. Miners keep 100% of the block reward — `X` redirects nothing.**

> ### ⛔ SUPERSEDED IN PART, 2026-08-28 — **`X` is PER-CITY, not a pot to divide.**
> **A city's income is FIXED at 10,512 AGC/yr and `X_total = 10,512 × N`, so `X` grows
> with the roster.** At `N = 15,000` the total is unchanged at 157,680,000.
> ⛔ **Every absolute `X` figure below is now *"at N = 15,000"*, not a constant.**
> **Canonical: [`Earth-as-a-mechanism.md`](Earth-as-a-mechanism.md) §0A.** ⛔ **`X` is the sole protocol flow to cities, permanent from day one** — it once ran alongside §10.3's bootstrap subsidy `s`, which was **removed 2026-08-21** ([ARCH-7](rejected-ideas.md#arch-7)).

From year 15 *(was year 10 under the factor-20 default; §10.5 decided 21, 2026-08-20)*, when main emission is exhausted, the rule states in one sentence: **cities collectively receive what miners receive.**

#### Why this shape works where the alternatives did not

**No security cost.** Miners are untouched, so the trade that dogged §10.3's `s` — a smaller mining reward exactly when hashrate is thinnest and §10.2 says a rented-hashrate 51% reorg is most plausible — does not arise.

**It does not compound.** `X` is a fixed *absolute* amount, so like tail emission it declines as a share of supply rather than feeding on itself:

> ⚠️ **Re-derived 2026-08-22 to include [`Fire`](Fire-as-a-mechanism-for-Foundation.md)**
> (50,000,000 every five years, from year 1). **Miner and `X` figures are unchanged;
> the total-supply column moves by exactly Fire.** Long-run detail to year 1000:
> [`economy-design-diagram.md`](economy-design-diagram.md).

| Year | Miner emission | `X` (cities) | Fire | `X` as % of that year's new supply | Total supply |
|---|---|---|---|---|---|
| 1 | 4,089,391,979 | 157,680,000 | 50,000,000 | 3.67% | 4.30B |
| 3 | 2,477,239,509 | 157,680,000 | — | 5.98% | 10.27B |
| 5 | 1,500,642,544 | 157,680,000 | — | 9.51% | 14.02B |
| 9 | 550,675,518 | 157,680,000 | — | 22.26% | 18.03B |
| **15** | 157,680,000 | 157,680,000 | — | 50.00% | 20.57B |
| 50 | 157,680,000 | 157,680,000 | — | 50.00% | 31.96B |
| 100 | 157,680,000 | 157,680,000 | — | **50.00%** | 48.23B |

⚠️ **Fire lands in years 1, 6, 11, 16 … so most rows show none.** In a Fire year the
per-year split is 157.68M / 157.68M / 50M, and `X`'s share of that year's new supply
drops to **43.1%**; averaged over the five-year cycle it is **48.5%**.

*(Updated 2026-08-20 for factor 21 — own derivation, cross-checked against §10.5. `X`'s share of supply is now visibly higher throughout, since it's an unchanged 157,680,000 against a smaller main curve — by year 15 the two are exactly equal, and stay there, because both are 157,680,000/yr forever once the main curve reaches tail. That symmetry is new at factor 21; at factor 20 miner emission never quite settles to exactly match `X` in this table's rows.)*

Supply reaches **48.23B** over a century *(⚠️ 2026-08-22: includes [`Fire`](Fire-as-a-mechanism-for-Foundation.md); 47.23B was the figure before Fire existed)* rather than the ~31.5B the main curve alone would leave (was 48.39B / 32.62B at factor 20 — a slower main curve means slightly less total supply by year 100, since more of the ceiling is still being approached rather than already tail-flat) — meaningful, but **linear and self-diluting**. Contrast a mint proportional to demurrage, which is a fixed *percentage* and therefore compounds: at 100% of demurrage the supply reaches **6.1 trillion** over the same period (this comparison is factor-independent — it is not re-derived here). That variant is rejected for exactly this reason.

#### ⚠️ It is a permanent stream, NOT a bootstrap mechanism

`X` is fixed at 157,680,000 while main emission is pouring out 4.09B in year one *(was 7.27B at factor 20 — the absolute gap shrank, so `X` is relatively less negligible early on than before)*:

| Year | `X` as % of what miners receive that year |
|---|---|
| 1 | **3.86%** |
| 3 | 6.37% |
| 5 | 10.51% |
| 9 | 28.64% |
| **15** | **100%** |

*(Updated 2026-08-20 for factor 21 — own derivation.)*

**Throughout the bootstrapping window `X` is still small, though less of a rounding error than before** — about **157,680 AGC per city per year with 1,000 qualifying cities** *(⚠️ corrected 2026-08-22: this read "about 158 AGC", which is the figure for **1,000,000** cities — a factor-of-1,000 caption error of the same class corrected in §13 on 2026-08-20. Cross-checked against [`Purpose.md`](Purpose.md) §1's table, which gives 10,512 at the full 15,000-city roster)*, unchanged, since `X` itself never moved. It only becomes significant at year 15 now, by which point a city with real activity has had four extra years to build real demurrage income.

#### ⛔ HISTORICAL — `s` and `X` once ran together `[superseded 2026-08-21]`

**This subsection recorded the 2026-08-11 decision that `s` and `X` both apply, dividing a city's life between a bootstrap and a permanent stream. `s` was removed on 2026-08-21, so there is no division left.**

**A qualifying city now receives `X` alone: 157,680,000 ÷ N per year, flat and forever** — 157,680 AGC/yr at 1,000 qualifying cities, from year one.

> ⚠️ **What the removal cost, since the figure is cited elsewhere:** a founding city at 1,000 qualifying cities drew **566,619 AGC in year one** under `s` + `X`, against **157,680** under `X` alone — a 72% reduction, falling to 9% by year 15 as `s` tapered out anyway. [`Air-as-a-mechanism.md`](Air-as-a-mechanism.md) §4 re-derives its own timing against both figures and finds it unmoved.

**Supply comes from three sources: miner emission, `X`, and [`Fire`](Fire-as-a-mechanism-for-Foundation.md)** *(⚠️ was "two sources only" until 2026-08-22, when Fire was accepted)*. `X` mints unconditionally to every roster city; Fire mints 50,000,000 every five years to the Foundation. **There is no redirect from the block reward to except — miners keep 100% of what they mine.**

**Full record: [`rejected-ideas.md`](rejected-ideas.md) → [ARCH-7](rejected-ideas.md#arch-7).**

#### ⛔ HISTORICAL — why `s` had to end when main emission ended `[moot 2026-08-21]`

**This was never a separate decision — it followed from the numbers.** A permanent `s` would have taken 10% of the security budget in perpetuity to deliver less than a tenth of what `X` already provides, permanently thinning the mining reward that §10.2 depends on to retire checkpointing. So `s` terminated with the main emission curve, around year 15.

⛔ **Moot: `s` was removed entirely on 2026-08-21** (§10.3). `X` is the only protocol flow to cities, permanent from day one, and costs miners nothing.

**Full record, including the year-by-year table: [`rejected-ideas.md`](rejected-ideas.md) → [ARCH-7](rejected-ideas.md#arch-7).**

#### Distribution — ✅ SETTLED (2026-08-11): equal division

**`X` divides equally among all ~15,000 roster cities** *(⛔ "qualifying" until 2026-08-22, when qualification was removed — [`Earth-as-a-mechanism.md`](Earth-as-a-mechanism.md) §2)*.** Every place on Earth is valued the same, so the protocol mints the same amount to each qualifying city and never ranks one against another. Qualification is unchanged — recent inflow above `SUBSIDY_MIN_INFLOW`, treasury below `SUBSIDY_CAP` — and remains a **threshold, not a ranking**. Full rationale, the per-capita consequences, and the costs: [`Purpose.md`](Purpose.md).

> **Supersedes the earlier intent** of allocation by cumulative-inflow **milestone band**, dropped because it ranks cities by throughput — the one thing `Purpose.md` §0 refuses. Full record: [ARCH-12](rejected-ideas.md#arch-12).

⛔ **DISSOLVED 2026-08-22 — qualification was removed, so `N` is the fixed roster and no attacker can inflate the split ([`Earth-as-a-mechanism.md`](Earth-as-a-mechanism.md) §2.1). Kept per §14 as the reasoning that justified the removal.** ~~⚠️ **Accepted cost — it sharpens the dilution attack above.** Under banding a junk city landed in the lowest band and drew a small fraction; under equal division it draws **a full share, identical to a thriving city**, so the worst case in the dilution table stops being a worst case and becomes the ordinary case. `SUBSIDY_MIN_INFLOW` therefore becomes the **primary** defence and must be sized against a full share rather than a fractional one. Recent-period eligibility, `k_in`, and the below-quorum lock all still apply. See [`Purpose.md`](Purpose.md) §4.

#### Who receives what — miners are not part of this split

A recurring source of confusion, so stated plainly:

| Flow | Goes to | City attribution |
|---|---|---|
| **Block reward** (mined) | the **individual miner** | **none** — a miner may live in any city; their reward is theirs personally and is never routed to a city treasury |
| **`X`** (minted) | **city treasuries** | divided **equally** among all qualifying cities |
| **Demurrage** | the payer's **own** city treasury | via the city tag ([`city-treasury.md`](city-treasury.md) §0) |

Miners keep what they mine, wherever they are. `X` is minted *alongside* the block reward and costs miners nothing — it is not carved out of their subsidy. A miner's location stays irrelevant and unknowable, exactly as §10.3 requires.

> ⚠️ **`s` is the exception, and it is the one flow that does reduce miner reward** — it redirects a share of the block reward during years 1–15 *(was 1–9 at factor 20)*. If the intent is that miners keep 100% of what they mine at all times, `s` is what would have to go, leaving `X` as the sole city funding. That remains **open under G3**; both currently run (§10.3).

#### Fair launch — a larger statement than `s`

`X` is **new supply that would not otherwise exist**. `s` redirected coins already being created; `X` creates more. For **G9**'s disclosure that is the bigger sentence — *"tail emission is effectively doubled, with half allocated to city treasuries"* — and it changes a total, which people check. Neither is dishonest if stated up front (§9.4); this one simply needs stating more carefully.

---

### 10.5 Launch announcement — the instamine defence `[G9]`

**Decision: the genesis time is announced publicly in advance, and the genesis block embeds a public, unpredictable value that postdates the announcement.** Until now "no instamine" appeared three times in these documents (§10, §13 Q9, roadmap G9) as a *commitment with no mechanism*. This is the mechanism.

#### The exposure is larger than it looks, and it needs no attacker

§10.0's curve is steep and launch difficulty is low, so the first blocks are both the most valuable and the easiest to win. Anyone mining alone — because nobody else knows the chain exists yet — takes everything, and difficulty simply falls to meet whatever hashrate is present:

| Mining alone from genesis for | Collects | Share of all AGC that will ever exist |
|---|---|---|
| 1 day | 12,662,032 | 0.07% |
| 1 week | 88,451,917 | 0.48% |
| **1 month** | **376,104,343** | **2.04%** |
| 3 months | 1,105,464,587 | 5.99% |

*(Updated 2026-08-20 for factor 21 — own derivation, factor-20 sanity-checked exactly against the figures this table used to carry. The percentages are roughly halved, not because the exposure stopped mattering, but because the same time window now buys a smaller slice of a curve that takes twice as long to pay out — the absolute AGC collected likewise halves.)*

**One ordinary laptop, alone for one month, still takes about 2% of the entire supply** — down from 4% at factor 20, but not a solved problem, only a smaller one. This does not require a well-funded adversary, and it is not primarily an attack scenario — the most likely path to it is the founder testing the chain, mining real blocks, and keeping coins that were never meant to be a stake. The early blocks are permanently public and people do check them, so the discovery is not in doubt; only the timing is.

#### Two parts, and the second is the one usually skipped

**(1) Announce the genesis time publicly, in advance, with a stated minimum notice period.** This equalises *information*: everyone who wants to mine from block 1 can. It is the whole of the fairness claim.

**(2) Make "genesis was not earlier than announced" verifiable.** An announcement on its own is a promise, and block timestamps are miner-supplied and freely backdated — so the chain cannot testify about its own origin. The fix is the one Bitcoin's genesis used with the *Times* headline, in machine-checkable form: **embed into the genesis block a recent public value that could not have been known beforehand** — a Bitcoin block hash and height is the natural choice, being unpredictable, independently timestamped, and verifiable by anyone forever.

That converts *"we promise we did not mine early"* into *"this chain provably did not exist before Bitcoin block N."* It is the same move as §9.2's platform pointer: trust a verifiable property, never an assurance.

> **This costs nothing to adopt**, because `node/params.md` already records that AGC's genesis coinbase is still Monero's `GENESIS_TX` string and must be regenerated for a true fork. The anchor should be chosen and embedded in that same pass — retrofitting it later is impossible by construction.

#### Supporting measure: starting difficulty

Set the initial difficulty against *expected* launch hashrate rather than inheriting a near-zero default. ⚠️ **This delays rather than prevents** — difficulty retargets downward within hours if hashrate is thin, so it buys a short window, not a defence. It is worth doing and worth nothing on its own.

#### What this does NOT do — stated so it is not over-claimed

- **It does not stop a well-resourced miner taking a large share on day one.** Whoever brings the most hashrate wins the most blocks; that is proof-of-work operating correctly, not a failure. Announcement equalises information, never outcome.
- **It does not stop the founder mining.** It stops the founder mining *unobserved*, which is the part that breaks the §9.4 honesty posture.
- **It does not address the front-loading itself.** 22.2% of all AGC is minted in year one regardless of how fairly the start is announced *(was 39.42% before §10.5's factor-21 decision below — still substantial)*, which keeps concentration cheap for the *whole* first year rather than only its first hours. Announcement fixes who *knows*; only the emission curve fixes how much is *there*. The lever is below.

#### The complementary lever — `EMISSION_SPEED_FACTOR_PER_MINUTE` `[G3]`

**✅ Decided (2026-08-20): `EMISSION_SPEED_FACTOR_PER_MINUTE = 21`.** The main curve ends in **year 15**, rather than year 10 at the old default — the exact row in the table below.

> ### 📏 What *"the main curve ends"* means — the canonical definition `[standardised 2026-08-21]`
>
> **THE MAIN CURVE ENDS IN THE FIRST YEAR IN WHICH EMISSION IS 100% TAIL** — the first full year where the block reward is the 600 AGC floor on every block and the main curve contributes nothing. **Every document in this repository uses this definition and no other.**
>
> The transition is gradual, so three different moments can each be called "the end," and quoting two of them side by side is how this got confused. Computed block-by-block from `base_reward = (MONEY_SUPPLY − already_generated) >> (factor − 1)` with the `FINAL_SUBSIDY_PER_MINUTE` floor, at 120 s blocks:
>
> | | factor 20 | **factor 21 ✅** | factor 22 |
> |---|---|---|---|
> | First *block* whose reward hits the floor | year 8.1 | year 13.5 | year 21.4 |
> | First *year containing* a floor block | year 9 | year 14 | year 22 |
> | **First 100%-tail year — ⬅ CANONICAL, "the main curve ends"** | **year 10** | **year 15** | **year 23** |
>
> ⚠️ **The pairing *"was year 9, now year 15"* — which appeared across several documents — mixed row 2 for factor 20 with row 3 for factor 21.** Each number was individually right; the comparison was not, and it overstated the shift by a year. **Under the canonical rule the change is year 10 → year 15: five years, not six.** Corrected repo-wide 2026-08-21.
>
> **When you need a different moment, name it explicitly** — say *"the first block at the tail floor (year 13.5)"*, never *"the main curve ends"*. Reserve that phrase for row 3. The deciding reason is not primarily the land-grab numbers this section was written to weigh (they favor 22 over 21; see below) — it is that AGC is intended to become a governance currency, a separate design thread not yet started, and the tail-emission transition is when cities collectively start receiving what miners receive, which is a natural point for that governance question to matter. The founder chose year 15 so that transition falls inside his own working lifetime — he is 32 now, 47 at year 15 — rather than choosing the factor that best answers the fairness question alone. Recorded as the reason, not just the number, so a future reader re-litigating "why 15 and not 22" has the actual constraint, not just the trade-off table.

⚠️ **This closes the factor choice, not the section.** The analysis below, comparing 20/21/22 as open candidates, is left as written — it is the record of what was weighed, not a stale draft. What the decision does make stale: §10.3's `s`-sizing table and every worked `s`+`X` example below, in `city-treasury.md` §3.5/§3.7, and in `Purpose.md`, all computed against factor 20's year-one figure (7,272,224,111). **Open follow-up, not done in this pass:** re-derive those against factor 21's year-one figure (4,089,391,979).

Announcement and emission speed attack the same problem from opposite ends, and neither substitutes for the other. The constant **was** 20 (`cryptonote_config.h:55`); at 120 s blocks that becomes a shift of 19 — every block mints `1/2¹⁹ = 1/524,288` of the un-minted remainder (§10.0). At the now-decided factor 21, the shift is 20, halving the per-block mint rate again and doubling every time constant below.

**It is a bit-shift, so it moves only in doublings, and each step exactly doubles the clock — nothing else changes.** The curve, the total and the shape are identical; only the time axis stretches. This is visible directly in the cumulative figures, and is the clearest way to reason about the choice:

| Cumulative reaches | 7.27B | 11.68B | 14.35B | 16.94B |
|---|---|---|---|---|
| **Factor 20** | year 1 | year 2 | year 3 | year 5 |
| **Factor 21** | year 2 | year 4 | year 6 | year 10 |
| **Factor 22** | year 4 | year 8 | year 12 | year 20 |

**Minted each year** (AGC, computed block-by-block with the 600/block tail floor applied):

| Year | Factor 20 (current) | Factor 21 | Factor 22 |
|---:|---:|---:|---:|
| 1 | **7,272,224,111** | 4,089,391,979 | 2,172,641,472 |
| 2 | 4,405,309,315 | 3,182,829,461 | 1,916,749,649 |
| 3 | 2,668,612,775 | 2,477,239,509 | 1,690,996,543 |
| 4 | 1,616,570,740 | 1,928,069,241 | 1,491,832,441 |
| 5 | 979,273,195 | 1,500,642,544 | 1,316,125,713 |
| 6 | 593,216,224 | 1,167,970,526 | 1,161,113,572 |
| 7 | 359,353,744 | 909,047,364 | 1,024,358,625 |
| 8 | 217,686,415 | 707,523,942 | 903,710,557 |
| 9 | 158,285,586 ⟵ *tail* | 550,675,518 | 797,272,314 |
| 10 | 157,680,000 | 428,598,254 | 703,370,274 |
| 11 | 157,680,000 | 333,583,857 | 620,527,935 |
| 12 | 157,680,000 | 259,632,858 | 547,442,695 |
| 13 | 157,680,000 | 202,075,789 | 482,965,370 |
| 14 | 157,680,000 | 162,408,363 | 426,082,129 |
| 15 | 157,680,000 | 157,680,000 ⟵ *tail* | 375,898,546 |
| 16–20 | 157,680,000 | 157,680,000 | 331.6M → 200.9M |

**Cumulative:**

| Year | Factor 20 | Factor 21 | Factor 22 |
|---:|---:|---:|---:|
| 1 | 7,272,224,111 | 4,089,391,979 | 2,172,641,472 |
| 3 | 14,346,146,201 | 9,749,460,949 | 5,780,387,664 |
| 5 | 16,941,990,136 | 13,178,172,735 | 8,588,345,818 |
| 10 | 18,428,212,105 | 16,941,988,338 | 13,178,171,161 |
| 15 | 19,216,612,105 | 18,057,369,205 | 15,631,087,836 |
| 20 | 20,005,012,105 | 18,845,769,205 | 16,941,987,439 |

> Cumulative passing the 18.45B "ceiling" at factors 20 and 21 is expected, not an error — the ceiling is where the *main curve* aims, and tail emission runs past it forever. The node's `already_generated_coins` caps there to avoid the `uint64` underflow (`blockchain.cpp:4571`), so that field stops being the true supply from **year 11** at factor 20. ⚠️ **Total supply — including §10.4's `X`, which is minted alongside emission and is not in `already_generated_coins` — crosses the ceiling five years earlier, in year 6.** Reading this table as "supply" understates it; see §15.1. Consistent with §10.4's **48.23B**-at-year-100 *(⚠️ updated 2026-08-22 to include [`Fire`](Fire-as-a-mechanism-for-Foundation.md); corrected 2026-08-21 from 48.39B — this asserted agreement with §10.4, which read 47.23B under factor 21 before Fire; the "year 6" crossing above is stated at factor 20 and ⬜ **has not been re-derived** for factor 21, which pushes it later)*.

**What each step buys and costs:**

| | Factor 20 | Factor 21 | Factor 22 |
|---|---|---|---|
| Year-one emission as a share of all AGC | **39.42%** | 22.2% | **11.8%** |
| **Main curve ends** (first 100%-tail year — §10.5's canonical definition) | year 10 | **year 15** | year 23 |
| `s` a founding city collects over its first 15 yrs *(s=10%, 1,000 cities)* | 1,921,661 | 1,805,737 | **1,563,109** — 81% |
| A year-10 city vs a year-1 city, `s`+`X` over 15 yrs each | **61%** | 64% | **73%** |

> ⚠️ **Two arguments in this comparison depended on `s`, which was REMOVED 2026-08-21 (§10.3). They are kept as the record of what was weighed, but no longer hold:** point 2 below (*"cities are not defunded, only re-phased"* — with `s` gone, slowing emission re-phases nothing, because cities receive `X` flat from day one regardless of the curve), and the *"softens §10.2's security trade"* paragraph (there is no redirect left to soften; `s` costing miners 217M vs 727M is now moot at every factor). **Neither reopens the factor-21 decision** — that was made on governance-currency timing (§10.5's header), not on either of these — but the supporting case is thinner than it reads.

**Three things follow, and the last is the one most easily missed:**

1. **The land-grab shrinks by two thirds at factor 22**, which is the whole point of pairing this with the announcement above.
2. **Cities are not defunded, only re-phased.** `s` is a *percentage* of the block reward, so slowing emission does not remove it — it spreads it. At factor 20 a city's subsidy has collapsed to the tail level by year 9; at factor 22 it is still receiving over 4× the tail level at year 15, which is when a city is actually recruiting and organising. The 15-year total falls only 19%.
3. **It substantially repairs G9's Departure 3** (§13 Q9) — the structural advantage of founding a city early, which currently has to be *disclosed* because it cannot be fixed. Slowing the curve raises a year-10 city from 61% to 73% parity (86% at factor 23). That is [`Purpose.md`](Purpose.md) §0's refusal to rank cities extended from *place* to *time*, and it is the strongest non-obvious argument for the change.

**It also softens §10.2's security trade**, which §10.3 raises but does not resolve: redirecting `s = 10%` costs miners 217M in year one at factor 22 rather than 727M, so the subsidy is far less of a drag on hashrate at precisely the moment a rented-hashrate 51% reorg is most plausible.

⚠️ **Costs and interactions, none of them free.** Slowing emission stretches the window in which the chain is young and thin, so §10.2's checkpointing stays necessary for longer — now a real commitment through year 15, not a hypothetical one. `s`'s sizing (§10.3) was computed against year-one emission and must be re-derived against factor 21's figures — see the follow-up noted above. And the choice was coarse by construction — there is no setting between 21 and 22 — which is exactly why factor 21 was chosen: it is the one candidate that lands on year 15 exactly rather than needing to be tuned toward it. **The factor itself is decided; `s`'s parameters and the rest of G3 remain open.**

#### Open (G9)

1. **The notice period.** Long enough for miners to prepare and for the announcement to propagate beyond the project's own channels.
2. **The external anchor** — which chain or beacon, and how it is committed.
3. **Starting difficulty**, per the caveat above.
4. **What happens to blocks mined during any pre-announcement testing.** Test on a throwaway chain whose genesis is discarded, or state plainly what was mined and when. Deciding this *after* launch is not available.

---

### 10.6 Percentage-of-supply emission — considered, NOT adopted `[G3, OPEN]`

**Status: analysed 2026-08-12, not adopted. It remains open under G3** — this is a recommendation with its numbers, not a closed door.

**The proposal.** After year 13, replace the fixed 315,360,000 AGC/yr (tail + `X`) with a **fixed 1.50% of current supply per year**, split equally between miners and cities as today. Year 13 is exactly the right switch point — the current regime's rate passes through 1.50% there, so the handover is seamless.

**The mechanism works.** A fixed percentage halves a dead-coin pile's share of supply on a constant 46.6-year period forever, where a fixed amount takes longer with each halving. But the hoarding argument that motivated it is the weak one: the two regimes are indistinguishable at year 20 and close at year 50. The strong argument is **scale invariance** — demurrage is a percentage while `X` is a fixed amount, so the minted floor thins forever (13.6% → 4.6% of city income by year 200).

**Why it is not adopted — the reason is about optionality, not arithmetic.** A fixed percentage is a permanent commitment made now, by people who do not yet know how AGC turns out. A fixed amount is a parameter a future hard fork can raise, by people who will have decades of data.

**Reaffirmed independently 2026-08-20:** The founder separately proposed pinning `X` alone to 0.50%, then 0.33% of supply from year 50, and **rejected the whole category on principle** — unbounded compounding, independent of the rate.

**Full record — every table, the costs, the honest governance counter, what would change the decision, and the model caveats: [`rejected-ideas.md`](rejected-ideas.md) → [ARCH-6](rejected-ideas.md#arch-6).**

### 10.7 Development / organizer-risk funding ("Foundation") — ⛔ REMOVED FROM AGC `[G9]`

> ## ⛔ FINAL, 2026-08-21: there is no Foundation in AGC.
> **The founder: *"Remove the Foundation as a mechanism completely… it should not exist in AGC at all."*** No mint, no redirect, no treasury, no multisig, no protocol-level organizer compensation. **This supersedes both partial rejections recorded below** — the transparency kill (2026-08-20) and the funding kill (2026-08-21). Those are now the record of *how* it died, not the current status.
> **✅ This RESOLVES G9's fourth departure, by decision rather than by mechanism: AGC will not have a development-funding mechanism.** That places AGC in exactly Monero's position — the CCS is explicitly off-protocol, funded proposal by proposal from voluntary donation. A defensible answer, and now AGC's answer.
> ⚠️ **The human problem does not go away and should not be described as solved.** People organizing for AGC in hostile jurisdictions still take real risk and will not be compensated by the protocol. **That is now a stated property of AGC, not an oversight.**
> **Full record of what was tried, and the transferable lessons: [`Foundation-as-a-mechanism.md`](Foundation-as-a-mechanism.md).** Kept per §14's rule so it is not re-proposed without the reasoning that killed it.

**Status: proposed 2026-08-20, attacked the same day, transparency-as-specified rejected by the founder. Recorded per §14's own rule — not re-proposed without the reasoning that killed the first shape.** The underlying goal is not rejected and stays open.

> ⛔ **SECOND REJECTION, 2026-08-21 — the FUNDING rule is now closed too, and this one was killed by arithmetic rather than by review.** The rule approved 2026-08-20 (50,000,000 base, +1,000,000 per 2,000,000,000 of total supply) would mint **168,001,000,000 AGC — 33.66% of all AGC — by year 1000**, making the Foundation a *larger* source of supply than §10.4's `X` (157.68B) and nearly the size of all mining (34.74%). The founder: *"I do not accept the Foundation's current funding mechanism. We have to figure out something new."*
> **Full record, the decomposition table, and the criteria a replacement must meet: [`Foundation-as-a-mechanism.md`](Foundation-as-a-mechanism.md) §4.9.**
> ⚠️ **The flaw was named at approval and accepted anyway** — §4.7 called it *"a percentage-of-supply mechanism wearing a step function… the same unbounded-compounding property applies, just even slower to become visible."* **The lesson generalises past this mechanism: slow is not bounded.** A rule keyed to total supply compounds because supply compounds, and that shape has now been proposed and rejected three times.
> ✅ **Not rejected:** the 70% mandatory annual discharge, which is what kept the Foundation's *standing balance* from ever becoming a capture target — it peaks in year 1 at 0.3491% of supply and declines monotonically to 0.0257% by year 1000. Keep it with whatever funding rule replaces §4.7.
> ⬜ **Reopened by implication:** *mint or redirect*. That was settled as "mint" on the assumption §4.7 was sound; a redirect cannot mint a third of the supply.

> **Full working record: [`Foundation-as-a-mechanism.md`](Foundation-as-a-mechanism.md).** This section is the terse decision record, matching how §5.9 points at [`Air-as-a-mechanism.md`](Air-as-a-mechanism.md) — the redesign options, the economic sizing discussion, and the running open-questions list all live there, not here.

**The gap it was proposed to fill.** AGC inherits **no development-funding mechanism at all** — Monero's CCS is off-protocol, and G9's fourth departure (`roadmap.md` §6) already names this as undecided rather than defaulted into. A "Foundation" was proposed to fill it, and to fund something Monero's CCS was never asked to: compensation for people who take personal risk — including state violence — organizing cities or countries to promote AGC.

**What it was.** A minted, demurrage-subject treasury, publicly transparent, controlled by a small founder multisig (initially 2-of-2) expanding over time to country-level admins, paying named individuals.

**Why the transparency requirement is the attack, not a feature of it.** Three-lens adversarial review (Jean, 2026-08-20):

- **Unmasking.** A public ledger linking a named individual, a named country, and a payout amount is not a privacy gap in an otherwise sound design — it is a target list, built to the exact specification requested. The property asked for (prove where the money goes) and the harm (a hostile government locates its highest-value dissidents) are the same artifact. No attacker action is required beyond reading the ledger.
- **Takeover.** A 2-of-2 multisig controlling an ongoing mint, under a threat model that explicitly includes state violence against the people involved, makes the two keyholders the highest-value physical targets in the whole system — no redundancy, no coercion resistance. Expanding to country admins multiplies the target list and adds an unvetted-insider vector; nothing in the proposal as stated screens a hostile state installing its own admin.
- **Purpose kill, no exploit required.** The mechanism, running exactly as specified, hands a hostile government public evidence for a "foreign-funded agents" narrative that could justify the very crackdown it exists to offset the cost of. Separately, "who deserves compensation" is not a chain-verifiable fact — a coerced or rogue signer can pay anyone, and nothing external can distinguish a legitimate payout from an embezzled or coerced one.

**Accepted by the founder, 2026-08-20.** The transparency requirement as specified is rejected. ~~Funding people who take real personal risk promoting AGC is not — that goal stays open, pending a shape that survives review.~~ ⛔ **SUPERSEDED 2026-08-21: the goal is closed too. The mechanism was removed from AGC entirely and no replacement will be sought — see this section's header.**

**What would have needed to be true for a revised version to survive — ⛔ MOOT as of 2026-08-21, there will be no revised version (see this section's header). Kept because the three criteria are reusable against any future funding proposal, not because a revision is expected:**

1. A transparency model that proves aggregate integrity — funds go where the Foundation says its mission is — **without** publicly linking a named payout to a named person. Aggregate-per-country totals with no individual line items, or disclosure to a vetted auditor rather than the public, are candidate directions, not decisions.
2. A keyholder structure with real redundancy and coercion resistance. A 2-of-2 does not survive a threat model that names state violence against keyholders specifically.
3. A vetting model for country admins that a hostile state cannot trivially satisfy by installing its own person.

**Out of remit, named rather than ignored:** the legality of operating this, the ethics of a "blood money" framing, and whether real recipients would want to be identifiable enough to be paid at all — social-layer and real-world questions, not cryptographic or consensus ones.

---

## 11. Component Inventory (build map)

### 11.1 ⛔ The G7 seam — **one gate, and it is a function Monero already wrote**

> **Drawn 2026-08-28 by the Architect, at the founder's request, BEFORE the Phase 1 revision** —
> deliberately, because *a revision done into the wrong structure gets done twice.*
>
> 📐 **The instruction this replaces:** *"one gate, not nine `TODO(G7)`s."* ⚠️ **A `TODO`
> is a note to a person. A seam is a thing the compiler enforces.**

#### The seam

```cpp
// node/monero/src/ringct/rctSigs.cpp
bool verRctCLSAGSimple(const key &message, const clsag &sig,
                       const ctkeyV &pubs, const key &C_offset)
```

⛔ **One function. One ring. One signature. Everything G7 has not proved lives inside it
and nowhere else.** AGC extends its inputs with the ring context the two new statements
need — `T[]`, the declared index `c`, `C_dem`, `C_slack`, and the ring's public epoch
tags, from which the verifier derives each `k_i`.

#### What the gate covers — and what it does not

| ⛔ **BEHIND the seam — gated on G7** | ✅ **ABOVE the seam — buildable today, ungated** |
|---|---|
| The **four-statement CLSAG aggregation**: key, amount, **city** (§4.3.4), **demurrage** (§4.3.5) | Demurrage arithmetic — `k`, the inequality (§3.2(2)). **Public integer math** |
| `D_T`, and its cofactor handling | The epoch grid and the per-output tags |
| The `mu` coefficient derivation and its hash binding | Treasury state and both published counters (§5.5) |
| | **City routing** — `treasury[c] += C_dem`. *A public index and a point addition* |
| | The uniform two-output rule (§4.3.3) — **Monero already enforces it** |
| | Decoy grouping (§4.3.7) — **wallet-side** |
| | The refresh scheduler, fee handling, the compiled roster |
| | ✅ **The `slack` range proof — a standard BP+, NOT a G7 item** |

> 📐 ***One function, one gate — and the list of things G7 does not touch is most of the
> project.*** **That is the answer to *"what does shipping actually require?"*, and it
> fits on one line.**

#### The two implementations — ✅ **ONE flag, IN-TREE** (founder, 2026-08-28)

```
AGC_RING_BINDING = CLEARTEXT     testnet only — the same relations, values in the clear
AGC_RING_BINDING = AGGREGATED    the four-statement CLSAG. Gated on G7.
```

**One flag, not two.** ⛔ **Separate gates for the city statement and the demurrage
statement would invent a distinction the mathematics does not have** — *Heiko's proof
obligation covers both together, as a single four-component aggregation argument.* **The
gate is in line with the proof.**

**In-tree, not a test-only harness.** ⚠️ The two-codebase alternative is cleaner at the
mainnet binary and **drifts** — and drift through a manual multi-hop path is precisely
the failure this project already carries at `overlay.sh` (§0.2 of
[`roadmap.md`](roadmap.md)). *One codebase, one flag.*

#### ⛔ The non-negotiable

> ***The `CLEARTEXT` path must be IMPOSSIBLE on mainnet, not discouraged.***

**A hard assertion at network-type resolution, and a test that proves the mainnet binary
refuses to construct it.** ⚠️ *This is the difference between a seam and a comment.*

#### ∎ Acceptance criteria, all checkable

1. ⛔ **The mainnet binary cannot be built or run with `AGC_RING_BINDING = CLEARTEXT`** —
   asserted, and covered by a test that fails if the assertion is removed.
2. ✅ **Nothing above the seam references `AGC_RING_BINDING`.** *Grep is the test.* If a
   second file mentions the flag, the seam has leaked.
3. ✅ **Switching the flag changes no code above the seam** — the interface is the
   contract, and everything built against it survives G7 landing **unrewritten.**
4. ⛔ **No transaction's ring may contain a member outside its declared group** (§4.3.7).

📐 **Why the seam sits here rather than somewhere AGC chose:** ***Monero drew this line
first.*** `verRctCLSAGSimple` was already the single point where a ring signature is
verified against its ring. **AGC is widening an existing interface, not introducing one**
— which is the cheapest kind of architectural change there is, and the easiest to hand an
auditor.

---

| Component | Source | Difficulty | Notes |
|---|---|---|---|
| Output/UTXO model, key images | Monero (keep) | — | Foundational — the base layer everything else sits on *(word disambiguated 2026-08-21: unrelated to the removed "Foundation" mechanism, §10.7)* |
| RingCT (hidden amounts) | Monero (keep) | — | Used for treasury + payouts |
| Stealth addresses (one-time keys) | Monero (keep) | — | Basis for Version B payouts |
| Dandelion++ (IP privacy) | Monero (keep) | — | Inherited |
| RandomX (CPU mining) | Monero (keep) | — | Inherited |
| Epoch tag on outputs (1 epoch = 1 month) | New | Low | Public field, reveals nothing |
| Demurrage accrual consensus rule (0.5%/mo) | New | ⚠️ **Medium** *(was High `[RESEARCH-GRADE]`)* | ✅ **2026-08-28: the arithmetic is public integer math (§3.2(2)) and sits ABOVE the seam.** Only the ring binding is gated — §11.1 |
| Wallet auto-refresh (re-mint, Option A: pays) | New | Medium | Background self-send; settles accrued demurrage |
| Blinded city tag | New | ⚠️ **Medium** *(was High `[RESEARCH-GRADE]`)* | ✅ **2026-08-28: the tag is a commitment; the roster membership proof is gone (§4.3.1).** What remains is the ring binding, behind the seam — §11.1 |
| Wallet→treasury demurrage send (peel-off) | New | ✅ **Low** *(was Medium–High)* | ✅ **2026-08-28: a declared public index and a point addition onto consensus state (§4.3.1, §4.3.2).** No hidden routing, no stealth receipt |
| Autonomous keyless treasury | New | **High `[RESEARCH-GRADE]`** | Consensus-enforced release |
| Verified-tick → payout authorization | New | **High `[RESEARCH-GRADE]`** | Oracle problem; §7.2 |
| One-time-key (Version B) payout | New (uses Monero stealth) | Low–Medium | Plain keypairs |
| Streamed payout over a week | New | Medium | Anti-timing-correlation |
| Min-population / pooling logic | New | ✅ **Low** | ⚠️ **RESCOPED 2026-08-28 to DECOY GROUPING (§4.3.7)** — wallet-side, standardised, **not genesis-frozen**. ~~§8.2~~ |
| Founder multisig platform pointer | New | Medium | §9.2 — re-point only; pointer is **key + transport set**, never a domain |
| Multi-transport platform discovery (clearnet / onion / Telegram / IPNS) | New | Low–Medium | §9.2 — signature-checked against the anchored key; transports untrusted |
| Multisig key rotation / membership update | New | Medium | §9.6 — heal after keyholder loss; MOST IMPORTANT for survival |
| Founder-multisig checkpointing (51% defense) | New | Low–Medium | §10.2 — block-history only; removable |
| Built-in offline city dataset | New (data + wallet UI) | Low | Shared with Aggora geo-finder |

---

## 12. Build Phases (suggested order)

> **Validate adoption first.** The single highest-leverage thing for AGC's success is **growing Aggora.org's community**, not the cryptography. A privacy coin with no native demand must find demand externally (Monero's early demand was illicit — a path AGC must avoid). AGC's advantage is built-in civic demand. Consider proving the social layer *before* sinking months into research-grade crypto.

**Phase 0 — Foundations** ⚠️ **RE-CHARTERED 2026-08-28 — this is the irreversible phase**
- Fork Monero's **current stable (pre-FCMP++)** codebase (§10.1); rebrand, set network params, genesis block, ticker (AGC).
- Stand up a working private testnet of vanilla-fork AGC.
- Bake in the offline city dataset; build the wallet city-picker UI.

> ### ⛔ Phase 0 is where the IRREVERSIBLE work lives, and it had the least planning
>
> **Everything genesis-frozen runs once and cannot be revisited.** Phase 1's epics can be
> revised whenever; ***Phase 0's constants cannot.*** **Verified state of every frozen
> item: [`roadmap.md`](roadmap.md) §4.1** — checked against the tree, not the plan.
>
> ✅ **Already in the code:** 9 decimals, `COIN`, `ATOMIC_UNITS_PER_COIN` in all three
> copies, `BLOCKS_PER_EPOCH`, `ROSTER_MIN_POPULATION`, and `agc_demurrage` linked into the
> node. *Two recorded defects turned out to be closed — the code was ahead of the plan.*
>
> 🔴 **Not in the code, and this is Phase 0's actual scope:**
>
> | | |
> |---|---|
> | ⛔ **`EMISSION_SPEED_FACTOR_PER_MINUTE` = 21** | **The tree reads `20` and `rebrand.py` has no rule for it.** *Not drift — **no delivery path exists.*** **Phase 0's first story** |
> | ⛔ **`WATER`** — the reserved coinbase index | New 2026-08-28 (§4.3.6). Consensus-critical, **must exist at genesis** |
> | ⛔ **The compiled roster** | R2 is a **15-city sample.** `N` is threshold × dataset, and **both** freeze |
> | ⛔ **Genesis coinbase tx** | `node/params.md` still records Monero's `GENESIS_TX` |
> | ⛔ **G9's four** | external anchor, notice period, starting difficulty, test-block disposition — **all still undecided** |
> | ⛔ **L2 forward-compatibility review** | ~1 hour, once, before the freeze pass |
>
> 📐 ***A constant with a decision and no delivery path is not "not done yet" — it is a
> decision the build has never heard of.***
>
> ✅ **Epic breakdown written 2026-08-28:**
> an internal planning record (not published) — **5 epics, 10 FRs.**
> ⛔ **G9 blocks exactly ONE of the five (0.3, genesis/anchor/disclosure); the other four
> are the ones with the most work in them.** *Do not let the blocked epic hold the phase.*

**Phase 1 — Demurrage core (Blend 2 + Option A, no city routing yet)**
- Add epoch tags to outputs; fix epoch length = 1 month (in blocks).
- Add demurrage accrual consensus rule (flat 0.5%/month nominal step; value = amount × 0.995^months — §3.1).
- Implement wallet auto-refresh (re-mint) that settles accrued demurrage (Option A). Validate on testnet (initially route the peeled demurrage to a dummy/burn address until Phase 2 treasury exists).

**Phase 2 — City treasury & routing** ⚠️ **RE-CHARTERED 2026-08-28 — three of four bullets are obsolete**
- ~~Design + spec the blinded city tag (cryptographer review).~~ ✅ **Largely settled** — §4.2, §4.3.1, §4.3.4.
- **Implement wallet→treasury demurrage send.** ⚠️ **Fell from Medium–High to Low** (§11) — a public index and a point addition. ⛔ **The founder moved this INTO Phase 1, 2026-08-28.**
- ~~Implement autonomous keyless treasury state + **hidden identity**.~~ ⛔ **"Hidden identity" WITHDRAWN** (§5.3). **Keyless state remains.**
- ~~Implement min-population/pooling logic.~~ ⚠️ **Rescoped to decoy grouping (§4.3.7), wallet-side, and moved out of consensus.**

> ⛔ **`[RESEARCH-GRADE — get audit]` no longer describes this phase.** What was
> research-grade about it was the oblivious credit, and that mechanism **no longer
> exists** (§4.3.1). ⬜ **What remains for Phase 2: the two published counters, the
> `k_in` gate and coarse buckets, and G14's outflow side — which is untouched.**
>
> ### 🔴 PHASE 2's EPIC BREAKDOWN IS HELD — **H-5**, raised 2026-08-28
>
> ⛔ **§4.3.1 makes the demurrage amount a commitment; `city-treasury.md` §4 publishes
> cumulative inflow as a PUBLIC INTEGER.** The aggregate `Σ C_dem = (Σa)·H + (Σr)·G` can
> only be opened by someone who knows `Σr`, **and no party does** — that is §5.1's keyless
> property and **O-2's original statement, which was recorded as *dissolved by* this very
> publication decision.**
>
> 🔴 ***The publication decision presupposes the opening it was supposed to enable.***
>
> ⚠️ **And it interacts with a ruling made hours earlier:**
> [D-8](deanonymization-review.md) was ruled `MEDIUM` on the ground that **amounts stay
> hidden.** ⛔ *Public inflow plus D-8's clustering reconstructs a running balance for a
> tracked entity — ARCH-8's forbidden object. Neither finding implies that alone.*
>
> ✅ **RESOLVED 2026-08-28 — the amounts become public.**
> ### ✅ H-5 RESOLVED 2026-08-28 by the founder — **the amounts become public**
>
> ⛔ **The trilemma is real and there is no fourth option** (searched, §3). **You may have
> any two of: hidden amounts · a readable total · no keyholder.**
>
> **The founder kept the total and kept no-keyholder.** *"For a city we don't know how much money
> is inside them. All the Air mechanism and other things would not make sense to the
> people."* ⛔ **So the amounts give.**
>
> 🔴 **And the condition that makes it safe was not visible when it was taken:**
> **`architecture.md` §4.3.7 (decoy groups) is now the load-bearing mechanism of the whole
> design.** ✅ *If rings hold: an unattributed wealth distribution.* ⛔ *If they do not:
> permanent retroactive wealth surveillance of a tracked entity.*
>
> ⬜ **[D-8](deanonymization-review.md)'s `MEDIUM` rested on "amounts stay hidden." That
> premise is now false — D-8 must be RE-MEASURED against §4.3.7, not re-argued.**
>
> **Full record: [`amount-privacy-trilemma.md`](amount-privacy-trilemma.md).**
> **Rejected: [ATP-1](rejected-ideas.md#atp-1) quantisation · [ATP-2](rejected-ideas.md#atp-2) a holder · [ATP-3](rejected-ideas.md#atp-3) hiding the total.**


**Phase 3 — Payouts `[RESEARCH-GRADE for authorization — get audit]`** ⚠️ **RE-CHARTERED 2026-08-28 — and it is now the hardest phase**
- Implement verified-tick → authorization path (start with §7.2 option (a); design toward verifier-threshold endgame).
- Implement Version B one-time-key payouts.
- Implement week-long streamed release.

> ### ⛔ Phase 3 absorbed everything Phase 2 gave up. It is where the research now lives.
>
> ✅ **What is genuinely CLEAN, checked rather than assumed:** **a payout release declares
> no city, because it settles nothing.** §4.3.1's declared-city rule applies to
> **settlements** — spends that peel demurrage — and **a treasury is demurrage-exempt
> (§6)**, so a release peels nothing. ⛔ *A global batch is many-to-many by construction
> and could not have declared one city; it does not have to.*
>
> #### ⛔ H-4 — UNSPECIFIED: what city tag does a PAYOUT output carry?
>
> Every output carries a committed city tag, and **spending declares it.** A payout output
> goes to a one-time key for a person in some city. ⛔ **No document says who sets that
> tag, or to what.** *(Found 2026-08-28, the same way H-3 was — by asking what the
> declared-city rule does at a boundary it was not written for.)*
>
> **The answer's shape is forced:** it must be **the recipient's own city**, or their
> demurrage misroutes for the life of the coin. ⛔ **And that collides with §7.3:** the
> platform **never learns the recipient's on-chain key**, so it cannot supply a tag
> either.
>
> > ✅ **Therefore the city tag must ride INSIDE the blinded credential, alongside the
> > destination key** — ***the platform signs a destination it cannot read, and that
> > destination now carries a city it also cannot read.***
> >
> > ⚠️ **Which makes R8 — threshold blind signatures — bigger, and R8 was already
> > "the hardest of the four"** (`g7-competency-profile.md`, C-4).
>
> #### ⛔ G14 is materially weaker than recorded, and BSC-4 is why
>
> **G14 hides *which treasury* a payout debited; the §7.6 global batch is its protection.**
> ⛔ **Follow a batch output one hop forward: the recipient's first spend DECLARES their
> city.** *A civic payout goes to someone doing work in their own city, so the correlation
> is near-total in practice even though it is not an identity.*
>
> ⚠️ **Not a break — a strong correlate, arriving one hop downstream.** It is
> [D-8](deanonymization-review.md) reaching the outflow side, **and it was not visible
> when D-8 was ruled `MEDIUM` on the inflow side.** ⬜ **G14 must be re-costed against
> it.**
>
> #### What Phase 3 now carries
>
> | | |
> |---|---|
> | **§7.2 the oracle problem** | consensus verifying *"4 verifiers approved task X"* — unchanged, still the phase's headline |
> | **R8 — threshold blind signatures** | ⚠️ **enlarged by H-4.** Still the hardest item in G7 |
> | **G16 — verifier eligibility** | *the only specified defence against payout-batch flooding* |
> | **G14 — batch privacy params** | `PAYOUT_POOL_MIN`, `α`, grinding-resistant entropy — ⛔ **and now re-costing against D-8** |
> | ⛔ **H-4** | the payout output's city tag — **new, unspecified, and it enlarges R8** |
>
> 📐 ***Phase 2 stopped being research-grade today and Phase 3 did not. If anything the
> gap widened — three of Phase 2's four bullets dissolved, and Phase 3 gained one.***

> ### ✅ Phases 4 and 5 — reviewed 2026-08-28, **and deliberately left alone**
>
> **Both were checked against today's decisions and neither is affected.** Phase 4 is
> multisig, key rotation, checkpointing and the public trust document; Phase 5 is audit,
> threat model and legal. ⛔ **Nothing in BSC-4, the rule change, the seam, `WATER` or the
> decoy groups touches either** — *checked by reading them, not assumed.*
>
> ⚠️ **Two carry-forwards worth stating, because they moved without these phases
> changing:**
>
> | | |
> |---|---|
> | **Phase 5's audit scope SHRANK** | Three `[RESEARCH-GRADE]` tags came off the build map today (§11). ✅ **What an auditor is handed is now: the four-statement CLSAG aggregation, R8, and the oracle path** — *not "all `[RESEARCH-GRADE]` components", which used to mean most of the design* |
> | **Phase 4's checkpointing argument is unchanged and still load-bearing** | §10.2 blocks deep reorgs **regardless of hashrate**, which is what made *"mint more to buy security"* unnecessary as an argument (🜂 Fire). **Do it before any value-bearing launch** |

**Phase 4 — Trust & resilience**
- Implement founder multisig platform pointer (re-point only, with delay).
- **Implement multisig key rotation / membership update (§9.6) — the surviving threshold can remove lost keys and add fresh ones. MOST IMPORTANT for surviving a regulatory campaign; do not ship the pointer without it.**
- Choose M-of-N (default 4-of-7), select jurisdictionally-spread keyholders, and pre-position vetted successors with a rehearsed rotation runbook (§9.6.3–9.6.5).
- Implement founder-multisig checkpointing for 51% defense (§10.2) — block-history only, removable. **Do this before any public/value-bearing launch**, since a young chain is most 51%-vulnerable early.
- Anchor verifier set to verifier keys.
- Document the trust model publicly (§9.4), including the checkpointing trust assumption, the keyholder-loss limits (§9.6.7), and the planned retirement of checkpointing.

**Phase 5 — Hardening** ⛔ **← THE FIRST RELEASE SHIPS AT THE END OF THIS PHASE**
- Full external cryptographic audit of all `[RESEARCH-GRADE]` components.
- Threat-model review against §8.
- Legal review before any mainnet/public launch.

> ### 🚀 **DECIDED 2026-08-28 (founder): the first release is the completed L1, at the end of Phase 5.**
>
> ⛔ **Phases 0–5 are one shippable thing, and nothing ships before all of them are done.**
> *"When the blockchain is full and alive and working with L1 after Phase 5, the next
> implementation would be Phase 6."*
>
> ✅ **This settles a question the plan never answered: what is release 1?** It is
> **the complete L1** — demurrage, city treasuries with public routing, payouts, the trust
> model, audited. ⛔ **Not a demurrage testnet, and not a partial mainnet.**
>
> 📐 **Two consequences worth stating, because they bind:**
>
> | | |
> |---|---|
> | ⛔ **Everything genesis-frozen must be right at Phase 0** | It is one chain from genesis to release and beyond. **There is no "we'll fix it at launch."** [`roadmap.md`](roadmap.md) §4.1 |
> | ⛔ **The audit is a release gate, not a phase activity** | Phase 5 gates release for **all** of Phases 1–4's `[RESEARCH-GRADE]` work — chiefly the four-statement CLSAG aggregation (§11.1), **R8**, and §7.2's oracle path |

---

**Phase 6 — The L2 settlement layer `[EXPLORATORY — nothing designed]`** ⬜ **AFTER the first release**
- Design and specify a **city-scoped netting pool** — the live candidate (L2-4).
- Per-user entry epochs inside the pool (L2-8) and an epoch Merkle commitment (L2-9).
- ⛔ **Answer the custody question** — the only one no cryptography solves.

> ### 🔴 REQUIRED, NOT OPTIONAL — corrected 2026-08-28
>
> **Two billion wallets × one mandatory refresh/month = 2 billion transactions/month. The
> chain does 2,575,000 — ⛔ 776× short before a single payment.**
>
> ⛔ **Every L1 lever was checked and every one fails:** 10× block size still leaves 155×
> short *(at 787 GB/yr, which nobody runs)*; yearly refresh 65× short; **decade refresh
> still short, and no longer demurrage.**
>
> ✅ **A pool of 1,000 users owes ONE refresh instead of 1,000** — *2.58M on-chain
> refreshes × 1,000 = **2.58 billion users***. ***Nothing else reaches it.***
>
> > 🔴 ***Without the L2 there is no version of AGC that serves two billion people.
> > Phase 6 is not an optimisation. It is the difference between a network of towns and a
> > world currency.***
>
> ✅ **The TIMING below is unchanged and still right.** ⛔ **But the genesis freeze review
> is now CRITICAL rather than prudent** — *one hour that decides whether AGC can ever
> scale past Monero's size.* Full statement:
> [`L2-layer-considerations.md`](L2-layer-considerations.md) §0A.

> ### ⬜ Added 2026-08-28. **Nothing here is designed, and that is deliberate.**
>
> **Full record: [`L2-layer-considerations.md`](L2-layer-considerations.md)** — nine
> candidates, seven open questions, and the reasoning for each. ⛔ **It is a record of
> thinking, not a plan.**
>
> **Why it is a separate phase after release, and not sooner:**
>
> | | |
> |---|---|
> | ✅ **The L1 is comfortable for the first phases** | It saturates between **~400,000 and ~1.2M wallets** depending on activity — *a scale AGC would call a success* ([`Monero-framework-limits.md`](Monero-framework-limits.md) T-2) |
> | ⛔ **Designing it now would repeat the project's own mistake** | *Specifying before pricing.* **Twice already this year** |
> | 📐 **And an AGC L2 is not the usual L2** | What binds is **mandatory refresh traffic — one transaction per wallet per epoch, competing with commerce for the same 300 KB.** ***A payment-batching L2 buys almost nothing; only one that pools HOLDINGS removes refresh obligations*** |
>
> ⛔ **The one thing that CANNOT wait for Phase 6, and it is on `roadmap.md` §4's freeze
> list:** *"could a city-scoped settlement layer be added later without a hard fork?"* —
> **a one-hour review of the frozen parameters, done ONCE, before the Phase 0 genesis
> pass.** ***Phase 6 is deferred; the decision not to foreclose it is not.***

---

## 13. Open Questions (decide before/early in build)

1. **Demurrage model — RESOLVED:** Blend 2 (Wörgl-style stepped) + Option A (active users pay), 6%/year as 0.5%/month, epoch = 1 month, no expiry/destruction (§3).
2. **Nominal vs effective — RESOLVED:** "6%" is **nominal monthly 0.5%** (flat 0.5% step per epoch → ~5.84% effective/yr). No adjustment to force exactly 6.00% effective (§3.1).
3. **Floor?** — apply a floor (e.g. 50% of face) so permanently-lost-key wallets don't grind toward zero (Blend 4)? (§3.2, §3.3).
4. **Min viable population per Orbit** — below which routing is suppressed/pooled (§8.2). Non-negotiable to set.
5. **Multisig M-of-N, jurisdictional spread, rotation & successors (§9.2, §9.6)** — ⚠️ **MOST IMPORTANT operational decision.** Recommended default **4-of-7** (lose up to 3 and still operate); keyholders spread across non-cooperating jurisdictions; membership-rotation built in; successors pre-positioned. Determines whether AGC survives a regulatory campaign that removes founders.
6. **Authorization endgame — RESOLVED (G5, 2026-08-10): verifier-threshold signatures.** The members drawn to review the work sign it themselves; the platform never holds money authority, so seizing, replacing or subpoenaing it cannot forge a payout (§7.2). Trust moves from "the operator will not cheat" to "a threshold of randomly-drawn established members will not collude" — which makes **G16 (verifier eligibility) load-bearing for fund security**, not just for flooding, since there is no longer a platform-side backstop that could refuse to sign obviously fake work. **R8 must be built as a threshold blind signature from the start** — several parties jointly signing what none can read — or it will need rebuilding. **Threshold: 5-of-8** — 8 verifiers drawn per task, 5 approvals complete it, so three may be absent without stranding a payout. **Partial signatures must be non-interactive**, produced independently and asynchronously and aggregated by a combiner, since requiring five people online simultaneously would break liveness; this constrains which construction G7 may choose. Verifier key registration, loss and rotation remain open as gate **G18**.
7. **Emission schedule × demurrage — G3, OPEN.** ⚠️ **A percentage-of-supply mint (1.50%/yr from year 13) was analysed and NOT adopted — §10.6.** The dilution mechanism is real but the hoarding motivation is weak (indistinguishable from the current regime until ~year 50); the strong argument is scale invariance, since `X` otherwise decays from 13.6% to 4.6% of city income by year 200. Rejected on optionality — a percentage is welded in, a fixed amount stays revisable. ✅ **The emission *speed* is decided — see §10.5** (2026-08-20): factor **21**, chosen over the open field of 20/21/22 for governance-currency timing, not the fairness numbers alone. Main curve now exhausts year 15, not year 9. It is a bit-shift, so each step exactly doubles the clock; the road not taken, 20 → 22, would have cut year-one emission to 11.8% of all AGC and repaired Departure 3 further (item 9 below) — 21 gets partway there (39.42% → 22.2%) at less cost to how long the curve stays front-loaded. Two supply flows to model together: base emission and the **§10.3 bootstrap subsidy** (a share `s` of block reward split among cities with nonzero inflow and a treasury below `SUBSIDY_CAP`). **Recommended form for the subsidy is §10.3**; open parameters are `s`, `SUBSIDY_CAP`, and the split rule. **Denomination is settled (§10.0): 9 decimals, redenominating Monero's 12**, so the ceiling reads 18,446,744,073 AGC and the tail 600 AGC/block, and every figure in these documents is computed on that basis. The emission constants themselves are unchanged atomic-unit values, so this moved no ratio. **Six** alternatives were considered and rejected — per-user matching mint, genesis endowment, membership-attested mint, depositor-count mint, the **§5.7 growth bonus** (unfair to small cities: identical relative achievement paid 1,000× more in a large city), and **§5.8's cumulative milestones** (size-neutral and sound, but carrying vesting state, crossing heights and four tuned parameters for a 5,550,000 lifetime maximum per city). See §10.3 for each reason and the heuristic that predicts them; §5.7 and §5.8 for the removal records, which retain the reusable analysis — chiefly that supply impact must be measured as an **annual rate**, not a lifetime total.
8. **Urgent-payout path?** — accept week-long stream for all, or offer a faster, weaker-privacy option for urgent cases (§7.5).
9. **Fair launch — G9, OPEN.** Confirm and commit publicly: **no premine, no instamine, no founder or developer block-reward cut.** All three hold under the current design.
    > ✅ **"No instamine" now has a mechanism — §10.5 (added 2026-08-12).** Announce the genesis time publicly in advance, and embed in the genesis block a recent unpredictable public value (e.g. a Bitcoin block hash + height) that postdates the announcement. Block timestamps are miner-supplied and backdatable, so the chain cannot testify about its own origin — the anchor is what makes "we did not mine early" verifiable instead of merely claimed. It must be embedded when the genesis coinbase is regenerated (`node/params.md`), because it cannot be retrofitted. **This is the cheapest item under G9 and the easiest to lose by default:** the likeliest breach is not an attacker but the founder testing the chain and keeping real coins — one laptop alone for a month is **4.04% of all AGC**. Open: notice period, choice of anchor, starting difficulty, and what happens to any pre-announcement test blocks.
    > ⛔ ~~**Departure 1 — emission is not 100% mined.**~~ **GONE — `s` was removed 2026-08-21 (§10.3).** *"Miners keep 100% of what they mine" is now true with no exception*, and there is no early redirect to disclose. Recorded identically in [`roadmap.md`](roadmap.md) G9 (*"TWO departures must be disclosed"*) and [ARCH-7](rejected-ideas.md#arch-7) (*"with `s` removed this departure is gone entirely"*); ⚠️ **this section was the last place still listing three, and is corrected here 2026-08-22.** Original text, kept per §14: *"§10.3 redirects a share `s` of the block reward to city treasuries. That passes all three commitments above and enriches nobody, but a reader who takes 'fair launch' to mean 100%-to-miners will feel misled if it surfaces later. Say it up front (§9.4)."*
    >
    > ⚠️ **Departure 2 — total supply exceeds Monero's, from TWO minted streams.** *(⚠️ Updated 2026-08-22: a second stream was added — see [`Fire-as-a-mechanism-for-Foundation.md`](Fire-as-a-mechanism-for-Foundation.md).)* **(a)** §10.4's `X` — the [`Earth`](Earth-as-a-mechanism.md) mechanism — mints an *additional* amount equal to tail emission each year for city treasuries. **(b)** **Fire** mints **50,000,000 AGC every five years** into the Foundation, whose unused balance decays to miners: **+3.02% of total supply by year 1000** *(this is the **increase** Fire causes — the right measure for a disclosure. Fire's **share** of minted supply is 2.93%; both are canonical in [`Fire`](Fire-as-a-mechanism-for-Foundation.md) §1)*, bounded and convergent rather than compounding. **Both must be disclosed** — a reader who checks totals against Monero will find them, and finding an undisclosed second mint later is exactly the harm this departure list exists to prevent. Unlike `s`, this **creates coins that would not otherwise exist**, so it changes a total — and totals are the first thing anyone checks against the Monero comparison AGC's positioning invites.
    >
    > ⚠️ **Departure 3 — founding a city early is structurally advantaged.** This one is easiest to miss and worst to be caught by, because nothing in the design states it. §10.0's curve is steep, so the §10.3 subsidy is worth far more to a city that exists early:
    >
    > > ⚠️ **The funding half of this departure died with `s` (2026-08-21), and the table below is HISTORICAL.** `X` is **flat forever** — 157,680 AGC/yr at 1,000 qualifying cities in year one and in year five hundred — so there is no longer any year-of-founding advantage in what the protocol *pays* a city. **What survives is the compounding, not the money:** an early city reaches §7.7's 20-member quorum sooner and starts spending sooner, and §10.0's steep curve still advantages early *miners*. ⬜ **Whether that residue still meets G9's disclosure bar is an open call and has NOT been made here** — the table is left in place rather than deleted, because deleting a disclosure obligation is not a documentation edit.
    >
    > | Founded in year | Subsidy over its first 15 years | vs a year-1 city |
    > |---|---|---|
    > | 1 | 4,171 | 100% |
    > | 3 | 3,475 | 83% |
    > | 5 | 3,066 | 74% |
    > | 10 | 2,662 | **64%** |
    >
    > *(1,000,000 qualifying cities, `s`+`X` combined; illustrative — updated 2026-08-20 for the factor-21 decision, own derivation via block-by-block simulation.)*
    >
    > ⚠️ **Correcting this table surfaced a pre-existing caption error, unrelated to the factor-21 change: it was always computed at 1,000,000 cities, not the "1,000 qualifying cities" the caption claimed** — the old figures only reconcile against city-treasury.md's other worked tables (which genuinely do use 1,000) at 1,000× smaller. Left corrected here rather than silently reproduced. **A second issue found, not fixed:** the old "885 AGC in year 1 against 158 from year 9 — 5.6×" line compared `s`+`X` (year 1) against `X` alone (year 9's tail-adjacent value) — not a like-for-like annual rate. The like-for-like comparison, `s`+`X` at both points, at the same 1,000,000-city basis: **567 AGC in year 1 against 173 from year 15 — 3.3×.** Both of these were latent before this session; flagging for Heiko rather than treating as settled.
    >
    > A city founded in year 10 now collects 64% of what a year-1 city does over the same span of its own life (was 57% at factor 20) — the parity gap narrows, but is not closed, and it still compounds with §7.7: an early city reaches quorum sooner and starts spending sooner.
    >
    > **This is defensible** — early adopters carry the risk of an unproven chain, and every emission curve rewards them. **It is not defensible undeclared.** State it plainly rather than letting a city founded in 2035 discover it.
    > **And a second gap:** Monero funds development through the Community Crowdfunding System, which is *not* part of the protocol. AGC inherits **no development funding mechanism at all**. Decide it deliberately rather than defaulting into having none.
10. **51% defense — RESOLVED:** founder-multisig checkpointing at launch (block-history only, removable), NOT masternodes/ChainLocks. Long-term path (retire vs. revisit ChainLocks) decided later as hashrate matures (§10.2).
11. **FCMP++ forking — RESOLVED:** fork current stable pre-FCMP++ base; merge FCMP++ later once live + audited on Monero (§10.1).
    > **Re-examined 2026-08-21 against the young-chain cold-start argument, and the decision STANDS.** Full record: [`FCMP-and-launch-anonymity.md`](FCMP-and-launch-anonymity.md). At cold start FCMP gives *all N* outputs where RingCT gives 16 — but on a young chain N is small either way, and the actual cold-start fixes (§8.2–§8.3 there) work identically under RingCT. Launching on code Monero itself marks *"Draft (not ready)"* is not justified by it.
    > ⚠️ **But one argument for the merge that §10.1 does not make, and it raises the priority:** FCMP **eliminates decoy selection entirely**, so [`deanonymization-review.md`](deanonymization-review.md) **D-4** — *universal refresh distorts the decoy age distribution*, MED-HIGH, needs G7, no other answer — **cannot arise under it.** AGC has a stronger reason to want FCMP than Monero does, because demurrage actively degrades the decoy plausibility RingCT depends on. §10.1 calls the merge *"a pure bonus"*; it is really the structural fix for a live finding. ⬜ **The merge trigger has no owner** — nobody watches Monero's milestone.
    > ⛔ **REJECTED alongside it — synthetic / "dummy" output padding, in every custody form.** Proposed to inflate the day-one anonymity set. It fails on construction, not on cost, and the reasoning is recorded so it is not re-proposed: spending requires a key image, which requires the spend secret (`cryptonote_format_utils.cpp:290`), so either **(a)** nobody holds the keys and the dummies can never be refreshed — making them a permanently filterable class on a chain where §3.2(3) mandates refresh, so an adversary discards them and every real output is identifiable by *not* being among them; or **(b)** some entity holds them and can **rule out 99% of the anonymity set, deanonymising every real user by elimination** — the highest-value coercion target the design could construct, and [`city-treasury.md`](city-treasury.md) §1's *"a holder is an attack surface"* verbatim; or **(c)** consensus moves them keylessly, and *"anything consensus must identify, an observer can identify"* (§5.4) returns you to (a). It would also breach **G9** (genesis-allocated state), and consume the measured **~~~3.5M~~ output ceiling** ⛔ *(re-derived 2026-08-28 — that ceiling was set by the now-deleted membership proof; the cap is throughput-bound, ≈1.29M wallets at one payment/month, `Monero-framework-limits.md` T-2. **The objection to dummy padding survives and is stronger: padding now consumes the same block space real users need**)* set by per-output membership-proof verify × mandatory refresh (75 ms; [`Block-size-constraints.md`](Block-size-constraints.md) §4 — and that cap prices **one** proof per output when a transaction carries four, so it is optimistic).
    > **The general rule, worth keeping past this proposal: cover traffic is only cover if nobody can distinguish it from real traffic — *including whoever generates it.*** Synthetic anonymity sets always relocate the question to "who knows which members are fake," and that party becomes a total-deanonymisation capability.
    > ⛔ **REJECTED — "encourage more churning to grow the anonymity set."** Raw output count `N` is not the anonymity set; the set is *plausible* candidates. Uniform churn **compresses the age distribution** (**D-4**), raising `N` while degrading every member of it, and AGC already mandates this traffic (**D-2**, HIGH). More of it is worse, not better, and the same holds under FCMP.
12. **Checkpoint cadence & retirement trigger** — how often to checkpoint, and at what hashrate level to retire checkpointing (§10.2). Decide during Phase 4.
13. **Treasury transparency — RESOLVED (revised 2026-08-10):** each city publishes **two** monotonic counters — cumulative demurrage **inflow** and cumulative **outflow** — both batched over 5-day windows (3600 blocks; `BLOCKS_PER_EPOCH` = 6 × window), inflow gated on `≥ k_in` deposits. **The spendable balance (`inflow − outflow`) is therefore public.** Individual payout amounts remain hidden, protected by batching rather than by non-publication — on the outflow side by the §7.6 global payout batch, since the outflow counter itself cannot be gated ([`city-treasury.md`](city-treasury.md) §4.2.1).
    > **This revises an earlier same-day decision** that published inflow only and forbade any outflow read path. Reversed because a city cannot govern a fund whose balance it cannot see, because the inflow-only design did not survive social-layer loss, and because publishing outflow **dissolves O-2** (§5.4) — the live blocker before R6. The privacy cost is recorded, not minimised, in [`city-treasury.md`](city-treasury.md) §5.4.
    >
    > **Open sub-questions:** `k_in` (suggested 5–10, tune with G1), and the payout-batch parameters of item 17 (gate **G14**).
14. **Demurrage on the city treasury — RESOLVED: exempt.** Treasuries do not pay demurrage. The alternative (decay the treasury, distribute to residents) is blocked twice over: paying "residents" requires enumerating them, which the chain cannot do without breaking the §1.2 wall — and `membership.rs` deliberately proves *some* roster city, not *which* — and city membership is self-declared and unverified (§6), so per-wallet shares would be Sybil-farmed. Exemption is safe because deposits are one-way (§5.1): value cannot be parked and retrieved. **Accepted cost:** an explicit exception to "demurrage applies to everyone," and stagnant-city dead capital is not solved (G12). See [`city-treasury.md`](city-treasury.md) §6.
15. **Cross-city value flow — RESOLVED: forbidden.** Value raised by one city never becomes value spendable by another; a resident's bargain is that their fee funds *their* community. ⚠️ **This contradicts §8.2 pooling as specified and as implemented in `reference/treasury/`** — unresolved, gate **G13**, blocks finalizing R5. See [`city-treasury.md`](city-treasury.md) §0, §2.1.
16. **Recipient privacy — RESOLVED (revised 2026-08-10): blind credentials over pre-registered commitments (§7.3).** The social layer never learns the recipient's on-chain destination. A **work key `W`** travels with the *bid* and is bound **immutably** on allotment — wallet-held, never on-chain, never the destination — so issuance requires a signature only the wallet can produce, and a stolen login is not enough (§7.3.1). Binding at bid time leaves no window between allotment and registration. The wallet pre-registers commitments during ordinary refresh traffic; at approval the platform **blind-signs** a credential without seeing the commitment or the destination; the worker later claims on-chain over a fresh onion circuit with a zero-knowledge presentation that **binds the destination into the proof**. Replaces "Version B — hand `Q` to Aggora", whose protection was operator policy rather than architecture, and which open-sourcing cannot fix (published code is auditable, executed code is not; more instances means more operators positioned to log).
    > **Why not simpler variants:** the platform must not generate the keypair (it would know the private key and could spend every payout); a private key must never be submitted on-chain (a public broadcast medium — ownership is proved by signing); consensus cannot query the platform (nodes validate offline, an external call forks consensus); and registering *at allotment* re-creates the very timing link it removes.
    > **Why anonymous credentials, not plain blind signatures:** three independent requirements converge — non-malleability (a bearer token in the clear is front-runnable by any mempool observer), hidden amount (plain blinding makes the denomination public), and city attribution without pinning a city to an output.
    > **Residual attack:** wallet compromise. The work key narrows theft from *whoever can log in* to *whoever holds the wallet* — the strongest bound available, since AGC has no identity layer by design (§6). A compromised account can still *block* a task by winning the binding, but that is denial of service rather than theft; the binding is immutable and **re-allotment is the recovery path**, so a poisoned task is repaired by governance rather than stranded. **The chain plays no part in this** — `W` is never on-chain and consensus has no notion of identity.
    > **Accepted cost:** `[RESEARCH-GRADE]`, needs **G7** and a reference crate (**R8**); and **unlinkability implies irreversibility** — a stolen credential yields an anonymous, untraceable claim with no clawback. Disclose alongside §9.4. Registration economics are gate **G15**.
17. **Platform pointer format — RESOLVED:** platform **public key + unordered transport set** (clearnet, onion, Telegram, IPNS, …), never a domain name. Attestations trusted by signature, not by origin. Transport changes are free and instant; key rotation is multisig-gated and delayed (§9.2, §9.3, §9.5). Open sub-question: how transports are *published* — on-chain list vs. signed bundle discoverable off-chain — decide during F4.
18. **Payout batching — RESOLVED: one global pool, random subset, with a timeout (§7.6).** Every approved payout from every city treasury waits in a single chain-wide pool. A normal release draws a **random subset** of at least **`PAYOUT_BATCH_MIN = 7`** payouts and leaves the rest pending, so an observer cannot tell whether a given payout is in this batch or still waiting; any payout reaching `PAYOUT_BATCH_TIMEOUT` in age is force-released regardless, which means **7 is a floor on the normal path, not a guarantee**. A recipient's anonymity set becomes the whole batch rather than their own city's payout count — five cities paying 3/10/7/4/1 people give a set of **25** for everyone instead of sets of 3, 10, 7, 4 and **1**, protecting the single-payout city, the most exposed case in the design. No value crosses a city boundary (§13.15); only timing and packaging are shared.
    > **This also closes the attribution question (formerly gate G14).** The batch simply never records which output came from which treasury, so attribution is hidden *by omission*: consensus verifies that per-city debits sum to the batch's output commitments (a homomorphic check Monero already performs) and that each debit is within that city's public balance (integer comparison). The `[RESEARCH-GRADE]` one-of-many construction that oblivious attribution would have required is **unnecessary — R5 gains no new research-grade component.**
    >
    > **Rejected:** withholding payouts until *N tasks* are approved, as a lever to make workers pressure each other. It corrupts the verifiers — a verifier with a payout pending in the same pool is paid sooner for approving sloppy work (§7.6). Batching is a privacy mechanism only.
    >
    > **Batch composition** biases toward city diversity (~20% target per city) as a **soft preference**, never a hard cap — a cap would be anti-correlated with the threat, since honest payouts cluster by city while attacker payouts spread freely, and it would collide with the timeout (§7.6.2).
    >
    > **⚠️ Not addressed:** the *n−1* flooding attack (§8.1 vector 10). Six manufactured payouts isolate a victim in a batch of 7 at roughly the cost of fees. Cities cannot be faked — the roster forbids it — but city *membership* is deliberately unverified (§6), so a real low-activity city serves just as well. Subset selection and the diversity preference mitigate without fixing it; the correlated defence is economic.
    >
    > **Latency:** approval → full funds is capped at **7 days** — 2.5 days worst-case pool wait + 4.5 days streaming (§7.6.3). The treasury is debited at **release**, not approval; debiting at approval would move the outflow counter once per payout and violate §14.
    >
    > **Draw:** age-weighted with a deliberately **flat** curve — `weight ∝ 1 + α·(age / PAYOUT_BATCH_TIMEOUT)`, `α = 1` suggested, so the oldest entry is at most 2× as likely as the newest. Privacy is preferred over drain speed; the cost is a longer, higher-variance wait. A max-age trigger fires a full draw, never a solo release (§7.6).
    >
    > **Open (G14):** `PAYOUT_POOL_MIN` (must exceed 7, and low enough that releases are frequent relative to the 2.5-day timeout — see §7.6.4), `α`, and a grinding-resistant entropy source for the subset draw. **Required consequences:** shape-identical streaming (§7.5.1) and the verifier conflict-of-interest rule (§7.6.1).

---

## 14. Non-Negotiables (do not silently undo)

- The **wall** between Aggora pseudonyms and AGC wallets (§1.2, §6, §7.3).
- **AGC has no identity layer, anywhere, and must never acquire one.** No phone verification, no email verification, no KYC, no device attestation tied to a person — nothing that anchors a pseudonym to a real-world identifier. This is not incidental: §6 chose a local city dropdown over an Aggora lookup for this reason, §7.3's whole construction assumes it, and G16 resists Sybils with **tenure** precisely because identity is unavailable. Removing it would not "add a check" — it would invalidate the reasoning behind several decisions at once.
  > **Rejected, and likely to be re-proposed (2026-08-10):** verifying a phone number and issuing a one-time code the wallet consumes, as Sybil resistance. It creates `phone → pseudonym → wallet`, and **"only once" does not help** — a single linkage is permanent and applies retroactively to every output that wallet ever makes. It is the same failure §7.3 was written to eliminate, with a stronger identifier. Worse, verification makes Aggora an **identity database** independently of how the code is handled: a seized platform would yield a list of real people using a privacy coin, inverting §0's legal exposure from a compliance question into a danger to users. And it buys little — bulk SMS-verification numbers are cheap, while it excludes people with no phone, shared phones, or ID-gated SIMs. **High liability, weak resistance.** If tenure ever proves insufficient, the fallback is a *blind-signed* personhood token (the R8 primitive), which severs wallet↔phone cryptographically — but even that leaves the platform holding phone numbers, which no cryptography removes.
- **The social layer must never learn a recipient's on-chain destination** (§7.3). Entitlement is carried by a blind-signed credential over a pre-registered commitment; the platform signs values it cannot read. This replaces the former "THE ONE RULE" — which asked operators *not to store* `Q` — with a design where there is nothing to store. Any change that routes a destination key through the platform reverts it.
- **Founder multisig cannot spend treasury funds** — re-point + checkpoint only (§9.1, §10.2). Checkpointing vouches for block history, never moves money.
- **The platform pointer is a key + a set of transports, never a domain name** (§9.2). Attestations are trusted by *signature*, not by where they were fetched. Losing a transport must always be free to route around; only rotating the key may be slow and multisig-gated.
- **Keyholder loss survivability** — `N−M` gap, jurisdictional spread, built-in key rotation, and pre-positioned successors (§9.6). The multisig must be able to *heal* after losing keyholders, or a regulatory campaign can permanently freeze the platform pointer. Treasuries are never at risk; the migration ability is.
- **Min-population protection for small cities** (§8.2). ✅ **Its *pooling* mechanism is SUPERSEDED, not under review** — resolved 2026-08-12 ([`city-treasury.md`](city-treasury.md) §2.1): **every roster city hosts its own treasury**, no population tier, and value is never routed to a neighbour, so §0 holds without exception. `ROSTER_MIN_POPULATION` (**40,000**) sizes the roster and gates nothing. The crowd a small city needs comes from **O-1**, **`k_in`** and the **§7.6 global batch** — none of which move value. *(Corrected 2026-08-21: this entry still read "under review against G13", contradicting §8.2 of this same document, which marks the pooling proposal struck through and superseded.)*
- **Value never crosses city boundaries** — demurrage raised by a city never becomes value spendable by *another city* ([`city-treasury.md`](city-treasury.md) §0). No mechanism may move it to another city's treasury.
  > ⚠️ **NARROWED 2026-08-12 by §5.9, deliberately and with the reason stated.** The rule as written barred any leak across the boundary, because §0's justification is that *"a resident's incentive to accept demurrage at all is that it funds their community; any leak breaks that bargain and turns the fee into an ordinary tax."* **The Air drain (§5.9) removes value from a city permanently** — balance above a cap, ~2%/yr, to miners, and only from cities that have demonstrated they can spend. It is not a *cross-city* flow (miners are not a city, and §10.3 keeps their location unknowable), so no city ever gains at another's expense and the ranking `Purpose.md` §0 refuses is not reintroduced. **But it is a leak, and calling it compatible would be false.** The invariant now reads: *no city's value may become another city's value* — strictly weaker than *no value may ever leave*. Accepted because the alternative, recorded in [`city-treasury.md`](city-treasury.md) §6.5/§6.5.1, is that treasuries absorb up to **100%** of a city's holdings and sterilise them permanently.
- **City treasuries are demurrage-exempt** ([`city-treasury.md`](city-treasury.md) §6) — reversing *that* requires solving identity without breaking the wall, which has no solution. ⚠️ **Exempt from demurrage is not the same as untouched**: §5.9 drains balance above a cap to Air. Do not read one as implying the other.
- **The Air drain (§5.9) has three rules that must not be silently undone** — full statement in [`Air-as-a-mechanism.md`](Air-as-a-mechanism.md):
  1. **It is gated on a city having spent.** A city whose cumulative outflow counter has never moved is exempt entirely. A below-quorum city *cannot* pay out by design (§7.7), so its accumulation is a **lock, not hoarding** — draining it would export residents' money rather than return it, converting *frozen* into *confiscated*. Removing the gate is not a parameter change; it changes who the rule takes from.
  2. **Air is a mechanism, never a city.** No roster entry, no share of `X` or `s`, no quorum, no members, no governance, no key, and no wallet may tag to it. As a city it would draw an equal share of `X` alongside a village and hand the largest pot in the system to a 20-member quorum. **A pipe, not a place.**
  3. **Air's payout must never touch `already_generated_coins`.** It moves existing coins, and that field is what §10.0's reward curve is computed *from*, so counting it as emission would corrupt the supply schedule. Supply is unchanged by the drain.
- **No published quantity may ever advance on a single payout.** Any counter, RPC, index or event that moves **per-payout** rather than **per-gated-window** exposes that payout's exact amount by differencing, and Aggora's public payee list supplies the name. Per-window aggregation is the only thing standing between a public balance and a deanonymised recipient. Treat *"make the balance live"* or *"emit an event per payout"* as a violation of this list, not a feature request. Full statement: [`city-treasury.md`](city-treasury.md) §4.4.
  > ✅ **RESTORED 2026-08-21, and the provenance is now settled by evidence, not memory.** Added to this list **2026-08-10** in `d2c2ee8` — exactly as `city-treasury.md` §9's amendment table records — and **deleted 2026-08-12** in `ada18c2`, *"docs: extract Air into Air-as-a-mechanism.md"*: a refactor about a different topic, 13 insertions against **191 deletions**, which removed **15 non-negotiables** of which only 3 were Air's. **Lost in a refactor, not dropped on purpose.** The earlier concern that this might be a deliberate removal being resurrected is **disproven**.
  > ⚠️ **Not a contradiction with §5.5 / `city-treasury.md` §4.2.1**, which notes a city whose share of a batch is a single payout does move its counter by exactly that amount. The rule governs **granularity of the mechanism** (per-window, not per-payout); that case is a per-*window* advance which happens to contain one payout, and §4.2.1 justifies it separately.
  > ⚠️ **Not a contradiction with §5.5/`city-treasury.md` §4.2.1**, which notes a city whose share of a batch is a single payout does move its counter by exactly that amount. The rule governs **granularity of the mechanism** (per-window, not per-payout); that case is a per-*window* advance which happens to contain one payout, and §4.2.1 justifies it separately. Same information leak, different question.
- **Hidden amounts + hidden city node + streamed payouts** must all hold together; partial defenses leave a crack (§8.3). **Amended 2026-08-10 (§5.5), twice:** hidden-city-node is now relaxed **in aggregate on both sides** — per-city cumulative inflow *and* outflow are public, batched and gated. **Individual** payout amounts, one-time `Q`, and streamed payouts are unchanged and remain non-negotiable. §8.3's worked example must be re-run against §7.6 global batching: its anonymity claim now rests on the batch, not on outflow being unpublished.
  > ⚠️ **RESTORED 2026-08-21.** Silently deleted 2026-08-12 by `ada18c2` (*"docs: extract Earth into Earth-as-a-mechanism.md"*) *(commit message quoted verbatim; that mechanism is today's **Air** — see [`Air-as-a-mechanism.md`](Air-as-a-mechanism.md))* — a refactor about a different topic that removed **15 non-negotiables**, only 3 of which were Air's. Text is the 2026-08-10 original from `d2c2ee8`, unmodified. Found by `git log -S`, not by reading.
- **Payouts release from one global pool, never per city** (§7.6). The batch *is* the recipient anonymity set; per-city batching sizes it by the city's own payout count and is smallest exactly where §8.2 says the crowd is thinnest. The release trigger must always retain a **timeout** — a count-only threshold lets one abandoned task freeze every other payout indefinitely, which is a denial-of-service vector, not an inconvenience.
  > ⚠️ **RESTORED 2026-08-21.** Silently deleted 2026-08-12 by `ada18c2` (*"docs: extract Earth into Earth-as-a-mechanism.md"*) — a refactor about a different topic that removed **15 non-negotiables**, only 3 of which were Air's. Text is the 2026-08-10 original from `d2c2ee8`, unmodified. Found by `git log -S`, not by reading.
- **Nobody may verify a task while holding a payout pending in the current pool** (§7.6.1). Batching gives a pending verifier a financial incentive to approve sloppy work, because filling the pool releases their own money sooner. Verification independence is what §9.1 relies on to keep fund release honest.
  > ⚠️ **RESTORED 2026-08-21.** Silently deleted 2026-08-12 by `ada18c2` (*"docs: extract Earth into Earth-as-a-mechanism.md"*) — a refactor about a different topic that removed **15 non-negotiables**, only 3 of which were Air's. Text is the 2026-08-10 original from `d2c2ee8`, unmodified. Found by `git log -S`, not by reading.
- **Payout batching is a privacy mechanism, never a behavioural lever** (§7.6). Making payment conditional on other people's tasks completing aims the system's strongest incentive at verifier laxity.
  > ⚠️ **RESTORED 2026-08-21.** Silently deleted 2026-08-12 by `ada18c2` (*"docs: extract Earth into Earth-as-a-mechanism.md"*) — a refactor about a different topic that removed **15 non-negotiables**, only 3 of which were Air's. Text is the 2026-08-10 original from `d2c2ee8`, unmodified. Found by `git log -S`, not by reading.
- **Every cumulative counter is `u128`, never `u64`** (§5.5). Cumulative inflow and outflow are *flows*, not stocks — the same coins are demurraged monthly forever, so they exceed total supply. A dominant city wraps a u64 counter in ~34 years, making the published balance meaningless. The supply is the u64 ceiling in atomic units, not an economic choice — 18,446,744,073 AGC at AGC's 9 decimals (§10.0) — so it is not a limit AGC inherits safely. Amounts and outputs stay `u64`; only counters widen. **Full policy: §15 — ✅ BINDING for §15.1/§15.2's counter widths as of 2026-08-21 (independently reviewed; wrap figures reproduced: 50% of supply wraps a `u64` counter in 34.3 years). Only §15.2's `spendable balance` classification stays provisional, pending F3 code that does not yet exist.** The `u128` counter rule in this bullet is unchanged and remains non-negotiable; what is draft is §15's wider classification. Its rule is **`u64` only where a protocol rule enforces a 64-bit bound (a range proof on a single amount); every *sum* of amounts is `u128`.** ⚠️ Do **not** justify a `u64` by "value cannot exceed `MONEY_SUPPLY`" — under tail emission the coin count passes that ceiling — **year 6** counting §10.4's `X`, year 11 for miner emission alone — and rises forever, so sums have no `u64` bound at all; the **spendable balance `inflow − outflow` is therefore also `u128`** and must not be narrowed. Two further requirements are easy to miss: a `u128` that is stored, serialized or hashed is written as **two `u64` halves through Monero's existing varint / `SWAP64LE` machinery** — never as a raw `unsigned __int128`, since `write_varint`'s `std::is_integral` gate silently changes answer between `-std=gnu++` and strict `-std=c++` mode, and the type does not exist on MSVC — and widening a type **invalidates every bound check that depended on its old width**: concretely, `already_generated_coins` must stay `u64` capped at `MONEY_SUPPLY`, because that cap is what stops `MONEY_SUPPLY − already_generated_coins` wrapping and resetting the reward to the genesis rate of 35,184.37 AGC/block — 58.64× the tail, permanently.
  > ⚠️ **RESTORED 2026-08-21.** Silently deleted 2026-08-12 by `ada18c2` (*"docs: extract Earth into Earth-as-a-mechanism.md"*) — a refactor about a different topic that removed **15 non-negotiables**, only 3 of which were Air's. Text is the 2026-08-10 original from `d2c2ee8`, unmodified. Found by `git log -S`, not by reading.
- **AGC wallets have no persistent identifier, and must never acquire one** (§3.4.2). Every output goes to a fresh one-time stealth address; nothing links a wallet's transactions to each other. **Inventing a wallet id *is* the deanonymization** — the storage location is irrelevant, and a parallel or side chain is the *worst* place for it, being permanent, replicated and unerasable. Note demurrage is not merely correlated with wealth but solves for it exactly: `V = 200 × ` one month's payment, with the epoch tag public. **Standing test:** *does the proposal need a persistent wallet identifier, or a third party to verify a per-wallet quantity? Then it has already lost* — see §3.4.1 for the worked case.
  > ⚠️ **RESTORED 2026-08-21.** Silently deleted 2026-08-12 by `ada18c2` (*"docs: extract Earth into Earth-as-a-mechanism.md"*) — a refactor about a different topic that removed **15 non-negotiables**, only 3 of which were Air's. Text is the 2026-08-10 original from `d2c2ee8`, unmodified. Found by `git log -S`, not by reading.
- **The wallet's demurrage ledger is information, never entitlement** (§3.4). The wallet shows a user what they have paid; that figure is computed by software the user controls and is therefore trivially forgeable. It must never become an input to reputation, city standing, verifier or bidding eligibility, quorum, subsidy qualification, or any on-chain rule — the moment it confers entitlement it is a claim worth forging, at zero cost. **Consensus must never verify it either:** doing so requires linking a user's outputs (destroying the unlinkability stealth addresses exist to provide) and would publish `holdings × time` as an exact, permanent wealth disclosure — while also defeating `k_in`, since verifiable individual contributions can be subtracted from a small city's published total.
  > ⚠️ **RESTORED 2026-08-21.** Silently deleted 2026-08-12 by `ada18c2` (*"docs: extract Earth into Earth-as-a-mechanism.md"*) — a refactor about a different topic that removed **15 non-negotiables**, only 3 of which were Air's. Text is the 2026-08-10 original from `d2c2ee8`, unmodified. Found by `git log -S`, not by reading.
- **Research-grade components get audited before mainnet** (top-of-file warning).
- **Honest "not trustless" positioning** to users (§9.4).

---

## 15. Integer Width Policy

> **Scope:** which quantities are `u64`, which are `u128`, why, and how a `u128`
> is encoded when it leaves a function. Written as a policy rather than left to
> each implementer, because width choices drift silently and the failure mode is
> `Economics-checks` item 2 — *"an integer underflow or overflow can allow an
> attacker to mint infinite coins out of thin air."*
>
> ## ✅ Status resolved 2026-08-21 — **PARTIALLY BINDING.** Independent review by Heiko (cryptographic reviewer), who did not write it (§15 was authored in a single commit, `19303c0`).
>
> **The blanket "DRAFT — not binding" was itself a defect**, because `architecture.md` §14 carries *"Every cumulative counter is `u128`, never `u64`"* as a **non-negotiable**, and a do-not-undo rule cannot rest on a policy that disclaims itself. Resolved by binding what has been independently verified and leaving provisional only what genuinely depends on code that does not exist.
>
> | Part | Status | Basis |
> |---|---|---|
> | **§15.1 — the rule** (`u64` only under a protocol-enforced 64-bit bound; every *sum* is `u128`) | ✅ **BINDING** | Its cryptographic premise verified at source: `ringct/bulletproofs.cc:71`, `static constexpr size_t maxN = 64`. Its economic premise re-derived block-by-block: supply crosses `MONEY_SUPPLY` at **year 9.9** (emission + `X`) / **year 17.5** (emission alone) at factor 21 |
> | **§15.2 — counter widths** (per-city cumulative inflow / outflow = `u128`) | ✅ **BINDING** | The wrap figures reproduced independently: a city holding **50%** of supply wraps a `u64` counter in **34.3 years**, **10%** in **171.3 years**, at 5.8377% effective annual demurrage. This is what §14's non-negotiable rests on |
> | **§15.3 — serialization** (`u128` stored as two `u64` halves; `unsigned __int128` never crosses a serialization boundary) | ✅ **BINDING** — and it is the item **most expensive to retrofit** | Every citation re-checked: `common/varint.h:69` (`write_varint` gated on `std::is_integral`), `varint.h:92` (`read_varint`, same predicate), `CMakeLists.txt:99-100` (`CMAKE_CXX_STANDARD 14`, `REQUIRED ON`), `int-util.h:285/313` (`SWAP64LE` identity on LE, byte-swap on BE). The `is_integral<unsigned __int128>` build-mode hazard was **re-measured and it extends**: `gnu++17`=1 / `c++17`=0 **and** `gnu++14`=1 / `c++14`=0 — so the hazard is live at **the standard Monero actually sets**, not only at C++17 as originally written |
> | **§15.4 — widening invalidates guards** | ✅ **BINDING**, citations corrected | Cap sites re-located; see the §15.2 row and §15.4 |
> | **§15.2's `spendable balance` classification** | ⚠️ **PROVISIONAL** | Genuinely untestable: the public integer balance of §4.3.1 **does not exist**. `reference/treasury/src/treasury.rs:19` still holds a `RistrettoPoint` and **no outflow counter exists anywhere in `reference/`**. Re-derive against the F3 implementation when it lands. The *width* (`u128`) follows from §15.1 regardless — it is the classification against real code that is untested |
>
> **What was fixed during this review, all verified against source:** §15.1's `MONEY_SUPPLY` crossing table was still carrying **factor-20** figures (year 6 / year 11) while §15.2 had been updated to year 10 **and cited that very table as its source**; §15.4's cap citation `blockchain.cpp:4436` had **rotted** to `:4571` because AGC's own inserted code shifted it ~135 lines, and a **second cap site at `:1923` was never named at all**.
>
> **The original warning's own diagnosis held up and is worth keeping:** *every claim derived from a general principle needed fixing; every claim computed or read directly out of the source has held.* That was true again this time — all four defects found today were stale derived figures or rotted citations, and **not one computed value was wrong.**

### 15.1 The rule in one line

> **`u64` only where a protocol rule enforces a 64-bit bound. Every *sum* of amounts is `u128`.**

| | Examples | What bounds it | Width |
|---|---|---|---|
| **A single amount** | output amount, block reward, fee | ⛔ a **cryptographic** bound: Bulletproofs prove `amount ∈ [0, 2^64)` — `maxN = 64`, `ringct/bulletproofs.cc:71`. Consensus rejects anything larger | **`u64`** |
| **A sum of amounts** | total supply, a treasury balance, a cumulative counter | **nothing.** No protocol rule caps a sum, and the largest of them provably exceeds `u64` | **`u128`** |

⚠️ **The tempting justification is false, and it must not be reintroduced.** It is natural to argue *"a balance is bounded by the value that exists, and value cannot exceed `MONEY_SUPPLY`, which is the `u64` ceiling."* **That reasoning is wrong.** Under perpetual tail emission the coin count passes `MONEY_SUPPLY` and rises forever after — reaching **48.23B** *(⚠️ 2026-08-22: includes [`Fire`](Fire-as-a-mechanism-for-Foundation.md); 47.23B was the figure before Fire existed)* against an 18.45B ceiling by year 100 (§10.4) *(corrected 2026-08-21 from 48.39B, the factor-20 figure)*. Monero states this in its own source, and `already_generated_coins` is the worked example: a sum of amounts that genuinely outgrows `u64`, kept in one only by a cap that is safe **solely** because that field feeds nothing but the subsidy formula (§15.4).

**When it happens — computed block-by-block, because the two figures differ and the smaller one is the binding constraint:**

| Quantity | Crosses `MONEY_SUPPLY` (18,446,744,074 AGC) — **factor 21** | *(was, at factor 20)* |
|---|---|---|
| **Total supply — miner emission + §10.4's `X`** | **year 9.9** | *year 5.9* |
| Miner emission alone | year 17.5 | *year 10.1* |

*(Corrected 2026-08-21. This table read "year 6 / year 11" — the **factor-20**
figures — while §15.2's spendable-balance row below had already been updated to
year 10 and cited **this table** as its source. Both now derived block-by-block
from Monero's own rule, `base_reward = (MONEY_SUPPLY − already_generated) >>
(factor − 1)` with the `FINAL_SUBSIDY_PER_MINUTE` floor, at 120 s blocks. The
old "year 11" for emission alone was itself slightly off — the computed figure
at factor 20 is 10.1.)*

`X` is minted *alongside* emission and is not part of `already_generated_coins`, so the total in existence outruns the ceiling **five years earlier** than the emission curve alone suggests. Any reasoning that reads the emission table as "supply" gets this wrong by half a decade.

So `u64` is correct for an output amount because **the range proof forbids anything larger**, not because economics do. Remove that cryptographic bound and the argument for `u64` disappears with it — which is why a sum, having no such bound, gets `u128` regardless of how small it looks today.

A flow is simply the most extreme case: the same coin pays demurrage every month forever, so a per-city counter outruns total supply. Verified: a city holding 50% of supply wraps a `u64` counter in **34.3 years**, 10% in 171 years (§5.5).

### 15.2 The table

| Quantity | Width | Why |
|---|---|---|
| Output amounts, `rct::xmr_amount` | **`u64`** | ⛔ **Firm.** RingCT range proofs prove `amount ∈ [0, 2^64)`. Widening means rewriting Monero's audited Bulletproofs, roughly doubling proof size, changing every transaction format, and putting `[RESEARCH-GRADE]` on the most security-critical path in the coin |
| Pedersen commitments / range proofs | **`u64`** semantics | as above — §5.5: *"amounts, outputs and commitments remain `u64` and RingCT is untouched"* |
| `MONEY_SUPPLY` | **`u64`** | it *is* `(uint64_t)(-1)` — the ceiling, not an economic choice (§10.0) |
| Block reward | **`u64`** | a single amount paid into coinbase outputs, each range-proof bounded; also at most `MONEY_SUPPLY >> 20` *(was `>> 19` at factor 20; §10.5 decided factor 21, 2026-08-20)* |
| `already_generated_coins` **on the consensus reward path** | **`u64`, capped at `MONEY_SUPPLY`** | ⚠️ **Do not widen this field.** Monero's underflow guard — see §15.4. ⚠️ **Cap sites re-located 2026-08-21: `blockchain.cpp:4571` (comment at 4568–4570), NOT `:4436` — AGC's own inserted code shifted it ~135 lines. And there is a SECOND cap site the policy never named, `blockchain.cpp:1923` (`bei.already_generated_coins = … : MONEY_SUPPLY`). Any widening must handle both** |
| **True cumulative supply** (observability only) | **`u128`**, optional | see the note below — this is an *inherited* Monero property, already handled, not a defect |
| Per-city cumulative **inflow** | **`u128`** | flow (§5.5, §14) |
| Per-city cumulative **outflow** | **`u128`** | flow (§5.5, §14) |
| Spendable balance `inflow − outflow` | **`u128`** — do **not** narrow | ⚠️ **Corrected.** It is a *sum of amounts*, so §15.1 applies: nothing caps it at `u64`. Its true bound is total supply, which itself exceeds `u64` from **year 10** (was year 6 at factor 20; §10.5, 2026-08-20 — §15.1). Small in practice today is not a bound — narrowing it is exactly `Economics-checks` item 2. Note the reference crate's `CityTreasury.balance` is a `RistrettoPoint`, not an integer (`treasury/src/treasury.rs:19`); the **public integer** balance of §4.3.1 does not exist yet and is F3 work, which is the right moment to fix its width |
| `FACTOR_SCALE`, `decay_factor()` | **`u128`** | ✅ already done — `agc_demurrage.cpp:18`, `demurrage.rs` |
| `value × factor` inside `accrue()` | **`u128`** intermediate | ✅ already done; `u64::MAX × FACTOR_SCALE` = 1.845×10³⁷ against a `u128` ceiling of 3.403×10³⁸ — **18.45× headroom** (§10.0) |
| Epoch / month counters | **`u32`/`u64`** | bounded; `decay_factor` terminates at 7,327 steps |
| Depositor counts, bucket bounds (G19) | **`u64`** | bounded by outputs in a window |

> **On true supply — stated accurately, because it is easy to over-dramatise.** Under perpetual tail emission the coin count eventually exceeds `MONEY_SUPPLY` and would overflow a `uint64`. **This is Monero's own property, is documented in Monero's own comment, and is already handled** by capping `already_generated_coins` (`blockchain.cpp:4571`); the cap is safe because that field is used *only* to compute the block subsidy, where a pinned value correctly yields the tail. **Nothing is broken and no change is required.**
>
> What is AGC-specific is only the *degree*: §10.4's `X` mints on top of emission, so the true figure diverges from the capped one sooner and further — reaching **48.23B** *(⚠️ 2026-08-22: includes [`Fire`](Fire-as-a-mechanism-for-Foundation.md); 47.23B was the figure before Fire existed)* against an 18.45B ceiling by year 100 *(corrected 2026-08-21 — read 48.39B, the factor-20 figure; §10.4's own table at year 100 already said 47.23B)*. Two consequences worth noting, neither urgent: **G9**'s disclosure should not let "18,446,744,073" read as a cap when supply passes it, and a `u128` observability counter would be needed *if* emission ever became a share of current supply (§10.5). Adding one is cheap and preserves that option; **not** adding one breaks nothing today.

### 15.3 ⚠️ Serialization — follow the codebase's existing convention, do not invent one

**Two conventions already exist upstream and both are binding on AGC:**

| Path | Convention | Where |
|---|---|---|
| Consensus blob serialization of integers | **varint** — little-endian base-128, LSB first | `common/varint.h:69` |
| Fixed-width integer fields | **little-endian**, via `SWAP64LE` / `memcpy_swap64le` — identity on LE targets, byte-swap on BE | `contrib/epee/include/int-util.h:268+` |

Monero supports big-endian targets explicitly (`#if BYTE_ORDER == BIG_ENDIAN`), and those helpers are precisely the mechanism that keeps consensus bytes identical across architectures. **A new AGC-specific encoding is therefore not needed and must not be introduced** — a field encoded differently from every other integer in the tree is itself the defect.

#### The rule

> **A `u128` that is stored, serialized, or hashed is represented as two `u64` halves (`hi`, `lo`), each handled by the existing machinery. `unsigned __int128` stays confined to intermediate arithmetic that never leaves a function.**

**Why halves rather than passing `unsigned __int128` to the serializer** — three independent reasons, the first measured rather than assumed:

1. ⚠️ **`write_varint` is gated on `std::is_integral<T>::value`, and that predicate is build-mode dependent for `__int128`:**

   | Compiler mode | `std::is_integral<unsigned __int128>` |
   |---|---|
   | `-std=gnu++17` | **1** |
   | `-std=c++17` (strict ANSI) | **0** |

   Monero sets `CMAKE_CXX_STANDARD 14` with `CMAKE_CXX_STANDARD_REQUIRED ON` (`CMakeLists.txt:99`). So whether the template accepts a `u128` at all depends on how the compiler is invoked — the same source, the same compiler, a different answer.

   `read_varint` (`varint.h:92`) is gated on **the same `is_integral` predicate**, so both directions fail together. Note precisely where the fault lies: `std::numeric_limits<unsigned __int128>` **is** specialized in both modes (`is_specialized = 1`, `digits = 128`), so the `bits <= numeric_limits<T>::digits` bound is *not* the problem — `is_integral` alone is. Measured, not assumed.
2. **`unsigned __int128` does not exist on MSVC.** Two `u64`s do. Keeping it out of stored types keeps that door open.
3. **Halves need no new convention, no new helper and no endianness decision** — each half is an ordinary `u64` the existing code already knows how to write.

✅ This is exactly how `agc_demurrage.cpp` already uses the type — `unsigned __int128` for the decay factor and the `value × factor` product, never crossing a serialization boundary. The rule codifies existing practice rather than changing it.

> ⛔ **Never** `memcpy` a `u128` into a buffer or cast a struct over it. Not because the endianness hazard is unhandled — `SWAP64LE` exists for it — but because bypassing the helpers is how that handling gets silently lost.
>
> ⚠️ **This is the one item here expensive to retrofit.** Arithmetic width can be changed later; a stored or wire format is a hard fork plus a migration. Settle it before the first `u128` is persisted.

### 15.4 ⚠️ Widening a type invalidates the guards that depended on its width

The concrete instance, because it is the one that would mint coins:

```cpp
// cryptonote_basic_impl.cpp:89
uint64_t base_reward = (MONEY_SUPPLY - already_generated_coins) >> emission_speed_factor;
```

If `already_generated_coins` ever exceeds `MONEY_SUPPLY`, that unsigned subtraction **wraps**, and the reward is recomputed from a near-`2⁶⁴` operand.

**The exact magnitude, because "astronomical" would be wrong and precision is the point of this section:**

```
already = MONEY_SUPPLY + 1
MONEY_SUPPLY − already   →  wraps to 2⁶⁴−1 = 18,446,744,073,709,551,615 atomic
                  >> 20  =  17,592.18 AGC per block   ← exactly the genesis reward
```

*(Shift updated to 20 for §10.5's decided factor 21, 2026-08-20 — was `>> 19` / 35,184.37 at the inherited factor 20.)*

The wrapped value is **bounded** — it cannot exceed the first-block reward, because that reward *is* `(2⁶⁴−1) >> 20`. So the failure is not infinite minting; it is **emission permanently restarting at the genesis rate, 29.32× the tail** *(was 58.64× at factor 20 — the genesis reward itself halved, the tail didn't move)*, forever. Unrecoverable without a fork, and it would silently invert the entire supply schedule — but bounded, and it should be described as such rather than inflated.

What prevents it is the cap:

```cpp
// blockchain.cpp:4571
already_generated_coins = base_reward < (MONEY_SUPPLY-already_generated_coins)
                          ? already_generated_coins + base_reward : MONEY_SUPPLY;
```

Monero's own comment records that this is safe *because* the field is used only to compute the subsidy, and a pinned value yields the tail. **That reasoning holds for AGC as currently designed and the cap must stay.**

> **Consequence for §10.5's emission-speed and percentage-emission discussions:** any rule that mints a *share of current supply* needs the true supply, which the capped field does not hold. Such a change therefore requires the `u128` observability counter **and** a re-derived underflow guard — not merely deleting the cap. Flagged here so the two are never separated.

**Two requirements on every width change:**

1. **A compile-time assertion**, not a comment. The codebase already sets the standard: `static_assert(FACTOR_SCALE <= ((unsigned __int128)-1) / STEP_NUM)` in `agc_demurrage.cpp:15` and `const _: () = assert!(FACTOR_SCALE <= u128::MAX / STEP_NUM)` in `demurrage.rs`.
2. **Conservation tests at the extremes**, which already exist for accrual — `accrue(u64::MAX, 12)` and `accrue(u64::MAX, u32::MAX)` both conserve value exactly.

### 15.5 The mirror rule

The Rust reference (`reference/`) and the C++ fork (`node/`) must agree **bit-for-bit** on every width and every rounding step. A width that differs between them is a chain split waiting for the first value large enough to expose it.

> ⚠️ **There is already one live mirror gap** — the C++ `decay_factor` omits the demurrage-floor branch present in the Rust reference (roadmap F1). They agree only while **G2** resolves to "no floor." This section does not fix that; it records that width and rounding are subject to the same rule.

---

*End of specification. This document records design intent and the threat model; it is not itself a security proof. All `[RESEARCH-GRADE]` components require professional cryptographic review before mainnet deployment.*
