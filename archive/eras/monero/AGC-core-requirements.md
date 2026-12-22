# AGC — the essential ideas, stated so they survive a change of framework

> 🜁 **Aleo base change (2026-09-17):** read [`ALEO-BASE-CHANGE.md`](ALEO-BASE-CHANGE.md) before acting on anything here — it is the canonical register of what the move off Monero preserved and what it broke.
>
> ✅ **The keystone, and it travels by design — this is the document written to outlive a
> change of base, and it did.** ⚠️ **I-8 is now at risk** from Aleo's permanent upgrade
> constructor (`@admin` is a privileged party); **I-9** stands unchanged.

> ⛔ **Ideas this document rejected live in [`rejected-ideas.md`](rejected-ideas.md)** — the reasoning that killed each one, so none is re-proposed without it.

> ### 📐 Written 2026-08-27 by the Professor, at the founder's request
>
> **What this is.** Everything AggoraCoin *is*, distilled from
> [`architecture.md`](architecture.md) and [`city-treasury.md`](city-treasury.md) —
> the two documents the founder named as the sources — and stated **without reference to
> any base chain**, so the design can be carried to a different framework, or
> evaluated against one, without re-deriving it from a 4,000-line corpus.
>
> **How to read it.** Each requirement says *what must be true*, not *how the
> current prototype does it*. Where a construction is named, it is named as **one
> way** the requirement was met, never as the requirement itself. **That
> separation is the entire point of the document.**
>
> ⛔ **This is not a specification and it decides nothing.** Every section points at
> the document that is authoritative for its detail. Where those two disagree with
> this one, **they win.**
>
> ⚠️ **Companion:** [`Monero-framework-limits.md`](Monero-framework-limits.md) —
> what did not fit, and which of these requirements are the reason.
>
> **Last updated:** 2026-08-27

---

## 1. What AGC is, in three sentences

**A privacy-preserving currency whose coins lose value if held, where the lost
value funds the holder's own city.** Cities spend that fund on local work,
proposed and verified by their own members on a pseudonymous social layer
(Aggora), and paid out on-chain to recipients whose identity the chain never
learns. **Every place on Earth is valued the same** — the protocol never ranks one
city against another, and the equal mint is the statement of that.

📐 **It is, deliberately, the cryptographic descendant of Wörgl (Austria, 1932–33)** —
the one demurrage system in history that demonstrably worked until a central bank
shut it down. A banknote is an output; a month is an epoch; buying and sticking a
stamp is a refresh; **stamp revenue to the town is demurrage to the city treasury**.

---

## 2. ⛔ The invariants — what cannot be traded for anything

**These are load-bearing.** Each has already killed at least one otherwise-good
proposal, and every one of them is framework-independent. Full list:
[`architecture.md`](architecture.md) §14.

### I-1 The wall between the social layer and the chain
Aggora pseudonyms and AGC wallets are cryptographically separate. **Aggora never
learns which wallet belongs to which pseudonym; the chain never learns which
pseudonym or city a wallet belongs to.** *(§1.2.)*

### I-2 ⛔ AGC has no identity layer, anywhere, and must never acquire one
No phone or email verification, no KYC, no device attestation. **This is not
incidental** — the city is a local dropdown rather than an Aggora lookup because
of it, the payout construction assumes it, and Sybil resistance uses **tenure**
precisely because identity is unavailable. *Removing it would not add a check; it
would invalidate the reasoning behind several decisions at once.*
> ⚠️ **Expect phone verification to be re-proposed.** It creates
> `phone → pseudonym → wallet`, and *"only once"* does not help: a single linkage
> is permanent and retroactive. It also makes the platform an **identity
> database** — a seized platform yields a list of real people using a privacy coin.

### I-3 The social layer must never learn a recipient's on-chain destination
Entitlement travels as a **blind-signed credential over a pre-registered
commitment**: the platform signs a value it cannot read. *There is nothing for an
operator to store, so no operator has to be trusted not to store it.* *(§7.3.)*

