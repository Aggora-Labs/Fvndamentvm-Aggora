# Aggora — requirements the chain design places on the social layer

> 🜁 **Aleo base change (2026-09-17):** read [`ALEO-BASE-CHANGE.md`](ALEO-BASE-CHANGE.md) before acting on anything here — it is the canonical register of what the move off Monero preserved and what it broke.
>
> ✅ **Unaffected.** The social layer was never base-dependent.

> ⛔ **Ideas this document rejected live in [`rejected-ideas.md`](rejected-ideas.md)** — the reasoning that killed each one, so none is re-proposed without it.

> **Why this document exists.** Aggora has no track on the roadmap and is treated
> throughout `architecture.md` as an external given. It no longer is. Over the
> course of the payout design, load-bearing privacy and integrity properties
> migrated *onto* the social layer — because entitlement can only be decided where
> identity exists, and identity exists only here.
>
> **Several of AGC's privacy guarantees now fail if Aggora is built naively.**
> This is the brief for whoever builds it.
>
> **Sources:** `architecture.md` §1.2, §6, §7, §9; `city-treasury.md` §5.6–§5.7;
> `deanonymization-review.md`. **Last updated:** 2026-08-10.

---

## 0. The one-line summary

> Aggora decides **who is entitled**. It must never learn **where the money goes**.

Everything below is a consequence of holding those two apart.

---

## 1. Non-negotiables — things Aggora must never do

| # | Rule | Why |
|---|---|---|
| N-1 | **Never receive, store, or log a recipient's on-chain destination key.** | This is the §1.2 wall. The design was deliberately changed so there is nothing to store — do not reintroduce a flow that hands one over (§7.3) |
| N-2 | **Never be consulted by consensus at validation time.** | Nodes validate deterministically and offline. An external call would fork consensus. The chain verifies only signed data submitted to it |
| N-3 | **Never perform a live city lookup for a wallet.** | §6 — the wallet picks a city locally from a baked-in dataset. An authenticated "what city am I?" call rebuilds the pseudonym↔wallet link |
| N-4 | **Never let a worker choose their own verifiers.** | Defeats verifier independence, which §9.1 relies on for honest fund release |
| N-5 | **Never store a destination key in the pending-payout table.** | §7.6.1 requires tracking *that* a payout is pending; it must not become a place where N-1 is quietly violated |
| N-6 | **Never make payouts per-capita.** | Payouts are task-based. A "founding member dividend" or any per-head distribution converts the §7.7 quorum into a recruitment scheme. ⚠️ **Worked example — a civic pension for the elderly** ([`city-treasury.md`](city-treasury.md) §6.1.1): blocked by this rule, *and* independently by §14 (age is an identity claim, and a government-issued one), *and* by the forgeability of the wallet's demurrage ledger (`architecture.md` §3.4). Elder support **is** achievable through tasks — including making the *care* the task, which pays the carer — decided by the city, needing no new mechanism |
| N-7 | **Never present the quorum as an unlock countdown.** | §9.4 honesty, and §0's regulatory exposure. It is a governance quorum, not a recruitment target |
| N-9 | **Never let expulsion (§6.4) touch the chain.** Removing someone from a city's platform must not alter their city tag, their demurrage routing, or any output. | The chain has no notion of membership and must not acquire one (§6.2). An expulsion that propagated on-chain would be residence verification by another name, breaking **N-3** and the §1.2 wall. Demurrage already routed stays permanently with that city — deposits are one-way (§5.1) and value never crosses city boundaries |
| N-8 | **Never verify a real-world identifier** — no phone, email, KYC or person-bound device attestation. | AGC has no identity layer by design (§14). Verification would make Aggora an identity database, so a seizure yields real people who use a privacy coin. Sybil resistance comes from **tenure** (§4.2, §6.1), which cannot be bought in bulk |

---

## 2. Accounts and identity

**2.1 Pseudonymous accounts.** No real-world identity, ever. AGC has no identity
layer anywhere by design, and adding one breaks the wall.

