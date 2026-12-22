# Phase 1 — the questions that block code

> ### 📐 Written 2026-09-17 by the Professor, at the founder's request
>
> **Each question below stops an implementer.** Every one has my recommendation attached,
> because a question with no recommendation is a delay dressed as rigour. **None of them is
> answered yet** — a recommendation is not a decision.
>
> Ordered by what they block, not by difficulty.

## Q0 — Which `k(n)` rule? ✅ **MEASURED — take the table.** Instructions 2026-09-17, fee 2026-09-18. Awaiting only the founder's decision

`phase-1.md` §0. The rule as written is **O(n) in the coin's age — worst case 7,909 under the flat rate (2,036 when this was measured, under the surcharge)
multiply-and-floor steps for one spend** — and **it cannot be computed faster without
changing the number it produces**, because the per-step floor does not survive regrouping.

> ### ✅ Measured on `leo 4.4.4`, not argued — [`../archive/experiments/aleo-upkeep/RESULTS.md`](../../experiments/aleo-upkeep/RESULTS.md)
>
> | implementation | instructions |
> |---|---|
> | **table lookup** | **10** |
> | compute the rule, 10-year bound | 487 |
> | compute the rule, **true worst case** | **8,151 — 815×** |
>
> ⛔ **And it is worse than O(n).** Leo requires compile-time-constant loop bounds and
> forbids conditional reassignment in a `final` block, so **the loop runs its full bound on
> every spend: a one-month-old coin pays the same 8,151 instructions as a 169-year-old one.**
> **Option A's only advantage — a cheap common case — does not exist on this platform.**
>
> ✅ **Both paths verified to compute identical values** against `reference/phase1-math`, so
> the 815× is a cost difference and not two different rules.
>
> ✅ **The fee, measured 2026-09-18 on a local chain** (`leo devnode`, charged amount read
> back from the accepted transaction):
>
> | implementation | total fee per spend |
> |---|---|
> | **table lookup** | **2,139 µc (0.0021 credits)** |
> | compute the rule, 1-year bound | 3,000 µc |
> | compute the rule, **true worst case** | **164,922 µc — 77×** |
>
> ⚠️ **The assumption behind the instruction count was false:** a mapping read costs roughly
> ten arithmetic instructions, not one. **It did not change the answer** — the table beats even
> a one-year loop, and Leo forces the full 2,036-step loop on every spend.

**My recommendation: C, a genesis-frozen `k_table[n]`.** O(1) per spend, 9.4 KB for fifty
years of entries, deterministic by construction, no loop and no big integers. And since `n`
is public, **`k(n)` leaves the zero-knowledge circuit entirely** — the transition proves
`owed` against a given public `k`; `finalize` checks `k` against the table.

✅ **The condition this recommendation carried is now met.** It depended on whether a mapping
read beats the loop under Aleo's real `finalize` pricing — measured 2026-09-18, it does, at every
loop bound (`../archive/experiments/aleo-upkeep/RESULTS.md`). **The evidence is complete; the choice is still the founder's.**

⛔ **Whatever is chosen is frozen at genesis.** A one-unit disagreement between two nodes is
a fork, so this cannot be revisited by patch.

## Q1 — What is the annual deposit, now that its derivation is void? 🔴 blocks genesis

**10,512 AGC/city/yr is inherited, and the reasoning behind it is gone.** It was
`157,680,000 ÷ 15,000`, where the numerator was one year of *Monero's tail emission*
(600 AGC/block × 262,800 blocks). **Aleo has no block reward, so that number now rests on
nothing.** `phase-1.md` §3.1.

**Why it cannot be left as-is:** it is genesis-frozen. Getting it wrong is a hard fork on
the money supply, and *"it is what we had before"* is not a justification — the thing we
had before was derived from a schedule we no longer inherit.

**My recommendation: keep 10,512, and justify it forward rather than backward.** It divides
to exactly 876/month with no remainder, the figure is already propagated through every
economic table in `archive/eras/monero/`, and the real question — *what total supply does AGC want by
year N* — is now **fully ours to choose** rather than Monero's to hand us. ⬜ **That choice
is a `[BR]` session, not a lookup.** With a grow-only roster, total issuance is
`876 × 12 × N` per year, so **the supply curve is now a function of the roster, and the
roster is a governance decision.** That is new and it deserves its own sitting.

