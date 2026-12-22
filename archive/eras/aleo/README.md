> ⛔ **ARCHIVED 2026-09-18. This is the Aleo design, and it is no longer live.**
> D-8 moved AGC to **its own chain, merge-mined with Monero, with fees paid in AGC**. The live
> design is [`../docs/`](../../../docs/README.md). This folder is kept intact as a dated record:
> **never edit it in place.** Its `docs/…` paths refer to itself, as it was.
> What still carries over is restated in `../docs/design.md`; Mechanism 3's full reasoning
> (`phase-1.md` §6) is still best read here.

# `docs/` — what AGC is building

**AggoraCoin on Aleo. Phase 1 is two mechanisms.**

1. **The annual city deposit** — a fixed sum of AGC into every roster city's treasury, each
   year, identical for every city.
2. **Demurrage routing** — coins lose value as they sit; when a coin moves, the lost value
   goes to one city's treasury, **chosen by the holder in their wallet.**
3. **The city payout** — a treasury pays an individual **for work, in stages.** They bid on
   aggora.org; `m` of `N` judges approve; a **CODE** is issued which they put in their
   wallet. **Nothing is released on approval** — the chain pays **25%, 50%, 75%, 100% as the
   work is completed**, against signed progress attestations the wallet carries from
   aggora.org. **The chain never judges the work.**

That is the whole of Phase 1. Two inflows, one outflow.

## 🎯 The end goal of Phase 1

⛔ **Phase 1 is not finished when the three mechanisms work. It is finished when the
mathematics is cheap and the throughput is known.** Everything else here is design that can
wait; these two are the deliverable.

- **G-1 — Bound the upkeep.** Settling demurrage on one spend must cost **O(1) in the coin's
  age**, not O(n), measured in Aleo execution units. ⚠️ **The rule as specified today is
  O(n): worst case 7,909 multiply-and-floor steps under the flat rate, and the cost is worst
  exactly for the dormant coins the mechanism exists to charge.** ✅ Answered 2026-09-18: the
  table, measured at 2,139 µc per spend (`../archive/experiments/aleo-upkeep/RESULTS.md`).
- **G-2 — Measure the throughput.** AGC spends per second, sustained, and the wallet
  capacity that implies.

⛔ **The optimisation is a change to the consensus rule, not an implementation detail** —
the per-step floor does not survive regrouping, so a faster computation produces a
*different number*. It must be settled **before genesis**.
[`phase-1.md`](phase-1.md) §0 has the arithmetic, the three candidate rules, and the
throughput table.

## 📐 AGC is two layers

| | **Decision layer** | **Economic layer** |
|---|---|---|
| | **aggora.org** | the Aleo blockchain |
| **Decides** | *whether* money flows, to *whom*, *why* | nothing |
| **Holds** | no money | all of it |
| **Enforces** | nothing about money | that the arithmetic is exact and an approval is single-use |

**Two things cross between them, both carried by the user's wallet and neither forgeable by
it:** the **CODE** that creates an award, and the **progress attestations** that release it
in stages — [`phase-1.md`](phase-1.md) §6.2–§6.4. Mechanisms 1 and 2 live entirely in the
economic layer and never touch aggora.org.

⛔ **The chain never contacts aggora.org.** No blockchain can fetch a URL. Progress reaches
consensus **carried by the user and signed by the decision layer** — the user cannot forge
it, and no oracle or bridge is involved. §6.3, worth reading before anyone designs one.

⛔ **What follows from that, and it is the sentence to carry away:** the chain cannot see the
case, the evidence or the reasoning — **it sees `m` signatures.** So every guarantee about
*why* money moved lives in the decision layer and is **not** protected by consensus. What
consensus guarantees unconditionally is narrower and worth having: a city can never pay more
than it holds, never pay twice on one approval, and never be paid out by anyone but its own
judges.

## Read in this order

