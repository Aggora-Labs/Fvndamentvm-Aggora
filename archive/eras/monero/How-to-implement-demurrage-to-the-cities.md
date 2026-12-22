# How to implement demurrage to the cities

> 🜁 **Aleo base change (2026-09-17):** read [`ALEO-BASE-CHANGE.md`](ALEO-BASE-CHANGE.md) before acting on anything here — it is the canonical register of what the move off Monero preserved and what it broke.
>
> ⚠️ **The decay half survives, with its six corrections. The routing half was Monero's problem and dissolves** — a spend computes demurrage on the real record.

> ⛔ **Ideas this document rejected live in [`rejected-ideas.md`](rejected-ideas.md)** — the reasoning that killed each one, so none is re-proposed without it.

> ### ∎ Written 2026-08-22 by the Cryptographer, at the founder's request
>
> **The founder supplied the implementation logic (lazy evaluation, §1). It is recorded here
> as given, then corrected where it would break AGC** — six corrections, each naming
> the failure it prevents. **The corrections are not stylistic. Two of them are
> chain-forking or deanonymizing as written.**
>
> ⬜ **The decay half of this document is SOLVED and implemented.**
> ⛔ **The routing half — getting the peeled-off value to the city — is NOT.**
> See [`Block-size-constraints.md`](Block-size-constraints.md) §7.

---

## 0. The answer in four lines

1. ✅ **Lazy evaluation is correct, and AGC already does it.** The **epoch tag** on every
   output *is* the `last_interaction_timestamp`. `reference/demurrage-core`.
2. ⛔ **The float formula must never be implemented.** `V × (1−r)^Δt` in floating point
   **forks the chain.** The consensus rule is integer multiply-and-floor.
3. ⛔ **There is no per-user balance to attach a timestamp to, and creating one is the
   deanonymization.** The unit is the **output**, never the wallet.
4. ⚠️ **Lazy evaluation does not give sub-second block validation.** The decay arithmetic
   was never the cost. **The routing proof is**, and it is unsolved.

---

## 1. The logic as supplied — and what is already true

> **The founder, 2026-08-22:** *Regardless of the chain you choose, do not update every wallet's
> balance on every block. That will lag any blockchain. Instead, implement **Lazy
> Evaluation**: store the user's `last_interaction_timestamp` and `raw_balance`. When a
> user sends a transaction or queries their balance, compute the decay dynamically:*
>
> *`Current Balance = Raw Balance × (1 − Decay Rate)^(Current Time − Last Time)`*
>
> *Deduct the decayed difference (routing it to a community/city vault based on the
> embedded city tag) and update the `last_interaction_timestamp` to the current block
> time. This turns an `O(N)` network-wide compute load per block into an `O(1)`
> operation per transaction, keeping block validation times under 1 second.*

✅ **The core instinct is right and is already the design.** `architecture.md` §3.1:
*"Every AGC output carries an **epoch tag** = the epoch it was minted in. Demurrage
accrues at 0.5% per elapsed epoch against the output's value. The accrued demurrage is
settled (peeled off to the city treasury) whenever the output is next spent or
refreshed."*

**No balance is ever swept. Nothing iterates the UTXO set per block.** The epoch tag is
the stored "last time," the output's value is the stored "raw balance," and settlement
happens on touch. That is lazy evaluation, built, tested, and mirrored bit-for-bit into
the C++ node.

**So what follows is not a rejection. It is the six places where the shape is right and
the specifics would break something.**

---

## 2. The six corrections

### ⛔ C-1 — Never implement the float formula. It forks the chain.

`(1 − r)^Δt` in floating point means `powf`, and **compilers disagree about `powf`.**
Two nodes computing a different last atomic unit accept different blocks. **That is not
a rounding bug; it is a permanent chain split.**

⚠️ **The exponential form appears in `architecture.md` §3.1 as `V × 0.995^months`. That
is exposition. It is not the rule.** ~~The rule is the algorithm below, and **the
algorithm — not the real number it approximates — *is* the consensus definition.**~~

> ### ⚠️ AMENDED 2026-08-28 — **C-1's WARNING stands; its DEFINITION was replaced**
>
> ✅ **The half that stands, and it is the important half: NEVER a float.** `powf`
> disagreement between compilers is a permanent chain split. **That is untouched, and the
> new rule is *more* float-proof, not less** — `k` is a single integer scalar rather than
> a loop each node re-runs.
>
> ⛔ **The half that was replaced: "the algorithm IS the consensus definition."** It no
> longer is. **The rule is now an inequality over an exact integer bound**
> (`architecture.md` **§3.2(2)**, canonical):
>
> ```
> k(months) = ⌊0.995^months · 2^64⌋        integer multiply-and-shift, never a float
> RULE:  owed · 2^64  ≥  a · (2^64 − k(months))
> ```
>
> ⛔ **Why C-1 had to give way:** ***Pedersen commitments are not homomorphic under
> integer floor division.*** A loop-defined rule **cannot be proved over a hidden amount**
> without an arithmetic circuit — which was costed and **rejected as
> [ARCH-13](rejected-ideas.md#arch-13)** (−35% user capacity, unsolved ring composition,
> a new consensus-critical subsystem).
>
> 📐 **The transferable law this produced:** ***a rule written for an implementer and a
> rule written for a verifier are not the same object, and discovering that late is the
> expensive way to find out.***
>
> ⛔ **What it costs:** ≤ `months` atomic units of discrepancy (≤12 nano-AGC), **in the
> treasury's favour** — and **the 9,929 vectors below must be regenerated.**

