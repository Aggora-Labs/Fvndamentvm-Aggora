# FCMP++ and the young-chain anonymity problem — proposal and review

> # 🗄️ BASE-HISTORY — this document is not live design
>
> Its subject is **Monero's FCMP**, so it is cited as base-history, not read as live design. It is no longer on AGC's path.
>
> 🜁 **Aleo base change (2026-09-17):** read [`ALEO-BASE-CHANGE.md`](ALEO-BASE-CHANGE.md) before acting on anything here — it is the canonical register of what the move off Monero preserved and what it broke.

> ⛔ **Ideas this document rejected live in [`rejected-ideas.md`](rejected-ideas.md)** — the reasoning that killed each one, so none is re-proposed without it.

> **Scope:** a proposal the founder brought on **2026-08-21** for launching AGC with
> **FCMP++** (Full-Chain Membership Proofs) plus launch mechanics intended to
> compensate for a small day-one anonymity pool.
> **Status: NOT ADOPTED — recorded, reviewed, and in direct tension with
> `architecture.md` §10.1/§13(11), which resolved the opposite way.** One of the
> three mechanics is already AGC policy and consistent; two collide with
> recorded decisions and with a measured cost ceiling.
> **Reviewer:** Heiko (cryptographic review). Purpose-level attacks are Jean's
> lane and are flagged, not decided, here.
> **Last updated:** 2026-08-21

---

## 0. Why this document exists

The underlying concern is real and worth naming plainly: **a new chain has a
small anonymity set on day one, and privacy that depends on crowd size is
weakest exactly when the chain is youngest.** That is true, it is not addressed
anywhere else in these documents as a *launch* problem, and it deserves a home.

What follows separates the concern (valid) from the proposed remedy (mostly not
compatible with AGC as designed), so the concern survives even though most of
the remedy does not.

---

## 1. The proposal as brought, recorded faithfully

**Premise:** launching a Monero-based chain with FCMP gives a larger membership
set than RingCT's ring of 16, and the small-pool problem can be further
mitigated by launch mechanics.

1. **Pad the chain with genesis / pre-mine dummy outputs.** Create millions of
   unspent, provably valid outputs at or shortly after launch (protocol-level
   "churn" or synthetic outputs), inflating Curve Tree depth early so users have
   tens of thousands of outputs to blend into from day one.
2. **Encourage high velocity and churning.** Automated wallet features
   (background self-transfers, split outputs) to grow total output count `N`.
3. **Mitigate IP and value correlation.** Because `N` is small, adversaries
   focus on metadata — so enforce network-layer privacy (Dandelion++, Tor, I2P)
   at the protocol level.

**Claimed verdict:** FCMP doesn't give a 100M-output pool on day one, but is
exponentially better than launching with RingCT; protects early users from
statistical decay, immunises against graph analysis, and scales gracefully
without future cryptographic redesign.

---

## 2. ⛔ The premise contradicts a resolved decision

