# R5 (treasury) — open cryptographic questions to resolve BEFORE building

> 🜁 **Aleo base change (2026-09-17):** read [`ALEO-BASE-CHANGE.md`](ALEO-BASE-CHANGE.md) before acting on anything here — it is the canonical register of what the move off Monero preserved and what it broke.
>
> ⚠️ **The subject survives; the `city-tag` crate these questions ask about did not travel.** Re-ask each one against the Leo program.

> ⛔ **Ideas this document rejected live in [`rejected-ideas.md`](rejected-ideas.md)** — the reasoning that killed each one, so none is re-proposed without it.

> Surfaced during the architecture↔roadmap↔implementation audit. These are
> design-level issues in the **already-"done" R4 (`city-tag`)** crate that R5
> (`treasury`, §5) is meant to build directly on top of. They are not bugs in
> R4's tests — the tests pass — but R4 as written may not actually *compose*
> with the keyless, ~~hidden~~ treasury R5 requires. Resolve (or consciously accept)
> each before writing treasury code against R4. ⚠️ **2026-08-28: the treasury is still
> KEYLESS and no longer HIDDEN — see the banner below. Read "hidden" anywhere in this
> document as historical.**
>
> Audience: whoever designs R5, and the G7 cryptographer.
> Spec refs: architecture.md §4.2, §4.3.1, §5.1, ~~§5.3~~, §5.4, §14.
>
> ### ⛔ 2026-08-28 — **O-1 IS REMOVED FROM AGC.** The routing decision is DECLARED, deliberately.
>
> **The founder withdrew the hidden-destination requirement.** Canonical statement:
> [`architecture.md`](architecture.md) **§4.3.1**. §5.3 (hidden treasury identity) is
> withdrawn on the inflow side; **§5.4's law is untouched and is the reason the change
> works.** *(⬜ The outflow half — gate G14 — is still open.)*

---

## C-1 (substantive) — R4's same-city equality proof does not obviously compose with a *keyless* treasury

### What R4 built

`reference/city-tag/src/equality.rs` exposes:

```rust
prove_same_city(c1, r1, c2, r2, rng) -> EqualityProof
verify_same_city(c1, c2, proof) -> bool
```

For `C1 = v·H + r1·G` and `C2 = v·H + r2·G` with the **same** committed city
`v`, the difference `D = C1 − C2 = (r1 − r2)·G` has no `H` component, so "same
city" reduces to a Schnorr PoK of `d = r1 − r2` with `D = d·G`. Sound and
correct **as a two-party statement** — but note the prover must know **both
blinding factors `r1` and `r2`.**

### Why that collides with the architecture

In routing, `c1` is the wallet's output tag (wallet knows `r1`, fine) and `c2`
is the **treasury's** city tag. For a proof to exist, *someone must know `r2`*.
That requirement is squeezed between two §5 constraints that point opposite ways:

| If `r2` is… | Then… | Breaks |
|---|---|---|
| **secret, held by someone** | a key/secret exists that authorizes routing | **§5.1 "keyless — no person or server holds its key"** |
| **fixed / public (e.g. `r2 = 0`)** | `c2 = CityId·H` is recomputable by anyone, who can then test every output's tag for equality against each public city | **§4.2 / §5.3 hiding & hidden treasury identity — the city is revealed** |

R4's tests pass only because the **test harness holds both blindings itself**
(`completeness_same_city_verifies` constructs both tags locally). The composition
R5 actually needs — prove an output routes to a treasury whose opening *nobody*
holds and whose identity is *hidden* — is **not demonstrated, and is not
obviously achievable with this primitive.**

### The crux question for R5 / G7

> Who, if anyone, holds the witness that authorizes "this output routes to city
> X's treasury", such that (a) no key-holder can be coerced (§5.1) and (b) the
> destination city stays hidden from observers (§5.3)?

### Candidate directions (for the cryptographer to weigh — not decisions)

1. **Set-membership instead of pairwise equality.** Prove the output tag opens to
   a `CityId` on the *public* canonical list (a one-of-N / ring-style membership
   proof over `H`-commitments), and route by the committed value without ever
   naming a treasury tag. Removes the "who knows `r2`" problem entirely.