✅ Verified 2026-08-15: both implementations refuse the float explicitly, and the Rust
and C++ agree bit-for-bit across 9,929 vectors. The only float in the codebase is a
correctly-labelled test helper.

⛔ **THE 9,929 VECTORS MUST BE REGENERATED (2026-08-28).** They encode the *loop's*
output; the consensus definition is now the *inequality*. ⚠️ **The bit-for-bit Rust/C++
agreement must be re-established against the new definition** — the property is as
important as it ever was, **it is simply being asserted about a different function.**

### ⛔ C-2 — There is no user balance, and inventing one is the deanonymization.

*"Store the user's `last_interaction_timestamp` and `raw_balance"`* assumes an account
model. **AGC has none.** Every output goes to a fresh one-time stealth address, and
`architecture.md` §14 makes it a non-negotiable: ***"AGC wallets have no persistent
identifier, and must never acquire one."***

⛔ **A per-user `(raw_balance, last_time)` record IS that identifier**, and it publishes
exact holdings, because demurrage is a direct readout of wealth rather than a correlate:

```
one epoch's accrual  →  accrued = 0.005 × V   →   V = 200 × accrued
```

**This is already a rejected idea** — [`rejected-ideas.md`](rejected-ideas.md) **ARCH-8**,
where the second chain was incidental and *"the identifier is the whole cost."*

📐 **The correction is one word: the unit is the OUTPUT, not the wallet.** Each output
carries its own epoch tag and its own value. Nothing links two of them.

### ⛔ C-3 — Use block height, never a timestamp.

*"Current Time − Last Time"* and *"update to the current block time"* imply wall-clock
timestamps. **Block timestamps are miner-controlled within a tolerance**, so a miner can
grind them to shave demurrage or to move an output across an epoch boundary.

✅ **AGC derives epochs from height, deterministically:**
`epoch_for_height(height) = height / BLOCKS_PER_EPOCH`, with
`BLOCKS_PER_EPOCH = 21,600` (30 days at a 2-minute target). Height is consensus;
timestamps are a hint.

### ⛔ C-4 — Round down, and state which side absorbs the remainder. ✅ **UNCHANGED, and it is what made 2026-08-28 possible**

> ✅ **C-4 phrased the rule as *"route **at least** the accrued amount."* That word
> "least" is why the inequality form was available at all** — the rule was already an
> inequality in intent, and §3.2(2) only made it one in definition.
> 📐 *A phrasing chosen for safety turned out, two weeks later, to be the thing that made
> the construction provable.*

Integer division loses a unit. **Which side it is lost from is a consensus rule, not an
implementation detail.**

✅ **AGC floors `spendable`, so the *treasury* rounds up.** That is the safe direction
for a rule phrased *"route **at least** the accrued amount"* — the holder can never
retain a unit they owe, and **no path can mint value.** `accrue()` additionally clamps
`spendable ≤ value` defensively so the subtraction can never underflow.

### ⚠️ C-5 — The decay is `O(months)`, not `O(1)`.

The canonical factor is computed by **multiplying by `995/1000` once per elapsed epoch,
flooring each step** — a loop, bounded at 7,327 iterations (the factor reaches zero and
returns early). It is `O(1)` **in network size**, which is the claim that matters, but
it is not `O(1)` absolutely.

📐 **This is exactly why `architecture.md` §3.2(3) mandates a background refresh about
once per epoch.** Refresh keeps `months ≈ 1`, which keeps both the decay loop and the
range proof over the accrual small and bounded. **The refresh rule is not a UX
flourish; it is what makes lazy evaluation tractable.**

⛔ **And it has a price nobody should discover later:** the refresh rule multiplies
verification across the **entire UTXO set** rather than across transaction volume,
which is what caps AGC's UTXO set against Monero's ~100M. ⚠️ ⛔ **RE-DERIVED 2026-08-28 — the `3.5M` figure is obsolete.** It was **verification-bound on the 937 KB membership proof, which no longer exists.** The cap is now **throughput-bound** and is a **curve, not a number**: ≈**1.29M wallets** at one payment/wallet/month. **Canonical:** [`Monero-framework-limits.md`](Monero-framework-limits.md) **T-2** — quote that, do not paraphrase.
[`Block-size-constraints.md`](Block-size-constraints.md) §4. **A demurrage property, not
a cryptographic one. No proof system removes it.**

### ⛔ C-6 — *"routing it to a city vault based on the embedded city tag"* is the unsolved part.

This clause is one line in the proposal and **99.96% of the cost of the system.**

The decay arithmetic is free. Getting the peeled-off value to a city treasury **without
the chain learning which city** is what costs **7.2 GB and ~6–8 h of verification per
transaction** in the current prototype.

> ### ✅ RESOLVED 2026-08-28 — **the chain now learns which city, on purpose**
>
> **C-6 was right about the arithmetic and right about where the cost lived.** The founder
> removed the cost by removing the requirement (`architecture.md` §4.3.1): a settlement
> **declares** its destination and consensus does `treasury[c].balance += C_dem`.
> **~2.46 KB** (`Block-size-constraints.md` §7F.1)**, milliseconds.** ⛔ **C-1…C-5 are UNAFFECTED and all still bind** — the
> integer decay loop, block height over timestamps, floor-the-spendable, no per-user
> `(raw_balance, last_time)` record, and `O(months)` not `O(1)`.
>
> 📐 *C-6 said the routing clause was "one line in the proposal and 99.96% of the cost."
> Both halves stayed true; the line was deleted instead of paid.* Full accounting:
[`Block-size-constraints.md`](Block-size-constraints.md) §2.2, measured by
`reference/treasury/examples/o1_cost.rs`.

⛔ **So the closing claim — *"keeping block validation times under 1 second"* — does not
follow.** Lazy evaluation makes the *decay* free, and the decay was never the problem.

---

## 3. The canonical algorithm

**Quote this; do not paraphrase it.** Reference implementation:
`reference/demurrage-core/src/demurrage.rs`. Mirrored in `node/agc/`, verified
bit-for-bit.

```
Constants (genesis-frozen):
    STEP_NUM        = 995
    STEP_DEN        = 1000          # 0.5% per epoch
    FACTOR_SCALE    = 1e18          # fixed-point scale
    BLOCKS_PER_EPOCH= 21_600        # 30 days at 2 min