### I-4 ⛔ No wallet may have a persistent identifier
Every output goes to a fresh one-time address. **Inventing a wallet id *is* the
deanonymization** — the storage location is irrelevant, and a side chain is the
worst place for it.
> **Standing test, and it has already caught proposals:** *does this need a
> persistent wallet identifier, or a third party to verify a per-wallet quantity?
> Then it has already lost.*
> ⚠️ **Why the stakes are absolute here:** demurrage is not merely correlated with
> wealth, it **solves for it exactly** — `V = 200 × ` one month's payment, with the
> epoch tag public.

### I-5 Value never becomes another city's value
Demurrage paid by a city's holders belongs to that city permanently. **A
resident's incentive to accept demurrage at all is that it funds *their*
community; any leak across the boundary turns the fee into an ordinary tax.**
*(§0 of [`city-treasury.md`](city-treasury.md).)*
> ⚠️ **Narrowed deliberately, once.** [`Air`](Air-as-a-mechanism.md) removes surplus
> from a city to *miners*, who are not a city — so no city gains at another's
> expense. The invariant reads **no city's value may become another city's value**,
> which is strictly weaker than *no value may ever leave*, and calling that
> compatible without saying so would be false.

### I-6 The treasury is keyless — there is no holder
**No person or server holds a city treasury's key.** A holder is an attack surface:
anyone who could authenticate as *"the person holding Berlin's treasury"* could be
coerced, subpoenaed or compromised into draining Berlin. **No such person exists
to pressure.** Authenticity attaches to proofs, never to a person. *(§5.1;
[`city-treasury.md`](city-treasury.md) §1.)*

### I-7 ⛔ No published quantity may ever advance on a single payout
Any counter, RPC, index or event that moves **per-payout** rather than
**per-gated-window** exposes that payout's exact amount by differencing — and
Aggora's public payee list supplies the name. **Treat *"make the balance live"* as
a violation, not a feature request.** *(§14; [`city-treasury.md`](city-treasury.md) §4.4.)*

### I-8 The founder multisig can re-point and checkpoint, never spend
It vouches for block history and publishes where the platform lives. **It cannot
move money.** *(§9.1, §10.2.)*

### I-9 Research-grade components get an external audit before mainnet
**Competence is not certification.** No amount of internal design review
substitutes for it. *(§0, Phase 5.)*

---

## 3. The money — demurrage

| | |
|---|---|
| Model | **Wörgl-style stepped demurrage, universal** — active users pay too |
| Rate | **0.5% per elapsed epoch (month), nominal** → ~5.84% effective/yr |
| Epoch | **1 month**, expressed as a block count |
| Expiry | ⛔ **None. Coins are never destroyed** — they step down, forever |
| Settlement | The accrued amount is peeled off **when the output is next spent or refreshed** |
| Surcharge | **2%/month after ~~3~~ 6 unrefreshed months** ⚠️ *widened 2026-08-28 ([J-16](deanonymization-review.md))* — targets the inattentive, not the infrequent spender *(`DECIDED 2026-08-15`, §3.5)* |
| Floor | ⬜ **OPEN (G2)** — 50% of face for lost-key wallets, or none |

**R-1 — Value must change with time, and the chain must enforce it.** Consensus
computes the amount owed deterministically from the output's age and requires the
transaction to route at least that much to the output's city. *This is the one
requirement that no general-purpose chain provides.*

**R-2 — ⛔ The consensus path is integer-only.** The spec's `0.995^months` is
exposition. **It must never appear on the consensus path** — `epochs 1–3 →
×995/1000, epochs **7**+ → ×980/1000`, per epoch, in integers. ⚠️ *boundary widened 3 → 6, 2026-08-28*

**R-3 — Activity must not let anyone escape the fee.** A refresh is an ordinary
spend that settles the debt and re-stamps the remainder. *Buying a stamp kept a
Wörgl note valid; it did not make it free.*