| | |
|---|---|
| **[`phase-1.md`](phase-1.md)** | **The specification.** Both mechanisms stated exactly, with the integer arithmetic, what is public, the invariants, and the boundaries Phase 1 deliberately does not cross. |
| **[`phase-1-open-questions.md`](phase-1-open-questions.md)** | **The eighteen questions that block code**, each with a recommendation. Q1 (the deposit's amount) and Q3 (Aleo's permanent upgrade mode) block genesis and deployment; **Q9 (is `signature::verify` callable in `finalize`?) blocks the first line of Leo**; **Q10 (managing the judge keys across ~15,000 cities) is the largest operational risk in Phase 1** and is not a cryptographic problem; **Q16 is the largest trust question in Phase 1** — whether the CODE carries the judges' m-of-N or only aggora.org's word; and **Q17 decides whether a city can default on finished work.** |
| **[`decision-record.md`](decision-record.md)** | **How AGC got here, in one cold read.** D-1 the base change · D-2 the reset · D-3 the two layers · D-4 the end goal · D-5 Leo/Aleo · D-6 the `k(n)` table · D-7 zero upkeep, flat rate — each with its evidence and its epistemic level. Also what the test suite proves, and what a green suite does not. |
| **[`base-comparison.md`](base-comparison.md)** | **Leo/Aleo vs Aztec vs Noir, scored only against §0's end goal.** Recommendation: stay on Aleo — it is the only one of the three where G-1 can be answered with a measurement this quarter. |
| **[`reset-2026-09-17.md`](reset-2026-09-17.md)** | **What was set aside and why it is not lost.** Deferred is not rejected, and the difference matters. |

## The picture

**[Three Flows, Two Layers](https://claude.ai/artifact/SpNNi2wkaV8xuTwYPt5Z4M)** — the whole
of Phase 1 drawn: two inflows into a city treasury, one staged outflow to a resident, and
the aggora.org / chain boundary that only a wallet crosses. Includes the demurrage schedule
with its surcharge kink at month six, and the drawdown ladder. ⚠️ **The surcharge kink is
stale — removed 2026-09-18, the rate is flat (`phase-1.md` §4.2).**

⚠️ **The specification is the authority where the picture and it disagree.** The diagram is
drawn from `phase-1.md` and will go stale before the spec does.

## The boundary with `archive/eras/monero/`

**[`../archive/eras/monero/`](../monero) is the Monero-era plan** — 24 documents, quarantined on
2026-09-17. It holds the purpose, the economics, the invariants, the reasoning behind every
rejected idea, and two full adversarial reviews. **Most of it is still right.** What changed
is the base underneath it, then the scope on top of it.

⛔ **The rule, and it has one job — to stop the corpus growing a contradiction:**

> **`docs/` says what AGC is building. `archive/eras/monero/` says what AGC once planned.**
> **Never edit `archive/eras/monero/` to make it agree with `docs/`.** Write the new thing here and
> let the old plan stay what it was.

**Two documents in `archive/eras/monero/` are still load-bearing and should be read before anything
here:**
- **[`../archive/eras/monero/AGC-core-requirements.md`](../monero/AGC-core-requirements.md)** — the
  invariants, written deliberately to outlive a change of framework. It did.
- **[`../archive/eras/monero/ALEO-BASE-CHANGE.md`](../monero/ALEO-BASE-CHANGE.md)** — the register of
  what the move off Monero preserved and what it broke, and the per-document standing of
  everything in that folder.

## State of the code

✅ **[`../reference/phase1-math/`](../../../reference/phase1-math)** — the consensus arithmetic as
a tested Rust model, 18 tests green. `cargo test --release -- --nocapture`.

⛔ **No Leo program yet.** No Leo program yet. `phase-1-open-questions.md` Q1, Q3 and Q7 name what has to
be decided before the first line is written.

## What has not changed, and will not

**External cryptographic review is still required before mainnet.** This reset took **two
and a half** of G7's four problems out of Phase 1's scope — R8's *threshold* is in, only its
*blindness* is deferred — and **it did not take out the audit.** Phase 1
rests more weight on a single Leo program than the old design ever rested on any one
component, and `I-9` — no under-constrained proof — is now the whole game.
