# The decision record — how AGC got here, and what is now settled

> ### 📐 Written 2026-09-17 by the Professor, at the founder's request
>
> **One read, cold, and you should understand every decision AGC now rests on and why.**
> Written on the day the base was settled, from five sessions that moved fast.
>
> ⛔ **Epistemic levels are on every claim and are not upgraded by how confident the
> session felt.** `[DECIDED]` is the founder's call. `[MEASURED]` came out of running code.
> `[DERIVED]` is my reasoning. `[RESEARCHED]` came from vendor documentation.
> `[OPEN]` is undecided.

## D-1 · AGC leaves Monero for Aleo `[DECIDED 2026-09-12]`

**Why it had to happen.** Heiko measured the old design at **937 KB per output and a 75 ms
per-output verify floor** at a roster of 15,000. My own W1 research established that floor
was **not unclaimed optimisation** — it is genuine for any Sigma-protocol OR-proof, because
verification always collapses to an N-term linear combination over the roster.

📐 **Monero did not fail AGC on cryptography. It failed on per-transaction cost that lived
inside the proof and scaled.** ⚠️ **That sentence is the test every later decision was
measured against, and it is the founder's framing, not mine.**

⚠️ **I was wrong about this before I was right.** On 2026-08-28 I recorded that *"a change
of base now offers nothing."* That scored replacement **chains** and missed both `B-4`'s
value and the entire `N-1…N-6` class. Corrected in `ALEO-BASE-CHANGE.md` §4 rather than
quietly rewritten, because the error is the instructive part.

## D-2 · Phase 1 is three mechanisms `[DECIDED 2026-09-17]`

**The reset closed the problem that was blocking everything else.** Air, Water, Earth and
Fire each drained to or from **miners**, and Aleo has none. Four mechanisms, one missing
counterparty, and no story could be written around it.

📐 **The test that dissolved four mechanisms at once: name both ends of every flow.** A
mechanism whose counterparty is *"the miners"* was never a mechanism — **it was an
inheritance from Monero that nobody had re-derived.**

All three survivors have two real ends: the program mints to a city; a holder pays a city; a
city pays a resident. See [`reset-2026-09-17.md`](reset-2026-09-17.md) for what was set
aside — **deferred, not rejected.**

⚠️ **I got the scope wrong first.** I inferred *"inflow-only"* from *"keep things simple"*
and argued for it at length; the founder put the outflow back the next turn. 📐 **A simplification
the professor infers is not a scope decision the owner made** — and the tell was in front of
me, since every document in `archive/eras/monero/` assumes cities eventually spend.

## D-3 · AGC is two layers `[DECIDED 2026-09-17]`

**The decision layer is aggora.org. The economic layer is the chain.** The only things that
cross are a **CODE** and **progress attestations**, both carried by a wallet that cannot
forge either. [`phase-1.md`](phase-1.md) §6.1.

📐 **`archive/eras/monero/` always had "the platform" in it — an entire document is about it — but no
document ever drew the boundary, which is why it kept being re-argued.** Naming what was
already there was real work.

⛔ **The consequence, stated without hedging: the chain sees `m` signatures and nothing
else.** Every guarantee about *why* money moved lives in the decision layer and is **not
protected by consensus.** What consensus guarantees is narrower and worth having: a city
cannot pay more than it holds, cannot pay twice on one approval, and cannot be paid out by
anyone but its own judges.

## D-4 · The end goal of Phase 1 is the upkeep and the throughput `[DECIDED 2026-09-17]`

**Not the payout design. The mathematics.** [`phase-1.md`](phase-1.md) §0.

- **G-1** — settling demurrage on one spend must cost **O(1) in the coin's age**, measured
  in Aleo execution units.
- **G-2** — AGC's sustained spends per second, and the wallet capacity it implies.

📐 **And the upkeep problem has a shape worth naming: the cost is worst exactly where the
mechanism is pointed.** Demurrage exists to charge coins that sit still, so the longer a
coin has sat — the more it owes, the more the design wants it moved — the more it costs the
chain to settle it. **The upkeep is perversely proportional to the thing being taxed.**

## D-5 · The base is Leo/Aleo `[DECIDED 2026-09-17 by the founder, on the analysis below]`

**Full comparison: [`base-comparison.md`](base-comparison.md).** The argument in one move:

📐 **One AGC spend does three things, and two of them are public work** — the `k(n)` lookup
(`n` is public) and the `demurrage_in[city]` credit (amount and city are public). **So the
winning platform is the one with the cheapest public state machine sitting next to a private
transfer.** That is the whole comparison.