**R-4 — A refresh must be indistinguishable from any other transaction**, and the
wallet must do it automatically. A user who opts out *"holds abnormally old
outputs and is marked out precisely by being careful."*

> ⚠️ **Know what R-1's implementation choice costs before re-making it.** Because
> value cannot decay in place on a UTXO chain, AGC re-mints instead — and that
> single decision produces the UTXO-set verification cap, forced spending during
> cold start, and the decoy-age distortion **D-4**. **On a base with mutable
> hidden state, R-1 may cost far less.** Full accounting:
> [`Monero-framework-limits.md`](Monero-framework-limits.md) §3 M-2.

---

## 4. The city treasury

**One treasury per roster city, always.** No tier, no population gate, no city that
is a lesser member. `ROSTER_MIN_POPULATION` = **40,000 people** sizes the roster at
**~15,000 cities** and **gates nothing** — that is its only job.
*(Canonical statement: [`city-treasury.md`](city-treasury.md) §2.)*

**R-5 — Deposits are one-way.** Value enters freely and leaves *only* by a
verified-tick payout. **There is no withdrawal path.** This is what makes I-6
survivable.

**R-6 — Two monotonic public counters per city: cumulative inflow and cumulative
outflow.** Their difference is the spendable balance, and it is public.
> **Why publish at all:** *a fund nobody can see is a fund nobody contributes to —
> and a fund whose remaining balance nobody can see is one a city cannot govern.*
> Both answers must survive the social layer being seized or lost.
> ⚠️ **Both counters are `u128`, never `u64`.** They are *flows*, not stocks: the
> same coins are demurraged monthly forever, so they exceed total supply and a
> dominant city **wraps a `u64` in ~34 years**.

**R-7 — Publication is gated on crowd size, not on the clock (`k_in`).** A window
publishes only if it contains ≥ `k_in` deposits; otherwise the delta rolls forward.
> 📐 **Calendar time is not an anonymity set — cardinality is.** A 5-day window in a
> city with three active wallets publishes a delta that *is* one person's spend,
> however long the wait. **Accepted consequence: at launch most cities publish
> nothing for months. That is correct behaviour.**

**R-8 — ⛔ Anything consensus validates in the clear is thereby public.** This is
the general law behind R-6, and it was learned the hard way: *"consensus compares
integers"* and *"payout amounts are hidden"* are the same statement negated. **The
privacy is bought back by batching, never by hiding a total consensus must check.**

---

## 5. Inflow — what a demurrage payment must prove

Three independent properties. **None involves a signature or an authority**, and
that is a requirement, not a coincidence (I-6).

| | Property | What it stops |
|---|---|---|
| **P-1** ✅ **construction settled 2026-08-28** | **Amount correctness** — the demurrage owed is bound to the *real* input's amount and age, over a hidden input set. **"Linear plus one": a 4th aggregated CLSAG statement + one ordinary range proof** (`architecture.md` §4.3.5), conditional on §3.2(2)'s redefined rule | Decoy-stuffing: padding with one brand-new decoy to owe ~0 |
| **P-2** | **Destination validity** — the output's city tag opens to a real roster city | Forged cities, and a tag that opens to nothing |
| ~~**P-3**~~ | ⛔ **WITHDRAWN 2026-08-28** — ~~**Destination privacy** — no observer, including a full node, learns which city was credited~~. **The destination is PUBLIC** (`architecture.md` §4.3.1). *It cost 7.201 GB per transaction and bought consensus's silence about which row it credited — never the payer's privacy, which stealth addresses, rings and hidden amounts still provide.* | ~~The chain bucketing every holder by city, retroactively and permanently |

