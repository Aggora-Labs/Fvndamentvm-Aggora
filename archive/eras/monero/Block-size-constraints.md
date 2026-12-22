# Block size constraints — what an AGC block costs, and what actually binds

> # 🗄️ BASE-HISTORY — this document is not live design
>
> Its subject is **Monero's block size**, so it is cited as base-history, not read as live design. ⛔ **Candidate D (§7D) dissolves** — Aleo removes the constraint it was built for. The derivation is still worth keeping; the plan is not.
>
> 🜁 **Aleo base change (2026-09-17):** read [`ALEO-BASE-CHANGE.md`](ALEO-BASE-CHANGE.md) before acting on anything here — it is the canonical register of what the move off Monero preserved and what it broke.

> ⛔ **Ideas this document rejected live in [`rejected-ideas.md`](rejected-ideas.md)** — the reasoning that killed each one, so none is re-proposed without it.

> ### ∎ Derived 2026-08-22 by the Cryptographer, at the founder's request
>
> ### ⛔ CORRECTED 2026-08-22 — the first version of this document omitted O-1
>
> **It costed the city tag and the epoch tag, and left out the oblivious deposit
> (`reference/treasury/src/oblivious.rs`) entirely — the dominant term.** The
> original headline, *"a prototype AGC transaction is ~1,318× a Monero
> transaction,"* understated the prototype by **~2,600×**, and §4's UTXO-cap
> derivation was computed for one proof per output when there are two.
>
> ⚠️ **`roadmap.md` §1.3 had already measured the omitted term.** This document was
> written without reading it — the exact failure §5 below records as a lesson, made
> in the document that records it. **Before deriving a cost, grep the repository for
> an existing measurement of every construction on the path, not only the one the
> question is about.**
>
> **Every figure below carries its epistemic status, and they are not interchangeable:**
>
> | Tag | Means |
> |---|---|
> | `[MEASURED]` | measured in this repository, by a named harness |
> | `[COMPUTED]` | derived here from field sizes or a stated formula, reproducible |
> | `[PAPER]` | a published measurement **at a different parameter**, used as a bound |
> | `[ASSUMED]` | ⚠️ **not measured and not derived. Do not plan against these** |
>
> ⛔ **Nothing here is certified**, and the one number that matters most — a Curve Trees
> proof at N = 15,000 — **has never been measured.**
>
> ~~⬜ **THE PROBLEM IS NOT SOLVED.**~~ ✅ **SOLVED 2026-08-28 by adopting option F**
> (§7F, `architecture.md` §4.3.1). **§7 now records eight options and their final
> status** — six closed, one moot-but-preserved (D), **one adopted (F)**. Closed ones
> are indexed as `BSC-1..6` in [`rejected-ideas.md`](rejected-ideas.md).
>
> ### ✅ RESOLVED 2026-08-28 — the founder adopted option F. **The problem this document records is closed.**
>
> **The destination city is now declared in the clear** (`architecture.md` §4.3.1, the
> canonical block). **Option F was priced here at ~2.2 KB and filed "available, not
> adopted"; the founder took it.** ⛔ **Every figure below stands and none of them is wrong —
> they are now the record of what the *hidden-destination* design cost, not a live
> constraint.** §7 carries the new statuses.
>
> ⛔ **The lesson this document must carry, because it is the one that cost the most:**
> ***a priced option filed in an appendix is not a decision offered to the owner.***
> F sat here for six days at 3,300,000× cheaper than the plan of record and nobody put
> it in front of the founder as a live trade.
>
> **Last updated:** 2026-08-28
>
> ⚠️ **2026-08-27 — the framework question this document raised is now written up separately:** [`Monero-framework-limits.md`](Monero-framework-limits.md) assembles §0–§7's figures into the case about the base chain, and separates the mismatches that are Monero's from **the four walls that travel to any framework**. ⛔ **It adds no measurement and changes nothing here.**

---

## 0. The answer in four lines

1. **A prototype AGC transaction is ~3.3 million× a Monero transaction — ~7.2 GB.**
   `[MEASURED + COMPUTED]` ⛔ **It does not fit in a block, at any fee. The prototype
   does not run slowly; it does not run.**
2. ⛔ **A log-sized proof alone leaves it at ~231× — ~494 KB, still unrelayable.**
   Necessary, **not sufficient.** `[MEASURED + COMPUTED]`
3. ⬜ **Only with candidate D (§7D) does it reach ~2.4–6.3×**, and D has one
   unanswered open item. `[CANDIDATE]` ⚠️ **Under D, block size does not change —
   throughput does.** `[COMPUTED]`
4. ⚠️ ~~**Bytes are not the binding constraint. Verification time is**~~ ⛔ **REVERSED
   2026-08-28 — see §4.** That was true while the 937 KB membership proof existed. With
   it deleted, **verification has ~26× headroom and BYTES BIND.** ⛔ **The cap barely
   moved anyway (1.75M → 1.29M wallets at one payment/month) — removing one wall revealed
   another at almost the same height** — ⚠️ **but it is now LINEAR IN TRANSACTION SIZE**,
   which is a lever the project did not have. `[COMPUTED]`

> ### ✅ 2026-08-28 — and then the problem was dissolved rather than solved
>
> **Lines 1–3 describe the design in which the destination city is hidden. The founder withdrew
> that requirement** (`architecture.md` §4.3.1). **A settlement now declares its
> destination as a plaintext roster index and consensus credits that treasury directly:
> ~2.46 KB per transaction (§7F.1), verification in milliseconds** — option F,
> priced in §7F six days before it was taken.
>
> ⛔ **Line 4 is untouched and still binds.** The UTXO cap is a **demurrage property**;
> no routing decision moves it. **AGC remains a smaller chain than Monero by
> construction.**
>
> 📐 **What the 7.2 GB was actually buying, now that it is not being bought:**
> ***not the payer's privacy — Monero provides that for free and still does — but
> consensus being forbidden to say which row of the ledger it touched.***

---

## 1. The Monero baseline `[COMPUTED]`

Built from Monero's own field sizes rather than quoted, so it can be re-checked. A
2-input / 2-output RingCT transaction with Bulletproofs+:

| Component | Bytes |
|---|---:|
| CLSAG ring signatures, 2 inputs × ring 16 | 1,152 |
| Key images, output keys, `ecdhInfo`, `outPk` commitments | 208 |
| Bulletproof+ range proof (2 outputs) | 576 |
| Prefix, `tx_extra`, miscellaneous | ~249 |
| **Total** | **2,185 B = 2.13 KB** |

*This agrees with observed Monero transaction sizes, which is the only reason to trust
the arithmetic.*

---

## 2. What AGC adds — **two** research-grade proofs, not one

### 2.1 Per tagged output