> ⛔ Registry entry: [FCMP-1](rejected-ideas.md#fcmp-1).

**`architecture.md` §13 item 11: *"FCMP++ forking — RESOLVED: fork current
stable pre-FCMP++ base; merge FCMP++ later once live + audited on Monero
(§10.1)."*** §10.1 states the reasoning:

- FCMP++ is **not live on Monero mainnet**; Monero's own milestone shows it
  well under half complete with critical PRs marked *"Draft (not ready)"*.
- *"**AGC's design does not depend on FCMP++.** Everything AGC needs is in the
  current stable base."*
- *"Fork the proven code now; **do not build AGC's foundation on code Monero
  itself marks unready.**"*
- When it is live and audited, pull it in as an upgrade — *"a pure bonus"*,
  raising the floor from ring-of-16 to ~150M-output membership.

So "launch AGC with FCMP" is not a new idea being added to a blank space — it is
**the reverse of a decision already taken, with reasons recorded.** Per §14's own
rule, it must not be re-adopted without engaging those reasons. Nothing in the
proposal as brought addresses the reason that actually drove the decision:
**FCMP++ is not finished, and AGC would be shipping unaudited upstream code as
its privacy foundation.**

⚠️ **The "no future redesign" claim points the other way.** The proposal's own
argument — that FCMP avoids a later cryptographic redesign — is exactly what
§10.1 already secures *without* the risk: merging FCMP++ post-audit is a planned
upgrade path, not a redesign. Adopting unfinished code early is what would
create a redesign, if upstream changes before it stabilises.

---

## 3. ⛔ Mechanic 1 (dummy outputs) collides with four separate AGC properties

> ⛔ Registry entry: [FCMP-2](rejected-ideas.md#fcmp-2) — the four collisions in one table.

This is the part that cannot be salvaged as written, and the reasons are
specific to AGC rather than generic objections to padding.

### 3.1 Demurrage makes dummy outputs self-identifying — the decisive objection

Every AGC output carries an **epoch tag** and decays at 0.5%/month, and
§3.2(3) requires every output to be **refreshed (self-sent) roughly once per
epoch**. A synthetic output nobody holds a key to **cannot be refreshed.**

So dummy outputs become, within one epoch, the only outputs on the chain that
are never refreshed — a **permanently distinguishable class**. They do not
enlarge the anonymity set; they form a second, publicly identifiable set
alongside it, and every real output is then identifiable by *not* being in it.

> **The padding is not merely useless — it is actively harmful.** Cover traffic
> that an observer can filter out costs nothing to discard and leaves the real
> set exactly as small as before, while consuming the budget in §3.3 below.

This is the general form of a lesson already recorded in
`deanonymization-review.md` D-2(c): *"a user who disables [refresh] holds
abnormally old outputs and is marked out precisely by being careful."* Dummy
outputs are that failure mode, at scale, by construction.

### 3.2 "Genesis / pre-mine" collides with G9, which is a stated non-negotiable

`architecture.md` §10 and §13(9): *"no premine, no instamine, no founder
block-reward cut,"* and §10.5 makes "no instamine" a **checkable mechanism**
rather than a promise. §10.4's rejected-options table already refuses a
genesis allocation in nearly this shape: a *"Genesis endowment per city"* is
listed as *"a premine that breaks G9."*

Zero-value dummy outputs are not literally a supply premine — but they are
genesis-allocated chain state created for the founders' benefit, and G9 is a
**positioning and trust** commitment as much as a supply one. It would have to
be disclosed under G9's disclosure obligation, and "we created millions of fake
outputs at genesis" is a materially harder sentence than the two departures
already on that list *(⚠️ was "three" — `s`'s removal on 2026-08-21 retired
Departure 1; see `architecture.md` §13 Q9)*.

### 3.3 It collides with a *measured* cost ceiling — mine

`reference/city-tag/examples/roster_cost.rs` (measured, not estimated): the
1-of-N membership proof at the real roster size N=15,000 costs **937 KB and
1.8 s per output**. *(Full block-size derivation, and why verification rather than
bytes is what binds: [`Block-size-constraints.md`](Block-size-constraints.md).)* Composed with §3.2(3)'s mandatory refresh, **the chain caps
at roughly ~~3.5M~~ total outputs** at 10% of block time — a ceiling set by UTXO set
size, not by transaction demand. (Monero carries ~100M.) ⛔ **Both the figure and the
"not by transaction demand" clause were superseded 2026-08-28 — see below.**

> ⚠️ **AMENDED 2026-08-28.** ⛔ **RE-DERIVED 2026-08-28 — the `3.5M` figure is obsolete.** It was **verification-bound on the 937 KB membership proof, which no longer exists.** The cap is now **throughput-bound** and is a **curve, not a number**: ≈**1.29M wallets** at one payment/wallet/month. **Canonical:** [`Monero-framework-limits.md`](Monero-framework-limits.md) **T-2** — quote that, do not paraphrase. ⛔ **And the parenthetical is now wrong in a
> way that matters here: the cap is set by *transaction demand* after all** — refresh
> traffic and commerce compete for the same block space. **The objection to dummy padding
> survives and is arguably stronger**: padding consumes the same throughput real users
> need.

**"Millions of dummy outputs" would consume the entire output budget of the
chain, permanently, on outputs that provide no cover** (§3.1). This is not a
tuning problem; the padding and the real economy are competing for the same
hard-capped resource.

> ### 🔴 2026-08-28 — **§8.1's cold-start finding now COMPOUNDS with [D-8](deanonymization-review.md)**
>
> §8.1 records that AGC **deletes** Monero's free cold-start defence: refresh is
> mandatory, so *"you cannot avoid transacting during cold start."*
>
> ⛔ **D-8's inference is strongest exactly then.** Its accuracy is `R/(R+P)` — forced
> refresh over refresh plus voluntary payment demand — and **at launch `P → 0`, so the
> inference approaches 100%.** ***Early users are forced to transact, and their
> transactions are the most identifiable that will ever exist on this chain.***
> **Two findings that were independent are one.** `[UNVERIFIED]`

### 3.4 Every output carries a **city tag** — which city do the dummies claim?

> ⚠️ **STILL OPEN and now SHARPER, 2026-08-28.** The destination city of a *settlement*
> is public (`architecture.md` §4.3.1), so **synthetic outputs would announce a city in
> the clear** rather than only distorting hidden statistics. ⛔ **The 937 KB objection in
> §3.3 no longer applies** — the roster membership proof is off the inflow path — **so
> §3.3 is weaker and §3.4 is stronger.** *A cost objection was removed and a
> purpose objection was not; do not read the first as retiring the second.*

`deanonymization-review.md` D-5: *"Every output carries a city tag `C = v·H +
r·G`."* Synthetic outputs must therefore commit to some city on the roster.
Whatever is chosen distorts per-city statistics, and if demurrage accrues on
them it routes to real city treasuries — money appearing in a city's inflow
counter that no resident paid. That interacts with the **equal-mint purpose**
and with `SUBSIDY_MIN_INFLOW`-style qualification, which reads §4.1's public
counters. **Purpose-level consequences are Jean's lane** — flagged here, not
resolved.

---

## 4. ⚠️ Mechanic 2 (encourage churn) proposes more of something already rated HIGH risk

> ⚠️ Registry entry: [FCMP-3](rejected-ideas.md#fcmp-3).

AGC **already mandates** what this asks for: §3.2(3)'s refresh means every
holder generates recurring traffic forever, in proportion to holdings. The
review record does not treat that as a privacy asset — it treats it as a
liability, twice:

| Finding | Severity | What it says |
|---|---|---|
| **D-2** | **HIGH**, unmitigated | Mandatory refresh is a behavioural fingerprint: timing→timezone→location, volume→wealth, and opting out is conspicuous |
| **D-4** | **MED-HIGH**, unmitigated, needs G7 | Universal refresh **compresses the decoy age distribution**, so any genuinely old output has a very small plausible decoy set |

**D-4 is the direct rebuttal to "more churn = bigger anonymity set."** Raw output
count `N` is not the anonymity set; the set is *plausible* decoys for a given
spend, and uniform churn shrinks the age diversity that makes decoys plausible.
More churn raises `N` while lowering the quality of every member of it.

`architecture.md` §8's own framing: *"demurrage forces behaviour, and behaviour
is a fingerprint."* That is AGC's distinctive exposure relative to Monero, not
its distinctive defence.

> ⚠️ Note the same reasoning applies under FCMP, and arguably harder: a full-chain
> membership proof over a set whose age distribution is degenerate does not
> recover the diversity churn destroyed.

---

## 5. ✅ Mechanic 3 (network-layer privacy) is correct, and is already AGC policy

The one that survives intact, and it is already tracked rather than missing:

| Source | Status |
|---|---|
| `deanonymization-review.md` **D-3** (HIGH) | Social layer sees pseudonym ↔ IP; fix is **onion by default, not opt-in** |
| `Social_layer_Aggora_Requirements.md` §8.2 | *"Onion access must be the default, not opt-in"* |
| `roadmap.md` **A6** | *"Onion by default for issuance and claim"* — deployment decision, not code |
| `architecture.md` §7 | Dandelion++ inherited from Monero |

The proposal's reasoning for it — that a small `N` pushes adversaries toward
metadata — is sound and adds a **launch-timing** argument the existing entries
do not make: metadata attacks are most valuable exactly when the pool is
smallest, so A6 should land **before** launch, not as a later deployment
decision. **That is a genuine contribution and is the one item here worth
acting on.**

> ⚠️ Already recorded and worth repeating: §7.3's fresh-onion claim step is
> *cosmetic if the issuance session was clearnet.* Both halves must be onion.

---

## 6. What the valid concern actually needs

The concern survives the remedy. Stated properly:

**AGC's day-one anonymity set is small, and three AGC-specific mechanisms make
that worse rather than better** — mandatory refresh compresses age diversity
(D-4), the spend proof publishes a **decay factor per ring member** so ring
composition by age is fully in the clear (D-4), and the ~~~3.5M~~ *(see T-2, re-derived)* output ceiling
(§3.3) means AGC will never reach Monero's ~100M scale by growth alone.

Directions that do not collide with recorded decisions — **none analysed, none
adopted:**

1. **Bring A6 (onion by default) forward to a launch blocker.** Cheapest, already
   agreed in principle, currently sequenced as a later deployment decision.
2. **Re-derive decoy selection for AGC's actual age distribution** rather than
   inheriting Monero's — already D-4's own recommendation, already flagged
   **needs G7**, and it should ride with **R9/F1.3** rather than after.
3. **Treat the FCMP++ merge as a scheduled upgrade with a trigger condition**
   (live + audited on Monero mainnet), which is what §10.1 already decided —
   the useful addition would be *writing down the trigger and who watches for
   it*, since today it is an intention with no owner.
4. **Size the launch anonymity expectation honestly in G9's disclosure.** §9.4's
   *"honest 'not trustless' positioning"* already commits to this posture; a
   young chain's small pool is exactly the kind of thing that stance requires
   saying out loud rather than padding around.

---

## 7. Follow-up, 2026-08-21 — "dummy outputs alone are not sufficient"

The founder brought a second analysis the same day, arguing padding alone is
insufficient and must be combined with automated protocol churning, mandatory
Tor/I2P/Dandelion++, and P2P node incentives. **Recorded, reviewed. It is
substantially right about the diagnosis, and its central proposed cure cannot
be built.**

### 7.1 ✅ Point 1 independently confirms §3.1, by a different route

*"Live vs. Dead output disparity — an analyst can segregate static genesis
dummies from active organic outputs… if 99,000 of 100,000 are static, an
adversary simply ignores them."*

This is §3.1's conclusion reached from general chain dynamics rather than from
AGC's demurrage. **Two independent derivations landing on the same failure is
the strongest evidence in this document.** Mine is the sharper form for AGC
specifically: on a chain where §3.2(3) *mandates* refresh, a never-refreshed
output is not merely inactive-looking, it is **provably** outside the rule every
real output obeys — so the segregation is exact rather than statistical.

### 7.2 ⛔ The proposed cure cannot be built — a key-custody trilemma

> ⛔ Registry entry: [FCMP-4](rejected-ideas.md#fcmp-4) — the custody trilemma and the cover-traffic lesson.

*"Automated Protocol Churning: the protocol (or wallets) should automatically
move/spend a portion of the dummy outputs over time… making it impossible to
separate live outputs from dummy outputs."*

**Spending a Monero output requires computing its key image, and that requires
the spend secret.** Verified in the fork:
`node/monero/src/cryptonote_basic/cryptonote_format_utils.cpp:290` —
`generate_key_image_helper(const account_keys& ack, …)` takes the account keys.
There is no keyless spend path. So "the protocol moves the dummies" resolves
into exactly three cases, and **all three fail**:

| Who holds the dummy outputs' keys | Consequence |
|---|---|
| **(a) Nobody** | They can never be spent or refreshed. They stay dead forever — **the disease point 1 correctly diagnoses, with the cure unavailable.** This is §3.1. |
| **(b) Some entity — founders, a "protocol" service** | That entity can **rule out every one of its own outputs**. Holding the keys to 99% of the anonymity set means being able to deanonymise every real user **by elimination.** This is *point 3's own Sybil attack*, with the chain's operators as the attacker, permanently and by design. |
| **(c) Consensus moves them by rule, without keys** | Consensus must recognise these synthetic spends to validate them — and `city-treasury.md` §5.4: *"**Anything consensus must identify, an observer can identify.**"* The synthetic churn becomes a distinguishable transaction class, which returns you to (a) with extra machinery. |

**(b) is the one to sit with.** It does not merely fail to help — it manufactures
the exact adversary the design spends its whole budget resisting, and hands them
a permanent, protocol-blessed position. `city-treasury.md` §1's reasoning applies
verbatim: *"A holder is an attack surface… could be coerced, subpoenaed or
compromised."* A keyholder for 99% of the anonymity set is the highest-value
coercion target the system could construct.

> **The general lesson, worth keeping past this proposal:** cover traffic is only
> cover if *nobody* can distinguish it from real traffic — **including whoever
> generates it.** Synthetic anonymity sets always relocate the question to "who
> knows which members are fake," and that party becomes a total-deanonymisation
> capability. This is why the padding instinct keeps failing here.

### 7.3 ⚠️ Point 3 is `city-treasury.md` §5.6.7's attack, one layer down

*"An attacker who controls 90% of new active outputs can rule out their own…
the user's real transaction is isolated."*

This is structurally identical to the **n−1 flooding attack** already recorded
against the payout batch — *"the attack works by **elimination, not
recognition**… universal anonymity is precisely the condition under which
elimination is decisive"* (§5.6.7), which §8 records as **"the only item in the
payout path with no defence at all."**

**Newly established here: it is one attack class at two layers** — the payout
batch and the base transaction set — and the corpus previously tracked only the
former. The base-layer form is arguably worse, because §5.6.7's version at least
costs the attacker a full task lifecycle per fake payout, whereas flooding the
base layer costs only fees.

### 7.4 ⚠️ Point 2 extends a recorded pattern past where it was applied

*"If your chain averages 2 transactions per hour, an observer can correlate a
broadcast with a real-world event… the mathematical set size becomes practically
irrelevant."*

The **pattern** is already recorded — *"At launch, with low chain-wide payout
volume, this is the **common case rather than the edge case**"*
(`architecture.md:1119`, `city-treasury.md:1293`) — but only ever about the
**payout batch**. It is never applied to base-layer transaction timing, and the
conclusion transfers directly: a large `N` proves nothing when traffic analysis
narrows the candidate set to one. **Genuine extension of an existing finding to
a layer it was never carried to.**

### 7.5 ✅ P2P node incentives — a real gap, essentially uncovered

*"Ensure there are enough independent, decentralized nodes running from day one."*

**The entire corpus contains one line touching node count:**
`deanonymization-review.md:51`, D-1's fallback — *"own-node-only, stated as a
requirement rather than a suggestion."* Nothing addresses how many nodes exist,
who runs them, or what happens at launch when there are few.

**And it compounds D-1 rather than sitting beside it.** D-1's primary fix is
fetch-all-counters (~240 KB); its fallback is "run your own node." That fallback
silently assumes (i) enough independent nodes exist that running one is
unremarkable, and (ii) the user *can*. On a young chain neither holds, and D-1's
own warning applies to its own fallback: *"a privacy feature most users do not
enable protects the ones who do **less**, by making its use the signal."*

⚠️ Note what this is **not**: Monero has no node-incentive mechanism either, and
adding one is a substantial protocol design question with its own attack surface
(paid relays are a sybil target and a metadata buyer). **Naming the gap is not
proposing a mechanism**, and I am not proposing one.

### 7.6 ✅ Point 4 (IP / metadata) — already covered

D-1, D-3, `Social_layer` §8.2, roadmap A6. Same conclusion as §5 above: the
contribution is the **launch-timing** argument for promoting A6, not the
requirement itself.

---

## 8. The problem, stated precisely — and a solution `[Heiko, 2026-08-21]`

> ## ⏸️ DEFERRED BY THE FOUNDER, 2026-08-21 — do not action this section yet
>
> **"We cannot discuss the FCMP cold-start problem right now because FCMP has
> not been integrated into our project. We will discuss the cold-start issue
> later on."** AGC runs on the **pre-FCMP++ stable base** by resolved decision
> (`architecture.md` §10.1, §13(11)), so the cold-start analysis below is
> reasoning about a codebase AGC does not yet have. **Revisit when the FCMP++
> merge is actually on the table.**
>
> **Two things here are NOT deferred, because they do not depend on FCMP:**
> - **§8.4's refresh-phase construction** — fixes **D-2(a)** and **D-4**, which
>   are live findings under RingCT today. Resolved this session; see the box in
>   §8.4.
> - **§8.1's diagnosis** — that mandatory refresh removes the *"just don't
>   transact yet"* defence — is true under RingCT as well, and is arguably
>   *worse* there, since RingCT additionally needs plausible decoys.
>
> **Everything else below (§8.2, §8.3, §8.6, §8.7 rows 1/3/6) is parked**,
> including `H_COLDSTART` and the merge-trigger ownership question.

The founder asked me to stop reviewing and solve it. This section is design, not
review. **Nothing here is decided; all of it needs G7 and Jean.**

### 8.1 The problem is not "N is small." It is that AGC removes the one defence

**Under a full-chain membership proof, an output's anonymity set is every output
in the tree *at the moment it is spent*.** The set therefore **grows
retroactively**: an output received at block 100 and spent at block 1,000,000 is
hidden among a million outputs. **FCMP already solves cold start for anyone who
can wait.** Receiving early is safe. The exposed act is *spending* early.

On Monero, a cautious early user simply **does not transact** until the chain
matures. That defence is free, individually available, and needs no protocol
support.

> ⛔ **AGC removes it.** §3.2(3)'s auto-refresh makes every holder self-send
> every output, roughly monthly, from day one. AGC therefore converts *"avoid
> transacting during cold start"* into ***"you cannot avoid transacting during
> cold start."*** Every early holder is forced to emit ~1 spend per output per
> month into the smallest anonymity set the chain will ever have — permanently,
> immutably, and for a fee they cannot escape by waiting.

**This is the AGC-specific problem, and it is not in any document.** Chain youth
is the background condition; **demurrage is what turns it into forced
exposure.** It also explains why every padding proposal has felt necessary —
they are trying to manufacture a crowd to protect transactions the protocol
itself is compelling.

Two corollaries worth stating:

- **`architecture.md:215` already noticed the mechanism, for a different
  purpose:** *"§3.2(3)'s refresh touches every output within about one epoch, so
  within a month a wallet's entire balance has passed through a tagged
  transaction."* That is the same forcing function, observed and not connected
  to cold start.
- **It is worst for exactly the users who matter most** — the earliest adopters,
  who are also the smallest crowd.

### 8.2 ✅ Fix 1 — defer the refresh, not the debt (the primary fix, and it is nearly free)

**§3.2(3) is marked `[WALLET ENGINEERING]`.** Refresh is *wallet policy, not a
consensus rule* — confirmed at `architecture.md:149`, and listed as F2 scope in
the component inventory (`:1947`). **F2 has not been written.**

And critically: **demurrage accrual does not require a transaction.** The decay
is by formula — `spendable = floor(V · factor)` in `demurrage-core` — and
settlement happens **on spend**. Refresh routes the accrued amount to the
treasury and resets the epoch tag; it does not cause the accrual.

> **So the debt can accrue while the payment waits.** A wallet that does not
> refresh during the cold-start window still owes exactly the same demurrage,
> still cannot escape it by waiting (Option A's core property survives — *"activity
> does not let a user escape the fee"*, and neither does inactivity), and settles
> in one transaction later, into a large anonymity set.

**Set the F2 default to: no background refresh before height `H_COLDSTART`.**

⚠️ **It must be the default and universal, never an option.** D-2(c): *"a user
who disables it holds abnormally old outputs and is marked out precisely by
being careful."* A cold-start deferral that some wallets implement and others do
not is worse than none. This is the single most important condition on the fix.

⚠️ **Honest cost, and it is real: this starves city treasuries at launch.**
§3.5's subsidy qualification reads *"inflow in the recent period ≥
`SUBSIDY_MIN_INFLOW`"* from §4.1's public counter. If nobody refreshes, that
counter does not move. ⛔ **UPDATED 2026-08-21: `s` was removed from AGC entirely** (`architecture.md` §10.3), so this conflict is **moot as stated** — there is no subsidy to starve. ⚠️ **But it does not vanish:** `SUBSIDY_MIN_INFLOW` survives and now gates **`X`**, so deferring refresh would still stall `X` qualification. The conflict is real; only its subject changed. *(This section is deferred pending FCMP integration; recorded so it is not re-derived from a stale premise.)* ~~no city qualifies for `s` during the window `s`
exists to serve.** This is a genuine conflict between two launch-critical
mechanisms that has not been noticed because neither was analysed against the
other. Candidate resolutions, none analysed:
(i) waive or floor qualification below `H_COLDSTART`;
(ii) let genuine economic spends settle normally (they already do — only
*background* refresh defers), and accept lower early inflow;
(iii) shorten `H_COLDSTART` to where the two curves cross.
**This needs deciding before either mechanism is built.**

### 8.3 ✅ Fix 2 — let miners build the tree before the economy opens

Mining begins at genesis and yields **one coinbase output per block**: at 120 s
blocks, ~720/day, ~21,600/month, **~130,000 in six months**. These are **real
outputs with real keyholders** — no custody trilemma (§7.2), nothing synthetic,
nobody who can rule them out.

**A deliberate gap between *chain launch* (mining starts) and *economic launch*
(exchange listing, merchant onboarding, Aggora going live) lets the tree reach
six figures of genuine outputs before the first user needs privacy.** This is
not padding. It is letting the chain age, and it costs nothing cryptographically.

⚠️ **Caveat I have not resolved:** Monero coinbase outputs are structurally
identifiable (they originate in `miner_tx`), so an adversary can filter them
exactly as they would filter dummies (§7.1) — **unless miners spend them**, which
economically they do, since mining must be paid for. So the cover this provides
is **miner economic activity, not the coinbase outputs themselves**, and its
strength scales with how many independent miners actually sell rather than hold.
**Needs checking against how FCMP's tree treats coinbase outputs** before being
relied on.

### 8.4 ✅ Fix 3 — deterministic refresh phase, derived from the output `[NEW]`

Once refresh resumes it becomes AGC's structural advantage — see §8.5 — but only
if it stops bursting. Today every wallet refreshes near epoch boundaries, which
produces a monthly system-wide spike (D-2(a)) and compresses every output into
one age bucket (D-4).

**Proposal: derive each output's refresh phase deterministically from the output
itself.**

```
refresh_height(o) = epoch_start(o) + ( H("agc-refresh-phase" ‖ o.pubkey)
                                       mod BLOCKS_PER_EPOCH )
```

- **Spreads refreshes uniformly across the epoch** instead of bunching them —
  turns a monthly burst into a continuous stream.
- **Leaks nothing:** the output pubkey is already public, and the phase is
  uniform over the epoch and independent across outputs.
- **Needs no coordination, no consensus change, no new state** — any wallet
  computes it from data it already has.
- **Spreads the age distribution**, which is D-4's actual complaint, rather than
  compressing everything into "refreshed this epoch."

> ### ✅ RESOLVED 2026-08-21 — the public/private dichotomy below was FALSE
>
> **Ege, party review.** I posed this as a trade: public phase gives
> cross-wallet determinism but creates a derivable deadline; private phase kills
> the deadline but loses determinism. **The two were never coupled, and the
> error was mine.** `deanonymization-review.md`'s concern is that *"refresh
> policy left to wallet implementers will **differ between wallets and drift
> over releases**"* — a worry about the **algorithm** being unspecified, **not**
> about the output being unpredictable. Specify:
>
> ```
> phase = H("agc-refresh-phase" ‖ output_pubkey ‖ owner_view_secret)
>         mod BLOCKS_PER_EPOCH
> ```
>
> Every conforming wallet runs **the same function** — identical uniform
> distribution across implementations, no drift, no wallet fingerprint,
> count-based mechanisms stay stable. And **no observer can compute any
> particular value**, lacking the view secret. Determinism *of the algorithm*
> and privacy *of the output* at once.
>
> **Attacked and held (Jean, same session):** cross-output correlation — none,
> distinct `output_pubkey` gives independent phases under the random-oracle
> model already assumed everywhere else. Repeated observation of one output —
> does not arise: an output is refreshed **once**, and is thereafter a new
> output with a fresh pubkey and a fresh phase. No second sample exists.
>
> **Status: candidate, not certified** (Ege's own epistemic rule) — wants the
> same G7 pass as everything else, though neither he nor Jean can currently
> break it. **This resolves D-2(a)'s burst and D-4's age compression, both of
> which are live under RingCT today — so it stands independent of the deferred
> FCMP work below.**

⚠️ **Why deterministic rather than D-2's suggested "wallet-local random
offset":** `deanonymization-review.md`'s own closing concern is that *"if refresh
policy is left to wallet implementers it will differ between wallets and drift
over releases, making any count-based mechanism's behaviour unstable for reasons
nobody can see."* A wallet-local offset has exactly that failure mode and
becomes a **wallet fingerprint** — different implementations, different
distributions. Deriving the phase from the output makes every correct wallet
behave identically. **This is a concrete answer to a stated open problem, not
just a cold-start measure.**

⚠️ Unresolved: an output's phase is publicly computable, so an observer knows
*when* a given output is due. Whether that is exploitable — it is a property of
the output, not the owner, and every output has one — needs G7. Compare
`architecture.md:364`'s already-recorded warning that *"a derivable deadline
shrinks the anonymity set."* **That warning applies here and I have not answered
it.** It may argue for phase = `H(output ‖ owner-secret)`, which keeps the spread
but makes the schedule private — at the cost of losing cross-wallet determinism.
The two goals are in tension and I have not resolved which wins.

### 8.5 The reframe worth keeping: AGC has protocol-guaranteed cover traffic

After the cold-start window, universal refresh means **every live output emits a
transaction every epoch, independent of economic demand.** On a chain with `M`
live outputs that is a **floor of `M` transactions per epoch** — cover traffic
generated by real keyholders, indistinguishable from real spends because *it is
real spends*, with no trilemma and nobody who can rule it out.

**No other chain has that.** Monero's traffic is purely demand-driven; a quiet
week is a genuinely quiet week. AGC's traffic has a hard floor set by how many
coins exist.

The corpus currently books this only as a cost (D-2 HIGH, D-4 MED-HIGH). **Both
are true at once, and which one dominates is decided by whether the fixes in
§8.4 and D-2 are implemented** — randomised phase, broadcast decoupled from
client-online time, per-session volume caps. Those are not merely harm
reduction; **they are what converts the mandate from a fingerprint into a
crowd.** That reframing is, I think, the most valuable thing in this section.

### 8.6 On whether to launch with FCMP after all

**My answer: the cold-start argument does not override §10.1 — but it does
strengthen the case for prioritising the merge.**

Against launching on it: at cold start FCMP gives you *all N* outputs where
RingCT gives you 16 — but on a young chain N is small either way, and 1,000 is
not privacy. **The cold-start fix is time (§8.3) and not forcing early spends
(§8.2), and both work identically under RingCT.** Meanwhile §10.1's objection is
unchanged: shipping unaudited upstream code as the privacy foundation.

**But one genuine argument for FCMP that §10.1 does not make, and that is
AGC-specific:** FCMP **eliminates decoy selection entirely** — there are no
decoys, membership is over the whole set. **D-4 exists only because RingCT needs
plausible decoys and AGC's mandatory refresh destroys age plausibility.** Under
FCMP, D-4 does not arise.

> **AGC has a stronger reason to want FCMP than Monero does, because demurrage
> actively degrades the thing RingCT depends on.** §10.1 calls the eventual merge
> *"a pure bonus."* On this reading it is not a bonus — it is the structural fix
> for a MED-HIGH finding that currently has no other answer and is marked
> **needs G7**. That should change how the merge is prioritised, without
> changing the decision not to launch on unfinished code.

### 8.7 What I would actually do, in order

| # | Action | Cost | Blocks |
|---|---|---|---|
| 1 | **F2 default: no background refresh before `H_COLDSTART`** (§8.2) | Wallet policy; F2 unwritten | Resolve the §8.2 subsidy-qualification conflict first |
| 2 | **Promote A6 (onion by default) to a launch blocker** (§5) | Deployment decision | — |
| 3 | **Deliberate gap between chain launch and economic launch** (§8.3) | Sequencing only | Check coinbase distinguishability |
| 4 | **Deterministic refresh phase** (§8.4) | Small wallet change | G7 on the derivable-deadline tension |
| 5 | **Disclose the cold-start window honestly** — §9.4's *"not trustless"* posture already commits to this; a young chain's small pool is exactly what that stance exists to say out loud | Free | — |
| 6 | **Write the FCMP++ merge trigger down, with an owner** (§7 open) | Free | — |

**None of 1–6 requires new cryptography, and none requires anyone to hold keys
to a fake crowd.** That is the test every earlier proposal failed.

---

## 9. Open

⬜ **Does the FCMP++ merge trigger have an owner?** §10.1 decides *"merge later
once live + audited"* — no one is assigned to watch Monero's milestone, and no
condition is written down beyond that phrase.

⬜ **Should A6 be promoted from deployment decision to launch blocker?** §5's
argument is new and, in my reading, correct. It is a sequencing call, not a
cryptographic one.

⬜ ~~**Does anything legitimate remain of output padding?**~~ — **CLOSED
2026-08-21 by §7.2.** The "keyholder refreshes them" variant I left open is
trilemma branch (b): whoever holds those keys can deanonymise every real user by
elimination. All three custody branches fail. **Synthetic output padding is dead
in every form analysed** — not on cost, on construction. Re-proposing it requires
answering *"who holds the keys, and why are they not then a total-deanonymisation
capability?"*

⬜ **P2P node count and independence at launch (§7.5)** — a genuine gap with one
passing mention corpus-wide. ⚠️ Naming it is not proposing a node-incentive
mechanism; those carry their own attack surface, and Monero has none either.

⬜ **Base-layer traffic-volume correlation at launch (§7.4)** — the "low volume
is the common case, not the edge case" finding exists for payouts only and
should be carried to base-layer transaction timing. Interacts with **D-2**
(refresh timing) and **D-4** (age distribution); may want G7 alongside them.

⬜ **The n−1 elimination attack now spans two layers (§7.3)** — tracked at the
payout batch (§5.6.7, *"no defence at all"*), untracked at the base transaction
set, where it is cheaper for the attacker. Should be one entry, not one and a
gap.

⬜ **Jean's lane:** whether dummy outputs bearing city tags could distort
qualification, `SUBSIDY_MIN_INFLOW`, or the equal-mint purpose (§3.4).

⬜ **Sources.** The proposal as brought cited "The Free Haven Project" and
"Monero" as backing. I have **not** retrieved or verified those citations; every
claim I have checked above is against AGC's own documents and code. The FCMP++
readiness claim in §10.1 is dated *"as of mid-2026"* and **should be re-checked
against Monero's repository before any decision here** — it is the one input
that may legitimately have changed.