Per output, on spend or refresh:

    months    = saturating_sub(epoch_for_height(current_height), output.epoch_tag)
    factor    = FACTOR_SCALE
    repeat months times:
        factor = factor * STEP_NUM / STEP_DEN     # integer, floored each step
        if factor == 0: break

    spendable = (value * factor) / FACTOR_SCALE   # u128 intermediate, floored
    accrued   = value - spendable                 # -> the city treasury

    emit: a fresh output of `spendable` tagged with the CURRENT epoch,
          and a peel-off of `accrued` routed to the city (see §4).
```

**Three invariants a reviewer should check on any port:**

1. `factor ≤ FACTOR_SCALE` always — a factor above scale makes `spendable > value` and
   the subtraction underflows, **minting value from nothing.** Assert it; do not assume it.
2. `elapsed_epochs` **saturates at 0** rather than panicking, so a reorg briefly showing
   `current_epoch < mint_epoch` yields zero owed instead of halting the node.
3. **Both sides must use the same epoch source and the same rounding direction.** A
   wallet deriving `current_epoch` from its own target height rather than the mining
   block's disagrees by one atomic unit at every epoch boundary — **and every automated
   check in either spec still passes.** Read both patches side by side.

⬜ `DEMURRAGE_FLOOR = None` today. It arms the moment G2 resolves to *"apply a floor,"*
and both implementations carry lockstep warnings.

---

## 4. ⛔ The half that is not solved — reaching the city

Everything in §3 is settled. **This section is not, and no implementation should proceed
as though it were.**

The peel-off must reach the correct city treasury while satisfying three rules at once:

| Rule | Source |
|---|---|
| ~~An observer must not learn **which city** a demurrage payment credits~~ ⛔ **WITHDRAWN 2026-08-28 — the destination is PUBLIC** | `architecture.md` **§4.3.1** |
| The treasury is **keyless** — no person or server holds its key | §5.1 |
| Consensus must **verify** the routed amount and **count** per-city inflow | §5.4, `city-treasury.md` §4.1 |

📐 **Those three together are the whole cost, and the sentence under every failed attempt
so far is:**

> **Consensus cannot control money it cannot see, and every proposal to let it try names
> a holder.**

**Six options have been examined and recorded. Five are closed or insufficient; one is
open with four unanswered attacks.** Do not re-propose from this document — read
[`Block-size-constraints.md`](Block-size-constraints.md) §7 first.

⚠️ **Until that resolves, `settle-demurrage-underpay.patch` accepts plaintext,
ring-size-1 spends only** — correct and deliberate, and it means AGC is a private-testnet
chain until G7 delivers the spend proof.

---

## 5. Implementation checklist

| | |
|---|---|
| ✅ | Lazy evaluation — settle on spend/refresh, never sweep the UTXO set |
| ✅ | Integer multiply-and-floor at `FACTOR_SCALE`; **no `powf`, ever, on the consensus path** |
| ✅ | Per **output**, keyed on its epoch tag — **never a per-wallet balance record** |
| ✅ | Epochs from **block height**, never from a timestamp |
| ✅ | Floor `spendable`; the treasury absorbs the remainder |
| ✅ | Same epoch source and rounding on the wallet side and the validation side |
| ⬜ | Refresh cadence ≈ 1 epoch, to bound `months` — with the UTXO cap it implies |
| ⛔ | **Routing the peel-off to the city — UNSOLVED.** `Block-size-constraints.md` §7 |
| ⛔ | Nothing here is audited. G7's external review survives all of it |