## ~~Q2 — Is an inflow-only Phase 1 acceptable to ship?~~ ✅ CLOSED 2026-09-17

⛔ **Closed by the founder the same day it was asked: Phase 1 includes the outflow.** A city's
treasury pays out, with the decision made on an outside platform. `phase-1.md` §6.

**Kept rather than deleted, because it records why the question was wrong.** I had read
*"keep things simple"* as *"defer the hard half"* and built a whole boundary on it — §6.1
of the first draft argued at length that inflow-only was the right order of work.
📐 **A simplification I inferred is not a scope decision. Ask, don't derive the boundary
and then justify it.**

## Q3 — Which Aleo upgrade mode, and who may mint? 🔴 blocks deployment, and it is forever

**Aleo's constructor is fixed permanently at first deploy.** `[VERIFIED — snarkVM source]`
The modes are `@noupgrade`, `@admin(address)`, and `@custom`. **`@admin` is a privileged
party and violates I-8.** Mechanism 1 also needs a minting authority (`phase-1.md` §3.4),
and if that authority is an address, it is the same violation by another name.

**My recommendation: `@noupgrade`, with minting bounded by the program itself.** The mint
must be a *consequence of arithmetic*, not an authorised action — `owed(city)` computed from
`epoch_now` and a frozen constant, callable by anyone, paying only the computed amount to
only the named city. **Then there is no minter to privilege**, and I-8 holds.

⛔ **The cost of `@noupgrade` is real and the founder must accept it deliberately: a bug in the
demurrage arithmetic cannot be patched.** That is precisely why §4.1's `slack`
determinism and I-9 matter more than anything else in Phase 1. **`@custom` deserves a look
before committing** — it may allow a bounded, rule-governed upgrade path that is neither a
privileged admin nor permanent paralysis. ⬜ I have not read it; that is research.

## Q4 — Is the city chosen per spend, or once per wallet? ⚠️ blocks the wallet and the circuit

`phase-1.md` §4.4 leaves this open.

**My recommendation: a wallet-level default, overridable per spend.** The default is what
almost everyone will use, and it keeps the common path simple. Allowing the override costs
nothing in the circuit — the city is a public input either way — and it is what makes the
privacy mitigation in §5.2 *possible* rather than theoretical.

⚠️ **Note what this means for the wallet, because it is the one place Phase 1 has a real
UX decision:** the wallet must present ~15,000 cities and cannot default to *"the one you
live in"* without asking for the location the whole reset just stopped requiring. **The
honest default is no default — ask once, on first run, and store the answer.**

## Q5 — Does Mechanism 2 need an equality guarantee, or is it meant to be unequal? ⚠️ blocks the purpose statement

Mechanism 1 is equal by construction. **Mechanism 2 follows holders' choices, so it is
not** — a popular city receives more, and nothing prevents every holder choosing one city.
`phase-1.md` §7.

**My recommendation: leave it unequal, and state the division of labour explicitly.**
**The equal-mint promise lives in Mechanism 1 and is unaffected by any choice anyone makes**
— that is what makes it a promise rather than a hope. Mechanism 2 is then something
different and worth having on its own terms: **a way for a holder to direct the cost of
their own idleness to a place they care about.** Those are two good mechanisms; trying to
make the second one equal as well would either re-introduce a location proof or cap
contributions, and both cost more than the unfairness does.

⚠️ **But this must be written into `Purpose.md`, because the two will otherwise be
conflated** — and a reader who believes AGC promises equal funding, then sees one city
outperform another, will reasonably conclude the promise was broken.

## Q6 — Do the element names survive two mechanisms? ⚠️ naming, but it blocks every document

**The four-element scheme cannot survive a reset to two mechanisms.** Air, Water and Fire
are deferred; calling the survivor **Earth** invokes a scheme that no longer exists. And
`Earth` is already **the most overloaded word in this corpus — four distinct meanings**, one
of which is the planet.