**R-9 — ⚠️ AMENDED 2026-08-28: TWO must share a witness, not three.** With the
destination declared, **`tagged city` and `credited treasury` are the same public
integer** and consensus compares them directly. What remains is `real input ⟹ tagged
city` — a binding over the **ring (16)**, not the roster. ⛔ **Still unstarted, and its
open question is now the PROOF of CLSAG three-component aggregation — the construction is settled, `architecture.md` §4.3.4.** *Original text
below, kept because the failure it demonstrates is still the reason the remaining join
matters.*

~~**R-9 — ⛔ The three must share a witness.** This is the unstarted research, and it
is the most important sentence in this section.~~ Today each proof is correct in
isolation and the prover chooses each index independently — a tag committing to
**Berlin**, with a valid membership proof, credits **Tokyo**. **The security of the
whole inflow path rests on `real input ⟹ tagged city ⟹ credited treasury`, and
that is unproven at both joins.** *(Demonstrated: [`roadmap.md`](roadmap.md) §1.1–1.2.)*

**R-10 — No treasury blinding may exist anywhere.** An earlier design proved the
output's city equalled the treasury's city pairwise, which required *someone* to
know the treasury's blinding factor — and **a key that authorises routing is a key,
which violates I-6.** *Membership makes the question vanish.*

**R-11 — ⛔ MOOT 2026-08-28 with P-3's withdrawal.** *(The quoted "up to 5 days"
guarantee below describes O-1, which is removed. The `k_in` window gate itself is NOT
removed — it still governs the counters.)* ⚠️ **Its insight is not moot and
is why windowing could not buy the privacy back:** the gate protects **the counter**,
never **the declaration**. *Original below.*

~~**R-11 — P-3's guarantee is bounded, and the bound is what makes it affordable.**~~
The honest statement is *"destination hidden among ≥ `k_in` deposits for **up to 5
days**, then revealed only in aggregate"* — because the per-city inflow counter
publishes on that same grid.
> 📐 **The obliviousness is bought per transaction and consumed per window. That
> cadence mismatch is the whole cost**, and closing it is exactly what candidate D
> proposes ([`Block-size-constraints.md`](Block-size-constraints.md) §7D).

---

## 6. Outflow — how a city pays someone

```
verifiers approve on Aggora  →  platform BLIND-signs a credential — it never sees the destination
                             →  worker claims on-chain over a fresh onion circuit,
                                proving entitlement in zero knowledge with Q bound in
                             →  consensus checks proof + nullifier + sufficiency
                             →  streamed payout to Q
```

**R-12 — Authorisation is a signed message, never a key-holder.** The **8 members
drawn** to review the work hold their own keys, and their **5-of-8 threshold
signature** authorises the payout. A seized or replaced platform **cannot forge
approvals at all**.
> ⚠️ **Named cost:** there is no longer a platform-side backstop that could refuse
> to sign obviously fake work, which makes **verifier eligibility (G16)
> load-bearing for fund security**, not just for flooding.

**R-13 — Any party may relay the authorisation.** Trust comes from the signature,
so the transport is irrelevant — clearnet, onion, or a messaging app. **There is no
privileged submitter to coerce or censor.**

**R-14 — Sufficiency is an integer comparison.** `cumulative_outflow + release ≤
cumulative_inflow`, in public integers.
> ✅ **This dissolved the hardest open problem on the treasury track (O-2)** rather
> than mitigating it. Under the superseded hidden-outflow design, the bound was a
> commitment **nobody could open**, and proving a range statement about it was the
> live blocker. **Publishing the total removed the problem; batching bought the
> privacy back.**

**R-15 — ⛔ Payouts release from one global pool, never per city.** *The batch **is**
the recipient's anonymity set.* Per-city batching sizes it by the city's own payout
count, and is therefore **smallest exactly where the crowd is thinnest.**

**R-16 — The release trigger must always retain a timeout.** A count-only threshold
lets one abandoned task freeze every other payout indefinitely. **That is a
denial-of-service vector, not an inconvenience.**