| | why it lost, or won |
|---|---|
| **Noir alone** | ⛔ **No state model at all**, so the counters and the `k_table` go back **inside the circuit** — ~14 hash levels per access. **That is Monero's failure in a new costume.** Its real value is a portability hedge against `M-4`: insurance, not a base. |
| **Aztec** | ⚠️ **Right architecture, wrong year.** Its own limitations page says **circuits remain under-constrained** — that is `I-9`, the risk Phase 1 concentrates. **No ECDSA in public functions**, so the judge-signature check cannot run in the public half. Unaudited; Alpha V5 shipped July 2026 with a **critical proving vulnerability found 27 July**. And its Beta throughput target, *beyond 10 TPS*, is **behind** Aleo's ~50. |
| **Leo / Aleo** | ✅ **`finalize` is exactly the public state machine G-1 needs** — on-chain, validator-re-executed, **outside the proof.** ARC-0005 divided finalize costs by **25** this year. |

⛔ **The recommendation is narrow and was stated as such: Aleo wins because it is the only
one of the three where G-1 can be answered with a measurement this quarter.** ⚠️ **It does
not close G-2.** Even at 100% of Aleo at one slot per spend, AGC is **15.4× short** of the
771 tx/s the housekeeping requirement needs. **The base decides whether G-1 is answerable;
the L2 decides whether G-2 is.**

⚠️ **2026-09-18: the housekeeping requirement no longer exists** — the monthly refresh was
removed (D-7), so upkeep traffic is zero. **The conclusion survives for a different reason:**
a billion wallets making one payment a month still need 386 tx/s of *commerce*, 7.7× all of
Aleo. The L2 is required for use, no longer for upkeep.

⬜ **Aztec is a date, not a rejection** — re-examine at Beta, with an audit and ECDSA in
public functions.

## D-6 · `k(n)` becomes a genesis-frozen table `[RECOMMENDED, evidence complete 2026-09-18 — awaiting the founder's decision, Q0]`

**The problem `[MEASURED 2026-09-17]`.** The rule is repeated integer multiply-and-floor,
one step per epoch: **O(n)**. Worst case **2,036 steps for one spend** — ⚠️ **7,909 under the flat rate of D-7.**

⛔ **And it cannot simply be computed faster.** The floor happens at *every step* and does
not survive regrouping, so exponentiation by squaring yields a **different number** — by 7
units at n=12, **25 at n=240**. Economically ~10⁻¹⁸; **consensus-wise a fork.**

📐 **So optimising `k(n)` is not an implementation choice. It is a change to the consensus
rule, and it must be settled before genesis.**

**The recommendation: a genesis-frozen `k_table[n]`.** `[MEASURED]` **123.6 KB for the entire
range to zero under the flat rate (was 31.8 KB); 9.4 KB for fifty years.** O(1) per spend.

✅ **And the architecture already makes it nearly free:** `n` is **public**, so `k(n)` need
not be inside the proof at all. The transition proves `owed` against a *given* public `k`;
`finalize` checks `k` against the table. **The expensive part leaves the circuit.**

✅ **The condition is met `[MEASURED 2026-09-18]`.** Rather than find snarkVM's cost table,
the program was run on a local chain and the fee read off the accepted transaction: **table
2,139 µc per spend; the rule computed at its true worst case, 164,922 µc — 77×.** A mapping
read turned out to cost ~10 arithmetic instructions, and the table still wins even against a
one-year loop. Full table: [`../archive/experiments/aleo-upkeep/RESULTS.md`](../../experiments/aleo-upkeep/RESULTS.md).

## D-7 · Zero upkeep: no refresh, and a FLAT 0.5%/month `[DECIDED 2026-09-18 by the founder]`

**The monthly refresh is removed. The upkeep is zero.** A holder who does not transact costs
the chain nothing. Under monthly refresh, a billion wallets needed 386 tx/s of housekeeping
alone — 7.7× all of Aleo — and each refresh was a fee paid just to keep holding.

**Three decisions, in the founder's order:**
1. **No upkeep transaction.** Demurrage is settled only when a coin moves.
2. **A city receives demurrage whenever the coin next moves** — *"it is okay, whenever the
   demurrage value arrives to the city."* Exact in amount, lumpy in time.
3. **The wallet shows the truth at all times:** the value actually owned, and on sending, how
   much goes to demurrage. Computed locally and exactly — `phase-1.md` §4.5.

⛔ **And the dormancy surcharge is removed with it — the rate is flat 995/1000 at every age.**
Not optional once (1) was decided: 📐 ***zero upkeep requires a memoryless decay.*** A rate
that rises with age pays holders to reset the age with a self-send — 8.2% a year under the
surcharge — and a self-send cannot be told apart from a payment. The founder chose flat 0.5% over a
steeper flat rate and over keeping the surcharge (~64 tx/s at 1B). `phase-1.md` §4.2.