**My recommendation: retire the element names for Phase 1 and use what the mechanisms do —
"the annual city deposit" and "demurrage routing".** The elements earned their place when
there were four mechanisms flowing in opposite directions and a reader could guess a
mechanism's direction from its name. **With two, the scheme explains nothing and the
ambiguity is pure cost.** `archive/eras/monero/` keeps every element name intact as history.

## Q7 — What is an epoch, in Aleo block heights? ⚠️ blocks the constant table

Phase 1 needs `BLOCKS_PER_EPOCH` and `GENESIS_HEIGHT` (`phase-1.md` §3.2), and the
demurrage schedule counts in epochs (§4.2).

**My recommendation: keep the epoch monthly**, since the whole decay schedule and the 876
figure are expressed per month, then set `BLOCKS_PER_EPOCH` from Aleo's actual block time.
⬜ **I have not verified Aleo's block time or its stability**, and a drifting block time
means a drifting month. **If block time is not tight, the epoch should be derived from a
timestamp rather than a height** — but Aleo's timestamp is leader-influenced (the same
property that makes its seed grindable), so that trade needs checking before it is chosen.

## Q8 — Nothing stops a treasury accumulating without limit. Is that acceptable? ⚠️ blocks the economics

`phase-1.md` §5.3. **Air existed to drain the surplus of a city that has spent and holds
more than 5× its trailing income.** Air is deferred, treasury balances do not decay, and
**Phase 1 therefore has no anti-hoarding mechanism for a treasury at all.**

**My recommendation: accept it for Phase 1, and write the number down now anyway.** Phase 1
has no plausible destination for drained surplus — no miners — so any drain built now would
need a recipient invented for it, which is how the Foundation went wrong the first time.
**But measure it:** with Mechanism 1 alone a city accrues 10,512 AGC/yr, so after ten years
a city that never spends holds ~105,120 AGC and is charged nothing. ⬜ **Decide whether that
is tolerable before genesis, because the fix later is a hard fork.**

## Q9 — Is `signature::verify` callable in `finalize`? ✅ **ANSWERED 2026-09-18 — yes, on a running chain**

> ✅ **Verified on `leo devnode`, not just compiled** (`../archive/experiments/aleo-l2-cost/`): a valid signature
> verified inside `finalize` and the state update landed; **the same signature over a different
> value was rejected** and state did not change. ~2,722 µc per signature in `finalize`
> (`[MEASURED]`). **The threshold check stays in public `finalize`; Mechanism 3 keeps its shape.**


`phase-1.md` §6.2. **The 5-of-8 threshold check has to happen somewhere.** `finalize` is
public and re-executed by validators, which is where an authorisation check belongs.
`[UNVERIFIED — I have not confirmed Leo permits it there.]`

**No recommendation — this is a fact to establish, not a judgement.** ⬜ **It is the first
thing to check before writing any Leo**, because if the answer is no, the threshold check
moves into the private `transition` and Mechanism 3 changes shape: the verifiers' approval
would become part of a private witness, and *who checks it* becomes a different question.

## Q10 — The spending quorum, and who manages the judge keys across ~15,000 cities? 🔴 the largest operational problem

`phase-1.md` §6.5. The old design set the quorum at **20 tenured members, the 20th with
≥ 3 months' tenure** (`archive/eras/monero/city-treasury.md` §1464). **G18 — verifier key
registration, loss and rotation — is recorded in `archive/eras/monero/` as still OPEN.**

**My recommendation: keep the 20/3-month quorum, and treat G18 as Phase 1's real risk.**
The quorum is safe to inherit now that it gates only spending and not income
(`phase-1.md` §6.8). **G18 is not.** Across ~15,000 cities, `N` keys each, held by rotating
volunteers, **key loss is not an edge case — it is the steady state.** ⚠️ **This is an
operational problem wearing a cryptographic costume, and it is more likely to sink Phase 1
than any circuit bug.** A city whose judges lose their keys has a treasury **nobody can ever
open**, and `I-6` means there is no recovery key by design.

⚠️ **And it compounds with §6.5's recommendation.** Putting the judge registry on-chain is
right — it stops aggora.org being a liveness dependency for every city's spending — but it
means **rotating a judge set is itself an on-chain authorisation problem**, most naturally
solved by the existing judges signing the rotation. **Which fails in exactly the case that
matters: when they are the ones who are lost.** ⬜ Phase 1 needs an answer to *"the city's
judges are gone"* that is neither a recovery key (breaks `I-6`) nor a hard fork per city.

