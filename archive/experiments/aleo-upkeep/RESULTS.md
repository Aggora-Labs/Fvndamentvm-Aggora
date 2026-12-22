# Q0 / G-1 — measured 2026-09-17 (instructions), fee measured 2026-09-18

**The question (`archive/eras/aleo/phase-1.md` §0): what does settling demurrage on one spend cost, and
is it O(1) in the coin's age?**

⛔ **Answered with numbers from the Leo compiler, not with an argument.**
`leo 4.4.4`, released 2026-09-17. Reproduce: `cd archive/experiments/aleo-upkeep && leo build`, then count
instructions per block in `build/q0_upkeep/q0_upkeep.aleo`.

> ⚠️ **2026-09-18 — the rule this benchmark implements has since changed.** The 2%/month
> surcharge was removed; the rate is now flat 995/1000 (`docs/design.md` §4.2, D-7). The
> programs below still use the piecewise schedule **as a dated record of what was measured.**
> **The conclusion only strengthens:** the flat rate's worst case is **7,909** epochs, not
> 2,036, so the loop gets ~4× longer while the table stays one read.

## The result

| implementation | loop bound | instructions in `finalize` | vs. the table |
|---|---|---|---|
| **`settle_table`** — one `k_table` read | — | **10** | **1×** |
| `settle_loop12` — compute the rule | 1 year | 55 | 6× |
| `settle_loop120` — compute the rule | 10 years | 487 | 49× |
| `settle_loop2036` — compute the rule | **the true worst case** | **8,151** | **815×** |

**Program size:** 18.7 KB with the short loops; **280.5 KB** once the 2,036-epoch loop is
included — against Aleo's 2,000 KB program limit.

## ⛔ The finding that actually settles it — it is worse than O(n)

**Leo requires compile-time-constant loop bounds.** A coin's age is a runtime value, so the
loop cannot run `age` times — it must run `N_MAX` times and mask the rest.

**And Leo forbids reassigning a variable from a conditional scope inside a `final` block**
(`ETYC0372109`); the compiler's own advice is to use a ternary. So the multiply-and-floor
executes on **every** iteration regardless.

> 📐 **Therefore option A is not O(n) in the coin's age. It is O(N_MAX), always.**
> **A one-month-old coin pays exactly the same 8,151 instructions as a 169-year-old one.**

⚠️ **That inverts the case for computing the rule.** The argument for option A was that the
common case is cheap and only ancient coins are expensive. **On Aleo there is no common
case — every spend pays the worst case, forever.**

## ✅ The fee — measured on a local chain, 2026-09-18