| Addition | Cost | Status |
|---|---:|---|
| **Epoch tag** — fixed-width `uint32` (§3.2, G22) | **4 B** | `[COMPUTED]` — `architecture.md` §3.2 calls it *"negligible beside a ring signature"*, and it is: ~1 MB/yr at one output per block |
| **City tag** — the 1-of-N membership proof at N = 15,000 | **937 KB** | `[MEASURED]` — `reference/city-tag/examples/roster_cost.rs`, 937 KB and 1.8 s per output |

> ⚠️ **An AGC transaction carries THREE tagged outputs, not two** `[COMPUTED]` —
> recipient, change, **and the demurrage peel-off** (`architecture.md` §3).

✅ **Coinbase outputs need no membership proof at all.** [`Water`](Water-as-a-mechanism.md)
§1 puts it exactly: *"Water needs no such proof, because there is only one Water."*
📐 **The transferable rule: public destinations are free; private ones are expensive.**

### 2.2 ⛔ Per transaction — the oblivious deposit (O-1), which dominates everything

**Every AGC transaction carries one `ObliviousDeposit`** — the construction that hides
*which* city treasury the demurrage peel-off credits (`architecture.md` §5.3;
`r5-open-questions.md` marks **O-1 resolved in reference**, so this is live design, not
a sketch). Without it the routing decision is in the clear and §5.3 is gone.

**Wire size is exact from the struct** — `updates: n` + `challenges: n` + `responses:
n × n`, all 32-byte scalars or compressed points:

> **32 · (n² + 2n)** bytes, where `n` is the treasury count = the roster count
> (`treasury.rs` filters `population >= ROSTER_MIN_POPULATION`).

`[MEASURED]` — harness measured the quadratic directly and extrapolated to roster scale;
independently reproduces `roadmap.md` §1.3's figures:

| n | prove | verify | wire |
|---:|---:|---:|---:|
| 200 | 5.5 s | 5.7 s | 1 MB |
| 400 | 23.9 s | 21.1 s | 4 MB |
| **15,000** | **~6.8–9.3 h** | **~6.2–8.2 h** | **7.201 GB** |

⚠️ **`ROSTER_MIN_POPULATION` is therefore a quadratic cost parameter.** Raising the
threshold from 40,000 to 100,000 cuts the roster ~15,000 → ~4,400 and O-1's cost
**~12×**, to 620 MB. That is not a fix; it is the scale of the sensitivity.

⛔ **Both constructions say in their own source that they are placeholders.**
`membership.rs`: *"`O(N)` in the roster size **for clarity**; a production system would
use a log-sized one-of-many proof."* `oblivious.rs`: *"`[RESEARCH-GRADE]` and `O(n²)`
**for clarity**; production wants a log-sized one-of-many."* **These figures measure the
placeholder, not the design.**

---

## 3. Transaction and block size

⚠️ **Three columns, not two, and conflating the middle with the right is how this
document was wrong twice.** A log-sized proof alone does **not** produce a shippable
transaction; only the middle column is on the current plan of record.

| | Prototype `[MEASURED]` | Log-sized proof **alone** `[PAPER]` | **+ candidate D** `[CANDIDATE]` |
|---|---:|---:|---:|
| 3 × membership proof | **2,880 KB** | ≤ 8.7 KB | ≤ 8.7 KB *(possibly ≤2.9 — §7D.3)* |
| O-1 proof | **7,200,000 KB** | ≤ 2.9 KB | ≤ 2.9 KB |
| ⛔ **O-1's `n` update commitments** | **480 KB** | **480 KB — unchanged** | **32 B** |
| Monero base + epoch tags | 2.2 KB | 2.2 KB | 2.2 KB |
| **Transaction total** | **~7.204 GB** | ⛔ **~494 KB** | **~5.1 – 13.8 KB** |
| vs Monero | **~3,300,000×** | ⛔ **~231×** | **~2.4× – 6.3×** |
| Fits the ~150 KB relay limit? | ⛔ no | ⛔ **no — 3.3×over** | ✅ yes |
| Transactions per 300 KB block | ⛔ **none — one tx spans ~24,000 blocks** | ⛔ **none — one tx spans 1.6 blocks** | **21 – 58** *(Monero: 137)* |
| Full-chain growth | *undefined — nothing is includable* | *undefined — nothing is includable* | **78.8 GB/yr** |

⚠️ **HISTORICAL — read the banner below first.** ~~⛔ **The middle column is the plan of record and it does not ship.** ⬜ **The right column depends on candidate D's one open item (§7D.4a), which is unanswered.**~~

> ⚠️ **BOTH SENTENCES ARE HISTORICAL AS OF 2026-08-28.** Neither column is the plan of
> record any more. **The shipping design is option F — ~2.46 KB, ~119 tx/block**
> (§7F.1 for the derivation; `architecture.md` §4.3.1 for the decision). **The figures in this table are correct
> and are the record of what the hidden-destination design cost.**

