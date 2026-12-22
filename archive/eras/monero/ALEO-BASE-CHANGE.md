# The base change — Monero → Aleo. What travelled, what stayed, what each doc is worth now

> ### 📐 Written 2026-09-17 by the Professor, at the founder's request
>
> **Quote this block, do not paraphrase it.** Every document in this directory points
> here for its Aleo standing. Eight documents in this corpus once each paraphrased one
> constant's meaning slightly differently; correcting the paraphrases was never the fix.
> One canonical block is.
>
> **Last updated:** 2026-09-17

## 0. What happened, at the two epistemic levels that matter

**The founder's decision `[DECIDED 2026-09-12]`.** AGC moves off Monero and onto **Aleo**.

**My assessment of what that costs `[CANDIDATE, not certified]`.** Researched
2026-09-12 from the Aleo documentation and snarkVM source, recorded in
an internal planning record (not published). ⛔ **It has not
been through the Cryptographer or the Adversary.** Nothing in §2 or §3 below is a
decision; it is a first pass at what survives, and every line of it is arguable.

⛔ **The external-audit requirement is untouched by any of this.** `architecture.md`
Phase 5 and G7 both still require it. A change of base does not clear a single gate.

## 1. The one-sentence headline

**On Aleo, AGC stops being a chain and becomes a program.** That is not a deployment
detail — it is the fact every line below follows from. AGC no longer owns its
consensus, its block schedule, its fee currency, or its issuance.

## 2. What the base change makes *easier* `[DERIVED, candidate]`

- **G7 shrinks, genuinely.** The four-statement CLSAG aggregation proof, **R-9**'s
  ring binding, and **D-4**'s decoy-age distortion all **vanish** — a spend proves
  membership in the whole record set and computes demurrage on the *real* record, so
  there is no ring to bind and no decoy distribution to defend.
- **W1's cost problem dissolves with them.** The 75 ms/output verify floor Heiko
  measured was a floor for *Sigma-protocol OR-proofs over a roster*. That primitive
  is no longer on the spend path, so `notes/w1-accumulator-candidate.md`'s Curve Trees
  recommendation is moot as a *fix* — keep it as the derivation, not the plan.
- **R8 — the hardest of the four — may become a standard pattern.** Threshold blind
  signatures possibly reframe as Zcash/Semaphore-style **set membership plus a
  nullifier**: approval inserts `cm = H(Q, r)` into an on-chain approved set, the
  claimant proves an opening of *some* `cm` and publishes a nullifier. The platform
  sees `cm`, never `Q` (**I-3**), and the claim is unlinkable to the approval.
  ⚠️ `[CANDIDATE — needs the Cryptographer and the Adversary.]` Unpriced: Merkle
  maintenance in `finalize`, and anonymity-set size per window.
- **Accounting ports cleanly.** **M-5** is gone. `finalize` does
  `treasury[city] += owed`; amount and city are public, which is **parity with the
  post-H-5 design, not a regression** (see `amount-privacy-trilemma.md`).

⛔ **Replaced, not removed.** All of the above is bought with new trust: **Varuna,
snarkVM, the Leo compiler, and the SRS**. That trust has already failed twice. And
AGC's own Leo program needs an **under-constraint audit** — **I-9** stands unchanged.

## 3. What the base change *breaks* `[DERIVED, candidate]`

- 🔴 **The economics do not port at all, and this is the expensive half. There are no
  miners.** Every counterparty in the element scheme is a miner:
  **Air** drains surplus *to miners*, **Fire**'s residue decays *to miners*, **Water**
  moves freshly-mined coins *from* miners to cities, and **Earth** mints alongside a
  *block reward that no longer exists*. ⛔ **Four mechanisms, one missing counterparty.
  This is the first thing to redesign, and it is not a renaming.**
- 🔴 **Issuance is not ours.** `Monero-framework-limits.md` §5's finding — *the money
  supply is inherited, not designed* — does not become false, it becomes **vacant**.
  The tail that sizes Earth's `X` is gone. **R-23** and the §5 inheritance both reopen.
