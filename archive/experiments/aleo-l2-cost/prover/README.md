# The L2 prover — measured, 2026-09-18

**The question:** `../README.md` priced settling an L2 on Aleo and left out the prover, which
is the off-chain compute that proves a batch of private payments. This measures it.

⛔ **These are measurements on one laptop, not a design.** Intel i5-1135G7 (4 cores / 8
threads), 15 GB RAM, **no GPU**. `[MEASURED]` means timed here, with key generation timed
separately from proving; `[DERIVED]` is arithmetic on those numbers; `[ASSUMED]` is not
measured.

## What was measured

**The circuit** (`circuit/gen.py`; `circuit/example_b4.leo` shows one instance) is a
note-shaped private payment: ownership (Poseidon of the secret key), the input note's
commitment, **Merkle membership at depth 32**, the nullifier, **demurrage owed from a public
`k`** (D-6), value conservation, and two output notes. One transition proves `B` of them.
⚠️ This is *shaped like* an AGC L2 payment. AGC has no L2 design yet.

**The harness** (`harness/`) is Rust against `snarkvm = 4.10.0`, the same version leo 4.4.4
uses. It times key generation, witness generation and proving separately.

| batch `B` | constraints | key generation (once) | **proving** | proof | verifying key | peak RAM |
|---|---|---|---|---|---|---|
| 1 | 94,700 | 28 s | **26–30 s** (3 runs) | **957 B** | 673 B | 1.5 GB |
| 4 | 347,749 | 104 s | **86–90 s** (2 runs) | **957 B** | 673 B | 4.5 GB |
| 8 | — | — | ⛔ **stopped by Claude Code, low memory** | — | — | > available |

`[MEASURED]` **Proof and verifying-key size do not grow with the circuit.** Both are fixed.

### Per payment `[DERIVED from B=1 → B=4]`

- **84,350 constraints**
- **~20 s of wall time on this laptop, ~75 vCPU-seconds** (with ~3.7 threads busy)
- **~1 GB of prover RAM**

⚠️ **This is two points, so linear scaling is assumed, not shown.** The third point (B=8) was
stopped by Claude Code because the system ran low on memory. Varuna proving is typically
`n log n`, which would make larger batches slightly *worse* per payment, not better.

## 📐 Four findings, and the first one changes the model

### 1. 🔴 My L2 model assumed batches of 1,000–10,000 per on-chain check. The measurements forbid that for Leo circuits.

- **Aleo caps a program function at 4,194,304 constraints**
  (`MAX_DEPLOYMENT_CONSTRAINTS_V2`, snarkvm source). **At 84,350 per payment, that is ≤ ~48
  payments per transition.**
- **The fixed size of a proof holds for one transition.** Across several transitions the
  batch proof grows ~144 B per extra instance: 1,445 B at 2 transitions, 5,621 B at 31
  `[MEASURED, multi/]`. **`Snark::verify` takes at most 2,048 bytes** (the Leo array cap), so
  one on-chain check covers **~8 instances, ~384 payments** at most `[DERIVED]`.
- **Settling one real-size proof costs 44,308 µc** (957 B proof, 673 B vk held in state)
  `[MEASURED, settle_real/]`.

**Corrected settlement cost per payment:** **~390–920 µc**. `../README.md`'s 15–150 µc for a
validium does **not** hold for a Leo-built L2. **Corrected:** a validium is about **2–5×
cheaper than paying directly on L1**, not 142×. `[DERIVED]`

### 2. The way past the cap is a custom circuit, and then RAM becomes the limit

`Snark::verify` accepts **any** Varuna verifying key as bytes, and the key stayed 673 B at
every size. So an L2 circuit built **directly in snarkVM's Rust**, rather than as a Leo
program, is not bound by the 4.19M-constraint program cap. **One 957-byte proof could then
cover `B` payments.** What limits `B` becomes **prover memory: ~1 GB per payment** `[DERIVED]`.

| prover RAM | payments per proof | settlement per payment |
|---|---|---|
| 256 GB | ~250 | ~180 µc |
| 1 TB | ~1,000 | ~44 µc |

⬜ **Unverified:** that Aleo's universal SRS supports circuits that large, and that the RAM
slope holds. **This path means writing and auditing a custom circuit outside Leo, which is
a real G7-grade cost of its own.**

### 3. ⛔ Leo cannot verify a proof inside a proof, so the operator sees every payment

`Snark::verify` is **finalize-only**. Inside a circuit the compiler refuses it
(`ETYC0372034`). **Without recursion, users' own proofs cannot be aggregated.** The operator
has to **re-prove** each payment, and to do that it needs each payment's private witness:
amounts, keys-derived values, notes. **The L2 operator sees every payment in the clear.**
📐 **That is a second holder, of privacy, alongside the data holder `../README.md` found.**

### 4. The prover's cost in money: about a cent per wallet per year, on CPUs

`[ASSUMED]` **$0.04 per vCPU-hour**, a typical cloud on-demand rate. `[DERIVED]` from that:

- **75 vCPU-s per payment ≈ $0.0008 per payment**
- one payment a month → **~$0.01 per wallet per year**
- **a billion wallets → ~$10M a year** of CPU

⬜ **GPUs are not measured.** snarkVM has a `cuda` feature. If they deliver the usual
speedup, this figure falls by an order of magnitude or more.

## What this does to the answer the founder asked for

**Per payment, an L2 on Aleo costs roughly:**

| component | cost | status |
|---|---|---|
| proving, off-chain | **~$0.0008** (CPU) | `[MEASURED time × ASSUMED price]` |
| settlement on Aleo, Leo circuit | ~390–920 µc | `[MEASURED + DERIVED]` |
| settlement on Aleo, custom circuit | ~44–180 µc | `[DERIVED, unverified]` |
| data on Aleo (rollup only) | +224–525 µc | `[MEASURED × ASSUMED bytes]` |

**The founder's question was about fees users pay.** On an AGC-run L2 **users can pay zero**, and
AGC carries this cost instead. At a billion wallets that is roughly **$10M a year of proving
(CPU) plus 0.5–11M credits a year of settlement**, depending on the design. **The credit
price is not known here, so the two cannot be added.**

⛔ **None of this touches `I-9`.** A cheap prover is not a sound circuit.
