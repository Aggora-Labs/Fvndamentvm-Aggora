# Rejected ideas — the graveyard, with the reasoning that killed each one

> 🜁 **Aleo base change (2026-09-17):** read [`ALEO-BASE-CHANGE.md`](ALEO-BASE-CHANGE.md) before acting on anything here — it is the canonical register of what the move off Monero preserved and what it broke.
>
> ⚠️ **Every kill still stands by default — but a kill that turned on a *Monero* mechanism must be re-asked, not assumed.** Do not re-propose anything here without reading its reasoning first.

Every idea AGC considered and did not adopt, in one place, organised by the
document it came from.

**Why this file exists.** [`architecture.md`](architecture.md) §5.7 and §5.8
established the convention that a dead mechanism is *recorded rather than
deleted*, "so it is not re-proposed without the reasoning that killed it."
[`Air-as-a-mechanism.md`](Air-as-a-mechanism.md) §11 and
[`city-treasury.md`](city-treasury.md) §6.1 then cited that convention and
followed it. The convention worked — and it left the design documents carrying
roughly as much text about what AGC *is not* as about what it *is*. This file
takes that weight. The source documents keep their section numbers and a
one-line verdict; the reasoning lives here.

**How to use it.**

- **Before proposing a mechanism**, search this file. Most good ideas in this
  space have been proposed here already, and about a third of them died for a
  reason that is not obvious until you read it.
- **A verdict here is not always permanent.** Entries carry a status, and
  `🔓 OPEN` means the door is still open under a named gate. Entries that record
  *what would change the decision* say so explicitly.
- **Nothing accepted lives in this file.** If a mechanism stands, its home is the
  design document, not here.

## Status vocabulary

| Status | Meaning |
|---|---|
| ⛔ **REJECTED** | Proposed, never adopted, and the objection is structural. Re-proposing needs a new argument, not a new rate. |
| ❌ **REMOVED** | Adopted or approved at some point, then taken out. The design once depended on it; it no longer does. |
| ⚠️ **NOT ADOPTED** | Analysed and declined on judgement rather than on a defect. The arithmetic worked. |
| 🔓 **OPEN** | Declined for now, under a named gate that could reopen it. |
| ❌ **RETRACTED** | Not a mechanism — an *analysis* that was published, found wrong, and withdrawn. Kept because the error is instructive and the wrong conclusion is still reachable. |

## Index

