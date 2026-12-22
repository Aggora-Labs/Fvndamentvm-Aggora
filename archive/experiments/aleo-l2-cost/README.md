# L2 cost per transaction — modelled on measured Aleo prices, 2026-09-18

**The question (founder, after D-7):** at a billion wallets, can an AGC transaction be kept
*super low* in fees? D-7 removed the upkeep; what remains is commerce — **one payment per
wallet per month is 386 tx/s, 7.7× all of Aleo.** So the transactions must be batched on a
second layer, and this is what that costs.

⛔ **A model, not a design.** Nothing here chooses an L2. `[MEASURED]` = leo 4.4.4's fee
calculator on a local `leo devnode`, which matched the fee actually charged to the
microcredit on every function executed today (`../RESULTS.md`). `[ASSUMED]` = not measured.

Reproduce: `python3 model.py`. Probe programs: `settle_probe/`, `settle_vk_in_state/`,
`da_size_probe/` — deploy them as in `../README.md` §5 to re-read the prices.

> 🔴 **CORRECTED the same day by measuring the prover — read [`prover/README.md`](prover/README.md).**
> This model assumed one on-chain check could cover 1,000–10,000 payments. **For a Leo-built L2
> it covers at most ~48–384**, so the validium figures below (15–150 µc, "142×") **do not hold.
> Measured: ~390–920 µc per payment, 2–5× cheaper than L1.** Large batches need a custom
> snarkVM circuit (~44–180 µc, unverified). Proving adds **~$0.0008 per payment** on CPU, and
> the operator sees every payment. The rest of this page still stands; the batch sizes do not.

## ⚠️ First: the old L2 reasoning does not transfer

`archive/eras/monero/L2-layer-considerations.md` §3 said *"an L2 that batches payments buys nothing; an
L2 that removes refresh obligations buys everything."* **That was true only because of the
monthly refresh — and D-7 removed it.** Batching payments is now the *only* thing an AGC L2
does. The city-scoped netting pool (L2-4) and its supporting ideas were built for a problem
that no longer exists; they are not wrong, but they are not the starting point.

## The measured inputs

| what | price | |
|---|---|---|
| One AGC spend directly on L1 | **2,139 µc** | `[MEASURED, executed]` |
| **Data posted to Aleo**, packed as `[field; N]`, ≤ 4 KB per tx | **~1.75 µc/byte** all-in | `[MEASURED]` |
| …the same data in bigger transactions | 2.8 µc/B at 8 KB, **5.0 µc/B at 16 KB** | `[MEASURED]` — superlinear above ~4 KB |
| …as `[u8; N]` instead of fields | ~5.9 µc/byte | `[MEASURED]` — never post bytes |
| **Settle a batch with a validity proof** — `Snark::verify` in `finalize`, vk held in a mapping, 2 KB proof | **150,350 µc** per batch (137,288 storage + 13,062 verify) | `[MEASURED]` at deploy; ⬜ **never executed with a real proof** |
| **Settle a batch by committee** — 5 × `signature::verify` in `finalize` | **14,843 µc** per batch | `[MEASURED]`; 1-signer version **executed**: valid accepted, forged rejected |

**Platform facts established on the way, all by the compiler or the chain:**
- ✅ **`Snark::verify(vk: [u8;N], varuna_version: u8, inputs: [field;M], proof: [u8;K])`
  exists and compiles inside `finalize`.** An Aleo program *can* check an L2's validity
  proof. **This is what makes a real rollup on Aleo possible at all.**
- ⚠️ **Arrays are capped at 2,048 elements** (`ETYC0372077`) — so a verifying key or a
  proof must fit in 2 KB, or the call does not take it.
- ⚠️ **A proof passed to `finalize` is stored twice** (transition input and future
  argument) and pushes the transaction past the 4 KB knee — that is why settlement costs
  0.15 credits, not 0.04.
- ✅ **Q9 answered:** `signature::verify` works in `finalize`, on a running chain.

## The result — per transaction, and at a billion wallets

`[ASSUMED]` **128–300 bytes of data per payment** must be public for anyone to rebuild the
L2's state: 2 nullifiers + 2 note commitments (128 B) plus a share of per-city demurrage
totals; encrypted notes go to recipients off-chain.

| design | batch | µc per tx | vs. direct L1 | credits/yr at 1B wallets | share of all Aleo at 1B |
|---|---|---|---|---|---|
| **direct on L1** | — | 2,139 | 1× | 25.7M | **772%** — impossible |
| rollup: validity proof, **data on Aleo** | 1,000 | 374–675 | 3–6× | 4.5–8.1M | 24–57% |
| rollup: validity proof, **data on Aleo** | 10,000 | 239–540 | 4–9× | 2.9–6.5M | 24–57% |
| **validium: validity proof, data OFF Aleo** | 1,000 | **150** | **14×** | 1.8M | ~1% |
| **validium: validity proof, data OFF Aleo** | 10,000 | **15** | **142×** | **0.18M** | ~0% |
| committee-signed, data on Aleo | 10,000 | 225–526 | 4–10× | 2.7–6.3M | 24–57% |

## 📐 What the numbers say

1. **Publishing the data on Aleo sets a hard floor: 224–525 µc per payment, whatever the
   batch size.** Batching amortises the *settlement*; it cannot amortise bytes. So a
   rollup that keeps its data on Aleo is **at best ~10× cheaper than L1** — and at a billion
   wallets it needs **a quarter to half of Aleo's entire capacity**. *It helps; it does not
   get to "super low," and it does not really scale to 1B.*
2. **Only keeping the data off Aleo gets to "super low."** A validium with 10,000-payment
   batches costs **15 µc per payment — ~0.00018 credits per wallet per year** at one
   payment a month, **0.18M credits a year for the entire billion**, and uses almost none
   of Aleo.
3. ⛔ **And that is the Adversary's law again: data held off-chain is data someone
   holds.** Whoever holds a validium's data can **freeze** users by withholding it. (With
   a validity proof they cannot *steal* — the proof forbids invalid state — but they can
   refuse to let anyone prove what they own.) **The cheap design names a holder.** Who
   that holder is — the city's own community, as `archive/eras/monero/L2-layer-considerations.md`
   L2-4 argued; a data-availability committee; an external DA layer — **is the real
   design question this model hands to the founder and Jean.**
4. **Committee-signed settlement is cheap to settle and changes nothing about data** — and
   its signers can sign a false state. **It saves ~135,000 µc per batch and costs the
   validity guarantee.** Only worth it if validity proving turns out infeasible.
5. **Who pays is now a policy choice, not a fee.** On an AGC-run L2 the user's fee can be
   **zero**; the operator pays Aleo. At 1B wallets that bill is 0.18M–8M credits a year
   depending on design. ⬜ **Where that comes from is the founder's decision.**

## ⬜ What is NOT measured — and the first one may dominate

- ⬜ **The prover.** A validity proof over 1,000–10,000 private payments is heavy off-chain
  compute (GPU-class), **paid in money, not credits, and possibly larger than everything
  above.** Nothing here prices it. `[UNMEASURED — the next measurement]`
- ⬜ **`Snark::verify` against a real Varuna proof.** Compiled and deployed; never run with
  a genuine proof and verifying key. Whether an L2 batch circuit's vk and proof fit in
  2,048 bytes is **unknown**.
- ⬜ **The 128–300 bytes per payment** is an assumption about a design that does not exist.
- ⬜ **Aleo's ~50 TPS** is a cited figure, not measured here, and any L1 slot AGC uses is
  shared with every other program on the chain.
- ⛔ **None of this touches `I-9`.** A cheap L2 is not a sound one.