**On the ≤2.9 KB:** that is the Curve Trees paper's measured figure at **|S| = 2^40**
([Campanelli, Hall-Andersen, Kamp, USENIX '23](https://eprint.iacr.org/2022/756)). Our
roster is 2^13.9. Proof size is monotone in set size, so **2.9 KB is a defensible upper
bound and almost certainly pessimistic.** ⛔ **No smaller figure is given here, because
interpolating one would mean inventing a scaling law that has not been derived.**
📐 **The same primitive replaces both proofs** — `membership.rs` and `oblivious.rs` are
the same 1-of-many statement over different sets — which is why one W1 result closes
both **proof** rows. ⛔ **It does not close the update-commitment row**, and that row is
what decides whether a transaction can be relayed at all.

### 3.1 📐 The result worth keeping — **under candidate D**, block size does not change

⚠️ **This section describes the RIGHT-HAND column only.** It does not hold for the
prototype and it does not hold under a log-sized proof alone — in both of those, no
transaction is includable and chain growth never arises.

**Under candidate D, a full AGC chain and a full Monero chain grow at the same rate:
78.8 GB/yr.**

⚠️ **Block weight is the binding constraint, not transaction size.** At Monero's 300 KB
penalty-free weight, a block is 300 KB whatever it carries. **What AGC loses is
transactions per block — 21 to 58 against Monero's 137, a 2.4× to 6.5× throughput cut —
not storage.**

⛔ **So "AGC blocks would be huge" is the wrong worry.** The right one is that **an AGC
block carries between a seventh and a half of the economic activity of a Monero block.**

---

## 4. ⛔ What actually binds — verification, not bytes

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

**On the prototype, nothing else needs saying:** ~6–8 h of verification per transaction,
paid by **every node, for every transaction, forever** — including a node syncing from
genesis. Against a 2-minute block target that is not a slow chain, it is no chain.

The interesting question is what binds **after** the replacement. Method from
[`FCMP-and-launch-anonymity.md`](FCMP-and-launch-anonymity.md) §3.3: **every output must
refresh once per epoch** (§3.2(3)), so verification cost multiplies across the **whole
UTXO set**, not across transaction volume. At a budget of **10% of block time**:

| Verify per output | UTXO cap | Status |
|---:|---:|---|
| ~~**75 ms**~~ ⛔ **no longer paid** | ~~**3.5M**~~ *(§4's re-derivation)* | `[MEASURED]` — the floor for *any* Sigma-protocol OR-proof, log-sized or not, using dalek's own Pippenger/Straus batching |
| **≤ 40 ms** | **≤ 6.6M** | `[PAPER]` at 2^40 — an upper bound for us |
| ~13 ms | ~20M | ⚠️ `[ASSUMED]` — ~⅓ depth at 2^14. **Unmeasured. Do not plan on this** |

**Monero carries ~100M outputs.**

⛔ **Every row above is optimistic, and by an unmeasured factor.** They price **one**
proof per output. A transaction carries three membership proofs **and** an oblivious
deposit, so the true per-output verification cost is higher and the caps are lower.
**Nobody has measured the replacement's cost for O-1's statement at all.**

> ⛔ **The finding, restated 2026-08-22 — the two proofs have OPPOSITE profiles and an
> earlier version of this block quoted one figure for both.**
>
> | | size | verify |
> |---|---|---|
> | `membership.rs`, already `O(N)` | **~320×** — 937 KB → ≤2.9 KB | **under 2×** — 75 ms → ≤40 ms |
> | `oblivious.rs` (O-1), `O(n²)` | ⛔ **floored at 480 KB** by the update vector | ✅ **~380,000×** — ~8 h → ~78 ms `[MEASURED multiexp]` |
>
> 📐 **So verification is the fixable half and size is the stubborn one** — the reverse
> of what this section concluded before O-1 was counted. **A transaction verifies in
> ~312 ms after the replacement and still cannot be relayed.**
>
> ⚠️ **And the cap is not a proof-system property. It is a demurrage property.** The
> per-epoch refresh is what multiplies verification across every output that exists. **No
> membership proof removes it** — only a change to the refresh rule would, and that rule
> is what makes demurrage enforceable at all.

---

## 5. The W1 dependency — and what it does to §10.1

**W1's leading candidate is Curve Trees, whose one named blocker is that it requires a
2-cycle of elliptic curves and Ristretto has no partner.** ⚠️ **FCMP++ is itself a
Curve-Trees construction**, so **Monero must build that cycle to ship it, and AGC would
inherit it** with `architecture.md` §10.1's planned upstream merge.
`[from the literature; NOT verified against Monero's source. This repository names no curves.]`

⛔ **This puts §10.1's *"AGC's design does not depend on FCMP++"* under tension** — the
statement is true of the consensus design and becoming untrue of the cryptography. **Full
record and the two paths: `architecture.md` §10.1.** ⬜ **Not decided.**

📐 **Two documents in this repository each held half of this and never met** — the W1
note named the 2-cycle as a blocker while `FCMP-and-launch-anonymity.md` already assumed
Curve Trees. **When a note names a blocker, search the repository for that blocker before
believing it.**

---

## 6. ⬜ What cannot be known without building it

⬜ **Curve Trees' actual proof size and verify time at N = 15,000.** The W1 note says it
plainly: *"measured the way `roster_cost.rs` measures, not asserting."* **Nothing in this
document replaces that harness, and §3–§4's Curve Trees figures are bounds, not results.**

⬜ **Whether batching changes the cap.** Curve Forests ([eprint 2024/1647](https://eprint.iacr.org/2024/1647))
claims 2–3× on verifying several memberships together, and **block validation verifies
many outputs at once — exactly that shape.** ⚠️ **It is not known whether the batching
applies to independent tags or only within one shared tree.** **This is the
highest-value unread paper for this question**, because §4 shows verification is what
binds.

⛔ **A log-sized proof is NECESSARY and NOT SUFFICIENT** `[MEASURED + COMPUTED]` —
`reference/treasury/examples/o1_cost.rs` splits the deposit into the term a log-sized
replacement removes and the term it cannot:

| n | proof (removable) | **`n` update commitments (not removable)** |
|---:|---:|---:|
| 4,400 | 619.7 MB | 140.8 KB |
| **15,000** | **7.200 GB** | **480.0 KB** |

The `n` updates are **the state update itself** — one per treasury, all but one
committing to zero, which is *how* consensus credits a city without learning which.
No proof system removes them. **480 KB per transaction is 3.1× Monero's ~150 KB relay
ceiling and 1.6× the entire 300 KB block.** ⛔ **So §3's ≤2.9 KB row for O-1 is
unachievable while the construction settles per transaction.**

⬜ **The one structural escape, unproven.** ⚠️ *(2026-08-28: superseded — the escape
taken was option F, not this one. The reasoning below stands and is why windowing could
**not** buy the privacy back once the destination went public: the window gate protects
the **counter**, never the **declaration**.)* `city-treasury.md` §3.3 states O-1's
guarantee is only *"destination hidden among ≥ `k_in` deposits **for up to 5 days**,
then revealed only in aggregate"*, and §4.1 publishes per-city inflow on that same
grid. **The obliviousness is bought per transaction and consumed per window.** Settled
once per 5-day window (3,600 blocks) the same floor amortises to **~6 bytes per
transaction** at 21 tx/block. ⛔ **Load-bearing unknown: the window-close statement
spans every deposit in the window and no single party holds all the openings** — each
wallet knows only its own, miners know none. Either the per-deposit proofs compose so
the aggregate check is a homomorphic sum, or there is no prover. **Nothing measures
this.**

⚠️ **Correction to this document's first correction:** it claimed no harness existed
for `oblivious.rs`. **`treasury/examples/o1_cost.rs` already did** — it is where
`roadmap.md` §1.3's figures came from. An absence asserted without looking, in the
document whose whole lesson is that the repository already knew. It has now been
extended with the two decompositions above rather than replaced.

⬜ **Whether the cost model survives the FCMP++ merge.** These figures are computed
against the **pre-FCMP++** base AGC forks today. FCMP++ replaces ring signatures
entirely; the 1,152 B of CLSAG in §1 goes away and something else arrives.

⛔ **No number here should reach a spec without being re-measured at the parameter it
will actually run at.**

---

## 7. ✅ The option landscape — **RESOLVED 2026-08-28: option F adopted**

> **Recorded 2026-08-22** by the Cryptographer, the Professor and the Adversary, at
> The founder's request; **resolved 2026-08-28** by the founder in the same room, with **G** and **H**
> added and rejected the same day.
>
> ✅ **F is adopted. The canonical statement of what that means is
> [`architecture.md`](architecture.md) §4.3.1 — quote that, not this section.**
> This section exists so no closed option is re-proposed without the reasoning that
> closed it.

**The cost to beat, per transaction at N = n = 15,000:** ~7.2 GB and ~6–8 h verify
(§2.2, §3), of which the **oblivious deposit is 99.96%**.

> ### ✅ CLOSED 2026-08-28 — **option F ADOPTED.** Statuses below are final.

| | Option | Status |
|---|---|---|
| **A** | Compressed fixed-bit city index in `tx_extra` | ⛔ **REJECTED** — saves zero bytes. ⚠️ *Stated honestly it was F; that is what makes it look like a saving* |
| **B** | Mandatory stealth-address demurrage output, tag and O-1 deleted | ⛔ **REJECTED** — three independent CRITICALs. ✅ **J-1's view-key trilemma does not arise under F** (`architecture.md` §4.3.2) — the credit is consensus state, not an output anyone must detect |
| **C** | Log-sized one-of-many proof (Groth–Kohlweiss / Curve Trees) | ⛔ **MOOT for the treasury credit** — there is no one-of-many statement left to prove. ⚠️ **NOT moot for AGC**: W1's fluency is still needed for the spend proof and R9 |
| **D** | Window-batched settlement, per-city generators | ⛔ **MOOT — superseded by F.** ⬜ **Do NOT delete §7D**: it is the best construction this project has produced, its NUMS-accumulator shape is reusable, and it is the fallback if F is ever reversed. **D.4a no longer blocks anything** |
| **E** | Raise `ROSTER_MIN_POPULATION` to shrink `n` | ⚠️ **NOT A FIX** — and now **irrelevant**: no cost has a term in `n` |
| **F** | Publish the destination city | ✅ **ADOPTED 2026-08-28 (founder).** `architecture.md` §4.3.1 |
| **G** | *(new)* Plaintext city tag on **every output** — "Version 1" | ⛔ **REJECTED 2026-08-28** — collapses every ring on the chain. §7G |
| **H** | *(new)* Two transaction classes, settlements grouped apart from payments | ⛔ **REJECTED 2026-08-28** — reverses F-6; the classes rejoin monthly. §7H |

---

### A — Compressed fixed-bit city encoding ⛔ REJECTED

**Proposed** (founder): map the roster to an 8/16-bit integer index and embed it in
`tx_extra` beside the tx public key, instead of "string identifiers or heavy metadata".

⛔ **It saves zero bytes, and the premise is already satisfied.** `CityId` is already a
`u64` embedded as a scalar (`city-tag/src/citytag.rs`); the on-chain tag is a **32-byte
Pedersen commitment whose size is independent of the value committed**; the epoch tag is
already a fixed-width `uint32`. The 937 KB is `2·N·32` and the deposit is `32·(n²+2n)` —
**neither has any term in identifier width.**

📐 **The transferable law:** *everything expensive here is a proof **over the set**, never
a record of the element — so the cost parameter is always the roster cardinality, never
the identifier's width.* True of CDS, Groth–Kohlweiss, Curve Trees and O-1 alike.

⚠️ **Stated honestly it is Option F**: a plaintext index is the city in the clear. That
is why it appears to save 3.3 million×. *(Minor: 8 bits cannot index 15,000 cities.)*

---

### B — Mandatory stealth-address demurrage output ⛔ REJECTED

**Proposed** (founder): make the peel-off a mandatory second output to the designated
city's **stealth address** — standard key derivation, zero novel metadata, uniform
transaction layout — and delete the city tag and O-1 entirely.

✅ **What is right, and it is not nothing.** The *mandatory uniform shape* is correct and
matches the existing ruling that one transaction shape must run unconditionally with no
shortcut path. ⚠️ **And stealth-address treasury receipt is ALREADY the design**
(`architecture.md` §4.1 and §4.3) — the proposal is not to add it but to **delete
everything else and keep only it.**

⛔ **Three independent kills, any one sufficient:**

**B-1 `CRITICAL` — the view-key trilemma.** A stealth output is detected with the
recipient's **private view key** (`P = H(aR)G + B`). *Public view key* → anyone scans
the chain and buckets **every holder by city**, retroactively, with no consensus change.
*Held view key* → that holder can deanonymise **every user's city forever** — 15,000
cities × every payer, the most valuable target yet proposed here. *No view key* → the
treasury cannot know it was paid. 📐 *Receipt requires detection; detection requires a
secret; a secret requires a holder.*

**B-2 `CRITICAL` — a treasury UTXO can never refresh.** §3.2(3) mandates every output
refresh ~once per epoch; a refresh is a self-send needing the **spend** key; the treasury
is keyless (§5.1). Consensus must therefore **exempt** treasury outputs → must
**recognise** them → **§5.4: *anything consensus must identify, an observer can
identify.*** Unexempted, they accrue unpayable demurrage settling to their own city —
circular. ⛔ **This is the FCMP dummy-output kill verbatim** ([`FCMP-and-launch-anonymity.md`](FCMP-and-launch-anonymity.md) §7.2).
📐 **Why it does not bite today: a treasury balance is consensus STATE, not a UTXO.
Option B drags the treasury into the output/demurrage/refresh regime, which has no rule
for an output nobody can spend.**

**B-3 `CRITICAL` — 15,000 genesis keypairs.** An address implies keys, and somebody
generates them. **Whoever does owns every city treasury**, and appointing 15,000
keyholders is the city-level administration layer §14 forbids.

---

### C — A log-sized one-of-many proof ✅ NECESSARY · ⛔ NOT SUFFICIENT

**The plan of record, and it does not work on its own.** Groth–Kohlweiss / Curve Trees
deletes O-1's `O(n²)` proof and leaves the **`n` update commitments — 480 KB per
transaction** (§6), because those are the *state update itself*, not part of the proof.
That is **3.1× Monero's ~150 KB relay ceiling and 1.6× an entire 300 KB block.**

⛔ **It takes AGC from ~3,300,000× Monero to ~231× (~494 KB). Still unshippable.** ✅ Still
required — nothing else removes the `O(n²)` term, and the same primitive fixes
`membership.rs` too. Its own blocker (the 2-cycle curve) is §5.

---

### D — Window-batched settlement with per-city generators ⛔ **MOOT 2026-08-28 — superseded by F**

> ⛔ **D IS NO LONGER A CANDIDATE, AND MUST NOT BE DELETED.** Option F removed the
> problem D was built to solve: with the destination declared, there is no oblivious
> credit to batch and **D.4a — the non-interactive aggregation question the whole plan
> was waiting on — blocks nothing.**
>
> ✅ **Three reasons it stays in this document:** it is the best construction this
> project has produced; its **NUMS-generator + linear-accumulator shape is reusable**
> (Mimblewimble kernel aggregation, and G14's outflow side is still open); and it is
> **the fallback if F is ever reversed.**
>
> ⚠️ **One claim made about D on 2026-08-28 and then withdrawn the same session:**
> that windowing would recover most of F's privacy. **It does not.** If the transaction
> declares the city in the clear, the leak is *in the transaction*; publishing the
> counter five days later changes nothing. **Windowing protects the counter, never the
> declaration.** *(Heiko, self-corrected.)*

> 📐 **Derived 2026-08-22 by the Professor, at the founder's request, and written up as the sole
> viable route to the size problem.** `[candidate — not certified, not measured, not
> implemented, and the open item in D.4 is real]`
>
> **Read D.4 before building anything from this.**

#### D.1 The observation that opens it

> ⚠️ **§7D.1–D.4 below are preserved as a construction, not as a plan** — see the banner
> on §7D. **Every "open item", "must be answered" and "the question to answer first" in
> them is MOOT as of 2026-08-28.** They are written in the present tense because they
> were correct when written.

`city-treasury.md` §3.3 states O-1's guarantee plainly: *"destination hidden among
≥ `k_in` deposits **for up to 5 days**, then revealed only in aggregate,"* and §4.1
publishes per-city inflow as a **public integer** on that same 3,600-block grid.

📐 **So the obliviousness is bought per transaction and consumed per window.** O-1 pays
`32·(n²+2n)` every spend to protect a property that expires every five days and whose
aggregate is published anyway. **The whole cost is a cadence mismatch.**

#### D.2 The construction — separate the cities by *generator*, not by *update vector*

**Genesis-frozen setup.** Derive one NUMS generator `H_c` per roster city by hash-to-curve
over the frozen roster digest and the city's index, alongside the existing `G`. ⚠️ **They
must be independent — no known discrete-log relation among them or with `G`** — which is
what NUMS derivation buys, and what a chosen or structured basis would destroy.

**Per deposit.** The wallet peels `a_k` for its city `c_k` and publishes **one point**:

```
D_k  =  a_k · H_{c_k}  +  r_k · G
```

with a proof `π_k` establishing three things in one shared-challenge conjunction (the R9
shape, so the witness cannot differ between them):

1. `D_k` is well-formed for **some** roster city — a **log-sized 1-of-n** (Curve Trees /
   Groth–Kohlweiss), the primitive [Option C](#c--a-log-sized-one-of-many-proof--necessary--) already requires;
2. `a_k` **equals the demurrage owed** on the output being spent — bound to the spend proof;
3. `a_k` is in range — an ordinary Bulletproof.

⛔ **There is no `n`-wide update vector and no `O(n²)` OR-proof. Both are gone.**

**Accumulation — this is the whole trick.** Consensus keeps **one point** for the window
and adds each deposit into it. By linearity the cities separate *themselves*:

```
A  =  Σ_k D_k  =  Σ_c ( Δ_c · H_c )  +  R · G          where  Δ_c = Σ_{k → c} a_k
```

Each city's total lands on its own basepoint **automatically, by point addition, with no
proof and no prover.** State is 32 bytes; the per-deposit cost to consensus is one point
addition.

**At window close**, a claimed vector `(Δ_0 … Δ_{n−1}, R)` is checked against `A` in **one
n-point multiexponentiation** — measured at **77.9 ms** (`city-tag/examples/roster_cost.rs`),
once per 3,600 blocks. A wrong claim fails; nothing needs to be trusted.

📐 **Precedent, and it is not a new invention:** this is **Mimblewimble's kernel
aggregation** — a block balances arithmetically while each transaction independently proves
it knew its own blinding, and no party ever knows the global secret.

#### D.3 What it costs, if D.4 resolves

| | prototype | **candidate D** |
|---|---:|---:|
| Per-transaction routing data | 7,200,960 KB | **32 B + one log-sized proof** |
| Transaction total | ~7.204 GB | **~5.1 KB** *(≤13.8 KB if all three outputs keep tags — see below)* |
| vs Monero | ~3,300,000× | **~2.4× — 6.3×** |
| Verify per transaction | ~6–8 h | **~78–312 ms** |
| Window-close cost | — | **one 77.9 ms multiexp per 3,600 blocks** |
| Consensus state | `n` commitments per tx | **one 32-byte accumulator** |

⬜ **An open reduction in AGC's favour:** under D the only destination consensus must
verify is the **peel-off**. If the recipient and change outputs no longer need tags of
their own, that is **3 proofs → 1**, and the transaction lands near the low end.
**Requires reading §3.2's refresh rules before it is claimed.**

#### D.4 ⛔ The open item — and it is the room's own law, in a new position

**`A` cannot be opened.** Recovering `(Δ, R)` from the accumulator is a multi-dimensional
discrete log. So the vector must be **claimed by someone who already knows it** — and
**no single party does**: each wallet knows only its own `(c_k, a_k, r_k)`, and miners
know none.

⛔ **Publishing the per-deposit openings after the window is not an escape** — `a_k`
reveals the holder's balance outright (`V = 200 × a_k`), which is [ARCH-8](rejected-ideas.md#arch-8)'s
arithmetic.

**Three candidate directions, each with its obstacle named:**

| | Direction | Obstacle |
|---|---|---|
| **D.4a** | **Aggregatable per-deposit proofs** — each deposit carries a partial, independently-valid proof whose *sum* establishes the window equation (the Mimblewimble kernel shape) | ⬜ The Fiat–Shamir challenge must be fixed at deposit time, but the statement depends on the window's final contents. **This is the specific question to answer first.** |
| **D.4b** | **Secure aggregation** — depositors publish masked shares that cancel in the sum | ⛔ Cancelling masks require the participants to know one another. **Deposits in a window are anonymous strangers.** Likely dead. |
| **D.4c** | **A designated claimant** — some party learns the openings and publishes the vector | ⛔ **Names a holder**, and that holder can deanonymise every payer's city. The same wall as [BSC-2](rejected-ideas.md#bsc-2)'s view-key trilemma. |

> 📐 **The law arriving for the fifth time, and it should be read as a result rather than
> a defeat:** ***consensus cannot control money it cannot see, and every proposal to let it
> try names a holder.***
>
> ⚠️ **But D has done something no other option did: it moved the unsolved part.** The
> question is no longer *"how do we route privately at all"* — it is **one aggregation
> question, D.4a**, with the size and verification costs already collapsed on the
> assumption that it resolves. **That is the smallest the problem has ever been.**

#### D.5 The Adversary's four, unaddressed

| | |
|---|---|
| **D-b `HIGH`** | **`k_in` counts deposits, not payers.** Send `k_in − 1` deposits of known amounts into a target city in one window; the honest one trips publication; **subtract your own and recover the honest deposit exactly.** Same shape as §5.6.7's *n−1* flooding, already found to be sized against a griefer rather than a state. |
| **D-c `MED-HIGH`** | **Last-block control.** Watching the mempool through the window's final block, an attacker adds or withholds the marginal deposit to **force or suppress publication.** |
| **D-d `MEDIUM`** | **Reorg DoS.** A 2-block reorg at the boundary changes the window's contents and voids the claim. |
| **D-e `MEDIUM`** | **Nobody is paid to close the window.** ⛔ *A block that costs more than it pays does not get mined.* |

#### D.6 ⬜ What would settle it — in order


### ∎ D.4a WORKED 2026-08-28 — **not solved, and the search produced three results**

> **Re-opened at the founder's request after `amount-privacy-trilemma.md` revealed what publishing
> the city actually costs.** ⛔ **D.4a is still open.** *Recorded so the closed routes are
> not re-tried and the prize is not under-costed again.*

#### ✅ RESULT 1 — **Candidate D dissolves H-5.** The prize is four findings, not one.

**Under D the individual amounts never need to be public**, because the treasury counter
comes from `δ_c` published at window close and no `a_k` ever appears.

| Solving D.4a would also close | |
|---|---|
| **H-5** | ✅ amounts stay hidden **and** the counter still publishes |
| **D-8** | ✅ **no declared city → no filter → rings intact** |
| **The crowd cap** | ✅ anonymity returns to **global, as Monero's** |
| **The launch problem** | ✅ **vanishes** — no same-city decoys, no adoption threshold |

⛔ **Nobody had priced that when D was marked moot on the morning of 2026-08-28.**

#### ⛔ RESULT 2 — four routes closed, with reasons

| | Route | Why it dies |
|---|---|---|
| **1** | **Drop the blinding** — `D_k = a_k·H_c`, so `R` never exists | ⛔ try all 15,000 `H_c` and brute-force small `a_k`: **~10¹⁰ ops. A state can afford that** |
| **2** | **Mimblewimble kernel** — publish `P_k = r_k·G`, so `R·G = Σ P_k` | ⛔ `D_k − P_k = a_k·H_c`. **The same brute force, now trivial** |
| **3** | **Derive `r_k` from public data** so consensus computes `R` itself | ⛔ then anyone recomputes it — **route 2 with extra steps** |
| **4** | **Aggregate Schnorr under `Q = A − Σ δ_c·H_c`** — depositors collectively sign that `Q` is a key they own | 📐 **The right shape, and it fails on TIMING:** `e = H(Q, Σk_j·G, window)` **cannot exist until the window closes, and by then the depositors are gone.** ***D.4a's stated obstacle, met head-on*** |

⚠️ **Route 5, reveal every `r_k` after the window in a shuffled set:** ⛔ **needs every
depositor to return — a liveness disaster — and is still brute-forceable.**


#### 🔴 THE LAW — **derived 2026-08-28, after four independent attempts hit the same point**

> ### ⛔ Aggregate openability implies individual openability.
>
> **When every term is published individually, anything that opens the sum opens the
> terms** — because consensus computes the sum **term-by-term from published data**, so
> ***any recipe for the whole is a recipe for each part.***
>
> ⛔ **Therefore an aggregate can only be openable if someone holds a secret that is NOT
> in the published data. And that someone is a holder.**

📐 **One line, and it explains all three costumes at once** — **O-2** (the treasury
balance), **H-5** (the window's inflow total), **D.4a** (the window's accumulator).

#### ✅ Use it as a filter BEFORE spending an afternoon

**Any proposal of the form *"make the blindings cancel"* is already answered.** Examples,
all closed by the law rather than by separate analysis:

| Proposal | Why the law kills it |
|---|---|
| Publish `−r_k·G` alongside each deposit so the sum comes out clean | ✅ the sum opens — ⛔ **and so does `D_k + (−r_k·G) = a_k·H_c`** |
| Derive `r_k` deterministically from public data | ⛔ consensus computes each `r_k`, therefore each term |
| Mimblewimble-style kernel `P_k = r_k·G` per deposit | ⛔ same shape, published per term |
| **Publish the window's global total `T`** *(founder, 2026-08-28)* | ⛔ **`T` is itself a sum of secrets — the law applies to it unchanged.** ⚠️ *And even given `T`, it is one equation in 15,001 unknowns: knowing a total never tells you the split* |

⚠️ **Two neighbouring variants, closed the same day for different reasons:** paying cities
**proportionally out of `T`** rather than by their real `δ_c` ⛔ **crosses city boundaries,
[`city-treasury.md`](city-treasury.md) §0**; and an **anonymizer for small cities only**
⛔ **gives them a different transaction shape — F-6.**

#### ⬜ Where a genuine escape would therefore have to come from

**The law says the secret must live outside the published data.** ⛔ **A single holder is
rejected** ([ATP-2](rejected-ideas.md#atp-2)). ⬜ **So the only remaining shape is one
where the secret is *distributed and never reconstructed*** — a threshold or aggregatable
opening. ⚠️ **R8-adjacent, and it is the same place D.4a's route-4 failure pointed.**

📐 ***Four people attacked this from four directions in one day and arrived at the same
point. That is evidence of a real wall, not of insufficient effort — and this law is the
cheapest way to test the fifth idea before spending a day on it.***

#### 📐 RESULT 3 — **the law. `D.4a` IS `H-5` IS `O-2`.**

> 🔴 ***`R = Σ r_k` is a sum of secrets. You cannot know a sum of secrets without someone
> knowing secrets.***

| Costume | What it asks to open |
|---|---|
| **O-2** | the treasury balance |
| **H-5** | the window's inflow total |
| **D.4a** | the window's accumulator |

⛔ ***One statement, three costumes — and the same three exits every time: give up hiding,
give up the public total, or name a holder.*** **Candidate D does not escape the trilemma.
It relocates it.**

#### ⬜ The honest limit, and where a fourth route would come from

**This is one session's search, not a proof of impossibility.** ✅ **Route 4 is the right
shape** and it fails on **challenge timing**, not on structure — ⚠️ **exactly the class
this room solved once before, in R9, with a shared challenge across conjuncts.**

⬜ **The open literature question, stated for G7:** ***is there a non-interactive aggregate
signature whose Fiat–Shamir challenge can be fixed at contribution time, over a statement
that depends on the set's final contents?*** **R8-adjacent.**

#### ∎ Recommendation — **do not re-open D on today's evidence**

| | |
|---|---:|
| **Today's design ships** | **2,516 B, municipal crowd, nothing unsolved** |
| **Candidate D would ship** | ~5,100 B, **global crowd**, ⛔ **one unsolved question** |

✅ **But the prize is now four findings rather than one — put D.4a to the G7 cryptographer
as a named question, not a footnote.**

---

1. ~~**Answer D.4a.**~~ ⚠️ **MOOT for SIZE, and RE-OPENED for PRIVACY 2026-08-28 — see above.**
   Can the per-deposit proofs aggregate non-interactively? **Everything
   else waits on this one question, and it is a construction question before it is a
   measurement one.**
2. **Measure the 1-of-n at N = 15,000** with a harness, replacing Option C's `[PAPER]`
   bound with a result.
3. **Give D.5 to the Adversary as a specification**, not as a sketch.
4. **Re-derive §4's UTXO cap under D**, which prices four proofs per output today.

⛔ **No part of D is measured, implemented, or reviewed. It is the only candidate left
standing, which is not the same as it working.**

---

### E — Raise `ROSTER_MIN_POPULATION` to shrink `n` ⚠️ NOT A FIX

`n` enters quadratically, so 40,000 → 100,000 (roster ~15,000 → ~4,400) cuts the deposit
**~12×** — to **620 MB**. ⛔ **Still unshippable, and it is the wrong lever twice over:**
the roster is genesis-frozen with the compiled dataset, and shrinking it removes cities
from AGC's purpose to buy a constant factor against a quadratic. **It sizes the
sensitivity; it does not solve anything.**

---

### F — Publish the destination city ✅ **ADOPTED 2026-08-28 (founder)**

⚠️ **The figure in the next sentence is the 2026-08-22 estimate and is WRONG — see
§7F.1.** ~~Delete both proofs and let consensus route in the clear. **~2.2 KB per
transaction, essentially Monero parity — a ~3,300,000× reduction, and everything above
becomes unnecessary.**~~ ✅ **Corrected: ~2.46 KB, a ~2,000,000–3,000,000× reduction.
Everything above does become unnecessary.**

> ### ✅ ADOPTED. Canonical statement: [`architecture.md`](architecture.md) **§4.3.1** — quote that block, not this section.
>
> **This section is now the *pricing record*, not an option.** What was written here as
> a cost has been paid deliberately.

**What was correctly priced here**: both `n`-parameterised proofs deleted, and the order
of magnitude. ⛔ **What was NOT: the figure itself. `~2.2 KB / Monero parity` was never
re-derived against the adopted design — see §7F.1. The true figure is ~2.46 KB.**

⚠️ **What this section got WRONG, and it is the reason the option sat unadopted for six
days.** It priced F as *"delete both proofs"* and *"the chain must not distinguish
Berlin from Tokyo"* — **conflating two properties that are separable, and the conflation
is what made F look far more expensive than it is:**

| | This section assumed | ✅ What F actually requires (2026-08-28) |
|---|---|---|
| The per-output **city tag** | becomes plaintext → *"link two Berlin outputs"* | ⛔ **stays a commitment.** Only the **settlement declares** its destination |
| **Ring signatures** | implicitly sacrificed | ⚠️ **QUALIFIED — `MEDIUM`, accepted.** ~~✅ untouched — consensus never reads the ring members' tags~~ — consensus does not, **but an observer can INFER ~85% of tags from each output's creating transaction**: [D-8](deanonymization-review.md), unverified |
| The **amount** | unstated | ⛔ **stays committed** — a plaintext amount inverts `d / (1 − 0.995^months)` and reads the payer's balance |
| **Both proofs deleted** | yes | ⚠️ **almost** — the `2·N·32` roster membership proof dies; **a binding that the declared index equals the *real ring member's* tag remains**, over the **ring (16)**, not the roster. Hundreds of bytes |

📐 **So F's true price is not "Berlin becomes linkable."** It is **timing granularity** —
per-transaction rather than per-5-day-window — against counters §5.5 **already publishes
every window by design.** `deanonymization-review.md`'s **D-1 `HIGH`** rating is still
the right comparison to reach for, and the Adversary re-rated this leak **`LOW` with
small-city pooling** on 2026-08-28.

**Two binding conditions, both from that review** (full text in `architecture.md` §4.3.1):
1. **Small cities publish their routing tag as a pool**, as §5.5 already pools their counters.
2. ⛔ **One uniform transaction shape — always three outputs**, dummy recipient on a
   refresh. Otherwise the settlement/payment split leaks **by counting outputs**, today,
   with no cryptography. **F-6.**

✅ **The construction question the decision rested on is ANSWERED.** ✅ **CONSTRUCTION SETTLED 2026-08-28** — it folds into CLSAG as a third aggregated statement (a commitment to zero over `G`, the same species CLSAG already aggregates) for **`+32 B per input` and zero extra responses**: `architecture.md` **§4.3.4**. ⛔ **The SECURITY PROOF is not settled** — CLSAG is proved for two aggregated statements, not three. **G7 item, not an afternoon.**

#### F.1 ⛔ **The `~2.2 KB` figure was never re-derived. Here it is, and it is not parity.**

> **Found 2026-08-28 by the Cryptographer, when the founder asked whether the documentation
> was actually in line.** `~2.2 KB / Monero parity` was §7F's *2026-08-22* estimate for
> *"delete both proofs."* **It was carried into 21 sites by the sweep and never
> recomputed against the design that was actually adopted.** ⛔ **It omits four things.**

> ⚠️ **REVISED the same day.** The first version of this table priced a **2-in / 3-out**
> transaction, counting the peel-off as an output. `architecture.md` **§4.3.2** settles
> that the peel-off is a **consensus-state credit, not an output** (Branch B, decided on
> **J-2**: an output nobody holds a key to can never refresh). **One output removed.**

**An AGC 2-in / 2-out transaction under the adopted design**, built from §1's own field
sizes so it can be re-checked:

| Component | Bytes | Status |
|---|---:|---|
| CLSAG ring signatures, 2 inputs × ring 16 | 1,152 | `[COMPUTED]` — unchanged from §1 |
| Key images, output keys, `ecdhInfo`, `outPk` | **208** | `[COMPUTED]` — unchanged from §1 |
| Bulletproofs+ range proof, 2 outputs | **576** | `[COMPUTED]` — unchanged from §1 |
| Prefix, `tx_extra`, misc | **~249** | `[COMPUTED]` |
| ⚠️ **City tag commitments, 2 × 32** | **64** | ⛔ **appears in NO other cost table here** — §2.1 priced the *membership proof*, never the tag itself |
| ⚠️ **Epoch tags, 2 × 4** | **8** | `[COMPUTED]` |
| **The declared city index** (varint, ≤3 B for 15,000) | **~3** | `[COMPUTED]` |
| **`C_dem`** — the peel-off amount commitment consensus adds to the treasury | **32** | `[COMPUTED]` — on the wire even though it is not an output |
| **Subtotal before the ring binding** | **≈ 2,292 B = 2.24 KB** | `[COMPUTED]` |
| ✅ **The ring-scoped city binding** | **+64 B** | `[COMPUTED]` — **`+32 B per input`, and ZERO extra responses.** `architecture.md` §4.3.4 |
| **Subtotal — the routing path** | **≈ 2,356 B = 2.30 KB** | ✅ 1.08× Monero |
| ✅ **The spend proof (F1.3), "linear plus one"** | **+160 B** | `[COMPUTED]` — 4th CLSAG statement (+64), `C_slack` (+32), BP+ padding 2→4 values (+64). `architecture.md` **§4.3.5** |
| **TRANSACTION TOTAL — the shipping figure** | **≈ 2,516 B = 2.46 KB** | ✅ **1.15× Monero** |
| **Transactions per 300 KB block** | **≈ 119** | *(Monero: 137)* |
| **Verify per block** | **506 ms** | vs Monero's 317 ms — **1.59×**, against a **12,000 ms** budget *(4.2%)* `[COMPUTED @ 5 µs/term]` |

> ⚠️ **Worth 20 tx/block:** the range proof aggregating into the transaction's existing
> Bulletproof costs **+64 B**; kept standalone it costs **+576 B** and the block drops to
> **~99 tx**. ⛔ *Requires changing how Monero constructs BP+ over `outPk`.*

> ### ✅ REVISED AGAIN 2026-08-28 — the binding was derived, and it is 10× cheaper than estimated
>
> This table first carried *"600–1,100 B, unmeasured"* for the ring binding, on the
> assumption that a conjunction over ring 16 needs a response per ring member.
> ⛔ **It does not.** **CLSAG's concision is that its `n` scalars `s_i` cover *every*
> aggregated statement** — a third statement adds **one point (`D_T`), not `n`
> responses.** `struct clsag` goes from `s[16]+c1+D` = 576 B/input to **608 B/input.**
>
> 📐 ***So "~2.2 KB, Monero parity" turns out to have been very nearly right — and it is
> now DERIVED rather than assumed, which was the entire point of doubting it.***
> **2,356 B against Monero's 2,185 B is 1.08×.**
>
> ⛔ **The size is settled. The security proof is not** — CLSAG is proved for **two**
> aggregated statements, not three (`architecture.md` §4.3.4). **G7 item.**

⛔ **Three omissions the `~2.2 KB` estimate had — all still real, and together they are
why the true figure is 2,356 B rather than 2,185 B:**

1. **The city tag commitments.** They stay on the wire at 32 B each. Removing the
   *membership proof* did not remove the *tag*.
2. **`C_dem`, the peel-off amount commitment** — 32 B, and consensus needs it to perform
   the credit.
3. **The declared city index and the epoch tags.** Small, but they are additions.

✅ **What is NOT a cost, contrary to the first version of this table: the uniform-shape
rule.** ⛔ **Monero already rejects transactions with fewer than two outputs** —
`node/monero/src/cryptonote_core/blockchain.cpp:3263`, verified in the source. **§4.3.3
costs zero bytes and zero computation.**

📐 **On per-block computation, since it is the question that produced this revision:
essentially nothing changes.** A block is 300 KB whatever it carries, so a verifier's
per-block budget is fixed; making transactions bigger reduces **throughput**, not
per-block work. ⛔ **The cost lands on the UTXO cap instead — §4.**

📐 **The correction that matters is not the number — it is that ~2.2 KB was a 2026-08-22
estimate for a differently-specified option, restated as a result.** ✅ **The conclusion
is unchanged and is not close:** ~2.46 KB against a ~150 KB relay ceiling has three
orders of magnitude of headroom, and M-3 is still closed. **But "Monero parity" is not
true, and "~137 tx/block" is not true.**

⬜ **What would settle it:** measure a real 2-in/3-out AGC transaction once the ring
binding exists. **Until then quote the range, never a point.**

📐 **Recorded as available rather than rejected, because it is the honest fallback and
the room should know its price:** ***7.2 GB is not the price of privacy in general — it
is the price of consensus being able to COUNT money it cannot SEE.*** ✅ **That sentence
is now the reason the cost is gone: AGC stopped requiring consensus to count blindly.**

---

### G — Plaintext city tag on **every output** ("Version 1") ⛔ REJECTED 2026-08-28

**Proposed** (founder, the same day he adopted F): if the destination is public anyway, why
keep the per-output tag committed? Publish it everywhere and drop the ring-binding
conjunct too.

⛔ **It collapses every ring signature on the chain.** Decoys are selected by **age
distribution, never by city**, so a spender's sixteen ring members are scattered across
the roster. Publish the tag on every output and an observer reads the sixteen tags and
keeps the one matching the declared destination.

**Expected matching decoys ≈ `15 × p`, `p` = that city's share of outputs** `[COMPUTED —
assumes decoys drawn in proportion to city share, ignoring age weighting]`:

| City's share of outputs | Expected matching decoys | Anonymity set |
|---|---:|---:|
| 1% (a very large city) | 0.15 | **≈ 1.15 of 16** |
| 0.1% | 0.015 | **≈ 1.02** |
| a town at `ROSTER_MIN_POPULATION` | ~0.001 | **1.00 — broken every time** |

⛔ **And the damage is not confined to the person who chose it.** Ring decoys are *other
people's* outputs. Marking a Berlin output known-spent kills it as a decoy in the rings
of users everywhere else, who made no such choice — **Monero's historical traceability
cascade, reintroduced structurally rather than statistically.**

📐 **The line that decided it:** **G's entire benefit over F is roughly 200 bytes** — one
conjunct on a proof that already exists, sharing its challenge. *Not a trade-off; a bad
deal on its own terms.* [`rejected-ideas.md`](rejected-ideas.md) BSC-5.

---

### H — Two transaction classes: settlements grouped apart from payments ⛔ REJECTED 2026-08-28

**Proposed** (founder): isolate the leak — put all demurrage settlements in one group with
the public tag, and keep real payments in a fully private group.

**Three independent kills:**

1. ⛔ **It reverses the founder's own ruling.** **F-6: one shape, unconditionally** — never ship
   a shortcut path. He established it while killing option B.
2. ⛔ **The classes cannot hold, because they are the same coins at different times.**
   Every output created by a payment **must be refreshed by a settlement once per
   epoch** (§3.2(3)). *Payment → settlement → payment → settlement*, crossing the
   boundary monthly. **The private class drains into the public one on a timer nobody can
   switch off.**
3. ⛔ **It inverts the protection it is trying to provide.** Settlements are **mandatory
   and monthly for every output**; real commerce is occasional. **Settlements are most of
   the traffic — they are the crowd.** Split them off and real payments are left hiding in
   the small half.

✅ **What it surfaced, and this is why the proposal earned its keep:** ⛔ **the two classes
already leak, today, by output count.** A payment carries **three** outputs (recipient,
change, peel-off); a refresh carries **two**. No cryptography required. **F-6 was already
being violated and nobody had noticed.** Fix adopted the same day: **always emit three
outputs** (`architecture.md` §4.3.3). [`rejected-ideas.md`](rejected-ideas.md) BSC-6.

---

### 📐 The sentence under every kill above

> **Consensus cannot control money it cannot see, and every proposal to let it try names
> a holder.**

Four instances now: the Foundation's custody trilemma, FCMP dummy churn's key-custody
trilemma, Option B's view-key trilemma, and the accounting half of every one of them.
⛔ **Put this at the top of the next proposal, not at the bottom.**

### ⬜ And one constraint that survives every option

**Every output refreshes once per epoch (§3.2(3)), so verification multiplies across the
whole UTXO set** — ⚠️ *(the cap was re-derived 2026-08-28: throughput-bound, ≈1.29M wallets at one payment/month — §4)* ~~a cap of ~3.5M outputs~~ against Monero's ~100M, and §4 notes that
estimate prices one proof per output when a transaction carries four. **It is a demurrage
property, not a cryptographic one. No option above touches it.** AGC will be a smaller
chain than Monero by construction; that is survivable, and it is not fixable.