| ID | Idea | Status | From |
|---|---|---|---|
| | **`architecture.md`** | | |
| [ARCH-1](#arch-1) | Growth bonus — mint 5% of an inflow record | ❌ REMOVED | `architecture.md` §5.7 |
| [ARCH-2](#arch-2) | Cumulative milestones — mint at powers of ten | ❌ REMOVED | `architecture.md` §5.8 |
| [ARCH-3](#arch-3) | Consensus-enforced city-change floor | ⛔ REJECTED | `architecture.md` §6.1 |
| [ARCH-4](#arch-4) | Five payout-key custody variants | ⛔ REJECTED | `architecture.md` §7.3 |
| [ARCH-5](#arch-5) | Four subsidy shapes that must count people | ⛔ REJECTED | `architecture.md` §10.3 |
| [ARCH-6](#arch-6) | Percentage-of-supply emission after year 13 | ⚠️ NOT ADOPTED · 🔓 G3 | `architecture.md` §10.6 |
| [ARCH-7](#arch-7) | Bootstrap subsidy `s` — a redirect of block reward | ❌ REMOVED | `architecture.md` §10.3 |
| [ARCH-8](#arch-8) | A parallel chain recording `(wallet id, demurrage paid)` | ⛔ REJECTED | `architecture.md` §3.4.1 |
| [ARCH-9](#arch-9) | Have consensus verify the demurrage ledger | ⛔ CANNOT BE BUILT | `architecture.md` §3.4 |
| [ARCH-10](#arch-10) | Version B — the wallet hands `Q` to Aggora | ❌ REMOVED | `architecture.md` §7.3 |
| [ARCH-11](#arch-11) | Plain one-time keys are enough for payout privacy | ❌ RETRACTED | `architecture.md` §7.4 |
| [ARCH-12](#arch-12) | Allocate `X` by cumulative-inflow milestone band | ⛔ REJECTED | `architecture.md` §10.4 |
| [ARCH-13](#arch-13) | Keep the integer decay loop and prove it in an arithmetic circuit | ⛔ REJECTED | `architecture.md` §3.2(2) |
| | **`city-treasury.md`** | | |
| [CT-1](#ct-1) | Demurrage the treasury, pay it to residents | ⛔ REJECTED | `city-treasury.md` §6.1 |
| [CT-2](#ct-2) | A civic pension for the elderly | ⛔ REJECTED | `city-treasury.md` §6.1.1 |
| [CT-3](#ct-3) | A live, per-payout public balance | ⛔ REJECTED | `city-treasury.md` §4 |
| [CT-4](#ct-4) | Trusting Aggora to publish balances | ⛔ REJECTED | `city-treasury.md` §4 |
| [CT-5](#ct-5) | A deterministic batch head | ⛔ REJECTED | `city-treasury.md` §5.6.2a |
| [CT-6](#ct-6) | Withholding payouts as a behavioural lever | ⛔ REJECTED | `city-treasury.md` §5.6.4 |
| [CT-7](#ct-7) | A hard city-diversity cap in the draw | ⛔ REJECTED | `city-treasury.md` §5.6.5a |
| [CT-8](#ct-8) | Collect less at source when a treasury is full | ⛔ REJECTED | `city-treasury.md` §6.4 |
| [CT-9](#ct-9) | Destroy the excess | ⚠️ NOT ADOPTED | `city-treasury.md` §6.4 |
| [CT-10](#ct-10) | Pool a stagnant treasury's excess into active treasuries | ⛔ REJECTED | `city-treasury.md` §6.4 |
| [CT-11](#ct-11) | Publish inflow only; never publish outflow | ❌ REVERSED | `city-treasury.md` §4.6 |
| [CT-12](#ct-12) | The two attribution models — visible and oblivious | ⚠️ NEITHER ADOPTED | `city-treasury.md` §4.7 |
| [CT-13](#ct-13) | Suppress collection from a city that cannot spend | ⛔ REJECTED | `city-treasury.md` §6.5.1a |
| [CT-14](#ct-14) | *Claim:* re-declaration is "strictly dominated" toward quorum cities | ❌ RETRACTED | `city-treasury.md` §6.5.2 |
| [CT-15](#ct-15) | *Claim:* small cities are pooled to protect their privacy | ❌ RETRACTED | `city-treasury.md` §2.1 |
| | **`Air-as-a-mechanism.md`** | | |
| [AIR-1](#air-1) | A percent-of-income spend rule | ⛔ REJECTED | `Air-as-a-mechanism.md` §11.1 |
| [AIR-2](#air-2) | An ungated drain | ⛔ REJECTED | `Air-as-a-mechanism.md` §11.2 |
| [AIR-3](#air-3) | Air as a city | ⛔ REJECTED | `Air-as-a-mechanism.md` §11.3 |
| [AIR-4](#air-4) | Routing the drain to other city treasuries | ⛔ REJECTED | `Air-as-a-mechanism.md` §11.4 |
| | **`Purpose.md`** | | |
| [PURP-1](#purp-1) | Do not mint a dormant city's share at all | ⛔ REJECTED | `Purpose.md` §4.1 |
| [PURP-2](#purp-2) | Gate the share on quorum rather than outflow | ⛔ CANNOT BE BUILT | `Purpose.md` §4.1 |
| | **`Social_layer_Aggora_Requirements.md`** | | |
| [SOC-1](#soc-1) | Completion incentives via the verification path | ⛔ REJECTED | `Social_layer…` §3.3 |
| [SOC-2](#soc-2) | A rejected-claim register with reasons | ⛔ REJECTED | `Social_layer…` §6.4 |
| | **`FCMP-and-launch-anonymity.md`** | | |
| [FCMP-1](#fcmp-1) | Launch AGC with FCMP++ | ⛔ REJECTED | `FCMP-and-launch-anonymity.md` §2 |
| [FCMP-2](#fcmp-2) | Dummy outputs to pad a young anonymity set | ⛔ REJECTED | `FCMP-and-launch-anonymity.md` §3 |
| [FCMP-3](#fcmp-3) | Encourage churn to thicken the set | ⚠️ as specified | `FCMP-and-launch-anonymity.md` §4 |
| [FCMP-4](#fcmp-4) | Automated protocol churning of dummies | ⛔ CANNOT BE BUILT | `FCMP-and-launch-anonymity.md` §7.2 |
| | **`Foundation-as-a-mechanism.md`** | | |
| [FND-1](#fnd-1) | The Foundation, as a mechanism | ❌ REMOVED | `Foundation-as-a-mechanism.md` |
| [EARTH-1](#earth-1) | Reclaiming a dormant city's mint above a 3-year floor | ❌ REMOVED | *(folded in — full record here)* |
| [FND-2](#fnd-2) | *(what survives the removal — reusable results)* | ✅ retained | `Foundation-as-a-mechanism.md` |
| [FND-3](#fnd-3) | Five Foundation sizing shapes | ⛔ ALL REJECTED | `Foundation-as-a-mechanism.md` §4 |
| [FND-4](#fnd-4) | Doubling `s` to 20% to fund the Foundation | ⛔ REJECTED · moot | `Foundation-as-a-mechanism.md` §5 |
| [FND-5](#fnd-5) | The Foundation pays demurrage, routed to Air | ❌ SUPERSEDED | `Foundation-as-a-mechanism.md` §6.1 |
| | **`amount-privacy-trilemma.md`** | | |
| [ATP-1](#atp-1) | Quantise the published demurrage amount to blunt targeting | ⛔ REJECTED | `amount-privacy-trilemma.md` §7 |
| [ATP-2](#atp-2) | Name a holder who can open the treasury aggregate | ⛔ REJECTED | `amount-privacy-trilemma.md` §4 |
| [ATP-3](#atp-3) | Stop publishing the city's total | ⛔ REJECTED by the founder | `amount-privacy-trilemma.md` §4 |
| | **`Block-size-constraints.md`** | | |
| [BSC-1](#bsc-1) | Compressed fixed-bit city index in `tx_extra` | ⛔ REJECTED | `Block-size-constraints.md` §7A |
| [BSC-2](#bsc-2) | Mandatory stealth-address demurrage output | ⛔ REJECTED | `Block-size-constraints.md` §7B |
| [BSC-3](#bsc-3) | Raise `ROSTER_MIN_POPULATION` to shrink the deposit | ⚠️ NOT A FIX | `Block-size-constraints.md` §7E |
| [BSC-4](#bsc-4) | Publish the destination city | ✅ **ADOPTED 2026-08-28** | `architecture.md` §4.3.1 · `Block-size-constraints.md` §7F |
| [BSC-5](#bsc-5) | Plaintext city tag on **every output** ("Version 1") | ⛔ REJECTED | `Block-size-constraints.md` §7G |
| [BSC-6](#bsc-6) | Two transaction classes — settlements grouped apart from payments | ⛔ REJECTED | `Block-size-constraints.md` §7H |

---

# `Block-size-constraints.md`

> ~~⬜ **THE BLOCK-SIZE PROBLEM IS NOT SOLVED.**~~ ✅ **SOLVED 2026-08-28 — option F
> adopted** (`architecture.md` §4.3.1). **These SIX are the closed options** —
> BSC-1…BSC-3 and BSC-5…BSC-6 — and **[BSC-4](#bsc-4) is the ADOPTED one**, kept here as
> the record of how it was priced.
>
> ⚠️ **Candidate D (window-batched settlement) is still deliberately NOT filed here.**
> It is **moot rather than rejected**: F removed the problem it solved, so **D.4a blocks
> nothing.** It is preserved as a construction at
> [`Block-size-constraints.md`](Block-size-constraints.md) §7D — reusable shape, and the
> fallback if F is ever reversed. **Still not a plan.**
>
> **Full reasoning for all six options is at `Block-size-constraints.md` §7. The
> entries here are the index.**

## ATP-1

### Quantise the published demurrage amount ⛔ REJECTED 2026-08-28

*Source: [`amount-privacy-trilemma.md`](amount-privacy-trilemma.md) §7.*

**Proposed** (founder): publish amounts exactly for small payers and quantise above a
threshold — *"be considerate for the poor."*

⚠️ **The fairness instinct is correct and worth keeping: a flat rounding quantum IS
regressive.** A holder of 1 AGC owes `0.005` and would pay `0.1` — **twenty times their
due.** ⛔ **But the privacy instinct is inverted: exactness IS the leak, so
exact-for-the-poor gives precision-leakage to the poor and privacy to the rich.**

⛔ **And the fair version — relative bands, so everyone's overpayment and revealed range
are the same ratio — dies on arithmetic:**

| Band | Overpayment | Against targeting |
|---|---:|---|
| 10% | ≤10% of demurrage (6% → 6.6%/yr) — affordable | ⛔ **useless.** *"Roughly 1,000 AGC" ranks exactly as well as "1,000 AGC"* |
| 3× | ⛔ up to 200% | coarse enough — ⛔ **and nobody pays 3× their demurrage** |

> 🔴 ***No band is both affordable and coarse enough.*** 📐 **Because targeting needs an
> order of magnitude, and demurrage is only 0.5% — so any tolerable rounding is far finer
> than the attacker's resolution.**

> ### ✅ PARTIALLY REVERSED 2026-08-28, hours later — **[J-15](deanonymization-review.md)**
>
> ⛔ **The reasoning above is correct and stands: quantisation cannot blunt TARGETING.**
> ⚠️ **But it was never tested against LINKING, and against linking it works.**
>
> **J-15: a passive holder's payments form a geometric sequence with ratio `0.995` — a
> fingerprint requiring one division and no cryptanalysis.** ✅ **Quantisation flattens
> the curve into a staircase that many holders share**, so the ratio test returns nothing
> and **the thread breaks.**
>
> 📐 ***Quantisation's value is against LINKING, not targeting. It was dismissed for
> failing at a job it was never good at, and never tested at the one it is.***
>
> ⚠️ **Its costs stand in full** — a flat quantum is regressive, and in a four-person town
> the four holders land in four different bands anyway. ⬜ **A band design is now WANTED
> and does not exist.**

⚠️ **Not re-raisable on** picking a different threshold or ladder. ⛔ **Only if the
attacker model changes** — ✅ **and on 2026-08-28 it did: see the reversal above.**

---

## ATP-2

### Name a holder who can open the treasury aggregate ⛔ REJECTED 2026-08-28

*Source: [`amount-privacy-trilemma.md`](amount-privacy-trilemma.md) §4.*

**The third leg of the trilemma**: a keyholder — or a threshold — that knows `Σr` and can
publish each city's total.

⛔ **Rejected on what it makes AGC, not on cost.** §5.1: *"The treasury lives strictly on
the blockchain. No person or server holds its key."* §14 forbids the administration layer.
⚠️ **15,000 per-city holders is [BSC-2](#bsc-2)'s J-3 kill verbatim.**

⚔️ **The Adversary's ruling, 2026-08-28:** ***a currency for places with hostile
governments does not ship with someone who can be made to talk.***

⚠️ **Softer variant also rejected:** a threshold opener limited to aggregates cannot
deanonymize — ⛔ **but it can lie about totals and it can be compelled.**

---

## ATP-3

### Stop publishing the city's total ⛔ REJECTED by the founder 2026-08-28

*Source: [`amount-privacy-trilemma.md`](amount-privacy-trilemma.md) §4.*

**The second leg**: keep amounts hidden and never publish a readable balance.

⛔ **The founder's rejection, and the reasoning is the mechanism's:** *"For a city we don't know
how much money is inside them. **All the Air mechanism and other things would not make
sense to the people. They don't know how much money they can fund with.**"*

📐 **He is describing a dependency nobody had written down: [Air](Air-as-a-mechanism.md)'s
drain fires above 5× trailing income, and a city cannot evaluate — or contest — a cap
against a balance nobody knows.** ⛔ **A hidden treasury does not merely lose transparency;
it makes an adopted mechanism unauditable by the people it acts on.**

⚠️ **A variant was raised and NOT ruled on** — *publish outflow only, keep inflow
committed* (outflow must be public regardless, so the sufficiency check forces it).
✅ **It keeps "what the city SPENT" and loses "what it RAISED."** ⛔ **It revives O-2 as
the sole remaining problem.** ⬜ **Left open, not adopted.**

---

## BSC-1

### Compressed fixed-bit city index in `tx_extra` ⛔ REJECTED 2026-08-22

*Source: [`Block-size-constraints.md`](Block-size-constraints.md) §7A.*

**Proposed:** map the ~15,000-city roster to an 8/16-bit integer and embed it in
`tx_extra`, instead of "string identifiers or heavy metadata," to cut transaction size.

⛔ **Saves zero bytes, and the premise is already satisfied.** `CityId` is already a
`u64` embedded as a scalar; the on-chain tag is a **32-byte Pedersen commitment whose
size is independent of the value committed**; the epoch tag is already a fixed-width
`uint32`. The 937 KB membership proof is `2·N·32` and the oblivious deposit is
`32·(n²+2n)` — **neither has any term in identifier width.**

📐 **The transferable law, and it kills the whole family:** *everything expensive here is
a proof **over the set**, never a record of the element — so the cost parameter is always
the roster cardinality, never the identifier's width.*

⚠️ **Stated honestly it is [BSC-4](#bsc-4)**: a plaintext index is the city in the clear,
which is the only reason it appears to save 3.3 million×. ✅ **And BSC-4 was ADOPTED on
2026-08-28** — so the *saving* the founder was reaching for here is real and has been taken.
⛔ **BSC-1 itself stays rejected and the law under it is untouched:** the saving never
came from the identifier's width, it came from **not proving anything over the set**.
`CityId` remains a `u64` and the declared index is still just an integer.

---

## BSC-2

### Mandatory stealth-address demurrage output ⛔ REJECTED 2026-08-22

*Source: [`Block-size-constraints.md`](Block-size-constraints.md) §7B.*

**Proposed:** make the demurrage peel-off a mandatory second output to the city's
**stealth address** — standard key derivation, no novel metadata, uniform layout — and
delete the city tag and O-1 entirely.

✅ **What survives, and it is worth keeping:** the *mandatory uniform transaction shape*
is correct and matches the standing ruling that one shape runs unconditionally with no
shortcut path. ⚠️ **And stealth-address treasury receipt is ALREADY the design**
(`architecture.md` §4.1, §4.3) — the proposal is to delete everything else and keep only
it.

⛔ **Three independent kills, any one sufficient:**

1. **The view-key trilemma `CRITICAL`.** A stealth output is detected with the
   recipient's **private view key**. *Public* → anyone buckets **every holder by city**,
   retroactively, at no cost. *Held* → that holder deanonymises **every user's city
   forever.** *Absent* → the treasury cannot know it was paid. 📐 *Receipt requires
   detection; detection requires a secret; a secret requires a holder.*
2. **A treasury UTXO can never refresh `CRITICAL`.** §3.2(3) mandates refresh; refresh
   needs the **spend** key; the treasury is keyless. Consensus must exempt them → must
   recognise them → **§5.4: *anything consensus must identify, an observer can
   identify.*** ⛔ **The [FCMP-4](#fcmp-4) kill verbatim.** 📐 It does not bite today
   because a treasury balance is consensus **state**, not a UTXO.
3. **15,000 genesis keypairs `CRITICAL`.** Whoever generates them owns every city
   treasury, and appointing 15,000 keyholders is the administration layer §14 forbids.

---

## BSC-3

### Raise `ROSTER_MIN_POPULATION` to shrink the deposit ⚠️ NOT A FIX

*Source: [`Block-size-constraints.md`](Block-size-constraints.md) §7E.*

`n` enters the oblivious deposit **quadratically**, so 40,000 → 100,000 (roster ~15,000
→ ~4,400) cuts it **~12×** — to **620 MB per transaction.** ⛔ **Still unshippable**, and
wrong twice over: the roster is genesis-frozen with the compiled dataset, and shrinking
it **removes cities from AGC's purpose to buy a constant factor against a quadratic.**
It sizes the sensitivity; it solves nothing.

---

## BSC-4

### Publish the destination city ✅ **ADOPTED 2026-08-28 (founder)**

> ⛔ **NOT A REJECTED IDEA ANY MORE. This entry is kept as the record of how it was
> priced, and of the six days it sat here unadopted.** Canonical statement of the
> decision: [`architecture.md`](architecture.md) **§4.3.1**.
>
> ⚠️ **And the pricing below is subtly WRONG in the way that kept it shelved** — it
> assumed publishing the destination means publishing the **per-output tag**, so it
> priced in *"link two Berlin outputs"* and, implicitly, the ring. **It does not.** The
> tag stays committed; only the **settlement declares** its destination; ~~**rings and
> amounts are untouched.**~~ ⚠️ **The "rings untouched" half is QUALIFIED by
> [D-8](deanonymization-review.md) — `MEDIUM`, accepted by the founder 2026-08-28.** *Amounts are untouched
> and that is not in dispute.* See §7F's correction table. ⛔ **And the `~2.2 KB` figure
> below is ALSO wrong** — never re-derived against the adopted design. **The computed
> figure is ~2.46 KB:** `Block-size-constraints.md` **§7F.1**. **Publishing the tag on every
> output is a different proposal — [BSC-5](#bsc-5) — and it was rejected.**

*Source: [`Block-size-constraints.md`](Block-size-constraints.md) §7F.*

Delete both proofs and let consensus route in the clear: **~2.2 KB per transaction,
essentially Monero parity.** Everything else in §7 becomes unnecessary.

⛔ **The price is `architecture.md` §4.2** (the chain must not distinguish Berlin from
Tokyo, nor link two Berlin outputs), **§4.3 and §5.3** — and
[`deanonymization-review.md`](deanonymization-review.md) rates **D-1 `HIGH`** for a far
weaker version of the same leak, an RPC query pattern. On-chain it is permanent,
universal, retroactive and unmitigable at the network layer.

📐 **Recorded as available rather than rejected, deliberately.** It is the honest
fallback, and its price is the clearest statement of what the whole cost buys:
***7.2 GB is not the price of privacy in general — it is the price of consensus being
able to COUNT money it cannot SEE.***

⛔ **The process lesson, and it is the expensive one:** ***a priced option filed in a
rejected-ideas appendix is not a decision offered to the owner.*** F sat here for six
days at 3,300,000× cheaper than the plan of record, and the room kept researching
candidate D instead of asking the founder whether the requirement was load-bearing. **When a
requirement turns out to cost millions×, surfacing it as a live choice is the job.**

---

## BSC-5

### Plaintext city tag on **every output** ("Version 1") ⛔ REJECTED 2026-08-28

*Source: [`Block-size-constraints.md`](Block-size-constraints.md) §7G.*

**Proposed** (founder, the same day he adopted [BSC-4](#bsc-4)): if the destination is
public anyway, drop the commitment on the per-output tag too and save the ring-binding
conjunct.

⛔ **It collapses every ring signature on the chain.** Ring decoys are selected by **age
distribution, never by city**. Publish the tag on every output and an observer reads the
sixteen tags in a ring and keeps the one matching the declared destination. Expected
matching decoys ≈ `15 × p` where `p` is the city's share of outputs `[COMPUTED]`:
**≈1.15 of 16 for a very large city, 1.00 for a town at `ROSTER_MIN_POPULATION`.**

⛔ **The damage falls on people who did not choose it.** Ring decoys are *other people's*
outputs. Marking one known-spent kills it as a decoy everywhere it appears — **Monero's
historical traceability cascade, reintroduced structurally rather than statistically.**

📐 **The line that decided it, and the shape to reuse:** ***BSC-5's entire benefit over
BSC-4 is roughly 200 bytes.*** *Price the alternative before accepting the loss — this
was not a trade-off, it was a bad deal on its own terms.*

---

## BSC-6

### Two transaction classes — settlements grouped apart from payments ⛔ REJECTED 2026-08-28

*Source: [`Block-size-constraints.md`](Block-size-constraints.md) §7H.*

**Proposed** (founder): isolate the leak — all demurrage settlements in one group carrying
the public tag, all real payments in a fully private group.

⛔ **Three independent kills:**

1. **It reverses the founder's own standing ruling, F-6** — *one shape unconditionally, never
   ship a shortcut path* — which he established while killing [BSC-2](#bsc-2).
2. **The classes cannot hold, because they are the same coins at different times.**
   Every payment output **must be refreshed by a settlement once per epoch** (§3.2(3)).
   **The private class drains into the public one on a monthly timer nobody can switch
   off.**
3. **It inverts the protection.** Settlements are mandatory and monthly for every
   output; commerce is occasional. ***Settlements are the crowd.*** Split them off and
   real payments hide in the small half.

✅ **What it surfaced — the reason the proposal earned its keep:** ⛔ **the two classes
already leak today, by output count.** A payment carries **three** outputs; a refresh
carries **two**. No cryptography required, present in the design, unnoticed until this
proposal was examined. **Fix adopted the same day: always emit three outputs, dummy
recipient on a refresh** (`architecture.md` §4.3.3).

📐 *A rejected proposal that exposes a live defect has paid for itself.*

---

# `architecture.md`

## ARCH-1

### Growth bonus — mint 5% of an inflow record ❌ REMOVED 2026-08-10

*Source: [`architecture.md`](architecture.md) §5.7. Removed before
implementation.*

**What it was.** When a city's demurrage inflow in an epoch exceeded its highest
ever, 5% of the excess was minted into its treasury (`bar ← D + bonus`, so a
level was never paid for twice).

#### Why it was removed — it is unfair to small cities

It rewards **absolute** growth, not relative growth:

| City | Inflow doubles | Bonus |
|---|---|---|
| small | 10 → 20 AGC/epoch | **0.5 AGC** |
| large | 10,000 → 20,000 AGC/epoch | **500 AGC** |

Identical effort, identical relative achievement, **1,000× the reward**. And a
city that stays small never exceeds its own peak, so it earns once and then
nothing — while a large city that keeps growing keeps collecting.

#### And it yielded very little regardless

Simulated (`reference/demurrage-sim/scripts/growth_bonus_yield.py`), minting by
the time a city reached 1,000,000 AGC cumulative demurrage inflow:

| Growth path | Minted | % of cumulative |
|---|---|---|
| flat 5,000/epoch, 16.7 yr | 250 | 0.025% |
| linear +500/epoch, 5.2 yr | 1,501 | 0.150% |
| exponential +30%/epoch, 2.6 yr | 12,615 | 1.261% |
| *all 1M in one epoch (ceiling)* | *50,000* | *5.00%* |

**The governing property, worth keeping even though the mechanism is gone:** the
bars telescope, so **total minted ≈ 5% of the PEAK epoch inflow — never of
cumulative inflow**. The `5%` was a rate applied to a *rate*, which is why
realised yield spanned 0.025%–5% depending entirely on path.

That also made it reward **concentration**: a city whose members bulk-settled in
one epoch earned 50× a city settling steadily, for identical demurrage.

#### What it led to

The fairness objection produced [ARCH-2](#arch-2)'s cumulative milestones —
size-neutral where this was not — which were then **also removed**. Neither
survived. The reusable lesson is in [ARCH-2](#arch-2): reward the *total*, not
the *rate*, because cumulative signals are monotonic and rate signals are not.

## ARCH-2

### Cumulative milestones — mint at powers of ten ❌ REMOVED 2026-08-10

*Source: [`architecture.md`](architecture.md) §5.8. Removed before
implementation, as [ARCH-1](#arch-1) was.*

**What it was.** When a city's *cumulative* demurrage inflow crossed a
power-of-ten milestone (1,000,000 / 10,000,000 / 100,000,000), 5% of that
milestone was minted into its treasury, vesting two years later. It replaced
[ARCH-1](#arch-1)'s growth bonus and fixed that mechanism's core defect — it was
**size-neutral and path-independent**, verified by simulation: the same 5,550,000
for every city reaching 100,000,000 cumulative, whether that took 0.2 years or
166.

**What it carried.** By the end it required per-city vesting state, a recorded
crossing height per milestone, a split of the balance into vested and unvested,
`u128` counters, and four tuned parameters (rate, ladder, cap, vesting period) —
for a **lifetime maximum of 5,550,000 AGC per city**.

#### The analysis is retained, because it outlives the mechanism

`reference/demurrage-sim/scripts/milestone_yield.py` and `growth_bonus_yield.py`
are kept. Three results from them are worth carrying into any future subsidy
design:

**1. Reward the total, not the rate.** [ARCH-1](#arch-1) paid on a per-epoch
delta, so its yield ranged 0.025%–5% of cumulative purely by growth path, and it
paid a large city 1,000× more for identical *relative* growth. This mechanism
paid on a cumulative total, so it was identical across every path tested.
**Cumulative signals are monotonic; rate signals are not, and everything gameable
followed from that difference.**

**2. Supply impact is a rate, not a total.** The alarming figure — 15,000 cities
× 5,550,000 = 83B against an 18.4B supply — is a lifetime total over 800+ years
and means nothing on its own. The bound that matters:

```
demurrage flows at              5.84%  of supply per year
a milestone-style mint takes    5.55%  of that at most
→ ceiling                       0.324% of supply per year
```

That is **a third of the tail emission AGC already inherits** (0.857%/yr), and
unlike tail emission it terminates. Any future subsidy should be measured this
way.

**3. A mint bounded by the flow it rewards cannot run away.** A city cannot mint
what nobody paid in demurrage. That is why milestones survived scrutiny that the
matching mint (unbounded, user-triggered) and the genesis endowment (40 billion
at launch) did not — see [ARCH-5](#arch-5).

#### What this left

> `u128` cumulative counters (`architecture.md` §5.5, §14) are **still required**.
> The reason is no longer the milestone ladder resetting; it is simply that the
> published inflow and outflow counters are unbounded flows, and a wrapped
> counter makes the public balance meaningless.

## ARCH-3

### Consensus-enforced city-change floor ⛔ REJECTED

*Source: [`architecture.md`](architecture.md) §6.1. The 6-month floor itself
stands — as **wallet policy**. Only the consensus-enforced version is dead.*

There is an attractive-looking construction, and it fails for a reason worth
writing down.

`city-tag/src/equality.rs` already provides `prove_same_city(c1, r1, c2, r2)`.
C-1 killed it as a *routing* primitive because the treasury's blinding `r2` had
no valid holder — but here both tags are the wallet's own, so it **does** know
both blindings. So consensus could seemingly require: *the output's city tag must
prove same-city with the input's tag.*

**It fails immediately on ordinary payments.** Paying someone in another city
legitimately produces an output tagged to *their* city, so the equality check
would reject every cross-city payment in the system. And consensus cannot carve
out an exception, because **it cannot distinguish a payment from a self-send** —
stealth addresses exist precisely to make those indistinguishable
(`architecture.md` §1.2, §3.2(3)). A rule that must tell them apart is asking the
chain to see through its own privacy.

> **The general form, which applies to the whole family:** **any consensus rule
> about how a wallet's *own* city tag evolves requires linking that wallet's
> outputs over time, which is the linkage the design exists to prevent.**

## ARCH-4

### Five payout-key custody variants ⛔ REJECTED

*Source: [`architecture.md`](architecture.md) §7.3, on the way to blind
credentials over pre-registered commitments.*

| Variant | Why rejected |
|---|---|
| **Hand `Q` to Aggora** (old Version B) | the platform learns the on-chain destination; protection is policy, not architecture |
| **Platform generates the keypair and sends the private key to the user** | the platform would know the private key and could spend every payout; and it makes storing the pseudonym↔key association *mandatory* rather than transient |
| **Submit the private key on-chain to prove ownership** | a blockchain is a public broadcast medium — a published private key is spendable by anyone. Ownership is proved by *signing*, never by revealing |
| **Consensus queries the platform to confirm entitlement** | nodes validate deterministically and offline; an external call would fork consensus and re-creates the `architecture.md` §7.2 oracle problem. The chain can only verify signed data submitted to it |
| **Register the commitment *at allotment*** | an on-chain registration coinciding with a publicly-visible allotment re-creates the timing link it was meant to remove. Pre-registration during ordinary traffic avoids it entirely |

> **Reused elsewhere.** The first row's verdict — *"protection is operator
> policy, not architecture"* — is the category test [ARCH-3](#arch-3) and
> `architecture.md` §6.1 both appeal to.

## ARCH-5

### Four subsidy shapes that must count people ⛔ REJECTED

*Source: [`architecture.md`](architecture.md) §10.3, on the way to the bootstrap
subsidy. ⚠️ The subsidy those alternatives lost to — `s` — was itself
**removed from AGC on 2026-08-21**. These four remain rejected on their own
merits, independent of that removal.*

| Proposal | Why it failed |
|---|---|
| **Match a new user's deposit** | the chain cannot see balances (`architecture.md` §2.1) or detect a "new wallet" — stealth addresses give a wallet no on-chain identity, and wallets are free |
| **Genesis endowment per city** (e.g. 1M × 15,000) | 15 billion pre-allocated, comparable to the entire mined supply; a premine that breaks G9, hollows out demurrage as the treasury's funding story, and inverts `architecture.md` §7.7's honeypot arithmetic |
| **Mint on membership count** | requires an attestation reaching consensus, signed by people who profit from inflating it. Gates can be enforced by *withholding*; mints need a *positive input* |
| **Mint on depositor count / buckets** | counts outputs, not people — and output count is inflatable for the price of transaction fees |

> **The heuristic these share, and it is the most reused result in this file.**
> Every mechanism keyed on something the chain **already publishes** worked;
> every mechanism needing the chain to learn something about **people** failed.
> AGC has no identity layer by design (`architecture.md` §14), so "how many
> users" is not a quantity consensus can ever obtain honestly. **Apply this test
> before designing the next subsidy.**

## ARCH-6

### Percentage-of-supply emission after year 13 ⚠️ NOT ADOPTED · 🔓 open under G3

*Source: [`architecture.md`](architecture.md) §10.6. Analysed 2026-08-12, not
adopted. **This is a recommendation with its numbers, not a closed door.***

**The proposal.** After year 13, replace the fixed 315,360,000 AGC/yr (tail +
`X`) with a **fixed 1.50% of current supply per year**, split equally between
miners and cities as today. Motivation: dilute coins that are hoarded or lost
behind dead keys (`architecture.md` §10.5, and the *"Musk mines early and burns
the keys"* case).

#### Year 13 is exactly the right switch point

The current regime's rate passes through 1.50% between years 13 and 14, so the
handover is seamless — no step, no discontinuity:

| Year | New supply as % of cumulative, current regime |
|---|---|
| 12 | 1.53% |
| **13** | **1.51%** |
| 14 | 1.48% |

#### The mechanism works — the dilution is real

Locked coins are a fixed pile; what matters is how fast live supply grows around
them. A fixed *amount* grows supply linearly, so the dead share shrinks linearly
and **each halving takes longer than the last**. A fixed *percentage* grows
supply geometrically, so the dead share halves on a **constant 46.6-year period,
forever**.

| Dead pile of 7.2B as a share of supply | Current | Fixed 1.5% |
|---|---|---|
| Year 20 | 31.1% | 31.0% |
| Year 50 | 22.1% | 19.8% |
| Year 100 | 14.9% | **9.4%** |
| Year 200 | 9.0% | **2.1%** |

#### ⚠️ But the hoarding argument — the original motivation — is the weak one

Read the first two rows. **At year 20 the two regimes are indistinguishable
(31.1% vs 31.0%), and at year 50 they are close (22.1% vs 19.8%).** The advantage
only becomes decisive after year 100. This is a multi-generational correction,
not a remedy for a loss event.

It is also only half-efficient for the stated purpose: **half of the 1.5% goes to
miners**, so as compensation to *cities* for demurrage lost to dead coins,
raising `X` directly would be twice as targeted.

#### The strong argument is a different one — scale invariance

Demurrage is a **percentage** (5.838%/yr, `architecture.md` §3.1). `X` is a fixed
**amount**. So under the current design the two drift apart permanently, and the
minted floor thins forever:

| Mint as % of what cities receive | Current | Fixed 1.5% |
|---|---|---|
| Year 13 | 13.6% | 13.6% |
| Year 50 | 9.5% | 13.9% |
| Year 100 | 6.9% | 14.2% |
| Year 200 | **4.6%** | **14.4%** |

`architecture.md` §10.4 treats `X`'s fading share as a *feature*, and that
reasoning is sound as far as runaway supply goes. But `X` is also **the only city
income immune to hoarding, dormancy, lost keys and a collapsed local economy** —
so letting it decay means the shock absorber thins precisely as the risks it
absorbs accumulate. A percentage holds the mix constant. The same argument
applies to miners: a fixed tail means the security budget shrinks relative to the
value it secures.

#### Costs

- **It compounds — and `architecture.md` §10.4 rejected percentage mints for
  exactly this.** Supply reaches **76.5B at year 100** and **339B at year 200**,
  against 48.4B and 79.9B today. At 1.5% that is not alarming in itself, but the
  *shape* changes from bounded-linear to unbounded-geometric, permanently.
- **It needs a number the node does not have.** Minting a share of supply
  requires the true supply; `already_generated_coins` is capped at `MONEY_SUPPLY`
  and stops tracking reality in year 18 (year 10 counting `X` —
  `architecture.md` §15.1; was year 11 / year 6 at factor 20, pushed out by
  §10.5's 2026-08-20 decision, own derivation). This requires the `u128`
  observability counter **and** a re-derived underflow guard, never merely
  deleting the cap (`architecture.md` §15.4).
- **It replaces Monero's audited emission law** with a new rule, on the consensus
  path.

#### Why it is not adopted — the reason is about optionality, not arithmetic

**A fixed percentage is a permanent commitment made now, by people who do not yet
know how AGC turns out. A fixed amount is a parameter a future hard fork can
raise, by people who will have decades of data.** If `X` proves too thin in 2060,
that is visible and fixable then; if 1.5% proves wrong, it is welded in.

> **The honest counter, recorded because it may be decisive and is not an
> arithmetic question:** this assumes a future community *can* agree to raise
> `X`. If governance ossification is judged likelier than mis-parameterisation,
> locking the rule in now is the safer bet. That is a governance judgement, and
> it is the one thing that would change this recommendation.

#### What would change the decision

1. **Evidence that `X` is already too thin** relative to demurrage in early
   operation.
2. **A decision to adopt percentage-emission for miners** on security grounds,
   which would make the city side follow for consistency.
3. ⚠️ **Not** a recurrence of the hoarding concern — the tables above show a
   percentage rule does not address it on any timescale a decision-maker will
   see.

> **Sizing note if it is ever revisited:** 1.50% was chosen to match the natural
> rate at the handover, not derived from a target. Any adopted value should be
> sized against the demurrage sink (5.838%/yr) rather than against continuity,
> per [ARCH-2](#arch-2)'s retained lesson — *measure supply impact as an annual
> rate, never a lifetime total.*

> ⚠️ **Model caveats.** Annual time steps, uniform cities, no price, and the two
> behavioural parameters — key-loss rate and treasury spend rate — are
> **uncalibrated guesses**. The supply trajectories are exact arithmetic; the
> dead-share figures depend on an assumed 0.2%/yr loss rate and should be read as
> illustrative. **A separate finding from the same model matters more than this
> decision:** the treasury spend rate moves treasuries' share of supply by ~48
> points where the emission regime moves it by ~1 — see
> [`city-treasury.md`](city-treasury.md) §6.5.

#### Reaffirmed, independently, 2026-08-20

The founder separately proposed pinning `X` alone (not tail+`X` combined) to a fixed
share of total supply — 0.50%, then 0.33%, both switching from the current
fixed-amount rule at year 50 — and, after seeing the compounding trajectories
(own derivation: 0.50% reaches 7.16 trillion supply by year 1000 against 331
billion under the fixed rule; 0.33% reaches 1.76 trillion, having first dipped
*below* the fixed-rule baseline for its first ~150 years), **rejected the whole
category on principle, not on the specific rate:** unbounded compounding was
judged incompatible with the design's values, independent of the arithmetic. This
is the same conclusion the 2026-08-12 analysis reached through the arithmetic
alone (bounded-linear vs. unbounded-geometric growth) — two different routes to
one answer. Recorded so the 0.50%/0.33%-from-year-50 variants specifically aren't
re-derived from scratch later.

## ARCH-7

### Bootstrap subsidy `s` — a share of every block reward, redirected to cities ❌ REMOVED FROM AGC, 2026-08-21

*Source: [`architecture.md`](architecture.md) §10.3 `[G3 — CLOSED]`. **The founder,
2026-08-21: "Remove `s` completely."** No share of the block reward is redirected
to cities, in any year. `X` (§10.4) is now the only protocol flow to city
treasuries, and it costs miners nothing because it is minted alongside the block
reward rather than carved out of it.*

> ⛔ **UPDATED 2026-08-22 — most of what survived `s` has now ALSO been removed.**
> `SUBSIDY_MIN_INFLOW`, `SUBSIDY_CAP` and the eligibility rules are **gone**, and the
> dilution attack with them: Earth mints to every roster city unconditionally, so `N`
> is fixed and cannot be inflated ([`Earth-as-a-mechanism.md`](Earth-as-a-mechanism.md)
> §2). **What still survives from this entry:** the "not geographic" rule, `k_in`,
> and the release quorum. ⛔ *(`Purpose.md` §4.1's outflow gate and
> [the removed **Earth reclaim**](rejected-ideas.md#earth-1)'s reclaim both existed briefly on 2026-08-22 and
> were both removed — see [EARTH-1](#earth-1).)*
>
> ~~⚠️ **What survives `s` and is NOT in this entry:** `SUBSIDY_MIN_INFLOW` and
> `SUBSIDY_CAP`, the eligibility rules, the dilution attack and its three
> defences, and the "not geographic" rule. **`X` uses all of them**, so they stay
> live in `architecture.md` §10.3. Only the redirect mechanism itself is dead.~~
> (Their names say "subsidy" and will mislead every future reader; **renaming them
> is owed.**)

#### What it was

**Problem.** §7.7's incentive is *"your city's pot is locked and growing — reach
quorum and it unlocks."* Sound in principle, invisible in practice at the start:

```
new city: 5 members holding 10,000 AGC between them
demurrage 0.5%/month  →  50 AGC per month
after three months     →  ~150 AGC in the pot
```

Nobody joins for 150 AGC. The incentive is real but unfunded exactly where it is
needed.

**Mechanism.** A fixed share of every block reward is redirected to a subsidy pool,
split among qualifying city treasuries:

```
block reward R
   ├─ (1 − s) × R  →  the miner
   └─      s × R   →  subsidy pool → split among qualifying cities
```

Funded from **emission, never genesis** — so it was not a premine and G9 survived.

#### Why it was removed — the reasoning, so this is not re-proposed

**`s` was the only flow that reduced miner reward**, and it took most in years 1–5,
**exactly when miners are scarcest and the chain is most vulnerable to a
rented-hashrate 51% reorg (`architecture.md` §10.2).** It took from the guards
during the only period the warehouse was genuinely easy to rob.

The deciding frame: **is emission a wage or is it ownership?** If AGC wants to say
*"miners keep 100% of what they mine"* as a **promise with nothing to explain**,
then `s` cannot exist. The founder chose the clean sentence. `roadmap.md` G3 had already
flagged exactly this: *"if 'miners keep 100%' is an invariant, `s` goes."*

⚠️ **A related objection was examined and REJECTED as double-counting:** that
miners are hit twice, once by `s` and once by demurrage. **Demurrage is not a
second hit on miners.** It charges *holding*, not *earning*, and miners — who must
sell continuously to pay for electricity — are the group least exposed to it. It
also *generates* miner income, because demurrage forces circulation and every
transaction pays a fee to a miner. **One genuine grievance, not two, and `s` was
it.** *(What miners do lose is the mine-and-hold strategy every other chain allows.
That is real, deliberate, and applied to every holder equally — not a
miner-specific cut.)*

#### What it cost, recorded honestly rather than minimised

Cities lose **72% of year-one funding**, 67% in year two, 61% in year three, 21% by
year ten, 9% after year 15 (`s` was ending anyway). What a city drew while both ran,
at `s` = 10% and 1,000 qualifying cities:

| Year | `s` | `X` | Total | Per city |
|---|---|---|---|---|
| 1 | 408,939,198 | 157,680,000 | **566,619,198** | **566,619** |
| 3 | 247,723,951 | 157,680,000 | 405,403,951 | 405,404 |
| 5 | 150,064,254 | 157,680,000 | 307,744,254 | 307,744 |
| 9 | 55,067,552 | 157,680,000 | 212,747,552 | 212,748 |
| **15+** | **0** | 157,680,000 | 157,680,000 | **157,680** |

*(Factor 21, 2026-08-20 — own derivation. Under the earlier factor-20 default a
founding city's total collapsed from **884,902** to 157,680 by year 9; at factor 21
it falls more gently and over a longer span, still 212,748 at year 9 — more than a
third of year one — before finishing its taper by year 15.)* **Per city in year one:
566,619 → 157,680 AGC.** [`Air-as-a-mechanism.md`](Air-as-a-mechanism.md) §4 re-derives
its own timing against both figures and finds it unmoved. The entire cost falls in the first
five years — precisely when a new city has least demurrage income of its own.
**That is the accepted trade, not an overlooked consequence.**

#### ⚠️ Where it departed from the fair-launch model — now moot, kept as the record

| | Monero | AGC with `s` |
|---|---|---|
| Premine | none | **none** ✓ |
| ICO / token sale | none | **none** ✓ |
| Founder's reward / dev tax | none | **none** ✓ |
| **Emission to miners** | **100%** | **(1 − `s`)** — the rest funded city treasuries |

All three of **G9**'s commitments held, and no individual or team was enriched.
**But it was not "100% mined", and someone reading "fair launch" as meaning that
would feel misled** — which is why G9 had to disclose it up front. ✅ **With `s`
removed this departure is gone entirely:** "miners keep 100% of what they mine" is
now true with no exception, and there is no early redirect to explain.

#### 📐 The front-loaded-curve lesson — still live, and it applies to anything sized against emission

At `EMISSION_SPEED_FACTOR_PER_MINUTE = 21` (§10.5, 2026-08-20) at 120s blocks,
each block pays `(MONEY_SUPPLY − generated) >> 20` until it reaches the 0.6 floor:

| Year | Reward/block | Emitted that year | Total supply | `s` = 10% would yield | per city (1,000 cities) |
|---|---|---|---|---|---|
| 1 | 13,692.25 | **4,089,391,979** | 4.09B | **408,939,198** | **408,939 AGC** |
| 2 | 10,656.87 | 3,182,829,461 | 7.27B | 318,282,946 | 318,283 |
| 3 | 8,294.38 | 2,477,239,509 | 9.75B | 247,723,951 | 247,724 |
| 5 | 5,024.51 | 1,500,642,544 | 13.18B | 150,064,254 | 150,064 |
| 9 | 1,843.79 | 550,675,518 | 16.51B | 55,067,552 | 55,068 |
| **15** | 600.00 | — | 18.06B | *tail begins* | — |
| 20+ | 600 | 157,680,000 | growing | 15,768,000 | **15,768** |

*(Updated 2026-08-20 for the factor-21 decision — own derivation, cross-checked
against §10.5's published table.)* Genesis reward is **17,592.18 AGC/block**.
**22.2% of all AGC is minted in year one**, and the main curve is exhausted in
about fifteen years.

> ⚠️ **The transferable warning, and it corrected a real error.** An earlier sizing
> analysis used tail emission throughout. 10% of *tail* emission is 15,768,000/yr;
> 10% of *year-one* emission is 408,939,198/yr — **26× larger** (was 46× at factor
> 20 — front-loading is real either way, just less extreme). **Any figure computed
> against the 600/block tail is wrong for the first 14 years**, which is the span
> a bootstrap mechanism is meant to matter in. Size against year-one emission.

> ⚠️ **And the security trade it inverted.** Redirecting 10% would have cost miners
> **408,939,198 AGC in year one** — real money at the moment the chain is youngest
> and hashrate thinnest, which §10.2 identifies as precisely when a rented-hashrate
> 51% reorg is most plausible. Less than factor 20's **727,222,411**, which is
> exactly the softening §10.5 recorded — but still **the largest cost at the weakest
> moment**, and it interacted directly with how long §10.2's checkpointing must stay
> in place (a 14-year window, not 8). This is
> the argument that ultimately killed `s`, and it applies to any future proposal
> that funds anything out of early emission.

#### Two shape decisions, kept because they were right

- **`s` ended when main emission ended (~year 15).** A permanent `s` would only
  thin the security budget forever for a shrinking benefit — 10% of the security
  budget in perpetuity, to deliver less than a tenth of what `X` already provides:

  | Year | `s` if permanent | Miners lose | `X`, for comparison |
  |---|---|---|---|
  | 5 | 150,064,254 | 10% | 157,680,000 |
  | 9 | 55,067,552 | 10% | 157,680,000 |
  | 15 | 15,768,000 | 10% | 157,680,000 |
  | 100 | 15,768,000 | 10% | 157,680,000 |

  *(Factor 21, 2026-08-20 — own derivation. Year 100 is unchanged from factor 20:
  the tail floor, and 10% of it, do not move with that decision.)* After year 15 a
  permanent `s` would have thinned the mining reward §10.2 depends on to retire
  checkpointing. Because emission is
  front-loaded into exactly the window a bootstrap is for, **a constant rate
  delivers a large subsidy in years 1–5 and tapers to nothing by itself**, with no
  explicit schedule to design or get wrong. That argued for a *fixed* `s` rather
  than a decaying one.
- **A fixed pool, not a fixed rate per city.** Dividing `s × block reward` bounds
  the total redirect regardless of how many cities qualify, instead of scaling with
  a number nobody controls. **It is also what made dilution a griefing attack
  rather than an inflation one** — the property that survives into `X`.

## ARCH-8

### A parallel chain recording `(wallet id, demurrage paid)` ⛔ REJECTED

*Source: [`architecture.md`](architecture.md) §3.4.1, "Worked example 2".*

**Proposed:** whenever a wallet settles demurrage, relay the event to a second
chain that records how much flowed and from which wallet — auditability without
touching AGC's own consensus.

**The blocker is not the second chain. It is the phrase "wallet id."**

**There is no wallet identifier in AGC, and inventing one *is* the
deanonymization.** Every output goes to a fresh one-time stealth address; nothing
links a wallet's transactions to one another, and that absence is what everything
else rests on. Recording *"wallet W paid X"* requires creating `W` and attaching it
— and from that instant every transaction carrying `W` is linkable to every other.
The second ledger is incidental; **the identifier is the whole cost.**

**And demurrage is a direct readout of wealth, not merely a correlate.**
`accrued = V × (1 − 0.995^m)` with `m` public from the epoch tag, so:

```
one month's payment  →  accrued = 0.005 × V   →   V = 200 × accrued
```

Publishing a wallet's demurrage publishes its **exact holdings** — solve for `V`.
That is [`deanonymization-review.md`](deanonymization-review.md) D-2(b) promoted
from statistical inference to arithmetic. It is also effectively **retroactive**:
`architecture.md` §3.2(3)'s refresh touches every output within about one epoch, so
within a month a wallet's entire balance has passed through a tagged transaction.

**The dichotomy that closes it:**

| If the records are… | Then… |
|---|---|
| **Readable** by anyone | a complete deanonymization ledger — linkability *plus* exact wealth |
| **Not readable** (commitments only) | nobody can verify them, so it is §3.4's local ledger with an entire extra blockchain attached |
| **Readable by a permitted few** (e.g. a tax authority) | the identity-and-surveillance layer §14 forbids — and §0's exposure inverts, a seizure yielding *"a list of real people using a privacy coin"* **with their balances** |

There is no fourth option: **verifiability and privacy are the same quantity
negated here**, which is the lesson `architecture.md` §5.4 and
[`city-treasury.md`](city-treasury.md) §4.2.1 already record.

~~**It would also discard R5's most expensive component.** §4.3 requires that an
observer cannot tell a transaction *is* a demurrage payment, nor which city it
credits. **O-1** (`treasury/oblivious.rs`) exists solely for the second half, at
`O(n²)` cost. A side chain announcing demurrage events publishes precisely what O-1
spends that machinery hiding.~~

> ⛔ **THIS ARGUMENT IS DEAD as of 2026-08-28** — §4.3's two requirements were withdrawn
> and O-1 removed (`architecture.md` §4.3.1). **AGC now publishes the destination city
> itself**, so "a side chain announcing demurrage events" no longer discards anything.
>
> ✅ **The rejection stands on its other three legs, all untouched:** the
> readable/unreadable/permitted-few trilemma above, the **opt-in inversion**, and the
> **`k_in` break**. ⚠️ **And the first leg is now the load-bearing one** — a side chain
> would still publish **amounts and linkability**, which AGC keeps hidden. *The
> destination went public; the ledger did not.*

**Opt-in does not rescue it.**
[`deanonymization-review.md`](deanonymization-review.md) D-1/D-3: *"an opt-in
privacy path protects its users less, by making its use the signal"* — inverted
here, an opt-in *disclosure* path makes non-participants conspicuous. And it breaks
`k_in`: once some users publish, their figures subtract from §5.5's published city
total and isolate the rest.

> ⚠️ **A chain is the worst available place for this data.** A mistake in a
> database can be deleted. A mistake on a blockchain is permanent, replicated,
> unerasable, and applies retroactively to everyone already recorded.

## ARCH-9

### Have consensus verify the demurrage ledger ⛔ CANNOT BE BUILT

*Source: [`architecture.md`](architecture.md) §3.4. This is the standing repair
proposed whenever someone notices the local ledger is forgeable — and it is the
**third** member of the family [ARCH-8](#arch-8) and [CT-2](#ct-2) belong to.*

**Two independent blockers, and a third that is easy to miss:**

1. **Verification requires linking your outputs to one another.** Proving a
   *complete* demurrage history means proving you owned a particular set of
   outputs. Stealth addresses exist precisely to prevent that, and even a
   zero-knowledge form asserts those outputs share an owner —
   [`deanonymization-review.md`](deanonymization-review.md) D-6's clustering
   problem, applied retroactively to a user's entire history.
2. **Anything consensus validates in the clear is thereby public**
   (`architecture.md` §5.4, [`city-treasury.md`](city-treasury.md) §4.2.1). A
   chain-verified per-wallet total is `holdings × time` — a permanent, *exact*
   wealth disclosure, which is D-2(b)'s "volume → wealth" fingerprint promoted from
   inference to fact.
3. **It would defeat `k_in`.** §5.5 gates city publication so a window's delta is
   never one person's spend; verifiable individual contributions would let an
   observer subtract known ones from a small city's total and isolate the
   remainder.

> **Aggora cannot attest it either** — **N-1** forbids the platform ever learning
> which on-chain outputs belong to whom
> ([`Social_layer_Aggora_Requirements.md`](Social_layer_Aggora_Requirements.md)).

> 📐 **The general test, which lives in `architecture.md` §3.4.2 because it is live
> design rather than a rejection.** Three variants of this idea appeared in quick
> succession — the ledger as proof ([CT-2](#ct-2)), a pension keyed on it
> ([CT-2](#ct-2)), and a side chain recording it ([ARCH-8](#arch-8)):
>
> **Does the proposal require a persistent identifier for a wallet, or a third
> party to verify a per-wallet quantity? If either, it has already lost —
> regardless of where the data is stored or how it is encoded.**

## ARCH-10

### Version B — the wallet hands `Q` to Aggora ❌ REMOVED

*Source: [`architecture.md`](architecture.md) §7.3, "Why the previous design was
replaced". Replaced by blind credentials over pre-registered commitments. Same
verdict as [ARCH-4](#arch-4)'s first row, recorded here in full.*

Version B had @nightowl's wallet generate `Q` and **hand it to Aggora** over an
authenticated session, protected by a rule: *"Q must never be associated with
@nightowl anywhere Aggora can see/store — hand Q over transiently; never store
it."*

`Q` is the on-chain output key. So the platform received, from an authenticated
pseudonym, **the exact chain identifier of that pseudonym's money**, and §1.2's
core claim — *"Aggora never learns which wallet belongs to which pseudonym"* — was
enforced by **operator policy, not architecture**. A compromised, subpoenaed or
hostile platform (the adversary §9.3 explicitly contemplates) logs the pair,
retroactively and undetectably, for every payout ever made.

> **Open-sourcing the platform does not fix it:** published code can be audited,
> executed code cannot, and running many instances **multiplies** the number of
> operators positioned to log rather than reducing it. This is the reasoning
> `architecture.md` §6.1 and §8.3 both cite as a category test.

## ARCH-11

### *Claim:* plain one-time keys are enough for payout privacy ❌ RETRACTED

*Source: [`architecture.md`](architecture.md) §7.4.*

The original §7.4 argued that plain keypairs sufficed because *"privacy comes from
the recipient address being a one-time key never linked to the pseudonym."*

**That reasoning addressed chain observers, for whom it is correct** — `Q` is fresh
and matches nothing public. **It did not address the platform**, which receives `Q`
directly from an authenticated pseudonym and for whom "never linked" is a promise
rather than a property.

The original text left an escape clause — *"if at some point Aggora must store a
durable mapping of recipient→amount that touches the chain, revisit blind-signature
credentials."* **That condition is now met:** §7.6.1's verifier
conflict-of-interest rule requires the platform to hold live per-pseudonym payout
state. The clause has been exercised, and §7.3 is the result.

## ARCH-12

### Allocate `X` by cumulative-inflow milestone band ⛔ REJECTED — 2026-08-11

*Source: [`architecture.md`](architecture.md) §10.4, "Distribution". Superseded by
**equal division**, which is now [`Purpose.md`](Purpose.md) §0's founding
principle.*

**What it was.** Cities bucketed by cumulative demurrage drawn, each band taking a
fraction of `X`. Banding was chosen to **compress the large-to-small range** against
a strictly proportional split, which gives new cities nothing.

**Why it was dropped.** It **ranks cities by throughput — the one thing
[`Purpose.md`](Purpose.md) §0 refuses.** Equal division also **removes the G19
dependency** along with its band-boundary cliffs.

> ⚠️ **Accepted cost of the replacement, and it is real:** equal division
> **sharpens the dilution attack**. Under banding a junk city landed in the lowest
> band and drew a small fraction; under equal division it draws **a full share,
> identical to a thriving city** — so the worst case in §10.3's dilution table stops
> being a worst case and becomes the ordinary case. ⛔ *(**Moot 2026-08-22** —
> `SUBSIDY_MIN_INFLOW` was removed and the dilution attack dissolved with it; `k_in`
> and the below-quorum lock do still apply.)* ~~**`SUBSIDY_MIN_INFLOW` therefore
> becomes the primary defence and must be sized against a full share, not a
> fractional one.**~~ Recent-period eligibility, `k_in`, and the below-quorum lock all
> still apply.

> 📐 **Note this is the second mechanism killed for ranking cities**, after
> [ARCH-1](#arch-1)'s growth bonus paid a large city 1,000× a small one for
> identical relative achievement. `Purpose.md` §0 was written to close the category.

---

# `city-treasury.md`

## ARCH-13

### Keep the integer decay loop and prove it in an arithmetic circuit ⛔ REJECTED 2026-08-28

*Source: [`architecture.md`](architecture.md) §3.2(2), §4.3.5. **The alternative to the
adopted "linear plus one" spend proof.***

**What it was.** AGC's demurrage rule was defined as an **integer loop** — `months`
iterations of `v ← ⌊v · 995 / 1000⌋` — and
[`How-to-implement-demurrage-to-the-cities.md`](How-to-implement-demurrage-to-the-cities.md)
**C-1** states that ***"the algorithm — not the real number it approximates — IS the
consensus definition."*** ⛔ **Pedersen commitments are not homomorphic under integer
floor division**, so proving that rule over a hidden amount requires a **general
arithmetic circuit** (Bulletproofs circuits or a SNARK) rather than the Sigma-protocol
algebra Monero already ships.

**Option A was to build that circuit and keep the rule exactly as written.**

⛔ **Rejected on five grounds, and the fifth is decisive on its own.**

**Measured against the adopted option** `[COMPUTED @ 5 µs/term for B; **A's row is
`[ASSUMED]` — a ~2,048-gate estimate for one epoch of decay with its range checks.
Nobody has built it**]`:

| | Monero | ✅ **B — adopted** | ⛔ **A — rejected** |
|---|---:|---:|---:|
| Transaction | 2,185 B | **2,516 B — 1.15×** | **~3,900 B — 1.78×** |
| Verify per block | 317 ms | **506 ms — 1.59×** | **990 ms — 3.12×** |
| Transactions per block | 137 | **119** | **77** |
| **Wallets at 1 payment/month** | — | **1.29M** | ⛔ **0.83M** |

1. ⛔ **It costs ~35% of AGC's user capacity.** Since the UTXO cap became **linear in
   transaction size** (T-2, re-derived the same day), a larger proof directly shrinks how
   many people the chain can serve. **1.29M wallets → 0.83M.** *This was invisible until
   the cap was re-derived, and it is the largest single cost.*
2. ⛔ **Its ring composition is UNSOLVED, and that — not size or speed — is the real
   blocker.** §4.3.4's boundary rule: **only commitment-to-zero-over-`G` statements fold
   into CLSAG's aggregation.** ***A circuit is not one.*** So A needs a mechanism to bind
   the circuit to the real ring member that **does not exist**, in a project that has
   been circling exactly that composition problem all year.
3. ⛔ **It adds a general arithmetic-circuit prover to consensus-critical code.** Monero
   ships **BP+ range proofs, not general circuits.** **D-5**: *"One blinding-reuse bug
   deanonymizes the chain retroactively."* **A circuit is a far larger surface for that
   class of bug than one extra CLSAG term.**
4. ⚠️ **2× the verification of B** — though *both* sit far inside the 12,000 ms budget
   (B: 4.2%, A: 8.3%), so **this one is real but not decisive.**
5. ⛔ **The audit surface, and this is the decisive ground for THIS project.** AGC has
   **zero budget for a G7 cryptographer**, so the deliverable to the auditor eventually
   affordable matters more than elegance:
   - ✅ **B hands them** *"CLSAG with four aggregated statements instead of two, plus a
     standard Bulletproofs+ range proof"* — **both extensions of shipped constructions
     with published security analysis.**
   - ⛔ **A hands them** *"a bespoke arithmetic circuit and its composition with a ring
     signature"* — **novel, unanalysed, and the composition is item 2's open problem.**

✅ **What A would have bought, stated fairly, because it is not nothing:** **exactness.**
No discrepancy at all, the **9,929 cross-implementation test vectors stay valid**, C-1's
warning stands untouched, and there is no `slack` value and therefore no covert channel.

⛔ **What that exactness is worth: ≤ `months` atomic units — ≤12 nano-AGC at monthly
refresh — landing in the treasury's favour**, which is C-4's own stated safe direction.

> 📐 **The transferable law, and it generalises past this decision:**
> ***When a consensus rule must be proved over hidden values, define the rule in the
> algebra the proof system already has. A rule written for an implementer and a rule
> written for a verifier are not the same object, and the second one is the expensive one
> to discover late.***

⚠️ **Not re-raisable on:** disliking the ≤12 nano-AGC discrepancy, or on exactness as a
principle. ⛔ **Only if** the ring-composition problem in item 2 is independently solved,
**or** a general circuit prover enters AGC's consensus code for some other reason — at
which point A's marginal cost changes and it should be re-costed.

---


## CT-1

### Demurrage the treasury, pay it to residents ⛔ REJECTED

*Source: [`city-treasury.md`](city-treasury.md) §6.1. The treasury's demurrage
exemption (§6.2, §6.3) is what stands instead.*

Attractive in principle — it extends "nobody escapes the stamp" to the largest
pool of value in the system. **Blocked by two independent failures, either one
fatal.**

**(a) "All its residents" requires knowing who they are; the chain cannot.**
`city-treasury.md` §6 has the user pick their city from an offline dropdown in the
wallet, blinded into the city tag. The chain never learns which wallet belongs to
which city — that is §5.3 and leak vector 2. Paying residents requires enumerating
them, which requires breaking the wall the whole design protects.

The ZK escape hatch does not exist either: `membership.rs` proves a tag commits to
*some* roster city, deliberately not *which*. Claiming Berlin's dividend means
proving "mine commits to **Berlin**" — revealing the claimant's city on-chain.
**The primitive refuses to do what this needs.**

**(b) Even with identity, it is trivially farmable.** City membership is
**self-declared and unverified** by design (§6 — a local dropdown, no attestation,
no Aggora involvement). Everyone would declare themselves a resident of the
richest city; and since shares would be per-wallet and wallets are free, one
person spins up a thousand tagged wallets for a thousand shares. **AGC has no
identity layer anywhere** with which to divide anything per-person, and adding one
would demolish the wall.

> **The genuine problem underneath is real and unsolved:** a city with no active
> governance accumulates forever and funds nothing — dead capital, permanently
> sterilised, which is the disease demurrage exists to cure, reappearing at the
> treasury layer. `city-treasury.md` §6.3 accepts that cost explicitly; §6.6's
> Air drain later bounded it for cities that *can* spend.

## CT-2

### A civic pension for the elderly ⛔ REJECTED — recorded 2026-08-12

*Source: [`city-treasury.md`](city-treasury.md) §6.1.1. **What does work — elder
support routed through tasks — stays there**, because it is an accepted design.*

**Proposed:** pay the city's older members a pension out of its demurrage, using
the wallet's demurrage ledger (`architecture.md` §3.4) as proof of lifetime
contribution.

**Recorded rather than discarded because this idea is close to certain to be
re-proposed** — it is emotionally compelling, it is what a community fund
intuitively seems *for*, and it is the first thing many people will ask the
treasury to do.

#### Three independent blockers, in increasing order of finality

**(a) The demurrage ledger cannot serve as proof.** It is computed by software the
user controls, so any figure can be displayed — this is exactly the forgeability
`architecture.md` §3.4 records. **And it cannot be repaired by having consensus
verify it**, for three separate reasons given there: verification requires linking
a user's outputs to one another (destroying the unlinkability stealth addresses
exist to provide); anything consensus validates in the clear is thereby public, so
the figure would become an exact, permanent `holdings × time` wealth disclosure;
and it would defeat `k_in`, since verifiable individual contributions can be
subtracted from a small city's published total.

**(b) A pension requires knowing who is old — which is an identity claim.**
`architecture.md` §14: *"AGC has no identity layer, anywhere, and must never
acquire one."* Age is a **stronger** identifier than the phone verification §14
already rejects, because it is a government-issued fact requiring documents. §14's
own reasoning applies with more force: a seized platform would yield *"a list of
real people using a privacy coin"* — and here, with dates of birth attached.

**(c) It is a per-capita payout, which N-6 forbids outright.**
[`Social_layer_Aggora_Requirements.md`](Social_layer_Aggora_Requirements.md) N-6:
*"Never make payouts per-capita. Payouts are task-based. A 'founding member
dividend' or any per-head distribution converts the §7.7 quorum into a recruitment
scheme."* And [CT-1](#ct-1) has already killed the near-identical *"decay the
treasury and pay residents"* proposal twice over.

> ⚠️ **The decisive point: fixing (a) would not help.** Blockers (b) and (c) are
> independent of verification and each is a **§14 / N-6 non-negotiable**. The
> natural next thought — *"then find a better way to prove contribution"* — leads
> nowhere, because contribution was never the binding constraint. **Do not spend
> effort there.**

#### What this demonstrated about the demurrage ledger

`architecture.md` §3.4's non-goal — *the demurrage ledger must never become an
input to reputation, standing or eligibility* — was written, and a compelling,
well-intentioned use for violating it appeared **immediately**. That is not an
argument against the ledger; it is evidence the non-goal earns its place, and a
warning that further proposals to use that number will keep arriving and will keep
looking reasonable.

## CT-3

### A live, per-payout public balance ⛔ REJECTED

*Source: [`city-treasury.md`](city-treasury.md) §4. Window-batched counters are
what stand instead.*

Differencing consecutive readings yields each individual payout amount in the
clear. This is the failure §4.3 and §4.4 exist to prevent, and it is the reason
the counters are window-batched rather than live.

## CT-4

### Trusting Aggora to publish balances ⛔ REJECTED

*Source: [`city-treasury.md`](city-treasury.md) §4.*

It reintroduces platform trust for the one figure users need in order to
**audit**, and it breaks whenever the platform is seized (§9.5).

## CT-5

### A deterministic batch head — "take the 3 oldest, fill the rest at random" ⛔ REJECTED

*Source: [`city-treasury.md`](city-treasury.md) §5.6.2a.*

The scheduling instinct is sound — guaranteeing the oldest always drain bounds
waiting deterministically rather than relying on the timeout as the only backstop.
It was rejected for two reasons:

1. **It destroys membership ambiguity for the head.** Aggora publishes approval
   times, so "the three oldest" is a set any observer can compute themselves.
   Those three are *known* to be in this batch — which is exactly the property
   §5.6.2a exists to provide, discarded for 3 of 7 entries.
2. **It tells an attacker precisely when to strike.** With the head deterministic,
   an attacker flooding the pool knows exactly when the victim reaches the top
   three, and can ensure every other entry is theirs by then. Under a
   probabilistic draw they must retry and can never be certain the victim was even
   included.

## CT-6

### Withholding payouts as a behavioural lever ⛔ REJECTED

*Source: [`city-treasury.md`](city-treasury.md) §5.6.4.*

The originating idea was to withhold payment until *N tasks* were approved, so
that paid workers would pressure others to finish — "encourages honesty."

**It corrupts the verifiers.** §7.1 draws 8 verifiers per task, any 5 of whom
complete the approval. A verifier with a payout pending in the same pool has a
direct financial incentive to approve sloppy work, because every approval brings
their own release closer. That aims the strongest incentive in the system at
laxity, in precisely the role that must remain independent — and verifier
independence is what §9.1 relies on to keep fund release honest.

Three further objections, any one sufficient:

- **No lever.** A worker cannot make a stranger finish their task. The mechanism
  creates dependency without agency, which produces frustration, not diligence.
- **Hostage-taking is free.**
- **It penalises the diligent** — first to finish waits longest, inverting the
  intended incentive.

> **The rule this leaves:** batching is retained **solely as a privacy mechanism,
> never as a social one.** If a completion incentive is wanted, it must not run
> through the verification path — reputation or bidding eligibility on Aggora,
> where failure means a worse reputation rather than a corrupted approval.
>
> ⚠️ Note that §5.6.5 then makes verifier-conflict enforcement **required
> anyway**: batching alone creates the conflict, independently of any behavioural
> intent.

## CT-7

### A hard city-diversity cap in the draw ⛔ REJECTED

*Source: [`city-treasury.md`](city-treasury.md) §5.6.5a. A **soft** ~20%
preference was adopted instead.*

*(i) At `PAYOUT_BATCH_MIN = 7`, a 20% cap means one payout per city.* 20% of 7 is
1.4, so at most 1. A normal batch would need **seven distinct cities** with payouts
pending simultaneously. The cap binds hardest when batches are smallest — exactly
at launch, when the pool is thinnest and can least afford another constraint.

*(ii) It is anti-correlated with the threat.* This is the decisive objection.
**Honest payouts cluster by city** — real communities are lumpy, and a few large
Orbits will plausibly generate most activity. **Attacker payouts spread at zero
cost** — nothing ties a sockpuppet wallet to a city, and the roster offers ~15,000
to choose from. A per-city cap therefore constrains precisely the traffic that is
naturally concentrated (honest) and barely touches the traffic that can be
arbitrarily distributed (hostile). It taxes the wrong side.

*(iii) The liveness cost is systematic, not occasional.* If a busy city has 20
payouts pending and the cap admits one per batch, it drains at one per batch — at
a 5-day cadence its last recipient waits ~100 days. That is the steady state for
any city more active than average, not an edge case.

*(iv) It collides with the timeout.* If a max-age force-release must honour the
cap, payouts cannot be released when diversity is unavailable and §5.6.3's
availability guarantee breaks. If it overrides the cap, the cap evaporates
precisely in the thin periods where flooding is easiest. Neither answer is
acceptable, and a hard cap forces one of them.

> **The soft form keeps what worked.** Biasing the draw toward diversity still
> defeats casual single-city flooding, never blocks a release, and dissolves the
> timeout collision — and it composes naturally with a selection process that is
> already random.

## CT-8

### Collect less at source when a treasury is full ⛔ REJECTED

*Source: [`city-treasury.md`](city-treasury.md) §6.4, as a G12 candidate.*

**The idea.** When a city's fund is already full, suppress demurrage collection on
that city's outputs instead of decaying the treasury. The value never leaves the
residents in the first place — no transfer, no destination, nothing to route. It
was the most invariant-respecting option on the table.

**Two corrections arrived on 2026-08-12, one stale and one fatal.**

**Stale:** the original objection was that the trigger depends on the treasury's
*spendable* balance, which §4 hides. §4.3.1 published the balance, so consensus
*can* read it and that objection is discharged.

**Fatal, and it is the same defect that killed the §6.5.2 candidate:** city
membership is **self-declared, unverified and silently changeable** (§6, §14).
Suppressing collection for cities above a cap means **every holder simply declares
the richest city and pays no demurrage** — a free universal opt-out that collapses
§3.0.

> **The test this leaves, and it generalises:** *any G12 design must answer — **what
> does a user gain by silently changing one dropdown?*** The same question killed
> the unspendable-balance trigger of §6.5.2.

## CT-9

### Destroy the excess ⚠️ NOT ADOPTED

*Source: [`city-treasury.md`](city-treasury.md) §6.4, as a G12 candidate.*

Burns violate no city boundary, but they contradict §3's *"no coins are ever
destroyed"* and would need their own decision. **Not chosen** — §6.6's Air drain
supplied a destination this option list never considered (**miners**), which is
neither a city nor destruction.

## CT-10

### Pool a stagnant treasury's excess into active treasuries ⛔ REJECTED OUTRIGHT

*Source: [`city-treasury.md`](city-treasury.md) §6.4. Same verdict, reached
independently, as [AIR-4](#air-4).*

This is the otherwise-obvious design, and §0's invariant rules it out regardless of
how keylessly it could be implemented: **value raised by one city never becomes
value spendable by another.** It is the one destination §0 forbids by name, and
unlike miners it would reintroduce ranking between cities.

## CT-11

### Publish inflow only; never publish outflow ❌ REVERSED — same day

*Source: [`city-treasury.md`](city-treasury.md) §4.6. **The privacy cost of the
reversal is real and is recorded in §5.4, not minimised** — that reasoning is still
the input to choosing `PAYOUT_BATCH_MIN`, which is why it stays there.*

Three things reversed it:

1. **A city cannot govern a fund whose balance it cannot see.** The inflow-only
   design left "how much is left" derivable only from Aggora's records, making a
   governance-critical number depend on the platform the whole §9 design assumes
   will be attacked.
2. **It did not survive social-layer death.** With Aggora gone, a city kept its
   "raised" figure and lost its balance entirely (§4.5).
3. **O-2 dissolves** (§5.2) — the live blocker before R6 disappears, because
   consensus can compare public integers instead of proving an inequality over an
   unopenable commitment.

## CT-12

### The two attribution models — visible and oblivious ⚠️ NEITHER ADOPTED

*Source: [`city-treasury.md`](city-treasury.md) §4.7, resolved by §4.7.1. **The
analysis is kept because it explains why the resolution matters.***

Publishing per-city outflow required deciding **how a release is attributed to a
city**, and the two candidate answers differed enormously in what they leak:

| | **Case 1 — per-release attribution visible** | **Case 2 — oblivious attribution** |
|---|---|---|
| Mechanism | each release names the treasury it drew from; consensus sums them | every treasury debited, all but one by zero, with a proof exactly one is nonzero — O-1 applied to outflow |
| Recipient anonymity set | **fragments by city** — a recipient hides only among their own city's payouts in that window | **stays chain-wide** — all treasury payouts in the window, across all cities |
| Worked example: 5 cities paying 3, 10, 7, 4, 1 people in one window | sets of 3, 10, 7, 4, **1** — the last is fully exposed | set of **25** for everyone |
| Cost | buildable now, no new cryptography | `[RESEARCH-GRADE]`, a new one-of-many construction |

**✅ Neither case is needed as originally framed.** Global batching (§5.6) delivers
**Case 2's leakage profile at Case 1's cost**: the batch never records which output
came from which treasury, so attribution is hidden *by omission* rather than by
proof. Consensus checks a homomorphic sum plus a public integer comparison — no
one-of-many construction, and **no new research-grade component in R5**.

> 📐 **The transferable result:** when two options trade leakage against cost, check
> whether a third mechanism already in the design makes the distinction disappear.
> Here batching did, and it removed a research-grade dependency for free.

## CT-13

### Suppress collection from a city that cannot spend ⛔ REJECTED — killed the same day it was proposed

*Source: [`city-treasury.md`](city-treasury.md) §6.5.1a / §6.5.2. **This is
[CT-8](#ct-8)'s mechanism — §6.4's *"collect less at source, rather than move
value"* — applied to a different trigger:* "unspendable" rather than "too full".
It dies of the same defect.*

**Why it looked right.** §2.1's G13 options could be ranked on evidence rather than
taste, and *"suppress instead of pool"* — collect nothing from a city that cannot
spend — stopped looking like the option that gives small-city residents nothing and
started looking like **the only one that avoids taking everything**. Its stated cost
(small-city residents pay no demurrage and build no fund) is strictly better than
absorbing 100% of their holdings into a fund nobody can use.

**And a chain-visible proxy exists.** A city whose **cumulative outflow counter has
never advanced** over some number of windows is demonstrably not paying anyone. The
counter is public (§4.1) and ungateable (§4.2.1), so this needs no new disclosure
and no membership signal — it matches [ARCH-5](#arch-5)'s survival heuristic
exactly.

> ⚠️ Note that §6.4's original objection to this shape is **stale**. It warned the
> condition *"would depend on the treasury's spendable balance, which is hidden by
> §4, so consensus cannot simply read it"* — §4.3.1 made the balance public. What remains true is that **quorum is invisible to consensus by
> design** (§5.7: *"consensus never learns the rule exists"*).

#### ⛔ Why it is dead: it creates a universal demurrage opt-out

**The candidate was proposed without checking it against the one property that
governs everything in this section: city membership is self-declared, unverified,
and freely changeable.** §6 makes the pick a local dropdown with no attestation,
§14 forbids ever verifying it, and the tag is re-blinded into *every* output — so a
user changes their declared city **silently, for free, at any refresh, with nothing
to detect it.**

If a city that cannot spend also does not collect, then **declaring a
permanently-dead city means paying nothing, ever.** The declaration is free and
unverifiable, so every rational holder takes it, and §3.0's *"every holder
contributes"* **collapses outright.**

> 📐 **The test that generalises, and it has now killed two candidates
> ([CT-8](#ct-8) and this one): *what does a user gain by silently changing one
> dropdown?*** Apply it to any G12 or G13 design before anything else.

## CT-14

### *Claim:* re-declaration is "strictly dominated" toward quorum-met cities ❌ RETRACTED

*Source: [`city-treasury.md`](city-treasury.md) §6.5.2.*

**An earlier revision claimed re-declaration was "strictly dominated" toward
quorum-met cities, producing a self-reinforcing drain that inverted
[`Purpose.md`](Purpose.md) §3. That was wrong. It is withdrawn.**

**The error was assuming that declaring a city lets you *earn* from it.** It does
not:

| Question | Determined by |
|---|---|
| Where does my demurrage go? | my **wallet's city tag** (§6) |
| Where can I earn payouts? | my **Aggora Orbit membership** — tasks belong to a city's Orbit and are local work (§1.1, §7.1) |

**These two are unlinked by construction — that is the §1.2 wall.** Re-tagging a
wallet to Berlin does not make Berlin's tasks available to you; earning there would
mean joining Berlin's Orbit and doing Berlin's work, which has nothing to do with
the tag.

**Redo the comparison correctly and the incentive points the other way:**

| | Declare your own (below-quorum) city | Declare a distant quorum-met city |
|---|---|---|
| Demurrage paid | 5.84%/yr | 5.84%/yr — identical |
| Who receives it | **your own community's fund** | strangers' fund |
| Can *you* earn from it? | **yes — once quorum arrives** | no, unless you join their Orbit and do their work |
| Effect on your city reaching quorum | funds the balance that makes it worth joining | **denies it** |

Declaring a city you cannot earn in is **giving money away for nothing**. Declaring
your own city is the rational choice even while it is locked, because the value
accumulates for a fund you will eventually be able to draw on. §5.7's *"visible
balance waiting on a quorum"* incentive therefore works as designed, and
[`Purpose.md`](Purpose.md) §3's *"no city is ever hopeless"* stands.

> **What went wrong, recorded because the error is instructive:** the claim was
> reasoned from the tag alone, without checking what the tag actually controls. The
> wall means a wallet's declared city governs **where value flows**, never **where
> its owner may participate** — and the whole argument turned on conflating the
> two.

> ⚠️ **Kept because the wrong conclusion is easy to re-derive.** The §1.2 wall is
> exactly the thing that makes the intuition fail, and someone reasoning about city
> tags as if they were membership will reach the retracted claim again.
> **Note this does NOT rescue [CT-13](#ct-13)** — that dies on the demurrage
> opt-out, which needs no migration incentive at all.

## CT-15

### *Claim:* small cities are pooled to protect their privacy ❌ RETRACTED

*Source: [`city-treasury.md`](city-treasury.md) §2.1. **This retraction is why
every G13 option looked expensive** — the problem was misdiagnosed, so four costly
exits were listed for a cost that was not the real one.*

**An earlier revision framed pooling as a privacy mechanism that unfortunately
violated §0, and listed four costly ways out. That was wrong about the cause.**

`TreasuryBook::new` creates a treasury **only** for cities at or above
`ROSTER_MIN_POPULATION` (`reference/treasury/src/treasury.rs:96–99`):

```rust
.filter(|c| c.population >= ROSTER_MIN_POPULATION)
.map(|c| (c.id, CityTreasury::new(c.id)))
```

**A small city is not pooled because pooling protects it. It is pooled because it
has no treasury to be credited to** — there is nowhere else for the value to go.

**And the reason for *that* filter is cost, not privacy.** O-1 (§3.3) credits
*every* treasury on *every* deposit — that is what makes the destination oblivious
— at `O(n²)`. Restricting treasuries to cities over 100,000 people cut the count
from ~15,000 to roughly 4,400: about **12× less work**.

> ⚠️ **`ROSTER_MIN_POPULATION` was doing two jobs and only one was documented.** §8.2
> presents it as a privacy threshold. **Its binding function was bounding O-1's
> cost.** `ROSTER_MIN_POPULATION` is *not* a gate on anything — it sizes the roster, and
> that is its only job (settles G1).

---

# `Air-as-a-mechanism.md`

## AIR-1

### A percent-of-income spend rule ⛔ REJECTED

*Source: [`Air-as-a-mechanism.md`](Air-as-a-mechanism.md) §11.1.*

*"A city must spend at least 70% of its income each year, or be drained."*
Proposed and rejected. **The intent is sound and it will recur.**

**1. A flow test does not bound the stock — which is the entire problem.** A city
spending *exactly* 70% passes the test forever while accumulating without limit:

| Year | Spent (70%) | Treasury | = years of income |
|---|---|---|---|
| 5 | 70,000 | 150,000 | 1.5 |
| 20 | 70,000 | 600,000 | 6.0 |
| 60 | 70,000 | 1,800,000 | **18.0** |

The hoard still forms, merely more slowly. A flow rule constrains the *rate of
accumulation*, never the *level* — and [`city-treasury.md`](city-treasury.md)
§6.5's finding is about a level.

**2. It penalises the saving §6.4 exists to protect.** At 30%/yr accumulation,
banking 5 years of income for a well or a roof takes **16.7 years**.

**3. It needs a new counter, because the drain satisfies its own test.**
`Air-as-a-mechanism.md` §3's mechanism does `cumulative_outflow += drained`,
reusing the existing counter to avoid new state — so a drained city's outflow
rises and it *looks* like it spent. Circular.

**4. Annual boundaries reintroduce the December cliff** the drain was made
continuous to avoid — gaming, but worse a **privacy failure** under
`architecture.md` §7.6's batching.

> **And it is unnecessary, because the cap already contains the rule in a
> stronger form.** A 5-year cap means the treasury may not exceed 5× income; to
> stay there a city must spend **≥20% of its treasury per year**, and in steady
> state spending equals income — so it is spending **100% of what it receives**.
>
> | | Permanent accumulation | Saving for a project |
> |---|---|---|
> | 70% flow rule | ✗ allowed, unbounded | ✗ 16.7 yr to bank 5 years |
> | **5-year cap** | ✓ bounded at 5× income | ✓ free up to 5 years |
>
> **If more pressure is wanted, lower `k`** — one number with no new gaming
> surface, rather than a second mechanism carrying its own.

## AIR-2

### An ungated drain ⛔ REJECTED

*Source: [`Air-as-a-mechanism.md`](Air-as-a-mechanism.md) §11.2. See §2 there
for the gate that replaced it.*

It converts *frozen* into *confiscated*, and expropriates cities that were never
able to spend in the first place.

## AIR-3

### Air as a city ⛔ REJECTED

*Source: [`Air-as-a-mechanism.md`](Air-as-a-mechanism.md) §11.3. See §1 there
— "Air is a mechanism, not a city" is load-bearing.*

It would draw an equal share of `X` alongside a village and hand the largest pot
in the system to a 20-member quorum.

## AIR-4

### Routing the drain to other city treasuries ⛔ REJECTED

*Source: [`Air-as-a-mechanism.md`](Air-as-a-mechanism.md) §11.4.*

Breaks [`city-treasury.md`](city-treasury.md) §0 outright — this is the one
destination §0 forbids by name, and unlike miners it *would* reintroduce ranking
between cities.

---

# `Purpose.md`

## PURP-1

### Do not mint a dormant city's share at all ⛔ REJECTED — 2026-08-15

*Source: `Purpose.md` §4.1 (retired 2026-08-22). ✅ **The rejection still stands and is
now unconditional** — the share is always minted, always to the city, and **nothing
reclaims it.** Both mechanisms that would have redirected it (§4.1, then
[the removed **Earth reclaim**](rejected-ideas.md#earth-1)) were removed the same day — see [EARTH-1](#earth-1).*

**Rejected on principle:** value that sits still is the disease this chain exists
to treat, and `X` is *new supply that would not otherwise exist* (`architecture.md`
§10.4).

Declining to mint it would also make AGC's issuance a function of how many towns
have organised twenty people — **an unforecastable supply curve, and a silent
change to the monetary schedule.** G9's disclosure (*"tail emission is effectively
doubled"*) has to stay true whether or not any city qualifies.

> So the money is always created and always moves. The only question is to whom,
> and in a period where nobody in a town has claimed the share, the miners are who
> did that period's work.

## PURP-2

### Gate the share on quorum rather than outflow ⛔ CANNOT BE BUILT

*Source: `Purpose.md` §4.1's "Why the gate is *outflow*, not *quorum*" (retired
2026-08-22). ⚠️ **The reasoning is unchanged and now carries
[the removed **Earth reclaim**](rejected-ideas.md#earth-1) and [`Air`](Air-as-a-mechanism.md) instead** —
quorum is social-layer data consensus must not learn, so [`Air`](Air-as-a-mechanism.md)
keys on the outflow counter instead. ⛔ *(Earth did too, and was removed —
[EARTH-1](#earth-1).)*

The obvious formulation — *"a city below quorum does not draw a share"* — cannot
be built, because `architecture.md` §7.7 places quorum enforcement on Aggora
rather than in consensus. Consensus has no quorum figure to read. The **outflow
counter** is already-published chain data, which is why the gate is built on it —
a direct application of [ARCH-5](#arch-5)'s heuristic.

---

# `Social_layer_Aggora_Requirements.md`

## SOC-1

### Completion incentives routed through the verification path ⛔ REJECTED

*Source: [`Social_layer_Aggora_Requirements.md`](Social_layer_Aggora_Requirements.md)
§3.3. Same rejection as [CT-6](#ct-6), stated as a requirement on Aggora.*

Making payment conditional on other people's tasks completing gives a pending
verifier a financial motive to wave work through. **Any incentive belongs in
reputation or bidding eligibility, where failure costs standing rather than
corrupting an approval.** The same rule disposes of §3.2's task-level griefing:
that is a governance problem, not a cryptographic one.

## SOC-2

### A rejected-claim register with reasons attached ⛔ REJECTED

*Source: [`Social_layer_Aggora_Requirements.md`](Social_layer_Aggora_Requirements.md)
§6.4.*

Publishing who claimed a city and was rejected is **a public statement about where
people are and who was refused**. Aggora may publish a count, or nothing — never a
register with reasons attached.

---

# `FCMP-and-launch-anonymity.md`

> This document is a **review**, and most of its body is the reasoning behind these
> verdicts. It is kept in full at its own path — the entries here are the index.
> ⚠️ **Its §5 and §8.2–§8.4 are accepted design and are not rejections.**

## FCMP-1

### Launch AGC with FCMP++ ⛔ REJECTED — reverses a resolved decision

*Source: [`FCMP-and-launch-anonymity.md`](FCMP-and-launch-anonymity.md) §2.*

`architecture.md` §13 item 11 and §10.1 already resolved this: fork the current
stable pre-FCMP++ base, merge FCMP++ later once live and audited on Monero. FCMP++
is **not live on Monero mainnet** and its critical PRs are marked *"Draft (not
ready)"*. **Nothing in the proposal engages the reason that drove the decision:
AGC would be shipping unaudited upstream code as its privacy foundation.**

⚠️ **The "no future redesign" claim points the other way.** Merging FCMP++
post-audit is a planned upgrade path, not a redesign. Adopting unfinished code
early is what would *create* a redesign, if upstream changes before it stabilises.

## FCMP-2

### Dummy outputs to pad a young anonymity set ⛔ REJECTED — four independent collisions

*Source: [`FCMP-and-launch-anonymity.md`](FCMP-and-launch-anonymity.md) §3. Full
reasoning there; the decisive objection is §3.1.*

| # | Collision | Where |
|---|---|---|
| 1 | **Demurrage makes dummy outputs self-identifying** — the decisive objection | §3.1 |
| 2 | "Genesis / pre-mine" collides with **G9**, a stated non-negotiable | §3.2 |
| 3 | It collides with a **measured** cost ceiling | §3.3 |
| 4 | Every output carries a **city tag** — which city do the dummies claim? | §3.4 |

## FCMP-3

### Encourage churn to thicken the set ⚠️ REJECTED as specified

*Source: [`FCMP-and-launch-anonymity.md`](FCMP-and-launch-anonymity.md) §4.*

It proposes **more of something already rated HIGH risk** —
[`deanonymization-review.md`](deanonymization-review.md) D-2 and D-4 both concern
refresh behaviour as a fingerprint.

## FCMP-4

### Automated protocol churning of dummy outputs ⛔ CANNOT BE BUILT — a key-custody trilemma

*Source: [`FCMP-and-launch-anonymity.md`](FCMP-and-launch-anonymity.md) §7.2.*

Spending a Monero output requires its key image, which requires the spend secret
(`node/monero/src/cryptonote_basic/cryptonote_format_utils.cpp:290`). There is no
keyless spend path, so "the protocol moves the dummies" resolves into exactly three
cases and **all three fail**:

| Who holds the dummy outputs' keys | Consequence |
|---|---|
| **(a) Nobody** | They can never be spent or refreshed. They stay dead forever — the disease diagnosed, with the cure unavailable |
| **(b) Some entity** — founders, a "protocol" service | That entity can **rule out every one of its own outputs**. Holding keys to 99% of the anonymity set means deanonymising every real user **by elimination** — the design's own adversary, manufactured and handed a permanent position |
| **(c) Consensus moves them by rule, without keys** | Consensus must recognise these synthetic spends to validate them, and *"anything consensus must identify, an observer can identify"* ([`city-treasury.md`](city-treasury.md) §5.4). Returns you to (a) with extra machinery |

> **The general lesson, worth keeping past this proposal:** cover traffic is only
> cover if *nobody* can distinguish it from real traffic — **including whoever
> generates it.** Synthetic anonymity sets always relocate the question to "who
> knows which members are fake," and that party becomes a total-deanonymisation
> capability. **This is why the padding instinct keeps failing here.**

---

# `Foundation-as-a-mechanism.md`

> ⛔ **The entire mechanism is removed from AGC** (2026-08-21, the founder: *"the
> Foundation as a mechanism should not exist in AGC at all"*). The document is kept
> in full at its own path because it is 1,299 lines of costly reasoning; these
> entries are the index.
>
> **AGC has no development-funding mechanism at the protocol level, by decision.**
> That puts AGC in exactly Monero's position — the CCS is off-protocol, funded
> proposal by proposal from voluntary donation.

## EARTH-1

### Earth — reclaiming a dormant city's Earth above a three-year floor ❌ REMOVED FROM AGC, 2026-08-22

> ⛔ **FOLDED IN 2026-08-22. This entry is now the FULL AND ONLY record.**
> `Earth-as-a-mechanism.md` was deleted and its content merged here, because **the name
> `Earth` was reassigned the same day to the equal mint** (formerly `Earth`). Keeping a
> standalone doc under that name would have made `Earth` ambiguous for a fourth time —
> and `Water-as-a-mechanism.md`'s disambiguation table exists precisely because of the
> first three. ⚠️ **Anything citing `Earth-as-a-mechanism.md` before this date means the
> REMOVED reclaim mechanism recorded here — not the mint.**

**The founder, on removing it, verbatim:** *"Let us kill the Earth as a mechanism right now
completely and remove the three year ceiling that exists on the Earth. I don't think it is
a good way to go."*

**Decided and removed the same day.** Earth mints 10,512/yr to every roster city; Earth
would have reclaimed to miners everything a **dormant** city held above **three years
of Earth (31,536 AGC)**, keyed on the outflow counter Air already uses.

**Why it was removed** *(founder)*: it bought a bounded frozen supply by **taking money
from cities that had not organised yet**, and that money is theirs.

**What the first adversarial review found**, before the removal:

| | Finding |
|---|---|
| **E-1** `HIGH` | **The floor was bait, not a bound.** Taking the 31,536 *moves the outflow counter*, so the city becomes active, reclaim stops and **Earth resumes at 10,512/yr forever**. The attacker bought an annuity; the pile was the signing bonus |
| **E-2** `CRITICAL` | **Its stated invariant was false.** §1 claimed residents' demurrage was out of reach *"by construction"*; the formula reclaimed pure demurrage from a city that had already spent its Earth |
| **E-3** `MEDIUM` | Water sat outside the basis arbitrarily, though §1's own test put it in the same class as Earth |
| **E-4** `MEDIUM` | It left an **escape hatch in Air** — stop spending, leave Air's scope, and Earth could not follow because Earth could not touch demurrage |

📐 **The transferable lesson, and it cost two mechanisms to learn:**

> **Every attempt to solve the dormant-city problem inside the mint made something
> worse.** Gate the mint (`Purpose.md` §4.1) → **every city is starved at launch**,
> because passing the gate needs a payout and at genesis nobody has paid anyone. Mint
> then reclaim (Earth) → **four findings and two unsized genesis-frozen constants.**
> **The problem is not Earth's. It is G13's** — value reaching cities that cannot spend it
> — and it should be solved there or accepted, not smuggled into the mint.

⚠️ **The cost of accepting it, recorded rather than hidden:** a dormant city's mint
accumulates forever.

| Dormant cities | Frozen by yr 30 | % of supply |
|---:|---:|---:|
| 5,000 | 1,576,800,000 | 6.3% |
| 14,000 | **4,415,040,000** | **17.6%** |

**Long run: at 14,000 dormant, 147,168,000/yr freezes — 47% of all new supply.** ✅ **Not destroyed and not anyone else's — it is that city's,
waiting**, and `architecture.md` §7.7 says a growing visible balance is what recruits a
community.

## FND-1

### The Foundation, as a mechanism ⛔ REMOVED 2026-08-21 · 🜂 SUPERSEDED 2026-08-22 by [Fire](Fire-as-a-mechanism-for-Foundation.md)

> 🜂 **A Foundation exists again, as [`Fire`](Fire-as-a-mechanism-for-Foundation.md), accepted 2026-08-22.** It answers kill #2 (funding: **2.93%** of supply, bounded — *a share, like the 33.66% it replaces; Fire also raises supply by +3.02%, a different measure*) and kill #1's specification (**no public named-payout ledger** — third-party audit against a public counter that names nobody). ⛔ **The reasoning below still governs** and must be read before proposing any change to it; kill #1's replacement has **not** been reviewed by the Adversary.

*Source: [`Foundation-as-a-mechanism.md`](Foundation-as-a-mechanism.md); terse
record at [`architecture.md`](architecture.md) §10.7.*

**It died three times, independently:**

| | What was rejected | Why |
|---|---|---|
| **1. 2026-08-20** | Transparency **as specified** — a public named-payout ledger | It *is* a target list, built to the exact specification requested. The property asked for (prove where the money goes) and the harm (a hostile government locates its highest-value dissidents) are the same artifact (§2) |
| **2. 2026-08-21** | The **funding rule** — 50M base, +1M per 2B of supply | It mints **33.66% of all AGC by year 1000** (§4.9.1) — a third of the money supply, out-minting `X` itself |
| **3. 2026-08-21** | The **entire mechanism** | The founder's decision |

⚠️ **The human problem is not solved, only un-owned by the protocol.** People
organizing in hostile jurisdictions still take real risk and will not be
compensated by AGC. **That is a stated property of AGC, not an oversight.**

## FND-2

### The transferable results, which survive the removal

These cost a lot to obtain and are **not about the Foundation**:

- 📐 **A published quantity must be a deterministic function of already-public
  data. The moment it depends on a private event, it is an oracle for that event.**
  (§3.1) Sharper than *"anything consensus validates in the clear is thereby
  public"* — that says the *value* leaks; this says the *dependency* leaks.
- ⛔ **Slow is not bounded.** §4.7 named its own unbounded-compounding property at
  the moment of approval and accepted it because it was *"slower to become
  visible."* §4.9.1 is what that looked like once computed.
- ⛔ **A supply-keyed rule compounds, because supply compounds.** Proposed and
  rejected **three times in that document alone** (§4.3, §5, §4.7) — and a fourth
  time here, as [ARCH-6](#arch-6).
- ⛔ **Cover, custody and transparency each relocate a problem rather than solving
  it** unless someone can state who holds the key and what they can therefore see
  (§7.2's custody trilemma — the same shape as [FCMP-4](#fcmp-4)).
- ✅ **A mandatory-discharge rule bounds a standing balance by construction** —
  §4.5's 70% pinned it to ~0.43× the annual inflow, peaking in year 1 and declining
  forever. **Reusable anywhere a fund must not become a prize**, and it is the half
  that worked: any replacement funding rule should be paired with it, not instead
  of it.

## FND-3

### The five sizing shapes ⛔ ALL REJECTED

*Source: [`Foundation-as-a-mechanism.md`](Foundation-as-a-mechanism.md) §4.*

| § | Shape | Verdict |
|---|---|---|
| 4.1 | Proposal A — 10% of `s` | ⛔ moot: `s` was removed from AGC entirely, 2026-08-21 |
| 4.2 | Proposal B — flat 50,000,000 AGC/yr from year 10 | ⛔ superseded by 4.3, then killed with it |
| 4.3 | Proposal C — fixed floor plus a step per billion of supply | ⛔ supply-keyed, therefore compounding |
| 4.4 | A precise 0.001%-of-supply target | ⛔ solved exactly, rejected on the numbers — "tens of thousands, forever" |
| 4.7 | The funding rule — 50M base, +1M per 2B, tier locked per year | ⛔ **the one the founder closed** — 33.66% of all AGC by year 1000 |

⚠️ **§4.9's combination is rejected with §4.7**, insofar as it depended on it.
✅ **§4.5's 70% mandatory discharge is NOT rejected** — see [FND-2](#fnd-2).

## FND-4

### Doubling `s` to 20% to fund the Foundation ⛔ REJECTED — separately, on its own merits

*Source: [`Foundation-as-a-mechanism.md`](Foundation-as-a-mechanism.md) §5.*

Rejected by the founder the same day, independently of the Foundation decision. ⚠️ **Now
doubly moot:** `s` itself was removed from AGC on 2026-08-21, so there is no rate
to double.

## FND-5

### The Foundation pays demurrage, routed to Air ❌ SUPERSEDED — 2026-08-20

*Source: [`Foundation-as-a-mechanism.md`](Foundation-as-a-mechanism.md) §6.1.
⚠️ **Doubly moot** — the whole Foundation was removed the following day
([FND-1](#fnd-1)).*

**The founder, 2026-08-20: *"no more demurrage mechanism, because there is discharge
mechanism."*** §4.5's 70%-discharge rule became the Foundation's sole
erosion/anti-hoarding mechanism; demurrage-to-Air did not run alongside it.

The proposal was that the Foundation's holdings be subject to the same demurrage
every other holding pays — 0.5%/month, not a new rate, the existing one applied to
a new kind of holder.

> 📐 **The reusable question it settled:** when a fund already has a
> mandatory-discharge rule bounding its standing balance, a decay rule on top is
> redundant — **they target the same quantity.** See [FND-2](#fnd-2) for why the
> discharge rule was the half that worked.



---

# Considered for this file and deliberately left in place

Recorded so the next sweep does not re-litigate them. **None of these is a
rejected idea**, and moving them here would have been a mistake:

| What | Where | Why it stays |
|---|---|---|
| **Dormancy surcharge** — 2%/month after ~~3~~ **6** unrefreshed months ⚠️ *widened 2026-08-28* | `architecture.md` §3.5 | ✅ **ADOPTED** (`DECIDED 2026-08-15`, by the founder as a final order against adversarial review). Its four ⛔/🔴/⚠️ objections are **accepted costs of a live mechanism**, priced in before the decision — not a rejection. Re-open only if §3.5.6's assumption changes |
| **The general test** — *"does it need a persistent wallet identifier?"* | `architecture.md` §3.4.2 | ✅ Live design rule. It *names* three rejected variants ([ARCH-8](#arch-8), [ARCH-9](#arch-9), [CT-2](#ct-2)) but is itself the thing that survived them |
| **Per-city platform pointers** | `architecture.md` §9.2 `[G20]` | ⬜ **Deferred, not rejected** — "NOT for launch" is a schedule, not a verdict |
| **Elder support through tasks** | `city-treasury.md` §6.1.1 | ✅ Accepted design, and the constructive half of [CT-2](#ct-2). Its two honest costs stay with it |
| **What Air does NOT do** | `Air-as-a-mechanism.md` §8.1, §8.2 | ✅ Stated limitations of an **adopted** mechanism — it does not solve treasury capture (G16) and exempts the below-quorum case |
| **What the equal mint does not fix** | `Purpose.md` §4, §4.1 | ✅ Same: the dilution trade and the capture gap are accepted costs of a live rule, stated so they are not discovered later |
| **~~D-7~~ verifier-conflict table** | `deanonymization-review.md` | ✅ A finding **resolved in passing**, not an idea anyone proposed |
| **The genesis freeze list** | `roadmap.md` §4 | ✅ A ⛔-marked *checklist*, not a rejection |
| **C-1/O-2 candidate directions** | `r5-open-questions.md` | 🔓 **Open questions for the cryptographer**, explicitly "not decisions" — nothing has been rejected yet |