## Q11 — Who selects the judges? ⚠️ decides whether G14 returns

`phase-1.md` §6.9. If judges are **drawn** per case, a draw needs randomness.

- **Drawn on-chain** → needs consensus randomness → **G14 is back in full**, and Aleo's
  block seed is grindable by its leader.
- **Drawn off-chain by aggora.org** → Phase 1 needs no consensus randomness at all, but
  **aggora.org chooses who adjudicates each case.**
- **A standing panel, elected or appointed** → no randomness needed at all, and the capture
  problem becomes durable instead of per-case. See Q13.

**My recommendation: neither, as stated — and this is the one I would not decide alone.**
An off-chain draw hands aggora.org the power to select a compliant panel, which is *worse*
than a grindable seed: **it makes aggora.org the effective decision-maker while appearing not
to be**, and §6.1's whole point is that it decides nothing about money. ⬜ **Jean should see
this before it is decided.** It is a threat-model question, not a cryptography one.

## Q12 — Does aggora.org's control over who judges break I-8? ⚠️ blocks the invariant claim

`phase-1.md` §7. aggora.org cannot move money (§6.1), but if it decides **who becomes a
judge** it holds structural power over every city's ability to spend. The old design also
had a *"founder-multisig platform pointer"* (`archive/eras/monero/city-treasury.md` §882).

**My recommendation: state plainly that Phase 1 accepts a bounded privileged party, and
name the exit.** Pretending I-8 holds intact would be the worse option — it is the kind of
false *"by construction"* claim Jean's first review already caught once in this project.
**The honest statement: aggora.org cannot take money, cannot forge a payout, and cannot
touch consensus; it can delay or shape a city's ability to spend.** ⬜ The exit — judges
seated by something other than a single organisation — is Phase 2's problem, but **the claim
must be written accurately in Phase 1 or it will be quoted as though I-8 were satisfied.**

## Q13 — Are judges a standing panel, or drawn per case? ⚠️ decides Q11, and part of Q10

`phase-1.md` §6.7. **I inherited `m`-of-`N` from a resolved gate whose body may not be the
same one.** `archive/eras/monero/`'s verifiers were **8 drawn per payout to review claimed work**, at
5-of-8. *Judges adjudicating how money should flow from cities to individuals* reads like a
**standing panel**, which is a different institution.

**My recommendation: standing panel per city, and accept that this changes the threat
model rather than pretending it does not.** Adjudicating *whether* a payment should happen
is not the same task as *verifying that claimed work was done* — it needs continuity,
precedent and accountability, none of which a panel drawn fresh per case can carry. **And
it removes the need for consensus randomness entirely (Q11).**

⛔ **The cost, stated plainly: capture becomes durable.** A drawn panel makes an attacker
re-win the lottery every time; a standing panel has to be captured once. **That is a real
trade and it is Jean's to price, not mine.** ⬜ It also decides Q10's shape: a standing
panel's keys are long-lived (better for rotation, worse if compromised), a drawn panel's are
many and short-lived (the reverse).

⚠️ **Whichever is chosen, `m` and `N` are written generically in `phase-1.md` on purpose.**
5-of-8 is `archive/eras/monero/`'s inherited value for a different body, **not a decision restated.**

## Q14 — Can `DEPOSIT_PER_CITY_PER_EPOCH` ever change, and how? ⚠️ blocks the constant's status

`phase-1.md` §3.4, Trap 2. Because the deposit is a formula —
`(epoch_now - admission_epoch) * RATE` — **changing that rate retroactively recomputes every
city's entire history at the new rate.** A mechanical rewrite of the money supply, with no
transaction and no record of it happening.

**My recommendation: declare the rate immutable, and say so in the same breath as Q1's
value.** Q1 already establishes that the number is genesis-frozen; this makes the *reason*
structural rather than a policy promise — a formula-based accrual **cannot** safely be
re-rated, so freezing it is not a discipline anyone has to maintain.