**R-17 — Batch membership is a random subset, never a full flush**, age-weighted on
a flat bounded-ratio curve, so **no entry's inclusion is ever certain**.
> ⬜ **The entropy source must be consensus-derived and resistant to miner
> grinding.** Open, and it is one of G7's four problems (**D-4**).

**R-18 — Nobody may verify a task while holding a payout pending in the current
pool.** Batching gives a pending verifier a financial incentive to approve sloppy
work, because filling the pool releases their own money sooner.
> ⛔ **And batching is a privacy mechanism, never a behavioural lever.** Making
> payment conditional on other people's tasks completing aims the system's
> strongest incentive at verifier laxity.

**R-19 — A city cannot spend until it is a community.** 20 members, each with ≥ 3
months' tenure; below that the treasury **collects and sits**.
> 📐 **Tenure is what defuses the honeypot.** Twenty accounts are free; twenty
> accounts that each existed for three months cost a **quarter of a year decided in
> advance** — and cannot be conjured when the pot looks attractive.
> ⚠️ **The residual, accepted and unsolved: tenure is slow, not scarce.** A patient
> attacker buys calendar in bulk at zero marginal cost. **The quorum is a constant
> while the treasury is not**, so a city holding 10 AGC and one holding 10,000,000
> cost the same to capture. *(Mitigations accepted, unsized: quorum brackets that
> scale with the balance; a per-epoch release-rate cap.)*

**R-20 — Enforcement of R-19 lives on the social layer, and must.** Membership is
social data; the chain has no notion of it **and must not** (I-1). Aggora simply
does not issue credentials below quorum.
> ⛔ **This is a hard constraint on anything that tries to key consensus off the
> quorum, and it has already caught one proposal.** *"A city below quorum does not
> draw its mint"* cannot be built — consensus would have to ask how many members a
> city has. **The intent must be expressed in a quantity the chain already
> publishes.**

**Timing budget, decided end to end:**

| | |
|---|---:|
| `PAYOUT_BATCH_MIN` (normal path) | **7** |
| `PAYOUT_BATCH_TIMEOUT` | **1800 blocks (2.5 days)** |
| Payout stream duration | **3240 blocks (4.5 days)** |
| **End-to-end cap, approval → full funds** | **5040 blocks (7 days)** |
| Treasury debit timing | **at release**, never at approval |

---

## 7. The four flows — Air, Earth, Water, Fire

📐 **the founder's design principle: the currency should mirror how nature behaves, and
the names should say so.** A reader who knows the element should be able to guess
the mechanism's direction of travel before reading the spec. **Four elements, no
fifth.**

| | Flow | What it is | Creates supply? |
|---|---|---|---|
| 🜁 **[Air](Air-as-a-mechanism.md)** | cities → miners | **~2%/yr drain of treasury balance above 5 × trailing-12-epoch income.** ⛔ Gated: a city that has **never paid anyone is exempt entirely** | no |
| 🜃 **[Earth](Earth-as-a-mechanism.md)** | protocol → all cities | **`X` = 157,680,000 AGC/yr**, split **equally** across all ~15,000 roster cities, **unconditionally** — **10,512 AGC/city/yr, forever** | ✅ **yes** |
| 🜄 **[Water](Water-as-a-mechanism.md)** | miners → all cities | Freshly mined coins have no holder who has chosen a city, so **their demurrage rains equally on the whole roster**. ⬜ **Not yet designed** | no |
| 🜂 **[Fire](Fire-as-a-mechanism-for-Foundation.md)** | protocol → Foundation → miners | **50M AGC minted every 5 years** into an independent entity that **pays demurrage like anyone else**; unused residue decays to miners. Converges to ~142.5M | ✅ **yes** |

**Each metaphor carries its edge, and the edge is part of the design:**

- 🜁 **Air** — *only standing water evaporates; water that is dammed is trapped, not
  standing.* **Disuse is exempt; surplus is what drains.** A below-quorum city
  *cannot* pay out by design, so its accumulation is a **lock, not hoarding** —
  draining it would convert *frozen* into *confiscated*.
