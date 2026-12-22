# Fire — the Foundation, bounded by demurrage ✅ ACCEPTED

> 🜁 **Aleo base change (2026-09-17):** read [`ALEO-BASE-CHANGE.md`](ALEO-BASE-CHANGE.md) before acting on anything here — it is the canonical register of what the move off Monero preserved and what it broke.
>
> 🔴 **The mechanism survives; the residue's destination does not.** ✅ Jean's F-8 closure is unaffected.

> ⛔ **Ideas this document rejected live in [`rejected-ideas.md`](rejected-ideas.md)** — the reasoning that killed each one, so none is re-proposed without it.

> # ✅ ACCEPTED 2026-08-22 — THE FOUNDATION EXISTS IN AGC, AS FIRE.
>
> **The founder: *"The fire and foundation's current mechanics are a hundred percent
> accepted. They're not a candidate. They are accepted."***
>
> **This supersedes the removal of 2026-08-21.** The Foundation was removed that day
> and the record of *why* is kept in
> [`Foundation-as-a-mechanism.md`](Foundation-as-a-mechanism.md) and
> [FND-1](rejected-ideas.md#fnd-1). **What was removed is not what is adopted here** —
> **all three kills are answered**: the funding rule in §1, the targeting beacon in §7,
> and the takeover leg in §0.1. Read that record for the reasoning; read this document
> for the mechanism.
>
> **Status:** binding for the funding rule, the decay rule, the destination, the
> custody shape and the accountability shape. ⬜ **Sizing and the democratisation path
> are open (§9).** No code exists yet.
> **Last updated:** 2026-08-22
>
> **Epistemic status.** The arithmetic is my own derivation, **re-verified 2026-08-22**:
> all eight rows of §1 and every percentage reproduce exactly from §0's stated rule. The
> Monero mechanics in §7 were **verified against the actual fork source on 2026-08-21**
> and are cited there.
> ✅ **Adversary review complete, 2026-08-22 — [FND-1](rejected-ideas.md#fnd-1)'s F-8 is
> CLOSED on all four legs** (transparency, purpose, custody, termination). Jean found
> the original beacon and has now cleared its replacement, with the residuals recorded
> in §7.2b, §7.2c and §7.3 rather than resolved away.
> ⚠️ **NOT reviewed by the Cryptographer.** §7's Monero facts were checked against
> source; the **gate design in §7.2b has had no cryptographic review**, and its three
> parameters are unsized (§9).

> 🜂 **Why `Fire`.** The pool burns down. Value placed in it is consumed continuously
> and the heat radiates outward — **it cannot be banked, only used or lost.** That is
> not decoration: §6 argues the burning *is* the mechanism's reason to exist, and
> everything else it does could be had more cheaply another way.
>
> 🜁 **The elemental scheme.** AGC's mechanisms are named for the natural processes
> they imitate. **Assigned:** [`Earth`](Earth-as-a-mechanism.md) (the permanent equal mint
> to every roster city), [`Air`](Air-as-a-mechanism.md) (evaporation — a hoarded city
> surplus thins away to miners), [`Water`](Water-as-a-mechanism.md) (rain — miner
> demurrage falls back on every city), **`Fire`** (this document — the Foundation that
> burns down).
> ✅ **`Earth` names the permanent equal mint** from 2026-08-22 ([`Earth-as-a-mechanism.md`](Earth-as-a-mechanism.md), formerly `Sun`). **All four elements are assigned.**
>
> | | Direction | Creates supply? |
> |---|---|---|
> | 🜃 **Earth** | protocol → **cities** | yes |
> | 🜄 **Water** | miners → **cities** | no |
> | 🜁 **Air** | cities → **miners** | no |
> | 🜂 **Fire** | protocol → Foundation → **miners** | ⚠️ **yes — the second one; see §8** |
>
> ⚠️ **Two to cities, two to miners is a *consequence*, not a reason.** §4 gives the
> reason. A destination chosen to complete a diagram is aesthetics; this one is chosen
> by a rule AGC already decided twice.

---

## 0. What is adopted

**A protocol-level entity called the Foundation is funded by minting `50,000,000 AGC`
every five years, and its balance pays ordinary demurrage. Whatever is not used
decays continuously, and the decay goes to miners.**

| | |
|---|---|
| **What the Foundation is** | ⚠️ **an independent entity — NOT a city.** No roster entry, no city tag, no membership proof, no share of Earth or Water, no quorum. A protocol-level holder |
| Funding | **50,000,000 AGC every 5 years**, first at year 1 |
| How it is minted | ⚠️ **spread across the year, alongside emission** — not a single-block lump *(founder, 2026-08-22: "minted there over the course of the year"; recorded as my reading — a lump at one block would be a supply spike and a fingerprint)* |
| Decay | **0.5% per month, flat** — the ordinary demurrage step (`architecture.md` §3.1). ⚠️ *"6%/year" is the nominal headline; effective ≈ **5.84%/yr**, and the consensus path is **integer-only** — never `0.995^months`* |
| Residue destination | **miners**, as Air's is (§4) |
| Supply effect | ⚠️ **increase — Fire is the second of AGC's two supply-creating mechanisms.** [`Earth`](Earth-as-a-mechanism.md) is the other, and they flow in **opposite directions** (§8) |
| **Who may claim from it** | ✅ **the keyholders — the founder *or* Lucas, **1-of-2** to start (§0.1)**, spending on the Foundation's purpose. This is what makes the pool something other than a slower tail emission (§6) |
| **Accountability** | ⛔ **NO public named-payout ledger — that specification is dead (§7).** A **third-party auditor** verifies, via a view key plus a second mechanism, against a **public aggregate outflow counter that names nobody** |

> ⚠️ **The Foundation is not a city, and nothing in AGC should treat it as one.** This
> is the same error [`Air`](Air-as-a-mechanism.md) §1 spends a section forbidding for
> Air: as a roster entry it would draw an equal share of Earth alongside a village, and
> acquire a quorum with every capture risk attached. **It is an entity, not a place.**

### 0.1 Custody — deliberately simple at the start, democratic later

**The founder, 2026-08-22, restating the shape from the original design:** *"for the case of
simplicity at the start, just me and Lucas, the second co-founder, would be in control
of this foundation money. And over time, of course, we would make it more
democratic."*

| Phase | Control |
|---|---|
| **Start** | ⚠️ **1-of-2 — the founder *or* Lucas.** **Either keyholder alone can spend**; neither needs the other *(founder, 2026-08-22: "it is one of the two key, not two of the two")*. ⛔ **Do not call this multisig — see below** |
| **Later** | ⬜ **progressively more democratic** — the removed design's path was expansion to country administrators. **Not specified here** (§9) |

> ⚠️ **1-of-2 buys availability and gives up control, and the trade must be stated in
> that direction.** Losing a key costs nothing — the other keyholder carries on, so the
> Foundation can never be frozen by key loss. **What it gives up is the mutual check:
> there is no second signature to withhold, so a single keyholder who is compromised,
> coerced or simply wrong can move the entire balance alone.**
>
> ⛔ **This is worth naming plainly because of who the Foundation is for.** Its purpose
> is compensating people who take real risk in hostile jurisdictions — so *"a state
> pressures one individual"* is not a hypothetical failure mode here, it is the
> mechanism's own threat model. **Under 1-of-2 that state needs to reach one person,
> not two.** Compare `architecture.md` §9.2, which recommends **4-of-7** for the
> founder multisig precisely so the scheme survives both loss *and* capture.
>
> 📐 **What limits the damage is Fire's own shape, not its custody.** The balance is
> bounded (~142.5M, §1), publicly counted on every spend (§7.1 layer 1), and decays
> continuously — **so a unilateral drain is visible in the aggregate the moment it
> happens, and there is a ceiling on what can be taken.** *That is a real mitigation
> and it is not the same as a control.*
>
> ⬜ **The democratisation path is the harder half and is not designed** (§9). Whatever
> replaces 1-of-2 inherits every capture question the removed design carried — and
> should be judged on whether it restores the check that 1-of-2 does not have.

#### ∎ Cryptographic review of custody, 2026-08-22 — "1-of-2 multisig" is a shared key

> ⛔ **A threshold-1 scheme is not multisig, and the document must stop implying it is.**
> *(Heiko, review room 2026-08-22, checked against the fork source.)*
>
> `multisig/multisig_account.cpp:140` accepts any `threshold > 0`; `wallet/wallet2.cpp:1005`
> rejects only `threshold < 1`. **So 1-of-2 passes validation.** But for a 1-of-*N*
> scheme every participant must be able to sign alone, which means **each holds the full
> spending capability. There is no key-share split and no aggregate signature — it is a
> shared spend key with extra ceremony.**
>
> ⚠️ **The consequence that matters, and it is the founder's own scenario.** He asked what
> happens *"if one accuses the other."* **Nothing on chain distinguishes a spend by the founder
> from a spend by Lucas.** There is **no cryptographic attribution at threshold 1** — so
> that dispute has **no on-chain resolution at all.** Not a weak one. None.
>
> ⬜ **Consequences to decide, not discovered later:** key rotation requires moving the
> funds; compromise of either holder is compromise of the whole with **no forensic
> trail**; and any future "more democratic" scheme (§9) should be judged partly on
> whether it restores attribution.
>
> ✅ **This does not reopen the custody acceptance below** — it is a *naming and
> expectations* finding, not a new attack. **Say "shared key", not "multisig".**

#### ⚔️ Adversary review of custody, 2026-08-22 — **ACCEPTED**, after a withdrawn objection

**The founder's three mitigations, and how much each is worth:**

| Argument | Verdict |
|---|---|
| *"Only a small fraction of money is caught up in the Foundation"* | ✅ **Credited. The loss is bounded** — ~142.5M at most (§1), and the ceiling is structural, not a promise |
| *"6% demurrage will nevertheless flow from the foundation"* | ✅ **Credited, and this is the strongest of the three.** **A captured Foundation is a melting asset.** A captor holds a pool decaying at 5.84%/yr that they must spend fast, and every spend advances a public counter. **Capture buys a wasting prize, not a war chest** — which is the anti-hoarding property of §6 working *against an attacker* as well as against a founder |
| *"News would reach if anyone is compromised, and publicly the blockchain can decide to kill the access"* | ⚠️ **Weakest, and it inverts.** See below |

> ⛔ **Why detection-and-revocation does not substitute for a threshold.**
> 1. **Both are post-hoc.** Spending is fast; revocation is slow. By the time access is
>    killed, the balance has moved.
> 2. **"News would reach" assumes the coerced person is free to speak.** *The premise of
>    coercion is that they are not.* A keyholder under state pressure does not announce
>    it — that is what distinguishes coercion from theft.
> 3. ⚠️ **"The blockchain can kill access" is not a mechanism that exists**, and
>    building it moves the problem rather than solving it. **Whoever holds the
>    revocation switch becomes the highest-value target in the system.** If it is a hard
>    fork, it is slow and political. If it is the §9.2 founder multisig (**4-of-7**),
>    that is a defensible answer — **but then say so plainly: the Foundation's real
>    coercion-resistance is the 4-of-7 revocation, not its own 1-of-2.**
>
> ✅ **RECOMMENDATION WITHDRAWN 2026-08-22 — the Adversary conceded, on two grounds.**
>
> 1. ⚔️ *"I claimed 2-of-3 dominates **at no cost**. It does not. With only two humans
>    the third key is either held by one of them — not independent — or by a third
>    party, who becomes a new trust assumption and a new target, **retrievable under
>    exactly the duress in question.** That is a third custody problem, not a free fix.
>    My own rule is that bounded damage justifies accepting a risk you cannot cheaply
>    remove; removal is not cheap, so **the rule points to acceptance.**"*
> 2. ⚔️ *"Founders unresponsive, one accusing the other, violence — **that is social
>    layer, and my remit is chain-side.** Naming the handoff and stopping is the
>    discipline; I was reasoning past it."*
>
> ✅ **The accepted posture, stated as the stack it is — no single layer carries it:**
>
> | Layer | What it does |
> |---|---|
> | **Bounded ceiling** | ~142.5M maximum, structural (§1) — not a promise |
> | **Melting asset** | 5.84%/yr decay means a captor holds a **wasting** prize they must spend fast |
> | **Publicly counted** | every spend advances the §7.1 counter — the drain is visible as it happens |
> | **Terminable** | ✅ **the Foundation can be removed entirely, by hard fork — decided 2026-08-22, below** |

#### ✅ Termination — the last finding the Adversary held, and how it was answered

**The founder, 2026-08-22:** *"it can be decided by the blockchain… that a foundation should be
closed completely. The foundation as an entity can be completely removed."*

✅ **DECIDED 2026-08-22 (founder): termination is a HARD FORK.** There is no pre-built
kill switch and no privileged trigger.

| | |
|---|---|
| **Mechanism** | a hard fork removing the Foundation: the mint stops, and the entity ceases to exist |
| **Who decides** | **nobody in particular — the chain does**, publicly, the way any chain retires a compromised component |
| **Why not a pre-built switch** | ⛔ **a switch needs a holder, and that holder becomes the highest-value target in the system.** A hard fork has no holder to coerce |

> ✅ **This is the right answer and it removes my objection, not just defers it.**
> *(Adversary, 2026-08-22.)* I had asked *"who triggers it"*, because a pre-built
> revocation moves the capture problem rather than solving it. **A hard fork has no
> trigger-holder at all** — there is nothing to seize, subpoena or coerce. The cost is
> that it is slow and contentious; **that cost is paid in time, not in a new target.**
>
> ⚠️ **The property the reader must know, stated rather than hidden: a hard fork needs
> coordination — from a community that may include, or be led by, the same founders who
> are the problem.** It is a backstop of last resort, not an operational control. **That
> is exactly why the other three layers of §0.1 matter**: they bound what can be lost
> *while* the slow answer runs.
>
> ✅ **Termination does not need to solve the money.** Under §0's rule a terminated or
> frozen Foundation simply decays to miners at 5.84%/yr. **Ending the entity strands
> nothing** — which is what makes the nuclear option usable rather than theoretical.

---

## 1. The numbers

Reproducible from §0's rule: `+50,000,000` at years 1, 6, 11, …, decayed at 0.5%/month.

> ⚠️ **READ THIS BEFORE THE TABLE — it is the zero-spend path.** *(Heiko, review room
> 2026-08-22.)* The formula models **demurrage as the only outflow.** Disbursements come
> out of the same balance and are **not modelled here**, because they are discretionary
> and unknowable in advance.
>
> **So every balance and residue figure below is the world in which the Foundation never
> pays anyone.** In every other world **the balance is lower and the miner residue is
> lower.** ✅ **The cumulative mint is unaffected** — 50M every five years regardless —
> **so both of §1's percentages and the §8 supply disclosure stand exactly as written.**
>
> 📐 **The ceiling is therefore real but not tight**, and §0.1's anti-capture argument
> should be read that way: **~142.5M is the most that can ever be there, not a
> prediction of what will be.**

| Year | Balance after | Residue → miners | as % of tail emission | Cumulative minted |
|---|---|---|---|---|
| 1 | 47,081,140 | 2,918,860 | 1.85% | 50,000,000 |
| 5 | 37,013,048 | 2,294,674 | 1.46% | 50,000,000 |
| 6 | 81,933,470 | 5,079,577 | 3.22% | 100,000,000 |
| 15 | 84,695,005 | 5,250,783 | 3.33% | 150,000,000 |
| 20 | 99,709,453 | 6,181,624 | 3.92% | 200,000,000 |
| 50 | 135,459,388 | 8,397,990 | 5.33% | 500,000,000 |
| 100 | 142,152,954 | **8,812,967** | **5.59%** | 1,000,000,000 |
| 200 | 142,500,053 | 8,834,486 | 5.60% | 2,000,000,000 |

**It converges. That is the point, and it is provable rather than promised.** A fixed
top-up against proportional decay is geometric: the balance settles at ≈ **142.5M**
and never exceeds ≈ **181M** at any moment. Compare the funding rule this replaces —
50M base +1M per 2B of supply — which minted **33.66% of all AGC by year 1000**
([FND-1](rejected-ideas.md#fnd-1), kill #2).

| | Old funding rule | **Fire** |
|---|---|---|
| Minted by year 1000 | **33.66% of all AGC** | **2.93% of all AGC** |
| Behaviour | unbounded compounding | **converges to ~142.5M** |

⚠️ **Both figures are *shares* — like-for-like.** *(Corrected 2026-08-22: this row read
3.02%, which is Fire's **increase** to supply, not its **share** of it. See below.)*

> ### 📌 Fire's two percentages — canonical, quote this rather than paraphrase
>
> **Both are true and they are different measures. Always say which.**
>
> | | Value | Meaning | Denominator |
> |---|---|---|---|
> | **Share of supply** | **2.93%** | Fire's mint as a portion of all AGC ever minted, by year 1000 | 341,052,169,205 — **includes Fire** |
> | **Increase in supply** | **+3.02%** | how much higher total supply is *because* Fire exists | 331,052,169,205 — **excludes Fire** |
>
> ⚠️ **Use the SHARE when comparing against the old funding rule's 33.66%**, which was
> itself a share — comparing 33.66% against +3.02% is not like-for-like.
> ⚠️ **Use the INCREASE for G9's Departure 2**, which discloses what Fire *adds*.


> 📐 **Fire answers the Foundation's own transferable lesson.** The removal record
> preserved: *"**Slow is not bounded.** §4.7 named its own unbounded-compounding
> property at the moment of approval and accepted it as a tradeoff."* **Here it is
> bounded by construction** — not by choosing a small rate, but because proportional
> decay against a fixed inflow cannot diverge.

**And Fire is a conduit, not a sink.** By year 1000, **98.6%** of everything ever
minted has already flowed back out; the Foundation holds ~142M at any moment.

---

## 2. Why the residue goes to miners rather than cities

**The founder's observation, 2026-08-22, and it is correct:** sent to cities, the residue is
tiny — **588 AGC per city per year** at steady state, against Earth's 10,512.

> 📐 **The diagnosis is sharper than "it is small".** 8.8M/yr is not a small number.
> It is small *per city* because it is divided by a fixed roster of 15,000. **Sent to
> miners there is no fixed divisor at all** — it is **+5.6% on the tail**. The same
> money stops being a rounding error purely by changing who counts it.

---

## 3. This is not a new rule — it is the third instance of one AGC already decided

⛔ **Do not read Fire → miners as a new principle.** It is the same rule twice
already in force:

| Where | The rule |
|---|---|
| ~~`Purpose.md` §4.1~~ → ~~`Earth` §0~~ ⛔ **both removed 2026-08-22** | *"In a period where nobody in a town has claimed the share, the miners are who did that period's work"* — **the principle Fire still rests on, though AGC no longer applies it to a dormant city's Earth.** |
| [`Air`](Air-as-a-mechanism.md) §2 | A stagnant city treasury's surplus above the cap drains to miners |
| **Fire** *(proposed)* | The Foundation's **unused** balance decays to miners |

**Value that is not being used flows to whoever is doing the work.** Fire applies it to
a third pool. *That* is the justification — not the symmetry of the diagram.

---

## 4. ⛔ "Serve the miners' interest" is NOT the justification that holds

**The shape is wrong for early security, and no shape would be right.**

| Year | Fire → miners | as % of miner emission that year |
|---|---|---|
| 1 | 2.9M | **0.07%** |
| 9 | 4.2M | 0.77% |
| 15 | 5.3M | 3.33% |
| 100 | 8.8M | 5.59% |

Fire delivers almost nothing in years 1–9 — exactly the window `architecture.md` §10.2
identifies as most exposed to a rented-hashrate 51%.

> ⛔ **Do not try to front-load Fire to fix this. It is unnecessary and it is
> impossible.**
>
> - **Unnecessary.** §10.2 already answers the young-chain threat *absolutely*:
>   *"a 51% miner therefore cannot deep-reorg past a checkpoint, **regardless of
>   hashrate**."* Checkpointing does not care how thin hashrate is.
> - **Impossible.** *(My derivation.)* Minting more AGC early cannot buy hashrate,
>   because **early AGC has no price**. Miners already receive **4.09B AGC** in year
>   one; Fire's 2.9M is 0.07% of it, and multiplying it a hundredfold would change
>   nothing — rented hashrate is priced in dollars, not in AGC.

---

## 5. The real argument: Fire fixes three defects Air accepted and never solved

[`Air`](Air-as-a-mechanism.md) §9.1 records three costs of paying miners from a drain,
**accepted rather than solved**. Fire has none of them:

| Air's accepted defect (§9.1) | Fire |
|---|---|
| The figure is **unpredictable**, which §10.2 dislikes when judging whether checkpointing can retire | ✅ **deterministic** — a known mint schedule × a known decay rate. **Every future year is computable at genesis** |
| **Security is inversely correlated with civic health** — it shrinks as cities get better at spending | ✅ **uncorrelated** with civic behaviour; it *dilutes* Air's correlation |
| It creates **a constituency that profits from civic dysfunction** | ✅ gives miners a stake that does not depend on cities failing |

> 📐 **The useful inversion is in *dependency*, not in time.** **Air pays miners more
> when cities do worse. Fire pays them the same regardless.** Adding Fire makes the
> security budget less hostage to civic dysfunction, and gives §10.2 the **predictable
> floor** it explicitly says it needs in order to decide when checkpointing can retire.

### 5.1 It is also the bounded version of a mint AGC already wanted and rejected

[ARCH-6](rejected-ideas.md#arch-6) argued for percentage-of-supply emission on one
live ground: ***"a fixed tail means the security budget shrinks relative to the value
it secures."*** It was **not adopted** because it compounds — 339B by year 200.

**Fire's back-loaded profile addresses ARCH-6's concern without ARCH-6's cost:** it
peaks precisely as the main curve dies, and it converges instead of compounding.
⚠️ **This does not reopen ARCH-6** — that decision stands on its own reasoning.

---

## 6. ⚠️ Does Fire earn its place? Only for one reason — and it is not any of the above

**Everything in §3–§5 is reproducible by setting tail emission to ≈ 640 AGC/block
instead of 600.** Same miner income, same determinism, same independence from civic
health — with **no pool, no entity, no governance, and nothing new to audit.** That is
the test [`roadmap.md`](roadmap.md) applies to G19: *does the mechanism earn its place
at all?*

> 🔥 **The one property a higher tail cannot replicate: demurrage makes the Foundation
> structurally unable to hoard.**
>
> A pool decaying at 5.84%/yr **either gets used or it drains away.** It can never
> accumulate a war chest, never become a power centre, and never be worth capturing
> *for its balance* — and treasury capture is a threat running through these documents
> end to end. **The decay is an anti-capture device that happens to pay miners**, not
> a payment scheme that happens to decay.

**So the honest shape of the proposal is:** *a Foundation that cannot hoard, whose
unspent residue funds security by the principle above — unclaimed value settles back to
whoever did the work. ⚠️ *Fire is now the only mechanism in AGC that still applies it.*

⛔ **Which is why the claimant is load-bearing, not incidental.** A pool nobody can
claim from does not need an anti-hoarding device — it would be only a slower tail
emission with extra steps, and §6's own test would reject it. ✅ **Fire has claimants:
the keyholders (§0.1), spending on the Foundation's purpose.** **If that ever ceases to
be true, this mechanism should be retired and the tail raised instead.**

---

## 7. ✅ The targeting kill, answered — no public ledger, audited instead

> ⚔️ **Reviewed by the Adversary 2026-08-22.** **This leg is closed**, conditional on
> §7.2b's publication floor. **Custody (§0.1) and the revocation path (§9) are NOT
> cleared.** [FND-1](rejected-ideas.md#fnd-1) remains open on those legs.

⛔ **The public named-payout ledger is dead. It is not part of Fire and must never be
reintroduced.** That specification is what killed the Foundation on 2026-08-20: *it
**is** a target list, built to the exact transparency spec requested* — aimed at the
people the mechanism exists to protect, in the jurisdictions it protects them in.

**The founder, 2026-08-22:** *"it would not be a public ledger anymore. It would be verified
via view key and some other mechanics by a third-party auditor."*

### 7.1 What replaces it — three layers, and only the first is public

| # | Layer | Who sees it | Proves | Needs keyholder cooperation? |
|---|---|---|---|---|
| **1** | **Public monotonic outflow counter**, consensus-enforced | **everyone** | **how much** left the Foundation | ⛔ **no — consensus enforces it** |
| **2** | **View key**, handed once to a third-party auditor | the auditor only | money **arrived**: every inflow, amounts, timestamps | ⛔ no — one-time handoff, then autonomous forever |
| **3** | **Exported key images** *(or per-payment tx proofs)* | the auditor only | **which outputs were spent** — that reported balances are current, not stale | ⚠️ **yes — a repeated, active choice** |

⛔ **Layer 1 names nobody.** It is an aggregate integer, exactly as every city treasury
already publishes (`city-treasury.md` §4, `architecture.md` §5.5). *A public quantity is
not a public ledger* — the whole point is that "50,000 AGC left this period" is not a
target list, while "50,000 AGC to these seven named organisers" is.

### 7.2 ⚠️ A view key alone does NOT do what it sounds like it does

**Verified 2026-08-21 against the actual fork source**, unmodified from Monero
(`wallet2.h`, `simplewallet.cpp`'s `viewkey` / `--generate-from-view-key`,
`wallet_rpc_server.cpp`):

> **The view key proves inflow, not outflow.** A watch-only wallet detects incoming
> outputs by trial-decryption, which needs only the view secret — but *spent* status is
> determined by whether an output's **key image** appears on chain, and a key image can
> only be computed from the **spend** secret. `wallet2.cpp:2538`:
> `td.m_key_image_known = !m_watch_only && !m_multisig && !m_background_syncing`.
> **A pure watch-only wallet never learns its own key images**, so it cannot tell
> whether a received output was later spent.

**So "audited via view key" would confirm money arrived and nothing about where it
went.** That is why layer 3 exists: `export_key_images` / `import_key_images`
(`wallet2.h:1655-1660`) let the spend-key holders hand over key images **without
exposing the spend secret** — Monero's standard cold-signing pattern, present and
unmodified. `get_tx_proof` / `get_spend_proof` are also present and give the same
assurance per payment.

> ⚠️ **Layer 3's trust shape differs from layer 2's, and the difference matters.** The
> view key is a one-time handoff giving permanent, keyholder-independent visibility. A
> key-image export is **a choice the keyholders must keep making.** An uncooperative or
> coerced keyholder can simply stop. **The auditor is never shown false data — their
> outgoing visibility goes dark, and they can tell *that* it went dark but not what
> happened while it did.**
>
> ✅ **Layer 1 is what makes that survivable, and it is why it is in the design.**
> *(Heiko, 2026-08-21.)* Because consensus itself will not let Foundation spending go
> unrecorded, **the aggregate is a public fact independent of anyone's cooperation.**
>
> ⚠️ **Stated precisely, because the naive form contradicts §7.2b's gate.** The rule is
> **not** *"every spend must advance the counter"* — under the gate a spend may roll
> forward unpublished. **The enforced obligation is the pair:**
> 1. **every Foundation spend is irrevocably added to a pending total** that consensus
>    tracks, and
> 2. **the published counter advances per §7.2b.1's rules** — after
>    `FIRE_OUTFLOW_DELAY`, once `FIRE_OUTFLOW_MIN` is met.
>
> **So spending is never invisible — only ever *late*, by a bound the keyholders cannot
> extend.** ⛔ *"Each spend advances the counter" and "the counter is delayed" cannot
> both be consensus rules. Implement the pair above, not the slogan.*
>
> **The invariants a builder needs.** With `true_out` the real cumulative disbursement
> and `pub_out` the published counter:
>
> | | Invariant |
> |---|---|
> | **I1 — monotonic** | `pub_out` never decreases and never exceeds `true_out` |
> | **I2 — bounded lag** | `true_out − pub_out` is bounded by *(what accumulates within `FIRE_OUTFLOW_DELAY`)* + *(one unpublished sub-`FIRE_OUTFLOW_MIN` window)* — **bounds the keyholders cannot extend** |
> | **I3 — eventually exact** | `pub_out` → `true_out`. **Delay and floor change *when* a figure appears, never *what* it is** |
>
> ✅ **I3 is trivial now, and that is the gain from dropping quantisation** *(Heiko,
> 2026-08-22)*. The rejected design rounded published deltas, which required
> round-**down**-and-carry — round-to-nearest would let `pub_out` exceed `true_out` and
> break I1. **No rounding, no trap: the published figure is the true figure, late.** A keyholder who goes dark on layer 3 still cannot spend
> invisibly. **Layers 2 and 3 tell the auditor the detail; layer 1 means the total can
> never be hidden from anyone.**

### 7.2b ✅ Disbursement routes through the §7.6 global batch, with delay

**The founder, 2026-08-22:** *"of course we would do global batch, delay and other mechanisms
possible to conceal the payout."*

**Foundation payouts join the same chain-wide batch city payouts use**
(`architecture.md` §7.6). The batch records no output→source mapping, so a recipient
sits among at least `PAYOUT_BATCH_MIN` outputs drawn from every city on the chain.
✅ **This closes the recipient-identification half, by the same machinery already
accepted for cities, and Fire *increases* the batch's anonymity set rather than
diluting it.**

> ⛔ **It does NOT close the amount-and-timing half, and the argument that saves cities
> does not transfer.** *(Adversary, 2026-08-22.)* `architecture.md` §8.4 accepts that a
> city's counter advancing by exactly `X` is **"not new information"** — because
> *"Aggora already publishes '@zoe earned `X` for task 42' in Halle's Orbit. The counter
> confirms an already-public fact."*
>
> **For the Foundation there is no such public fact to confirm — that is the entire
> point of §7.** So the Foundation's counter advance **is new information**, in a way a
> city's provably is not. A state that knows roughly what one organizer was promised,
> and watches an integer advance by roughly that amount, has a correlation it did not
> previously have. **The Foundation is also a singleton: a city's counter is 1 of
> ~15,000, and every advance of this one is unambiguously *this entity, this much,
> now*.**
>
#### ✅ 7.2b.1 The publication gate — DECIDED by the review room, 2026-08-22

> ⛔ **First, the attack this closes, which was missing from this document entirely.**
> *(Jean, review room 2026-08-21, recovered 2026-08-22.)*
>
> **The outflow counter is an ORACLE the state can QUERY.** Arrest one suspected
> organiser, watch the counter, read the answer. **One arrest per query — and the answer
> is reliable *because* the counter was made unforgeable.** The property added to defeat
> a coerced keyholder is the property that makes the oracle trustworthy.
>
> 📐 **The invariant it violates** *(Ege, same session)*: **a published quantity must be
> a deterministic function of already-public data. The moment it depends on a private
> event, it is an oracle for that event.** Sharper than *"anything consensus validates
> in the clear is thereby public"* — that says the **value** leaks; this says the
> **dependency** leaks.

**The decision: two rules, and they compound — they are not alternatives.**

| | Rule | Kills |
|---|---|---|
| **1** | **`FIRE_OUTFLOW_DELAY`** — the counter publishes each window's total only after a fixed delay | ⛔ **the arrest-and-watch oracle.** A state reads a figure that is stale by the delay, against every other event in that window. **The signal survives; the attribution does not** |
| **2** | **`FIRE_OUTFLOW_MIN`** — a window's figure publishes only once at least *N* disbursements have accumulated in it; below that it rolls forward | small-sum attribution, exactly as `k_in` does for city inflow (`city-treasury.md` §4.2) |

⚠️ **`FIRE_OUTFLOW_MIN` is a PUBLICATION floor, not a spending floor.** *(the founder asked,
2026-08-22 — the name misleads.)* **Nothing in Fire pressures the Foundation to
spend.** That pressure is already inbuilt: the balance decays at 5.84%/yr whether it is
used or not, which is §6's entire point. This parameter governs only **when a number
becomes public**, never whether money moves.

> ⛔ **`FIRE_OUTFLOW_MIN` must be paired with the delay, never used alone.** A
> count-only rule lets a captor keeping disbursements below *N* hold the record dark
> forever — inverting the property the counter exists for. **The delay guarantees
> publication; the floor guarantees it is never a single payment.**

⛔ **Never gate on amount.** No *"publish once ≥ X has left"* threshold: a captor simply
stays under the line indefinitely. **Count-or-time, never value.**

##### ⛔ What the room considered and rejected — constant-rate discharge

The 2026-08-21 session resolved the oracle with a third mechanism: **constant-rate
discharge** — the Foundation paying a fixed, publicly-computable fraction into a buffer,
with organisers paid from the buffer. ⛔ **Rejected 2026-08-22 (founder), and the room
agreed:**

- **It solves an observability problem by adding a second keyed wallet.** Modelled at a
  5%/yr discharge with a 50%/yr surplus return, the buffer settles near **11.7M** and
  peaks at **13.1M** — a second custody question, a second key, and two more
  genesis-frozen rates, **to protect a pot of ~143M that is itself 0.3% of supply.**
- ✅ **The simpler observation dominates it: a number that is not published in real time
  does not need to be made uninformative.** Delayed disclosure closes the same oracle
  with **no new key and no new balance.**
- 📐 **Kept as the transferable result**, because it is the right answer wherever
  real-time publication is mandatory: *make the published quantity a deterministic
  function of public constants, and let the private timing absorb the variance.*

##### ⚠️ What this costs — recorded as a loss, not a fix

⛔ **Real-time accountability is gone.** A captor drains the Foundation and the public
learns of it **one delay later**. **The counter is a historical record, not an alarm.**

**What makes that survivable is the rest of §0.1's stack, not the counter** — the
bounded ceiling and the melting asset mean the worst case is bounded and wasting while
the record catches up. *(Heiko, 2026-08-22: "the counter becomes a historical record,
not an alarm" — say so rather than let a reader assume otherwise.)*

##### ⬜ Sizing — the two numbers, and they freeze at genesis

- **`FIRE_OUTFLOW_DELAY`** — long enough that an arrest and a counter movement cannot be
  matched. ⚠️ **Months, not blocks.** A candidate worth deriving against: **one year**,
  which places every reading behind a full cycle of unrelated events. **Shorter buys
  accountability latency and sells the whole defence.**
- **`FIRE_OUTFLOW_MIN`** — modest; the delay carries the defence and the floor only
  removes the singleton case. ⚠️ **Not larger than the Foundation's plausible
  disbursement count per window**, or the floor never triggers and the delay publishes
  singletons anyway.

⚠️ **Both are consensus rules and freeze at genesis.** ⬜ **Neither is derived yet** —
they are the last open numbers in this document (§9).

### 7.2c ✅ What the auditor attests — the task, not the person

**The founder, 2026-08-22:** *"Third party auditor will verify that a particular task was done
and the money was paid for it. This will not reveal who received the money."*

**This is the answer to the purpose-kill leg of [FND-1](rejected-ideas.md#fnd-1)** —
*"who deserves compensation is not a chain-verifiable fact, so a coerced or rogue signer
can pay anyone and nothing external can tell the difference."* The auditor now attests
**task ↔ payment**, and publishes no identity.

> ⚠️ **Label it accurately: this is a trusted attestation, not a protocol guarantee.**
> Consensus still cannot tell a warranted payment from an unwarranted one; **one trusted
> party now can, and says so.** That is a real improvement over nothing and it must not
> be written up as though the chain verifies it.
>
> ⚠️ **The auditor now holds both roles, and that concentration is the residual.** They
> learn **who received money** (via the view key and key images) *and* **attest that the
> work was real** — so the auditor is the single entity able to link
> person ↔ payment ↔ country. **That is the beacon, reduced from the whole internet to
> one party.** A reduction, not an elimination. ⬜ Auditor selection, jurisdiction,
> rotation, and what happens when one goes dark remain unspecified (§9).

### 7.3 What this does and does not buy

| ✅ Achieved | ⚠️ Still true |
|---|---|
| **No public list of who was paid** — the beacon is gone | **The auditor becomes a smaller, concentrated target.** A hostile state that would have read a public list can instead subpoena or coerce one auditor |
| Spending totals are publicly verifiable **without naming anyone** | ⬜ **Auditor selection, jurisdiction and rotation are unspecified** (§9) |
| The auditor's inflow visibility survives keyholder hostility | ⚠️ A Monero view key is **all-or-nothing and retroactive** — it reveals every inflow, forever, and cannot be scoped or revoked without moving the funds |

⛔ **The residual risk is named, not solved: moving the beacon from "the whole internet"
to "one chosen auditor" is a real reduction, not an elimination.** That trade is
[FND-1](rejected-ideas.md#fnd-1) kill #1's remaining edge.

> ⚔️ **Adversary review, 2026-08-22 — the transparency leg is CLOSED.** *"The public
> name↔amount↔country link is gone. An integer is not a target list. Both shapes I named
> on 2026-08-20 as possible answers — aggregate-only, and vetted-auditor-only rather than
> public — are in this design. I accept it."* ⬜ **Conditional on §7.2b's publication
> floor**, which is the one thing still owed on this leg.

---

## 8. What adopting Fire changed in other binding documents

1. ✅ **DONE — [`Earth`](Earth-as-a-mechanism.md) no longer claims to be the only
   supply-creating mechanism.** It now reads: **Earth and Fire both create supply, and
   they flow in opposite directions** — Earth mints *to cities*, Fire mints *to the
   Foundation* and its residue reaches *miners*. Updated in Earth's banner, §0, §7 and
   the non-negotiables.
2. ✅ **DONE — G9's Departure 2** discloses Fire as a second minted stream, and
   ✅ **the supply tables themselves were re-derived 2026-08-22** in
   [`economy-design-diagram.md`](economy-design-diagram.md) (to year 1000) and
   `architecture.md` §10.4. **Fire is 2.93% of minted supply at year 1000 — and raises
   supply by +3.02% (§1)**; every
   miner, tail and `X` figure was unchanged and reproduced exactly, so only the totals
   moved. ⚠️ *The disclosure had been updated before the tables were — they are
   consistent now.*
3. ✅ **DONE — `architecture.md` §5.6** now names *which* holder the exemption covers:
   city treasuries, and **not** the Foundation, which pays like any other holder.
4. ✅ **DONE — [`Foundation-as-a-mechanism.md`](Foundation-as-a-mechanism.md) and
   [FND-1](rejected-ideas.md#fnd-1)** record that Fire supersedes the removal, with the
   reasoning they preserve left intact and still governing.

⚠️ **Still unreviewed rather than unchanged:** `architecture.md` §10.2's
checkpoint-retirement analysis **gains a predictable floor** from Fire (§5) and has not
been re-read against it. That is an improvement waiting to be collected, not a defect.

---

## 9. ⬜ Open — everything below the funding rule

✅ ~~Who may claim from the pool~~ — **answered: the keyholders (§0.1).**
✅ ~~Kill #1, a non-identifying way to be accountable~~ — **answered: §7's three
   layers, and ✅ reviewed and closed by the Adversary 2026-08-22.**
✅ ~~Custody~~ — **decided: 1-of-2, the founder *or* Lucas (§0.1).**
⬜ **The democratisation path.** *"Over time we would make it more democratic"* is a
   commitment, not a design. Whatever replaces 1-of-2 inherits every capture question
   the removed design carried, and **there is no trigger, no threshold and no procedure
   specified.** This is now the largest open item.
✅ ~~The missing mutual check under 1-of-2~~ — **Adversary withdrew the 2-of-3
   recommendation 2026-08-22** (§0.1): the fix is not free, and the founder-conflict
   scenarios are social layer. **1-of-2 is accepted**, resting on the four-layer posture
   in §0.1.
✅ ~~Termination must be specified~~ — **DECIDED 2026-08-22: a HARD FORK**, no
   pre-built switch and no trigger-holder to coerce (§0.1). **Adversary's finding
   closed.**
⬜ **Size `FIRE_OUTFLOW_DELAY` and `FIRE_OUTFLOW_MIN`** (§7.2b.1) — **the last two open
   numbers in this document.** ✅ *Shape decided by the review room 2026-08-22: delayed
   disclosure + a publication floor, compounding, never a value gate.* ⛔ *Quantisation,
   `FIRE_OUTFLOW_TIMEOUT` and constant-rate discharge were all dropped.* **Both freeze at
   genesis**; the delay is load-bearing, candidate to derive against: **one year**.
⬜ **Restate custody as a shared key, not multisig, wherever it appears outside §0.1**
   (§0.1, Heiko) — and decide whether losing on-chain attribution between the two holders
   is accepted, since it leaves *"one accuses the other"* with **no chain answer at all**.
⬜ **Auditor selection, jurisdiction, rotation, and what happens when one goes dark**
   (§7.3).
⬜ **What the Foundation may actually spend on.** The purpose — compensating people who
   take real risk organising in hostile jurisdictions — is inherited from the removed
   design and has never been written as a spending rule. ✅ *Partly answered by §7.2c:
   the auditor attests **task ↔ payment**.* ⚠️ **But that is a trusted attestation, not
   a chain-verifiable fact** — consensus still cannot distinguish a warranted payment
   from an unwarranted one, and under 1-of-2 a single person reaches that gap.
⬜ **Does the residue path reuse Air's accumulator, or need its own?**
   ⛔ **They must not share one** — the same rule Air's header states for Air and
   Water. Two mechanisms, two balances.
⬜ **Is 50M/5yr the right size**, and is a 5-year step the right cadence? Both are
   currently asserted, not derived.
⬜ **Consensus form of the mint** — spread across the year alongside emission (§0), and
   ⚠️ **must not enter `already_generated_coins`**, for the same reason Earth must not
   ([`Earth`](Earth-as-a-mechanism.md) §6).
⬜ **No implementation exists.** ✅ *§7 is answered, so the previous blanket hold is
   lifted* — but ⛔ **nothing on the §7.2b.1 disclosure path may be built before its two
   parameters are sized**, because they are consensus rules and freeze at genesis.

---

## 10. 📓 The review-room record — 2026-08-22

> **Why this section exists.** `architecture.md` §14's rule is that a rejected idea is
> kept *with the reasoning that killed it*, so it is never re-proposed blind. **The same
> applies to a design that was adopted and then narrowed.** Three of the decisions in
> this document were reached by rejecting a *better-sounding* alternative, and without
> the argument recorded the alternative will be proposed again — **it already was, twice.**
>
> **Room:** Jean (Adversary), Ege (Professor), Heiko (Cryptographer), with the founder.
> **Subject:** size the disclosure parameters, obtain the first cryptographic review,
> and close the document.

### 10.1 The most expensive mistake was procedural, not technical

⛔ **This room had already solved the oracle on 2026-08-21, and nobody read the record
before designing a weaker answer on 2026-08-22.** Jean's own finding — *arrest one
suspected organiser, watch the counter, read the answer* — was **absent from this
document entirely**, and the gate designed that morning bounded the fingerprint without
closing the oracle.

📐 **The lesson, and it is cheap: read the room's own record before designing, not after
reviewing.** A finding that lives only in a memory nobody opens has not been published.

### 10.2 What was rejected, and why — so it is not proposed a third time

| Rejected | By | Reason it lost |
|---|---|---|
| **Constant-rate discharge into a buffer** *(the 2026-08-21 resolution, re-adopted and dropped the same day)* | **The founder**, room agreed | It solves an **observability** problem by adding a **second keyed wallet**. Modelled at 5%/yr discharge with 50%/yr surplus return: buffer settles ≈ **11.7M**, peaks ≈ **13.1M**, plus two more genesis-frozen rates — **to protect a pot that is 0.3% of supply.** ✅ **A number not published in real time does not need to be made uninformative** |
| **A cap on the buffer** | **Heiko** | A cap is a condition on a **private** balance. Discharge would then depend on a private event — **reintroducing the oracle through the rule built to close it** |
| **Quantised published deltas** | **Jean** | With disclosure delayed there is nothing left to blur. It was also the **only rule carrying a monotonicity trap** (round-down-and-carry); dropping it makes invariant **I3 trivial** |
| **`FIRE_OUTFLOW_TIMEOUT`** | room | An artefact of the gate design. **The delay itself guarantees publication**, so a separate timeout has no job |
| **2-of-3 custody** | **Jean**, withdrawn | *(2026-08-22, earlier)* The objection rested on *"the fix is free"*; with two founders a third key is either non-independent or a new third-party target retrievable under duress. **Not free** |

### 10.3 What the room agreed, in one place

1. ✅ **Delayed disclosure + a publication floor**, compounding, **never a value gate**
   (§7.2b.1). The delay kills arrest-and-watch; the floor kills small-sum attribution.
2. ⚠️ **Real-time accountability is a LOSS, not a fix.** *(Heiko.)* The counter is a
   **historical record, not an alarm.** The bounded ceiling and the melting asset are
   what make that survivable — not the counter.
3. ⚠️ **§1's table is the zero-spend path.** *(Heiko.)* Disbursements were never
   modelled, so the ceiling is **real but not tight**. The mint and the supply-share
   disclosure are unaffected.
4. ⛔ **"1-of-2 multisig" is a shared spend key.** *(Heiko.)* No cryptographic
   attribution, so *"one accuses the other"* has **no on-chain answer at all** (§0.1).
5. ⚠️ **`FIRE_OUTFLOW_MIN` is a publication floor, never a spending floor.** *(the founder
   raised it; the name misled.)* **Nothing in Fire pressures spending — demurrage
   already does**, which is §6's whole point.

### 10.4 ⬜ Where it was left — two numbers and one decision

**The founder, 2026-08-22: *"this is a good place to stop and we'll discuss about it later."***

- ⬜ **`FIRE_OUTFLOW_DELAY`** — the load-bearing one. Candidate to derive against:
  **one year.** Shorter buys accountability latency and sells the defence.
- ⬜ **`FIRE_OUTFLOW_MIN`** — modest; the delay carries the defence.
- ⬜ **Is losing attribution between the two keyholders accepted?** (§0.1, item 4 above.)

⚠️ **Both numbers are consensus rules and freeze at genesis. Nothing on the disclosure
path should be built until they are derived** — and the derivation is a conversation
that has not happened yet, not an oversight.