- ⚠️ **Fees are denominated in ALEO, not AGC (`N-2`).** A currency whose users must
  hold a *different* currency to spend it is a new constraint on the purpose.
- 🔴 **`N-3` — the upgrade constructor is forever, and `@admin` violates `I-8`.**
  Aleo's upgrade mode is fixed at deployment. An admin-upgradable program is not a
  currency with no privileged party.
- 🔴 **`G14`/`C-5` is NOT solved — it got no easier.** Aleo's block seed is a public
  function of round, timestamp and previous hash `[read in snarkVM source]`. The leader
  influences round inclusion and the timestamp, so a validator — or a submitter
  colluding with one — **can grind**. Same class as RANDAO. **Of the four G7 areas,
  this is the only one the base change did not shrink.**
- ⚠️ **`N-5` trusted setup and pairing assumptions.** New to AGC.
- ⚠️ **`N-6` censorship surface.** ~25–33 identifiable, staked validators can decline
  to include a named program. Jean's lane; touches **G6**.
- ⚠️ **`T-2` is better and still not enough.** ~50× more throughput *if AGC had all of
  Aleo's ~50 TPS* — still about **15× short** of 771 tx/s. **The L2 remains required,
  not optional.** The conclusion of `L2-layer-considerations.md` survives; its
  arithmetic is Monero's.
- ⚠️ **New privacy surface.** Function names are public, so **R-4** (refresh
  indistinguishable from a spend) needs **one function shape for every spend class**.
  Aleo addresses are long-lived with no stealth addresses, hidden only by encryption;
  records carry the sender's address to the recipient by default; and a phone may need
  a **delegated prover that sees the inputs** — a trusted party on the spend path.

## 4. Correction to my own earlier work

`aggora-coin@ba23658` (2026-08-28) recorded *"a change of base now offers nothing."*
⛔ **That was wrong, and it was mine.** It scored replacement *chains* and so missed
**B-4**'s real value and the whole `N-1…N-6` class. The scorecard in
`Monero-framework-limits.md` is superseded on that point. **Recorded here rather than
quietly rewritten, because the reasoning that produced the error is the useful part.**

## 5. Per-document standing

**Every document travelled.** Nothing was left behind and nothing was copied, so there
is exactly one of each. Three of them have **Monero as their subject** — they are cited
as base-history, and they are not live design.