- 🜄 **Water** — *rain falls on villages of 500 and on the ocean; Water does not.* It
  reaches the roster because **the chain cannot pay a place it cannot enumerate** —
  a limit of consensus, **not** a judgement that a small town deserves less.
- 🜃 **Earth** — *it is what the ground gives, never what it takes back.* Every
  attempt to reclaim under this name made something worse.
- 🜂 **Fire** — the demurrage is **an anti-capture device that happens to pay
  miners**: use it or lose it, so the pool never becomes worth capturing for its
  balance.

> 📐 **The rule all four share, stated three separate times before it was noticed:**
> ***value not being used flows to whoever did the work.***
>
> ⚠️ **Symmetry is a good check and a bad reason.** Never let a diagram choose a
> destination.

**R-21 — Two mechanisms create supply and everything else only moves coins.** This
is the easiest mistake in the corpus to make; the
[economy diagram](economy-design-diagram.md) colours the distinction for exactly
that reason.

**R-22 — ⛔ No drain or payout may touch `already_generated_coins`.** Air moves
existing coins, and that field is what the reward curve is computed *from*.
Counting a movement as emission corrupts the supply schedule.

**R-23 — Miners keep 100% of what they mine.** A promise with nothing to explain.
> 📐 **The frame that decided it: is emission a WAGE or is it OWNERSHIP?** A wage
> means miners are paid the going rate and anything above is overpaying; ownership
> means redirecting any of it is confiscation. **Most chains never answer, because
> they pay 100% either way. AGC had to, and chose the clean sentence.** The
> bootstrap subsidy `s` — which cut *out of* the block reward, most heavily in
> years 1–5 when miners are scarcest and a rented 51% reorg is cheapest — was
> removed for it. **Earth mints *alongside*: nobody's pocket is picked, only
> dilution.**

**R-24 — Equal division, never ranking.** Every place on Earth is valued the same,
so the protocol mints the same amount to every roster city and never ranks one
against another.
> ✅ **Deleting the qualification gate beat sizing it.** The dilution attack worked
> by inflating the recipient count; with **every** roster city already in, that
> count is a **constant** and the attack is **structurally impossible** — and two
> genesis-frozen constants nobody could size were deleted rather than guessed.
> ⚠️ **Accepted cost, stated plainly:** a dormant city's Earth accumulates forever
> and it is theirs (~4.4B frozen by year 30 at 14k dormant). **AGC tried
> withholding the mint, then reclaiming it, and kept neither** — every attempt to
> solve dormancy *inside the mint* made something worse.

---

## 8. Supply and emission

| | |
|---|---:|
| Decimals | **9** *(redenominated from 12; no ratio moved)* |
| Supply ceiling | **18,446,744,073 AGC** |
| Tail emission | **600 AGC/block** |
| `EMISSION_SPEED_FACTOR_PER_MINUTE` | **21** — main curve exhausts **year 15** |
| Supply at year 100 | **48.23B** *(incl. Fire)* ⚠️ **at `N` = 15,000** — `X` is now per-city and grows with the roster ([`Earth`](Earth-as-a-mechanism.md) §0A) |
| Block target | **120 s** |
| `BLOCKS_PER_PUBLICATION_WINDOW` | **3600 (5 days)** |
| `BLOCKS_PER_EPOCH` | **21600 (= 6 × the window)** |

**R-25 — The publication grid must nest exactly inside the epoch grid.** `21600 /
3600 = 6`, six identical windows per epoch, forever. **A 7-day window gives 4.29 —
one ragged epoch-straddling window per month whose delta is shaped unlike every
other delta, which is precisely the artifact an observer anchors on.** *5 days also
drifts across the calendar, so there is no weekly rhythm to key on.*

**R-26 — ⛔ Freeze the compiled roster, not just the threshold that compiles it.**
Income *is* `X ÷ N`. Two cities added later means **every** city's income changes.
*(The real roster does not exist yet; it happens in the genesis pass or not at all.)*

