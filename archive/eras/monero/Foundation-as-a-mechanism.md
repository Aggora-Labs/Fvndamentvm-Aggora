# Foundation — ⛔ REMOVED FROM AGC. A mechanism that will not exist.

> 🜁 **Aleo base change (2026-09-17):** read [`ALEO-BASE-CHANGE.md`](ALEO-BASE-CHANGE.md) before acting on anything here — it is the canonical register of what the move off Monero preserved and what it broke.
>
> ✅ **A removal record, and its kills still govern Fire.** Unaffected by the base change.

> ⛔ **Ideas this document rejected live in [`rejected-ideas.md`](rejected-ideas.md)** — the reasoning that killed each one, so none is re-proposed without it.

> # 🜂 SUPERSEDED 2026-08-22 — A FOUNDATION EXISTS AGAIN, AS **FIRE**.
>
> **[`Fire-as-a-mechanism-for-Foundation.md`](Fire-as-a-mechanism-for-Foundation.md) is
> ACCEPTED and is the live design.** What it adopts is **not** what this document
> records: the funding rule is bounded by demurrage (**2.93%** of supply by year 1000, not
> 33.66%) and **the public named-payout ledger is gone**, replaced by third-party audit
> against a public aggregate counter that names nobody.
>
> ⛔ **This document is still binding in one respect, and it is the important one: the
> reasoning below still governs.** Every kill recorded here remains a constraint on any
> future change — most of all kill #1, the targeting beacon, whose replacement has
> **not yet been reviewed by the Adversary.** Read this document to know what may not
> be re-proposed; read Fire to know what was built.
>
> ### ⛔ The decision this supersedes, kept verbatim
>
> # ⛔ DECIDED 2026-08-21: THE FOUNDATION IS NOT PART OF AGC.
>
> **The founder: *"Remove the Foundation as a mechanism completely… the Foundation as
> a mechanism should not exist in AGC at all."***
>
> **There is no Foundation in AGC.** No mint, no redirect, no treasury, no
> multisig, no organizer-compensation mechanism at the protocol level. This is
> not "open pending a better shape" — the earlier status. It is closed.
>
> 🜂 **A NEW CANDIDATE EXISTS — 2026-08-22:** [`Fire-as-a-mechanism-for-Foundation.md`](Fire-as-a-mechanism-for-Foundation.md).
> It **answers kill #2** (the funding rule) by bounding the mint with demurrage —
> 33.66% of all AGC by year 1000 becomes **2.93%** *(both shares — like-for-like; Fire
> also *raises* supply by +3.02%, which is a different measure —
> [`Fire`](Fire-as-a-mechanism-for-Foundation.md) §1)*, and converges instead of
> compounding. ⛔ **It does NOT answer kill #1, the targeting beacon**, which is the
> kill that mattered. **This removal therefore still stands**, and the candidate says
> so on its own face. Read that document *after* this one, never instead of it.
>
> **This document is kept, in full, for one reason: so it is never re-proposed
> without the reasoning that killed it** (`architecture.md` §14's own rule).
> Everything below is a record of what was tried. **Nothing below is a live
> design.** Section statuses inside — "approved", "confirmed", "resolved" — are
> historical as of the dates they carry, and every one of them is superseded by
> this header.
>
> ### Why it died — three independent kills, in order
>
> | | What was rejected | Why |
> |---|---|---|
> | **1. 2026-08-20** | Transparency **as specified** — a public named-payout ledger | It *is* a target list, built to the exact specification requested. The property asked for (prove where the money goes) and the harm (a hostile government locates its highest-value dissidents) are the same artifact (§2, `architecture.md` §10.7) |
> | **2. 2026-08-21** | The **funding rule** — 50M base +1M per 2B of supply | It mints **33.66% of all AGC by year 1000** (§4.9.1). A third of the money supply, out-minting `X` itself |
> | **3. 2026-08-21** | The **entire mechanism** | The founder's decision. Recorded here |
>
> ### What was learned, and survives the removal
>
> These are the transferable results. They cost a lot to obtain and are not
> about the Foundation:
>
> - 📐 **A published quantity must be a deterministic function of already-public
>   data. The moment it depends on a private event, it is an oracle for that
>   event.** (§3.1) Sharper than *"anything consensus validates in the clear is
>   thereby public"* — that says the *value* leaks; this says the *dependency*
>   leaks.
> - ⛔ **Slow is not bounded.** §4.7 named its own unbounded-compounding property
>   at the moment of approval and accepted it as a tradeoff because it was
>   *"slower to become visible."* §4.9.1 is what that looked like once computed.
> - ⛔ **A supply-keyed rule compounds, because supply compounds.** Proposed and
>   rejected **three times** in this document alone (§4.3, §5, §4.7).
> - ⛔ **Cover, custody and transparency each relocate a problem rather than
>   solving it** unless someone can state who holds the key and what they can
>   therefore see (§7.2's custody trilemma).
> - ✅ **A mandatory-discharge rule bounds a standing balance by construction** —
>   §4.5's 70% pinned it to ~0.43× the annual inflow, peaking in year 1 and
>   declining forever. **Reusable anywhere a fund must not become a prize.**
>
> ### What this leaves open, stated honestly
>
> **`roadmap.md` G9's fourth departure — AGC inherits no development-funding
> mechanism at all — is now *resolved by decision rather than by mechanism*:
> AGC will not have one.** This puts AGC in exactly Monero's position, where the
> CCS is explicitly off-protocol and funded by voluntary donation, proposal by
> proposal. That is a defensible answer and it is now AGC's answer.
>
> ⚠️ **The human problem the Foundation was proposed for does not go away.**
> People who organize for AGC in hostile jurisdictions still take real risk and
> will not be compensated by the protocol. **That is now a stated property of
> AGC, not an oversight** — and §7's out-of-remit note (the legality, the "blood
> money" framing, whether recipients would even want to be identifiable) applies
> to any off-protocol successor just as it did here.
>
> **Last updated:** 2026-08-21

---

## 0. Why this exists — the gap it was proposed to fill

AGC inherits **no development-funding mechanism at all**. Monero funds itself
through the Community Crowdfunding System, which is explicitly off-protocol —
AGC has nothing equivalent, and `roadmap.md`'s G9 gate has named this as an
open, undecided gap rather than something defaulted into. The Foundation is
the first candidate proposed against that gap, and it asks for something
Monero's CCS was never asked to fund: compensation for people facing real
personal risk, up to and including violence from a hostile government, for
organizing on AGC's behalf.

### 0.1 The strategic rationale — why "solid money," and why it must stay bounded

**Recorded verbatim in substance, 2026-08-20, because it is the actual
criterion every sizing proposal below should be judged against, not a
preference among them.** The founder's reasoning: AGC will never be the only
currency in the world, and it will exist in real, ongoing tension with
dominant, growth-obsessed, usury-based monetary systems. Contesting that
takes genuine financial weight — the Foundation cannot be a token gesture
and still do the job it exists for. **At the same time, that same weight is
exactly what makes the Foundation worth capturing**, internally or by a
hostile actor, so it cannot be allowed to concentrate without limit either.
Both halves are real requirements held simultaneously, not a correct
instinct and a hesitation to be argued out of.

**This is why the numeric search below zigzagged, and it explains the
zigzag rather than being a new direction:** a target of 0.001% of total
supply (§4.4) failed this test on the "solid money" side — it produces tens
of thousands of AGC, not a treasury capable of contesting anything. An
uncapped percentage-of-supply mechanism (§4.3, §5) failed on the
concentration side — literally the risk being named here. **The
70%-mandatory-disbursement mechanism (§4.5) is the current best fit against
both halves at once:** it settles at a real, substantial, permanently
bounded number (57–71M depending on the funding rate feeding it) rather
than a symbolic one, and it is structurally incapable of growing into a
bigger prize over time, because it converges to a fixed ceiling by
construction rather than by hoping a drain keeps up.

---

## 1. What was proposed (2026-08-20)

A minted, demurrage-subject, publicly transparent treasury, controlled
initially by a 2-of-2 multisig (the founder and co-founder **Lucas**), expanding
over time to country-level admins performing local organizing tasks, paying
named individuals.

| | |
|---|---|
| Funding | minted (framed as new supply, like `X` — not confirmed) |
| Subject to demurrage | ~~yes — the same 0.5%/month rule as every other holding~~ ⚠️ **SUPERSEDED — see §6.1: demurrage removed entirely 2026-08-20** (*"no more demurrage mechanism, because there is discharge mechanism"*). This table records the **original proposal**, not current design |
| Transparency | full public ledger — **this was the part that got killed** |
| Governance | 2-of-2 at start (founder, Lucas), expanding to country admins |
| Recipients | named individuals, compensated for organizing risk |

---

## 2. Why the transparency-as-specified shape was killed

Three-lens adversarial review (Jean, 2026-08-20). Full record:
[`architecture.md`](architecture.md) §10.7.

- **Unmasking.** A public ledger linking a named individual, a named country,
  and a payout amount is not a privacy gap — it is a target list, built to
  the exact specification requested. The property asked for (prove where
  the money goes) and the harm (a hostile government locates its
  highest-value dissidents) are the same artifact.
- **Takeover.** A 2-of-2 multisig controlling an ongoing mint, under a threat
  model that explicitly includes state violence against the people involved,
  makes the two keyholders the highest-value physical targets in the whole
  system. Expanding to country admins multiplies the target list and adds an
  unvetted-insider vector.
- **Purpose kill, no exploit required.** The mechanism, running exactly as
  specified, hands a hostile government public evidence for a
  "foreign-funded agents" narrative that could justify the very crackdown
  it exists to offset the cost of. Separately, "who deserves compensation"
  is not a chain-verifiable fact — a coerced or rogue signer can pay anyone,
  and nothing external can tell the difference.

**Accepted by the founder, 2026-08-20.** The transparency requirement as specified
is rejected. The funding goal is not — it stays open, pending a shape that
survives review.

---

## 3. Options for a redesign — proposed by Ege, none adopted yet

Organized against the three things Jean's review named as unmet.

### 3.1 Non-identifying transparency

- **Reuse the global payout batch** (`architecture.md` §7.6 / `city-treasury.md`
  §5.6 — **not** "`city-treasury.md` §7.6," which does not exist; that
  document's §7 is "Parameters and gates" with no subsections). City
  treasuries already solved this exact problem for their own citizens'
  payouts: individual amounts hidden by batching *across the whole system*,
  not by non-publication.

  ⚠️ **Corrected 2026-08-21 (Heiko), and the correction changes what this
  option is for.** The claim that "only the aggregate outflow counter moves
  publicly" attributes to the *batch* a property the batch does not have.
  Two separable mechanisms are being conflated:

  | Property | Actually comes from | Survives a hostile/coerced keyholder? |
  |---|---|---|
  | **Aggregate outflow integrity** — the true cumulative amount that left is a public number | `city-treasury.md` §4.1 + §4.2.1's public monotonic **outflow counter** | **Yes** — consensus-forced |
  | **Recipient unlinkability** — which output belongs to whom | §5.6's **batch** (≥7 outputs, no output→treasury mapping recorded) | Yes, but see the flooding note below |

  The counter is public not because of batching but because §4.2.1 forces it:
  *"Consensus checks `debit ≤ inflow − outflow` on every release, so it must
  use the **true** cumulative outflow. Anything consensus validates in the
  clear is thereby public."* **So reusing the batch buys the Foundation
  recipient privacy and buys nothing toward proving where the money went.**
  Only the counter does that — and a counter requires the Foundation to be a
  consensus object, not a wallet (see below).

  Full derivation, with what was and was not checked:
  an internal planning record (not published).
- **A `k_in`-style publication floor.** Cities won't publish a figure until
  `k_in` deposits exist, specifically so a lone depositor is never exposed.
  Same principle: don't publish *any* per-country aggregate until enough
  recipients exist in that country in that period that the number can't be
  attributed to one person.
- **Delayed disclosure.** Publish real figures, but only after enough time
  has passed that current organizers aren't exposed by them — trades
  real-time accountability for historical accountability. Not a pattern
  AGC has built elsewhere; standard in real risk-facing funds.
- **Vetted-auditor attestation instead of a public ledger.** A small number
  of named, trusted auditors get real access and periodically attest
  "disbursed as claimed" without publishing details — moves the trust
  assumption onto a chosen few instead of the whole internet, including the
  government being defended against.

  **Confirmed 2026-08-21: the concrete mechanism for this already exists,
  untouched, in `node/monero` — but it only covers half the problem.**
  Monero's view-key split is a base-layer primitive AGC's fork has not
  modified — checked directly against `node/monero/src/wallet/wallet2.h`,
  `simplewallet.cpp` (`viewkey` command, `--generate-from-view-key`), and
  `wallet_rpc_server.cpp`, all present and unaltered. **The view key alone
  proves inflow, not outflow.** A watch-only wallet built from the view key
  detects incoming outputs by trial-decrypting them — that needs only the
  view secret — but Monero determines *spent* status by checking whether an
  output's **key image** appears on-chain, and a key image can only be
  computed from the **spend** secret. Confirmed in `wallet2.cpp:2538`:
  `td.m_key_image_known = !m_watch_only && !m_multisig && !m_background_syncing`
  — a pure watch-only wallet never learns its own key images, so it cannot
  tell whether a received output was later spent. Handing an auditor the
  view key alone lets them confirm **money arrived**; it does not let them
  confirm money **left**, or that a reported balance is current rather than
  stale-and-overstated.

  | Auditor gets | Auditor can do | Auditor cannot do |
  |---|---|---|
  | View key only | See every incoming transaction: amounts, timestamps, sender-side tx pubkeys | Tell whether any received output has since been spent — the reported balance may be stale |
  | | Do this autonomously and indefinitely from a single one-time handoff | See outgoing/disbursement transactions at all |
  | | Do this with **zero public disclosure** | Learn a recipient's real-world identity, or prove *why* a payout was made |

  **Outgoing visibility needs a second, separate mechanism: exported key
  images.** `export_key_images`/`import_key_images` (`wallet2.h:1655-1660`)
  let the spend-key holder compute and hand over key images — without
  exposing the spend secret itself — for the auditor's watch-only wallet to
  import, at which point spent/unspent status becomes accurate. This is
  Monero's standard cold-signing pattern (used for hardware/air-gapped
  wallets), also confirmed present and unmodified. **The trust shape is
  different from the view key, not just an extension of it:** the view key
  is a one-time handoff giving permanent, autonomous, keyholder-independent
  visibility; a key-image export is a **repeated, active choice the
  spend-key holder must keep making**. An uncooperative or coerced
  keyholder can simply stop exporting — the auditor doesn't get shown false
  data, but their outgoing visibility goes dark, and they can only tell
  *that* it went dark, not what happened while it did. Whether "auditor
  notices the silence" is an acceptable-enough signal, or whether outgoing
  visibility needs to be forced (e.g. batching through §3.1's global pool,
  which makes the aggregate a public fact independent of keyholder
  cooperation) is unresolved.

  **✅ There is a shape that removes the cooperation dependency entirely —
  and it does not need an auditor, a view key, or a key-image export
  (Heiko, 2026-08-21).** Make the Foundation a **consensus object with a
  public monotonic outflow counter**, the way a city treasury is, and require
  that consensus accept a Foundation spend only if it both (a) carries a
  valid signature under §3.2's keyholder structure **and** (b) advances that
  counter by exactly the amount spent. A keyholder then cannot suppress the
  accounting, because consensus rejects the spend without it. Aggregate
  integrity becomes a chain fact readable by anyone, with no trusted set at
  all.

  ⚠️ **Correction, 2026-08-21 second pass — this shape is not new, and I
  first described it wrongly.** I called it a hybrid "unlike a city treasury,
  which is keyless in both." **That was wrong.** `city-treasury.md` §5.1 is
  titled *"Authorisation is a signed message, not a key-holder"*: a city
  treasury release is authorised by a **5-of-8 threshold signature** from the
  drawn verifiers. A treasury is keyless in **custody** (no drainable key
  exists) but **keyed in authorisation**, over public accounting. The
  precedent already exists — which strengthens this option, but moves where
  the real difference lies:

  | | City treasury | Foundation as proposed (§3.2) |
  |---|---|---|
  | Custody | keyless — no drainable key exists | 1-of-2 holds spendable funds |
  | Authorisation | 5-of-8 verifiers, **bounded** — approves one specific, independently-verified payout | 1 signer, **unbounded** — any amount, any recipient |
  | Gate on "who deserves it" | an independent verification process | none on-chain |

  **So the tension with `city-treasury.md` §1 is bounded vs unbounded
  authority, not keyed vs keyless.** §5.1 also states the cost of its own
  design: with no platform backstop, verifier eligibility (**G16**) becomes
  *"load-bearing for fund security, not just for flooding."* The Foundation
  has no equivalent eligibility gate. And §5.5 flags replay protection as
  *"the most likely way to get outflow wrong — everything else here can be
  correct and the treasury still drains."*

  ⛔ **A second correction, and it cuts against the proposal itself.**
  `city-treasury.md` §5.4 records: *"Treasury releases are **necessarily**
  distinguishable from ordinary transactions: the treasury is keyless, so a
  release cannot be an ordinary signed spend — consensus must recognise it to
  validate the attestation and sufficiency. **Anything consensus must
  identify, an observer can identify.**"* Making the Foundation a consensus
  object therefore makes **every Foundation release publicly recognisable as
  a Foundation release.** If it is a *distinct* object type from a city
  treasury, its recipients' anonymity set collapses from "all treasury
  payouts chain-wide this window" to "Foundation payouts this window" — which,
  for a small organiser population, may be **one**. That is worse than the
  status quo, and it is a flaw in my own proposal, not in the Foundation.
  **The option survives only if Foundation releases are structurally
  identical to city-treasury releases and drawn from the same pool** — i.e.
  the Foundation is literally the same object type, not a parallel one. Not
  yet established as achievable.

  ⚠️ **Third: the batch's ≥7 floor does not currently hold for anyone.**
  §5.4.1 — payouts stream over 4.5 days, and differently-sized payouts
  produce differently-shaped streams, which *"can separate recipients within
  a batch, dropping the set below `PAYOUT_BATCH_MIN`."* Shape-identical
  streaming is **"Not yet designed"** (§8 confirms: *"now load-bearing"*). Any
  reliance on the batch presumes an unbuilt precondition.

  ⚠️ **Two things this requires that the Foundation does not currently have,
  and one it contradicts:**

  1. **The Foundation must hold public-integer funds, not RingCT outputs.** A
     Monero wallet has no consensus-readable balance — amounts are hidden
     commitments. City treasuries escape this only because `city-treasury.md`
     §4.3.1 made all three terms (inflow, outflow, spendable) public integers.
  2. **None of this machinery is built.** `reference/treasury/` has no outflow
     counter at all, `treasury.rs:19` still holds `balance: RistrettoPoint`
     (a hidden commitment), and `lib.rs:46` still declares O-2 open — while
     `city-treasury.md` §8 marks O-2 ✅ dissolved. Untracked doc↔crate drift,
     recorded in the note above; the doc is the newer decision and the crate
     is stale. Building the Foundation on this today means depending on a
     mechanism that is neither implemented nor on a list of things to build.
  3. ⚠️ **It sits against `city-treasury.md` §1's founding argument.** The
     treasury is keyless because *"A holder is an attack surface. Anyone who
     could authenticate as [the holder] could be coerced, subpoenaed or
     compromised into draining [it]. No such person exists to pressure."*
     That is verbatim the Foundation's own threat model, and §3.2 chose
     1-of-2 — a holder. Not necessarily wrong, but **the two decisions cannot
     both be justified from this document**, and §5.6 should not be cited as
     precedent without saying so.

  ⛔ **And the cost that matters most, if payouts go through the batch:
  §5.6's anonymity set was sized against a griefer, not a government.**
  `city-treasury.md` §5.6.7 and §8 are unhedged: the *n−1* attack needs only
  **6 manufactured payouts** to isolate one victim; the cost is a **setup**
  cost, not per-attack (a "warm stock of near-complete fake tasks" pushed to
  approval on demand, monetary cost "close to fees" since routed demurrage is
  paid back); the attacker adopts a **real but low-activity** roster city; and
  §8 records it as **"Still the only item in the payout path with no defence
  at all."** A state actor clears that bar without effort. **For the
  Foundation's stated adversary, `PAYOUT_BATCH_MIN = 7` provides
  approximately nothing.** This is not a new defect — it is an existing open
  item whose severity changes completely now that the Foundation imports a
  state-actor threat model into the payout path.

  ⛔ **THE COUNTER IS AN ORACLE, AND THE STATE CAN QUERY IT — Jean, party review
  2026-08-21. This is the finding that governs the whole section.** The leak is
  not that a single-payout window exposes an amount. It is that the counter
  answers a question the adversary gets to *ask*:

  > The security service arrests **one** suspected organiser in its country, then
  > watches the counter. If it moves within the next few windows, that person —
  > or their network — was Foundation-funded. If it does not, they are eliminated
  > and the service moves to the next name. **One arrest per query, and the
  > answer is reliable precisely because the counter was made unforgeable and
  > unsuppressable.** The property added to defeat a coerced keyholder is the
  > property that makes the oracle trustworthy.

  This is **F-8 again, one layer down** (§2). The hybrid moved the artifact; it
  did not kill it.

  📐 **The invariant this violates — Ege, same session, and it generalises past
  this mechanism:**

  > **A published quantity must be a deterministic function of already-public
  > data. The moment it depends on a private event, it is an oracle for that
  > event.**

  Sharper than the project's existing rule (*"anything consensus validates in the
  clear is thereby public"*), which tells you the **value** leaks. This one tells
  you the **dependency** leaks. City counters pass it almost by accident — Aggora
  already publishes payee and amount, so they depend on nothing private. **The
  Foundation's counter would depend on who got hurt and when.** Different object.

  ### ✅ The fix: constant-rate discharge — make the counter depend only on public data

  **Decouple the *rate* the money leaves the Foundation from the *timing* it
  reaches people.**

  | Stage | Rate | Visibility |
  |---|---|---|
  | Foundation → pool | **Fixed by rule** — §4.9's mandatory discharge applied on a fixed schedule, a deterministic function of the Foundation's balance and a published constant. **Both public.** | Counter is **computable in advance by anyone**. Arresting someone changes nothing about it. The oracle returns a constant. |
  | Pool → individuals | **Variable**, absorbing urgency | Hidden in the §7.6 global batch, mixed with every city's payouts |

  - **The oracle dies** because the counter stops depending on any private event.
  - **Batch composition stays flat too** — a constant rate in means a constant
    share of the batch, so §5.6.2's residual leak (*how many outputs belong to
    each source*) also carries no signal.
  - **The urgent case is served from the pool's buffer, never by varying the
    Foundation's rate.** ⚠️ **Varying the rate to respond to an emergency is
    itself the signal — louder than the original leak, because it is an anomaly
    against a flat baseline.** The constant rate is only a defence while it is
    genuinely constant.

  ⚠️ **Honest cost, stated as a loss and not sold as a fix (Ege's insistence):
  real-time Foundation accountability is gone.** You can no longer ask *"did they
  pay for the thing they said they would, this month."* What survives is *"the
  rule ran, and the aggregate is correct."* That is a **weaker claim**. The
  underlying trade has been constant across every version of this mechanism:
  **a number can prove integrity or reveal nothing — not both.** Every design
  killed here died of pretending otherwise.

  ### ⛔ Constant rate alone does NOT close it — and the boundary is provable

  **Jean, same session:** a constant rate *out* requires constant *demand*, and
  demand is not constant. In a quiet window the allocation stays in the buffer,
  so **buffer balance = (constant, public) in − out**, and differencing the
  balance recovers **out, per window** — the disbursement figure. Returning the
  surplus to the Foundation instead makes the *Foundation's* balance vary the
  same way. **The oracle can be moved between objects; it cannot be deleted by
  moving it.**

  📐 **The boundary, stated so the next three attempts are not made (Ege):**

  > **If (a) consensus must verify the Foundation cannot overdraw, and
  > (b) disbursement responds to need, then some publicly-derivable quantity
  > varies with need.** Consensus can only check a bound against something it
  > can read; anything it reads is public; a quantity that responds to need
  > carries need. **The only fully information-free designs are need-independent
  > ones.**

  So the question was never *whether* it leaks — it is **at what resolution.**

  ### ✅ Three mechanisms, compounding — never alternatives

  | Mechanism | Kills | Fails when |
  |---|---|---|
  | **Constant-rate discharge** (above) | The **fast oracle** — arrest-and-watch returns a constant | — |
  | **`k_found` publication floor** — publish no window aggregate until ≥ `k_found` distinct disbursements fall in it; otherwise roll forward, exactly as §4.2's `k_in` does for city inflow (*"a quiet city publishes nothing, whatever its size"*) | **Small-sum attribution** — a sum over one disbursement *is* that disbursement | Recipients are few — i.e. early |
  | **Delayed disclosure** — publish the aggregate on a lag long enough that its operational value has decayed | The attacker's ability to **act while acting still matters** | Never fully; it trades real-time accountability for historical |

  **None is sufficient alone, and they must never be written down as
  alternatives.** §3.1 already said *"these combine"* — this is the derivation of
  why.

  ⛔ **The consequence, stated plainly because it is the same one four times
  over.** `k_found` cannot be met when the Foundation has few recipients — which
  is when it is **newest and smallest**, which is when the organisers it funds
  are **least established and most at risk**. This is structurally identical to
  §5.6.6's single-payout city, the thin-batch problem at launch
  (`architecture.md:1119`), and the young-chain cold start: **one failure mode in
  four costumes — every anonymity-by-aggregation mechanism in AGC is weakest
  exactly when its users are most exposed.** Delayed disclosure is the only one
  of the three that still works in that regime, which is why it is not optional.

  ⬜ Not yet specified: the discharge schedule and constant, `k_found`, the
  disclosure lag, the buffer's size, and whether the buffer is a distinct object
  or literally the §7.6 pool.

  ⚠️ **One more inheritance that does not transfer cleanly.** §4.2.1 accepts
  that a single-payout city moves its counter by exactly that payout's amount,
  justified because *"Aggora already publishes that payout's amount and payee
  in the clear, so the counter movement is confirmation, not new
  information."* **For the Foundation the payee is deliberately not
  published** — so the Foundation inherits the leak without the justification.
  A window in which it pays one organiser publishes that organiser's exact
  compensation, and if payments are tiered by country or risk, amount is a
  selector. Whether that re-opens §2's unmasking finding through the
  accounting rather than through a ledger is a purpose-level question —
  **Jean's lane, not settled here.**

  **A further wrinkle if §3.2 ever moves off 1-of-2 to real multisig:**
  `m_key_image_partial = m_multisig` — multisig wallets don't hold full key
  images either; exporting them requires combining partial contributions
  from co-signers first. Not evaluated here; flagged for whoever revisits
  the keyholder threshold.

  This is still strictly better than a bespoke attestation scheme for the
  **inflow** half — it needs no new code and inherits Monero's existing
  audit tooling directly. **One more limitation, not yet resolved:** a
  wallet has exactly one secret view key, with no per-auditor variant —
  every vetted auditor who receives it sees identically everything the
  others do, and access cannot be revoked from one auditor without
  revoking it from the rest. Revoking *anyone* means moving the
  Foundation's funds to a freshly generated wallet and re-distributing a
  new view key to whoever remains — a real operational cost, not a free
  rotation. Acceptable if the auditor set is small and genuinely trusted as
  a group (consistent with §3.3's web-of-trust vetting); a hard problem if
  any single auditor needs individually revocable access.

These combine. Batching plus a publication floor plus a time delay is
stronger than any one alone.

### 3.2 Keyholder redundancy / coercion resistance

**Largely already designed, for a different key — port it.**
`architecture.md` §9.6 works out founder-multisig survivability against
exactly this threat model ("a government takes out several founders"),
already with worked math:

| Setup | Can lose & still act | Attacker needs | Verdict vs. state actor |
|---|---|---|---|
| 2-of-3 | 1 | 2 keys | ❌ Too fragile |
| 4-of-7 | 3 | 4 keys | ✅ Good survivability |
| 5-of-9 | 4 | 5 keys | ✅✅ Strong, more coordination |

Recommended default there: **4-of-7**, keyholders spread across
**non-cooperating jurisdictions** (a 5-of-9 clustered in one country is
*weaker* than a 3-of-5 properly spread), a **membership-rotation operation**
so survivors can heal the group after a loss, and **pre-positioned
successors** vetted in advance so rotation is fast under pressure.

⚠️ **One real difference from §9.6's original use, not yet resolved.** That
multisig can't spend anything — it only re-points the social layer, so a
coerced signature there is reversible. A Foundation multisig *can* spend. A
coerced signature here moves real money, permanently. Redundancy alone isn't
enough; pair it with **rate-limiting** — cap how much can leave per period
regardless of who signs, the same instinct behind `PAYOUT_BATCH_TIMEOUT` and
Air's per-block smoothing — so a single coerced moment bounds the damage
instead of draining the treasury outright.

#### ⚠️ Decided at launch, 2026-08-20 — 1-of-2 (the founder or Lucas alone), not §9.6's 4-of-7

**The founder's call, "for the purpose of simplicity at the start."** Not the
4-of-7 pattern above — a materially different, weaker keyholder structure,
adversarially reviewed (Jean) rather than silently accepted.

**This is not a smaller version of the 2-of-2 structure Jean's original
F-8 finding already flagged `CRITICAL` — it's the opposite trade.** 2-of-2
requires both keyholders to act, so it's fragile to loss (either one gone,
everything freezes) but resistant to a single compromised signer. 1-of-2
inverts that: losing one keyholder no longer freezes anything, but
compromising or coercing **either single keyholder alone** — not both —
is now sufficient to authorize the entire discharge. Against a threat
model that explicitly includes state violence against the people running
the Foundation, an attacker's job is now "reach the weaker of two
targets," not "reach both."

**One real mitigant, already in place before this decision, not added
because of it:** §4.9's 70%-discharge design keeps the standing balance
deliberately small at any point in time (tens of millions, not billions,
across the horizons already computed). A single coerced signature drains
*that balance*, not an unbounded treasury — bad, not catastrophic.

**One thing worth pressing that isn't obvious: "simplicity at the start"
asks for the weakest security during the highest-risk window, not the
safest one.** Early is when the Foundation is newest and organizing is
least established — closest to whatever government notices first, not
furthest from it.

**Jean's recommendation, not a kill:** if launch-simplicity is genuinely
worth it, keep 1-of-2, but pair it with the rate-limit named above —
a hard cap on how much can leave per period, regardless of which single
signer authorizes it. Doesn't fix coercion. Bounds what one coerced or
corrupted signature can take before anyone else can react. **The rate-limit
itself is still unspecified** — no number chosen, no period defined.

### 3.3 Admin vetting against hostile-state infiltration

The least cryptographic of the three, and the one with no built pattern to
port. No option here is a proof, unlike §9.6's threshold math — all of them
raise the cost of infiltration without closing it:

- **Tenure before authority**, mirroring cities' own 3-month quorum wait.
- **Web-of-trust vouching** — multiple independent existing admins must
  vouch, so one compromised recruiter can't unilaterally seat a plant.
- **Probationary, scope-limited access** — new admins get visibility before
  spending authority, promoted only after a track record.

**Say this plainly, and keep saying it:** this gap may not be closeable by
design alone.

---

## 4. Economic sizing — ⛔ FUNDING REOPENED 2026-08-21. No mechanism stands.

> ⛔ Registry entry: [FND-3](rejected-ideas.md#fnd-3) — all five sizing shapes and their verdicts in one table.

> 📐 **Symbol note, 2026-08-21.** Every `s` in this document means the **bootstrap
> subsidy**, which was **removed from AGC entirely** (`architecture.md` §10.3) — never
> a city's spend rate. That second meaning was renamed **`σ`** on the same day to end
> the collision; see `city-treasury.md` §6.5's symbol table. **Nothing in this document
> refers to `σ`.**

> ⛔ **The approved funding rule was closed by the founder on 2026-08-21**, the day
> after it was approved, on §4.9.1's arithmetic — it mints **33.66% of all AGC
> by year 1000**. **§4.9 carries the decision, what precisely is closed, and the
> criteria a replacement must meet.** Read that first; everything below is now
> the record of five rejected shapes rather than a path to a live one.
>
> **The scoreboard, so the search does not circle:**
>
> | | Shape | Why it died |
> |---|---|---|
> | §4.1 | 10% of `s` (a redirect) | superseded by the mint decision — **but see below, that decision is now reopened** |
> | §4.2 | flat 50,000,000/yr from year 10 | seam discontinuity against §4.1 |
> | §4.3 | fixed floor + step per **1B** of supply | percentage-of-supply in disguise; unbounded compounding |
> | §4.4 | precise 0.001%-of-supply target | **too small** — "tens of thousands, not a treasury capable of contesting anything" (§0.1) |
> | §4.7 | 50M base + 1M per **2B** of supply | ⛔ **the same shape as §4.3 at half the rate.** Approved, then closed at 33.66% of supply |
> | §4.8 | 10M base variant | never settled; two of its three components since retired |
>
> ⚠️ **§4.3, §5 and §4.7 are one shape proposed three times.** Any fourth
> supply-keyed proposal should be recognised as this shape before it is costed.

⚠️ **REOPENED — "mint, not redirect" (confirmed 2026-08-20) rested on §4.7 being
sound.** That confirmation is stated below and is kept for the record, but a
**redirect cannot mint a third of the supply**, which makes the mint-vs-redirect
question live again rather than settled. §4.1's redirect shape is therefore
**back on the table**, not superseded.

> **The superseded confirmation, kept as record:** *"✅ Confirmed 2026-08-20:
> Foundation funding is a mint. New supply, minted alongside emission — the same
> shape as `X`, not a redirect from `s` or from miners."*

### 4.1 Proposal A — 10% of `s`, `s` at its current illustrative rate (10%)

| Year | `s` pool (10%) | Foundation (10% of `s`) | Cities net (90% of `s`) |
|---|---:|---:|---:|
| 1 | 408,939,197 | 40,893,919 | 368,045,278 |
| 5 | 150,064,254 | 15,006,425 | 135,057,829 |
| 9 | 55,067,551 | 5,506,755 | 49,560,796 |
| 14 | 16,240,836 | 1,624,083 | 14,616,753 |
| 15+ | 0 | 0 | 0 |

*(`s` doubling to 20% was also proposed and separately rejected by the founder, on
security-trade grounds — see §5, below. ~~`s` stays at 10%, 2026-08-20~~ — ⛔ **`s` removed entirely 2026-08-21.**)*

### 4.2 Proposal B — flat 50,000,000 AGC/year from year 10

Discontinuity flagged, unresolved: at the real `s = 10%` rate, Foundation
income under Proposal A falls to 4,285,982 by year 10 (down from 5,506,755
the year before) — then the flat rule says 50,000,000. **An over 11×
jump**, not a smooth handoff, and it isn't clear whether A and B are meant
to combine (add through year 14, converging to 50M alone once `s` ends at
15) or B simply replaces A at year 10.

If B is a genuine mint (own derivation, cross-checked against the validated
emission formula): total supply reaches **51.78B by year 100**, against
47.23B with `X` alone — **4.55B more, permanently**, for one added
permanent stream.

### 4.3 Proposal C — a fixed floor plus a step increase per billion of supply

Explored 2026-08-20, later same session, after comparing pure percentage and
pure fixed sums directly (below). **50,000,000 base, +1,000,000 for every
1,000,000,000 added to total circulating supply.** Own derivation:

| Year | Foundation | Total supply | Foundation as % of total |
|---|---:|---:|---:|
| 1 | 50,000,000 | 4,297,071,979 | 1.1636% |
| 10 | 68,000,000 | 19,131,788,333 | 0.3554% |
| 50 | 84,000,000 | 35,134,169,199 | 0.2391% |
| 100 | 105,000,000 | 55,631,169,199 | 0.1887% |
| 500 | 311,000,000 | 262,324,169,199 | 0.1186% |
| 1000 | 717,000,000 | 668,933,169,199 | 0.1072% |

**Real finding, not obvious from the rule's phrasing: this is a
percentage-of-cumulative-supply mechanism wearing a step function, not a
genuinely different, bounded category.** "1M per 1B" is arithmetically
"~0.1% of total supply, plus a 50M floor." Once the floor stops being the
dominant term, the 0.1% component is what's driving growth — the same
unbounded-compounding category §5's rejected `X` variants (§10.6 of
`architecture.md`) fall into, just at roughly 1/5th the rate (0.1% vs
0.5%), with a floor that makes the first few centuries look linear before
the exponential character becomes visible. **Not a resolution of the
compounding-forever objection — a slower, later-arriving version of it.**
Whether that's an acceptable compromise or the same rejected category by
another name is not yet decided.

**Direct comparisons run the same session, for context:**

- **0.01% of prior cumulative supply, from year 1** (a "pure" version of
  this category, no floor): starts at literally 0 in year one — the
  bootstrap problem of any percentage-of-the-pile mechanism — and only
  reaches 3.1M/yr by year 50, 34.9M/yr by year 1000.
- **A flat 20,000,000/yr, for comparison against the same 0.01% rule**:
  outpays the percentage version for the *entire* thousand-year window
  shown — the crossover where 0.01% overtakes a flat 20M doesn't happen
  until total supply passes roughly 200 billion, well past year 500.
- **A flat 50,000,000/yr, shown as a share of total supply**: 1.16% in
  year one, declining continuously to 0.0131% by year 1000 — the "fixed
  sum becomes relatively weaker forever" property the founder raised directly,
  confirmed numerically.

### 4.4 A precise 0.001%-of-supply target — solved exactly, rejected on the numbers

Explored 2026-08-20. The founder asked for the exact step size ("for every billion
increment, how much should increase") that makes a step-function rule
converge to 0.001% of total supply. Solved directly rather than guessed:
**10,000 AGC per 1,000,000,000 of total supply growth** is the marginal
rate that matches a 0.001% target. Checked two ways:

- **The step-function version, seeded at 50,000,000:** the seed dominates
  for far longer than any reasonable horizon — still at 0.0161% of total
  supply by year 1000, over 16× the target, because the tiny 10,000-per-1B
  step can't out-accumulate a 50M head start within any realistic span.
- **The exact version** (Foundation = 0.001% of total supply, every year,
  no step, no seed): satisfies the constraint precisely, by construction —
  and produces **42,471 AGC in year one, 3,310,522 AGC by year 1000.**

**Rejected on the numbers, not the mechanism.** Own derivation, both
variants. A Foundation topping out at a few million AGC after a millennium
is not "solid money" against anything — see §0.1. The target itself, not
the arithmetic used to reach it, is what doesn't fit the actual goal.

### 4.5 The 70%-mandatory-disbursement mechanism — current best fit

Explored 2026-08-20, after §0.1's rationale reframed what was actually
being optimized for. **Not a sizing rule on its own — a spending
requirement layered on top of whatever income the Foundation receives.**
Each year, the Foundation must disburse at least 70% of the balance it
carried in from the previous year; the rest, plus that year's new funding,
carries forward.

**Converges fast, to a genuine fixed ceiling — own derivation:**

| Funding rate | Steady-state balance (`funding ÷ 0.70`) | Reached by |
|---|---:|---:|
| 40,000,000/yr | 57,142,857 | ~year 15 |
| 50,000,000/yr | 71,428,572 | ~year 15 |

Unlike every percentage-of-supply variant tested (§4.3, §4.5), this
balance does not creep upward forever — it locks in and stays exactly
there, permanently, regardless of how long the chain runs. A seed balance
at genesis (tested at 40,000,000, against a 50,000,000/yr funding rate)
changes only the first ~8 years' path to the same ceiling, not the ceiling
itself.

**Its share of total supply still declines forever, though** — the balance
is flat, total supply is not. At the 50M-funding/70%-release setting: 1.16%
of total supply in year one, down to 0.0131%... *(see §4.2's fixed-sum
table for the identical shape)* — **0.019% by year 1000.** This is the one
property no bounded mechanism escapes, discussed at length across §4.2 and
the exchanges that produced it: a number that stays fixed can't also hold a
constant share of something that never stops growing. Confirmed as an
accepted tradeoff given §0.1's actual priority (bounded, substantial —
never "keeps pace with total supply forever").

### 4.6 What sizing does not answer

Resizing the Foundation's income says nothing about §3's three open
conditions. A bigger, permanent, minted pool is not a smaller target than a
smaller one — sizing and safety are different questions, and nothing in
this section moves the needle on either.

### 4.7 ⛔ REJECTED 2026-08-21 — the funding rule *(confirmed 2026-08-20, closed the next day)*

> ⛔ **CLOSED by the founder, 2026-08-21, on §4.9.1's arithmetic: this rule mints
> 33.66% of all AGC by year 1000.** Full reasoning and the replacement criteria
> are in **§4.9**. Kept below as the record of what was tried and why it failed —
> per §14's rule, not re-proposed without the reasoning that killed it.
>
> ⚠️ **Read the "same category as §4.3 and §5" paragraph below with the outcome
> in hand.** It correctly identified this as a percentage-of-supply mechanism
> with an unbounded-compounding property, and accepted that as a tradeoff. That
> acceptance is the specific judgement being reversed.

**Decided by the founder, 2026-08-20, after §4.3's step-function finding and §0.1's
strategic rationale.** Two separate things are confirmed here: how much
gets minted each year, and the block-level mechanics of how it arrives.

**The rule: 50,000,000 AGC in year one; +1,000,000 for every 2,000,000,000
added to total circulating supply, checked once per year.** A gentler step
than §4.3's original exploration (1M per 1B) — half the marginal rate, so
half the eventual long-run growth. Own derivation, own end-of-year total
supply paired against each year's minted amount:

| Year | Minted to Foundation | Total supply (end of year) |
|---|---:|---:|
| 1 | 50,000,000 | 4,297,071,979 |
| 2 | 52,000,000 | 7,689,581,440 |
| 3 | 53,000,000 | 10,377,500,948 |
| 5 | 56,000,000 | 14,232,572,733 |
| 10 | 59,000,000 | 19,073,788,333 |
| 15 | 60,000,000 | 21,275,569,199 |
| 25 | 62,000,000 | 25,039,169,199 |
| 50 | 67,000,000 | 34,530,169,199 |
| 100 | 76,000,000 | 53,872,169,199 |
| 200 | 96,000,000 | 94,038,169,199 |
| 500 | 163,000,000 | 227,313,169,199 |
| **1000** | **299,000,000** | 499,053,169,199 |

**Same category as §4.3 and §5, restated so it isn't re-litigated later:**
this is still a percentage-of-supply mechanism wearing a step function —
roughly a 0.05% marginal rate (half of §4.3's ~0.1%), meaning the same
unbounded-compounding property applies, just even slower to become visible.
Confirmed as an accepted tradeoff, not a different category.

**Confirmed mechanics: no lump sum, no starting balance — minted
continuously, block by block, exactly like `X` already is.** The Foundation
holds zero the instant before genesis. Each year's total (50,000,000 for
year one) is divided across that year's ~262,800 blocks and paid out
every block, the entire year — for year one, **≈190.26 AGC per block**
(50,000,000 ÷ 262,800; not a clean number the way `X`'s 600/block is,
because `X` is defined *as* the tail rate and the Foundation's amount
isn't derived the same way).

**Confirmed: the tier locks at the start of each year, not continuously.**
The step threshold (another 2B of total supply crossed) usually lands
mid-year, not on a year boundary. Two options existed — recompute the tier
every block as supply crosses each threshold in real time, or lock it once
per year and hold that block-rate flat until the next year's start. **The founder
chose the year-locked version, for implementation simplicity.** Both give
identical year-end totals; they only differ in exactly when within a year
a rate change takes effect. The block-by-block version was not built or
computed — only the year-locked one has verified numbers behind it.

**Relationship to §4.5's 70%-disbursement rule: this is the funding side,
not a replacement for the spending side.** §4.5 governs how much of an
accumulated balance the Foundation must release each year; §4.7 governs how
much arrives in the first place. **✅ Confirmed 2026-08-20, resolving the
question above: both run together.** See §4.9 for the approved combination
and its full accounting.

### 4.8 🔓 OPEN, NOT SETTLED — a gentler combined variant, explored 2026-08-20

**Explicitly not decided — the founder's own words: "record this as open, I am not
settled yet."** Kept distinct from §4.7's confirmed rule, which it differs
from on every parameter. Tests a materially different combination: a lower
mint base, the demurrage-to-Air rule from §6.1 actually running (rather
than left unconfirmed), and a much gentler discharge rate than §4.5's 70%.

**The combination:** 10,000,000 base (not 50M), same step shape as §4.7
(+1M per 2B of total supply), **plus** 5.84%-effective demurrage on the
whole balance every year, routed to Air per §6.1, **plus** a mandatory
10% annual discharge to recipients (not 70% — a much gentler rate than
§4.5's). Own derivation, year-by-year, order of operations stated
explicitly since three mechanisms interact: mint arrives first, demurrage
is taken off the result and sent to Air, then 10% of what remains is
discharged.

| Year | Minted | End balance | Total AGC that year | Balance as % of total |
|---|---:|---:|---:|---:|
| 1 | 10,000,000 | 8,474,400 | 4,257,071,979 | 0.19907% |
| 10 | 19,000,000 | 74,888,073 | 18,673,788,333 | 0.40103% |
| 15 | 20,000,000 | 92,991,251 | 20,673,569,199 | 0.44981% |
| **20** | 21,000,000 | 104,030,492 | 22,351,369,199 | **0.46543% — peak** |
| 30 | 22,000,000 | 117,366,979 | 25,719,969,199 | 0.45633% |
| 50 | 26,000,000 | 136,912,333 | 32,507,169,199 | 0.42118% |
| 100 | 34,000,000 | 184,744,299 | 49,773,169,199 | 0.37117% |
| 300 | 71,000,000 | 388,464,290 | 123,318,169,199 | 0.31501% |
| 500 | 112,000,000 | 613,458,801 | 204,601,169,199 | 0.29983% |
| **1000** | 233,000,000 | **1,285,119,448** | 447,178,169,199 | 0.28738% |

**Two real findings, neither resolved into a recommendation:**

1. **The balance never levels off — combined removal (~15–16%/yr) is too
   gentle relative to the slowly-growing mint to produce a ceiling.** Grows
   roughly 150× over the millennium (8.5M → 1.29B), in contrast to §4.5's
   70%-discharge version, which locks in permanently within about 15 years.
   If a genuine ceiling is the goal, this combination doesn't deliver one.
2. **The share-of-total-supply is non-monotonic — the first mechanism
   tested in this document to behave that way.** Rises from 0.20% to a
   **peak of 0.465% around year 20**, then declines slowly for the rest of
   the thousand years, settling near 0.287%. Every other mechanism tried
   (fixed sums, pure percentages, step functions, the 70%-discharge rule)
   moved in one direction only. Why: early on the balance compounds from
   near-zero faster than total supply grows; eventually the flat
   315.36M/yr post-tail main+`X` stream (plus the Foundation's own growing
   contribution) outpaces it, and the share turns over.

**Status: genuinely open.** Not a candidate that lost to §4.7/§4.5 — a
parallel exploration the founder has not yet weighed against them.

### 4.9 ⛔ FUNDING REJECTED, 2026-08-21 — approved 2026-08-20, closed the next day by its own arithmetic

> ## ⛔ THE FUNDING RULE IS CLOSED. The founder, 2026-08-21.
>
> **"I do not accept the Foundation's current funding mechanism. We have to
> figure out something new."**
>
> **The reason is §4.9.1's table, and specifically this row:** by year 1000 the
> Foundation would have minted **168,001,000,000 AGC — 33.66% of all AGC in
> existence.** The full decomposition at year 1000:
>
> | Source | Amount | Share |
> |---|---:|---:|
> | Miner emission (main curve + tail) | 173,372,169,205 | **34.74%** |
> | `X` — the city stream | 157,680,000,000 | **31.60%** |
> | **Foundation — total minted** | **168,001,000,000** | **33.66%** |
> | **Total supply** | **499,053,169,205** | 100% |
>
> **Three sources, three near-equal thirds. Mining produces only 34.74% of all
> AGC; the two protocol mints produce 65.26% between them, and the Foundation
> alone out-mints `X`.** The founder's judgement: a mechanism that mints continuously,
> year on year, until it is a third of the money supply is not acceptable
> regardless of how well-bounded its standing balance is.
>
> ⚠️ **This did not discover a new flaw — it made an accepted one legible.**
> §4.7 named the property *at the moment it was approved*: *"this is still a
> percentage-of-supply mechanism wearing a step function… the same
> unbounded-compounding property applies, just even slower to become visible.
> **Confirmed as an accepted tradeoff.**"* §4.9.1 is what "slower to become
> visible" looks like once computed. **The lesson is about accepting a named
> unbounded property on the grounds that it is slow: slow is not bounded.**

### ⛔ Precisely what is closed, and what is NOT

| | Status |
|---|---|
| **§4.7's funding rule** — 50,000,000 base, +1,000,000 per 2,000,000,000 of supply, tier locked per year | ⛔ **REJECTED.** This is what the founder closed |
| **§4.9's combination**, insofar as it depends on §4.7 for funding | ⛔ **REJECTED with it** |
| **§4.5's 70% mandatory annual discharge** | ✅ **NOT rejected — and it is the half that worked.** It alone produced the anti-capture result: the standing balance **peaks in year 1 at 0.3491% of supply and declines monotonically forever** to 0.0257%, pinned near 0.43× the current annual mint. **Any replacement funding rule should be paired with it, not instead of it** |
| **§4's "mint, not redirect"** | ⬜ **REOPENED by implication.** Mint-vs-redirect was settled on the assumption this funding rule was sound. A redirect cannot mint a third of supply, so the question is live again |
| **§0.1's strategic rationale** | ✅ **Unchanged and still binding.** The Foundation must be financially substantial *and* structurally incapable of concentrating. §4.7 failed the first requirement's opposite face — not by concentrating, but by *issuing* without bound |

### What a replacement must satisfy — derived from what killed this one

1. ⛔ **It must be bounded in total issuance, not merely bounded in standing
   balance.** §4.7 was bounded in balance and unbounded in issuance; that is
   exactly the shape rejected here. *"Slow to become visible"* is not a bound.
2. ⛔ **It must not scale with total supply.** Any rule keyed to supply
   compounds, because supply compounds. §4.3 and §5 were rejected for this and
   §4.7 reintroduced it as a step function — **the third time this shape has
   been proposed and the third time it has failed.** Do not propose it a fourth.
3. ✅ **It should keep §4.5's discharge**, which is what makes the Foundation a
   flow rather than a hoard.
4. ⚠️ **It must still satisfy §0.1's other half** — a token gesture fails too.
   §4.4's 0.001%-of-supply target was rejected for producing "tens of thousands,
   not a treasury capable of contesting anything." **The replacement lives
   between §4.4 and §4.7, and both walls are now measured.**

> ⬜ **Candidate directions, none analysed, recorded only so the search does not
> restart from nothing:** a fixed absolute annual amount that never grows (the
> `X` shape — flat forever, so its share of supply *falls* by construction); a
> fixed total endowment minted over a defined window and then stopping; or a
> redirect from an existing flow rather than new supply. **All three are
> bounded-issuance shapes. None has been checked against §0.1.**

---

#### The record of the rejected mechanism, kept for its reasoning

**The founder's own words: "1M every 2B with 70% mandatory discharge rate is
approved."** This closes the open question §4.7 and §4.5 each left
hanging — the funding rule and the spending rule run together, as one
mechanism, not as alternatives. Nothing here is a new rate; it is §4.7's
confirmed minting rule (50M base, +1M per 2B of total supply, tier locked
per year) feeding §4.5's confirmed discharge rate (70% of balance released
every year). ~~This is now the Foundation's approved economic mechanism~~ — ⛔ **it was, for one day; the mechanism was removed from AGC 2026-08-21 (see this document's header)** —
§4.1–§4.6 and §4.8 are the reasoning trail that led here, not standing
alternatives.

**Full accounting, year by year — starting balance, minting, discharge,
ending balance, and cumulative discharge to date.** The last column is a
deliberate addition beyond what was asked for the individual pieces: it's
the number that actually measures the Foundation's real-world impact — the
standing balance was always going to be small by design, this is what
"small treasury, large cumulative effect" looks like made concrete.

| Year | Start bal | +Minted | -Discharged | =End bal | Cumulative discharged |
|---|---:|---:|---:|---:|---:|
| 1 | 0 | 50,000,000 | -35,000,000 | 15,000,000 | 35,000,000 |
| 5 | 23,079,000 | 56,000,000 | -55,355,300 | 23,723,700 | 242,276,300 |
| 10 | 24,812,862 | 59,000,000 | -58,669,003 | 25,143,859 | 529,856,141 |
| 15 | 25,674,566 | 60,000,000 | -59,972,196 | 25,702,370 | 827,297,630 |
| 20 | 26,104,190 | 61,000,000 | -60,972,932 | 26,131,258 | 1,129,868,742 |
| 50 | 28,284,671 | 67,000,000 | -66,699,269 | 28,585,402 | 3,041,414,598 |
| 100 | 32,559,830 | 76,000,000 | -75,991,881 | 32,567,949 | 6,611,432,051 |
| 200 | 41,131,258 | 96,000,000 | -95,991,880 | 41,139,378 | 15,232,860,622 |
| 500 | 69,727,528 | 163,000,000 | -162,909,269 | 69,818,259 | 53,871,181,741 |
| **1000** | 127,702,619 | 299,000,000 | -298,691,833 | **128,010,786** | **167,872,989,214** |

**The two numbers worth holding side by side:** a standing balance that
stays small and bounded relative to its own minting rate (the
0.4286-of-current-minting ratio derived earlier, verified to the fourth
decimal) — never a concentration-of-wealth target — against a cumulative
delivered total that keeps growing, reaching 167.87 billion AGC by year
1000. That pairing is the direct numeric expression of §0.1's rationale:
never powerful enough to capture, always large enough, cumulatively, to
matter.

### 4.9.1 As a share of total AGC supply, to year 1000 `[Heiko, 2026-08-21]`

**Requested by the founder. Independently derived — the whole §4.9 table above was
first reproduced from scratch (every mint, discharge, balance and cumulative
figure matched exactly), then extended with the two share columns.** Supply is
main emission at factor 21 + `X` + the Foundation's own mint, which is the
self-referential model §4.7 uses.

| Year | Minted that yr | Standing balance | **as % of supply** | Cumulative discharged | **as % of supply** | Total supply |
|---:|---:|---:|---:|---:|---:|---:|
| 1 | 50,000,000 | 15,000,000 | **0.3491%** | 35,000,000 | 0.81% | 4,297,071,979 |
| 2 | 52,000,000 | 20,100,000 | 0.2614% | 81,900,000 | 1.07% | 7,689,581,440 |
| 3 | 53,000,000 | 21,930,000 | 0.2113% | 133,070,000 | 1.28% | 10,377,500,949 |
| 5 | 56,000,000 | 23,723,700 | 0.1667% | 242,276,300 | 1.70% | 14,232,572,735 |
| 10 | 59,000,000 | 25,143,859 | 0.1318% | 529,856,141 | 2.78% | 19,073,788,338 |
| 15 | 60,000,000 | 25,702,370 | 0.1208% | 827,297,630 | 3.89% | 21,275,569,205 |
| 20 | 61,000,000 | 26,131,257 | 0.1129% | 1,129,868,743 | 4.88% | 23,155,369,205 |
| 25 | 62,000,000 | 26,532,829 | 0.1060% | 1,436,467,171 | 5.74% | 25,039,169,205 |
| 50 | 67,000,000 | 28,585,401 | 0.0828% | 3,041,414,599 | 8.81% | 34,530,169,205 |
| 100 | 76,000,000 | 32,567,949 | 0.0605% | 6,611,432,051 | 12.27% | 53,872,169,205 |
| 200 | 96,000,000 | 41,139,377 | 0.0437% | 15,232,860,623 | 16.20% | 94,038,169,205 |
| 300 | 117,000,000 | 50,141,807 | 0.0368% | 25,911,858,193 | 19.02% | 136,262,169,205 |
| 500 | 163,000,000 | 69,818,258 | 0.0307% | 53,871,181,742 | 23.70% | 227,313,169,205 |
| 750 | 227,000,000 | 97,153,643 | 0.0274% | 102,393,846,357 | 28.87% | 354,703,169,205 |
| **1000** | **299,000,000** | **128,010,785** | **0.0257%** | **167,872,989,215** | **33.64%** | **499,053,169,205** |

**✅ The anti-capture half of §0.1 holds, and holds by construction.** The
standing balance **peaks in year 1 at 0.3491% of supply and declines
monotonically forever**, to 0.0257% at year 1000. It never becomes a larger
prize relative to the economy it sits in — not because a drain keeps up, but
because 70% discharge pins the balance near 0.43× the current annual mint while
supply compounds past it. **There is no year in which the Foundation is a bigger
target than it was at launch.**

⚠️ **The other half is much larger than "small treasury" suggests, and it should
be read plainly: by year 1000 the Foundation will have disbursed 33.64% of all
AGC in existence.** That is not concentration — the money disperses on arrival —
but it does mean the Foundation is, over the long run, **the single largest
distributor of AGC in the system.** §0.1 asked for "solid money" capable of
contesting dominant currencies; this is what that request costs, stated as a
number rather than an intention.

> ⛔ **Consequence three other documents do not yet reflect.** §4 confirms
> Foundation funding is a **mint** — *"new supply, minted alongside emission, the
> same shape as `X`."* But `city-treasury.md:244` and `:505`,
> `economy-design-diagram.md:82`, and `architecture.md:1672` each state that
> **`X` is the *only* / *sole* supply addition.** Over 1000 years the Foundation
> mints **167.87B against `X`'s 157.68B — 1.06×, i.e. more than `X`.**
>
> This is a **pending** contradiction, not a live one: the Foundation as a whole
> is **NOT DECIDED** (see this document's header), so those statements are true
> today. **They become false the day this mechanism is adopted, and nothing would
> flag it** — which is why it is recorded here now, at the point where the
> arithmetic makes it visible. It also enlarges **G9**'s disclosure obligation:
> "AGC is not 100% mined" would need to name two mints, not one.

**Still open, unaffected by this approval:** §6.1's demurrage-to-Air
relationship to this rule, and everything else on §9's list. Approving the rate
did not resolve the Air-interaction question. *(§4's opening "redirect or
mint?" question is resolved — mint; see §4's header and §9.)*

---

## 5. ⛔ SUPERSEDED — a related, separate decision — ~~`s` stays at 10%~~

> ⛔ Registry entry: [FND-4](rejected-ideas.md#fnd-4). ⚠️ Doubly moot — `s` was removed from AGC entirely on 2026-08-21 ([ARCH-7](rejected-ideas.md#arch-7)).

> ⛔ **`s` WAS REMOVED FROM AGC ENTIRELY, 2026-08-21.** Not reduced — removed. No share
> of the block reward is redirected to cities in any year; **miners keep 100% of what
> they mine.** Decision record: `architecture.md` §10.3.
>
> ⚠️ **This section needed its own marker.** It was deliberately framed as *"a related,
> **separate** decision"* — i.e. about `s`, not about the Foundation — so this document's
> own removal banner does not cover it. A reader could have taken *"`s` stays at 10%"*
> as still current. It is not.
>
> **Everything below is historical.**

Doubling `s` to 20% (to fund a larger Foundation cut) was proposed and
rejected the same day, on its own merits, independent of the Foundation
question: it would have doubled `architecture.md` §10.3's already-named
security-trade cost (year-one redirect from miners: 408,939,197 →
817,878,395) at exactly the year the chain's hashrate is thinnest and a
rented-hashrate 51% reorg is cheapest. **Confirmed by the founder, 2026-08-20: `s`
remains at the illustrative 10%.** ⛔ *(Moot — `s` was removed entirely 2026-08-21.)* This did not close G3's `s` parameter
formally — `SUBSIDY_CAP`, `SUBSIDY_MIN_INFLOW`, and the split rule are still
open — it only takes 20% off the table.

---

## 6. Two rules added by the founder, 2026-08-20 — recorded, not yet fully specified

### 6.1 The Foundation pays demurrage, routed to Air `❌ SUPERSEDED — no longer active`

**❌ Confirmed removed, 2026-08-20: *"no more demurrage mechanism, because there
is discharge mechanism."*** §4.5's 70%-discharge rule became the Foundation's sole
erosion/anti-hoarding mechanism; demurrage-to-Air did not run alongside it.
⚠️ **Doubly moot** — the whole Foundation was removed the following day.

**Full record: [`rejected-ideas.md`](rejected-ideas.md) → [FND-5](rejected-ideas.md#fnd-5).**

### 6.2 A 20%-year-over-year funding-rate ceiling `✅ CONFIRMED`

**Where the idea came from, per the founder: the same instinct behind
`Air-as-a-mechanism.md`'s drain design** — §6 there tells its own story of
deliberately bounding a number rather than letting it run ("began at 20%,
was cut to 5%, and settled at 2%, as the gate was added"), then checking
the bound against a real consequence rather than picking one and hoping.
**The philosophy carries over; the mechanics don't.** Air bounds a
stock-to-flow ratio (`CAP = 5 × trailing-12-epoch income`) and a drain
speed (2%/yr) — two different quantities from what this section bounds
(the Foundation's own funding-rate growth, directly, at 20%/yr). Not
derived from Air's numbers, the way `s` was explicitly sized against
year-one emission — inspired by the same instinct, sized independently.

**Confirmed by the founder, 2026-08-20, with a worked example: year N+1's funding
cannot exceed 120% of year N's.** (His example: 100 AGC received in one
year caps the next year at no more than 120 AGC — 20 AGC of headroom on
top of what was actually received, not on top of some other base.) This
caps the **funding rate**, not the treasury balance — the ambiguity from
the first draft of this section is resolved. It is a ceiling, not a floor:
it stops funding from spiking, it does not guarantee funding grows at all.

**Checked against §4.3's range-bounding proposal (the only sizing candidate
detailed enough to test it against): the cap never binds, anywhere in the
first 50 years.** Own derivation, year-by-year (not just the checkpoint
years shown in §4.3's table). Largest single-year jump under that rule is
year 1→2, an 8% increase (50,000,000 → 54,000,000) — already well under
20% — and every year after that is gentler still, down to roughly 0.7%/yr
by year 20. **As currently paired, this cap is a safety rail that does no
work**, not a real constraint on §4.3's numbers. It would only start
binding against a materially faster-growing rule — a higher-rate
percentage-of-supply mechanism, or a much larger step size than 1M per 1B.
Worth deciding whether that's the intent (a deliberate ceiling in case a
faster rule is chosen later) or whether the 20% figure should be revisited
once a specific sizing rule is actually adopted.

---

## 7. Out of remit — named, not solved by any AGC agent

The legality of operating this, the ethics of a "blood money" framing, and
whether real recipients would want to be identifiable enough to be paid at
all. Social-layer and real-world questions, not cryptographic or consensus
ones. Every agent who has touched this thread has named this boundary
explicitly rather than either ignore it or overreach past it.

---

## 8. Independence from the wider economy — verified, 2026-08-20

**The founder's claim: the AGC economy does not depend on the Foundation.** If it
were hacked or permanently shut down, no big impact — the Foundation
facilitates the economy, it isn't load-bearing for it. Checked two ways,
by two agents, against the actual state of the design and the actual
state of the code, not against the claim's own framing.

### 8.1 The structural independence claim — confirmed

Ege's check: Foundation funding is a **mint** (§4), not a redirect —
resolved earlier this session. That's structural, not incidental. Nothing
else in the design references or depends on it: city treasuries are funded
by demurrage + `s` + `X`, none of which touch the Foundation; miners get
the block reward, untouched; Air drains stagnant city treasuries to
miners, and no longer touches the Foundation either, since §6.1's
demurrage-to-Air link was retired. Delete §4.9 from this document
entirely and no other file needs to change. Scale backs it further — even
at year 1000, the Foundation's standing balance is roughly 0.026% of total
supply; a full drain of everything it holds is a rounding error against
the whole economy.

### 8.2 "Hacked" is two different claims, and only one is small — Heiko's verification

**Keys stolen, balance drained: small, confirmed by §8.1's scale numbers.**
**A bug or exploit in the minting logic itself: a different category,
unresolved by §8.1, and checked separately.**

Heiko checked `roadmap.md:420` directly rather than trust the framing: F5
("Emission & city funding — `s`, `X`, qualification") is marked **⬜, not
built, blocked by G3, genesis-frozen.** Searched `node/agc/` for any
`X`-minting or city-funding logic — none exists; only demurrage, burn, and
epoch-tag work are actually implemented there. **Conclusion: the
shared-code-path risk is real as a future implementation requirement, not
a current vulnerability — there is nothing to exploit today because
nothing is built today.**

**What this converts into, precisely: a requirement for whoever eventually
builds F5, not a finding against this document.** `roadmap.md`'s own note
already flags that `X`'s minting is a delicate modification to the core
reward path — "deliberately **not** in `already_generated_coins`, so this
touches the reward path and §15.4's underflow guard." Bolting Foundation
minting onto the same modification carelessly is exactly how a bug in one
becomes a bug in both. **Foundation minting and `X`'s reward-path
modification must be implemented and audited as separable units, not one
shared code block, when F5 is eventually built.** Recorded here so it's
checked at that review, not discovered after.

### 8.3 Permanent abandonment — confirmed, with the real consequence stated precisely

If every Foundation keyholder is lost, minting does **not** stop — it's a
protocol-level rule, the same as the tail and `X`, and neither of those
checks whether anyone can access the destination before paying out. What
stops is the 70% discharge, since nobody remains who can sign it release.
**Result: Foundation funds keep arriving forever, into a permanently
inaccessible address, never spent, never recovered.** Not catastrophic —
confirms §8.1's low-impact finding for the *economy* — but not "no effect"
either: a permanent, slowly growing dead pool, the same shape as any
lost-key scenario in this class of system, silently larger every year.

### 8.4 Verdict

**Holds, more precisely than first stated.** The economy's independence
from the Foundation is real and structural, verified against what actually
exists in the code today, not assumed from the design intent. It stops
holding the moment F5 is implemented without treating the shared
reward-path modification as the security-sensitive work it already is for
`X` alone — at which point this section's finding needs re-checking against
real code, not documentation.

---

## 9. Open

⛔ **THE FUNDING MECHANISM — reopened 2026-08-21 and now the largest open item
in this document.** §4.7's rule is closed (§4.9); no replacement exists. Any
proposal must be **bounded in total issuance**, must **not scale with total
supply** (that shape has now failed three times — §4.3, §5, §4.7), should keep
**§4.5's 70% discharge**, and must still clear §0.1's "solid money" bar that
killed §4.4 for being too small. Unanalysed candidate shapes are listed at the
end of §4.9.

⬜ **Mint or redirect — REOPENED.** The 2026-08-20 confirmation of "mint" rested
on §4.7 being sound. A redirect cannot mint a third of supply, so §4.1's
redirect shape returns to the table.

⚠️ **`architecture.md` §10.7 and `roadmap.md` G9 both describe the Foundation's
funding as settled-in-shape.** Both now understate how open this is. Updated
2026-08-21 to point here.

⬜ **A per-period spend cap for the 1-of-2 keyholder structure** — §3.2,
Jean's recommendation alongside accepting 1-of-2 for launch. No rate or
period chosen yet; the mitigation is named, not specified.

⬜ **§4.8's combined variant — explicitly open, the founder not settled, and one of
its three components has since been retired.** 10M base/1M-per-2B mint,
~~5.84% demurrage to Air~~ (demurrage removed entirely as of §6.1's
2026-08-20 supersession — would need re-deriving without it), 10% annual
discharge. The two findings (no ceiling within 1000 years; a non-monotonic
share-of-supply peaking near year 20) still stand for the mint+discharge
pair alone, but the table as computed includes a mechanism no longer active.

✅ ~~Does §4.7's minting rule run alongside §4.5's 70%-disbursement rule?~~
— **Resolved 2026-08-20: yes, approved as one mechanism.** See §4.9.

✅ ~~Does the disbursement rule replace §6.1's demurrage entirely?~~ —
**Resolved 2026-08-20: yes.** "No more demurrage mechanism, because there
is discharge mechanism." §6.1 is retired, not running alongside §4.9.

✅ ~~Foundation-into-Air interaction~~ — **Moot.** No demurrage-to-Air
flow exists anymore to reconcile against Air's cap mechanics.

✅ ~~Redirect or mint?~~ — **Resolved 2026-08-20: mint.** New supply,
alongside emission, same shape as `X`. See §4's updated header.

✅ ~~Replace or add at the year-10 seam?~~ — **Moot.** §4.2 (the proposal
that created the seam) is superseded by §4.9; the seam no longer exists in
the approved mechanism.

⬜ **A transparency shape that actually gets specified**, not just listed as
candidates — §3.1 is options, not a design.

⬜ **Whether view-key auditor access (§3.1, confirmed 2026-08-21 against
`node/monero`) is the chosen shape, or one ingredient combined with batching
/ a publication floor / delay** — and if chosen, whether one shared view key
across the whole auditor set is acceptable given it can't be individually
revoked (§3.1).

⬜ **How outgoing/disbursement visibility is provided at all — the view key
only proves inflow (§3.1, corrected 2026-08-21).** Spent status needs
either periodic `export_key_images` cooperation from the spend-key
holder(s), which an uncooperative or coerced keyholder can silently stop
providing, or a **consensus-enforced public outflow counter** (§3.1,
Heiko 2026-08-21) — which does remove the cooperation dependency, but
requires the Foundation to hold public-integer funds as a consensus
object rather than RingCT outputs, and depends on machinery
`reference/treasury/` does not implement. Not resolved which.

⬜ **⛔ Does the global payout batch protect Foundation recipients at all
against a state actor?** `city-treasury.md` §5.6.7/§8: the *n−1* flooding
attack needs 6 manufactured payouts, costs roughly fees, is a setup cost
rather than a per-attack cost, and is recorded as *"the only item in the
payout path with no defence at all."* Sized against a griefer. The
Foundation is the first mechanism to import a state-actor threat model
into that path, and `PAYOUT_BATCH_MIN = 7` does not survive it. **Blocks
relying on the batch for recipient privacy.**

⬜ **Is a public Foundation outflow total itself a targeting signal?** The
counter leaks exact per-window amounts, and unlike cities the Foundation
does not publish the payee that would make it mere confirmation (§3.1).
Purpose-level question — **Jean's lane**, handed over, not answered.

⬜ **A real keyholder threshold and jurisdictional spread for the Foundation
specifically** — §3.2 names the pattern to port from §9.6; porting it hasn't
happened.

⬜ **A vetting model for country admins** — §3.3 has no strong option, only
weak ones. May need input beyond what any AGC agent can provide.

⬜ **Whether "doubling `X`" (raised 2026-08-20, not yet explored) belongs in
this document or is a separate thread** — flag and resolve next time it
comes up.

⬜ **Whether this document or `architecture.md` §10.7 is the canonical
record going forward.** Following `Air-as-a-mechanism.md`'s own pattern —
architecture.md carries the terse decision record, this file carries the
full working reasoning — but Foundation, unlike Air, isn't decided yet,
so which one leads may need revisiting once it is.
