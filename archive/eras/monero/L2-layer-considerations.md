# L2 layer — mechanisms considered, for a later phase

> 🜁 **Aleo base change (2026-09-17):** read [`ALEO-BASE-CHANGE.md`](ALEO-BASE-CHANGE.md) before acting on anything here — it is the canonical register of what the move off Monero preserved and what it broke.
>
> ⚠️ **The conclusion survives and the arithmetic does not.** Aleo buys ~50× throughput and is still ~15× short, so the L2 stays **required, not optional**. Still Phase 6.

> ⛔ **Ideas this document rejected live in [`rejected-ideas.md`](rejected-ideas.md)** — the reasoning that killed each one, so none is re-proposed without it.

> ### 📐 Written 2026-08-28 by the Professor, the Cryptographer and the Adversary, at the founder's request
>
> **What this is.** A record of an exploratory conversation about scaling AGC with a
> second layer. ⛔ **Nothing here is a decision, a plan, or a commitment.** It exists so
> that when the question returns — and it will — it starts from where this session
> ended rather than from zero.
>
> ### ✅ 2026-08-28 — **this is now PHASE 6**, `architecture.md` §12
>
> **The founder's framing, and it is the right sequencing:** *"We will implement the L2 once our
> L1 is already released. The L2 is the scalable aspect, and we'll try to find a solution
> to it later."* ✅ **Agreed by all three reviewers, and now formalised:**
>
> ⛔ **The FIRST RELEASE is the completed L1, at the end of Phase 5.** Phase 6 is the L2,
> and it comes **after** — *"when the blockchain is full and alive and working with L1
> after Phase 5, the next implementation would be Phase 6."* The L1 has one unanswered
> cryptographic question in it (the **proof** of CLSAG's three-component aggregation — the construction is settled, `architecture.md` §4.3.4); designing
> a second layer on top of that would be specifying before pricing — **the mistake this
> project has already made twice.**
>
> **Epistemic tags carry from [`Block-size-constraints.md`](Block-size-constraints.md):**
> `[MEASURED]` in this repository · `[COMPUTED]` from stated field sizes ·
> `[PAPER]` measured elsewhere · `[ASSUMED]` neither.
>
> ⛔ **Every candidate below is `[EXPLORATORY]`.** None has been reviewed at the depth
> `Block-size-constraints.md` §7 applies to its options.
>
> **Last updated:** 2026-08-28

---

## 0. The answer in five lines

1. ⛔ **AGC's L1 does NOT do 1,000 transactions per second, and neither does Monero.**
   Monero is **~1.14 tx/s**; AGC is **~0.8–1.1 tx/s**. `[COMPUTED]` §1 — **the figure
   this discussion opened with was 1,000× too high, and it changes only the *timing* of
   the L2, not the conclusion.**
2. ✅ **The conclusion survives anyway: the L1 is comfortable for the first phases.**
   It saturates somewhere between **~400,000 and ~1.2M wallets** depending on activity
   (§2). At launch scale it is not close.
3. 📐 **An L2 for AGC is not the usual L2** — ⚠️ **and the reason was re-derived
   2026-08-28.** What binds is **mandatory refresh traffic**, which is one transaction
   per wallet per epoch and competes with commerce for the same block space.
   **An L2 that batches payments buys nothing; an L2 that removes wallets' refresh
   obligations — by pooling their holdings — buys everything** (§3).
4. ⛔ **The one structural problem is demurrage** (§4), and the shape that survives it is
   **a city-scoped netting pool settling on the epoch grid** (§5, L2-4 + L2-7), with
   **per-user entry epochs** (L2-8) and **an epoch Merkle commitment** (L2-9) for
   fairness and auditability.
5. ⛔ **After all of that, exactly one problem is left and no cryptography solves it:
   CUSTODY.** Someone holds the pooled output's key. **L2-9 makes theft detectable; it
   cannot make it impossible.** *The only answer on the table is to choose a holder AGC
   has already accepted — the city's own community (L2-4).*

---


## 0A. 🔴 **The ceiling — and why the L2 is REQUIRED, not optional**

> **Added 2026-08-28, after the founder asked what happens at two billion users.** ⛔ **This
> section exists because the answer reframes what Phase 6 is FOR.**

**Two billion wallets × one mandatory refresh per month = 2 billion transactions/month.**
**The chain does 2,575,000.**

> ⛔ ***776× short — before a single payment is made.***

| | Wallets | vs 2 billion |
|---|---:|---:|
| **AGC L1, monthly refresh, zero commerce** | **2.58M** | ⛔ **775× short** |
| **AGC L1, 1 payment/wallet/month** | **1.29M** | ⛔ **1,550× short** |

### ⛔ The constraint is not the block size, the proofs, or Monero

> 📐 ***It is that demurrage requires every coin to touch the chain periodically. A
> currency whose enforcement needs every holder to transact has a hard ceiling of
> `throughput × refresh period`, and nothing inside the L1 moves it.***

**Every lever was checked and every one fails** `[COMPUTED]`:

| Lever | Result |
|---|---|
| **10× the block size** (3 MB) | 12.9M — ⛔ **still 155× short, and 787 GB/yr chain growth. Nobody runs that node** |
| **Yearly refresh** | 31M — ⛔ **65× short, and the Wörgl rhythm is gone** |
| **Decade refresh** | 310M — ⛔ **still short, and demurrage collected once a decade is not demurrage** |

### ⚠️ For scale, stated honestly

| | Users |
|---|---:|
| **AGC's ceiling** | **~1.3 – 2.5M** |
| Monero today | ~1 – 2M |
| Bitcoin holders | ~100 – 200M |

📐 ***AGC's L1 tops out at roughly Monero's current size. No cryptocurrency has reached
two billion users — but AGC's ceiling arrives ~100× sooner than Bitcoin's, and mandatory
refresh is why.***

⬜ **And it is optimistic:** *the 2.58M assumes exactly two outputs per wallet.* **Real
wallets hold more, and every output refreshes.** *(Cryptographer's flag — the true ceiling
is lower and unmeasured.)*

### ⛔ And no change of BASE CHAIN helps either — the requirement is 771 tx/s

| Chain | Throughput | Reaches 2bn? |
|---|---:|---|
| **Monero** | ~1.1 tx/s | ⛔ no |
| Bitcoin · Ethereum | 7 · 15–30 tx/s | ⛔ no — **and no privacy** |
| a hypothetical **100× Monero** | ~110 tx/s | ⛔ **still 7× short** |
| **required** | **771 tx/s sustained, for housekeeping alone** | ⛔ **nothing public does this** |

> 📐 ***So the ceiling is not Monero's, and rejecting Monero would not move it.***
> **[`Monero-framework-limits.md`](Monero-framework-limits.md) §6 — the replacement-base
> scorecard INVERTED on 2026-08-28: all three wins a new base offered are gone; the two
> things Monero uniquely gives are untouched.**

### ✅ There is exactly one path, and §3's test already names it

**A pool of 1,000 users owes ONE refresh instead of 1,000:**

```
2,580,000 on-chain refreshes/month  ×  1,000 users per pool  =  2.58 BILLION users
```

> ✅ ***That reaches the number. Nothing else in this document does.***

### 🔴 Which corrects how this document framed Phase 6

**It was written as *"the scalable aspect, we'll find a solution later."*** ✅ **The
TIMING is still right** — 1.29M wallets is years away, and designing now repeats the
specify-before-pricing mistake. ⛔ **The FRAMING was wrong:**

> 🔴 ***Without the L2 there is no version of AGC that serves two billion people. Phase 6
> is not an optimisation. It is the difference between a network of towns and a world
> currency.***

### ⛔ And that promotes one item from "nice" to critical, TODAY

**The genesis freeze review** — *"could a city-scoped settlement layer be added later
without a hard fork?"* (§8).

⚠️ **Costed as one hour, once, before the genesis pass.** ⛔ **If the L2 is REQUIRED rather
than optional, that hour is the difference between a chain that can eventually scale and
one PERMANENTLY CAPPED at Monero's size.**

> 📐 ***It is still one hour. It is no longer optional.***

⚔️ **And the thing to tell adopters:** ⛔ ***AGC at launch is a town-scale currency.***
*Anyone told otherwise will find out from the block explorer.*

---

## 1. ⛔ The throughput numbers, corrected

**Built from [`Block-size-constraints.md`](Block-size-constraints.md) §1 and §7F.1, so
they can be re-checked:**

| | Monero | AGC (adopted design) |
|---|---:|---:|
| Transaction size | **2,185 B** `[COMPUTED]` | **~2,292 B floor · ~2.9–3.4 KB likely** `[COMPUTED + one unmeasured term]` |
| Penalty-free block weight | **300 KB** | **300 KB** — inherited |
| Transactions per block | **137** | **≈ 119** |
| Block target | **120 s** | **120 s** |
| **Transactions per second** | **≈ 1.14** | **≈ 0.81 – 1.09** |
| **Transactions per day** | ~98,600 | **≈ 70,000 – 94,000** |

⛔ **"1,000 tx/s, which is evident of Monero" is wrong by roughly 1,000×.** Monero has
never been a high-throughput chain; **privacy is what it spends its block space on.**
AGC spends slightly more.

⚠️ **One honest softener:** 300 KB is the **penalty-free** weight, not a hard cap.
Monero's dynamic block size lets blocks grow beyond it **at a fee penalty**, so the
ceiling is soft. **The penalty is designed to make sustained growth expensive**, so it
buys headroom for bursts, not for a higher baseline.

---

## 2. When does the L1 actually run out?

**Two independent limits, and they land in the same range.** `[COMPUTED]`

### 2.1 The output limit — the one that binds

Every output must be re-proved once per epoch, so verification multiplies across the
**whole UTXO set**. Monero rejects transactions with fewer than two outputs
(`node/monero/src/cryptonote_core/blockchain.cpp:3263`, **verified in source**), so a
wallet holds **at least two** in steady state.

> ### ⛔ RE-DERIVED 2026-08-28 — **and it now agrees with §2.2 rather than sitting beside it**
>
> The **~3.5M outputs / 1.75M wallets** figure this section carried was
> **verification-bound on the 937 KB membership proof, which no longer exists.** With
> that gone, **verification has ~26× headroom and BYTES BIND** — so §2.1 and §2.2 are
> **no longer two independent limits. They are the same limit**, and §2.2's arithmetic
> is the correct one.
>
> ✅ **≈1.29M wallets at one payment/wallet/month.** Full statement and the curve:
> [`Monero-framework-limits.md`](Monero-framework-limits.md) **T-2** — quote that, do
> not paraphrase.
>
> 📐 *Two derivations that were written independently, three hours apart, and turn out to
> be the same equation. That agreement is the reason to trust either.*

### 2.2 The traffic limit — and it arrives first

⛔ **Mandatory refresh is itself traffic, and nobody had multiplied it out.** Each wallet
must emit one refresh transaction per epoch:

| Wallets | Refresh tx/day | Share of a ~82,000 tx/day chain |
|---:|---:|---:|
| 50,000 | 1,667 | **2%** ✅ |
| 250,000 | 8,333 | **10%** ✅ |
| 1,000,000 | 33,333 | **41%** ⚠️ |
| **1,750,000** *(the output cap)* | **58,333** | ⛔ **71% — housekeeping** |

📐 **At the output cap, roughly 70% of AGC's entire capacity is consumed by mandatory
refresh**, leaving each wallet on the order of **0.4 real payments per month.**

**Adding commerce, the crossover:** `[COMPUTED]`

| Assumed real payments per wallet per month | L1 saturates at |
|---:|---:|
| 1 | **~1.2M wallets** |
| 5 | **~410,000 wallets** |
| 10 | **~230,000 wallets** |

> ⬜ **So the honest planning statement: AGC's L1 is comfortable to a few hundred
> thousand wallets and saturates below two million.** ✅ **The founder's sequencing is
> correct** — this is a problem for the phase after launch, not for launch. ⛔ **But it
> is nearer than "1,000 tx/s" suggested, and it is a scale AGC would consider a
> success rather than a failure.**

---

## 3. 📐 Why an AGC L2 is not the usual L2

**This is the single most important idea in this document.**

| | A normal L1 | **AGC** |
|---|---|---|
| What binds | **transactions per second** | ⛔ **mandatory refresh traffic — one transaction per wallet per epoch, forever, competing with commerce for the same 300 KB** |
| What an L2 is for | batch many payments into few on-chain events | ⛔ **that buys AGC almost nothing — a payment layer that leaves users holding their own outputs leaves every refresh obligation in place** |
| What AGC needs instead | — | ✅ **fewer *holders of record* — one on-chain output, and therefore one refresh, standing in for many users** |

> ⚠️ **Sharpened 2026-08-28** (T-2's re-derivation). This section first said AGC's
> constraint was *"the number of outputs that exist"* because verification was per-output.
> ⛔ **Verification is no longer the binding resource — block space is.** ✅ **The test
> below is unchanged and the conclusion is unchanged**; what changed is that **outputs and
> transactions are now proportional** (2 outputs per transaction), so *"reduce outputs"*
> and *"reduce refresh transactions"* are the same instruction. **A payment-batching L2
> still fails it, for the reason now stated in the table.**

✅ **This is favourable, not awkward.** L2s reduce outputs natively: a thousand users
sharing one on-chain output is a **thousand-fold** improvement on the exact metric that
binds — and on the refresh traffic of §2.2 at the same time.

> 📐 **The test any future L2 proposal must pass, stated once:**
> ***Does it reduce the number of outputs that must be refreshed each epoch?***
> **If it only reduces transactions, it does not help AGC.**

---

## 4. ⛔ The structural problem: demurrage

**Every L2 design meets this, and it is the reason the category is hard.**

If value sits on a second layer, either:

- ⛔ **it does not decay** → the L2 is a **demurrage-free haven.** Everyone parks there.
  ***This defeats the entire purpose of AGC*** — it recreates the savings account
  Gesell's money exists to abolish; or
- ⛔ **it does decay** → *someone off-chain enforces that*, and that someone is a
  **holder**.

⚔️ **The Adversary's standing law, met here for the seventh time:**
***consensus cannot control money it cannot see, and every proposal to let it try names
a holder.*** ([`Monero-framework-limits.md`](Monero-framework-limits.md) T-1.)

### 4.1 ✅ And the escape found in this session — it needs no new mechanism at all

📐 **The pooled L2 output sits on L1. It carries an epoch tag. It accrues demurrage under
the existing rule, automatically.** When the pool settles, the demurrage owed on the
whole pooled amount is peeled off exactly as for any other output.

- ⛔ **Consensus never has to see inside the L2.**
- ⛔ **Nothing has to punish anyone.** If the operator does not pass the loss on to their
  users, **the operator absorbs it.** Either way the money decayed.

> ✅ ***The haven is closed at the L1 boundary, with zero new mechanism.*** **Demurrage
> on an L2 is not something to add — it is unavoidable, and that is the stronger
> statement.**

---

## 5. The candidates, with status

⛔ **None is filed in [`rejected-ideas.md`](rejected-ideas.md).** Nothing here has been
decided, and filing an exploratory sketch as "rejected" would read as closed — the same
reasoning that keeps candidate D out of that file.

| | Candidate | Status |
|---|---|---|
| **L2-1** | Payment channels (Lightning-style) | ⛔ **Very likely dead** — §5.1 |
| **L2-2** | Rollup with an on-chain state commitment | ⚠️ **Fits the shape, costs a new consensus construct** — §5.2 |
| **L2-3** | Federated sidechain | ⛔ **Names a holder immediately** — §5.3 |
| **L2-4** | **City-scoped netting pool** | ⬜ **THE LIVE CANDIDATE** — §5.4 |
| **L2-5** | Forced settlement window — *"settle within N epochs or it does not happen"* | ⚠️ **Superseded by L2-7; its enforcement clause is unsolved** — §5.5 |
| **L2-6** | L2 balances demurrage too, routed Air-style to miners | ⚠️ **Half right, and the half that is right is conditional** — §5.6 |
| **L2-7** | **The epoch boundary IS the deadline** | ✅ **The insight that makes L2-4 work, and it costs nothing** — §5.7 |
| **L2-8** | **Per-user entry epochs inside the pool** | ✅ **Solves the pool's apportionment problem, and makes its arithmetic auditable** — §5.8 |
| **L2-9** | **An epoch Merkle commitment — 32 bytes on L1 per pool** | ✅ **Gives per-user linkability at O(1) L1 cost, and answers §7's question 6** — §5.9 |

### 5.1 L2-1 — Payment channels ⛔ very likely dead

**Two independent problems, either sufficient:**

1. ⛔ **A channel is one output with one city tag.** A Berlin–Tokyo channel routes its
   demurrage to whichever city it is tagged. ***That breaks
   [`city-treasury.md`](city-treasury.md) §0 — value never crosses city boundaries***,
   the invariant the whole civic bargain rests on.
2. ⛔ **A channel cannot refresh.** §3.2(3) requires every output to self-send once per
   epoch; a channel output is jointly held and self-sending disturbs it. Exempting it
   means consensus must **recognise** it — **§5.4: *anything consensus must identify, an
   observer can identify.*** This is **J-2 verbatim**, the finding that killed Option B.

### 5.2 L2-2 — Rollup ⚠️ fits the shape, costs a new construct

✅ **Conceptually the closest fit**: AGC's consensus already maintains state it cannot
attribute (the 15,000 treasuries), so state-commitment machinery is not foreign to it.

⛔ **Two costs:** Monero has **no smart contracts**, so this is a genuinely new consensus
construct on a C++ base AGC is already straining against
([`Monero-framework-limits.md`](Monero-framework-limits.md) M-5); and **the sequencer is
a holder** (§4).

### 5.3 L2-3 — Federated sidechain ⛔ names a holder

**Dead on T-1 unless the trust is stated openly and accepted as such.** Recorded only so
it is not re-proposed as though it were novel.

### 5.4 L2-4 — City-scoped netting pool ⬜ THE LIVE CANDIDATE

**One pool per city. Residents transact inside it. It settles net to L1 on the epoch
grid.**

✅ **Three things fall out at once:**

1. **The pool has ONE city tag, and it is that city's** — so §0's invariant holds **by
   construction**, and L2-1's fatal problem does not arise.
2. **Demurrage routes to the right treasury automatically.** The pool's L1 output is
   tagged to its own city; §4.1's mechanism does the rest.
3. ⛔ ***The holder the Adversary names is already named and already accepted.*** AGC has
   **already** decided that a city's community — §7.7's twenty tenured members, G16
   verifiers — is a legitimate authority to release treasury funds. **Letting that same
   community net local payments is not a new trust assumption; it is the existing one,
   applied on the inflow side.**

⚠️ **What it does not solve:** an L2 pool output must be **distinguishable** for any rule
to apply to it, **so every L2 user is publicly marked as one.** D-1's lesson inverted —
*an opt-in path makes its users conspicuous.* ⬜ **Unresolved.**

### 5.5 L2-5 — A forced settlement window ⚠️ superseded, and instructive

**Proposed** (founder): L2 money carries an epoch tag and must merge back to L1 within a
fixed number of epochs, *"or the transaction does not happen."*

⚠️ **Unit correction, recorded because it changed the design by 30×:** an **epoch is one
month** (`BLOCKS_PER_EPOCH` = 21,600 = 30 days). **Three months is 3 epochs, not 90.
90 epochs is 7.5 years** — long enough to be the haven the rule is meant to prevent.

✅ **It attacked the correct objection** (§4's haven) and required **no new economics** —
demurrage is deferred, never avoided, exactly as it already is for any unrefreshed
output.

⛔ **Its unsolved part is the clause doing all the work.** What does consensus *do* at
window close?

| Reading | What breaks |
|---|---|
| **Burn the output** | ⛔ **Confiscation** — and it punishes the pool's users, not its operator. AGC already refused this shape: Air exempts non-spending cities precisely because *draining a lock is a confiscation* |
| **Auto-return to L1** | ⛔ Consensus cannot construct a transaction without keys. **Who signs?** |
| **A covenant** — spendable only back to L1 | ⚠️ **Monero has no covenants.** A new consensus construct |

✅ **Superseded by L2-7**, which achieves the same bound with no enforcement at all.
📐 **Kept because the property it was reaching for is real: it converts an unbounded
trust window into a bounded one.**

### 5.6 L2-6 — L2 balances demurrage, routed to miners ⚠️ half right

**Proposed** (founder): charge demurrage on L2 balances too, and send it to miners the way
[`Air`](Air-as-a-mechanism.md) does, so there is no advantage to holding there.

✅ **The instinct is right and it is the better of the two fixes**: L2-5 needed consensus
to **punish**; this needs consensus to do **nothing**. ✅ **And §4.1 shows it is already
true** — the pool's own L1 output is demurraged whether anyone designs for it or not.

⛔ **The destination is wrong for the pool AGC would actually build, and the reason is an
inverted incentive:**

> **If a Berlin pool's demurrage went to miners, then as Berlin's residents adopt the
> L2, Berlin's treasury income collapses. *The better AGC scales, the less cities are
> funded.*** [`city-treasury.md`](city-treasury.md) §0 is explicit about why that
> cannot stand: *a resident's incentive to accept demurrage at all is that it funds
> their community.*

⚠️ **It is also a behavioural lever** — *"use the L2 and your money stops funding your
city"* — and **CT-6** already rejects that shape.

✅ **But it is exactly right for the case it was written for.** The destination is
decided by the pool's scope:

| Pool scope | Demurrage destination |
|---|---|
| **City-scoped** (L2-4) | ✅ **that city's treasury.** The Wörgl bargain, unchanged |
| **Cross-city** | ✅ **miners — L2-6's answer, and the only one available.** §0 forbids paying one city out of another's money, so [`Air`](Air-as-a-mechanism.md) §11's line applies verbatim: ***"the only destination left that is neither a city nor destruction"*** |

⚠️ **And one thing to check before anyone adopts it:** Air's rate was chosen because
***2% is the only rate that keeps the drain at or below tail emission.*** A second
miner-bound stream changes that balance and Air §5–§6 would have to be re-derived.
`[FLAGGED, not computed]`

⛔ **One correction to the stated goal.** *"This would force people to take only the money
they need for a month."* **It would not, and it does not need to.** At **equal rates**
L1 and L2 decay identically, so the L2 is **neutral** for holding — and neutral is
sufficient, because the haven existed only where L2 was *advantaged*. **Forcing short
holding would need a *higher* rate on L2, which is CT-6's lever again and which breaks
the merchant**, who needs a working balance.

### 5.7 L2-7 — ✅ The epoch boundary IS the deadline

**The insight that makes L2-4 buildable, and it costs nothing.**

**AGC's demurrage is stepped.** The protocol asks *"how many epoch boundaries have
passed since this output's tag?"* **If the answer is 0, the amount owed is exactly
zero** — not small, **zero**.

> ✅ **So value moved onto an L2 and settled before the next boundary owes nothing,
> routes nothing, and complicates nothing. The deadline L2-5 tried to invent already
> exists, is already enforced, and is already free.**

⚠️ **The trap, and it is easy to miss.** The epoch is a **fixed global clock**, not a
personal anniversary:

| Top up at… | Free window |
|---|---|
| just after a boundary | **~30 days** |
| halfway through | ~15 days |
| just before | ⛔ **hours** |

📐 **So the rule is not "take a month's money." It is *"take what you will spend before
the next boundary"*** — averaging half a month.

⛔ **And it has a leak.** Users would learn to top up **right after** a boundary to get
the full window, producing a **visible chain-wide spike in L2 deposits at every epoch
flip** — the same family as **D-2**'s refresh fingerprint
([`deanonymization-review.md`](deanonymization-review.md)). ⬜ **Unresolved.**

### 5.8 L2-8 — ✅ Per-user entry epochs inside the pool

**Proposed** (founder, 2026-08-28) via a merchant example: *Brian receives AGC from Sam;
Brian can see which epoch the coin belongs to, so he can compute its real value.*

#### ⛔ First, what it does NOT solve — and the reason is worth keeping

**On L1 there is no problem here.** When Sam pays Brian:

1. Sam's old output is spent;
2. ⛔ **consensus *requires* the accrued demurrage to be settled** — `architecture.md`
   §3.2(2): *"Spending an output requires settling its accrued demurrage… and
   **requires** the transaction to route at least that much."* **A spend that does not
   settle is not a valid transaction**;
3. Brian receives a **brand-new output stamped with the current epoch**.

> ✅ ***Every coin anyone receives is worth exactly its face value at the moment of
> receipt.*** **There is no such thing as receiving an "old" AGC** — you never hand over
> an existing output, you spend yours and *create* theirs. The stamp is always today's.

📐 **The Wörgl parallel is exact, and it is the cleanest statement of what §3.2(2) buys.**
In Wörgl, an unstamped note was **refused by the person being handed it** — social
pressure was the whole enforcement mechanism. ***AGC makes consensus do what social
refusal did.*** **Brian does not need to check, because he could not have been handed a
stale coin.** *(He can look — the epoch tag is a **plain public field**, §3.2(1), not a
commitment. It will always read "now.")*

⚠️ **A merchant's real exposure is the till, not the coin.** Brian holds a working
balance and *that* decays, 0.5% per boundary it sits through. **His rational response is
to turn it over** — wages, restock, convert. ✅ **Which is exactly the behaviour
demurrage exists to produce; a merchant is among the least-harmed parties in this
design, because a merchant's money is always moving.**

#### ✅ What it DOES solve — the pool's apportionment problem

⛔ **A pool has ONE epoch tag for everybody.** L1 sees one output; it cannot know that
Brian's share entered on day 2 and Sam's on day 27. **So when the pool settles and L1
charges demurrage on the whole pooled amount, the pool must apportion that loss — and
nothing in L2-4 said how.**

✅ **L2-8: each internal balance carries its own entry epoch, mirroring L1's tag.** Each
user's share of the pool's demurrage is then computable from when their money arrived.

⛔ **Without it the operator either guesses, or charges everyone equally — which
subsidises latecomers at the expense of long holders**, and a pool with a known unfair
rule is a pool people time their deposits against.

#### 📐 And a second-order property that is better than it first looks

**The pool's internal accruals must sum to exactly what L1 charged the pooled output.**

> ✅ ***A user can check the operator's arithmetic without trusting the operator.***

⚠️ **It does not solve custody.** The operator still holds the balances, and **T-1 still
names them.** But *"you can verify they charged you correctly"* is meaningfully stronger
than *"trust the total"* — the same distinction §4 draws between an unbounded trust and
a bounded one.

#### ⬜ Open, and it is the Adversary's kind of question

⛔ **Publishing per-user accruals to make the audit possible would create a per-user
`(balance, timestamp)` record** — **exactly the persistent identifier
[ARCH-8](rejected-ideas.md#arch-8) forbids on-chain**, and the same object that killed
the per-user demurrage ledger. **Inside the pool it may be acceptable; published it is
not.** ⬜ **Whether a user can verify their own share *without* the pool publishing
everyone's is unexamined** — it smells like a Merkle-commitment problem with a known
shape, but **nobody has looked.**

### 5.9 L2-9 — ✅ An epoch Merkle commitment

**Proposed** (founder, 2026-08-28): *"Could we not force some kind of linkability between L1
and L2? The money sitting on the L2 wallet also refreshed every month."*

#### ⛔ Two corrections that came with it, and both are worth keeping

**1. The pool does not need coin history — it needs two numbers per person.**
`(balance, entry epoch)`. From those, each person's share of the demurrage is pure
arithmetic. **That is L2-8, and it means apportionment was never the hard part.**
⛔ **The hard part is custody.**

**2. ⛔ "Refresh the L2 balances monthly" has no job to do — and the reason generalises.**
`architecture.md` §3.2(3) gives exactly two reasons refresh exists: *(a)* it **bounds
`months`** so accrual maths and range proofs stay small, and *(b)* it produces the
**periodic stamp rhythm** so demurrage reaches treasuries steadily.

> 📐 ***Both reasons are about proving things on a blockchain. Inside a pool there is no
> proving — it is a database.*** **A ledger row does not need re-stamping; you subtract.**
> ✅ **L2 balances need an entry epoch. They do not need a refresh.** *Refresh is a
> property of outputs, and an L2 balance is not an output.*

#### 📐 The tension the proposal is feeling, stated exactly

> ⛔ **The entire saving comes from NOT doing per-user work on L1. Any mechanism that
> forces per-user L1 activity destroys the saving.**
>
> ***Linkability and the saving are the same quantity negated*** — the same shape
> `rejected-ideas.md` already recorded once as *"verifiability and privacy are the same
> quantity negated here."*

**If every L2 balance touched L1 monthly, there would be 1,000 monthly L1 events again.
That is not an L2; it is L1 with extra steps.**

#### ✅ The escape: per-user linkability whose L1 cost does not depend on the user count

**Each epoch, the pool publishes ONE 32-byte Merkle root** on L1 — a commitment over the
whole list of `(user, balance, entry epoch)`.

| | |
|---|---|
| **L1 cost** | **32 bytes per epoch, per pool** — ⛔ **identical whether the pool holds 10 users or 10 million.** ✅ **The saving of §3 survives intact** |
| **What a user gets** | a **Merkle proof of their own row**, verifiable **without seeing anyone else's** |
| ✅ **What that answers** | ⛔ **§7's open question 6.** L2-8's audit appeared to require publishing per-user accruals — **recreating ARCH-8's forbidden `(balance, timestamp)` record.** A Merkle root publishes **nothing but a hash** |
| ✅ **Second property** | **reserves** (the pooled L1 output, public) can be checked against **liabilities** (the committed total) → ***insolvency becomes detectable*** |
| ⛔ **What it does NOT do** | ***stop the manager stealing.*** It makes theft **detectable**, never **impossible** |

📐 **And this is not something AGC would be inventing.** It is the exchange
**proof-of-solvency** problem, and it has a paper:

> **Dagher, Bünz, Bonneau, Clark and Boneh — *"Provisions: Privacy-preserving proofs of
> solvency for Bitcoin exchanges,"* CCS 2015** — proving **reserves ≥ liabilities**
> without revealing any individual balance.
> `[cited literature; NOT evaluated against AGC's construction, NOT reviewed by the Adversary]`

⚠️ **One caveat stated at the same volume:** a commitment over per-user rows means **the
row exists somewhere**, even though only the hash reaches the chain. **Off-chain, in the
pool's own database — which is where the custody problem already lives.** *It does not
add an exposure; it does not remove one either.*

#### ⛔ What is still not solved, and no cryptography solves it

| | |
|---|---|
| Splitting the bill fairly | ✅ **L2-8** |
| Proving your share without exposing everyone | ✅ **L2-9, with literature** |
| Detecting an insolvent pool | ✅ **L2-9** |
| ⛔ **Stopping the manager running off with the pooled output** | ⛔ **UNSOLVED.** T-1: *consensus cannot control money it cannot see, and every proposal to let it try names a holder* |

📐 **The best answer to that last row remains non-cryptographic and is L2-4's:** make the
manager **the city's own community** — §7.7's twenty tenured members, whom AGC has
*already* accepted as an authority to release treasury funds. ***You do not remove the
holder. You choose one the project has already trusted for something harder.***

---

## 6. 📐 What the L2 actually buys — one sentence

**The question that settles whether anyone has understood this design:** *if the pool
settles once per epoch anyway, exactly like every ordinary wallet, what does the L2
save?*

> ✅ ***Nothing about demurrage and nothing about the refresh cycle. It makes a thousand
> users share ONE refresh instead of a thousand.***

⛔ **That is the entire win, and it is enough** — because what binds AGC is **the
mandatory refresh every wallet owes every epoch**, and a pool owes **one** where a
thousand users would owe a thousand. ⚠️ *(Re-derived 2026-08-28: this first read "never
transactions, it was the number of outputs" — with verification no longer binding, the
two are the same quantity. **T-2.**)*

---

## 7. ⬜ Open questions, in the order they would have to be answered

1. ⬜ **Pool scope: city-scoped or general?** **It decides everything else** — the
   demurrage destination (§5.6), whether §0's invariant holds (§5.1), and which city tag
   the pool output carries. **A design choice, not a construction problem.**
2. ⬜ **Distinguishability.** An L2 pool output must be recognisable for any rule to bind
   it, so **its users are marked.** Is that acceptable, and does it interact with the
   2026-08-28 destination decision? *(Probably less badly than it once would have —
   the destination city is already public.)*
3. ⬜ **Who operates a city pool, and what can they do wrong?** Not reviewed by the
   Adversary. **§5.4's claim that the trust assumption is "already accepted" is the
   Professor's argument, not his finding.** ⚠️ **L2-8 narrows this** — the operator's
   *arithmetic* becomes checkable — **but custody is untouched.**
6. ✅ **ANSWERED, with a candidate — §5.9 (L2-9).** *Can a pool user verify their own
   share without the pool publishing everyone's?* **An epoch Merkle root: 32 bytes on
   L1, a proof per user, nothing but a hash published.** ⛔ **Still a candidate, not a
   result** — cited to *Provisions* (CCS 2015), **not evaluated against AGC and not
   reviewed by the Adversary.**
7. ⛔ **Custody — and it is the only one that matters now.** Nothing in L2-8 or L2-9
   stops a pool operator spending the pooled output. **Theft becomes detectable, never
   impossible.** The only answer on the table is **L2-4's: the city's own community as
   the operator.** ⬜ **Unreviewed.**
4. ⬜ **The epoch-flip deposit spike** (§5.7) — a timing fingerprint with no mitigation
   proposed.
5. ⬜ **Air's rate interaction** (§5.6) if any miner-bound stream is added.

---

## 8. ⛔ The only thing that must happen BEFORE genesis

**Everything above is a later-phase problem. One thing is not.**

> ⛔ **The genesis freeze list must be checked once against the question: *"could a
> city-scoped settlement layer be added later without a hard fork?"*** The frozen
> parameters — the **compiled roster**, **9 decimals**, `BLOCKS_PER_EPOCH` = 21,600,
> `BLOCKS_PER_PUBLICATION_WINDOW` = 3,600, `ROSTER_MIN_POPULATION` = 40,000 — are
> permanent ([`roadmap.md`](roadmap.md) §4, gate **G3**).

**That review costs about an hour and it can only be done once.** ✅ **Nothing found so
far suggests a conflict** — the epoch and publication grids nest cleanly (`21,600 =
6 × 3,600`), and a 3-epoch settlement period would nest inside both. ⬜ **But it has not
been done, and "nothing suggests" is not a check.**

> ✅ **2026-08-28 — the freeze list moved in both directions the same day.** The
> **small-city grouping rule came OFF it** (`architecture.md` §4.3.7 — cities are grouped
> for **decoy selection only**, which is standardised *wallet* policy, not a consensus
> constant), and **`WATER`, the reserved index for coinbase outputs, went ON** (§4.3.6 —
> consensus-critical, and a chain that cannot say what city a mined coin belongs to
> cannot validate its first spend). ⛔ **This review is now the only remaining
> L2-related item on that list.**

---

## 9. 📐 One pattern worth recording about how this session went

**Three times now, independently, the founder has reached for the same instrument: a bounded
window instead of an elimination.**

| | |
|---|---|
| 🜂 **Fire** | the Foundation as a **melting asset** — a captor must spend fast, and the prize decays |
| **Publication delay** | *a number not published in real time does not need to be made uninformative* |
| **L2-5** | *a trust that expires does not need to be eliminated* |

📐 **It is becoming this project's characteristic move, and it is a good one** — each
time it converted a problem with no clean solution into a bound with a cost that could
be priced.

---

> ⛔ **Closing statement, so this document cannot be misread as a plan:** **AGC has an
> unbuilt L1 with one open cryptographic question in it** — does the declared-city
> **three-component aggregation hold** (`architecture.md` §4.3.4)? ✅ The construction
> is settled and costs `+32 B per input`; ⛔ **CLSAG is proved for two statements, not
> three, and that proof is a G7 item.**
> **Until it is answered there is no L1 to put a second layer on.** *This file is a
> record of thinking, kept so the thinking is not repeated.*