**2.1a Verifiers need durable signing keys** (G5). Since verifiers now sign payouts
themselves, each must hold a long-term key registered with the platform and held
in their own wallet. Note this makes a wallet-held account key **mandatory for
verifiers**, where §2.5 defers it for ordinary members — so the recovery problem
deferred there arrives here immediately (G18).

**2.2 Work key `W` accepted with the bid** (§7.3.1). A bid carries a
wallet-generated public key. On allotment the winning bid's `W` is bound to the
task **immutably**. There is no separate registration step — binding at bid time
is what removes the window an attacker could otherwise use.

**2.3 The binding must be publicly readable to the worker's wallet**, so it can
confirm the bound `W` is its own *before work begins*. This converts a
pre-allotment account compromise from a silent theft into a detectable event.

**2.4 Re-allotment is the only repair.** A binding is never edited. If a task is
poisoned — an attacker won the binding — governance re-allots it, which opens a
fresh binding slot. Immutability without re-allotment strands the task
permanently; both are required.

**2.5 Deferred: a long-term account key `A`** (§7.3.2). Would move task-blocking
from *account* compromise to *wallet* compromise. **Not needed now.** Whoever
adds it must answer account recovery in the same pass.

---

## 3. Task lifecycle

Propose → bid (carrying `W`) → allot (binds `W`) → work → **8 verifiers drawn,
5 approve** → "verified tick" → credential issued.

**3.1 Tasks, payees and amounts are public.** This is assumed throughout the
threat model — the chain-side defences are designed knowing Aggora publishes them.
Do not treat it as something to be fixed; treat it as a fixed input.

**3.2 Task-level griefing is a governance problem, not a cryptographic one.**
Someone who wins allotments and abandons them wastes others' time. The answer is
reputation or bidding eligibility, not protocol.

