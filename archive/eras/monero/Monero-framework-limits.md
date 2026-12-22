# Why AGC does not fit inside the Monero framework — and what would follow it out

> # 🗄️ BASE-HISTORY — this document is not live design
>
> Its subject is **Monero**, so it is cited as base-history, not read as live design. ⚠️ §5's supply finding is now **vacant** (Aleo does not hand us an issuance schedule), and its replacement-base scorecard is **superseded** — see `ALEO-BASE-CHANGE.md` §4.
>
> 🜁 **Aleo base change (2026-09-17):** read [`ALEO-BASE-CHANGE.md`](ALEO-BASE-CHANGE.md) before acting on anything here — it is the canonical register of what the move off Monero preserved and what it broke.

> ⛔ **Ideas this document rejected live in [`rejected-ideas.md`](rejected-ideas.md)** — the reasoning that killed each one, so none is re-proposed without it.

> ### 📐 Written 2026-08-27 by the Professor, at the founder's request
>
> **What this is.** The case, assembled from what this repository has actually
> measured, for why AGC as constructed does not run inside Monero's budget — and
> the separation, stated honestly, between the parts Monero is responsible for and
> the parts that would follow AGC to any base chain. ✅ **And, since 2026-08-28,
> §5: what Monero gives AGC for free** — chiefly **the entire money supply
> decision**, inherited rather than designed.
>
> **Sources, all in this repository:** [`Block-size-constraints.md`](Block-size-constraints.md)
> (the cost model), [`roadmap.md`](roadmap.md) §0–§1 (what is built and what drifted),
> [`architecture.md`](architecture.md) §2, §3.2, §10.1, §15 (the fork decision and the
> arithmetic policy), [`FCMP-and-launch-anonymity.md`](FCMP-and-launch-anonymity.md) §8.1
> (forced exposure), [`deanonymization-review.md`](deanonymization-review.md) (D-1…D-6),
> [`city-treasury.md`](city-treasury.md) §3 (what inflow must prove).
>
> **§5 draws additionally on:** [`architecture.md`](architecture.md) §10.0 (the
> emission constants and the redenomination), §10.5 (factor 21), §10.2
> (checkpointing), [`Earth-as-a-mechanism.md`](Earth-as-a-mechanism.md) (`X`, and
> the `already_generated_coins` note), [`Fire-as-a-mechanism-for-Foundation.md`](Fire-as-a-mechanism-for-Foundation.md)
> (the Foundation's mint), [`economy-design-diagram.md`](economy-design-diagram.md) §2.1
> (long-run supply composition).
>
> **Epistemic tags carry from `Block-size-constraints.md` and mean the same thing:**
> `[MEASURED]` in this repository · `[COMPUTED]` from stated field sizes ·
> `[PAPER]` measured elsewhere at a different parameter · `[ASSUMED]` neither.
>
> ⛔ **This document is not a decision to leave Monero, and must not be read as
> one.** §4 is the reason: three of the four hardest walls in this project are not
> Monero's, and a change of base does not move them. **§7 states what the evidence
> does and does not support.** ⚠️ **2026-08-28: one of the four (T-4) was dismantled —
> by AGC withdrawing a requirement, not by changing base, which strengthens rather than
> weakens the sentence above.** See §3.1 and §4's banner.
>
> ### ✅ 2026-08-28, later the same day — **M-1 and M-3 are CLOSED, and most of T-4 with them**
>
> **The founder withdrew the hidden-destination requirement** (`architecture.md` §4.3.1). A
> settlement now **declares its destination city as a plaintext roster index**.
> **7.2 GB → ~2.46 KB** *(`Block-size-constraints.md` §7F.1 — ⛔ not "parity"; the
> first sweep carried a stale 2.2 KB estimate into 21 sites)*. ⛔ **Nothing below is deleted and no figure below
> is wrong** — §3 and §4 are now the record of what the *hidden-destination* design
> cost. **§3.1 is the new summary of what survives.**
>
> **Last updated:** 2026-08-28 — §5 (Monero benefits) added; §6–§8 renumbered; §3.1
> added after the BSC-4 decision.

---

## 0. The answer in six lines

1. ⛔ **The prototype does not fit. It is not slow — it does not run.** ~7.2 GB and
   ~6–8 h of verification per transaction, against a ~150 KB relay ceiling and a
   120 s block. `[MEASURED + COMPUTED]`
2. ⛔ **The plan of record does not fit either.** A log-sized one-of-many proof —
   the thing G7's W1 exists to deliver — takes a transaction to **~494 KB**, still
   **3.3× over the relay limit.** *Necessary, and not sufficient.* `[MEASURED + COMPUTED]`
3. 📐 **The reason is one sentence:** Monero is built so that consensus sees
   nothing and accounts for nothing. **AGC needs consensus to account, per city,
   for money it is forbidden to see.** Every expensive construction in this
   repository exists to bridge that gap.
4. ⛔ **The binding constraint is not Monero's** — the per-epoch refresh multiplies work
   across the *whole UTXO set*. **That is a demurrage property and no base chain removes
   it.** ⚠️ **But "not bytes" was REVERSED on 2026-08-28** (T-2): with the membership
   proof deleted, verification has ~26× headroom and **bytes bind.** The cap is now a
   **curve** — **≈1.29M wallets at one payment/wallet/month** — not the flat 3.5M
   outputs quoted here. `[COMPUTED]`
5. ⚠️ **So "Monero is the reason" is half true, and the untrue half is the
   expensive one.** §3 lists five real framework mismatches. §4 lists four walls
   that travel with the design to any base, and they are the harder four. ⚠️
   **2026-08-28: M-1 and M-3 are closed, and T-4 was dismantled from the inside — §3.1.**
6. ⛔ **SUPERSEDED 2026-08-28 — see the banner immediately below.** ~~⬜ **The only live
   route out is candidate D** ([`Block-size-constraints.md`](Block-size-constraints.md) §7D),
   which needs **no change of base at all** — one unanswered construction question
   (D.4a) stands between the design and ~5.1 KB per transaction.~~ **The route taken was
   simpler: withdraw the hidden-destination requirement. ~2.46 KB, no new
   cryptography beyond one ring-scoped binding.**

> ### ✅ SUPERSEDED THE SAME DAY — read §3.1 before acting on lines 1, 2 or 6
>
> **Lines 1–3 and 6 describe the design in which the destination city is hidden. The founder
> withdrew that requirement on 2026-08-28** (`architecture.md` §4.3.1). **M-1 and M-3 are
> closed; candidate D is moot; D.4a blocks nothing.** ⛔ **Lines 4 and 5 are untouched
> and still bind** — the UTXO cap is a demurrage property and three of the four walls
> were never Monero's. **§3.1.**

> ✅ **And what Monero gives back is priced in the same file: §5** — the money
> supply among it. **AGC's 18.4B ceiling, its perpetual 600 AGC/block tail, and
> therefore the size of [`Earth`](Earth-as-a-mechanism.md)'s permanent civic mint
> are all inherited from Monero, not designed.** ⛔ *It closes none of §3's
> mismatches and none of §4's walls (§5.4).*

---

## 1. The diagnosis, in one sentence

> 📐 **Monero's design guarantee is that the chain learns nothing. AGC's design
> requirement is that the chain maintains 15,000 running balances. These are the
> same statement negated, and every cost in this repository is the price of
> holding both.**

Monero has **no accounts and no state**. A balance is not a chain object; it is a
number a wallet computes locally by scanning with its view key
([`architecture.md`](architecture.md) §2). That is precisely why it was chosen —
*"you cannot decay a balance the protocol cannot see"*, which is what made
demurrage-on-**dormancy** the natural model rather than demurrage-on-balance.

**The fork decision was correct on its own terms and is not what failed.** What
failed is that AGC then asked the same chain for the opposite property on a
second axis:

| AGC needs consensus to… | Monero provides |
|---|---|
| hold a per-city treasury balance and update it every transaction | no state of any kind |
| verify a *value that changes with time* | outputs whose committed amount is immutable |
| route a hidden amount to one of 15,000 hidden destinations | no destination concept beyond a stealth address |
| publish per-city cumulative inflow and outflow | nothing published but the transaction graph |
| enforce that a spend settles a debt computed from an output's age | no notion of age having consequence |

**None of those is a Monero deficiency.** They are the requirements of a different
kind of chain, asked of a chain built to have none of them.

---

## 2. Monero, stated as a budget

The constraint AGC must live inside is arithmetic, and it is small. `[COMPUTED]`,
from Monero's own field sizes ([`Block-size-constraints.md`](Block-size-constraints.md) §1):

| | |
|---|---:|
| A 2-in / 2-out RingCT transaction with Bulletproofs+ | **2,185 B** |
| Penalty-free block weight | **300 KB** |
| Practical relay ceiling | **~150 KB** |
| Transactions in a penalty-free block | **137** |
| Block target | **120 s** |
| Outputs on the chain today | **~100M** |

**Everything below is measured against those six numbers.** A design does not
"cost too much" in the abstract; it costs more than 150 KB, or it does not.

---

## 3. The five structural mismatches

### 3.1 ✅ What the 2026-08-28 decision closed — and what survives it

> **Added after the founder adopted BSC-4** (`architecture.md` §4.3.1). **Read this before
> quoting anything in §3 or §4.**

| | Status after 2026-08-28 |
|---|---|
| **M-1** — no state, 15,000 accounts | ✅ **CLOSED.** Consensus may name the row. One point addition |
| **M-2** — value that changes with time | ⛔ **UNTOUCHED, and now the largest live mismatch.** The re-mint, the UTXO cap, forced exposure at cold start, D-2/D-4 |
| **M-3** — the block budget | ✅ **CLOSED**, with ~3 orders of magnitude of headroom. **~2.46 KB, ~119 tx/block** *(§7F.1; ⛔ **not** 2.2 KB and **not** 137)* |
| **M-4** — FCMP++ / the 2-cycle | ⚠️ **UNCHANGED as a scheduling question**, but **de-fanged**: W1's Curve Trees candidate is no longer on the critical path for the treasury credit. ⬜ *It may still be wanted for the spend proof and R9* |
| **M-5** — C++ vs AGC's arithmetic | ⚠️ **UNCHANGED.** `u128` counters, the `already_generated_coins` guard, three drifting copies of the consensus math |
| **T-1** — consensus cannot control money it cannot see | ⛔ **UNTOUCHED — and AGC did not beat it.** ✅ *It walked around it, by deciding the money need not be unseen — the first time any option has.* ⚠️ **And [D-8](deanonymization-review.md) argues the walk-around costs ring anonymity — `MEDIUM`, accepted.** |
| **T-2** — the UTXO cap ⛔ **now PROVEN framework-independent (§6)** | ⛔ **PRINCIPLE UNTOUCHED, NUMBER RE-DERIVED 2026-08-28.** ~~3.5M outputs / 1.75M wallets~~ — that figure was **verification-bound on the deleted membership proof**. It is now **throughput-bound: ≈1.29M wallets at one payment/wallet/month**, and it is a **curve, not a number** (T-2). ⚠️ **Now linear in transaction size** |
| **T-3** — the cost parameter is roster cardinality | ⚠️ **Still true and now moot** — no remaining cost has a term in `n` |
| **T-4** — composition | ✅ **CLOSED as a construction.** `j` and `t` collapse into one public integer, and the remaining ring-scoped binding **folds into CLSAG for +32 B/input** (`architecture.md` §4.3.4). ⛔ **Its proof is a G7 item** |

📐 **The one-line reading:** ***the mismatches that were Monero's are the ones that
closed; the walls that travel are the ones that stayed.*** §4's own argument, confirmed
from the other direction — and it is why this document's warning matters more now, not
less: **"Monero was the problem" is now even less true than when it was written.**

⛔ **Nothing below is deleted.** §3 and §4 are the record of what the hidden-destination
design cost. **Every figure is correct; none is live except where this table says so.**

---

### M-1 ⛔ Monero has no state, and AGC needs 15,000 accounts — this is the whole cost

> ### ✅ CLOSED 2026-08-28 — not solved, **dissolved.** Read this before the figures below.
>
> **Every number in M-1 is correct and none of it is live.** The `32·(n²+2n)` cost
> existed because §4.3 forbade consensus from naming the row it credited. **The founder
> withdrew that requirement** (`architecture.md` §4.3.1): a settlement **declares** its
> destination and consensus runs `treasury[c].balance += C_dem` — **one point addition,
> zero bytes of proof.**
>
> 📐 **The diagnosis in §1 stands and is worth re-reading with this in hand.** AGC still
> needs 15,000 balances on a chain with none; **what changed is that the chain is now
> allowed to say which one it touched.** *Monero's statelessness was never the expensive
> part — the obliviousness was.*

**What AGC requires** ([`city-treasury.md`](city-treasury.md) §3.3): a demurrage
peel-off must credit **one** city treasury, and no observer — including a full
node — may learn which one.

**What that costs on a stateless chain.** With no accounts, "credit Berlin
without saying Berlin" has to be expressed as a proof over the entire roster. The
reference construction (`reference/treasury/src/oblivious.rs`) updates **every**
treasury at once — the real one by the demurrage, all others by a commitment to
zero — plus a proof that exactly one update is nonzero:

> **32 · (n² + 2n)** bytes, `n` = the roster count.

`[MEASURED]` — `reference/treasury/examples/o1_cost.rs`, reproducing
[`roadmap.md`](roadmap.md) §1.3:

| n | prove | verify | wire |
|---:|---:|---:|---:|
| 200 | 5.5 s | 5.7 s | 1 MB |
| 400 | 23.9 s | 21.1 s | 4 MB |
| **15,000** | **~6.8–9.3 h** | **~6.2–8.2 h** | **7.201 GB** |

⛔ **That single term is 99.96% of an AGC transaction.** Against a 150 KB relay
ceiling it is **48,000× over**.

⚠️ **And the fixable half is not the expensive half.** A log-sized replacement
(Groth–Kohlweiss / Curve Trees) wins **~380,000× on verification** — ~8 h to
~78 ms — and is **floored on size** at the `n` update commitments: **480 KB per
transaction**, because those commitments are *the state update itself*, not part
of the proof. **3.1× the relay ceiling, 1.6× an entire block.** No proof system
removes them.

📐 **The transferable statement:** *on a chain with accounts, crediting one of
15,000 accounts costs one write. On a chain without accounts, it costs a proof
over all 15,000 — and the proof is the cheap part; the writes are the floor.*

---

### M-2 ⛔ Monero outputs are immutable in value; AGC's value changes with time

**Monero has no way to express "this coin is worth less than it was."** AGC's
workaround is structural and is the correct one available: don't decay the
output, **re-mint** it. Every output carries an epoch tag; demurrage accrues by
formula; the wallet self-sends roughly monthly to settle and re-stamp
([`architecture.md`](architecture.md) §3.1–3.2, the Wörgl stamp).

**That workaround is the single most expensive decision in the design, and its
cost is not obvious from where it is written.** Four consequences, three of them
already rated:

1. ⛔ **The UTXO cap.** Every output must be re-proved once per epoch, so
   verification multiplies across the **whole UTXO set** rather than across
   transaction volume. At the measured 75 ms/output floor and a budget of 10% of
   block time: ~~**~3.5M outputs**~~, against Monero's ~100M. `[MEASURED → COMPUTED]`
   ⛔ **RE-DERIVED 2026-08-28 — the 75 ms was the deleted membership proof. The cap is now
   throughput-bound: ≈1.29M wallets at one payment/wallet/month. See T-2.**
   ⚠️ **and that figure prices one proof per output when a transaction carries
   four.** ([`Block-size-constraints.md`](Block-size-constraints.md) §4.)
2. ⛔ **Forced exposure at cold start.** Under a full-chain membership proof an
   output's anonymity set grows retroactively, so Monero's cautious early user
   simply *does not transact* until the chain matures — a free, individually
   available defence. **AGC deletes it.** Auto-refresh converts *"avoid
   transacting during cold start"* into *"you cannot avoid transacting during cold
   start"* ([`FCMP-and-launch-anonymity.md`](FCMP-and-launch-anonymity.md) §8.1).
   *Chain youth is the background condition; demurrage is what turns it into
   forced exposure.*
3. ⚠️ **It fights Monero's decoy model on two axes.** Universal refresh distorts
   the decoy **age distribution** (**D-4**, `MED-HIGH`, rated *hard* to fix —
   it interacts with ring selection), and mandatory refresh is a behavioural
   **fingerprint** of timezone and wealth (**D-2**, `HIGH`).
   [`deanonymization-review.md`](deanonymization-review.md).
4. ⚠️ **It requires a proof Monero has no analogue for.** Because the ring hides
   which member is real, the demurrage owed must be bound to *the real member's*
   amount and age over a hidden ring, or a hoarder pads the ring with one fresh
   decoy and owes ~0 (`reference/spend-proof/`, [`city-treasury.md`](city-treasury.md) §3.1).

📐 **The honest reading: (1) is not Monero's fault — see §4 — but (2), (3) and (4)
are specifically the price of grafting time-varying value onto a fixed-amount,
decoy-based output model.**

---

### M-3 ⛔ The block budget is sized for a 2.13 KB transaction, and no version of AGC is one

> ### ✅ CLOSED 2026-08-28 — a fourth column, and it is the one that ships
>
> | | **+ BSC-4 (adopted)** |
> |---|---:|
> | Transaction total | **~2.46 KB** *(`Block-size-constraints.md` §7F.1)* |
> | vs Monero | **~1.1× – 1.6×** |
> | Fits the ~150 KB relay limit? | ✅ **yes, with three orders of magnitude to spare** |
> | Transactions per 300 KB block | **≈ 119** *(Monero: 137)* |
>
> ⚠️ **The throughput loss recorded below shrinks from severe to modest — it does not
> vanish.** An AGC transaction is a Monero transaction plus **three** tag commitments,
> three epoch tags, **a third output**, and a ring-scoped city binding. ⛔ *The first
> sweep wrote "does not arise"; that was the stale 2.2 KB figure talking.*

Three columns, and conflating the middle with the right is how this was got wrong
twice ([`Block-size-constraints.md`](Block-size-constraints.md) §3):

| | Prototype `[MEASURED]` | Log-sized proof **alone** `[PAPER]` | **+ candidate D** `[CANDIDATE]` |
|---|---:|---:|---:|
| Transaction total | **~7.204 GB** | ⛔ **~494 KB** | **~5.1 – 13.8 KB** |
| vs Monero | ~3,300,000× | ⛔ **~231×** | ~2.4× – 6.3× |
| Fits the ~150 KB relay limit? | ⛔ no | ⛔ **no — 3.3× over** | ✅ yes |
| Transactions per 300 KB block | ⛔ none — one tx spans ~24,000 blocks | ⛔ none — one tx spans 1.6 blocks | 21 – 58 *(Monero: 137)* |

⛔ **The middle column is the plan of record and it does not ship.** This is the
sharpest single statement of the problem: **AGC's funded, sequenced, critical-path
cryptography research (W1) succeeding completely still leaves a transaction that
cannot be relayed.**

✅ **One result in AGC's favour, and it is worth knowing.** *Under candidate D
block size does not change* — a block is 300 KB whatever it carries. What AGC
loses is **throughput**, 21–58 transactions against 137, not storage. Full-chain
growth is **78.8 GB/yr, identical to Monero's.** ⛔ *So "AGC blocks would be huge"
is the wrong worry; "an AGC block carries between a seventh and a half of the
economic activity" is the right one.*

---

### M-4 ⚠️ The cryptography AGC needs is Monero's unshipped roadmap

[`architecture.md`](architecture.md) §10.1 forked **pre-FCMP++** stable, on the
stated ground that *"AGC's design does not depend on FCMP++."*

⚠️ **That sentence is true of the consensus design and is becoming untrue of the
cryptography.** W1's leading candidate is **Curve Trees**, whose one named blocker
is that it needs a **2-cycle of elliptic curves and Ristretto has no partner**.
**FCMP++ is itself a Curve-Trees construction** — so Monero must build that cycle
to ship it, and AGC would inherit it with the planned upstream merge.
`[from the literature; NOT verified against Monero's source. This repository names no curves.]`

| Path | What it costs |
|---|---|
| **Build the cycle in AGC** | An integration cost **you control** — a second curve in a stack that is otherwise entirely curve25519, designed and reviewed by AGC |
| **Wait for FCMP++ and inherit it** | No integration cost. ⛔ **But G7 becomes blocked on Monero's timeline** — *"well under half complete, with critical PRs still Draft"* |

⛔ **The second path makes §10.1's independence claim false.** *An integration cost
you control, traded for a dependency you do not — a different risk, not obviously
a smaller one.* ⬜ **NOT DECIDED.**

📐 **This is the mismatch most specific to forking rather than building:** AGC's
critical path now runs through a component of *another project's* unshipped
release.

---

### M-5 ⚠️ The C++ base fights AGC's arithmetic — real friction, lowest severity

Recorded because it is a genuine cost of this base and is easy to under-price,
not because it is decisive.

- **AGC's counters must be `u128`; Monero's serialization machinery is `u64`.**
  Cumulative inflow and outflow are *flows*, not stocks — the same coins are
  demurraged monthly forever — so a dominant city **wraps a `u64` counter in
  ~34 years** and the published balance becomes meaningless. But a `u128` must be
  written as **two `u64` halves through Monero's existing varint / `SWAP64LE`
  machinery**: `write_varint`'s `std::is_integral` gate silently changes answer
  between `-std=gnu++` and strict `-std=c++`, and `unsigned __int128` does not
  exist on MSVC ([`architecture.md`](architecture.md) §15).
- ⛔ **Widening invalidates guards that depended on the old width.**
  `already_generated_coins` must stay `u64` capped at `MONEY_SUPPLY`, because that
  cap is what stops `MONEY_SUPPLY − already_generated_coins` wrapping and resetting
  the block reward to the **genesis rate of 35,184.37 AGC/block — 58.64× the tail,
  permanently.**
- ⚠️ **Three copies of the consensus math, and they have drifted.**
  `reference/demurrage-core/` → `node/agc/` → (`overlay.sh`) → `node/monero/`, the
  last gitignored. `ATOMIC_UNITS_PER_COIN` is **stale at 12 decimals** in the tree
  that would build ([`roadmap.md`](roadmap.md) §0.2). **The well-engineered path
  guards the display constants; a bare `cp` loop carries the consensus arithmetic.**

📐 **The transferable point: forking a mature C++ consensus chain while
prototyping in Rust buys proven code and pays for it in a mirror that must be
maintained by hand.** That is a real, recurring tax — and it is the *cheapest* of
the five.

---

## 4. ⛔ What is NOT Monero's fault — the four walls that travel

> ### ⚠️ 2026-08-28 — **T-4 closed, and the distinction matters more than the count**
>
> **T-4 was closed by AGC changing its own requirement, NOT by a change of base**
> (`architecture.md` §4.3.1). ✅ **So §4's claim is untouched and was in fact
> vindicated:** a different framework would still not have moved T-4 — **only a
> different requirement did.**
>
> ⛔ **T-1, T-2 and T-3 are exactly where they were.** Read "four walls" below as **four
> walls a change of base does not move**, of which **one has since been dismantled from
> the inside.** *That is the strongest available argument for §7's verdict, not against
> it.*

**This section is why the document exists.** A move is only worth costing if it
moves the walls. **These four do not move.**

### T-1 📐 Consensus cannot control money it cannot see, and every proposal to let it try names a holder

**Five independent instances in this repository, each reached from a different
direction:**

| | Where |
|---|---|
| The Foundation's custody trilemma | [`Foundation-as-a-mechanism.md`](Foundation-as-a-mechanism.md) |
| FCMP dummy-churn's key-custody trilemma | [`FCMP-and-launch-anonymity.md`](FCMP-and-launch-anonymity.md) §7.2 |
| Option B's view-key trilemma | [`Block-size-constraints.md`](Block-size-constraints.md) §7B |
| Candidate D's window-close claimant (D.4c) | [`Block-size-constraints.md`](Block-size-constraints.md) §7D.4 |
| O-2's unopenable outflow bound, before it was dissolved by publishing | [`city-treasury.md`](city-treasury.md) §5.2 |

⛔ **This is a property of private accounting, not of Monero.** Any base chain that
hides amounts meets it at the same place; any base chain that does not hide them
has already lost §4.2's requirement. **A different framework changes the syntax of
the wall, not the wall.**

### T-2 ⛔ The UTXO cap is a demurrage property

> ⬜ **2026-08-28 — scaling beyond the L1 is recorded separately:**
> [`L2-layer-considerations.md`](L2-layer-considerations.md). ⛔ **Nothing there is a
> decision.** Its one finding that belongs here: **an L2 helps AGC only if it reduces
> the number of OUTPUTS that must be refreshed each epoch — batching transactions alone
> buys almost nothing**, because throughput was never what binds.

> ### ⚠️ Added 2026-08-28 — **what the output cap means in wallets, and in cities**
>
> ⛔ **READ THE RE-DERIVATION BELOW FIRST. The `3.5M` and `1.75M` in this block are the
> SUPERSEDED figures**, kept because the *method* (÷2 for Monero's two-output minimum,
> ÷15,000 for the roster) is unchanged and still the right way to read the cap.
> ✅ **The live numbers are the curve: ≈1.29M wallets at one payment/wallet/month.**
>
> **The founder asked what the transaction-shape decision costs in computation. It costs
> almost nothing per block. This is where the cost actually lives, and the translation
> below had never been written down.**
>
> **An output is a coin, not a person.** `node/monero/src/cryptonote_core/blockchain.cpp:3263`
> — **verified in the source** — rejects any transaction with fewer than two outputs, so
> **a wallet holds at least two outputs in steady state.**
>
> | | | |
> |---|---:|---|
> | ~~Output cap~~ **superseded** | ~~**~3.5M**~~ | ⛔ *verification-bound on a deleted proof* |
> | ÷ **2 outputs per wallet, minimum** | ~~**≈ 1.75M wallets**~~ → ✅ **≈1.29M** | ⚠️ **an upper bound** — an active wallet holds more than two |
> | ÷ 15,000 roster cities | ~~≈ 117~~ → ✅ **≈ 86 wallets per city** | ⛔ **an AVERAGE under even spread, never a per-city limit** |
>
> ⚠️ **Read the third row carefully.** The cap is **global**, not allocated per city.
> Real adoption is lumpy: one city could hold 50,000 wallets while thousands hold none.
> **117 is what even spread would give, and it is an illustration of scale, not a rule.**
>
> ⛔ **The honest headline is the second row: AGC can carry on the order of 1.75 million
> concurrent wallets, and that is an optimistic bound.** Against a roster of cities whose
> entry threshold is 40,000 people.
>
> 📐 **Nothing in the 2026-08-28 decision caused this** — it is T-2 plus an inherited
> consensus rule, both older than that decision, and **T-2 is a demurrage property no
> base chain and no proof system removes.** *It is stated here because "3.5M outputs" is
> abstract and "1.75M wallets" is not.*

> ### ∎ RE-DERIVED 2026-08-28 by the Cryptographer — **the 3.5M figure is obsolete, and the constraint has FLIPPED**
>
> ⛔ **The `~3.5M outputs` cap quoted throughout this corpus was VERIFICATION-bound on a
> measured floor of 75 ms/output — and that 75 ms was the 937 KB city-tag membership
> proof, which `architecture.md` §4.3.1 deleted this morning.** The number outlived the
> construction it was measured on. *It had been re-quoted several times the same day,
> including by me.*
>
> #### 1. Verification, rebuilt from components `[COMPUTED @ 5 µs/term — the repo-anchored dalek multiexp rate; NOT measured]`
>
> | | Terms |
> |---|---:|
> | CLSAG, 2 inputs × ring 16 × (4 mults on `L` + 4 on `R`) at **four** aggregated statements | 256 |
> | Bulletproofs+ over 4 padded values | 528 |
> | **Total** | **784 → ≈ 3.9 ms per transaction** |
>
> At a **10% of block-time** budget: **≈3,061 tx/block verifiable.**
>
> #### 2. Throughput
>
> **300 KB ÷ 2,516 B = ≈119 tx/block.**
>
> #### 3. ⛔ Therefore the constraint has flipped
>
> > ⛔ ***Verification now has ~26× headroom over throughput. BYTES BIND, not verification.***
>
> **`Block-size-constraints.md`'s headline — *"bytes are not the binding constraint,
> verification is"* — was true of the design with the membership proof in it. It is no
> longer true.** ⚠️ **The result is robust:** even if the 3.9 ms is wrong by **10×**,
> verification still allows ~306 tx/block against the 119 that fit.
>
> #### 4. ⚠️ And yet the cap barely moves — because throughput was waiting behind it
>
> **The cap is no longer a single number. It is a trade-off curve between how many
> wallets exist and how often they transact**, because refresh and commerce compete for
> the same block space. With `φ` = the share of block space left for refresh:
>
> | Real payments per wallet per month | `φ` | **Wallets** | Outputs |
> |---:|---:|---:|---:|
> | 0 *(refresh only — not a viable chain)* | 1.00 | **2.58M** | 5.15M |
> | **1** | 0.50 | **1.29M** | 2.58M |
> | 2 | 0.33 | **859,000** | 1.72M |
> | 5 | 0.17 | **429,000** | 859,000 |
> | 10 | 0.09 | **234,000** | 468,000 |
>
> ✅ **Cross-check:** this reproduces the independent traffic derivation in
> [`L2-layer-considerations.md`](L2-layer-considerations.md) §2.2 (~1.2M wallets at 1
> payment/month, ~410k at 5) **to within rounding.** *Two derivations from different
> directions agreeing is the only reason to trust either.*
>
> 📐 **So the honest headline is not "the cap went up."** The old number was
> **1.75M wallets**; the new one is **1.29M at one payment per wallet per month.**
> ***Removing the verification wall revealed a throughput wall standing right behind it.***
> **That is the fourth time this project has removed a constraint and found another at
> almost the same height.**
>
> #### 5. ✅ Two things that DID change, and both are useful
>
> 1. ⛔ **The cap is now LINEAR IN TRANSACTION SIZE.** Under the old model, bytes and
>    verification were independent — shrinking a transaction did nothing for the cap.
>    ***Now shrinking the transaction raises the cap proportionally.*** **Transaction
>    size and the UTXO cap became the same problem**, and that is a lever the project
>    did not previously have.
> 2. ✅ **Verification headroom is ~26×, so future proof work is nearly free.** Adding
>    statements to the CLSAG aggregation costs **bytes, not time.** *This is what makes
>    the linear-plus-one spend proof affordable.*
>
> #### 6. ⛔ What has NOT changed
>
> **T-2's principle is untouched: the per-epoch refresh multiplies work across the whole
> UTXO set, and no proof system or base chain removes it.** *Only the number, and which
> resource it is denominated in, have moved.* **AGC remains a smaller chain than Monero
> by construction.**
>
> ### ⚠️ Added 2026-08-28 — **and the same finding in gigabytes, which is the unit node operators use**
>
> ⛔ **Chain growth is bounded by BLOCK WEIGHT, not by transaction size.** A block is
> **300 KB whatever it carries**; larger transactions do not grow the chain faster, they
> **fit fewer transactions into it.**
>
> | | |
> |---|---:|
> | Per day | 720 blocks × 300 KB = **216 MB** |
> | Per year, saturated | **78.8 GB** |
> | **vs Monero** | ✅ **identical** |
> | **1 GB of chain** | **≈ 397,000 transactions ≈ 4.6 days** |
>
> *Cross-check `[COMPUTED]`: 119 tx/block × 720 × 365 = 31.3M tx/yr × 2,516 B = **78.7
> GB**. Two independent derivations agreeing is the only reason to trust either — and
> note the total is **invariant**: bigger transactions mean fewer of them, and the chain
> still grows at block weight.*
>
> ✅ **This is the one genuinely favourable result in the whole block-size analysis, and
> it survives the 2026-08-28 decision intact: AGC is not a heavier chain to STORE than
> Monero.** What it loses is throughput — ~119 tx/block against 137.
>
> ⚠️ **78.8 GB/yr is the ceiling, not the starting condition.** Blocks are only full if
> there is traffic to fill them. **At 50,000 wallets the mandatory refresh generates
> ~1,667 tx/day ≈ 3.9 MB/day ≈ 1.4 GB/year.**
>
> ### ⛔ And the uncomfortable version of the same number
>
> At the UTXO cap, **~71% of all transactions are mandatory refresh** (§2.2 of
> [`L2-layer-considerations.md`](L2-layer-considerations.md)). Therefore:
>
> > ⛔ **≈ 56 GB per year of a saturated AGC chain is housekeeping** — coins re-stamping
> > themselves so that demurrage stays enforceable.
>
> 📐 **That is T-2 expressed in the unit an operator actually feels**, and it is the
> strongest quantitative argument for a second layer that this project has produced:
> ***pooling does not merely save UTXO slots — it deletes most of the chain's storage
> growth as well.*** `[COMPUTED 2026-08-28]`

Stated once more because it is the most misattributed number in the project: the
per-epoch refresh multiplies verification across every output that exists. **No
membership proof removes it. No base chain removes it.** Only a change to the
refresh rule would — *and that rule is what makes demurrage enforceable at all.*
**AGC will be a smaller chain than Monero by construction; that is survivable, and
it is not fixable.**

### T-3 📐 The cost parameter is always the roster cardinality, never the encoding

The founder's compact 8/16-bit city index was rejected for saving **exactly zero bytes**:
`CityId` is already a `u64` committed into a **32-byte Pedersen commitment whose
size is independent of the value committed**. The 937 KB is `2·N·32`; the deposit
is `32·(n² + 2n)`. **Neither has any term in identifier width.**
([`Block-size-constraints.md`](Block-size-constraints.md) §7A.)

⚠️ **True of CDS, Groth–Kohlweiss, Curve Trees and O-1 alike — because everything
expensive here is a proof *over the set*, never a record of the element.** A
different chain with a different serialization changes nothing.

### T-4 ⛔ Composition, not any individual proof, is the unstarted research

> ### ⚠️ MOSTLY CLOSED 2026-08-28 — **the fourth wall was the one that could be walked around**
>
> T-4 is three proofs whose witnesses are chosen independently: **π** the ring index,
> **j** the roster index, **t** the treasury index. **Under `architecture.md` §4.3.1,
> `j` and `t` are the same public integer and consensus compares them directly.**
> ⛔ **The Berlin-tag-credits-Tokyo demonstration becomes impossible by inspection
> rather than by cryptography.**
>
> ⬜ **What remains is one binding, and it is real:** the declared index must equal
> **the real ring member's** committed tag — a conjunction over the **ring (16)**, not
> the roster. ✅ **CONSTRUCTION SETTLED 2026-08-28** — it folds into CLSAG as a third aggregated statement (a commitment to zero over `G`, the same species CLSAG already aggregates) for **`+32 B per input` and zero extra responses**: `architecture.md` **§4.3.4**. ⛔ **The SECURITY PROOF is not settled** — CLSAG is proved for two aggregated statements, not three. **G7 item, not an afternoon.** *The composition question did not vanish; it shrank from
> three-way over 15,000 to two-way over 16 — and then the two-way turned out to be a
> statement CLSAG was already built to absorb.*
>
> 📐 **So §4's headline is now "three walls and a half," and the half that moved is the
> only one that was ever about AGC's own construction rather than about physics.**

Three research-grade proofs, **no shared witness** ([`roadmap.md`](roadmap.md) §1.2):

| Proof | Proves | Witness |
|---|---|---|
| `spend-proof` | demurrage matches the **real ring member's** amount and age | ring index π |
| `city-tag/membership` | the tag commits to **some** roster city | roster index j |
| `treasury/oblivious` | **exactly one** treasury is credited | treasury index t |

π, j and t are chosen **independently by the prover**. Demonstrated and accepted:
a tag committing to **Berlin**, with a valid membership proof, credits **Tokyo**
([`roadmap.md`](roadmap.md) §1.1). ⛔ **Each proof is correct in isolation and none
is finished as a component of AGC.** *That is a fact about AGC's own construction;
it is identical on every base chain.*

---

## 5. ✅ Monero benefits — what AGC gets for free, and the supply decision it did not have to make

> **Added 2026-08-28 at the founder's request.** Four sections have priced what Monero
> costs. **This one prices what it gives** — at the same standard of evidence, and
> in the same file, because §6's scorecard is only honest if the wins are counted
> alongside the losses. ⛔ **It reverses no finding in §0–§4.** §5.4 says so
> explicitly, so this section cannot be quoted against them.

### 5.1 ⭐ The money supply: an 18.4B ceiling and a perpetual tail, inherited whole

**AGC did not design an emission schedule. It adopted a deployed one and changed
two constants** ([`architecture.md`](architecture.md) §10.0):

| | Monero | AGC | Changed? |
|---|---|---|---|
| `MONEY_SUPPLY` | `(uint64_t)(-1)` — 18,446,744,073,709,551,615 atomic | **the same integer** | ✅ inherited |
| Decimals | 12 → reads **18,446,744 XMR** | 9 → reads **18,446,744,073 AGC** | ⚠️ **changed** — display only, no ratio moved |
| `FINAL_SUBSIDY_PER_MINUTE` | `3e11` atomic → **0.6 XMR/block** | **the same integer** → **600 AGC/block** | ✅ inherited |
| Reward rule | `(MONEY_SUPPLY − already_generated) >> k` | **the same rule** | ✅ inherited |
| `EMISSION_SPEED_FACTOR_PER_MINUTE` | 20 | **21** — main curve exhausts **year 15** | ⚠️ **changed** (§10.5, 2026-08-20) |

📐 **The benefit stated precisely.** Geometric decay onto a **flat, perpetual
floor** is the only emission schedule with a decade of adversarial operation behind
it, and it answers the question every fixed-cap chain still has open: *who pays for
security after the subsidy ends.* **AGC got a perpetual security budget without
having to argue one into existence** — for the price of a decimal point and one
timing constant, neither of them ratio-bearing.

✅ **And the inherited tail did a second job nobody had to pay for.** [`Earth`](Earth-as-a-mechanism.md)
— `X`, the permanent equal mint — is defined as *"an amount equal in value to tail
emission"*: **157,680,000 AGC/yr**, from `600 × 262,800`. **So Monero's
`FINAL_SUBSIDY_PER_MINUTE` sizes both the perpetual security budget and AGC's
largest recurring civic parameter.** *The number was adopted, not chosen — which is
why it is defensible without an economic argument AGC would otherwise have had to
win.*

#### ⚠️ Three edges, stated at the same volume as the benefit

1. ⚠️ **18.4 billion is a type artifact, not an economic choice.** `(uint64_t)(-1)`
   is the entire numeric range; where the decimal point sits decides whether it
   reads as 18.4 million or 18.4 billion. Bitcoin uses `int64` with a 21M cap —
   **0.023% of its range**, a deliberate figure. Monero spends **100%** of its
   range, and AGC keeps the artifact and redenominates it. ⛔ **G9's disclosure must
   say so plainly rather than let 18.4B read as a designed cap**
   ([`architecture.md`](architecture.md) §10.0).
2. ⛔ **The ceiling binds ONE of three streams — it is not AGC's supply cap.** Two
   corrections live inside that one sentence:
   - **The main curve does not mint 18.4B; it mints 17,817,599,005** and freezes
     there at year 15. The flat 600/block floor intercepts the geometric decay with
     **629,145,600 AGC (3.41%) still un-minted**. `[COMPUTED — closed form and
     block-by-block simulation agree to one block's rounding]`
   - **Earth and Fire mint *alongside*, outside `already_generated_coins`**
     ([`Earth-as-a-mechanism.md`](Earth-as-a-mechanism.md) §6), so **the coins in
     existence outrun the `MONEY_SUPPLY` ceiling roughly five years earlier than the
     curve alone would.** Total supply is **341.05B by year 1000**, not 18.4B.

   📐 ***"An 18.4 billion cap" is true of the miner curve and false of AGC.*** Both
   halves must travel together or the sentence misleads.
3. ⛔ **The benefit and M-5's trap are the same field.** `already_generated_coins`
   must stay `u64` capped at `MONEY_SUPPLY`, because that cap is what stops
   `MONEY_SUPPLY − already_generated_coins` wrapping and resetting the reward to the
   **genesis rate of 35,184.37 AGC/block — 58.64× the tail, permanently** (§3 M-5).
   *Inheriting the schedule means inheriting the guard that makes it safe, and the
   guard is what forbids the obvious widening.*

### 5.2 🜃🜂 The three sources of created money — and why two of them compose for free

**AGC has exactly three supply-creating mechanisms.** Everything else — Water, Air,
demurrage — **moves coins that already exist.**

| Source | Who receives | Amount | Relation to Monero's emission |
|---|---|---|---|
| **Miner emission** — main curve + tail | **miners, 100% of the block reward** | 17.82B once, then **157,680,000/yr forever** | ✅ **Monero's own, unchanged** |
| **🜃 [Earth](Earth-as-a-mechanism.md)** (`X`) | **all ~15,000 roster cities, equally, unconditionally** — 10,512 AGC/city/yr | **157,680,000/yr forever** | **minted alongside**; *sized from* the tail |
| **🜂 [Fire](Fire-as-a-mechanism-for-Foundation.md)** | the **Foundation** — an entity, not a city | **50,000,000 every 5 years** (~10M/yr avg); balance pays 0.5%/mo demurrage and **converges to ≈142.5M**, residue decaying **back to miners** | **minted alongside** |

📐 **Why minting alongside composes at all is a Monero property, and it is worth
naming.** `base_reward` is a **pure function of one scalar**,
`already_generated_coins`. **A mint that does not touch that field cannot perturb
the curve** — so Earth and Fire are additive *by construction*, and **"miners keep
100% of what they mine"** survives both. ⚠️ **Contrast with what did not survive:**
`s`, the bootstrap subsidy, was cut **out of** the block reward and was **removed
2026-08-21** — *an emission that redirects has to be argued for; one that mints
alongside only has to be disclosed.*

**Long-run composition** `[COMPUTED — block-by-block at factor 21,`
[`economy-design-diagram.md`](economy-design-diagram.md) `§2.1]`:

| Year 1000, of 341.05B minted | Share |
|---|---:|
| Main curve *(miners, one-time)* | 5.22% |
| Tail *(miners, flat forever)* | 45.61% |
| `X` — Earth *(cities, flat forever)* | 46.23% |
| Fire *(Foundation, ~98.6% of it reaching miners as residue)* | 2.93% |

✅ **Where the money ends up, miners hold ≈53.7%** — a majority, and it rests on the
one-time 17.82B *plus* Fire's residue, not on the main curve alone.

> ⚠️ **Flagged, not fixed:** [`economy-design-diagram.md`](economy-design-diagram.md)
> §2.1's *second* table (Year 100 / 250 / 500 / 1000 shares) is **pre-Fire** — its
> year-1000 column sums to 100% over a **331.05B** total, contradicting the
> Fire-inclusive prose directly above it. **The prose was re-derived 2026-08-22 and
> the table under it was not.** *Exactly the failure mode this corpus keeps
> producing: content updated, the artifact beneath it left stale.*

### 5.3 The rest of the inheritance, briefly — so §6 is scored honestly

Each of these is a line in §6's scorecard that a replacement base would have to pay
for from scratch — [`architecture.md`](architecture.md) §2's *"inherited for free"*
list and §10.2:

| | What it gives | Where it shows up in this document |
|---|---|---|
| **Mandatory, default-on privacy** + **a decade-audited production consensus** | the two reasons forking beat building | **B-3 and B-6** — §6 scores them, and they are *not* cheap to replace |
| **RingCT + Bulletproofs+** | a 2-in/2-out transaction in **2,185 B** | §2's budget is itself a gift. ⛔ *AGC's own proofs are what break it, not Monero's* |
| **Dynamic block weight + penalty** | a block is 300 KB whatever it carries | ✅ §3 M-3's one favourable result: ~~under candidate D~~ **under the adopted design (§3.1)** block size does not change, and growth is **78.8 GB/yr, identical to Monero's**. ⚠️ *2026-08-28: throughput loss shrinks to modest — ~119 tx/block against Monero's 137 (§7F.1)* |
| **RandomX (CPU mining, ASIC-resistant)** | keeps the miner set from concentrating into a few industrial farms in a few countries | 📐 **the purpose-level one:** AGC asserts *every place on Earth is valued the same*, and an emission whose recipients are geographically concentrated argues against it. `[my derivation — purpose-level, NOT measured]` |
| **120 s blocks + checkpointing** (§10.2) | deep-reorg defence **regardless of hashrate** | this is what made *"Fire must serve the miners' interest"* unnecessary as an argument — minting more of a currency with no price buys no hashrate |
| Stealth addresses · ring signatures · Dandelion++ · key images | the privacy floor AGC's mechanisms sit on | assumed everywhere above; costed nowhere, because it cost nothing |

### 5.4 ⛔ What the benefits do NOT do

**Symmetric to §4, and the reason this section is safe to add.**

- ⛔ **No item above closes M-1, M-2 or M-3.** *Adopting an emission schedule is
  free; the per-city accounting law is not.* Monero gave AGC everything that is a
  **currency** property and nothing that is an **accounting** property — which is
  §1's diagnosis restated from the other side.
- ⛔ **None of them moves T-1…T-4 either.** The walls that travel are indifferent to
  what the base chain gives, exactly as they are indifferent to what it costs.
- 📐 **The honest shape of the ledger:** *Monero handed AGC a finished monetary
  policy and an unfinished accounting model. The first is why AGC's economy could
  be specified in months; the second is why its cryptography is measured in
  gigabytes.*

---

## 6. What a replacement base would have to provide

> ### 🔴 THE SCORECARD INVERTED 2026-08-28 — **a change of base now offers nothing and costs everything**
>
> **The founder asked whether the ~1.3–2.5M wallet ceiling means Monero should be rejected.**
> ⛔ **It means the opposite, and this table is why.**
>
> | | What it would have won | **After 2026-08-28** |
> |---|---|---|
> | **B-1** — programmable state over hidden values | *"Removes M-1 entirely. **The single largest win available from any change of base**"* | ⛔ **M-1 CLOSED — by a requirements change, ON MONERO** |
> | **B-2** — a native 2-cycle of curves | removes M-4's dependency and W1's blocker | ⛔ **M-4 DE-FANGED — W1 left the critical path** |
> | **B-5** — a relay budget 10× above 150 KB | removes M-3 | ⛔ **M-3 CLOSED — 2,516 B, three orders of headroom** |
> | **B-3** — mandatory, default-on privacy | *what Monero already gives* | ✅ **UNTOUCHED, and still not cheap to replace** |
> | **B-4** — hidden amounts bound to age | *what Monero already gives* | ✅ **UNTOUCHED** |
> | **B-6** — an audited production privacy chain | *what Monero already gives* | ✅ **UNTOUCHED** |
>
> > 🔴 ***All three wins a new base offered are gone. The two things Monero uniquely gives
> > are untouched.***
>
> #### ⛔ And T-2 stopped being an assertion and became arithmetic
>
> **To serve two billion wallets under monthly refresh you need ⛔ 771 transactions per
> second, sustained, forever — for housekeeping alone**, before any commerce.
>
> | Chain | Throughput | Reaches it? |
> |---|---:|---|
> | **Monero** | ~1.1 tx/s | ⛔ no |
> | Bitcoin | ~7 tx/s | ⛔ no |
> | Ethereum | ~15–30 tx/s | ⛔ no — **and no privacy** |
> | a hypothetical **100× Monero** | ~110 tx/s | ⛔ **still 7× short** |
> | **required** | **771 tx/s** | ⛔ **no public chain does this sustained** |
>
> 📐 ***No base chain reaches two billion under mandatory refresh. The L2 is required
> regardless of what AGC is built on*** — which is **T-2**, *"the UTXO cap is a demurrage
> property; no base chain removes it,"* **now with a number attached.**
>
> ⚠️ **The one caveat, stated honestly:** *if a base chain ever existed with **native cheap
> private state AND ~1,000 tx/s**, B-1 would return and this changes.* ⛔ **No such chain
> exists, and the two properties are in tension by construction — privacy costs bytes, and
> bytes are throughput.**
>
> 📐 ***§8's closing warning asked that "Monero was the problem" never become this
> project's explanation. The fourth wall's number is 771 tx/s, and no chain on Earth
> clears it.***

Stated as a shopping list so any candidate can be scored rather than argued about.
**Nothing here endorses looking; it makes looking cheap if the founder chooses to.**

| # | Requirement | Why, and what it kills if absent |
|---|---|---|
| **B-1** | **Programmable consensus state over hidden values** — 15,000 balances the chain maintains but cannot attribute | Removes M-1 entirely. This is the single largest win available from any change of base |
| **B-2** | **A native 2-cycle of curves** (or a proof system that needs none) | Removes M-4's dependency on Monero's timeline and W1's named blocker in one move |
| **B-3** | **Mandatory, base-layer, default-on privacy** | [`architecture.md`](architecture.md) §2's stated reason for rejecting Firo. An opt-in privacy layer makes the AGC user the marked minority |
| **B-4** | **Hidden amounts with an enforceable arithmetic relation to age** | M-2. Without it, demurrage is again expressible only as re-minting, and the cap and forced exposure return unchanged |
| **B-5** | **A relay budget an order of magnitude above 150 KB**, or acceptance of candidate D | Without one of the two, M-3 reappears at whatever the new ceiling is |
| **B-6** | **A production-grade, audited, actively maintained privacy chain** | The reason forking beat building. **Any candidate that fails this trades a measured cost for an unmeasured one** |

⚠️ **Score honestly: B-1 and B-2 are the wins. B-3 and B-6 together are what
Monero already gives, and they are not cheap to replace.** The four walls of §4
score zero on every candidate, because they are not framework properties. ⚠️ **Still
true after 2026-08-28: T-4 was closed by a requirements change, so it would have scored
zero on every candidate too.**

---

## 7. ⬜ The honest verdict

> ### ⚠️ REWRITTEN IN EFFECT BY THE 2026-08-28 DECISION — read §3.1 alongside this
>
> The three bullets under *"What the evidence supports"* were true of the
> hidden-destination design and are now **historical**. ✅ **AGC as constructed on
> 2026-08-28 fits inside Monero's budget at ~2.46 KB** (§7F.1).
>
> ⛔ **Everything under *"What the evidence does NOT support"* is UNCHANGED and is the
> part that matters more than ever.** A different base still fixes nothing: **T-1, T-2
> and T-3 stayed exactly where they were**, and the project's largest live mismatch is
> **M-2 — demurrage — which is AGC's own.**

**What the evidence supports, without qualification:**

- ⛔ **AGC as constructed does not run inside Monero's budget.** `[MEASURED]` 7.2 GB
  against 150 KB is not a tuning problem.
- ⛔ **The plan of record does not either.** `[MEASURED + COMPUTED]` W1 succeeding
  completely leaves ~494 KB, 3.3× over.
- ⚠️ **Five real framework mismatches exist** (§3), of which **M-1 and M-2 are
  structural and severe**, M-3 is their consequence, M-4 is a scheduling
  dependency, M-5 is friction.

**What the evidence does NOT support:**

- ⛔ **That a different base fixes it.** Three of the four hardest problems in the
  project — the accounting law, the UTXO cap, the unstarted composition — are
  **framework-independent** (§4). A move pays a large, certain cost to remove M-1
  and M-2 while leaving T-1…T-4 exactly where they are.
- ⛔ **That the Monero decision was wrong when it was made.** [`architecture.md`](architecture.md)
  §2's four reasons are all still true. What was not visible in that analysis is
  that **the property making demurrage-on-dormancy natural — no visible balances —
  is the same property making a per-city treasury expensive.** *One decision, two
  consequences, and only the first was costed.*

**And the fact that decides the shape of the next move:**

> ⚠️ **OVERTAKEN 2026-08-28, and by something smaller than candidate D.** The move that
> was actually made needs **no new cryptography at all**: The founder withdrew the
> hidden-destination requirement (`architecture.md` §4.3.1). **~2.46 KB, not ~5.1 KB;
> milliseconds, not ~78–312 ms; and no open construction item of D's kind.**
> 📐 *The paragraph below was right that the problem had become small. It was one step
> too conservative about how small.*

⬜ **Candidate D needs no change of base.** It collapses the transaction to
**~5.1 KB** and verification to **~78–312 ms**, replacing O-1's per-transaction
`n`-wide update vector with **one 32-byte accumulator** and per-city NUMS
generators, so the cities separate themselves by point addition — Mimblewimble's
kernel shape. **One open item stands in front of it: D.4a — can the per-deposit
proofs aggregate non-interactively when the Fiat–Shamir challenge must be fixed at
deposit time but the statement depends on the window's final contents?**

> 📐 **D has done something no other option did: it moved the unsolved part.** The
> question is no longer *"how do we route privately at all"* — it is one
> aggregation question, with the size and verification costs already collapsed on
> the assumption that it resolves. **That is the smallest the problem has ever
> been**, and it is smaller than the problem of adopting a new base.

---

## 8. ⬜ What would settle it, in order

> ### ✅ 2026-08-28 — items 1–3 and 5 are RESOLVED OR MOOT. The live list is at the bottom.

1. ~~**Answer D.4a.**~~ ⛔ **MOOT.** *"If it resolves, §3's M-1 and M-3 both close without
   leaving Monero and this document becomes a historical record"* — **they closed, by
   another route, eight hours after this line was written.** D.4a blocks nothing;
   candidate D is preserved as a construction, not a plan
   ([`Block-size-constraints.md`](Block-size-constraints.md) §7D).
2. ⚠️ **Measure Curve Trees at N = 15,000** — ⛔ **DEPRIORITISED, not cancelled.** It is
   no longer *"the number that matters most in this project"*, because nothing on the
   treasury path is parameterised by `n` any more. It may still be wanted for the spend
   proof and R9. §3's right-hand column remains a `[PAPER]` bound at 2^40, not a result.
3. ⚠️ **Decide M-4 deliberately** — build the curve cycle, or accept the dependency on
   Monero's release. **Still open, and much less urgent**: G7 is no longer blocked on it.
   ⛔ *Recorded as undecided in [`architecture.md`](architecture.md) §10.1 so it is chosen
   rather than discovered.*
4. **Close T-4's composition** before the proofs are replaced, *not after*, or the
   join gets built twice ([`roadmap.md`](roadmap.md) §1.1).
5. ~~**Only then**, if D.4a fails, score §6's list against real candidates~~ — ⛔ **MOOT.**
   **No change of base is under consideration.** §6's scorecard stays as the tool for
   scoring one if it ever is.

---

### ⬜ The live list, as of 2026-08-28

1. ✅ **ANSWERED 2026-08-28 — the construction.** It folds into CLSAG as a third
   aggregated statement, **`+32 B per input`, zero extra responses**
   (`architecture.md` §4.3.4). ⛔ **NOW: get the three-component aggregation PROVED.**
   *I called this "an afternoon" repeatedly and I was wrong — the engineering was an
   afternoon; the proof is a **G7 item**.* ⛔ **And three implementation requirements
   ship with it, one of them chain-breaking if missed (cofactor-clear `D_T`).**
2. ⛔ **Implement the uniform three-output shape** (`architecture.md` §4.3.3). A spec
   change, not a research question, and the design is violating **F-6** until it lands.
3. ⛔ **Specify small-city pooling for the routing tag** — the same grouping §5.5 already
   applies to the counters ([`city-treasury.md`](city-treasury.md) §2.1, §4.2).
4. ⬜ **G14 — the outflow side is still open.** *Which treasury a payout debited* is NOT
   decided by BSC-4.
5. ⛔ **T-2 stands, unfixable, and is now the binding constraint on AGC's scale.**

> ⛔ **The one thing this document asks not to happen:** that "Monero was the
> problem" becomes the project's explanation, and the four walls of §4 are
> rediscovered on the next base at the same price. **They were never Monero's.**
>
> ✅ **2026-08-28 makes this warning sharper, not weaker.** The largest cost in the
> project was removed **without touching the base chain at all** — by withdrawing one
> requirement. ***The thing that was expensive was a decision AGC had made, not a
> property Monero had.***
