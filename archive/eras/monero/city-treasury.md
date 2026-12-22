# The City Treasury — consolidated mechanism reference

> 🜁 **Aleo base change (2026-09-17):** read [`ALEO-BASE-CHANGE.md`](ALEO-BASE-CHANGE.md) before acting on anything here — it is the canonical register of what the move off Monero preserved and what it broke.
>
> ⚠️ **The economics survive (`T/(T+H) = d/(σ+d)`, §6.5's symbol table); the keyless-treasury *construction* does not.** Aleo mappings are public.

> ⛔ **Ideas this document rejected live in [`rejected-ideas.md`](rejected-ideas.md)** — the reasoning that killed each one, so none is re-proposed without it.

> **Scope:** every mechanism of a city treasury in one place — what it is, how
> value enters, what is published, how value leaves, and whether the treasury
> itself is subject to demurrage.
> **Consolidates:** architecture.md §5, §5.5, §7.2, §8.2; the R5 reference crate
> (`reference/treasury/`); and the decisions recorded in §6 and §8 below.
> **Status of decisions here:** binding. `[RESEARCH-GRADE]` items still require G7.
>
> ### ⛔ AMENDED 2026-08-28 — **O-1 IS REMOVED FROM AGC.** The destination city is PUBLIC.
>
> **Canonical statement: [`architecture.md`](architecture.md) §4.3.1 — quote that block,
> do not paraphrase it.** A settlement **declares its destination city as a plaintext
> roster index**; consensus credits that treasury directly. **7.201 GB → ~2.46 KB**
> ([`Block-size-constraints.md`](Block-size-constraints.md) §7F.1).
>
> **What is unchanged, and it is most of this document:** the amount stays committed;
> the per-output city tag stays committed; ring signatures are untouched; §4's two
> published counters, the `k_in` gate, coarse buckets, the §5.6 global batch, §6's
> demurrage exemption and Air all stand exactly as written.
>
> ⛔ **Every mention of O-1 below is HISTORICAL.** Two sites where its removal does real
> work are marked in place: **§2.1's "crowd" argument** (O-1 was one of its three legs)
> and **§3.3**. ⬜ **G14 — the OUTFLOW side — is NOT decided by this.**
>
> **Last updated:** 2026-08-28

---

## 0. Invariant — value never crosses city boundaries

**Value raised by one city never becomes value spendable by another.** Demurrage
paid by a city's holders belongs to that city's fund, permanently. No mechanism
may move it to a different city's treasury.

This is a design principle, not an optimisation: a resident's incentive to accept
demurrage at all is that it funds *their* community. Any leak across the boundary
breaks that bargain and turns the fee into an ordinary tax.

> ✅ **The §8.2 pooling conflict is RESOLVED (2026-08-12, §2.1).** Every roster city
> now hosts its own treasury, so no demurrage is ever credited to a different city
> and this invariant holds on the inflow path without exception. `ROSTER_MIN_POPULATION`
> survives only as a *publication* threshold — small cities publish their counters
> as a group while each keeps its own balance.
>
> ⚠️ **NARROWED 2026-08-12 by §6.6, deliberately.** The rule above barred *any*
> leak across the boundary. The **Air drain removes balance above a cap from a
> city permanently**, at ~2%/yr, to miners — and **only from a city that has
> demonstrated it can spend**; one whose outflow counter has never moved is exempt
> entirely ([`Air-as-a-mechanism.md`](Air-as-a-mechanism.md)). Miners are not a city
> (`architecture.md` §10.3 keeps their location unknowable), so **no city gains at
> another's expense** and the ranking [`Purpose.md`](Purpose.md) §0 refuses is not
> reintroduced — but value does leave, and calling that compatible would be false.
> **The invariant now reads: *no city's value may become another city's value*** —
> strictly weaker than *no value may ever leave*. Accepted because the alternative
> is an unbounded ratchet on cities that *can* spend. ⚠️ Note the gate means
> §6.5.1's 100% case is **exempt, not fixed** — see §6.6.2. Full reasoning:
> [`Air-as-a-mechanism.md`](Air-as-a-mechanism.md); the options rejected:
> [`rejected-ideas.md`](rejected-ideas.md) AIR-1…4 and CT-8…10.

---

## 1. The keyless model — there is no holder

**The treasury lives strictly on the blockchain. No person or server holds its
key** (§5.1). The reference implementation is three fields
(`reference/treasury/src/treasury.rs`):

```rust
pub struct CityTreasury {
    city: CityId,
    balance: RistrettoPoint,   // Σ inflow commitments
    deposits: u64,             // bookkeeping only, not consensus-critical
}
```

No key field. No opening. `deposit()` is *"pure point addition that anyone can
apply and re-verify; no authority is consulted."*

**Why keyless.** A holder is an attack surface. Anyone who could authenticate as
"the person holding Berlin's treasury" could be coerced, subpoenaed or
compromised into draining Berlin. No such person exists to pressure. The
consequence is that **authenticity never attaches to a person** — it attaches to
proofs (§3, §4) and, for release only, to a signed attestation (§5).

**Deposits are one-way.** Value enters freely and leaves *only* by a verified-tick
payout. There is no withdrawal path. This property is load-bearing for §6.

---

## 2. Lifecycle and pooling

**Creation on demand** (§5.2): when a user joins and their entered city has no
treasury, one is created; otherwise they attach to the existing one. Matching
uses the canonical city dataset shared with Aggora's geo-finder, so names don't
fragment.

> **Leak contained:** if creation were a visible on-chain event, the first user
> from a small town is publicly "the creator of Smalltown node." Mitigated by
> hidden identity (§3) and by making creation indistinguishable from ordinary
> activity.

**Small-city pooling** (§8.2 — the most important privacy rule). Below
`ROSTER_MIN_POPULATION`, a city has no crowd to hide in. `RouteOutcome` encodes the
three outcomes:

| Outcome | Meaning |
|---|---|
| `Credited { treasury, pooled_from: None }` | city is above threshold; credited directly |
| ~~`Credited { pooled_from: Some(city) }`~~ | ❌ **removed (§2.1)** — every roster city now hosts its own treasury, so nothing is ever credited to a neighbour |
| ~~`Suppressed { from }`~~ | ❌ **removed (§2.1)** — there is no longer a city without a treasury |

Pooling target selection (`routing_target`) is a **deterministic public function
the wallet evaluates locally** — like the city pick itself — so pooling does not
leak the source city.

### 2.1 ✅ RESOLVED — separate the *crowd* from the *balance* (2026-08-12)

**Decision. Every roster city hosts its own treasury, so no demurrage is ever
credited to a different city, and there is no tier below which a city is a lesser
member. `ROSTER_MIN_POPULATION` is *not* a gate on anything — it sizes the roster, and
that is its only job (settles G1).**

#### The problem was misdiagnosed, and that is why every option looked expensive

An earlier revision framed pooling as a privacy mechanism that unfortunately violated §0, and listed four costly ways out. **That was wrong about the cause.** A small city is not pooled because pooling protects it — **it is pooled because it has no treasury to be credited to**, and the filter that creates that situation exists for **cost, not privacy** (O-1 is `O(n²)`; the ~15,000 → ~4,400 cut is about 12× less work).

> ⚠️ **`ROSTER_MIN_POPULATION` was doing two jobs and only one was documented.** §8.2 presents it as a privacy threshold. **Its binding function was bounding O-1's cost.**

**Full record: [`rejected-ideas.md`](rejected-ideas.md) → [CT-15](rejected-ideas.md#ct-15).**

#### The privacy job is already done, by mechanisms that move no value

Three things built *after* this section was first written cover what §8.2 pooling
was reaching for, and none of them touches a city's balance:

| Concern | Handled by |
|---|---|
| Which city a deposit credits | ⛔ **NO LONGER HANDLED — the destination is PUBLIC as of 2026-08-28 (§3.3).** ~~**O-1** (§3.3) — every treasury updates, all but one by zero~~ |
| A small city's delta being one person's spend | **`k_in`** (§4.2) — it simply does not publish; the delta rolls forward |
| How few depositors a city has | **coarse buckets** (§4.2.2) — never an exact count |
| Which output a payout recipient holds | **the global batch** (§5.6) — §5.6.1 already calls this *"pool the anonymity set, not the value, applied to outflow"* |

#### What "pool the anonymity set, not the value" actually means

This section previously called that the only option satisfying both rules, and the
hardest to build. It is neither exotic nor new — it is a separation this document
had been conflating:

| | Pooled | Separate |
|---|---|---|
| **Before** | the **balance** — value credited to another city | — |
| **Now** | the **crowd** — a quiet city's deposits hide among all deposits chain-wide, via O-1, and it publishes nothing until `k_in` is met | each city's **balance**, in its own treasury |

~~The crowd was never something a city needed a *neighbour* for. O-1 already hides which treasury any deposit credits, across the whole roster — so the anonymity set is chain-wide by construction, and no grouping by geography is needed at all.~~

> ### ⛔ REVERSED IN PART, 2026-08-28 — **this is the one place O-1's removal does real damage**
>
> The paragraph above rested on O-1 supplying a **chain-wide** anonymity set. **O-1 is
> gone** (§3.3), so a small city's deposits **no longer hide among all deposits
> chain-wide** — each declares its destination.
>
> ✅ **What still holds:** the argument against pooling **balances** is untouched, and
> §0's invariant is safe. `k_in` and coarse buckets still protect the counter.
> ⛔ **What does not:** *"no grouping by geography is needed at all."*
>
> ### ✅ THE REPLACEMENT — **specified 2026-08-28**, and it is narrower than first stated
>
> ~~Small cities publish their ROUTING TAG as a pool.~~ ⛔ **Not that.** The condition
> bundled two problems and **only one was structural:**
>
> | | |
> |---|---|
> | **(a) a small city cannot supply 15 ring decoys** | ⛔ **structural — rings do not form.** ✅ **Fixed** |
> | **(b) its user count is countable** | ⚠️ **informational — [D-8](deanonymization-review.md)'s headcount, ruled `MEDIUM` and accepted** |
>
> ✅ **The rule: cities are grouped for DECOY SELECTION only, never for the declaration**
> (`architecture.md` **§4.3.7**). The declared index stays the **exact city**, so
> consensus credits correctly and **§0 is untouched — group the crowd, never the
> balance.** A town of 47 users draws its ring from a group holding thousands.
> **Zero bytes on the wire, and NOT a genesis-frozen constant.**
>
> ⛔ **Pooling the *declaration* was considered and would not have fixed (b) anyway**
> without an oblivious credit inside the group (~640 B/tx) **and a different transaction
> shape for small cities, violating F-6.**

#### What `ROSTER_MIN_POPULATION` is actually for ✅ (settles G1)

> ### 📌 THE CANONICAL STATEMENT — quote this, do not paraphrase it
>
> **`ROSTER_MIN_POPULATION` = 40,000 people — the minimum population for a city to be official on the roster. That is its only job.**
>
> | | |
> |---|---|
> | **Name** | `ROSTER_MIN_POPULATION` *(renamed from `MIN_POPULATION`, 2026-08-22)* |
> | **Value** | **40,000 people** — ⛔ **a hard number, fixed by the founder 2026-08-22** |
> | **Means** | a city with ≥ 40,000 people is **official on the roster**; below it, the city is not on the chain at all |
> | **Yields** | a roster of **~15,000 cities** — ⚠️ *a different quantity from the floor; never conflate the two* |
> | **Gates** | ⛔ **nothing downstream.** Every roster city hosts its own treasury and receives **Earth** and **Water** unconditionally |
> | **Frozen** | **genesis freeze list under G3** ([`roadmap.md`](roadmap.md) §4) — with the *compiled roster*, since `N` is floor × dataset |
> | **In code** | `ROSTER_MIN_POPULATION: u64 = 40_000` — `reference/city-dataset/src/routing.rs` |
>
> ⚠️ **Why the name has a `ROSTER_` prefix.** The old name `MIN_POPULATION` read like
> a per-city eligibility floor and **was used as one**, which produced a real
> documented bug. The prefix exists so it cannot be reached for as a gate again.

**It sizes the roster, and nothing else.** It is the criterion by which the
canonical city list is compiled — *which places exist on the chain at all* — chosen
so the list approximately maps inhabited Earth and **every inhabited part of the
planet has a chance to participate**. A floor of **40,000 people** yields a roster
of roughly **15,000 cities** — the two numbers are different quantities and are now
kept distinct throughout.

> ⚠️ **It is not a gate on anything downstream**, and treating it as one is what
> produced the contradiction above. Once a city is on the roster it is a full
> participant: it hosts its own treasury, receives its own demurrage, and is
> counted like any other. **There is no tier below which a city is a lesser
> member.**

**So publication is gated by `k_in` alone** (§4.2) — actual deposits in a window,
not headcount from a dataset. That is the right measure and §5.7 already says so:
*"`ROSTER_MIN_POPULATION` counts a city's real inhabitants — a poor proxy, since Berlin
passes with 3.5 million residents while possibly having four AGC users. The
anonymity crowd is made of participants."* A quiet city publishes nothing until it
has a crowd, whatever its population, and a large city with four users is treated
exactly as such.

> ✅ **RENAMED 2026-08-22 — `MIN_POPULATION` → `ROSTER_MIN_POPULATION`, in code and
> in every document.** The old name read like a per-city eligibility floor and was
> used as one; `routing.rs` once documented it as *"minimum population for a city to
> host its own treasury."* **The `ROSTER_` prefix exists so it cannot be reached for
> as a gate again.** Done in `city-dataset` and `treasury`, 13 tests green
> (`ROSTER_MIN_POPULATION` in `reference/city-dataset/src/routing.rs`). This closes
> W2's rename item.

✅ **Both numbers are now fixed and distinct** (2026-08-12), removing an ambiguity
in which "40,000" had been used for both:

| | |
|---|---|
| `ROSTER_MIN_POPULATION` | **40,000 people** — the minimum population for a city to be **official on the roster**. ⛔ **Hard number, fixed 2026-08-22**; genesis-frozen under G3 |
| Roster size | **~15,000 cities** — what that floor yields |

⬜ The exact count must be confirmed against the real dataset when it is compiled;
~15,000 is the working figure and every downstream table here is computed on it.

#### ~~⚠️ The cost — this makes G7 a hard prerequisite~~ ✅ **DISSOLVED 2026-08-28**

> ✅ **No cost in AGC has a term in `n` any more.** O-1 is removed (§3.3) and the
> `2·N·32` roster membership proof with it. **The log-sized one-of-many proof is no
> longer a prerequisite for anything on the treasury path** — G7 still owns the spend
> proof and R9, which are unaffected. **Kept as the record of what the resolution cost
> while it stood.**

Giving every city a treasury means **`ROSTER_MIN_POPULATION` no longer bounds O-1's
cost**, which now runs at full roster size always:

| | Ops per deposit proof |
|---|---|
| `O(n²)` at n = 15,000 | **225,000,000** |
| `O(n log n)` at n = 15,000 | **208,090** — ~1,080× cheaper |

**The log-sized one-of-many proof (Groth–Kohlweiss / Bulletproofs) stops being a
production nicety and becomes a prerequisite.** §3.3 already names it and it is
already **G7**, so this resolution transfers G13's cost onto an existing dependency
rather than creating a new one.

> ⛔ **And it is NOT sufficient (2026-08-22).** The log-sized proof fixes O-1's
> *verification* (~8 h → ~78 ms) and leaves the **`n` update commitments — 480 KB
> per transaction**, which exceeds an entire block. **The settlement cadence has to
> change as well.** Canonical figures and the only recorded route (candidate D):
> [`Block-size-constraints.md`](Block-size-constraints.md) §7.

#### ⬜ One detail left open

Group publication and §5.2's sufficiency check need reconciling: consensus checks
`debit ≤ inflow − outflow` per city and so needs true per-city figures, while group
publication deliberately withholds them. In practice a very small city is almost
certainly below §5.7's quorum and therefore never releases anything — but *"almost
certainly"* is not a consensus rule, and the interaction should be specified rather
than assumed.

#### What must change in the reference crate

- `TreasuryBook::new` creates a treasury for **every roster city**, not a filtered
  subset.
- `RouteOutcome::Credited { pooled_from: Some(..) }` and `RouteOutcome::Suppressed`
  become unreachable on the routing path and should be **deleted**, along with
  `routing_target`'s neighbour search — dead code, not a contradiction to manage.
- `ROSTER_MIN_POPULATION` moves out of `city-dataset::routing` to the publication layer.

> **G13 is now one problem, not two.** What remains is the membership side — cities
> that never reach quorum (§6.5.1) — which this does not touch.

---

## 3. Inflow — how demurrage enters

Three mechanisms compose. None involves a signature or an authority.

**3.0 The settled funding picture** — three sources, deliberately different in kind.

| Source | What it is | Shape over time | Creates supply? |
|---|---|---|---|
| **Demurrage** (§3.1–3.3) | existing coins moving from a city's holders to its own treasury | tracks the city's real activity | **no** — a transfer |
| ~~**`s`, bootstrap subsidy** (§3.5)~~ | ⛔ **REMOVED 2026-08-21** — no share of the block reward is redirected; miners keep 100%. See §3.5 and `architecture.md` §10.3 | — | **no** |
| **`X`, permanent stream** (§3.7) ⛔ **AMENDED 2026-08-28: `X` is PER-CITY (10,512/yr fixed); `X_total = 10,512 × N` — [`Earth`](Earth-as-a-mechanism.md) §0A** | an amount equal to tail emission *at N = 15,000*, minted for cities | negligible early, flat forever from year 15 | **yes** — the only addition ✅ *Confirmed unconditionally 2026-08-21: the Foundation was removed from AGC entirely (`Foundation-as-a-mechanism.md`), so `X` is again the sole supply addition with no pending exception.**mint**, and §4.9.1 shows it out-mints `X` over the long run (167.87B vs 157.68B by year 1000). If the Foundation is adopted, there are two supply additions, not one.* |

Only demurrage funds a city from its **own** circulation, and that is the Wörgl
bargain (§0). The other two are launch scaffolding and a permanent floor
respectively.

**Denomination is settled** (architecture.md §10.0): Monero's 12 decimals are
redenominated to **9**, so the supply ceiling reads
**18,446,744,073 AGC** and the tail **600 AGC/block**, and every figure in these
documents is computed on that basis. The emission constants are atomic-unit
values and are unchanged, so the redenomination moved no ratio.

> ⛔ **`s` WAS REMOVED 2026-08-21 — this table is HISTORICAL.** With `s` gone, a qualifying city receives **`X` alone: 157,680,000 ÷ N per year, flat and forever** (157,680 AGC/yr at 1,000 cities). The `s` and Total columns below describe a mechanism that no longer exists. See `architecture.md` §10.3.

What a city actually receives, at `s` = 10% with 1,000 qualifying cities *(updated 2026-08-20 for `EMISSION_SPEED_FACTOR_PER_MINUTE` = 21 — architecture.md §10.5; main curve now exhausts year 15, not year 9)*:

| Year | `s` | `X` | Total | Per city |
|---|---|---|---|---|
| 1 | 408,939,198 | 157,680,000 | 566,619,198 | **566,619** |
| 3 | 247,723,951 | 157,680,000 | 405,403,951 | 405,404 |
| 5 | 150,064,254 | 157,680,000 | 307,744,254 | 307,744 |
| 9 | 55,067,552 | 157,680,000 | 212,747,552 | 212,748 |
| 15+ | 0 | 157,680,000 | 157,680,000 | **157,680** |

> **Two mechanisms were tried and removed** — §3.4's growth bonus (unfair to small
> cities) and §3.6's cumulative milestones (sound but not worth their complexity).
> Their records are kept because the reasoning is reusable, chiefly: **reward the
> total, not the rate**, and **measure supply impact as an annual rate, never a
> lifetime total.**

---

**3.1 Amount correctness.** The F1.3 spend proof
(`reference/spend-proof/`) binds the demurrage owed to the *real* ring member's
amount and age, over a hidden ring. This is what stops decoy-stuffing (a hoarder
padding the ring with one brand-new decoy to owe ~0). ~~`[RESEARCH-GRADE]`~~

> ✅ **CONSTRUCTION SETTLED 2026-08-28 — "linear plus one".** A **fourth aggregated CLSAG
> statement** (ring-dependent, linear, `+32 B/input`) **plus one ordinary Bulletproofs+
> range proof on a public commitment** (ring-independent). **+160 B total.**
> `architecture.md` **§4.3.5**, conditional on **§3.2(2)**'s redefined demurrage rule.
> ⛔ **Still `[RESEARCH-GRADE]` for the AGGREGATION PROOF** — CLSAG is proved for two
> statements, not four. **G7.**

**3.2 Destination validity.** The output's city tag is checked by a 1-of-N
membership proof against the public city roster
(`city-tag/membership.rs`: `prove_membership` / `verify_membership`, `Roster`).
A tag not opening to a real city is rejected with
`RouteError::InvalidMembershipProof`.

> **Why membership and not equality.** The earlier pairwise same-city equality
> proof required *someone* to know the treasury's blinding `r2`. If `r2` is
> secret, a key exists that authorises routing → violates §5.1 keylessness. If
> `r2` is public, anyone can test every output against every city → violates
> §5.3 hiding. Membership makes the question vanish: **no treasury blinding
> exists anywhere.** (C-1, resolved.)

**3.3 ~~Destination privacy — O-1 oblivious credit~~ ⛔ REMOVED 2026-08-28. The destination is DECLARED.**

> ### ✅ What replaces it
>
> **A settlement declares its destination city as a plaintext roster index `c`.**
> Consensus checks `c ∈ roster` — an integer comparison — and applies
> **`treasury[c].balance += C_dem`**, a single point addition on the commitment.
>
> | | |
> |---|---|
> | Destination city | ✅ **PUBLIC** |
> | Demurrage amount | ⛔ **HIDDEN** — a Pedersen commitment, never a plaintext integer. *A plaintext amount inverts `d / (1 − 0.995^months)` and reads the payer's balance* |
> | Per-output city tag | ⛔ **HIDDEN** — still a commitment (`architecture.md` §4.2) |
> | Which ring member was spent | ⛔ **HIDDEN** — rings untouched. ⚠️ **QUALIFIED: [D-8](deanonymization-review.md) — `MEDIUM`, accepted** |
>
> ⬜ **The one remaining obligation:** prove the declared `c` equals **the real ring
> member's** committed tag — over the **ring (16)**, not the roster (15,000), sharing
> the spend proof's challenge. ✅ **`+32 B per input`** — ✅ **CONSTRUCTION SETTLED 2026-08-28** — it folds into CLSAG as a third aggregated statement (a commitment to zero over `G`, the same species CLSAG already aggregates) for **`+32 B per input` and zero extra responses**: `architecture.md` **§4.3.4**. ⛔ **The SECURITY PROOF is not settled** — CLSAG is proved for two aggregated statements, not three. **G7 item, not an afternoon.**

~~A deposit updates **every** treasury at once: the real target by the demurrage amount, all others by a commitment to zero, plus a proof that exactly one update is nonzero and they sum to `C_dem`. Since a commitment to `0` is indistinguishable from one to `amount`, the observer cannot tell which treasury grew (`reference/treasury/src/oblivious.rs`). `[RESEARCH-GRADE]`, `O(n²)`; production wants a log-sized one-of-many proof. Needs G7.~~

~~**O-1 is retained and still necessary** under the transparency decision (§4). Deposits must be credited *during* a window without revealing the destination, or the window gate is pointless. Its guarantee weakens from "destination never known" to "destination hidden among `≥ k_in` deposits for up to 5 days, then revealed only in aggregate." Reduced, still load-bearing. **Do not remove it.**~~

⚠️ **The paragraph above is why O-1 survived as long as it did, and it contains the
error worth keeping.** It reasoned that the window gate is pointless without a hidden
destination. **It is not.** The gate protects **the counter** — how much, and how few
depositors — and those are still protected. **What the gate never protected was the
declaration itself**, which is why windowing was *also* not a way to buy the privacy
back once the destination went public. 📐 *A mechanism can be load-bearing for one
property and irrelevant to the one it is being defended with.*

**3.4 Growth bonus — ❌ REMOVED (2026-08-10).** It minted 5% of a city's
above-high-water demurrage inflow, and was **removed as unfair to small cities**:
it rewards *absolute* growth, paying 1,000× more for identical relative
achievement. **Full record: [ARCH-1](rejected-ideas.md#arch-1).**

**3.5 Bootstrap subsidy `s` — ⛔ REMOVED FROM AGC, 2026-08-21.**

> ⛔ **`s` does not exist. Miners keep 100% of what they mine.** No share of the
> block reward is redirected to cities in any year. **`X` (§3.7) is now the only
> protocol flow into city treasuries**, alongside a city's own demurrage.
>
> ⛔ **REMOVED 2026-08-22 — both constants are gone; Earth mints to every roster city
> unconditionally ([`Earth-as-a-mechanism.md`](Earth-as-a-mechanism.md) §2). Historical
> text below.** ~~⚠️ **`SUBSIDY_MIN_INFLOW` and `SUBSIDY_CAP` SURVIVE** — they gate `X` as well as
> they gated `s`. Their names are now misleading and a rename is owed.~~
>
> **⛔ Full record — the mechanism, why it was removed, the rejected
> double-counting objection, and the front-loaded-emission lesson that outlives it:
> [`rejected-ideas.md`](rejected-ideas.md) → [ARCH-7](rejected-ideas.md#arch-7);
> terse record `architecture.md` §10.3.**

**3.6 Cumulative milestones — ❌ REMOVED (2026-08-10).** It minted 5% of each
power-of-ten cumulative-inflow milestone, vesting two years later — size-neutral
where §3.4 was not, but carrying per-city vesting state and four tuned parameters.
**Full record, including the three results that outlived it:
[ARCH-2](rejected-ideas.md#arch-2).**

> `u128` cumulative counters (§4.1) remain **required** — not because of the
> milestone ladder, but because the published inflow and outflow counters are
> unbounded flows and a wrapped counter makes the public balance meaningless.

**3.7 `X` — a permanent city stream, minted alongside emission.** `[G3]`

**Decision.** Each year an amount `X` equal in value to tail emission is minted and
allocated across city treasuries. **Miners keep 100% of the block reward** —
`X` redirects nothing. It runs **alongside** §3.5's bootstrap subsidy `s`, which
ends when main emission does. Full record: architecture.md §10.4.

From year 15 *(was year 10 — `architecture.md` §10.5 decided factor 21, 2026-08-20)*, when main emission exhausts, the rule is one sentence: *cities
collectively receive what miners receive.*

**Why this shape survived** where earlier proposals did not:

- **No security cost.** Miners are untouched, so §10.3's trade — a thinner mining
  reward exactly when hashrate is weakest (§10.2) — does not arise.
- **It does not compound.** `X` is a fixed *absolute* amount, so like tail emission
  it fades as a share of supply: 3.71% in year 1, 22.26% at year 9, **50.00% at year
  15 and every year after** *(was 2.12% / 0.80% / 0.33% at factor 20 — `X`'s share is
  now visibly larger throughout, since the same 157,680,000 is measured against a
  smaller main curve)*, with supply reaching **48.23B** rather than the ~31.5B the main
  curve alone would leave *(⚠️ 2026-08-22: includes Fire's 1.0B by year 100; was 47.23B
  before Fire, and 48.39B / 32.62B at factor 20)*. A mint proportional to
  demurrage is a fixed *percentage* and
  compounds instead — 6.1 trillion supply over
  the same century at 100% of demurrage. That variant is rejected for this reason.

**⚠️ It is a permanent stream, not a bootstrap mechanism.** `X` stays at 157,680,000
while year-one emission is 4.09B *(was 7.27B at factor 20)*, so during the entire bootstrapping window it is
still small — **~157,680 AGC per city per year** with 1,000 qualifying cities, unchanged, since `X` itself never moved. It
only matters from year 15 now, by which time an active city has had four extra years to build real demurrage income.

⛔ ~~**Both run** (2026-08-11). `s` and `X` are complementary and together cover a
city's whole life.~~ **SUPERSEDED 2026-08-21 — `s` was removed; only `X` runs.**
A qualifying city now receives **`X` alone: 157,680 AGC/yr at 1,000 cities, flat
from day one and forever**, plus its own demurrage. The table below is the
historical record of the two-flow design (`architecture.md` §10.3):

| Year | `s` | `X` | Total | Per city |
|---|---|---|---|---|
| 1 | 408,939,198 | 157,680,000 | **566,619,198** | **566,619** |
| 3 | 247,723,951 | 157,680,000 | 405,403,951 | 405,404 |
| 5 | 150,064,254 | 157,680,000 | 307,744,254 | 307,744 |
| 9 | 55,067,552 | 157,680,000 | 212,747,552 | 212,748 |
| **15+** | **0** | 157,680,000 | 157,680,000 | **157,680** |

*(Updated 2026-08-20 for the factor-21 decision — own derivation, cross-checked against `architecture.md` §10.5.)*

**Supply is unaffected by combining them.** `s` is a *redirect* — it changes only
who receives coins already minted. `X` is the sole supply addition ✅ *Confirmed unconditionally 2026-08-21: the Foundation was removed from AGC entirely (`Foundation-as-a-mechanism.md`), so `X` is again the sole supply addition with no pending exception.**mint**, and §4.9.1 shows it out-mints `X` over the long run (167.87B vs 157.68B by year 1000). If the Foundation is adopted, there are two supply additions, not one.* — so the combined
trajectory is **48.23B** at year 100 — ⚠️ **`X` is no longer the only addition**, since
[`Fire`](Fire-as-a-mechanism-for-Foundation.md) was accepted 2026-08-22 *(47.23B was
`X` alone; 48.39B at factor 20)*.

> **⚠️ `s` ends when main emission ends (~year 15).** Not a separate decision — it
> follows from the numbers. A permanent `s` would take 10% of the security budget
> forever (15,768,000 AGC/yr) to add less than a tenth of what `X` already gives, while
> thinning the mining reward §10.2 depends on to retire checkpointing. Clean
> division: ~~**`s` bootstraps and stops; `X` is permanent and costs miners nothing.**~~ ⛔ **SUPERSEDED 2026-08-21 — `s` was removed entirely, so there is no division left: `X` is the only protocol flow to cities, permanent from day one, and costs miners nothing.**

**Distribution — ✅ SETTLED (2026-08-11): divide `X` equally among all qualifying
cities.** Every place on Earth is valued the same, so the protocol mints the same
amount to every qualifying city and never ranks one against another. Full rationale
and consequences: [`Purpose.md`](Purpose.md).

> **This supersedes the earlier intent**, which was allocation by cumulative-inflow
> **milestone band** — cities bucketed by demurrage drawn, each band taking a
> fraction of `X`. Banding was chosen to compress the large-to-small range against
> a proportional split (which gives new cities nothing). It is dropped because it
> ranks cities by throughput, which is precisely what `Purpose.md` §0 refuses.
> Equal division also **removes the G19 dependency** and its boundary cliffs.
>
> ⚠️ **Accepted cost:** equal division sharpens the dilution attack
> (architecture.md §10.3). A junk city now draws a *full* share rather than sitting
> ⛔ *(moot — `SUBSIDY_MIN_INFLOW` removed 2026-08-22)* in the lowest band, so `SUBSIDY_MIN_INFLOW` becomes the primary defence and must
> be sized against a full share. See [`Purpose.md`](Purpose.md) §4.

**Fair launch (G9).** `X` is **new supply that would not otherwise exist** — `s`
redirected coins already being created, `X` creates more. The disclosure sentence
is correspondingly larger, and it changes a total that people check.

---

## 4. Transparency — two counters per city

**Decision (2026-08-10; supersedes the inflow-only decision recorded earlier the
same day — see §4.6). Each city publishes TWO monotonic counters: cumulative
demurrage INFLOW and cumulative OUTFLOW. Their difference is the spendable
balance, and it is public.**

**Purpose:** a fund nobody can see is a fund nobody contributes to — and a fund
whose *remaining* balance nobody can see is one a city cannot govern. Members
must be able to answer both "has my city raised money?" and "how much is left to
spend?" directly from the chain, with no permission and no trust in the Aggora
platform, and with both answers surviving the social layer's permanent loss.

### 4.1 What is published

| Quantity | Form | Cadence | Visible to |
|---|---|---|---|
> ### 🔴 H-5 — **BLOCKING, raised 2026-08-28. Read before building anything in §4.**
>
> **Two sections that are each defensible and cannot both be true as written:**
>
> | | |
> |---|---|
> | **§4 (here)** | per-city cumulative inflow is a **public integer**, and `r5-open-questions.md` records **O-2 as dissolved** precisely because *"all three terms are public integers, consensus compares numbers"* |
> | **`architecture.md` §4.3.1 (2026-08-28)** | the demurrage amount is a **Pedersen commitment, never a plaintext integer** — a plaintext amount inverts `d / (1 − 0.995^months)` and **reads the payer's balance** (ARCH-8's `V = 200 × accrued`) |
>
> ⛔ **The aggregate `Σ C_dem = (Σa)·H + (Σr)·G` can only be opened by someone who knows
> `Σr`, and NO PARTY DOES** — that is §5.1's keyless property, and it is **O-2's original
> statement verbatim.**
>
> 🔴 ***So the publication decision presupposes the opening it was supposed to enable.
> O-2 was not dissolved; it was moved and the move was not noticed.***
>
> ⚠️ **And it interacts with a ruling made hours earlier.**
> [D-8](deanonymization-review.md) was ruled `MEDIUM` on the explicit ground that
> **amounts stay hidden**. ⛔ **If inflow is genuinely a public integer AND D-8 makes
> outputs linkable into clusters, the pair reconstructs a running balance for a tracked
> entity — ARCH-8's forbidden object.** *Neither finding implies that alone.*
>
> ~~⛔ **Phase 2's epic breakdown is HELD on this.**~~ ✅ **UNHELD — resolved below.**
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


| Per-city cumulative demurrage **inflow** | public integer, atomic units, **monotonically non-decreasing** | one 5-day window, gated on `k_in` | everyone, from the chain |
| Per-city cumulative **outflow** | public integer, atomic units, **monotonically non-decreasing** | advances when a global payout batch releases (§5.6) — **no per-city gate is possible, see §4.2.1** | everyone, from the chain |
| Per-city **spendable balance** | `inflow − outflow`, derived | follows the two above | everyone, from the chain |

Both counters live on the same 5-day grid. Neither ever decreases; a payout
advances the *outflow* counter rather than reducing the inflow counter, so both
remain monotonic and both may be safely differenced (§4.4).

```
BLOCKS_PER_PUBLICATION_WINDOW = 3600      // 5 days @ 120 s/block
BLOCKS_PER_EPOCH              = 21600     // = 6 × BLOCKS_PER_PUBLICATION_WINDOW
```

✅ **Implemented.** Both constants exist and `BLOCKS_PER_EPOCH` is *defined in
terms of* the window, so the two grids cannot silently drift apart:
`reference/demurrage-core/src/params.rs` (`BLOCKS_PER_EPOCH = 6 *
BLOCKS_PER_PUBLICATION_WINDOW`) and mirrored bit-for-bit into
`node/monero/src/demurrage/agc_demurrage.h`. Both are consensus-visible; both
test suites pass against the change.

**Why 5 days, not a week.** The publication grid must nest exactly inside the
demurrage epoch grid. `21600 / 3600 = 6` — six identical windows per epoch,
forever. A 7-day window gives `21600 / 5040 = 4.29`, producing one ragged
epoch-straddling window per month whose delta is shaped unlike every other delta
— precisely the artifact an observer anchors on. 5 days also drifts across the
calendar, so there is no weekly rhythm to key on.

### 4.2 The publication gate (`k_in`)

A window publishes **only if it contains `≥ k_in` deposits**; otherwise the delta
rolls forward into the next window.

Calendar time is not an anonymity set — **cardinality is.** A 5-day window in a
city with three active wallets publishes a delta that *is* one person's spend,
however long the wait. `k_in` makes privacy track the actual crowd rather than
the clock, and makes quiet cities publish *less often* rather than publishing
something revealing on schedule. ⚠️ **`ROSTER_MIN_POPULATION` plays no part here** (§2.1). Publication is
gated by `k_in` alone — deposits actually made, not population from a dataset,
which §5.7 notes is a poor proxy. A quiet city publishes nothing whatever its size,
and a large city with four active wallets is treated as the small crowd it is.

> **Accepted consequence:** at launch, most cities roll forward continuously and
> publish nothing for months. This is correct behaviour. The website must show
> `last updated: <window>` and must never imply live data.

### 4.2.1 Why there is no equivalent gate on the outflow counter

`k_in` works because deposits may be *held* without consequence — a delayed
credit changes nothing consensus depends on. **The outflow counter cannot be
gated the same way**, and the reason is the lesson from §5.2:

Consensus checks `debit ≤ inflow − outflow` on every release, so it must use the
**true** cumulative outflow. Anything consensus validates in the clear is thereby
public. A "published" outflow figure that lagged the true one would therefore be
fiction: the real value would still be in consensus state, still public — and if
consensus instead validated against the lagged figure, it would under-count
spending and permit overdraft.

So the outflow counter always reflects reality, and a city whose share of a batch
is a single payout does move its counter by exactly that amount.

**Why that is acceptable:**
1. Aggora already publishes that payout's amount and payee in the clear, so the
   counter movement is *confirmation*, not new information.
2. It does not locate the output. Under §5.6 all cities release in one global
   batch with no output→treasury mapping recorded, so knowing Berlin spent 87
   never tells you *which* of the batch's outputs are Berlin's.

The protection therefore lives entirely in **`PAYOUT_BATCH_MIN` and the global
pool**, not in gating the counter. This is why §5.6 is load-bearing rather than
an optimisation.

### 4.2.2 ⚠️ UNRESOLVED — what the gate counts, and what counting exposes (G19)

§4.2 says a window publishes *"only if it contains `≥ k_in` deposits."* **Whose
deposits?** The spec does not say, and the two readings differ sharply.

**Chain-wide** — the gate fires uniformly for every city at once. Simple, but it
gives **no per-city protection**, which is the entire reason the gate exists. A
city with one deposit still publishes as long as the chain was busy.

> ⚠️ **What a "deposit" is depends on wallet policy, which F2 has not fixed.** A
> wallet refreshing its outputs in **one** transaction produces one deposit; one
> transaction **per output** produces many. So the count means *active wallets*
> under batching and *outputs held* under separate refresh — different quantities,
> and any mechanism keyed on the count inherits whichever F2 chooses. See the
> refresh-batching tension in `deanonymization-review.md`.

**Per-city** — the intended reading, and it requires consensus to know each city's
deposit count. O-1 (§3.3) hides a deposit's destination *during* the window, but
the count is still obtainable: each deposit can contribute a committed `1` to its
real city and `0` to every other, accumulating a per-city count commitment
revealed at window close, exactly as the amount is. Revealing "Halle: 4 deposits"
un-blinds no individual deposit. **So per-city counting is feasible.** The question
is what happens to that number.

#### ✅ Decided: the exact count is NEVER public — only a range

**Decision. A city's depositor count is published as a coarse bucket, never as an
exact number.**

The reason is the one that would otherwise undermine the gate entirely:

> ⚠️ **A gate implemented with a cleartext count would publish exactly how few
> depositors a city has** — which is worse than the amount it was added to
> protect. The gate exists so a published delta is not one person's deposit;
> a cleartext count simultaneously announces that the city has, say, five active
> wallets. That is a precise map of where every anonymity set is thinnest, which
> is the number an attacker needs in order to choose a target (§5.6.7).

**This rules out a cleartext count outright**, and it is not enough to compute the
count in the clear and merely *display* a bucket: anything consensus validates in
the clear is public regardless of how it is presented. The count must be
**committed**, with a **range proof** that it falls in the published bucket.

#### The bucket proof subsumes the gate

That cost is partly repaid, because one proof does two jobs:

> Proving *"count ∈ [lo, hi)"* with `lo ≥ k_in` **simultaneously proves
> `count ≥ k_in`.** The publication gate is discharged by the same proof that
> produces the bucket — there is no separate gate check.

So the choice is not "gate cheaply or bucket expensively." It is a single
mechanism: **commit the count, prove its bucket, publish the bucket, and treat
failure to reach the lowest bucket as failure to publish.**

Cost scales with **active** cities, not the ~15,000-entry roster — a city with no
deposits produces no proof. It does compound with the O-1 per-city cost, and the
two should be sized together.

#### Bucket design — coarse, with hysteresis

- **Coarse, roughly logarithmic** boundaries. What matters for anonymity-set
  reasoning is order of magnitude, and fine buckets approximate the exact count
  over time.
- **The lowest boundary doubles as `k_in`.** Below it, nothing publishes.
- ⚠️ **Hysteresis is required at boundaries.** A city whose count oscillates
  around a boundary would flicker between buckets, and flicker reveals proximity —
  narrowing the estimate to a point. Moving up should require exceeding the
  boundary by a margin, and moving down require falling below it by one.

#### And a prior question: does the gate earn its place?

Worth asking before choosing (a) or (b), because the answer may be neither.
What the gate actually protects against is narrow: a window in which a single
wallet's demurrage settlement is the city's whole published delta. That leaks
*"someone in this city spent, and their demurrage was X"* — no name, no
destination (O-1 already hid it), and demurrage settlement is not published by
Aggora the way payouts are. It matters mainly to an adversary already targeting a
person **whose city they know**.

Against that, (a) costs a public depositor count, and (b) costs a range proof per
city per window. **Both may be more expensive than the leak is worth.**

#### Still open (G19)

Ranges settle the shape — **per-city, committed, bucket-published**; a chain-wide
gate is ruled out (it gives no per-city protection) and so is a cleartext count.
What remains:

1. **The bucket boundaries**, whose lowest value is `k_in`.
2. **The hysteresis margin** at each boundary.

Blocks the F3 publication mechanism. Note the consequence for anything built on
top: a per-city depositor count is available **only at bucket granularity**, so a
mechanism keyed on it can react to a city entering a higher bucket, never to an
exact number.

### 4.3 What is still never published

| Quantity | Why it must stay hidden |
|---|---|
| **Individual** payout amounts | §8.1 vector 1 — amount match against Aggora's public payee list |
| Which on-chain output belongs to which recipient | §5.3 — one-time key `Q` |
| Which city funded a *specific* release | never recorded — the global batch omits the output→treasury mapping (§5.6.2) |

**Granularity is the whole defence.** Publishing cumulative outflow is safe *only*
because the counter advances once per window over a batch. If it advanced once
per payout, differencing two consecutive readings would yield that payout's exact
amount, and Aggora's public payee list would name the recipient. **The batch is
not a refinement of this decision; it is the decision.** See §5.4.

### 4.3.1 The spendable balance is now public

| Object | Form | Who can read it |
|---|---|---|
| Cumulative inflow | public integer | everyone |
| Cumulative outflow | public integer | everyone |
| Spendable balance | `inflow − outflow` | everyone |

This is the deliberate reversal. Under the superseded design the balance was
never materialised and consensus tested it in zero knowledge; it is now an
ordinary public quantity that consensus compares directly. The consequence for
O-2 is large and is recorded in §5.2.

### 4.4 Reading it from the chain

The counters are useless if nothing can query them.

| Quantity | Read path | Status |
|---|---|---|
| Per-city cumulative inflow | **node RPC** — `(city, cumulative_in, last_published_window_height)` | ⬜ specify and build (F3.2) |
| Per-city cumulative outflow | **node RPC** — `(city, cumulative_out, last_published_window_height)` | ⬜ specify and build (F3.2) |

> ⚠️ **The RPC must fetch ALL counters, never only the city of interest** —
> [`deanonymization-review.md`](deanonymization-review.md) **D-1 (HIGH)**:
> querying your own city tells the node operator exactly which city you belong
> to, undoing the blinded city tag, `membership.rs` and O-1's whole stack for
> the cost of one lookup. ~15,000 cities × ~16 bytes ≈ **240 KB**, a cacheable
> one-time sync. `roadmap.md` §2.4 assigns this to **F3.2** and says to *"write
> D-1 into the F3.2 RPC spec now, before the RPC exists"* — this note exists so
> that instruction is visible from the section that actually specifies the RPC.
> *(Cross-reference added 2026-08-21; the requirement was tracked in `roadmap.md`
> but absent here.)*
| Spendable balance | derived client-side: `in − out` | falls out of the above |
| Per-window deltas, either direction | derived client-side by differencing two readings | falls out of the above |

**Differencing is expected on both counters, and safe only because of the
gates.** Anyone can subtract successive readings to recover a window's total
inflow or outflow. That is the intended granularity. On the inflow side `k_in`
(§4.2) keeps each delta an aggregate. On the outflow side no counter gate is
possible (§4.2.1); the protection is `PAYOUT_BATCH_MIN` and the global pool
(§5.6), which stop a delta from ever locating an output.

**The rule that replaces the old prohibition.** The superseded design forbade any
outflow read path outright. That is no longer the rule. The rule now is:

> **No published quantity may ever advance on a single payout.** Any counter,
> RPC, index or event that moves per-payout — rather than per-gated-window —
> exposes that payout's exact amount by differencing, and Aggora's public payee
> list supplies the name. Per-window aggregation is the only thing standing
> between a public balance and a deanonymised recipient.

Treat "make the balance live" or "emit an event per payout" as a §14 violation,
not a feature request.

Consequence for clients: a wallet or explorer can show what a city **raised**,
what it **spent**, and what is **left**, from a node it runs itself — no Aggora
dependency, no trust beyond ordinary chain validity, and the figures survive the
social layer's permanent loss.

### 4.5 The website's figures

All three come from the chain:

```
raised     =  cumulative inflow      (chain)
spent      =  cumulative outflow     (chain)
available  =  inflow − outflow       (chain)
```

Aggora's task list is no longer required for the balance. It remains useful for
attributing *spending to tasks* ("what did we spend it on"), and for the
committed-but-not-yet-paid figure below, but the chain is now authoritative for
all three totals.

**Committed-but-unpaid still comes from Aggora.** A task approved today is money
gone tomorrow, and the chain does not know about an obligation until it is paid.
A city that budgets against `available` alone will over-commit. Governance should
track:

```
uncommitted  =  available (chain)  −  Σ approved-but-unpaid (Aggora)
```

⚠️ That last term is **UI, not consensus**, and it is the one figure lost if the
social layer disappears. Its loss is now merely inconvenient rather than
disabling: a replacement platform starts with an accurate chain-side balance and
only has to rebuild its own forward obligations.

### 4.6 What this superseded, and why it was reversed

Earlier the same day this document recorded the opposite decision: **inflow-only,
with outflow never published at any batch size.** Three things reversed it — a city
cannot govern a fund whose balance it cannot see; the design did not survive
social-layer death; and **O-2 dissolves**, removing the live blocker before R6.

**The privacy cost of the reversal is real and is recorded in §5.4, not
minimised** — that reasoning is still the input to choosing `PAYOUT_BATCH_MIN`.
**Full record: [CT-11](rejected-ideas.md#ct-11).**

### 4.7 The attribution model — ✅ RESOLVED (see §4.7.1)

Publishing per-city outflow required deciding **how a release is attributed to a
city**. Two candidates were weighed — **Case 1**, per-release attribution visible
(cheap, but the recipient anonymity set fragments by city), and **Case 2**,
oblivious attribution (chain-wide anonymity set, but `[RESEARCH-GRADE]`).
**Neither was adopted.** Full record with the worked leakage example:
[CT-12](rejected-ideas.md#ct-12).

### ✅ 4.7.1 RESOLVED by the global payout pool (§5.6)

Neither case is needed as originally framed. **Global batching delivers Case 2's
leakage profile at Case 1's cost**: the batch never records which output came
from which treasury, so attribution is hidden *by omission* rather than by proof.
Consensus checks a homomorphic sum plus a public integer comparison — no
one-of-many construction, and **no new research-grade component in R5**.

See §5.6.2 for the mechanism. The attribution question is closed; only the batch
parameters (`PAYOUT_BATCH_MIN`, `PAYOUT_BATCH_TIMEOUT`) remain open under G14.

---

## 5. Outflow — how value leaves

**5.1 Authorisation is a signed message, not a key-holder.** Because the treasury
is keyless, consensus must learn that the verified tick happened (§7.2, an oracle
problem). Today: the platform attests it, trusted via the founder-multisig
pointer. **✅ G5 RESOLVED (2026-08-10): the verifiers sign, not the platform.** The
**8 members drawn** to review the work hold their own keys and their **5-of-8**
threshold signature authorises the payout, so a seized or replaced platform **cannot forge
approvals at all**. Note the cost: there is no longer a platform-side backstop
that could refuse to sign obviously fake work, which makes verifier eligibility
(**G16**) load-bearing for fund security, not just for flooding (§5.6.7).

The chain never passively receives anything — someone submits the attestation as
a transaction:

```
verifiers approve on Aggora → platform BLIND-signs a credential (§7.3)
                              — it never sees the destination
                            → worker claims on-chain over a fresh onion circuit,
                              proving entitlement in ZK with Q bound in
                            → consensus checks proof + nullifier + sufficiency
                            → streamed payout to Q
```

Trust comes from the signature, so the transport is irrelevant — the attestation
may travel by clearnet, onion, or Telegram (§9.2). Because *any* party can relay,
there is no privileged submitter to coerce or censor.

**5.2 Sufficiency — ✅ O-2 DISSOLVED by the §4 decision.** The release must satisfy

```
cumulative_outflow + release  ≤  cumulative_inflow
```

Under the superseded design, cumulative outflow was a hidden commitment whose
aggregate blinding was split across all depositors, so **nobody could open it** —
and proving a range statement about a commitment nobody can open was O-2, the
live blocker before R6, requiring G7.

Publishing cumulative outflow makes all three terms **public integers**.
Consensus compares numbers. No range proof, no claimant-supplied proof, no
unopenable bound, no G7 dependency on the release path.

> **This is the largest single consequence of the §4 decision** and the reason it
> is worth its privacy cost. The hardest open problem on the treasury track is
> removed rather than mitigated.
>
> ⚠️ The general lesson, learned the hard way earlier in this design: **anything
> consensus validates in the clear is thereby public.** "Consensus compares
> integers" and "payout amounts are hidden" are the same statement negated. O-2
> could never have dissolved while outflow stayed hidden; it dissolves now
> *because* outflow is published. The privacy is bought back by batching (§4.3),
> not by hiding the total.

Note this does **not** dissolve O-1, which still hides the destination of an
*inflow*. Hiding which treasury a given *release* debited is independent of
proving sufficiency, and is resolved separately by the global batch (§5.6.2).

**5.3 Recipient privacy.** Payout goes to a fresh one-time keypair `Q`, never an
address linkable to the pseudonym (§7.3), streamed over **4.5 days** (§7.5) to
break approval↔claim timing correlation. Shortened from ~7 days by the §5.6.8
end-to-end budget.

**5.4 The privacy cost of publishing outflow — stated, not minimised.**

This reasoning previously argued *against* publishing outflow at all. The
decision went the other way (§4.6), but the analysis is unchanged and is now the
input to choosing `PAYOUT_BATCH_MIN` (§5.6). It is the honest statement of what
is being paid.

**The core problem: Aggora publishes the ground truth.** It states in the clear
that @nightowl earned 10, @alice 5, @bob 7. If the chain publishes Berlin's
window outflow — 22 — the sum *confirms* the batch is exactly those three. The
attacker never has to guess who was paid. Only "which on-chain output belongs to
which of the three" remains hidden.

> A batch of 3 leaves a **1-in-3** ambiguity among a named, public trio.

Raising the batch size helps only linearly, and if batches were **per city** it
would be ceilinged by "people this city paid in this window" — a small number in
any real city. **Chain-side batching cannot manufacture an anonymity set larger
than the payout pool it draws from.** That ceiling is exactly what §5.6 lifts: a
*global* pool draws from every city at once, so the set is chain-wide payout
volume rather than one city's. `PAYOUT_BATCH_MIN` must still be chosen against
realistic volume, not picked to be merely nonzero.

Note the asymmetry: deposits are high-volume (every spend by every wallet in the
city), so `k_in` yields a real crowd cheaply. Payouts are rare — one per completed
task. A gate is therefore far weaker on the outflow side, **and cannot be applied
there at all** (§4.2.1). A city paying one person does publish that amount; what
saves the recipient is the global batch, not the counter. Worked through in
§5.6.6.

**Correction to an earlier claim in this document.** A previous revision compared
a batch of 3 against "a baseline where `Q` is indistinguishable from any output
on the chain." **That baseline was wrong.** Treasury releases are *necessarily*
distinguishable from ordinary transactions: the treasury is keyless (§1), so a
release cannot be an ordinary signed spend — consensus must recognise it to
validate the attestation and sufficiency. Anything consensus must identify, an
observer can identify. The true baseline is "all treasury payouts chain-wide in
that window," which is far larger than 3 but far smaller than the whole chain.
See §8.1 vector 9.

**Alternatives considered and rejected on the way to §4** — full records in
[`rejected-ideas.md`](rejected-ideas.md): a **live, per-payout public balance**
([CT-3](rejected-ideas.md#ct-3) — differencing consecutive readings yields each
payout amount in the clear, which is why the counters are window-batched), and
**trusting Aggora to publish balances** ([CT-4](rejected-ideas.md#ct-4) — platform
trust for the one figure users need in order to audit).

**Effect on §8.3.** Its four conditions no longer all hold as written. Individual
amounts stay hidden ✓, `Q` remains one-time and unlinked ✓, timing is still
streamed ✓ — but *city node hidden on the outflow side* is now **relaxed in
aggregate**: each city's window total is public. It is **not** relaxed
per-release, because the global batch never records which output came from which
treasury (§5.6.2). §8.3's conclusion therefore still holds, but it now rests on
the batch rather than on outflow being unpublished. Re-run in §5.6.6.

**5.4.1 Shape-identical streaming — REQUIRED if payouts are batched.**
Payouts stream over 4.5 days (§5.3). Ten payouts of different totals produce ten
differently-shaped streams — different per-block increments, possibly different
durations. Amounts are hidden, but *shape* is not an amount, and it can separate
recipients within a batch, dropping the set below `PAYOUT_BATCH_MIN`. Streams released in the
same batch must therefore be **shape-identical**: same increment count, same
schedule, padded so the pattern reveals nothing. Not yet designed.

**5.5 Replay protection — REQUIRED.** A signed "pay 10 to Q" that can be
resubmitted drains the treasury: the same attestation replayed *n* times
authorises *n* payouts, and neither the signature check nor the §5.2 sufficiency
proof rejects a second submission on its own. Each attestation must bind a task
id and be **one-shot**, recorded by consensus as consumed — the way key images
work for outputs, and in consensus state rather than the platform's, so a
replaced platform cannot un-consume an authorisation. Not research-grade; a known
construction. It is called out because it is the most likely way to get outflow
wrong — everything else here can be correct and the treasury still drains.
**Now specified in architecture.md §7.2.1.**

---

**5.6 The global payout pool — all cities release together.**

**Decision. Payouts are not released per city. Every approved payout from every
treasury waits in one chain-wide pool. When the pool is large enough, a
**randomly selected subset** of at least `PAYOUT_BATCH_MIN = 7` payouts is
released in a single simultaneous batch; the rest stay pending. Any payout that
reaches `PAYOUT_BATCH_TIMEOUT` in age is force-released regardless, even if the
resulting batch is under-sized.**

Three parameters, and they do different jobs:

| Parameter | Job | Value |
|---|---|---|
| `PAYOUT_BATCH_MIN` | floor on batch size for a normal release | **7** (decided) |
| `PAYOUT_POOL_MIN` | pool occupancy required before a normal release; **must exceed `PAYOUT_BATCH_MIN`**, or the draw flushes the pool and §5.6.2a buys nothing | open, G14 |
| `PAYOUT_BATCH_TIMEOUT` | maximum age of any pending payout; bounds deferral | **1800 blocks (2.5 days)** — fixed by the §5.6.8 budget |

**5.6.1 Why the pool is global.** A recipient's anonymity set is *"the payouts
released alongside mine."* Per-city batching sizes that set by the city's own
payout count, which is small and — worse — smallest exactly where §8.2 says the
crowd is thinnest. The worked example from §4.7: five cities paying 3, 10, 7, 4
and 1 people give sets of 3, 10, 7, 4 and **1**. Pooling makes it **25** for
everyone, and the single-payout city, the most exposed case in the entire design,
is protected by the other 24.

**§0 is not violated.** Each payout is still funded by its own city's treasury.
Only *timing and packaging* are shared — no value crosses a boundary. This is the
"pool the anonymity set, not the value" principle from §2.1, applied to outflow.

**5.6.2 This resolves G14 without new cryptography.** §4.7 framed the attribution
question as Case 1 (per-release attribution visible, cheap, fragments the set) vs
Case 2 (oblivious attribution, chain-wide set, `[RESEARCH-GRADE]`). Global
batching collapses the choice: **the batch simply never records which output came
from which treasury.**

Consensus verifies:

```
Σ (per-city debits, public integers)  ==  Σ (batch output commitments)
    and, per city:  debit ≤ inflow − outflow          (public, §4.3.1)
```

The first is a homomorphic sum check Monero already performs; the second is
integer comparison. **Attribution is hidden because it is never recorded, not
because it is proven hidden** — so the one-of-many construction Case 2 required
is unnecessary. R5 gains no new research-grade component.

What an observer still learns: each city's window total (from the counters, §4.1)
and therefore how many of the batch's outputs belong to each city — but never
*which* ones. That is exactly Case 2's leakage profile, at Case 1's cost.

**5.6.2a Random subset selection — randomise membership, not timing.**

A release does **not** flush the pool. It draws a random subset of at least
`PAYOUT_BATCH_MIN` payouts and leaves the remainder pending for a future draw.

**The draw is age-weighted.** Older pending payouts carry a higher selection
probability, so the queue drains oldest-first *in expectation* — but **no entry's
inclusion is ever certain**. The `PAYOUT_BATCH_TIMEOUT` force-release (§5.6.3)
remains the hard bound underneath.

This is the balance the whole mechanism turns on:

| | Deterministic head (e.g. "always take the 3 oldest") | **Age-weighted draw** |
|---|---|---|
| Old payouts drain first | guaranteed | in expectation, plus a hard max-age bound |
| Membership ambiguity | **lost for the head** | preserved for every entry |
| Predictable to an attacker | exactly | partially |
| Fixes flooding | no | no (§5.6.7) |

**Why membership and not timing.** The anonymity set is *batch membership*, not
release time. Randomising *when* a batch fires changes how many payouts have
accumulated, but every payout still lands in exactly one identifiable batch — an
observer who knows from Aggora when @zoe was approved still knows which batch is
hers. Randomising *membership* removes that certainty: an observer cannot tell
whether @zoe's payout is **in this batch or still waiting**, so her effective
anonymity set becomes the pool across several rounds rather than one batch.

It also preserves the floor. A probabilistic release time would replace the hard
"at least `PAYOUT_BATCH_MIN`" invariant with "usually about that many", and the
cases where it degraded would be exactly the thin periods where the guarantee
matters most. Subset selection keeps the floor and adds the ambiguity on top.

**⚠️ Consensus randomness is miner-influenceable.** Every node must agree on which
subset was drawn, so the selection must be derived deterministically from chain
state (e.g. a block hash) — not local entropy. A miner can therefore *grind*
candidate blocks to bias the draw, and a miner colluding with an attacker could
try to select a subset containing the victim and few honest payouts. Bounded by
how many candidates a miner can try, but not zero. **Needs G7 review**, and
argues for deriving the selection from entropy committed well before the release
height rather than the releasing block's own hash.

**⚠️ Age-weighting is itself a publicly computable gradient.** Aggora publishes
approval times, so an observer can rank pending payouts by age and therefore by
selection probability. This is strictly weaker than certainty — no entry is ever
known to be in a batch — but it is not perfect hiding either.

**Decision: the curve is deliberately FLAT.** Privacy is preferred over drain
speed. The leak from the gradient is bounded directly by bounding the probability
ratio between the most- and least-likely pending entries:

```
weight(p)  ∝  1 + α · ( age(p) / PAYOUT_BATCH_TIMEOUT )
```

With `α = 1` (suggested), a payout at maximum age is **at most twice** as likely
to be drawn as one just submitted. That ratio *is* the privacy statement: an
observer ranking the pool learns no more than a 2× likelihood spread, rather than
the near-certainty a steep curve or a deterministic head would hand them. Lower
`α` flattens further toward uniform; `α` remains open under G14, but the
**bounded-ratio form is the decision**, not the specific value.

**Accepted cost: a longer, higher-variance tail.** Payouts wait longer on average
and much longer in the worst case, and the hard bound becomes
`PAYOUT_BATCH_TIMEOUT` rather than the weighting. This is the trade being made
deliberately — recipients wait longer so that no recipient is predictable.

**⚠️ The interaction that must not be missed.** A flat curve means more entries
reach maximum age, so the timeout fires more often. If a max-age trigger released
its entry *alone*, flat weighting would be self-defeating: better gradient hiding
bought with a flood of tiny, under-sized batches, which is the weakest privacy
case in the whole design (§5.6.6).

> **A max-age trigger therefore forces a RELEASE EVENT, not a solo release.** The
> release still draws a full batch of `≥ PAYOUT_BATCH_MIN` under the normal
> age-weighted rules, with the aged-out entry included by force. An under-sized
> batch occurs **only** when the pool genuinely holds fewer than
> `PAYOUT_BATCH_MIN` payouts — never merely because something timed out.

With that rule in place, flattening costs latency and nothing else. Without it,
flattening actively harms privacy.

**Rejected variant: a deterministic head ("take the 3 oldest, fill the rest at
random").** The scheduling instinct is sound, but it destroys membership ambiguity
for the head — "the three oldest" is a set any observer can compute from Aggora's
published approval times — and it tells a flooding attacker precisely when to
strike. Full record: [CT-5](rejected-ideas.md#ct-5).

Age-weighting keeps the scheduling benefit — old payouts still drain first — without
either cost.

**5.6.3 Why the timeout is mandatory.** A pure count threshold lets one straggler
freeze everyone. With subset selection the timeout does double duty: it also
bounds how long a payout can go **repeatedly undrawn**, which is otherwise
unbounded.

| Failure | Without timeout | With timeout |
|---|---|---|
| Task abandoned mid-batch | every other pending payout frozen **indefinitely** | bounded by `PAYOUT_BATCH_TIMEOUT` |
| Deliberate griefing (take work, never finish) | cheap denial-of-service on all payouts | costs the attacker nothing but achieves nothing |
| Quiet period | whoever finished first waits longest | bounded wait for everyone |
| Repeatedly undrawn by the random subset (§5.6.2a) | unbounded deferral | force-released at max age |

**A timeout fires a full draw, not a solo release** (§5.6.2a): the aged-out entry
is included by force, and the batch is still filled to `≥ PAYOUT_BATCH_MIN` from
the pool under the normal age-weighted rules. This matters more under the flat
curve, which makes timeouts common rather than exceptional.

**The honest trade:** a force-released batch can still be smaller than
`PAYOUT_BATCH_MIN` **when the pool itself holds fewer than that** — the floor of
7 holds on the normal path only. A small batch
is worse than a large one, but a frozen payout is worse than both, and an
indefinite freeze is a denial-of-service vector, not merely an inconvenience.
**Availability wins, and `PAYOUT_BATCH_MIN` is therefore a floor on the normal
path, not a guarantee.** Say so plainly wherever the guarantee is described to
users.

`PAYOUT_BATCH_TIMEOUT = 1800` blocks (2.5 days) — half the publication window,
so releases still land on the counter grid, and fixed by the 7-day end-to-end cap
of §5.6.8.

> **⚠️ What a floor of 7 does not buy.** `PAYOUT_BATCH_MIN = 7` means an attacker
> needs only **6 manufactured payouts** to isolate one victim in a batch — the
> classic *n−1* flooding attack. Analysed in full in §5.6.7.

**5.6.4 ⚠️ Rejected: withholding payouts as a behavioural lever.** Withholding
payment until *N tasks* were approved, so that paid workers would pressure others
to finish. **Rejected — it corrupts the verifiers:** a verifier with a payout
pending in the same pool has a direct financial incentive to approve sloppy work,
which aims the strongest incentive in the system at laxity in precisely the role
that must remain independent. Full record, with three further sufficient
objections: [CT-6](rejected-ideas.md#ct-6).

The rule this leaves: batching is retained **solely as a privacy mechanism, never
as a social one.** If a completion incentive is wanted, it must not run through the
verification path — reputation or bidding eligibility on Aggora, where failure
means a worse reputation rather than a corrupted approval.

**5.6.5 Verifier conflict of interest — REQUIRED.** Batching alone creates the
conflict in §5.6.4, independently of any behavioural intent: filling the pool
faster releases a pending verifier's own money sooner.

> **A user MUST NOT verify a task while holding a payout pending in the current
> pool.** Enforced on Aggora at verifier assignment.

Without this, global batching silently weakens the verification independence the
payout path depends on. This is a consequence of adopting §5.6, not an optional
addition.

**5.6.5a City diversity in the draw — a soft preference, not a hard cap.**

**Decision. When drawing the random subset (§5.6.2a), bias selection toward city
diversity, targeting **no more than ~20% of a batch from any one city**. This is a
preference the draw optimises for, never a constraint that blocks a release.**

**Why a preference and not a cap** — the hard-cap version was considered in full
and rejected. The decisive objection is that **it is anti-correlated with the
threat**: honest payouts cluster by city (real communities are lumpy) while
attacker payouts spread across the ~15,000-city roster at zero cost, so a per-city
cap taxes the wrong side. It also binds hardest at launch when batches are
thinnest, imposes a systematic liveness cost on any busier-than-average city, and
collides irreconcilably with the §5.6.3 timeout. Full record, all four objections:
[CT-7](rejected-ideas.md#ct-7).

**The soft form keeps what worked.** Biasing the draw toward diversity still
defeats casual single-city flooding, never blocks a release, and dissolves the
timeout collision — and it composes naturally with a selection process that is
already random.

**5.6.6 Worked example — a city with exactly one payout.**

The hardest case for the whole design. Halle has one approved payout, `X`, to
@zoe for task 42; the global batch it lands in contains `PAYOUT_BATCH_MIN`
payouts from cities across the chain. (Population thresholds are deliberately out
of scope here — see §2.1/G13 for the separate small-city question.)

**Where the funds come from.** Halle's own treasury, always. §0 guarantees no
other city ever funds a Halle payout.

**What the counter does.** Halle's cumulative outflow counter advances by exactly
`X` — one payout, one amount, fully visible. **No gate prevents this and none
can** (§4.2.1): consensus needs the true cumulative outflow to check sufficiency,
and anything consensus validates in the clear is public.

| | |
|---|---|
| **Exposed** | Halle spent exactly `X` in that window |
| **Is that new information?** | **No.** Aggora already publishes "@zoe earned `X` for task 42" in Halle's Orbit. The counter *confirms* an already-public fact |
| **Protected** | *Which* of the batch's outputs is @zoe's. The batch records no output→treasury mapping (§5.6.2), so @zoe sits in a set of `PAYOUT_BATCH_MIN` outputs alongside recipients from every other city |

**The division of labour, stated plainly:** the counter leaks the *amount*, which
was already public; the global pool protects the *location*, which is the part
that would otherwise breach the §1.2 wall. Neither mechanism substitutes for the
other, and this is why §5.6 is load-bearing rather than an optimisation.

**The real risk is not the counter — it is a thin batch.** If
`PAYOUT_BATCH_TIMEOUT` fires during a quiet period with only two payouts pooled,
@zoe is 1-of-2 regardless of how correct everything else is. **At launch, with
low chain-wide payout volume, this is the common case rather than the edge case.**
It argues for a deliberately generous timeout early on, tightened as volume grows
— and it is the strongest practical constraint on choosing `PAYOUT_BATCH_TIMEOUT`
under G14. A deliberate flood (§5.6.7) produces the same isolation on purpose.

**5.6.7 Payout-batch flooding — the *n−1* attack. OPEN, no defence specified.**

An attacker who can manufacture `PAYOUT_BATCH_MIN − 1` payouts isolates one
victim in a batch: six of the seven are theirs, they know which, and the victim is
fully deanonymised despite every other mechanism working as specified.

**Cities cannot be fabricated — the roster prevents it.** The wallet ships a
fixed canonical list of ~15,000 cities (§6) and `membership.rs` proves a tag
commits to a city *on that roster*, rejecting anything else with
`RouteError::InvalidMembershipProof`. A 15,001st city does not exist. This is a
genuine, load-bearing property of the fixed roster, alongside two others worth
recording: it bounds the treasury count (no creation spam, no unbounded state
growth), and it is what makes membership proofs possible at all — you can only
prove membership in a set that is pinned.

**What the roster does *not* fix is city membership.** §6 deliberately never
verifies that a user lives where they claim: the pick is a local dropdown with no
Aggora lookup, precisely because checking residence would rebuild the
pseudonym↔wallet link the §1.2 wall exists to prevent. So the attacker needs no
fake city — they adopt a **real but low-activity** one from the roster, which is
if anything better for them: a genuine treasury and Orbit with little honest
traffic to dilute the flood. Sockpuppets bid on and verify each other's tasks,
the attacker routes their own demurrage in, and it is paid back to them.

**What a fake payout actually costs.** Not a signature — a whole task lifecycle:
propose the task, win its allotment and bind a work key (§7.3.1), mark the work
complete, and obtain **5 approvals from 8 drawn verifiers**. The attacker must run a fake
economy, not forge a token. Two mechanisms already make that harder than it looks:

- **§5.6.5's verifier conflict rule** — a sockpuppet holding a pending payout may
  not verify. The attacker therefore needs two *disjoint* sets of puppets, earners
  and verifiers, and must rotate them between rounds.
- **Verifier selection.** If verifiers are drawn from the city's membership rather
  than chosen by the worker, then in an **active** city the draw lands on honest
  members who reject fake work, and the flood fails outright.

> ⚠️ **But it is a SETUP cost, not a per-attack cost.** The attacker does not build
> the fake economy after spotting a target. They keep a **warm stock of
> near-complete fake tasks** and push six to approval the moment a victim's
> approval appears on Aggora — approval times are public, and the pool releases at
> most every 2.5 days, which is ample to aim. Pay once, attack repeatedly.
>
> The demurrage they route in is paid back to them, so the *monetary* cost really
> is close to fees. What the pipeline adds is **time and account management**, paid
> up front.

**⚠️ Anonymity does not protect the victim.** It is tempting to think that because
every recipient is anonymous, singling one out is impossible. The opposite holds:
the attack works by **elimination, not recognition**.

```
batch of 7 outputs
attacker generated 6 of them and knows their own destinations
∴ the 7th is the victim's, by subtraction
```

The attacker never needs to *identify* @nightowl's output — only to fail to
recognise it. And Aggora publicly lists who was approved in that window, so the
name is already there. **Universal anonymity is precisely the condition under
which elimination is decisive.**

**Where it is controlled, and where it is not:**

| | Flooding |
|---|---|
| Active city, verifiers drawn from real members | **hard** — honest verifiers reject fake work |
| Quiet city the attacker has populated | **easy** — they *are* the membership |

So flooding is weakest in exactly the population §8.2 identifies as the
privacy-critical case: small, low-activity cities. Same victims, same root cause,
and it should be treated as one problem rather than two.

**⚠️ No selection rule can fix this — the general argument.** Record this once,
plainly, because it rules out a whole family of proposals that will otherwise be
re-invented:

> **Flooding is an attack on pool *composition*, not on *selection*.** If an
> attacker controls 50 of the 51 entries in the pool, then *any* subset containing
> the victim is otherwise entirely attacker-controlled. A selection algorithm
> decides **which batch** the victim lands in; it can never decide **who else is
> in it**, because there is nobody else. Selection redistributes the victim across
> batches — it cannot manufacture honest company that is not in the pool.

Age-weighting, deterministic heads, timestamp ordering, diversity preferences,
larger batches: all of these operate on selection. **None of them can reduce the
attacker's share of the pool**, which is the only quantity that matters. Any
proposal of the form "order or shuffle the pending payouts differently" should be
evaluated against this paragraph first.

**Why the mitigations do not close it:**

| Mitigation | Effect | Why it falls short |
|---|---|---|
| Age-weighted random subset (§5.6.2a) | flood may not be drawn alongside the victim | probabilistic; repeated attempts succeed. Operates on selection, so bounded by the argument above |
| Diversity preference (§5.6.5a) | defeats *casual* single-city flooding | attacker spreads across 6 roster cities at ~zero cost |
| Raising `PAYOUT_BATCH_MIN` | more manufactured payouts needed | linear in the attacker's cost; does not change the attack's shape |

**The lever worth pulling is VERIFIER ELIGIBILITY — and it is governance, not
cryptography.**

> **Draw verifiers at random from a city's *established* members** — qualified by
> tenure, prior completed tasks, or reputation — rather than from anyone who has
> declared that city, and never from anyone the worker selects.

This attacks the one quantity that matters (§ the selection argument above): the
attacker's *share of the pool*. Populating a quiet city stops being free and
becomes **"sustain a convincing fake community for months before you can attack
once."** Sockpuppets created on demand qualify for nothing.

It also composes with what is already specified: the §5.6.5 conflict rule already
forces disjoint earner and verifier sets, and eligibility makes the verifier set
the expensive one to fake.

A second, complementary lever if that proves insufficient:

- **An unrecoverable per-payout cost.** Flooding six payouts costs six times that
  amount, scaling linearly with the attack, while an honest user pays it once per
  genuine task. Unlike a diversity cap it does not punish concentration.

**Neither is specified yet.** Flooding remains the only item in the payout path
with **no defence at all**, and it should be resolved before R6 ships. Note the
shape of the answer, though: it lives on **Aggora**, not on the chain — which is
consistent with §7.3.1, where entitlement is decided in the one place identity
exists.

**5.6.8 The end-to-end budget — 7 days, and when the treasury is debited.**

**Requirement: no more than 7 days between a task being approved on Aggora and
the recipient holding the full amount.** The budget divides as:

```
PAYOUT_BATCH_TIMEOUT   1800 blocks  =  2.5 days   (worst-case pool wait)
payout stream (§5.3)   3240 blocks  =  4.5 days
                       ─────────────────────────
                       5040 blocks  =  7 days exactly
```

`1800` divides the `3600`-block publication window exactly twice, so releases
still land on the counter grid — and two release opportunities per window is
strictly better than one for §5.6.9.

**Why the stream was shortened rather than the pool wait.** Batching now performs
much of what streaming was for: the global pool already decouples release from
approval, and the age-weighted draw makes release time non-deterministic. §7.5's
marginal contribution is therefore lower than when it was the *only* timing
defence — whereas **batch size is now the primary anonymity parameter** and
shrinking the pool wait would shrink it directly.

**⚠️ The treasury is debited at RELEASE, not at approval.** It is tempting to move
the money out of the city the moment Aggora approves, so the books are instantly
accurate. That cannot be done:

| | Counter behaviour | Consequence |
|---|---|---|
| Debit at approval, public counter | advances **once per payout** | violates the §4.4 rule — two readings give that payout's exact amount, and Aggora's payee list names the recipient |
| Debit at approval, hidden counter | ZK running balance | **O-2 returns** (§5.2) and R6 is blocked again |
| **Debit at release** ✅ | advances once per batch | privacy holds, O-2 stays dissolved |

The intent behind immediate debiting — *the money is spoken for the moment the
task is approved* — is served without touching the chain, by the
**committed-but-unpaid** figure of §4.5 tracked on Aggora. The published balance
lags reality by at most the pool wait; governance budgets against the committed
figure, not the raw balance.

**5.6.9 ⚠️ Membership ambiguity depends on release *frequency*, not just batch
size.**

§5.6.2a's draw is meant to leave an observer unsure whether a payout is in this
batch or still pending. That property has a precondition that is easy to miss:

> @zoe is in *some* batch between her approval and her `PAYOUT_BATCH_TIMEOUT`
> deadline. If the chain produces **several** release events in that window,
> which one is genuinely uncertain. If it produces **one**, she is certainly in
> it and the ambiguity is **zero**.

| Releases per timeout window | Ambiguity |
|---|---|
| Many (busy chain) | genuine |
| One (launch) | **none** |

At launch, low volume means releases are rare — so this weakness and the
thin-batch weakness of §5.6.6 peak at the same moment, for the same reason.

The mitigation is not a parameter but a rule: **release whenever
`PAYOUT_POOL_MIN` is reached, not only when something ages out**, so several
batches occur per timeout window. That makes `PAYOUT_POOL_MIN` the parameter
that controls ambiguity — which is not how it is described elsewhere — and it
should be set low enough that releases are frequent relative to the 2.5-day
timeout.

**5.7 Release quorum — the treasury cannot pay until the city is a community.**

**Decision. A city treasury accumulates from the start but funds no payout until
its Orbit has at least 20 members, each with at least 3 months' tenure** —
equivalently, the **20th-longest-tenured member has ≥ 3 months**. Below that it
collects and sits. Full rationale: architecture.md §7.7.

`3 months = 3 epochs = 64,800 blocks`, on the same grid as §4.1's constants.

**Why, in order of weight:**

1. **Anti-collusion.** With five members the same three verify everything and
   reciprocal approval becomes the equilibrium — no bad intent required, just a
   repeated game among the same faces. At twenty, random draws make reciprocity
   unreliable.
2. **Sybil lead time.** Twenty accounts are free; twenty accounts with three
   months of tenure each are not. The attacker must commit a quarter of a year in
   advance and cannot act **on demand** — which is exactly what §5.6.7's flooding
   attack needs. Same qualification as **G16**; both must share one definition of
   tenure.
3. **It measures the right thing.** `ROSTER_MIN_POPULATION` counts a city's real
   inhabitants — Berlin passes with 3.5 million residents and possibly four AGC
   users. The anonymity crowd is *participants*. A membership quorum measures that
   directly, and may be the better instrument for **G13** (§2.1).

**Why the cliff is safe here.** A threshold normally creates a honeypot: the 20th
account would be worth the entire accumulated fund, and the bounty grows the
longer a city waits. **The tenure clause defuses it** — the 20th member cannot be
conjured when the pot looks attractive, because they had to be there three months
earlier. Without tenure this rule would reward the behaviour it exists to prevent.

**Enforcement is on Aggora, not consensus — and it costs no chain changes.**
Membership is social-layer data and the chain has no notion of it (§1.2). The
quorum is enforced by the platform **not issuing credentials** for a city below it
(§7.3): no credential, no valid claim, nothing released. The treasury accumulates
untouched and consensus never learns the rule exists. Consistent with §7.3.1 —
entitlement is decided where identity exists — and it means **no new consensus
rule, no hard fork, no migration**. A hostile platform could ignore the quorum,
but it can already forge approvals (§9.3), so this adds no exposure.

**Open:**
- **Re-locking** — if a city drops below quorum, new allotments should stop, but
  **already-approved payouts must still settle** or workers are stranded mid-task.
- **Member definition** — must be shared with G16.
- **Cities that never qualify** — residents pay compulsory demurrage into a fund
  nobody can use. **G13** from the membership side; same answer needed.
  ⚠️ **Quantified in §6.5.1 (2026-08-12), and it is worse than "nobody can use it":**
  below quorum the spend rate is exactly **0**, so `T/(T+H) → 100%`. Residents lose
  **half their spendable value in 11.5 years** and 90% in 38.3 years, permanently
  and irreversibly. This is the **default state of every city at launch**, not an
  edge case. It also changes what §9.4 obliges us to disclose about this rule.

---

## 6. Demurrage on the treasury itself — RESOLVED: exempt

**Decision. City treasuries do NOT pay demurrage. Value held in a treasury does
not decay.**

### 6.1 The rejected alternative: demurrage the treasury, pay it to residents

Attractive in principle — it extends "nobody escapes the stamp" to the largest
pool of value in the system. **Blocked by two independent failures, either one
fatal:** the chain cannot enumerate a city's residents (§5.3, leak vector 2, and
`membership.rs` deliberately refuses to prove *which* city), and even with identity
it is trivially Sybil-farmable because membership is self-declared and wallets are
free. Full record: [CT-1](rejected-ideas.md#ct-1).

### 6.1.1 A civic pension for the elderly — ❌ NOT POSSIBLE (recorded 2026-08-12)

**Proposed:** pay the city's older members a pension out of its demurrage, using
the wallet's demurrage ledger (`architecture.md` §3.4) as proof of lifetime
contribution. **Recorded rather than discarded because this idea is close to
certain to be re-proposed** — it is what a community fund intuitively seems *for*.

**Three independent blockers:** the demurrage ledger is forgeable and cannot be
repaired by consensus verification; knowing who is old is an identity claim, and a
government-issued one at that (§14); and it is a per-capita payout, which N-6
forbids outright.

> ⚠️ **The decisive point: fixing the first would not help.** The other two are
> independent of verification and each is a **§14 / N-6 non-negotiable**. The
> natural next thought — *"then find a better way to prove contribution"* — leads
> nowhere, because contribution was never the binding constraint. **Do not spend
> effort there.**

**Full record, including what this demonstrated about `architecture.md` §3.4's
non-goal: [CT-2](rejected-ideas.md#ct-2).**

#### ✅ What DOES work — elder support through tasks

The design routes **all** value to people through tasks (§5, §7). Within that, elder
support is fully buildable today, with no new mechanism, no identity layer, and no
Sybil vector:

- **Tasks elders can do** — mentoring, teaching, oral history, advising, gardening,
  running the Orbit itself. Income flows from the treasury to elders by the ordinary
  path.
- **For someone genuinely unable to work, make the *care* the task.** *"Check in on
  Mrs Schmidt weekly"* pays the **carer** from the city fund. That directs treasury
  value toward elder support without paying a per-head benefit or the chain ever
  learning anyone's age.
- **The city decides all of it.** Same principle as §6.5a's resolution of G21:
  substantive social judgements belong to a city's people, not the protocol. No
  consensus rule is needed or wanted.
- **The anti-Sybil property survives intact**, because every payout still requires
  5-of-8 drawn verifiers approving real work (§5.1).

#### ⚠️ Honest cost — this is weaker than a pension, in two specific ways

1. **It is not automatic.** A pension would pay regardless; this requires a city to
   *choose* to define such tasks. A city that does not care about its elders will
   not, and nothing in the protocol obliges it.
2. **It ties income to social standing in the Orbit.** Someone isolated, unpopular,
   or with no one to advocate for them may receive nothing — which is precisely the
   person a pension would have been for.

**Neither is solvable at the protocol layer**, and pretending otherwise is what
blockers (b) and (c) prevent. They are recorded so the limitation is understood
rather than discovered, per §9.4.

### 6.2 Why exemption is safe

The obvious objection — the treasury becomes the one hoarding haven where value
does not decay — **does not apply.** Deposits are one-way (§1): value leaves only
by verified-tick payout, so no one can park funds there and retrieve them. There
is no exploit to defend against.

### 6.3 What the exemption costs — recorded honestly

`Economics-checks.md` item 1 states demurrage *"should be applied to everyone."*
**This decision is an explicit, deliberate exception to that principle** for the
largest pool of value in the system. It is recorded here rather than left
implicit.

The real problem the rejected alternative was reaching for is genuine: **a city
with no active governance accumulates forever and funds nothing** — dead capital,
permanently sterilised, which is the disease demurrage exists to cure,
reappearing at the treasury layer. Exemption does not solve this; it accepts it
for now.

> ⚠️ **§6.5 quantifies this, and it is much larger than "for now" suggests.**
> ### 📐 Symbol table — read this before the formula `[fixed 2026-08-21]`
>
> | Symbol | Means | Note |
> |---|---|---|
> | `T` | value sitting in city **T**reasuries | |
> | `H` | value in **H**olders' hands | |
> | `d` | Air **d**rain rate (~2%/yr above the cap) | `Air-as-a-mechanism.md` |
> | **`σ`** | **a city's annual spend rate** — the fraction of its treasury it pays out per year | ⚠️ **was `s` until 2026-08-21** |
>
> ⛔ **Why it was renamed.** `s` meant **two different things** in these documents:
> a city's spend rate (here, live and load-bearing) **and** the bootstrap subsidy
> (`architecture.md` §10.3, **removed 2026-08-21**). The collision was harmless
> while both were obvious from context and became dangerous the moment one of them
> died — a reader meeting `s` could not tell whether they were looking at live
> mathematics or a deleted mechanism.
>
> **The live one was renamed, not the dead one**, because `σ` is what R6 and G12
> implementers will actually use; the subsidy's `s` survives only inside
> struck-through historical records that are explicitly marked removed.
>
> ⚠️ **Anywhere you still see a bare `s` in these documents, it is the removed
> subsidy — never the spend rate.**

> In steady state `T/(T+H) = d/(σ+d)` — a city spending 5% of its treasury per
> year leaves **53.9% of all live AGC** sitting in treasuries. That dwarfs every
> attacker scenario in these documents and needs no adversary at all.

### 6.4 The options considered — ✅ RESOLVED by §6.6 (2026-08-12)

> **✅ G12 is now decided — see §6.6.** This section is retained as the record of
> the options weighed. Of them: *threshold not universal* was **adopted**;
> *collect less at source* is **dead** (a free re-declaration opt-out, §6.5.2);
> *destroy the excess* was **not** chosen, contradicting §3's "no coins are ever
> destroyed"; and *route to other treasuries* remains **rejected outright**. §6.6
> adds a destination this section never considered — **miners** — which is neither a
> city nor destruction ([`Air-as-a-mechanism.md`](Air-as-a-mechanism.md)).

#### The original framing, kept for its reasoning

Any future *use-it-or-lose-it* rule must respect the invariant in §0:
**value raised by one city never becomes value spendable by another.** That rules
out the otherwise-obvious design — pooling a stagnant treasury's excess into
active treasuries — regardless of how keylessly it could be implemented.

What survives the invariant, if G12 is ever taken up:

- **Threshold, not universal.** A treasury below a cap does not decay at all —
  cities legitimately save for large projects, and blanket decay punishes exactly
  the accumulation that makes a park restoration possible. Only balances **above**
  a cap would be affected, targeting stagnation rather than saving. (Compatible
  with the invariant; independent of where the excess goes.)
- ⛔ **Collect less at source, rather than move value.** When a city's fund is
  already full, suppress demurrage collection on that city's outputs instead of
  decaying the treasury. It was the most invariant-respecting option, and it is
  **dead**: membership is self-declared and silently changeable, so every holder
  would declare the richest city and pay no demurrage. Full record:
  [CT-8](rejected-ideas.md#ct-8).
  > **The test it leaves, and it generalises: *any G12 design must answer — what
  > does a user gain by silently changing one dropdown?***
- ⚠️ **Destroy the excess.** Burns violate no city boundary but contradict §3's "no
  coins are ever destroyed". Not chosen — [CT-9](rejected-ideas.md#ct-9).

**Rejected outright:** routing excess to other treasuries (§0) —
[CT-10](rejected-ideas.md#ct-10).

### 6.5 ⚠️ How large the accepted cost actually is — treasuries can hold most of the money

**§6.3 states the cost qualitatively. This section states it numerically, because the
magnitude changes how urgent G12 is.** Added 2026-08-12.

> ✅ **G12 is now decided — §6.6 — and this section is the analysis that drove it.**
> Every figure below is the **undrained** case, which is what the design looked like
> before §6.6. With the adopted 5% continuous drain the steady state becomes
> `d/(d+s+r)`: a below-quorum city goes from **100% → 53.9%**, and a 5%-spending
> city from 53.9% → 36.9%. The numbers here are retained because they are the
> justification, and because they are what returns if the drain is ever removed.

#### The closed form

Treasuries are demurrage-exempt (§6) and deposits are one-way (§1), so a treasury
is a **ratchet**: it fills at the demurrage rate and empties only at whatever rate
its city actually spends. In steady state those balance:

```
demurrage in  =  payouts out
        d · H  =  s · T                    d = 0.058377/yr  (§3.1, = 1 − 0.995¹²)
                                           s = fraction of treasury a city spends per year
                                           H = value held by users
                                           T = value held in treasuries
  ⇒     T / (T + H)  =  d / (s + d)
```

**Treasuries' share of all live value is governed by the ratio of the demurrage
rate to the spend rate** — not by supply, adoption, or the number of cities, which
is why it is worth stating as a formula rather than a simulation output.

> ⚠️ **Precisely: the mint is omitted above, and that is an approximation, not an
> identity.** `X` also flows into treasuries, so the exact balance is
> `d·H + M = s·T` where `M` is the annual mint to cities. Under the **current**
> fixed-amount regime `M` is constant while `H` grows, so `M/H → 0` and the formula
> is the correct asymptote — measured at **53.8% with the mint against 53.9%
> without**, at `σ` = 5%. Under a **percentage-of-supply** mint
> (`architecture.md` §10.6) `M/H` would *not* vanish and the correction would be
> permanent. Do not carry this formula across that change unexamined.

| A city spends, per year | Treasuries hold, of all **live** value |
|---|---|
| **0% — below quorum (§5.7)** | **100%** — see §6.5.1, this is the default, not an extreme |
| 5% | 53.9% |
| 10% | 36.9% |
| 25% | 18.9% |
| 50% | 10.5% |
| 80% | 6.8% |

> ⚠️ **The `s = 0` row is the one that matters, and it is not a limiting case —
> it is what §5.7 mandates for every city until it reaches quorum.** Treated
> separately in §6.5.1 below, because the consequence is different in kind.

#### The claim is robust exactly where it matters

Two models were run and they are reported together, because they part company and
the divergence is informative rather than incidental:

| Spend rate `σ` | Continuous form `d/(σ+d)` | Discrete annual simulation | Agreement |
|---|---|---|---|
| 5% | 53.9% | 52.9% | ✅ within 1 pt |
| 10% | 36.9% | 35.1% | ✅ within 2 pts |
| 25% | 18.9% | 15.4% | ⚠️ diverging |
| 80% | 6.8% | 1.5% | ❌ 4.5× apart |

The gap is a **discretisation artifact, not a disagreement about the system**: an
annual-step model lets a city pay out a fraction of its *post-inflow* balance once
per year (`T* = I(1−s)/s`), which over-drains relative to continuous flow
(`T* = I/σ`). The error is `σ` itself — 5% at `σ`=0.05, 80% at `σ`=0.80.

**The continuous form is the better approximation of the real system**, because
§5.6's pool releases at most every `PAYOUT_BATCH_TIMEOUT` = 1800 blocks — roughly
146 release events per year, not one. And critically, **both models agree closely
in the slow-spending regime, which is the regime this warning is about.**

#### 6.5.1 ⚠️ `s = 0` is the DEFAULT state, and it means total absorption

**§5.7 is explicit: a treasury accumulates from the start but funds no payout until
the city's Orbit has 20 members each with 3 months' tenure.** Below that, the spend
rate is not "low" — it is **exactly zero**, guaranteed by the design. That is the
condition for:

- **every city at launch**, without exception;
- **every city that never reaches quorum** — already flagged open in §5.7 and G13;
- **every city that drops back below it** — G17's re-locking question.

Set `s = 0` in the formula above and it returns `d/(0+d)` = **100%**. Residents keep
paying demurrage into a fund that cannot, by construction, pay anything back:

```
H(t) = H₀ · (1 − d)ᵗ          d = 0.058377/yr
```

| Years below quorum | Residents keep | Absorbed, unspendable |
|---|---|---|
| 1 | 94.2% | 5.8% |
| 5 | 74.0% | 26.0% |
| **11.5** | **50.0%** | **50.0%** |
| 20 | 30.0% | 70.0% |
| 38.3 | 9.6% | 90.4% |
| 100 | 0.2% | 99.8% |

**Half of a below-quorum city's spendable value is absorbed in 11.5 years; 90% in
38.3 years.** Nothing stops it, nothing reverses it, and no attacker is involved.

> ⚠️ **This case is NOT fixed by §6.6, and the reason is deliberate.** An earlier
> revision claimed the drain capped this at 53.9%. **That was wrong**: run to the
> end, an ungated drain leaves people 0, treasury 0 and **miners 1,000** — it does
> not return the money, it exports it. A below-quorum city cannot pay out *by
> design* (§5.7), so its absorption is a **lock, not hoarding**. §6.6 therefore
> **exempts** any city whose outflow counter has never moved, and this case goes
> back to **G13** unsolved. The figures above stand as written.

#### What this changes about how §5.7 must be described

§5.7 presents the quorum as an incentive — *"a visible, on-chain-verifiable balance
waiting on a quorum is a far more credible call to action than any marketing
claim."* That framing is only honest alongside its converse, which is not currently
stated anywhere:

> **If the quorum is never reached, residents' holdings migrate into the treasury
> at 5.84% per year and stay there, unspendable, permanently.** Nothing is
> destroyed and nothing crosses a city boundary — §5.7's *"the treasury simply
> collects and sits"* is exactly right, and §0 and §1 hold throughout. The point is
> what "sits" *means* over time: for a city that never qualifies, it is the gradual
> and total migration of that city's spendable holdings into a fund nobody can ever
> use.

This bears directly on **§9.4's honesty requirement** and on N-7 (*never present the
quorum as an unlock countdown*): the disclosure obligation is larger than N-7
contemplates, because the downside case is not "the fund stays locked" but "your
money moves into it and stays there."

#### It makes G13 urgent — and a candidate answer that ❌ DOES NOT WORK

**"Suppress instead of pool"** — collect nothing from a city that cannot spend —
was proposed and **killed the same day**. It is [§6.4's mechanism](rejected-ideas.md#ct-8)
applied to a different trigger, and it dies of the same defect: **city membership
is self-declared, unverified and freely changeable**, so if a city that cannot
spend also does not collect, **declaring a permanently-dead city means paying
nothing, ever.** §3.0 collapses outright.

> 📐 **The test that generalises, and it has now killed two candidates: *what does
> a user gain by silently changing one dropdown?*** Apply it to any G12 or G13
> design before anything else.

**Nothing here changes §5.7:** below quorum a treasury still **collects and sits**.
**Full records: [CT-13](rejected-ideas.md#ct-13)** (the candidate) and
**[CT-14](rejected-ideas.md#ct-14)** (a retracted claim about migration incentives
that is easy to re-derive and does *not* rescue it).

#### ⚠️ What survives, and it is stronger than before

The same fact that dissolves the migration incentive **sharpens the opt-out**:
because a wallet's city tag and an Orbit membership are independent, a holder can
declare one city and participate in another **with nothing linking them**. So under
any rule that makes some cities not collect, a user declares a dead city, pays
nothing, and carries on earning in their real Orbit exactly as before.

**The opt-out was never about earning — it is about not paying**, and the wall
guarantees the two can be separated. §6.5.2's conclusions about the G13 and G12
candidates are therefore **unaffected by this retraction**, and rest on firmer
ground than the argument that has been withdrawn.

#### What is actually left for G13, stated honestly

- **Suppress collection** — ❌ dead, above: a free opt-out.
- **Escrow the value until the city qualifies** — this is **already what happens**.
  A below-quorum treasury *is* a keyless escrow that only releases on a verified
  tick. §2.1 lists escrow as needing a new `[RESEARCH-GRADE]` mechanism; it does
  not. **The unsolved part is not holding the value — it is what releases it if
  quorum never arrives.**
- And the obvious answers to *that* are each blocked by an existing rule: routing
  it to an active city violates **§0**; burning it contradicts §3's *"no coins are
  ever destroyed"*; returning it to depositors requires enumerating them, which
  **§14** forbids.

**G13 is therefore harder than §2.1's option table suggests, and the re-declaration
property is why.** Any future candidate must be tested against it first: *what does
a user gain by silently changing one dropdown?*

#### 6.5.3 Partial mitigation — the wallet's 6-month city-change floor

**Decision (2026-08-12, `architecture.md` §6.1): the wallet does not permit a city
change within 6 months of the previous one.**

⚠️ **Note the rationale changed.** This floor was first justified as preventing a
*drift* of declarations toward quorum-met cities. **That drift does not exist** —
see the retraction in §6.5.2: earning depends on Orbit membership, not on the
wallet's tag, so re-declaring buys a holder nothing. The rule is kept on narrower
grounds: it slows a flooding attacker switching target cities (§5.6.7), slows
~~`SUBSIDY_MIN_INFLOW` eligibility gaming~~ *(⛔ moot — constant removed 2026-08-22)*, and would matter if any collect/don't-collect
rule were ever adopted. Full statement: `architecture.md` §6.1.

⚠️ **But it is wallet policy, not architecture, and must not be recorded as a fix.**
Consensus cannot enforce it — the membership proof establishes *some* roster city
and never *which* (§3.2), so there is no "previous city" to compare against — and
the consensus-enforced version is impossible for a deeper reason: it would have to
distinguish a self-send from a payment, which stealth addresses exist to prevent.
Full argument, including the `equality.rs` construction that looks like it works
and does not: `architecture.md` §6.1.

**What this changes in the analysis above:**

| | Before the floor | With the floor |
|---|---|---|
| Casual drift toward quorum-met cities | ❌ **never existed** (§6.5.2 retraction) | — |
| A determined actor with a patched wallet | unaffected | **unaffected** |
| Flooding attacker switching target cities | free | **a 6-month commitment per city** |
| ~~`SUBSIDY_MIN_INFLOW` eligibility steering~~ ⛔ *moot 2026-08-22* | ~~free~~ | ~~**slow and costly**~~ |
| The G13 "suppress" candidate | dead | **still dead** — a 6-month opt-out is still an opt-out |
| §6.4's G12 proposal | dead | **still dead**, same reason |
| [`Purpose.md`](Purpose.md) §3 | ✅ upheld | ✅ upheld |

**Stated honestly: the floor's certain effect is on honest movers, and its
contingent benefits are against attackers.** It is defensible on the narrower
grounds above, but it is no longer load-bearing for anything, and the 6-month
length is not derived from any of them. G13 remains open, and every candidate
still has to pass the dropdown test.

#### Why this is worse than any attacker

`architecture.md` §10.3 and §5.6.7 are careful about attackers who lock or farm
value. This is larger than any of them, and needs no adversary:

- A city **below quorum absorbs 100%** of its residents' value — half of it within
  11.5 years (§6.5.1), and that is the mandated starting condition for every city.
- A city spending **5%** of its treasury a year sterilises **half of all live AGC**
  between them.
- It arises from ordinary civic slowness — quorum not met (§5.7), no proposals, a
  dormant Orbit, an inactive month — not from malice.
- It is **not** the same as lost coins. Lost value is inert. Treasury value is
  *spendable in principle*, permanently un-spent in practice, and still counted in
  every published balance.

§6.3 already names the disease: *"dead capital, permanently sterilised, which is
the disease demurrage exists to cure, reappearing at the treasury layer."* The
formula above says how much of the patient it can consume.

#### Consequence: G12 is the dominant long-run variable, not a deferred nicety

For scale, against the other emission questions live at the same time
(`architecture.md` §10.5, §10.6):

| Lever | Moves treasuries' share of supply at year 100 by |
|---|---|
| Emission regime — fixed amount vs 1.5% of supply (§10.6) | **~1 point** (13.9% → 15.0%) |
| **How fast cities spend** | **~48 points** (1.3% → 49.5%) |

**The spend rate dominates every emission parameter by more than an order of
magnitude.** G12 (§6.4) is currently recorded as a deferred future variant; this
analysis says it is the single largest open question about AGC's long-run money
supply, and that §6.4's invariant-respecting options deserve to be worked rather
than parked.

> ⚠️ **What this does NOT establish, stated so the finding is not over-read.**
> The spend rate `σ` is **not calibrated** — no real city has ever governed one of
> these treasuries, and the 5%–80% range is a span of plausible values, not a
> prediction. The models assume uniform cities, no price, and annual or continuous
> flow rather than §5.6's actual batching. What *is* robust is the shape:
> `T/(T+H) = d/(σ+d)` follows from the exemption and the one-way deposit rule
> alone, so **any** slow-spending regime concentrates value in treasuries, whatever
> the exact number turns out to be. Calibrating `σ` is the first thing worth doing
> once any city is live.

### 6.6 Air — the continuous treasury drain ✅ RESOLVES G12 (2026-08-12)

**A city that has *demonstrated it can spend* has its treasury balance *above a cap*
drained continuously at ~2%/yr to Air, a keyless mechanism that pays it to miners.
A city that has never paid anyone is exempt entirely. Air is not a city.**

> 📄 **Full specification and reasoning: [`Air-as-a-mechanism.md`](Air-as-a-mechanism.md), which is authoritative.**
> This section is a pointer and must not be expanded.

**What it means for this document specifically:**

- **§6.5's ratchet is bounded for active cities** — a 5%/yr spender's treasury share
  falls from 53.9% to 45.5% of live value.
- ⚠️ **§6.5.1's below-quorum case is NOT fixed.** The gate exempts any city whose
  outflow counter has never moved, deliberately: such a city *cannot* pay out by
  design (§5.7), so its accumulation is a **lock, not hoarding**, and draining it
  would export residents' money rather than return it. **That case returns to G13.**
- ⚠️ **§0 is narrowed** — value now leaves a city permanently, though never to another
  city. Recorded as an amendment in §0 and `architecture.md` §14, not as a
  compatibility.
- ⚠️ **§6.4's options are closed by it** — routing to other treasuries, burning,
  returning to depositors and suppressing at source are each blocked; miners were the
  only destination left that is neither a city nor destruction.
- ⛔ **It does not solve treasury capture**, which prompted it. A captor who can spend
  extracts faster; one who *denies* is helped. That is **G16** (§5.6.7).

---

## 7. Parameters and gates

| Parameter | Value | Status |
|---|---|---|
| `BLOCKS_PER_PUBLICATION_WINDOW` | 3600 (5 days) | fixed, §4.1 |
| `BLOCKS_PER_EPOCH` | 21600 (= 6 × window) | fixed, §3 |
| `k_in` — min deposits per published inflow window | = the **lowest bucket boundary** (§4.2.2); the count is committed and published only as a coarse range, never exactly | **open** (boundaries + hysteresis), G19 |
| `PAYOUT_BATCH_MIN` — min payouts in a **normal-path** global batch | **7** — floor, not a guarantee; a max-age force-release may be smaller (§5.6.3) | **decided** |
| `PAYOUT_POOL_MIN` — pool occupancy required before a normal release | must **exceed** `PAYOUT_BATCH_MIN`, or the draw flushes the pool and subset selection buys nothing | **open**, G14 |
| `PAYOUT_BATCH_TIMEOUT` — max age of a pending payout; bounds both stragglers and repeated non-selection | **1800 (2.5 days)** — divides the publication window exactly twice; set by the 7-day end-to-end cap (§5.6.8) | **decided** |
| Payout stream duration (§5.3) | **3240 (4.5 days)** — the remainder of the 7-day budget | **decided** |
| End-to-end cap, approval → full funds | **5040 blocks (7 days)** | **decided**, §5.6.8 |
| Treasury debit timing | **at release**, never at approval (§5.6.8) | resolved |
| Batch composition | **age-weighted random subset** of the pool, not a full flush; no entry's inclusion ever certain (§5.6.2a) | resolved, §5.6.2a |
| Age-weighting curve | **flat, bounded-ratio**: `weight ∝ 1 + α·(age / PAYOUT_BATCH_TIMEOUT)`. Privacy preferred over drain speed | **decided** (form), §5.6.2a |
| `α` — flatness constant | suggested **1**, i.e. oldest is at most 2× as likely as newest | **open**, G14 |
| City diversity in the draw | **soft preference**, ~20% per city target; never blocks a release. Hard cap rejected (§5.6.5a) | resolved, §5.6.5a |
| Flooding (*n−1*) defence | **none specified.** Candidate: **verifier eligibility** — draw verifiers at random from a city's *established* members (§5.6.7). Governance, not cryptography | ⚠️ **open** |
| Payout batching scope | **global — all cities in one pool** | resolved, §5.6 |
| Attribution model (Case 1 / Case 2) | **neither — hidden by omission via global batching** | resolved, §4.7.1, §5.6.2 |
| Verifier conflict-of-interest rule | **required** — cannot verify while holding a pending payout | resolved, §5.6.5 |
| Published outflow | **yes — per-city cumulative, window-batched** | resolved, §4 |
| Spendable balance | **public** = inflow − outflow | resolved, §4.3.1 |
| `ROSTER_MIN_POPULATION` | **40,000 people** — sizes the roster (~15,000 cities), gates nothing | **resolved**, G1 *(corrected 2026-08-21: this row read "100k default, open, G1", contradicting §2.1, §8 and the gate table in this same document, plus `routing.rs:25` which holds `40_000`)* |
| Treasury demurrage | none | resolved, §6 |
| Treasury decay cap (future) | — | **open**, G12 |

| Gate | Blocks |
|---|---|
| ~~**G5**~~ ✅ resolved — verifier-threshold signing (§5.1) | — |
| **G18** verifier key registration, loss and rotation *(threshold resolved: 5-of-8)* | R8's construction |
| **G7** cryptographer for ~~O-1~~ ⛔ **(O-1 REMOVED 2026-08-28, §3.3)**, the **spend proof**, and the **new ring-scoped city binding** (**no longer O-2** — dissolved, §5.2) | mainnet for all `[RESEARCH-GRADE]` items |
| ~~**G12**~~ ✅ **RESOLVED 2026-08-12 — §6.6 → [`Air-as-a-mechanism.md`](Air-as-a-mechanism.md).** Gated ~2%/yr drain of balance above **5 × trailing-12-epoch income**, paid to miners; the gate exempts any city that has never paid anyone. ⚠️ **§6.5.1's below-quorum case is therefore exempt, not fixed — it returns to G13.** ⬜ Open: `SUBSIDY_MIN_INFLOW` interaction (G3) |
| ~~**G13** §8.2 pooling vs §0~~ ✅ **resolved (§2.1)** — every roster city hosts its own treasury, so §0 holds with **no population tier at all**. `ROSTER_MIN_POPULATION` (**40,000 people**, giving a **~15,000-city roster**) sizes the roster and gates nothing; publication is gated by `k_in` alone. ⚠️ Cost moves to **G7**: O-1 now runs at n≈15,000 always, so the log-sized proof is a prerequisite. **G13 now covers only the membership side** — cities that never reach quorum (§6.5.1) | §2.1, §6.5.1 |
| **G14** payout batch parameters — `PAYOUT_BATCH_MIN`, `PAYOUT_BATCH_TIMEOUT` (attribution itself is resolved, §4.7.1) | §5.6, **R6 scope** |

## 8. Open items

- [x] **G13 (pooling half) — ✅ RESOLVED (§2.1):** every roster city hosts its own
      treasury, so §0 holds on the inflow path; `ROSTER_MIN_POPULATION` = **40,000 people**, giving a **~15,000-city roster**
      becomes a *publication* threshold (settles G1). ⚠️ Cost transfers to **G7** —
      O-1 runs at n≈15,000 always, making the log-sized one-of-many proof a
      prerequisite. ⬜ Open detail: group publication vs §5.2's per-city
      sufficiency check
- [ ] **G13 (membership half)** — cities that never reach quorum (§6.5.1). Still
      open, and now the whole of G13
- [x] **Attribution model** — ✅ resolved by the global payout pool (§4.7.1,
      §5.6.2). Hidden by omission; R5 gains no research-grade component
- [x] `PAYOUT_BATCH_MIN` = **7** — decided (§5.6). Floor on the normal path only
- [x] `PAYOUT_BATCH_TIMEOUT` = **1800 blocks (2.5 days)** — decided by the 7-day
      end-to-end cap (§5.6.8); payout stream shortened to 3240 blocks (4.5 days)
- [ ] **G14 — `PAYOUT_POOL_MIN`:** must exceed 7, **and** be low enough that
      releases are frequent relative to the 2.5-day timeout — it is the parameter
      that actually controls membership ambiguity (§5.6.9)
- [ ] **Subset-selection entropy source** (§5.6.2a) — must be consensus-derived
      and resistant to miner grinding; prefer entropy committed before the release
      height. **Needs G7**
- [x] **Age-weighting curve** (§5.6.2a) — ✅ decided: **flat**, bounded-ratio form
      `weight ∝ 1 + α·(age / PAYOUT_BATCH_TIMEOUT)`. Privacy preferred over drain
      speed; accepted cost is a longer, higher-variance wait
- [ ] **`α` value** (§5.6.2a) — suggested 1 (oldest at most 2× as likely as
      newest). The ratio *is* the privacy statement, so this is the number that
      quantifies the gradient leak
- [ ] **Flooding / n−1 attack** (§5.6.7) — an attacker manufacturing 6 payouts
      isolates a victim in a batch of 7. Each fake payout costs a whole task
      lifecycle including 5 approvals from 8 drawn verifiers, but that is a **setup** cost:
      a warm stock of near-complete tasks lets the attacker aim at a target on
      demand. Hard in an active city, easy in a quiet one the attacker has
      populated — the same population §8.2 already flags. **Candidate defence:
      verifier eligibility** — draw verifiers randomly from a city's
      *established* members (tenure, completed tasks, reputation), never from
      anyone the worker picks. Governance, not cryptography, and it lives on
      Aggora rather than the chain. Secondary: an unrecoverable per-payout cost.
      Batch-diversity *caps* were considered and rejected (§5.6.5a).
      **Still the only item in the payout path with no defence at all**
- [ ] ⛔ **Shape-identical streaming** (§5.4.1) — batched payouts must not be
      separable by stream shape. Not yet designed; **now load-bearing**, since
      §5.6 makes the batch the anonymity set.
      ⚠️ **Escalated 2026-08-21: until this is designed, `PAYOUT_BATCH_MIN = 7`
      does not hold for anyone.** Payouts stream over 4.5 days (§5.3); ten
      payouts of different totals produce ten differently-shaped streams, which
      separate recipients *within* a batch and drop the set below the floor. So
      every anonymity claim resting on the batch — §5.6.6's worked example and
      §4.2.1's justification for the ungated outflow counter — is currently
      resting on an unbuilt precondition. *(A third dependant,
      `Foundation-as-a-mechanism.md` §3.1, was removed 2026-08-21 along with the
      Foundation itself; the other two remain and are enough.)* **This is the batch's blocking dependency, not a polish item.**
      ⚠️ **This WAS an `architecture.md` §14 non-negotiable** — added 2026-08-10
      (`d2c2ee8`), silently deleted 2026-08-12 by `ada18c2` (*"extract Earth"*, the verbatim message; that mechanism is
      today's **Air**),
      alongside 14 others. **It is being kept OUT of §14 deliberately, which is a
      different fact from having always been a backlog item:** a non-negotiable
      that nothing currently satisfies teaches readers the list can be ignored.
      It returns to §14 **the day it is designed and shipped, not before**
      — Jean's call, party review 2026-08-21.
- [ ] **Verifier conflict-of-interest rule** (§5.6.5) — Aggora-side enforcement
      at verifier assignment
- [ ] `k_in` value (§4.2)
- [ ] **G19 — depositor-count buckets** (§4.2.2): the boundaries (lowest doubles
      as `k_in`) and the hysteresis margin. Shape is settled — per-city,
      committed, coarse range only, one proof discharging both bucket and gate.
      Blocks F3's publication mechanism; anything keyed on the count gets
      **bucket granularity only**
- [ ] Publication mechanism — block-header field vs. treasury-state record (F3),
      now for **both** counters. This is the **write** side
- [ ] **Counter read RPCs** (§4.4) — the **read** side: node methods returning
      `(city, cumulative_in/out, last_published_window_height)`. Neither may ever
      advance per-payout
- [x] **O-2** — ✅ dissolved by the §4 decision (§5.2): all three terms are public
      integers, so consensus compares numbers. No longer blocks R6
- [ ] ⚠️ **The reference crate still implements the SUPERSEDED hidden-balance
      design** (found 2026-08-21, Heiko — untracked until now, and **not** covered
      by §2.1's "what must change in the reference crate" list). `city-treasury.md`
      §4.3.1 reversed balance to a public integer and §8 marks O-2 dissolved, but
      `reference/treasury/src/treasury.rs:19` still holds `balance: RistrettoPoint`
      (a hidden commitment, "nobody holds its opening", `:43-45`) and
      `lib.rs:46` still declares *"Keyless release over a hidden balance (O-2) —
      open."* **No outflow counter exists anywhere in the crate.** `reference/` is
      the spec-in-code, so here the **doc is the newer decision and the crate is
      stale** — the crate changes, not the doc. ⚠️ Anything citing §5.6/§7.6 as an
      available mechanism is currently depending on prose, not on code
      *(the Foundation, which did exactly this, was removed from AGC 2026-08-21)*
- [x] **Replay protection** for verified-tick attestations (§5.5) — specified in
      architecture.md §7.2.1; still to be *implemented* in R6
- [x] **G12 treasury decay — ✅ RESOLVED (§6.6):** the gated Air drain — full spec
      in [`Air-as-a-mechanism.md`](Air-as-a-mechanism.md). ⚠️ **The gate means
      §6.5.1's below-quorum case is exempt, not fixed — it returns to G13.** ⬜ Open:
      ~~the `SUBSIDY_MIN_INFLOW` interaction (G3)~~ ⛔ **moot — constant removed 2026-08-22**
- [ ] ~~G12 treasury decay cap (§6.4)~~ — superseded; ⚠️ **escalated by §6.5.** `T/(T+H) = d/(σ+d)`:
      a city spending 5%/yr leaves **53.9% of all live AGC** in treasuries, 10%/yr
      leaves 36.9%. No attacker required. Dominates every emission parameter by an
      order of magnitude (~48 points vs ~1). Calibrate the spend rate `σ` as soon
      as any city is live — it is currently a guess, though the *shape* follows
      from the exemption and the one-way deposit rule alone

## 9. Amendments to architecture.md recorded here

All rows below have been applied to `architecture.md`; verified 2026-08-10.

| Section | Amendment |
|---|---|
| §3.3 | parameter rows added: publication window, and **demurrage on city treasuries = NONE**; scope note that "everyone pays" covers holders' outputs, not the treasury |
| §5.3 | ~~hidden treasury identity relaxed **on the inflow side only** (§4)~~ ⛔ **WITHDRAWN ENTIRELY on the inflow side 2026-08-28** — the treasury's city is **public** (`architecture.md` §4.3.1, §5.3). ⬜ *Outflow (G14) unchanged and still open* |
| §5.4 | **O-2 marked dissolved** — sufficiency is now an integer comparison (§5.2) |
| §5.5 | rewritten — **two public counters**, inflow and outflow, balance public (§4) |
| §5.6 | new — **the treasury itself never demurrages** (§6), stated in the treasury's own section |
| §7.2.1 | new — **replay protection required** for verified-tick attestations (§5.5) |
| §7.5.1 | new — **shape-identical streaming** required for batched payouts (§5.4.1) |
| §7.6 | new — **global payout pool**, random subset selection, `PAYOUT_BATCH_MIN = 7`, count-or-timeout release (§5.6); rejected the withhold-as-lever variant |
| §8.1 vector 10 | new — **payout-batch flooding (n−1)**, open with no defence specified (§5.6.3) |
| §7.6.1 | new — **verifier conflict-of-interest rule** (§5.6.5) |
| §8.1 vector 2 | split into inflow and outflow; 2b resolved — city totals in aggregate, no per-release attribution |
| §8.1 vector 9 | new — treasury releases are **inherently identifiable**; sets the true baseline anonymity set |
| §8.3 | re-run note: the conclusion holds, but now rests on the global batch rather than on outflow being unpublished |
| §8.4 | new — **worked example: a city with exactly one payout** (§5.6.6) |
| §13 | items 13 (transparency, **revised**), 14 (exemption), 15 (no cross-city), 16 (pointer format), **17 (payout batching, G14)** |
| §14 | **two rules withdrawn and replaced** — "never publish outflow" and "no balance RPC" give way to "no published quantity may advance on a single payout"; plus shape-identical streaming |
| Economics-checks #1 | explicit exception recorded: the "everyone pays" principle excludes treasuries (§6.3) |