| Document | Standing under Aleo |
|---|---|
| `Purpose.md` | ✅ **Unaffected.** The purpose was never base-dependent. |
| `AGC-core-requirements.md` | ✅ **The keystone, and it travels by design.** ⚠️ **I-8** is now at risk from `N-3`; **I-9** stands. |
| `Social_layer_Aggora_Requirements.md` | ✅ **Unaffected.** |
| `Foundation-as-a-mechanism.md` | ✅ **Removal record; its kills still govern Fire.** |
| `amount-privacy-trilemma.md` | ✅ **Arithmetic, so base-independent.** ⚠️ Aleo's public `finalize` is parity with the post-H-5 design. |
| `rejected-ideas.md` | ✅ **Travels — it is the reason dead ideas stay dead.** ⚠️ Kills that turned on a *Monero* mechanism must be re-asked, not assumed. |
| `Earth-as-a-mechanism.md` | 🔴 **Mint survives, counterparty does not.** No block reward to mint alongside. |
| `Air-as-a-mechanism.md` | 🔴 **Drain survives, destination does not.** "→ miners" has no referent. |
| `Water-as-a-mechanism.md` | 🔴 **Redistribution survives, source does not.** No freshly-mined coins. |
| `Fire-as-a-mechanism-for-Foundation.md` | 🔴 **Mechanism survives, residue destination does not.** ✅ Jean's F-8 closure is unaffected. |
| `city-treasury.md` | ⚠️ **`T/(T+H) = d/(σ+d)` and the symbol table survive.** The keyless-treasury *construction* changes; Aleo mappings are public. |
| `Economics-checks.md` | ⚠️ **Method survives; every figure derived from a block reward is void.** |
| `economy-design-diagram.md` | ⚠️ **Same — and §2.1's second table was already flagged pre-Fire on 2026-08-28.** |
| `architecture.md` | ⚠️ **The design travels; the base beneath it does not.** ~140 Monero references. Phase 5's audit requirement is unchanged. |
| `roadmap.md` | ⚠️ **The gate register travels.** Gates tied to the Monero C++ port are **void, not done**. `G14` is untouched by the move. |
| `g7-competency-profile.md` | ⚠️ **Needs re-sequencing, not deleting** — §2 above inverts its difficulty ordering. |
| `How-to-implement-demurrage-to-the-cities.md` | ⚠️ **Decay half survives, with its six corrections.** The routing half was Monero's problem and dissolves. |
| `deanonymization-review.md` | ⚠️ **D-1…D-8 need re-rating against Aleo's leak surface** (§3: public function names, long-lived addresses, delegated prover). |
| `r5-open-questions.md` | ⚠️ **Subject survives; the `city-tag` crate it asks about did not travel.** Re-ask each question against the Leo program. |
| `L2-layer-considerations.md` | ⚠️ **Conclusion survives (`T-2`, §3); arithmetic is Monero's.** Still Phase 6. |
| `Monero-framework-limits.md` | 🗄️ **BASE-HISTORY.** Subject is Monero. ⚠️ §5's supply finding is now vacant; the scorecard is superseded by §4 above. |
| `Block-size-constraints.md` | 🗄️ **BASE-HISTORY.** Subject is Monero's block size. ⛔ **Candidate D dissolves** — Aleo removes the constraint it was built for. Keep the derivation. |
| `FCMP-and-launch-anonymity.md` | 🗄️ **BASE-HISTORY.** Subject is Monero's FCMP. Not on AGC's path any more. |

## 6. What stayed in the Monero-era repo, and why

`the archived Monero-era repository` — **read-only archaeology.** Its git history is the
ground truth `architecture.md` §14's provenance notes rest on, so it was left intact
rather than cloned.

| Left behind | Why |
|---|---|
| `node/` (1.2 GB) | The rebranded Monero checkout and the C++ overlay. Dead on Aleo. |
| `reference/` (397 MB) | The Rust prototypes. `city-tag` and `spend-proof` are the constructions that **vanish**; `city-dataset` and `demurrage-core` port as **logic, not code**. |
| an internal planning record (not published) | `spec-1-1`…`spec-5-2` are Monero C++ stories (epoch-tag serialization, node build wiring). ⛔ **Void, not portable** — Phase 1–3 must be regenerated against the Leo program. |
| an internal planning record (not published), `specs/` | Epics and the Phase-1 `SPEC.md` derived from the Monero design. Same: regenerate. |
| Git history | Intact and in place. Cite `aggora-coin@<sha>` for anything before 2026-09-17. |

### How to read a `reference/` or `node/` path in these documents

**About 88 citations across this corpus name a file under `reference/` or `node/`. Those
directories are not in this repo.** They were deliberately not rewritten: a partial link
rewrite is worse than none, and every one of them is genuinely a citation of the Monero
era rather than a pointer to live code.

**Resolve any such path against `the archived Monero-era repository/`**, and read it as
*"this is what the Monero prototype did"* — never as *"this is where to change it."*
⛔ **There is no code in this repo yet.** The heaviest concentrations are `roadmap.md` (19),
`architecture.md` (13), `r5-open-questions.md` (11) and `city-treasury.md` (10); treat a
dense run of them as a reliable signal that the section is describing the old base.

⚠️ **The three agent sanctums were MOVED, not copied** — there is exactly one Ege, one
Heiko, one Jean, and they live in this repo. A redirect signpost stands at the old path
so an agent launched from the wrong root says so and stops, instead of being reborn as
a stranger with the same name.