**R-27 — Factor 21 was chosen for governance timing, not for the fairness numbers.**
AGC is meant to become a governance currency, and the tail-emission transition is
where that first matters; year 15 puts it within the founders' working life.
*Recorded so it is not "optimised" later by someone reading only the fairness table.*

---

## 9. The cryptographic capabilities the design requires

Stated as **capabilities**, so a candidate framework or primitive can be scored.
Detail and current status: `g7-competency-profile.md`,
[`Block-size-constraints.md`](Block-size-constraints.md).

| | Capability | Serves | Status |
|---|---|---|---|
| **C-1** ⚠️ **DOWNGRADED 2026-08-28** | **Sublinear-verification anonymous set membership** at N ≈ 15,000 | ~~P-2, P-3~~ ⛔ **P-3 withdrawn; P-2 is now an integer comparison.** *Still wanted for the spend proof / R9 — no longer a blocker* | ⬜ Candidate: Curve Trees. **Never measured at our N.** Needs a 2-cycle of curves |
| **C-2** ⚠️ **RESCOPED 2026-08-28** | **Proof composition with a shared witness** across ~~three~~ **two** statements — over the **ring (16)**, not the roster | **R-9** | ⛔ The design is concrete end to end and **unstarted as code** |
| **C-3** ✅ **RESOLVED 2026-08-28** | **Range proofs over hidden amounts**, composable into C-2 | P-1, demurrage bounds | ✅ **The composition question dissolved: the range half is *ring-independent*** — an ordinary BP+ on a public commitment (`architecture.md` §4.3.5). **R9's difficulty was that nobody had separated the linear half from the range half** |
| **C-4** | **Threshold blind signatures** — the platform signs a destination it cannot read; verifiers sign 5-of-8 | I-3, R-12, G18 | ⛔ **The hardest of the four. Research-adjacent, and may still need outside help after real study** |
| **C-5** | **Grinding-resistant consensus entropy** for the subset draw | R-17 | ⬜ Open |
| ~~**C-6**~~ ⛔ **MOOT 2026-08-28** | ~~**Aggregatable per-deposit proofs** — partial proofs whose *sum* establishes a window equation~~ | ~~Candidate D~~ — **moot: option F removed the window equation** | ⬜ **The single question the size problem now waits on** |

> ⛔ **A log-sized proof is necessary and not sufficient.** It removes the proof
> term and leaves the **state update** — one commitment per city, per transaction —
> which no proof system removes because it is not part of any proof.

---

## 10. 📐 The transferable laws — the reasoning worth more than the mechanisms

**Every one of these was paid for.** They apply to any framework, and to proposals
nobody has made yet.

1. ⛔ **Consensus cannot control money it cannot see, and every proposal to let it
   try names a holder.** *Five independent instances.* **Put this at the top of the
   next proposal, not at the bottom.**
2. ⛔ **Anything consensus must identify, an observer can identify.** *(This is why
   an exempt output class cannot be hidden.)*
3. ⛔ **Anything consensus validates in the clear is thereby public.**
4. 📐 **Public destinations are free; private ones are expensive.** *Water needs no
   membership proof, because there is only one Water.*
5. 📐 **Everything expensive is a proof over the SET, never a record of the
   element** — so the cost parameter is the roster's cardinality, **never** the
   identifier's width.
6. 📐 **Pool the anonymity set, not the value.** The mechanisms that protect a small
   city must move no money — and every one that does, does not.
7. 📐 **A created stream can afford to be selective; weather cannot, and need not
   be.** A mint into a *fixed* pool dilutes every other recipient, so qualification
   is distributive and carries an attack; a *variable* redistribution thins nobody.
8. 📐 **Reward the total, not the rate** — a bonus on *growth* pays a large city
   1,000× more for identical relative achievement.