**Deployed to `leo devnode` (leo 4.4.4's built-in local chain, testnet consensus rules), then
executed and broadcast.** The fee below is the `fee_public` amount **read back from the
accepted transaction on the chain**, not the CLI's estimate — and the two agree to the
microcredit on every call.

| implementation | loop bound | finalize fee (µc) | total fee charged (µc) | vs. the table (total) |
|---|---|---|---|---|
| **`settle_table`** | — | **740** | **2,139** | **1×** |
| `settle_loop12` | 1 year | 1,599 | 3,000 | 1.4× |
| `settle_loop120` | 10 years | 10,239 | 11,642 | 5.4× |
| `settle_loop2036` | **the true worst case** | **163,519** | **164,922** | **77×** |

1 credit = 1,000,000 µc. **A table-based settlement costs 0.0021 credits; the true-worst-case
loop costs 0.165 credits — on every spend.**

### What the fee did to the instruction-count story

**The 815× shrinks to 77× in total fee, and to 221× in finalize fee.** Two reasons, both measured:

1. **Every execution pays ~1,400 µc of transaction storage regardless of what it computes.**
   That floor dilutes every ratio.
2. **Instructions are not priced uniformly.** Fitting the three loop variants: **each extra
   loop instruction costs exactly 20.0 µc** (10,239−1,599 over 432 instructions; 163,519−10,239
   over 7,664 — the same slope twice). The table's **10 instructions cost 740 µc — 74 on average**,
   because its three mapping operations are priced far above a `u128` multiply. *(My estimate,
   assuming its 7 other instructions cost 20 µc like the loop's: ~200 µc per mapping op.)*

📐 **So the benchmark's one assumption — "a mapping read is cheap relative to arithmetic" —
is FALSE per operation.** A mapping read costs on the order of ten arithmetic instructions.

✅ **And it does not matter.** The feared case was *"10 instructions with two mapping reads
losing to 55 with one."* **Measured: 740 µc against 1,599. The table wins even against a
loop bounded at one year**, and no real design can bound it at one year — Leo's
compile-time loop bound forces the full 2,036.

### ✅ Age-independence confirmed under real fees

`settle_loop120` at age 0, 12 and 120: **11,642 µc every time.** `settle_loop2036` at age 12
and age 2036: **164,922 µc both times.** The O(N_MAX)-always finding holds for the fee, not
just the instruction count.

### ✅ Correctness re-checked on chain

`demurrage_in` read back over REST after each execution, 1 AGC coin (1e9 units):
age 12 → `140402906` (table and both loops), age 0 → `0`, age 120 → `903013539`,
age 2036 → `1000000000` (`k` has floored to 0; the whole coin is owed). **All match
`reference/phase1-math`.**

### ⚠️ What this fee is and is not

- It is **snarkVM's pricing as shipped in leo 4.4.4**, applied by a local chain. It is
  **not a mainnet observation.** Aleo re-prices by consensus version; a re-run after an
  upgrade is cheap — `bench/README.md` §5.
- **Fees are paid in Aleo credits, not AGC.** Every AGC spend needs credits alongside it.
  That is a known cost of the base (`base-comparison.md`), not new here.

### Incidental, from deployment

- **Deploying the 2,036-iteration loop costs 305.8 credits** (205.7 of it storage for a
  277.6 KB program) vs. 51.6 for the whole `q0_upkeep` program. It is split into its own
  program, [`q0_worst/`](../aleo-upkeep-worst), so the main benchmark stays small.
- ⚠️ **The namespace fee depends on the program name's length:** `q0_worst` (8 chars) was
  charged **100 credits**, `q0_upkeep` (9 chars) **10**. Short names are priced as scarce.
  **Worth knowing before AGC's program name is chosen — it is permanent.**

## Correctness — the benchmark is only meaningful if both compute the same thing

**Leo's `k(n)` against [`reference/phase1-math`](../../../reference/phase1-math), the Rust model:**

| age | value | |
|---|---|---|
| 0 | 18446744073709551616 | ✅ |
| 1 | 18354510353341003857 | ✅ |
| 6 | 17900213336258359341 | ✅ |
| 7 | 17542209069533192154 | ✅ |
| 12 | 15856767599764629653 | ✅ |
| 60 | 6012655127053361408 | ✅ |
| 120 | 1789084428978620141 | ✅ |

**And `owed` by both paths, on a 1 AGC coin:** age 0 → `0` / `0`; age 12 → `140402906` /
`140402906`; age 120 → `903013539` / `903013539`. ✅

**The two paths compute the same rule. Only the cost differs.** That is what makes the 815×
a measurement rather than a comparison of two different things.

## What this does and does not settle

✅ **Q0 is answered on the evidence: take the table.** The margin is not close, and the
platform's loop-bound rule removes option A's only advantage.

✅ **G-1 is closed — the fee is measured, below.** It was the one step instructions could not
settle, and it did not change the answer.

⛔ **And none of this touches `I-9`.** A cheap circuit is not a sound one. External
cryptographic review is still required.

## Incidental findings, both useful

- **`@noupgrade` is the default in Leo's own `leo new` scaffold.** That is **Q3's**
  recommended answer shipping as the template default — the upgrade mode that keeps `I-8`.
- **Leo 4.x unified all functions under `fn`.** A function touching public state returns
  `Final` and carries a `final { }` block; `async transition` / `async function` are gone.
  Any AGC code written against a pre-4.0 example will not compile.