⬜ **If the founder wants the rate to be changeable**, the design must change with it: store
`accrued_to_date[city]` at each rate change and accrue forward from there. **That reintroduces
a per-city write at every fork** — 15,000 of them — which is exactly the cost §3.3 removed.
**So the choice is: an immutable rate, or a migration event per change. Not both.**

## Q15 — Mint at accrual or at payout? ⚠️ decides what "total supply" means

`phase-1.md` §3.5. The deposit accrues as a formula, so no coin exists until a city pays.

**My recommendation: mint at payout.** Supply then grows only when a city actually delivers
value, an entitlement nobody spends never inflates anything, and it needs no per-city
transaction — which is the whole benefit of §3.3.

⚠️ **The consequence that must be written down wherever supply figures appear: circulating
supply and the sum of city entitlements are two different numbers, both public, and they
diverge permanently.** A city that never pays out holds a growing entitlement against coins
that do not exist. **That is fine, and it will be misreported as a shortfall by the first
person who finds it.** ⬜ This is also the honest input to Q1 — *"what total supply does AGC
want by year N"* has **two** answers under this design, and the interesting one is the
entitlement curve, not the circulating one.

## Q16 — Does the CODE carry the judges' m-of-N, or only aggora.org's word? 🔴 the largest trust question in Phase 1

`phase-1.md` §6.8. In the flow as described, the m-of-N happens **on aggora.org**, and what
reaches the chain is a CODE plus progress attestations.

⛔ **If the chain verifies only aggora.org's signature, aggora.org can issue an award against
any city's treasury, to anyone, including itself.** The m-of-N becomes a policy aggora.org
applies to itself rather than a constraint consensus enforces. ⚠️ **And that is the design
`archive/eras/monero/` explicitly resolved against** — G5, 2026-08-10: *"the verifiers sign, not the
platform"*, *"the platform cannot forge a payout."*

**My recommendation: let the CODE carry the judges' `m`-of-`N` signatures and have the chain
verify those.** The change is small and **nothing a user sees is different — they still get
one CODE and paste it into a wallet, it is just a longer string.** aggora.org stays where
deliberation happens and stops being the thing the money trusts.

📐 **Under that choice, and only then, the `m` signatures must come from `m` DISTINCT keys
in `judges[city]`** — one key presented twice reduces m-of-N to 1-of-N. ⚠️ **The founder corrected
me that this was not part of the design as described, and he was right. It is recorded as a
property of the alternative, not a requirement of the current flow.**

⬜ **The same question applies to progress attestations, and the answer need not be the
same.** *"The work reached 50%"* may reasonably be one attestation from aggora.org — **but
then a compromised aggora.org can drain any award it has already approved, up to its total.**

## Q17 — Encumber at approval, or check only at release? 🔴 decides whether a city can default on finished work

`phase-1.md` §6.6. **R-14 is checked per release, so a city can approve more than it can
pay.** Three awards of 100,000 against a treasury holding 150,000: all approved honestly,
all started, and the third bidder finishes the work and cannot be paid.

**My recommendation: encumber at approval (`committed[city] += total`), and let `expiry`
release the encumbrance.** ⛔ **Work done and unpaid is the one failure that damages what AGC
exists for.** A civic treasury that defaults on completed work loses its credibility once and
permanently. **The failure encumbrance introduces is recoverable and administrative** — a
stalled award locks funds until it lapses. The failure it prevents is neither.

⬜ It makes `expiry` load-bearing rather than hygiene, and it needs a **cancellation path**:
who cancels a stalled award, on whose authority? Probably the judges, as a third attestation
type. **Unspecified, and not something to discover during implementation.**

## Q18 — Can progress be revised downward, or an award cancelled mid-flight? ⚠️ blocks the attestation set

`phase-1.md` §6.5. The ratchet rejects any `bps` at or below the recorded progress, **so
aggora.org cannot walk progress back on-chain.** If work is attested at 75% and later found
to be 25%, the chain has already paid and there is no path down.

**My recommendation: keep the ratchet and solve this off-chain.** A downward path on the
chain is a reversal power, and a reversal power over released funds is a seizure power.
**The honest control is to make a wrong attestation hard to issue, not easy to undo** —
which argues for Q16's threshold covering progress too, and for more milestones rather than
fewer.