**Given up, knowingly:** the extra push on long-dormant value (~5.8%/yr for a year-long hold,
not ~14%); the monthly rhythm of city inflow; demurrage on coins whose keys are lost.
⬜ **Open for the Adversary:** spend ages are no longer uniform, so the public age per spend is
a richer fingerprint — `archive/eras/monero/deanonymization-review.md` D-1/J-16 need re-rating.

## What is now proven, rather than asserted

**[`../reference/phase1-math/`](../../../reference/phase1-math) — 19 tests, all green** (updated 2026-09-18 for the flat rate). Each one
corresponds to a claim in `phase-1.md`; **a failure there means the spec is wrong, not the
test.** `[MEASURED 2026-09-17]`

| Claim | Result |
|---|---|
| The table **is** the stepwise rule | ✅ exhaustively equal for every `n` to the absorbing epoch, and past it |
| Worst-case steps | ✅ **7,909 steps** (was 2,036 under the surcharge); 120 at ten years dormant, 600 at fifty |
| Table size | ✅ **123.6 KB** full (was 31.8 KB), **9.4 KB** for fifty years |
| Precision changes the result | ✅ differs by 13 → 69 as `n` grows — **option B is excluded on evidence** |
| `owed` is the **minimum** integer satisfying the rule | ✅ verified, and `owed−1` verified to violate it |
| `owed + spendable == amount`, always | ✅ no value created or destroyed, over 1,440 cases |
| The rate is **flat** at every age | ✅ checked step by step to 1,200 epochs |
| **A refresh never saves the holder anything** | ✅ and **fails immediately if the surcharge is restored** — the D-7 invariant |
| A late-admitted city gets no windfall | ✅ and the zero-default bug is demonstrated |
| Counters only rise; **R-14** holds | ✅ over a 4,000-epoch random walk, with **492 releases correctly refused** |
| Four tranches pay **exactly** the total | ✅ no dust, including hostile totals like 10,001 and `u64::MAX` |
| Naive slice-summing loses money | ✅ **1 unit lost on 10,001** — the bug is demonstrated so it is not re-introduced |
| Progress ratchets strictly | ✅ a replayed attestation pays nothing |

⚠️ **One test failed first, and it was the test.** I checked the decay rate as
`k(n+1)*1000/k(n)`, which truncates to 994 — **the same flooring trap §0.2 is about, met in
a test rather than in consensus.** Kept as a comment there.

⛔ **What a green suite does NOT prove:** it says nothing about circuit soundness. **`I-9` —
no under-constrained proof — is untouched by any of this, and is now the largest technical
risk in Phase 1.** Nor does it replace external review: `archive/eras/monero/architecture.md` Phase 5's
audit requirement survived the base change, the reset, and this test suite.

## Measured about Aleo itself, on 2026-09-17

`[MEASURED — 12 consecutive mainnet blocks at height 22,046,282–22,046,293]`

- **Mean block time: 2.73 s.** Real, not a vendor figure.
- **The chain is essentially idle: one transaction across twelve blocks.**

📐 **Read that carefully, because it cuts both ways.** It means AGC would not be competing
for blockspace today — the "25% share" row in §0.4's table is pessimistic. **It also means
Aleo's ~50 TPS has never been demonstrated under real load**, so the capacity figure remains
a vendor claim and G-2 still needs a real deployment.

## The open questions that block the first line of Leo

| | | |
|---|---|---|
| **Q0** | Which `k(n)` rule | 🔴 blocks genesis — and cannot be patched later |
| **Q9** | Is `signature::verify` callable in `finalize`? | ✅ **yes — verified on a running chain 2026-09-18** |
| **Q1** | The deposit amount, whose derivation is void | 🔴 blocks genesis |
| **Q3** | Which Aleo upgrade constructor — and `@admin` violates `I-8` | 🔴 permanent at deploy |
| **Q10** | Judge keys across ~15,000 cities | 🔴 **the largest operational risk, and not cryptographic** |

**All eighteen: [`phase-1-open-questions.md`](phase-1-open-questions.md).**

## What I would do next, and it is not more analysis

⛔ **Both G-1 and G-2 end in a number from a running chain. Neither is answerable by
reasoning, and I have taken the reasoning as far as it goes.**

**The next useful move is a minimal Leo program** — one demurrage settlement, one `k_table`
read, one counter write — deployed to Aleo testnet, with its execution units read off.
**That single measurement answers Q0 and G-1 together**, and it is the only thing that
converts D-6 from a recommendation into a decision.

✅ **Done 2026-09-18, on a local chain rather than public testnet** — same pricing, no
spending. G-1 is answered; D-6 now waits only on the decision itself.