2. **Treasury tag with a publicly-derived blinding (NUMS per city).** Make each
   treasury's `r2 = H_scalar("treasury-blinding" ‖ CityId)` — deterministic, no
   key-holder. ⚠️ But then `r2` is *public*, so anyone can recompute `c2` and the
   equality check leaks the city (this is the §5.3 failure above). Only viable if
   the city set is *not* meant to be hidden from a determined observer — almost
   certainly unacceptable per §14.
3. **Move the secret to the proof, not the treasury.** Keep treasuries as public
   commitments but require the *spender* to prove membership in zero knowledge so
   the validator learns "routes to some valid treasury" without learning which.
   (Overlaps with direction 1.)

Direction 1 looks most aligned with §5.1 + §5.3 simultaneously. **This may
invalidate the equality-proof primitive as R4's routing mechanism** — better to
learn that now than after R5 is built on it.

### Resolution in the reference track (direction 1 prototyped)

Direction 1 is now built and tested in `reference/city-tag/src/membership.rs`
(`prove_membership` / `verify_membership`, `Roster`). It is a 1-of-N OR-proof
(Cramer–Damgård–Schoenmakers, Fiat–Shamir): for a tag `C = v·H + r·G` and the
public roster `{v_i}`, it proves "I know `dlog_G` of one of `P_i = C − v_i·H`".
The true branch is `P_j = r·G` (the wallet already holds `r`); **no treasury
blinding `r2` exists anywhere**, so the keyless (§5.1) + hidden (§5.3) collision
that sank pairwise equality simply does not arise. 10 tests cover completeness at
every roster position, non-members being unprovable, and binding to both the tag
and the roster digest. Tags are built from real R2 ids via `CityId::from_parts`
(this also exercises C-2's full FNV-1a range, not toy literals).

This confirms the design finding: **pairwise same-city equality is the wrong
routing primitive for a keyless + hidden treasury; membership is.** R4's
`equality` module is a building block / stepping stone, not the final routing API.

> ⚠️ **AMENDED 2026-08-28.** The finding's *premise* is gone — the treasury is no longer
> hidden — so **neither equality nor roster membership is the routing primitive any
> more: a declared integer is** (`architecture.md` §4.3.1). ✅ **The conclusion about
> `equality` still holds** and for a sharper reason: **what must now be proved is that
> the declared index equals the REAL RING MEMBER's committed tag** — a statement over
> the ring, which pairwise same-city equality also cannot express.

Caveats this prototype does **not** settle (still G7 / R5 work):
- The proof is `O(N)` in roster size; production wants a log-sized one-of-many
  proof (Groth–Kohlweiss / Bulletproofs).
- Membership proves the tag is a *valid city*, keylessly — it does **not** by
  itself aggregate each city's demurrage into a hidden per-city treasury. That
  per-city accumulation/release over hidden amounts (§5.4) is the remaining R5
  design, now unblocked to build against `membership` rather than `equality`.

### Action

- [x] Prototype direction 1 (membership) in the reference track and confirm it
      composes keyless + hidden — done (`membership.rs`).
- [ ] G7 cryptographer reviews the membership primitive (soundness of the
      hand-rolled OR-proof; log-sized replacement) before mainnet.
- [x] Treat R4's `equality` module as a building block / stepping stone, not the
      final routing API; roadmap R4→R5 notes updated.

---

## C-2 (consistency) — `CityId` means two different things in R2 and R4

No correctness bug today, but the two crates disagree on what a `CityId` *is*,
and R4 is **not actually integrated with R2's real ids.**

| Crate | `CityId` is… | Evidence |
|---|---|---|
| `city-dataset` (R2) | **FNV-1a of the normalized `(country,state,city)` triple** — a near-uniform 64-bit value | `reference/city-dataset/src/city.rs::CityId::from_parts` |
| `city-tag` (R4) | documented as "a **GeoNames-derived** id"; tested with small literals like `CityId(2_950_159)` (Berlin) | `reference/city-tag/src/citytag.rs` + its tests |

R4 never calls `CityId::from_parts`; it hand-builds small ids. The scalar
embedding `cityid_to_scalar` is injective for *any* `u64`, so nothing breaks in
isolation — but:

- The comment in `citytag.rs` ("GeoNames-derived id") is **wrong** for the ids
  R2 actually produces.
- Any future assumption that a `CityId` is small (e.g. range checks, compact
  encodings, or a bounded membership proof in C-1 direction 1) must be checked
  against the **full 64-bit FNV output**, not GeoNames' small integers.
- When R4 and R2 are wired together, tests should construct tags from
  `CityId::from_parts(...)`, not literals, so the integration is actually
  exercised.

### Action

- [ ] Pick one canonical `CityId` definition (FNV-1a per R2 is the live one) and
      fix R4's doc comment + tests to use it via `from_parts`.
- [ ] Re-check any "fits in a scalar / is small" assumption against the FNV range
      before it's relied on (especially if C-1 goes the membership-proof route).

---

## §5.4 — open after the inflow half of R5 landed

With C-1 resolved, the **inflow / aggregation half** of R5 is built
(`reference/treasury/`): a keyless homomorphic balance accumulator, §8.2-pooled
routing, deposits gated by the membership proof. Building it surfaced the two
remaining §5.4 questions — both must be settled (ideally with G7) before payouts
(R6) can be built on top.

### O-1 (substantive) — the routing *decision* in the clear — ⛔ **CLOSED 2026-08-28: NOT A PROBLEM. The decision is in the clear on purpose.**

> ### 📐 The most complete reversal in this corpus, and it is worth reading as one
>
> **O-1 opened because `TreasuryBook::route` took a cleartext `source_city` and "an
> observer learned the destination."** That was recorded as a defect, `oblivious.rs`
> was built to fix it, and the fix cost **7.201 GB and ~6–8 h per transaction**
> `[MEASURED]`.
>
> ⛔ **On 2026-08-28 the founder decided the original behaviour was correct.** A settlement
> **declares** its destination; consensus credits that treasury directly;
> **`TreasuryBook::route` is the shipping design** and `oblivious.rs` is not.
>
> ✅ **What still must be built, and it is not O-1:** the declared index must be bound
> to **the real ring member's** committed tag — over the **ring (16)**, not the roster.
> ✅ **CONSTRUCTION SETTLED 2026-08-28** — it folds into CLSAG as a third aggregated statement (a commitment to zero over `G`, the same species CLSAG already aggregates) for **`+32 B per input` and zero extra responses**: `architecture.md` **§4.3.4**. ⛔ **The SECURITY PROOF is not settled** — CLSAG is proved for two aggregated statements, not three. **G7 item, not an afternoon.**
>
> 📐 **The lesson, and it is this document's to carry:** ***"an observer learns X" is not
> a defect until someone has decided X must be hidden and priced what hiding it
> costs.*** O-1 was written as a bug report and never as a requirements question.

`TreasuryBook::route` took `source_city` as a cleartext argument (as the R3
simulation did), so **which treasury gets credited was decided from the declared
city** — an observer learned the destination.

**Resolved** in `reference/treasury/src/oblivious.rs`
(`prove_oblivious_deposit` / `verify_oblivious_deposit`,
`TreasuryBook::apply_oblivious`): a deposit publishes one update commitment per
treasury — the target's commits to `amount·H`, every other to `0·H` — with
`Σ U_i = C_dem` checked in the clear and a 1-of-N OR-proof that **all but one
update commit to zero**. Since a commitment to `0` is indistinguishable from one
to `amount` (Pedersen hiding), an observer cannot tell which city grew; the sum
constraint forces exactly one treasury to receive the full demurrage (no split,
skim, or duplication). 7 tests incl. `two_nonzero_updates_cannot_verify` (the
double-credit attack) and a `TreasuryBook` end-to-end. §8.2 pooling is evaluated
wallet-side, then the resolved treasury is credited obliviously, so pooling no
longer leaks the source city either. `O(n²)`, hand-rolled — production wants a
log-sized one-of-many (Groth–Kohlweiss); needs G7.

> ⛔ **Costed 2026-08-22, and the replacement is not enough.** O-1 is **7.201 GB and
> ~6–8 h verify per transaction** at n = 15,000 (`treasury/examples/o1_cost.rs`).
> A log-sized proof fixes **verification** (~78 ms) and leaves the **`n` update
> commitments — 480 KB per transaction**, larger than a whole block. **The
> settlement cadence must change too.** Only recorded route: candidate D,
> [`Block-size-constraints.md`](Block-size-constraints.md) §7D.

### O-2 (substantive) — keyless *release* over a balance nobody can open

`balance = (Σ a_k)·H + (Σ r_k)·G`, and the aggregate blinding `Σ r_k` is split
across all depositors, so **no party can open the balance** (this *is* the
keyless property, §5.1). But a payout (R6) must prove a release is `≤ balance`
— a range/non-negativity statement on a commitment **nobody can open**. Standard
range proofs need the opening. Candidate directions for G7:

1. **Publicly-derived per-city blinding** (NUMS), so `Σ r_k` is a known function
   and the balance opening is recomputable by consensus — trades some hiding
   (echoes C-1 direction 2; weigh against §5.3 / §14).
2. **Accumulate openings, not just points:** require each inflow to also commit
   its blinding into a structure the release proof can use, so the treasury can
   prove statements about its own balance without a human key.
3. **Defer to the spender:** the R6 payout claimant supplies the range proof over
   the release and remainder, with the treasury contributing only the aggregate
   commitment.

> ## ✅ O-2 RESOLVED — 2026-08-10 (second revision)
>
> **The treasury-transparency decision now publishes cumulative OUTFLOW as well
> as inflow** ([`city-treasury.md`](city-treasury.md) §4, architecture.md §5.5).
> All three terms of `cumulative_outflow + release ≤ cumulative_inflow` are
> public integers, so **consensus compares numbers.** There is no range statement,
> no unopenable commitment, no claimant-supplied proof. O-2 no longer exists and
> **no longer gates R6.**
>
> The recipient privacy that the hidden balance used to provide is now bought by
> **batching** instead: the inflow counter advances once per 5-day window gated on
> `k_in`, and the outflow counter — which cannot be gated, since consensus needs
> the true figure (`city-treasury.md` §4.2.1) — is protected by the **global
> payout pool** (architecture.md §7.6), which releases every city's payouts
> together so no counter movement ever locates an output.
> The privacy cost of that trade is recorded in `city-treasury.md` §5.4 — it is
> real, and the payout-batch parameters (gate **G14**) are still open. The
> *attribution* question is closed: the global payout pool (architecture.md §7.6)
> hides which treasury funded which output by never recording the mapping.
>
> **The lesson worth keeping:** anything consensus validates in the clear is
> thereby public. O-2 was unsolvable *precisely because* the design wanted
> consensus to check an inequality whose terms were hidden. Publishing the terms
> dissolves the problem; it does not "solve" it.
>
> ---
>
> *The two paragraphs below are the superseded intermediate state (inflow public,
> outflow hidden), kept because they record how the bound changed in stages.*
>
> **Update 2026-08-10 — the bound is now public (architecture.md §5.5).** The
> treasury-transparency decision ([`city-treasury.md`](city-treasury.md) §4)
> publishes each city's **lifetime demurrage
> inflow** as a cleartext integer. O-2's statement therefore changes from
> "prove `release ≤` a commitment nobody can open" to "prove
> `cumulative_outflow + release ≤` a **public integer**". The unopenable bound
> becomes a known bound, which favours direction 3 above: the claimant proves it,
> the treasury contributes only the aggregate outflow commitment.
>
> ⚠️ **O-2 is not resolved by this.** Cumulative *outflow* remains a hidden
> commitment (publishing it would expose payout amounts — see
> [`city-treasury.md`](city-treasury.md) §5.4), so the inequality is still a zero-knowledge
> statement over hidden values, just against a known upper bound. Still
> `[RESEARCH-GRADE]`, still gates R6, still needs G7.

### Action

- [x] ~~O-1: prototype the oblivious per-city credit (one-of-many update proof) so
      the routing decision is hidden, not declared — done (`treasury/oblivious.rs`).~~
      ⛔ **REVERSED 2026-08-28 — the routing decision IS declared, by decision.**
      `oblivious.rs` is not on the shipping path. ⚠️ **Do not delete the crate**: its
      `o1_cost.rs` harness is the measurement of record for what obliviousness cost,
      and `Block-size-constraints.md` cites it throughout.
- [x] ✅ **(2026-08-28) The SPEND PROOF (F1.3) is no longer research-grade in
      construction.** Under `architecture.md` §3.2(2)'s redefined rule it is **linear
      plus one**: a **fourth aggregated CLSAG statement** (ring-dependent, `+32 B/input`)
      **plus one ordinary Bulletproofs+ range proof on a public commitment**
      (ring-INdependent). ***The part that needs the ring is linear; the part that needs a
      range proof does not need the ring — nobody had separated them, and that is why R9
      was hard.*** §4.3.5. ⛔ **Still owed: the aggregation PROOF (G7) and
      implementation.**
- [ ] ⛔ **NEW (2026-08-28): bind the declared city to the real ring member's tag.**
      A conjunction over the ring, sharing the spend proof's challenge (R9 shape).
      ✅ **CONSTRUCTION SETTLED 2026-08-28** — it folds into CLSAG as a third aggregated statement (a commitment to zero over `G`, the same species CLSAG already aggregates) for **`+32 B per input` and zero extra responses**: `architecture.md` **§4.3.4**. ⛔ **The SECURITY PROOF is not settled** — CLSAG is proved for two aggregated statements, not three. **G7 item, not an afternoon.**
- [ ] ⛔ **NEW (2026-08-28): uniform three-output transaction shape.** A payment has
      three outputs, a refresh two — the classes leak by counting. Refreshes must emit
      a dummy recipient (`architecture.md` §4.3.3, **F-6**).
- [ ] ⛔ **NEW (2026-08-28): small-city routing-tag pooling**, matching the grouping
      §4.2 already applies to the counters. Rule not yet specified.
- [x] ~~O-2 / G7: choose how a keyless treasury proves `release ≤ balance`~~ —
      **the DESIGN question is dissolved**, not answered (§4 transparency: all
      three terms are public integers, consensus compares numbers).
- [ ] ⚠️ **O-2 in the CRATE is still open, and that is a different statement.**
      `reference/treasury/` never adopted the §4 decision:
      `treasury.rs:19` still holds `balance: RistrettoPoint` (hidden commitment),
      `lib.rs:46` still declares O-2 open, and **no outflow counter exists
      anywhere in `reference/`**. The crate must be migrated to public-integer
      inflow/outflow counters before R6 can be built on it. **This is
      implementation work, not a G7 question.** *(Recorded 2026-08-21 — this
      file previously asserted both senses without distinguishing them.)*

---

## Status

~~C-1 is **resolved** (membership proof, `city-tag/membership.rs`) and **O-1 is
resolved** (oblivious per-city credit, `treasury/oblivious.rs`) — the R5 inflow
*and hidden routing* are built (`reference/treasury/`).~~

⛔ **AMENDED 2026-08-28.** **O-1 is CLOSED as not-a-problem, not resolved** — the routing
decision is declared by design. And **C-1's membership proof over the roster is no longer
needed on the inflow path** either: `c ∈ roster` is an integer comparison. ✅ *Both
`city-tag/membership.rs` and `treasury/oblivious.rs` remain valuable as measured
reference constructions; neither is on the shipping path for the treasury credit.* C-2 remains open as
housekeeping (now partly exercised — `treasury` tests use real `from_parts` ids).

**O-2 — corrected 2026-08-21. This section previously said "the one live blocker
is O-2 … wants G7 review," contradicting the ✅ RESOLVED banner above it in the
same file. Both were describing different things:**

| Sense | Status | Why |
|---|---|---|
| **O-2 as a design/G7 question** | ✅ **dissolved** | §4 publishes cumulative outflow; all three terms of `outflow + release ≤ inflow` are public integers. No range statement, no unopenable commitment. **No longer needs G7 and no longer gates R6 by design.** |
| **O-2 as a fact about `reference/treasury/`** | ⬜ **still open** | The crate never adopted the §4 decision — `balance: RistrettoPoint`, `lib.rs:46` declares O-2 open, no outflow counter exists. **Implementation debt, not a research question.** |

**The live blocker is therefore a migration, not a cryptographer.** Whoever
builds R6 must first move `reference/treasury/` to public-integer counters. See
`city-treasury.md` §8 for the same item on the treasury side.