⬜ **Cancelling the *un-released remainder* is a different thing and is needed** (Q17):
stopping future tranches takes nothing from anyone and frees encumbered funds. **Design
that. Do not design a clawback.**

## Q19 — Is the CODE a bearer instrument, or bound to a named address? ⚠️ privacy against irrecoverable loss

`phase-1.md` §6.7.

- **Bearer** — the award binds to a commitment; whoever opens it claims. ✅ **The recipient
  stays private across all four tranches**, preserving **I-3** far better. ⛔ **A lost wallet
  is lost money**, and `I-6` guarantees no key exists to recover it.
- **Named address** — ✅ re-issuable if a wallet is lost. ⛔ **The chain publishes the link
  between city, award and recipient across four transactions spread over the life of the
  work** — strictly more linkable than a one-shot payout would have been.

**No recommendation. This is a values question, not a technical one**, trading a privacy
invariant against irrecoverable loss by ordinary people. ⬜ **the founder's call, and Jean should
price the linkability side first.**

## Not questions — things already settled, recorded so they are not reopened

- **Demurrage is integer-only, `2^64` scale, FLAT 995/1000 at every age.** ⛔ The 2%/month
  surcharge after epoch 6 was **removed 2026-09-18** with the monthly refresh — zero upkeep
  requires a memoryless rate. `phase-1.md` §4.1–§4.2.
- **There is no refresh, and the wallet shows the true value locally.** `phase-1.md` §4.5.
  Decided 2026-09-18.
- **The Monero-era Rust prototype is not a porting source.** It uses the `1e18` scale, not
  `2^64`. `[VERIFIED 2026-09-17 by reading it]` *(Its flat 995 now happens to match.)*
- **Treasury balances do not decay in Phase 1.** `phase-1.md` §5.3.
- **The roster is grow-only, by hard fork**, and a newly admitted city accrues from its
  admission epoch, never from genesis. `phase-1.md` §3.3.
- ⚠️ **Whether the judges' m-of-N is enforced ON-CHAIN is NOT settled — it is Q16.** G5
  (resolved 2026-08-10, *"the verifiers sign, not the platform"*) points one way; the flow
  as described points the other. **This row used to claim it was settled. It is not.**
- ⛔ **A city has two monotonic public counters, not a balance** — cumulative inflow and
  cumulative outflow (**R-6**), with `available` derived. **R-14** is an expression over
  them. A decrementing balance has an underflow class the counters do not.
  `phase-1.md` §3.2.
- ✅ **Mechanism 1 needs no transaction at all.** The deposit is a pure function of the
  epoch, so nothing is claimed and no roster is ever iterated. `phase-1.md` §3.3.
- ⛔ **The digest must cover every field of both objects** — the award and each progress
  attestation. Sign `bps` but not `code` and a 100% attestation releases a different award.
  **Each omission is a total compromise and each looks harmless alone.** `phase-1.md` §6.4.
- ⛔ **Progress ratchets: `bps` strictly greater than the recorded progress.** A used-flag is
  the wrong shape when one award releases four times. `phase-1.md` §6.5.
- ⛔ **A tranche is computed from the total, never by summing slices** —
  `total * bps / 10000 - released`. Self-correcting, so the 100% milestone pays exactly
  `total` with no dust. `phase-1.md` §6.5.
- **Replay is prevented on-chain, not by aggora.org.** The whole point of the split is that
  the chain does not trust the decision layer, so the ratchet lives in consensus state.
  `phase-1.md` §6.5.
- **An award expires.** Without `expiry` an approval is a permanent standing claim — and
  under encumbrance (Q17) it would lock the funds forever. `phase-1.md` §6.4.
- ⛔ **Phase 1 has no clawback.** A released tranche cannot be reversed and `I-6` means no
  key exists that could. **The drawdown is the mitigation** — fraud costs at most one
  tranche. `phase-1.md` §6.9.
- **`outflow + release ≤ inflow` (R-14) is enforced on-chain.** The one guarantee that
  holds no matter who authorises what.
- **External cryptographic review is still required** before mainnet. This reset removed
  **two and a half** of G7's four problems from Phase 1's scope — ⚠️ **not three, as I
  first wrote; R8's threshold is in, only its blindness is deferred** — and it **did not
  remove the audit.**