9. 📐 **Measure supply impact as an annual rate, never a lifetime total.**
10. 📐 **Ask of every mechanism: does this earn its place, or does one constant do
    the same?** *Fire survives this question by exactly one property.*
11. ⚠️ **Price a mechanism BEFORE adopting it, not after.** Surveying whether an
    idea *fits* is not the same as costing what it *takes*.
12. ⛔ **A decision has a blast radius larger than the document that records it** —
    the reasoning docs, the build artifacts, and every agent's memory must all be
    swept, every time.
13. 📐 **Bound every metaphor at the point you write it.** *A metaphor with no
    stated edge will be stretched to argue for something the design cannot do.*
14. ⛔ **Never cite a line number. Cite the symbol.** Line numbers went stale across
    three edits of one file and made a document contradict itself.
15. ⛔ **When a fact keeps drifting back, the fix is upstream of the fact** — rename
    the thing whose name invites the error. *A value can be re-corrected forever.*

---

## 11. ⬜ What is genuinely open

**Stated so nothing here reads as finished.**

| | Open item | Blocks |
|---|---|---|
| **G7** ⚠️ **NARROWED 2026-08-28** | ~~The whole research-grade path — C-1…C-6 above~~ ⛔ **One item: the PROOF of the four-statement CLSAG aggregation.** Isolated behind one gate at one function — `AGC_RING_BINDING`, `architecture.md` **§11.1** | ⛔ **mainnet only.** ✅ *Everything above the seam is buildable and testable today, and is not rewritten when the proof lands* |
| ~~**C-6 / D.4a**~~ | ⛔ **MOOT 2026-08-28** — ~~Non-interactive aggregation of per-deposit proofs~~ | ~~**the size problem**~~ — **the size problem is closed** (`architecture.md` §4.3.1) |
| ⚠️ **CLSAG three-component aggregation** | ✅ **Construction settled** — third `mu` coefficient + third key image `D_T`, **`+32 B/input`** (`architecture.md` §4.3.4). ⛔ **Proof open**: CLSAG is proved for two statements, not three | **the 2026-08-28 decision rests on the proof.** G7 |
| ⛔ **NEW — uniform three-output shape** | A payment has three outputs, a refresh two; the classes leak by counting (**F-6**) | spec change, not research (`architecture.md` §4.3.3) |
| ⛔ **NEW — small-city routing-tag pooling** | Grouping rule unspecified | the only residual privacy risk the Adversary would not withdraw |
| **R-9** ⚠️ **rescoped** | Composition across the ~~three~~ **two** inflow proofs — `real input ⟹ tagged city`, over the ring | the inflow path's security |
| **G13** | Cities that never reach quorum absorb ~100% of residents' holdings, permanently. **This is the default state of every city at launch, not an edge case** | finalizing the treasury |
| **G16** | Verifier eligibility — the only specified defence against payout-batch flooding | fund security |
| **G14** | `PAYOUT_POOL_MIN`, `α`, the grinding-resistant entropy source | the batch's privacy |
| **G19** | What the `k_in` gate counts, and what counting exposes | inflow publication |
| **G2** | The demurrage floor — 50% of face, or none | ⚠️ a live C++/Rust divergence today |
| **Water** | ⬜ Not designed at all beyond intent and recipients | a fourth of the economy |
| **G6** | Legal review — privacy coins face active regulatory pressure | *any* public launch |

> ⛔ **And the constraint that survives every option, restated so it is not
> rediscovered:** the per-epoch refresh multiplies verification across the **whole**
> UTXO set. **AGC will be a smaller chain than Monero by construction. That is
> survivable, and it is not fixable** — it is a demurrage property, not a
> cryptographic one.

---

## 12. The sentence to keep

> **AGC is the attempt to make a currency that cannot be hoarded, whose fee funds
> the place its holder lives, without the chain ever learning who that holder is or
> where they live.**
>
> ⛔ **Everything expensive in this project is the second clause paying for the
> first two.**