**3.3 Completion incentives must never run through the verification path.**
Making payment conditional on other people's tasks completing gives a pending
verifier a financial motive to wave work through. Any incentive belongs in
reputation or bidding eligibility, where failure costs standing rather than
corrupting an approval. Full record:
[SOC-1](rejected-ideas.md#soc-1), [CT-6](rejected-ideas.md#ct-6).

---

## 4. Verifier selection — the highest-leverage thing on this list

**4.1 Eight verifiers are drawn at random per task**, simultaneously, never chosen
by the worker (N-4). **Five approvals complete the signature** — three may be
absent, unresponsive or lost without stranding the payout, and 5 of 8 is a clear
majority.

**4.1a Their approval IS the signature** (G5). A verifier does not click a button
that the platform then acts on — they emit a **signature share**. Shares must be
**non-interactive**: produced independently and asynchronously, aggregated by a
combiner once five arrive. Requiring five specific people online at the same
moment would make payouts fail for ordinary human reasons. The platform may be the
combiner — it holds no share, so it cannot forge, and the value is blinded, so it
learns nothing.

**4.2 Eligibility: established members only** — qualified by tenure, prior
completed tasks, or reputation. **This is gate G16, and it is the candidate defence
against the one attack in the payout path that currently has none** (`city-treasury.md`
§5.6.7). Sockpuppets created on demand must qualify for nothing; the effect is to
turn "populate a quiet city" into "sustain a convincing fake community for months
before you can attack once."

**How strict must eligibility be?** An attacker controlling fraction `p` of a
city's eligible pool needs 5 of the 8 drawn. Per task:

| Pool controlled | Chance a draw yields ≥ 5 attacker verifiers |
|---|---|
| 10% | 0.04% |
| 20% | 1.0% |
| 30% | 5.8% |
| 40% | 17% |
| 50% | 36% |

⚠️ Tasks can be re-proposed freely, so **any nonzero probability is eventually
exploitable** — the attacker simply proposes until a favourable draw lands. The
threshold is not the protection; **keeping `p` low is**, and that is exactly what
eligibility does. Damage per success is bounded to one task's payout rather than
the treasury, so this is a slow drain rather than a heist — but it is why
eligibility deserves to be strict.

**4.3 Conflict of interest — REQUIRED** (§7.6.1). A member holding a payout
pending in the current batch **must not** be assigned as a verifier. Global payout
batching means filling the batch faster releases their own money sooner, which is
a direct incentive to approve sloppy work.

**4.4 One definition of "member" and "tenure"**, shared between §4.2 here and the
§7.7 quorum. Two definitions will drift.

---

## 5. Credential issuance — the privacy-critical mechanism

**The VERIFIERS hold the signing keys, not the platform (G5, resolved).** The 3–4
members who reviewed the work jointly issue the credential; Aggora coordinates the
process but has **no money authority at all**. Seizing, replacing or subpoenaing
the platform cannot forge a payout.

**5.1 Issuance is blind, and threshold.** The signers approve a credential they
**cannot read** — verifying the task is approved, for what amount, and that it has
not been issued, then jointly signing a blinded value (§7.3). What later appears
on-chain is the *unblinded* form, unlinkable to what was signed. Together these
make it a **threshold blind signature**: several parties jointly signing something
none of them can read.

> ⚠️ **This makes §4.2 (verifier eligibility, G16) load-bearing for fund security.**
> Under platform-signing a sockpuppet verifier could approve fake work but the
> platform still had to sign it, and could refuse. There is now **no such
> backstop** — verifiers *are* the authority, so an attacker controlling a
> threshold of a city's verifier pool signs money directly. Eligibility is what
> stands between sockpuppets and the treasury.

**5.2 The request must be signed by the task's bound `W`.** Session
authentication alone is insufficient: it makes a stolen password enough to steal a
payout, and payouts are anonymous and unrecoverable once claimed.

**5.3 One issuance per task, enforced here.** Mark the task issued. The chain's
nullifier prevents a credential being *used* twice; this prevents one being
*issued* twice.

**5.4 Aggora never learns the claim.** No destination, no commitment, no timing
link — the worker claims on-chain later, over a fresh onion circuit, and the
platform sees nothing of it.

**5.5 Anonymous credentials, not plain blind signatures.** Three requirements
force it: non-malleability, hidden amount, and city attribution without pinning a
city to an output. This is `[RESEARCH-GRADE]`, tracked as **R8**, and its shape
is `[RESEARCH-GRADE]`, tracked as **R8**, and must be built as a **threshold** construction from the start (G5).

---

## 6. Treasury quorum (§7.7)

**6.1 No credential is issued for a city below quorum**: 20 members, each with ≥ 3
months' tenure. The treasury accumulates; nothing can leave.

**6.2 This is enforced entirely here.** The chain has no notion of membership and
must not. No credential means no valid claim, so the funds simply never move —
**and this requires no consensus change, no hard fork, no migration.**

**6.3 Re-locking (G17).** If a city drops below quorum, new allotments should
stop — but **already-approved payouts must still settle**, or workers are stranded
mid-task through no fault of their own.

---

### 6.4 Expulsion — removing someone from a city's platform `[G21, shape open]`

**Verifiers may report that a member does not belong to the city, and remove them
from that city's platform by vote.** This is the social layer's answer to people
who adopt a city they have no connection to — which the chain deliberately cannot
detect, since §6 never verifies residence.

**6.5 It is social-layer only (N-9). This boundary is absolute.** Expulsion removes
*platform standing* — the ability to bid, to verify, and to count toward the §7.7
quorum. It removes nothing else:

| Expulsion does NOT | Why |
|---|---|
| change the expelled person's **on-chain city tag** | Membership is self-declared and unverified by design (§6). Propagating expulsion on-chain would be residence verification by another name and would break **N-3** and the §1.2 wall |
| **reclaim or redirect demurrage** already routed | Deposits are one-way (`architecture.md` §5.1) and value never crosses city boundaries (`city-treasury.md` §0). What was paid stays paid, to that city, permanently |
| stop them **holding AGC tagged to that city** | The chain has no notion of membership and must not acquire one (**6.2**) |

A person expelled from a city's platform can still hold AGC, still pay demurrage
into that city, and still transact. They lose the ability to *earn from* and
*govern* the treasury, not the ability to fund it.

**6.5a ⚠️ "Does not belong" must NOT mean "does not live here" — it would evict the
city's funders.** [`Purpose.md`](Purpose.md) §2.1 and `architecture.md` §6.2 record
a deliberate and load-bearing pattern: **a non-resident may keep their hometown
tag**, funding that city's treasury from wherever they now live, joining its Orbit,
and counting toward §7.7's quorum. For a small city the diaspora can exceed the
resident population, and §2.1's whole multiplier depends on it.

**A long-absent hometown member is exactly who a resident majority would vote out**
under §6.4's trigger as currently worded — *"a member who does not belong to the
city"*, aimed at *"people who adopt a city they have no connection to."* Someone
born there with family there plainly **has** a connection, but the wording does not
say so and a vote could go either way.

> ⚠️ **And the outcome is perverse, because N-9 is absolute:** expulsion cannot
> touch the city tag, so **the expelled person's demurrage keeps arriving**. The
> city would remove its funder's ability to bid, verify and count toward quorum
> **while continuing to collect their money.** That is the worst available
> combination, and nothing currently prevents it.

#### Who counts as belonging is the CITY'S decision, not this document's

**An earlier revision of this section stated a requirement — that "belongs" must
admit non-resident connection. That was wrong and is withdrawn.** It is not the
protocol's call, and could not be: the chain has no notion of membership and must
never acquire one (**N-9**, §14), so belonging is decided by people, on the social
layer, where identity exists (§7.3.1's principle applied to governance).

It is also a decision cities will legitimately answer *differently*. A village whose
diaspora outnumbers its residents may want them counted; a city being farmed by
sockpuppets (§10.3) may need to be strict. **One global definition cannot fit both,
and imposing one would be this document holding an opinion about a city's own
people** — the governance form of what [`Purpose.md`](Purpose.md) §0 refuses when it
declines to rank cities.

**The line this document does draw** is the one §6.9 already uses:

| | Whose call |
|---|---|
| **Substantive** — what "belongs" means, whether origin or family or absence counts | **the city's members, democratically** |
| **Procedural** — supermajority, appeal path, cool-off, caps on expulsions per period, not dropping below quorum, not resting with the payout-verifier set | **specified here**, because these stop the mechanism being used as a weapon rather than dictating any particular answer |

#### What this document does require: that the vote be INFORMED

The perverse combination is real whoever decides, so the obligation is disclosure,
not definition:

> **A city voting on expulsion must be shown that N-9 means the expelled person's
> demurrage keeps arriving.** They lose the ability to bid, verify and count toward
> quorum; the city keeps collecting their money. That is a legitimate choice for a
> city to make — but not one it can make *accidentally*, and not one the interface
> may leave implicit.

Two consequences the voters own, and should see stated at the point of voting:

- **Expelling a funder costs the city their quorum contribution and their
  participation**, while keeping their contribution to the treasury. The cost falls
  on the city itself, which is roughly the right incentive and needs no rule.
- ⚠️ **But it is not self-correcting under capture** (§6.6): whoever already holds
  quorum can expel the genuine locals and still collect from them. That is why the
  *procedural* limits above are not optional, even though the substantive question
  is left open.

**6.6 ⚠️ It collides with quorum, and that is the sharp edge (G17).** Expulsion
changes the member count, so it is also a lever on the 20-member threshold. Two
failure modes, both plausible:

- **Griefing** — expel enough members to drop the city below quorum and the
  treasury freezes for *everyone*, including those never accused.
- **Capture** — whoever holds quorum can expel the genuine residents. §10.3's
  dilution analysis already establishes that a **real but low-activity** city can
  be farmed with sockpuppets, and [`Purpose.md`](Purpose.md)'s equal minting makes
  such cities *more* attractive to farm, not less. Expulsion hands the winner of
  that farm the power to evict the actual locals and keep the treasury.

> **Requirement:** expulsion must not be able to take a city below quorum on its
> own. Resolve alongside G17's re-locking rules — the two are the same question
> approached from opposite sides.

**6.7 ⚠️ The payout-verifier set must not hold this power alone.** §4.3 already
bars a member with a pending payout from verifying, because filling the batch
releases their own money sooner. Expulsion is the sharper version of the same
conflict: **verifiers compete for the same work, so expelling a rival removes a
competitor for future tasks.** Unilateral expulsion by the payout-verifier draw
creates a direct economic incentive to evict competitors.

> **Requirement:** either separate the expelling body from the payout-verifier
> draw for the same period, or require a supermajority of tenured members rather
> than the verifier set alone. Reusing §4's random draw is not sufficient by
> itself, because the conflict here is structural rather than per-task.

**6.8 ⚠️ Expulsion destroys the only Sybil-resistance credential there is.**
**N-8** rules out real-world identifiers, so resistance comes from **tenure**,
which cannot be bought in bulk. Expulsion resets it. That makes expulsion
valuable as an *attack*, not merely as a remedy — and it forces a re-admission
policy that is neither a no-op (silently restoring tenure) nor permanent exile
(disproportionate, and unappealable in practice). Undecided.

**6.9 Due process minimums**, none of which are yet specified: a supermajority
rather than a bare majority; an appeal path that is not the accusers; a cool-off
before re-application; and a bound on how many expulsions one body may initiate
per period, so the mechanism cannot be run as a purge.

**6.10 ⚠️ The expulsion roll is itself a disclosure.** A public list of pseudonyms
who claimed a city and were rejected is a public statement about where people
claimed to be — and Aggora already publishes a payee list, which
`deanonymization-review.md` treats as a live surface. Publish the minimum: a
count, or nothing. Never a rejected-claim register with reasons attached —
[SOC-2](rejected-ideas.md#soc-2).

> **Why this is gated, not specified.** The mechanism is wanted and the intent is
> clear, but every hard part is unresolved: who votes, what majority, what it does
> to quorum, what it does to tenure, and what is published. It is recorded as
> **G21** so it is designed rather than improvised, because a governance power
> that can freeze a treasury and evict residents is not a feature to add casually.

---

## 7. Bookkeeping Aggora must maintain

**7.1 Committed-but-unpaid** (`city-treasury.md` §4.5). The chain publishes what a
city *raised* and *spent*; it cannot know about an obligation until it is paid. A
city budgeting against the raw balance will over-commit. Aggora must track
approved-but-unpaid and expose:

```
uncommitted = available (chain) − Σ approved-but-unpaid (Aggora)
```

**7.2 Pending-payout state** for the §4.3 conflict rule — task and pseudonym only,
never a destination (N-5).

**7.3 Membership and tenure** per Orbit, for §4.2 and §6.1.

**7.4 The task and payout archive must be durable, signed, and mirrorable.**
Under §9.5 Case B a replacement instance starts with no history — the chain-side
balance survives, but a city's record of what it committed to does not. Since this
data is already public, the fix is availability, not secrecy: publish it as a
signed archive that anyone can mirror, using the same
trusted-by-signature model as §9.2.

**7.5 The public city-activity register — Aggora publishes it, and nobody else can**
`[decided 2026-08-22]`

**Aggora publishes a public register of which roster cities are *open* — meaning they
currently meet §6's treasury quorum — and which are not.** It is the answer to a real
question people have (*"is my city live?"*), and there is no other honest place for it
to come from.

> ⛔ **N-2 governs this absolutely: consensus must never read it.** The register is
> **informational.** No mint, no drain, no distribution and no validation rule may key
> on it, ever. *(That is the whole reason it is safe to publish — see below.)*

**Why Aggora publishes it, and not a git repository or the Foundation:**

| Publisher | Verdict |
|---|---|
| **Aggora** ✅ | **It is Aggora's own fact.** Quorum is membership, membership lives here and nowhere else. Publishing it creates **no new authority, no new key, and no new trusted party** — the thing that already knows it is the thing that says it |
| A git repository ⛔ | **Whoever holds merge rights decides what the world believes about every city.** It also invites the fatal step: a register in the repo *looks* like something consensus could read, and the day anything keys on it, AGC has an identity layer hosted on GitHub — forbidden by `architecture.md` §1.2 and §14, and refused in exactly this shape by [`Purpose.md`](Purpose.md) §4.1 |
| The Foundation ⛔ | **Strictly the worst option, and it reopens a decision.** Foundation custody is a **1-of-2 shared key** ([`Fire-as-a-mechanism-for-Foundation.md`](Fire-as-a-mechanism-for-Foundation.md) §0.1), accepted partly because the prize is bounded at ~13M. Welding the city register to that key means **one coerced person controls the Foundation *and* the public account of where AGC lives.** The prize stops being bounded |

**Why publishing it is acceptable at all** *(founder, 2026-08-22 — this is the argument
that carries it):*

> **A motivated state can already enumerate this.** Register decoy accounts across the
> roster and observe which cities have activity. **Fifteen thousand sign-ups is nothing
> to a state and it is automatable.** Paying a real cost to hide something an adversary
> obtains by working is a bad trade — and **the chain reveals no people regardless**,
> because membership never touches it (N-1, N-8, §1.2).

⚠️ **The condition that argument rests on, and it is not yet settled.** Enumerability
by probing requires that **Aggora show a member their city's member count or activity.**
⬜ **That decision is open (§9).** If Aggora shows it, the register mirrors a fact
already available and costs nothing. **If Aggora hides it, the register *creates* the
disclosure rather than reflecting it** — and this section's justification does not hold.
**Settle §9's item before publishing, not after.**

⚠️ **Publishing is a one-way door.** Once the register exists, Aggora can never
meaningfully hide member counts again — the option is foreclosed. **Take it as a
decision, not a default.**

> ### ⚔️ Adversary review, 2026-08-22 — **CLEARED**, with two conditions
>
> *"I went looking for four attacks. Three die on one fact: **per-city cumulative
> outflow is already a public chain quantity** ([`city-treasury.md`](city-treasury.md)
> §4). So **'which cities have never spent' — the harvest attacker's target list — is
> already published by consensus.** The register adds nothing there, and that was my
> best economic attack."*
>
> | Attack | Verdict |
> |---|---|
> | **Target selection** for the harvest attack (`Purpose.md` §4.1) | ✅ **Dead — dormancy is already on chain.** Zero marginal leak |
> | **Raid confirmation** — a city drops off the register weeks after a raid, confirming it worked | ⚠️ **Real. The delay kills it** — see below |
> | **Platform-censorship oracle** — censor Aggora in one country, watch those cities drop off | ⚠️ Same shape, same mitigation |
>
> ⛔ **CONDITION 1 — the delay is the mechanism, not a nicety.** *"A register published
> live is a different artifact from one published late, and only the second is the one
> The founder argued for."* **Publishing without a stated delay is not this decision.**
>
> ⛔ **CONDITION 2 — N-2 needs a tripwire, because the pressure on it is structural.**
> *"Every gate in AGC is a proxy for quorum. Air proxies it with recent outflow, §4.1
> proxies it, `SUBSIDY_CAP` proxied it before it died — and here is quorum itself,
> published. **Someone will eventually propose reading the register directly, and it
> will look obviously correct.** N-2 forbids it, but N-2 is a sentence and this pressure
> never goes away."*
>
> **The tripwire, stated so it can be recognised:** ⛔ **any proposal that would make a
> consensus rule easier to write *because the register exists* is this failure, whatever
> it is called.** The register may inform people. **It may never inform the chain** —
> and the moment it does, AGC has the identity layer §1.2 and §14 forbid, with a
> publisher who can be coerced.

**What the register must not contain:**

- ⛔ **No member counts, no names, no pseudonyms, no tenure data.** Open or not open, per
  city, and nothing else. *(A count is a live signal; a boolean is a status.)*
- ⛔ **No treasury balances or payout data.** Those are chain facts; anyone can derive
  them from the public counters, and Aggora restating them adds an authority where none
  is needed.
- ⚠️ **Publish on a delay, and state the delay.** A city appearing or disappearing *the
  week it happens* is an event with a date. A state that raids a city and watches it
  drop off the register has confirmed the raid worked — the same arrest-and-watch shape
  [`Fire-as-a-mechanism-for-Foundation.md`](Fire-as-a-mechanism-for-Foundation.md) §7.2b.1
  closes for the Foundation's counter. **The delay is what makes a status change
  un-attributable to a specific event.**
- ⚠️ **Small cities carry more risk than large ones.** In a city at the 40,000-person
  roster floor, *"who runs the crypto group"* is answerable by ordinary policing; in a
  city of millions it is not. **The register is least dangerous where AGC matters least**
  ([`Purpose.md`](Purpose.md) §2) — so if a coarser form is ever needed, coarsen by
  **region**, never by dropping the delay.

---

## 8. Availability and censorship resistance

**8.1 Reachable over multiple transports** — clearnet, onion, Telegram, IPNS, any
number (§9.2). Attestations are trusted by **signature**, never by origin, which is
why a bannable service like Telegram is safe to include: it cannot forge, and
losing it costs nothing.

**8.2 Onion access must be the default, not opt-in** (`deanonymization-review.md`
D-3). Aggora otherwise sees a pseudonym arriving from an IP address every session
for years — a durable location link entirely outside the current threat model. And
an opt-in privacy path protects its users *less*, by making its use the signal.

> ⚠️ §7.3's requirement that the *claim* use a fresh onion circuit is cosmetic if
> the *issuance* session was clearnet. Both halves must be onion.

**8.3 Open-source is accountability, not enforcement.** It lets people audit the
*published* code, not the code a server actually runs — and running many instances
multiplies the number of operators positioned to misbehave. This is why the
privacy properties above are built to survive a hostile instance rather than to
assume an honest one.

---

## 9. Open decisions blocking Aggora's design

> ⬜ **Added 2026-08-22 — does Aggora show a member their city's member count or
> activity level?** §7.5's public city-activity register is justified on the grounds
> that a state can already enumerate active cities by probing with decoy accounts.
> **That is only true if the platform exposes the signal.** ✅ *If yes* — the register
> mirrors an available fact and publishing is close to free. ⛔ *If no* — the register
> **creates** the disclosure and §7.5's justification collapses. **Decide this before
> publishing the register, not after**, and note that publishing first forecloses the
> choice permanently.

| Gate | Decision | Blocks |
|---|---|---|
| ~~G5~~ | ✅ **RESOLVED — verifier-threshold.** The verifiers sign; the platform holds no money authority | — |
| **G18** | ✅ **Threshold resolved: 5-of-8** *(corrected 2026-08-21 — this row still listed the threshold as open; `roadmap.md:713` and `city-treasury.md:2127` both record it resolved, and 5-of-8 appears consistently in 6 other places. The all-of-N fragility argument it cited is what **drove** the resolution.)* ⬜ Still open: verifier key registration, loss and rotation — same problem class as §9.6 | R8's construction |
| **G16** | Verifier eligibility rules | the flooding defence (§4.2) |
| **G21** | **Expulsion** (§6.4) — who votes, what majority, its effect on quorum and on tenure, re-admission, and what is published. Must not be able to drop a city below quorum by itself, and must not rest with the payout-verifier set alone | §6.4; entangled with G17 |
| **G17** | Release-quorum details — re-locking, member definition | §6 |
| **G13** | Cities that never reach quorum keep paying compulsory demurrage into an unusable fund | §6.1, and the §8.2 small-city problem generally |

---

## 10. Where each requirement comes from

| Requirement | Source |
|---|---|
| N-1, N-3, N-5 — the wall | §1.2, §6, §7.3 |
| N-2 — no consensus callout | §7.2 (oracle problem) |
| N-4, §4 — verifier independence | §7.1, §7.6.1, §9.1 |
| N-6 — task-based payouts only | §6 (treasuries demurrage-exempt), §7.7 |
| N-7 — quorum framing | §0 legal note, §9.4 |
| §2 — work key | §7.3.1 |
| §5 — blind credentials | §7.3, R8 |
| §6 — quorum | §7.7, `city-treasury.md` §5.7 |
| §7.1 — committed figure | `city-treasury.md` §4.5 |
| §7.4 — durable archive | §9.5 Case B |
| §8.2 — onion by default | `deanonymization-review.md` D-3 |
