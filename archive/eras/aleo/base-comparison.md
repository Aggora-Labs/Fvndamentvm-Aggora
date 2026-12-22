# Leo/Aleo vs Aztec vs Noir — judged only against Phase 1's end goal

> ### 📐 Written 2026-09-17 by the Professor, at the founder's request
>
> **Scored against [`phase-1.md`](phase-1.md) §0 and nothing else.** Not "which is the better
> privacy chain" — **which one makes one AGC spend cheap, forever.** `[RESEARCHED 2026-09-17
> from vendor documentation and release notes; sources at the end. Some figures are vendor
> claims and are marked as such.]`
>
> ⛔ **This is a recommendation, not a decision, and it is not an audit.**

## 0. The one question that decides it

📐 **the founder's framing is the right one and it settles most of the argument: this is where
Monero failed.** Monero did not fail on cryptography. It failed because **per-transaction
cost lived inside the proof and scaled** — 937 KB per output and a 75 ms/output verify floor
at a roster of 15,000 (`archive/eras/monero/Block-size-constraints.md`).

**So the test is narrow.** One AGC spend has to do exactly three things:

| | The work | Is it secret? |
|---|---|---|
| 1 | Move value from a holder to a recipient | 🔒 **private** |
| 2 | Look up `k(n)` for the coin's public age | 🌐 **public** — `n` is public (§4.1) |
| 3 | Add `owed` to `demurrage_in[city]` | 🌐 **public** — amount and city are public (§5.1) |

⛔ **Two of the three are public work.** And public work inside a zero-knowledge circuit is
precisely the mistake that killed the old design.

> **The winning platform is the one with the cheapest PUBLIC state machine sitting next to a
> private transfer.** That is the whole comparison. Everything below is evidence for it.

## 1. The verdict

| | **Leo / Aleo** | **Aztec** | **Noir alone** |
|---|---|---|---|
| **Public state next to private transfer** | ✅ `finalize` — mature, priced | ✅ public data tree + enqueued public calls | ⛔ **none** |
| **G-1 · cost of one spend** | ✅ **priced today**, and just fell ~25× | ⚠️ exists, **Alpha, unpriceable** | 🔴 **forces the accounting into the circuit** |
| **G-2 · throughput** | ~50 TPS, roadmap 100+ | **>10 TPS** target for Beta *(2026–27)* | whatever host chain you pick |
| **Maturity** | mainnet since 2024, block 21.6M | **Alpha V5, July 2026** | n/a — a language |
| **Blocking gap** | Q9 (`signature::verify` in `finalize`) | 🔴 **no ECDSA in public functions** | 🔴 no state model at all |

✅ **Recommendation: stay on Leo/Aleo.** `[DERIVED]` Not because Aleo is elegant — because it
is **the only one of the three where G-1 can be answered with a measurement this quarter.**

## 2. Why Noir alone is the wrong shape — and it is the Monero mistake again

**Noir is not a chain. It is a circuit language that compiles to ACIR.** It has no state
model, no mempool, no validators. **Choosing Noir does not choose a base — it defers
choosing one**, and the moment you name the settlement layer, *that* is the real decision.

⛔ **And against G-1 specifically it is actively worse.** With no public state, AGC's
treasury counters and the `k_table` have to live in a Sparse Merkle Tree whose inclusion
proofs and updates run **inside the circuit** — roughly 14 hash levels per access at a
15,000-city roster.

📐 **That is Monero's failure in a new costume: public bookkeeping paid for at circuit
prices, per transaction, forever.** Aleo charges nothing in-circuit for the same lookup
because it happens in `finalize`, outside the proof entirely.

⚠️ **Noir's real value is different and worth keeping in view:** it is a **portability
hedge**. ACIR circuits survive a change of proving backend; Leo code does not. That is a
genuine answer to **M-4** (*being on another project's timeline*) — **but it is insurance,
not a base.**

## 3. Aztec — right architecture, wrong year

**Aztec has the architecture AGC wants.** Private notes executed client-side, **public state
in a public data tree**, and private functions that **enqueue public calls** for the
sequencer — structurally the same split as Aleo's transition/finalize. Its per-transaction
limits are generous for AGC: **64 public data reads, 64 public data updates, 32 enqueued
public calls.** AGC needs one read and one write. **Not a constraint.**

⛔ **Four findings from Aztec's own documentation, and any one of them defers it:**

1. 🔴 **"Circuits remain under-constrained."** Stated by Aztec's own limitations page. ⚠️
   **That is `I-9` — AGC's single largest correctness risk — present as a declared property
   of the platform.** `docs/phase-1.md` §6.14 names under-constraint as "the whole game now";
   building on a base that says this of itself inverts the risk we just concentrated.
2. 🔴 **No cryptographic operations in public functions — ECDSA, AES-128, Blake2s/3 are
   unsupported there.** ⛔ **Mechanism 3's judge-signature check cannot run in the public
   half.** Aleo's version of this question is Q9 and is merely *unverified*; on Aztec today
   the answer is documented and it is **no**.
3. 🔴 **"The Aztec stack is unaudited and under active development"**, and users are told
   **not to store "real, meaningful secrets."** A currency is meaningful secrets.
   **Mainnet Alpha V5 shipped July 2026, and a critical vulnerability in its proving system
   was found on 27 July 2026.**
4. ⚠️ **Throughput is behind, not ahead.** Aztec's stated Beta target is **beyond 10 TPS**
   (2026–2027), against Aleo's ~50 today. **The platform that would help most with G-2 is
   currently ~5× slower.** *(100+ TPS is a long-term vendor target, not a measurement.)*

⚠️ **Two smaller things that matter for AGC specifically:** the sender leaks in
private→public calls unless `enqueue_incognito()` is used — **and every AGC spend is a
private→public call** — and **key derivation may change in future rollup versions**, which
for a currency means wallets that may need migrating.

⬜ **Aztec is the right thing to re-examine when Beta lands and the proving bug is closed.**
It is not a rejection. It is a date.

## 4. Aleo — the case, with its costs named

**`finalize` is exactly the public state machine §0 asks for:** on-chain, re-executed by
validators, the only place mappings change, and **outside the proof.** The `k_table` lookup
and the `demurrage_in[city]` write both land there. **G-1's recommended design is native to
this platform rather than bolted onto it.**

**✅ And the economics moved the right way this year.** ARC-0005 introduced a
`COST_FACTOR` of 25 dividing `finalize_cost`:

| operation | before | after |
|---|---|---|
| `transfer_public` (public state writes) | 34,060 μc | **2,725 μc** — −91.9% |
| `transfer_private` (no finalize at all) | 2,242 μc | 2,242 μc — unchanged |

`[VENDOR FIGURES — ARC-0005, draft status]`

📐 **Read what that implies for AGC, because it is the closest thing to a G-1 estimate that
exists without deploying.** An AGC spend is a private transfer **plus** one mapping read and
one mapping write. `transfer_public` — which does roughly two mapping operations — now costs
**2,725 μc in total**, while a pure private transfer is **2,242 μc**. **So the public half of
an AGC spend plausibly adds only a few hundred microcredits to a private transfer: on the
order of 1.1–1.3× a plain private send, not 2×.**

⚠️ **"Plausibly" is doing real work in that sentence, and it is exactly why G-1 ends in a
measurement.** The authoritative cost table lives in snarkVM's source, not in published
documentation — **I could not find it published, and I am not going to infer it.**

**What Aleo costs us, unchanged by any of this:** the **permanent upgrade constructor**
(`N-3`, and `@admin` violates `I-8` — Q3), the **grindable block seed** (`G14`, the one G7
area the base change never helped), **fees denominated in Aleo credits** (`N-2`), and
**~25–33 identifiable validators** as a censorship surface (`N-6`).

## 5. What this changes about the throughput table

`phase-1.md` §0.4 assumed **1–2 slots per spend**. §4 above suggests AGC's spend is closer to
**1.1–1.3×** a plain private transfer than to 2×, which moves the honest planning row
upward. ⛔ **It does not change the conclusion.** Even at 100% of Aleo and one slot per
spend, AGC is **15.4× short** of the 771 tx/s the housekeeping requirement needs.

⚠️ **2026-09-18: the housekeeping requirement no longer exists** — the monthly refresh was
removed (D-7), so upkeep traffic is zero. **The conclusion survives for a different reason:**
a billion wallets making one payment a month still need 386 tx/s of *commerce*, 7.7× all of
Aleo. The L2 is required for use, no longer for upkeep.

📐 **So the base choice is not what closes G-2, and no available base is.** Aleo buys
~5× over Aztec today and the L2 is still required. **The base decides whether G-1 is
answerable; the L2 decides whether G-2 is.** Those are two different problems and this
comparison only settles the first.

## 6. What would change my recommendation

- ~~**A published Aleo finalize cost table showing mapping writes are expensive.**~~ ✅
  **Tested 2026-09-18 and it does not hold:** mapping operations *are* priced at ~10× an
  arithmetic instruction, and the `k_table` design still wins 77× on fee
  ([`../archive/experiments/aleo-upkeep/RESULTS.md`](../../experiments/aleo-upkeep/RESULTS.md)).
- **Aztec Beta with the proving vulnerability closed, an audit, and ECDSA in public
  functions.** Then §3's four findings become one (throughput), and the architecture
  argument is genuinely close.
- **A measurement showing an AGC spend costs closer to 2× a private transfer than 1.2×.**
  That halves the wallet capacity and makes the L2 urgent rather than eventual.

⬜ **All three are measurements. None is an argument.** Which is the same thing `phase-1.md`
§0.5 says about Phase 1 itself.

## Sources

- [ARC-0005: Reduce Execution Fees by 90% and Introduce Priority Fees](https://github.com/ProvableHQ/ARCs/discussions/92) — `COST_FACTOR`, the fee comparison table
- [Aztec — Limitations](https://docs.aztec.network/developers/docs/resources/considerations/limitations) — per-transaction limits, under-constrained circuits, unsupported crypto in public functions
- [Aztec — Public Execution (AVM)](https://docs.aztec.network/developers/nightly/docs/foundational-topics/advanced/circuits/public_execution) — the public/private split
- [Aztec — Road to Mainnet](https://aztec.network/blog/road-to-mainnet) and [Announcing Ignition](https://aztec.network/blog/announcing-ignition) — Alpha V5, Beta throughput target
- [Announcing Aleo Stack v4.4.0](https://provable.com/blog/announcing-aleo-stack-v4-4-0) — finalize parallelism, mainnet state
- Aleo's ~50 TPS figure: `[SRC: Messari]`, recorded in an internal planning record (not published) 2026-09-12
