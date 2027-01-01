# Launch security — when the founders' checkpoints end, and who merge-mines AGC in year one

> ### Written 2026-09-28, Story 1.9's implementation pass, from D-27, D-28 and D-29 (Jean's review, 2026-09-28: Part C.1; decided by D-42)
>
> **This page writes down what the founder decided. It does not re-decide it.** Q-C1 (when checkpoints end) is closed
> by **D-27 + D-29**; Q-C2 (who merge-mines in year one) is closed by **D-28**. What this page adds is the
> part those decisions left for Story 1.9, and **every such addition was `[DECIDED, D-42]` and was the founder's call; [D-42](../decisions/decision-record.md) decides them all (2026-09-28)** (`Ask First`: any threshold or duration; any plan that pays a pool from anything but AGC). They
> are collected in one place, [D-40](../decisions/decision-record.md), as a checklist the founder can accept, change or refuse line by line.
> **Three places read a decision narrowly rather than repeat it**, and each is marked where it occurs: the *upper* median (§A.1),
> the per-epoch *difficulty* as D-29's "hashrate" (§A.2), and a date in place of Q-C2's "until fee income covers it" (§B.5).
>
> **Two consumers.** **Story 4.4** implements Part A as a predicate. **Story 4.6** executes Part B.
> **Reading order:** the table below, then Part A or Part B, then Part C (Jean's review is C.1; **every finding is closed or accepted by D-42**).
>
> Levels, as in [`design.md`](../design.md): `[DECIDED]` the founder's call · `[READ]` read in source, with the path
> · `[DERIVED]` reasoning or arithmetic, shown · `[CANDIDATE]`/`[RECOMMENDED]` proposed, undecided · `[OPEN]` no answer yet.
> ⛔ **Nothing here clears `I-9`.** The node and the merge-mining stack are research-grade; an external audit still gates mainnet.
> `docs/economy.md` (FINAL, D-13) outranks `design.md`, and nothing below touches either.

---

## D-42: what the founder decided (2026-09-28)

> **Every P-line of §C.3 is answered by [D-42](../decisions/decision-record.md)**, by Heiko, Ege and Jean on the founder's delegation, and every `[RECOMMENDED]` or `[CANDIDATE]` marker below now reads `[DECIDED, D-42]`. **Where the ruling changes the text, the change is here and not in the body**, which is kept as the record of what was recommended.

| P | ruling | what changes in the text below |
|---|---|---|
| **P-1** | accepted: mean target difficulty, upper median, binding iff `h < R`, held checkpoints keep binding | the last clause holds only because of P-7 (JL-4) |
| **P-2** | accepted | `H`, the vk hash and `AGC_COINBASE_MATURITY` go in the network identity (Story 7.4) |
| **P-3** | accepted **as a watch line** | the effective tolerated share is 27-28%, and a split identity evades it (JL-5) |
| **P-4** | **amended** | rung 3 needs founder hashrate at least the pool's (1.0× at 33%); **rung 4 waits for P-7's guard** |
| **P-5** | accepted, **amended** | **the share report runs for ever, not until `R`** (§B.5's "until R" is replaced) |
| **P-6** | **amended** | it is a **readiness gate**, not an independence gate; add three named external operators with public keys announced beforehand; the go/no-go is the founder's |
| **P-7** | **replaced** | **finality semantics (Story 4.3) and a 50% work-parity guard**; "one epoch below the tip" is withdrawn |
| **P-8** | accepted on the record | add to the launch page: *after graduation AGC is as safe as the spread of its merge-miners, and nothing enforces the spread* |
| **P-9** | accepted | embed `B_g`'s hash in the genesis; the residual (about 16 blocks) is accepted; Story 7.4 checks the stamp |

**D-29's "two years" is one year of work** (12 epochs), payable in time and not money by a timestamp-lying majority; N stays 24; the fake is made loud by publishing the observed real block interval (§A.1, §B.4).

## 0. The two answers on one screen

| | | status |
|---|---|---|
| **When binding checkpoints end** | at the **first** of (a) the median of AGC's per-epoch difficulty over the last 24 epochs reaches **H**, or (b) 90% of the main curve is minted (**block 7,650,100** `[DERIVED]` 2026-12-06 at the 60 s block, was 3,825,050 at 120 s; ⚠️ "main curve" means the emission **before the tail**, `AGC_MAIN_CURVE_TOTAL`, which is 93.18 % of `MONEY_SUPPLY`, so 90 % of it is 83.86 % of `MONEY_SUPPLY`; read as 90 % of `MONEY_SUPPLY` the block would be about 9.66 M at 60 s (4.83 M at 120 s), so the number is the definition, D-204 / N-1). One-way. Advisory forever after | `[DECIDED]` D-27, D-29 (both triggers, `H`, 24 epochs as a median) · the per-epoch estimator and which median `[DECIDED, D-42]`, P-1 |
| **What a node measures** | AGC's own accumulated difficulty and its own minted total. **Both are consensus state.** Monero's hashrate is not measured, because no AGC block carries it | `[DECIDED]` D-27 item 4 · confirmed in source `[READ]` §A.2 |
| **H** | 50% of Monero's difficulty on genesis day, frozen as one plain number | `[DECIDED]` D-29 · how it is taken `[DECIDED, D-42]` §A.3 |
| **If the threshold is never met** | (b) ends binding checkpoints anyway, at most ~14.6 years in by block count (7,650,100 blocks at 525,600 a year; `[DERIVED]` 2026-12-06, was ~14.6 at 120 s by a different count). The founders are never permanent | `[DECIDED]` D-27 · cost stated §A.5 |
| **Who merge-mines in year one** | P2Pool first, on its merge-mining RPC, beside Tari; a fair launch; no private deal with any pool; founders mine openly from a published address | `[DECIDED]` D-28 |
| **The per-pool limit** | **25%** of AGC's blocks per attributable entity (the founders' address included) over non-overlapping 3,600-block windows (a block count; ~2.5 days at 60 s, `[DERIVED]` 2026-12-06), acted on above 27%; watched, never enforced by consensus | `[DECIDED, D-42]` §B.3 |
| **The remedy when a pool exceeds it** | a public, operational ladder: publish, ask, dilute, protect, record. **Never a consensus rule** | `[DECIDED, D-42]` §B.4 |
| **Until when** | the first **12 epochs** (year one), and the ladder stays in force until the founder records otherwise; the share report keeps running until checkpoints retire | `[DECIDED, D-42]` §B.5 |
| **If no pool joins** | **do not announce a genesis time** until an independent-operator gate is met on the public testnet; launching anyway is a separate, explicit decision | `[DECIDED, D-42]` §B.6 |
| **Who is paid, and in what** | AGC only: the block reward and fees. Nothing else, to no one | `[DECIDED]` D-8 · §B.7 |

---

## Part A — Q-C1: the retirement rule

### A.1 The rule, as a predicate

> ⭐ **Story 1.25 (D-805, 2026-11-14): AGC's target is 60 s, so every block count below scales and one formula changes.** `EPOCH` = **43,200** blocks;
> `T` = **17,188,452,909,599,642,710** (the 60 s schedule's main-curve total, 402.8 AGC below the 120 s one); deadline (b) is **block 7,650,100**, still in
> **epoch 177**, reward 709.8 AGC, **14.55 years** by block count (525,600 blocks a year); the median rule (a) can first fire at height 24 × 43,200 = 1,036,800.
> Monero stays at 120 s, so a Monero difficulty is `hashrate × 120 s` and an AGC one `hashrate × 60 s`: **`H = floor(D_M / 4)`** is 50 % of Monero's hashrate in
> AGC's units (it was `floor(D_M / 2)` while both chains ran at 120 s). The epoch now runs ~0.95 % long, not ~1.7 % (`docs/design.md` §2.5). **Story 19.20 (2026-12-06) re-derived the text below at 60 s, `[DERIVED]`; a 120 s figure that is kept is a dated note.** `reference/phase1-math/tests/emission.rs` and the node's `story_4_4` pin the figures.

`[DECIDED]` D-27, D-29. `[DERIVED]` the exact form. Let `EPOCH = 43,200` blocks (`mechanisms.md` §2; 21,600 at 120 s), `E_k` the per-epoch difficulty of §A.2, `H` the genesis
constant of §A.3, `T = 17,188,452,909,599,642,710` atomic units (17,188,453,312,370,682,291 at 120 s) (the main curve's lifetime total: `already_generated` when the
first tail block starts; `reference/phase1-math/tests/emission.rs`, `first_tail_generated`).

```
Binding checkpoints end at   R = min(R_a, R_b)                    (R = infinity until one of them happens)

R_a = the first epoch-boundary height  h = 43,200 * m,  m >= 24,  at which
        the 13th smallest of { E_(m-24) ... E_(m-1) }  >=  H                       (median of the last 24 epochs)

R_b = the first height at which the block just minted takes
        10 * already_generated  >=  9 * T                                          (90% of the main curve; integer only)
```

- **(a) is evaluated only at epoch boundaries** (`height % 43,200 == 0`), from headers already validated. So it cannot first fire
  before **height 1,036,800**, 24 epochs in, about **two years** (24 x ~727 h = 726.8 days at the epoch's ~0.95 % overrun; 518,400 and 24 x 732 h at 120 s, D-21). This is D-29's N.
- **(b) is evaluated every block** and is block-exact: **block 7,650,100** (block 1 is the first block that pays a reward, as in the reference replay; the genesis block mints nothing), epoch 177, where the reward is **709.8 AGC** (3,825,050 and 1,419.6 AGC at 120 s).
  `[DERIVED]` I replayed the D-11 rule block by block in integers (an independent replay, not the crate): `already_generated` is
  15,469,607,578,359,290,594 before that block and 15,469,608,288,163,943,606 after it (the 60 s replay of `emission.rs`; the 120 s totals were 15,469,607,515,871,141,375 and 15,469,608,935,480,477,197); the first block whose total reaches
  `9T/10` = 15,469,607,618,639,678,439 is 7,650,100, and the block before it does not. **Under D-34 the reward never bends with block
  size, so `already_generated` is a function of height alone**: (b) is the constant height 7,650,100, and Story 4.4 should assert that
  the predicate and the constant agree. The replay is now a test: `reference/phase1-math/tests/emission.rs`,
  `the_checkpoint_retirement_deadline_first_holds_at_block_7_650_100` (it pins the height, both totals and the reward, and passes).
- **Epochs are zero-indexed:** epoch `k` is blocks `43,200k … 43,200(k+1) - 1`, so "epoch 177" is the epoch that block 7,650,100 falls in. A "year"
  in Part B means **12 epochs = 518,400 blocks** (~363 days at the ~0.95 % overrun: 12 x 726.8 h; 259,200 blocks and ~366 days at 120 s), not the 525,600 blocks of a block-count year.
- **Arithmetic is `u128`, no floating point:** `10 x already_generated` and `9 x T` do not fit a `u64` (`T` is within 7% of `u64::MAX`), `W_k` is a
  difference of accumulated difficulties, and `E_k` and `H` are compared as integers.
- **Where the rule bites** `[DECIDED, D-42]`, P-1 (D-27 fixes *that* checkpoints retire, not the off-by-one): a block at height `h` is validated
  with binding checkpoints **if and only if `h < R`**. The block at `R` is the first retired one. Both triggers are computable from the block's
  parent alone: `R_a` from the headers up to `h - 1` (the boundary height `h` reads only the epochs before it), `R_b` from `h` (a function of
  height alone, above). Nothing in the block being validated can move `R`. **`R` is computed from the branch under validation**: the 25 stored
  numbers are read from that branch's own headers, never from a cache shared between branches, so a reorg across an epoch boundary cannot leave
  a stale `A` behind.
- **The median, exactly** `[DERIVED]`: for 24 values there is no middle one, so the rule must say which. **D-29 says blocking graduation
  takes 13 of 24 epochs of suppression**, which holds only for the **upper median, the 13th smallest**: graduation then needs at least
  **12 of the 24** epochs at or above `H`, and blocking it needs 13 below. (The lower median, the 12th smallest, would make it 12 to
  block and 13 to graduate.) **This page uses the upper median because it is what D-29's own number means. The founder confirms it (P-1, D-40).**
  If he meant the other, Story 4.4 changes one index.

### A.2 What a node measures, from consensus state alone

⛔ The Story's hard requirement: **every input is consensus state, so every node retires at the same height.** Not the wall clock, not
an external feed, not an operator's judgement, not a founder's message.

| input | where it lives | why every node computes the same value | who can move it |
|---|---|---|---|
| block height | the header | it is the chain's own count | nobody |
| **`A(h)`**, AGC's accumulated difficulty | `accumulated_monero_randomx_difficulty` in each header's accumulated data, a running sum of every block's **target** difficulty (`node/base_layer/core/src/blocks/accumulated_data.rs:127-149`, `[READ]`); with one algorithm it is the whole chain weight. **AGC has one** (Story 2.2, RandomX merge-mining only): a genesis check must assert that no other algorithm is accepted, or `W_k` would count work that is not Monero-RandomX | a pure function of the headers | the LWMA target, which reads header timestamps and the hashrate that solves blocks (LS-1) |
| **`H`** | a genesis constant, `u64` | frozen in genesis, never changes | nobody after genesis; before it, the founders measure it in public (§A.3) |
| `already_generated` | the coinbase counter | a function of height alone under D-34 | nobody |

**The per-epoch statistic** `[DECIDED, D-42]` (D-29 says "AGC's per-epoch hashrate" and does not name an estimator; this is the simplest one that
needs no clock). With `A(-1) := 0`:

```
W_k = A(43,200*(k+1) - 1) - A(43,200*k - 1)      the work the epoch's 43,200 blocks carried
E_k = floor( W_k / 43,200 )                        the mean target difficulty of a block in epoch k
```

`E_k` is a per-block difficulty, so it is compared with `H` **as a difficulty number, with no division by time.** That is why it needs no
timestamp arithmetic of its own, and why `H` can be "a plain difficulty number" as D-29 says. Epoch 0 includes the genesis block's stored
difficulty; it is one block in 43,200, and epoch 0 is the least likely to matter. The node keeps `A` at the epoch boundaries, so the
predicate needs 25 numbers and no new state, read from the branch being validated (§A.1, "Where the rule bites").

**Why `E_k` and `H` share a unit** `[READ]` + `[DERIVED]`. Both are "expected hashes to find a block": Monero accepts a hash when
`hash x difficulty` does not overflow 256 bits (`aggora-coin@b4dbe48`, `node/monero/src/cryptonote_basic/difficulty.cpp:105-120`, `check_hash_64`),
and the AGC fork's `Difficulty` is `U256::MAX / hash` on the same RandomX hash
(`node/base_layer/transaction_components/src/tari_proof_of_work/difficulty.rs:74-87`). Both chains aim at **120 s a block**
(Monero `DIFFICULTY_TARGET_V2 = 120`, `cryptonote_config.h:95`; AGC `AGC_TARGET_BLOCK_TIME` was 120 until Story 1.25 and is 60 since), so a difficulty was
`hashrate x 120 s` on both, and `H = floor(Monero's difficulty / 2)` was 50% of Monero's hashrate in AGC's units. ⭐ **At AGC's 60 s it is `H = floor(D_M / 4)`.** ⚠️ AGC's epoch runs ~0.95% long at 60 s (~1.7% at 120 s, D-21), so at equilibrium
`E_k` sits ~0.95% above `hashrate x 60`: a small tilt toward graduating, negligible against a 50% threshold, recorded so nobody rediscovers it.

**Heiko's reason for not measuring Monero directly, confirmed** (D-27 item 4 said `[READ, unconfirmed]`). `[READ]`, `aggora-coin@b4dbe48`, `node/monero@3ca4c30`:

- A Monero **block header has five fields and no difficulty**: `major_version`, `minor_version`, `timestamp`, `prev_id`, `nonce`
  (`node/monero/src/cryptonote_basic/cryptonote_basic.h:471-486`, `struct block_header`).
- Monero's difficulty is **per-block data each Monero node computes and keeps in its own database**
  (`node/monero/src/blockchain_db/blockchain_db.h:146-147`, `cumulative_difficulty_low/high`; `:1026`, `get_block_cumulative_difficulty`), and reports over RPC
  (`core_rpc_server_commands_defs.h:710-711`). It is not in a block.
- What an AGC block carries of Monero is `MoneroPowData`: the Monero header, the RandomX key, the transaction count and root, the coinbase's
  Merkle proof, prefix and extra field, and the aux-chain Merkle proof
  (`node/base_layer/core/src/proof_of_work/monero_rx/pow_data.rs:490-509`, AGC fork at `7e1d196`). **No Monero difficulty, no Monero hashrate.**

So an AGC node could learn Monero's hashrate only by running Monero, and two nodes would then read two different Monero chains at two
different moments. That fails D-26 and is a chain split. **The rule must, and does, compare AGC's own difficulty with a number frozen at genesis.**

### A.3 How `H` is frozen `[DECIDED, D-42]` (D-29 fixes the value; the procedure is the founder's to accept, P-2)

D-29: *"H = 50% of Monero's hashrate on genesis day, measured once at genesis and frozen as a plain difficulty number."* The procedure that makes that checkable:

1. **Announce the procedure weeks ahead, not the number.** (D-28 publishes the software and genesis time weeks ahead; `H` cannot be known then.)
2. **On genesis day, read Monero's difficulty `D_M`** at a Monero block `B_g`: the last block at least **10 blocks (~20 minutes) below Monero's tip** at a published
   measurement time `T_h`, so a Monero reorg cannot change it. `T_h` is **at least one hour before the genesis time**, so there is time to build and publish item 3's release.
   `D_M` is the block-header RPC's **`difficulty` of `B_g`** (`get_block_header_by_height`), **not** `get_info`'s `difficulty`, which is the *next* block's. Story 7.4 pins the exact call.
   `H = floor(D_M / 4)` (Story 1.25: AGC at 60 s against Monero's 120 s; `floor(D_M / 2)` while both ran at 120 s). **Publish `B_g` (height and hash), `D_M` and `H` before any AGC block exists**, so anyone can recompute them with their own monerod.
   One block's difficulty is already an average over Monero's recent blocks, so no further smoothing is added; D-29 fixes "genesis day", and the choice of block is the residue.
3. **`H` reaches the node as a one-line release** on top of the weeks-ahead build, from a reproducible build (Story 7.4), so anyone can diff the two and
   see that the only change is that constant. Nobody gains a mining edge from knowing `H` early: it decides nothing for two years.
   **Two guards** `[DECIDED, D-42]`: a wrong `H` must be caught at the handshake and not two years on, so `H` sits among the constants a node hashes into its
   network identity and a node with a different `H` refuses to peer (Story 2.1/2.2 place it); and **genesis waits for the release**: if it is late, the genesis time moves
   and the launch page says so up front.
4. **The genesis sanity check must assert `10 x min_difficulty <= H` and `initial_difficulty < H`.** ⛔ A difficulty floor or start value at or above `H` would graduate the chain at epoch 24
   by parameter, whatever the hashrate. D-21 already requires `min_difficulty` far below the launch equilibrium (its proposal: at most
   `0.1 x hashrate x 120` at 120 s, `0.1 x hashrate x 60` at 60 s `[DERIVED]` 2026-12-06); this makes the same constraint checkable against `H`, with the factor of ten as the margin (`[DECIDED, D-42]`, the same ten as D-21's). Story 2.1 and 2.2's genesis sanity checks are the place.
   ⚠️ **The 600,000 floor's launch hashrate is an ASSUMPTION, not a reading (DW-515; `[DERIVED]` 2026-12-06, Story 19.20).** `min_difficulty` = 600,000 (D-816) is `0.1 x 100 kH/s x 60 s`: it
   takes the launch network to be about **100 kH/s**, and nobody has measured that, because nobody mines AGC for real yet (DW-312). **What would change it:** (a) a measured launch hashrate, from the
   public testnet or the first days of a real launch; at a tenth (10 kH/s) the floor would equal the equilibrium difficulty and stop being a floor (`10 x min_difficulty <= H` still holds, but D-21's
   margin of ten against the launch equilibrium is gone); at ten times (1 MH/s) it is a hundredth of the launch difficulty, harmless to the rule, and Part F's "at the floor" rows stop describing the launch; (b) the number of pools that merge-mine at launch (the participation of Part F); (c) D-816's own reasoning, which is a consensus constant and not this page's to move.
   The floor does not enter `H` (that is Monero's difficulty at genesis): it enters the sanity check above and the cost of rewriting the first days (Part F, row "the floor"). Part F shows what a
   day, a week and a month cost at the floor and at 100 kH/s.
5. ⬜ **`B_g` also fits archive/eras/monero §10.5's launch defence** (genesis embeds a public value that postdates the announcement, so nobody can pre-mine): reusing
   `B_g`'s hash costs nothing. D-28 does not mention it, and a change of base clears no gate, so it is **`[OPEN]`, not assumed** (LS-9).

**What `H` does not do, accepted by D-29 (Heiko):** it is fixed while Monero grows. If Monero's hashrate grows by a factor `g`, `H` is `50%/g` of Monero's hashrate
that year. `[DERIVED]` D-27's 90% deadline is what bounds it.

### A.4 The properties, stated

- **One-way.** `retired(h)` is defined as *"`R <= h`"*, and `R` is a minimum over history, so along any one chain **once retired, always retired**: falling
  hashrate never reverses it. (The "re-arm if hashrate collapses" variant was raised and **not chosen**, D-27 item 5.) `[DECIDED]` D-27.
- **A reorg is not a reversal.** `R` is a function of the chain it is computed on. A branch that forks before `R` has its own `R`; that is fork choice,
  not hashrate falling back. Story 4.4 tests a reorg across `R`.
- **Afterwards checkpoints are advisory, forever** `[DECIDED]` D-27 item 2. A node **warns loudly** when its chain contradicts a checkpoint, keeps following the
  most-work chain, and **enforces one only if its operator opts in** (Monero's DNS checkpoints work the same way, D-27 item 3). Nobody can bind a node again.
- **Checkpoints held at `R` keep binding the history they named** (Story 4.4's "Old checkpoints" row) `[DECIDED, D-42]`, P-1: a branch that forks below the highest binding checkpoint `c < R` is
  rejected, before and after `R`, so retirement is not a way to un-finalise history. **No checkpoint published after `R` binds anything**: it warns and, if the operator opts in, enforces.
  D-27 item 2 ("advisory forever") is read as applying to checkpoints **published after `R`**; reading it to make *old* checkpoints advisory too would let a hashrate majority rewrite
  history below them once `R` passes. Story 4.4 tests both a post-`R` reorg below a held checkpoint (rejected) and a post-`R` checkpoint that contradicts the chain (a warning only).
  ⬜ Which checkpoints a node holds is out-of-band
  and can differ between nodes before `R`: that was true of every checkpoint scheme, and is why a checkpoint may only choose between branches (I-8). **The rule makes
  the retirement *height* identical on every node. It does not, and cannot, make the *set of checkpoints* identical.** (LS-6.)
- **I-8 holds.** Retirement changes what nodes do with a checkpoint's *branch choice*. A checkpoint can never create, move, burn or redirect a coin, before `R` or after.

### A.5 The never-met case

If AGC never reaches `H`, **(b) still ends binding checkpoints at block 7,650,100**: about **14.55 years** by block count (525,600 blocks a year) and
**~14.7 years** at the ~0.95 % epoch overrun (`[DERIVED]` 2026-12-06; 3,825,050 blocks, 14.6 and 14.8 years at 120 s). `[DERIVED]` So **the founders are never permanent**, which is what M-1 needs from this rule.

⚠️ **What that costs, said plainly.** In the worst case the founder key holds binding power over history for **more than a decade**, on a chain whose
security is, for that time, partly that one key (D-18: `m = 1`, the founder's). §2.3's rule stands: *do not call the chain trustless while checkpoints are in force.*
The ~14.6 years (14.55 by block count) is the price of a deadline nobody can extend; (a) is what makes the period short if AGC grows strong.
**If Monero's hashrate collapses, or merge-mining with it ends** (M-3), `H` stops meaning "half of Monero" and (a) says nothing useful: only (b) remains, which is the reason for a deadline that
reads no external quantity at all. **D-27 item 5's open guard** (a coerced
*binding* checkpoint in the early years) is unanswered and is carried as LS-7.

### A.6 Why not the alternatives (already decided; kept so they are not re-asked)

| alternative | why it failed |
|---|---|
| "X% of Monero's hashrate" measured by the node | an AGC node cannot see Monero's hashrate (§A.2); D-26 and determinism (D-27 item 4) |
| "N epochs in a row" | Jean's reset attack: withdraw hashrate for one epoch and two years reset, so binding power is indefinite (D-29) |
| a threshold with no deadline | founders permanent if the threshold is never met; M-1 exists to prevent that |
| an operator's or founders' judgement | the Story's `Never`: retirement is a rule the chain can check |
| Monero's own model unchanged | no exit, and its checkpoints are warn-only, while AGC's bind (D-27 item 3) |

### A.7 The numbers, together `[DERIVED]`

| | height | epoch | wall-clock | notes |
|---|---|---|---|---|
| earliest (a) | 1,036,800 | 24 | ~2.0 years (726.8 days; was 518,400 and 732 days at 120 s) | `m = 24`, needs 12 of 24 epochs >= H |
| 12 epochs (year one, §B.5) | 518,400 | 12 | ~363 days | 8,722 h at 726.8 h an epoch (259,200 and 8,784 h at 120 s) |
| (b), the deadline | **7,650,100** | 177 (0.09 into it) | 14.55 years by block count, 14.7 with the epoch overrun | 90% of 17,188,452,909 AGC minted; reward 709.8 AGC (3,825,050, epoch 177, 1,419.6 AGC at 120 s) |
| the first tail block | 11,262,265 | 260 | year 21.4 (5,631,133 at 120 s) | `economy.md` §3 |

---

## Part B — Q-C2: the year-one plan

### B.1 Why year one carries the weight `[DERIVED]` (D-28)

Year one mints **~2.17B AGC, about one coin in eight of the whole main curve** (`economy.md` §3). **Whoever mines year one owns them.** So this plan is a wealth-distribution
decision as well as a security one: a single large pool switching AGC on for nothing would be a **premine by accident**, and would hold AGC's history as well. Heiko's
correction, kept: since D-10 miners *are* paid; the difficulty is that the coin has no price on day one, not that fees are small (fees at launch are ~zero).

### B.2 Who merge-mines, and how `[DECIDED]` D-28

1. **P2Pool first**, AGC as one more merge-mined chain, beside Tari (spike S-4: Tari implements P2Pool's multi-aux-chain tag, so AGC can be one more aux chain in the same
   Monero coinbase). P2Pool pays thousands of small miners who each run their own node.
2. **AGC's node implements P2Pool's merge-mining RPC** (Story 4.6). `[READ]` from `SChernykh/p2pool` `docs/MERGE_MINING.MD`, read 2026-09-28: an aux chain implements three methods,
   **`merge_mining_get_chain_id`** (a unique 32-byte id), **`merge_mining_get_aux_block`** (returns `aux_blob`, `aux_diff`, `aux_hash`) and **`merge_mining_submit_solution`**
   (a Monero template with enough work for the aux difficulty), and P2Pool supports "no more than 15-16" aux chains in practice. An operator then adds AGC with D-28's
   `--merge-mine host:port WALLET`. ⭐ **Story 19.14 (2026-12-09, D-858) built the first two calls, off by default and loopback by default** (`merge_mining_rpc_listen_address`); ⭐ **Story 19.15 (2026-12-10) built the third, `merge_mining_submit_solution`** (P2Pool's solution is applied as an AGC block through the node's one submit path; the payee stays the held template's), and the real P2Pool runs in Story 19.16. ⛔ **The `WALLET` P2Pool sends is a LABEL, not the payee**: P2Pool v4.18.1 drops an address over 763 characters and AGC's pair address is about 1,188, so the NODE pays each height to its operator's file of one-time coinbase keys (`merge_mining_coinbase_keys`, from `agc-wallet coinbase-keys`); see `docs/operations/merge-mining-beside-tari.md` §7. `[CANDIDATE]`.
3. **A fair launch:** the software and the exact genesis time are published **weeks ahead**, so anyone can mine from block 1.
4. **Big pools are welcome. No private deal with any single pool, no partnership terms, no side payment.** If P2Pool has no aux-chain slot for AGC, or declines it, any other
   merge-mining pool that implements the same three methods is as welcome, on the same terms; if none does, §B.6 applies.
5. **The founders mine on P2Pool, from a published address**, like any miner and in the open, so their year-one coins are visible and cannot be mistaken for, or become, a stealth premine.
6. **The checkpoints (D-27) cover the gap** if a large pool dominates early.

~~⚠️ **What that document does not say, and the plan depends on** `[OPEN]` (LS-8, for Story 4.6): **how a merge-mined chain's block reward is split among P2Pool's miners** and which wallet
the `WALLET` argument pays. "No single pool dominates" is only as true as that split is broad. Story 4.6 establishes it against the real RPC before the plan is claimed to work,
and Story 2.3's coinbase must be able to pay whatever shape it needs.~~
⭐ **LS-8 answered by Story 19.16 (2026-12-11), from the pinned P2Pool source (v4.18.1) and the run: P2Pool does NOT split an aux chain's reward.** Its PPLNS window builds the
Monero coinbase only; an aux chain gets one fixed `address` per P2Pool node (the `WALLET` of `--merge-mine`) and a solution only from the P2Pool node whose own miner met its
difficulty, so an AGC block found through P2Pool pays the key file of the AGC node that P2Pool node polls (D-858), and the sidechain's miners share Monero's reward alone
(P2Pool's README says the same of Tari: "solo mode"). **So "no single pool dominates" holds for AGC's hash power, not for its reward:** the reward is as broad as the number
of P2Pool node operators who run their own AGC node; item 5's published payout address is a key file of the founders' own AGC node. ⚠️ **The plan's reward claim therefore needs restating** (items 1 and 5 read "no single pool dominates" as if the reward followed the hash power): owed to the room, not done here. Each claim with its `file:line`:
`testnet/results/story-19-16/reward-split.md`. `[CANDIDATE]`.

### B.3 The per-pool limit `[DECIDED, D-42]` (Ask First; P-3)

**No attributable pool holds more than 25% of AGC's blocks, measured over 3,600-block windows** (R-25's window; a block count, so ~2.5 days at 60 s, ~5 days at 120 s `[DERIVED]` 2026-12-06; D-42's 3,600 is kept and not re-decided here; non-overlapping, below), and the ladder acts on a reading above 27%.

- **Why 25%** `[DERIVED]`: selfish mining pays a miner whose share `a` exceeds `(1 - g) / (3 - 2g)`, where `g` is the share of the network that sides with the selfish
  miner's blocks in a tie (Eyal and Sirer, 2013): 1/3 at `g = 0`, **1/4 at `g = 1/2`**, zero at `g = 1`. A cap at 25% keeps every pool at or under that threshold when the network splits evenly on ties. ⚠️ A **well-connected** pool has `g > 1/2` and profits below 25% (`1/6` at `g = 3/4`): the limit is a compromise between that and
  noise, not a proof that a pool under it cannot profit, and `[DERIVED]` the attacker who matters for M-1 is a majority, which the 33% rung and the checkpoints are for. It is the tightest line that is not lost in noise: a pool whose true share is 25% *measures* 25% +/- **0.72%** (one standard deviation over 3,600 blocks,
  `sqrt(0.25 x 0.75 / 3600)`), so a reading of 27% is real.
- **What it counts.** A pool is an **attributable payout entity**: a pool tag, a payout address or a P2Pool payout set, as far as the chain and the pools' own announcements
  show it. P2Pool is counted by its miners' payout addresses, not as one pool, and **P2Pool's aggregate share is reported separately as a protocol concentration, watched but not limited**
  (a bug in one client should not be able to stop most of AGC). **The founders' published payout address(es) count as one attributable entity under the same limit**, and the founders and
  named supporters are also reported together (§B.6 uses that figure); the founders publish the supporters' list, address by address, before genesis. Blocks that cannot be attributed are shown
  in every report as an **"unattributed" share**, so a reader can see how much of the picture is missing.
- **Windows** `[DECIDED, D-42]`: the report uses **non-overlapping windows of 3,600 blocks aligned to multiples of 3,600** (the first report is at block 3,600), not a rolling window, so "two consecutive
  windows" (rung 2) is two independent readings. A window's reading **exceeds the limit at 27%**, the limit plus about three standard deviations of the sampling noise above (0.72%), so a pool whose true share is
  exactly 25% does not fire a rung about half the time. The limit is **25%**; the *trigger* is a reading over 27%.
- **Few entities.** With **fewer than four** attributable entities the 25% limit cannot be met (four at 25% is the most the arithmetic allows): the report says "limit unsatisfiable", and rung 5 applies
  directly, since M-2's "no dominant pool" is not met.
- ⛔ **It is a watch line, never a consensus rule.** Two reasons `[DERIVED]`: a pool can split its identity across addresses (D-28 item 3), so a consensus cap binds the
  honest and misses the attacker; and a rule that rejects valid proof-of-work from a "large pool" would be a new lever on liveness, with a classification nobody can make without an
  identity layer (I-2). *Attribution is best-effort and off-chain: the share report says so.*

### B.4 The remedy when a pool exceeds the limit `[DECIDED, D-42]` (Ask First; P-4)

The remedy is **operational, in five rungs, and each rung is public.** It is applied by **the launch operator (Story 4.6's owner)**, and **the founder decides rungs 2 and 5**
(named-pool outreach is already an `Ask First` in Story 4.6).

| rung | when | what | what it costs |
|---|---|---|---|
| 1. **Publish** | every window | the share report names every attributable entity and its share, and flags any reading over 25%, on the launch page | nothing |
| 2. **Ask** | two consecutive windows over **27%** | The founder (or whom he names) asks the pool's operator to cap, or to route through P2Pool | a conversation; no terms, no payment (§B.2 item 4) |
| 3. **Dilute** | any window over **33%**, the selfish-mining threshold at its worst case (`g = 0` above): a pool over it profits from selfish mining whatever the network does | the founders and their supporters point their own hashrate at P2Pool and at smaller pools, the one lever the founders hold that moves shares (and, if the entity over the line is the founders' own, they throttle it); publish that they did | their opportunity cost; it moves no money |
| 4. **Protect** | a window over 27%, while checkpoints bind (before `R`) | tighten the checkpoint cadence and shorten the depth it covers (Story 4.3's parameters), so a dominant pool has less to rewrite | the founders' key signs more often, so it is exercised more, which is LS-7's exposure; I-10 bound below |
| 5. **Record** | still over 27% after rungs 1-4 for two epochs, or **fewer than four** attributable entities | the report states **M-2 is not met** and says so on the launch page, and the founder decides what changes (the plan, the checkpoint cadence, what holders are told). Nothing in this rung touches consensus | an honest "not yet safe" (Story 4.6's stance) |

**Speed.** Rungs 1-2 take about **5 days** at 60 s (two 3,600-block windows; 10 days at 120 s), and that is deliberate: the ladder answers a slow drift in *shares*, not an attack in progress. **A pool approaching a majority during an attack is
not a share question**, and no rung here is the answer to it; before `R`, that is what a binding checkpoint is for, and after `R` it is the operator-opt-in checkpoint (§A.4) and the community (LS-2).

**I-10 (D-26) for rung 4** `[DERIVED]`: a node needs only the **latest** binding checkpoint, since a later checkpoint on the same chain supersedes an earlier one, so its storage and validation cost is one record, not a log; a
tighter cadence costs the founders' key more signatures and costs a node nothing it can keep. Story 4.3 confirms that, and states a bound on how fast the cadence may go, so
the key cannot make nodes do work without real use.

**What is deliberately absent:** any change to consensus, difficulty, coinbase or block validity. After `R` rung 4 is gone and the backstop is the operator's opt-in checkpoint (§A.4):
a chain merge-mined by a dominant pool is, after retirement, protected by the community and not by the founders. That is D-27's trade, and LS-2 is what it costs.

### B.5 Until when `[DECIDED, D-42]` (Ask First: a duration; P-5)

- **Active for the first 12 epochs** (blocks 0 to 518,399, so through the boundary at height 518,400, ~363 days; 259,199, 259,200 and ~366 days at 120 s): the launch plan of §B.2, the limit of §B.3 and the ladder of §B.4. Then **a year-one report** (the share history and Story 4.6's M-2 verdict) and the founder's decision
  on whether the plan changes. **Until he records that decision the ladder stays in force, unchanged**: the plan does not lapse for want of an answer.
- **The share report keeps running until `R`,** because the danger the plan answers is the same while checkpoints bind. It is cheap, and after `R` it is only for information (after `R` rungs 4 and 5 lose their lever, §B.4).
- Q-C2's recommendation ("run on purpose until fee income covers it", `open-questions.md`) is replaced by a date, not by a fee condition: since D-10 the reward pays miners from block 1 (8,796 AGC a block), and fees at
  the floor are 0.000775 AGC (D-33), so a fee test would never be met in year one. D-28 itself set no end date; this is the reading that is the founder's to confirm.

### B.6 If no pool joins `[DECIDED, D-42]` (P-6)

The matrix names the failure: **a chain secured by nobody**, and here also **a year-one supply mined by the founders' own hardware**, which D-28 called a premine by accident.

| option | what happens | what it costs |
|---|---|---|
| **A. Gate the launch** (recommended) | **no genesis time is announced** until the gate below is met on the **public testnet** (Story 6.1) | delay; the gate is a proxy |
| B. Launch anyway | genesis runs on the founders' and named supporters' P2Pool hashrate, **under binding checkpoints** | the chain is secured by **one key**, and the founders mine most of year one's 2.17B AGC, in the open but still most of it. **This changes what "fair launch" means, so it is not a fallback: it needs its own decision by the founder, recorded as its own D-number.** |
| C. Launch, restart at a new genesis if epoch 1 shows no outsiders | a second genesis | dominated by A: it decides the same question after the coin has a price, when a restart is a rug |

**The gate for A** `[DECIDED, D-42]` numbers (the founder's call): before any genesis time is published, **at least 5 operators, none a founder or a named supporter (the list of §B.3), have each produced at least 1% of
one 3,600-block window's blocks (36) through the merge-mining RPC on the public testnet, no non-founder operator holds more than 25% of it, and the founders' and supporters' share of that window is under 50%.**
Recorded in Story 4.6's write-up as the M-2 precondition. **It is run again in the week before genesis:** if it fails then, the genesis time moves and the launch page says why. If it is never met, there is no launch, and
the launch page says how far off it is; the delay is the founder's to end, by deciding Option B or by changing the gate, and by no one else.

⚠️ **The gate's honest weakness:** testnet coins are worth nothing and mainnet coins will be, so testnet participation is **evidence of willingness to run the stack, not of willingness to mine for AGC**. "Independent" is
soft, since a Sybil operator counts five times. The gate tells the founder the operator path works when a stranger follows it (Story 4.6's real test); **it cannot promise that anyone will show up on the day.**
That is why the launch plan states, in advance, what Option B would mean.

### B.7 Every payment is in AGC `[DECIDED]` D-8, the Story's ⛔

**A pool is paid the block reward and the fees, in AGC, by the chain, and nothing else.** No bounty, grant, subsidy, token or currency outside AGC; no pre-arranged allocation of AGC to an operator (a private deal, D-28 item 3); no
founder reward **paid by a pool or by anyone outside AGC** (`AGENTS.md` Policy; `archive/eras/monero/architecture.md` §10).
⚠️ **D-67 (2026-10-08) amended the blanket "no founder reward"** — the **Foundation** mints 3M AGC a year and the founder
directs it (D-66) — ⛔ **but that changes nothing in this section**: the Foundation is minted **by the chain, on a
published rule**, and a **private allocation to a pool operator remains refused**. The founders' own cost of running P2Pool hardware is theirs, and is not a payment to a pool. Any plan that pays a pool from anything else is an `Ask First` and, under D-8, is refused
unless the founder says otherwise on the record.

---

## Part C — Review

> **Part C is a dated record (2026-09-28, 120 s block).** Its block counts and durations are as written then; read them through §A.1's box and the re-derived figures of §A.1 to §A.7 and Part F. Story 19.20 (2026-12-06) changed only the two LS lines that quote a duration, each marked `[DERIVED]`.

### C.1 Jean's review, 2026-09-28

`[REVIEW]` ⚔️ **I have not found a way to end binding checkpoints cheaply from outside a majority of AGC's blocks. I found that the rule's price is *time*, not money, and that the party it pays is the one the checkpoints exist to stop; that the guard offered for LS-7 measures the wrong thing; that rung 3 of the ladder has no lever; that the testnet gate proves nothing about independence; and that the launch-day instamine is small. Three wordings go back to the founder: D-29's "two years" (JL-1), I-8's "cannot move money" (JL-3) and P-6's word "gate" (JL-7).**
`JL-n` are my findings; `LS-n` are the implementation pass's (§C.2), `P-n` the questions in §C.3. **I have closed none of `LS-n` and `P-n`: closing is the founder's.** Each row below is referenced from the `LS-n` and `P-n` rows it touches.
Every figure comes from a throwaway script that shares no code with `reference/` or `bench/`, kept with its output in `../an internal security record (not published) (`outputs.txt`; the slow one takes 5 minutes). They port AGC's LWMA-1 line by line (`node/base_layer/core/src/proof_of_work/lwma_diff.rs:106-193`: window 45, solve time clamped to 1 s .. 6T, `AGC_TARGET_BLOCK_TIME` 120, `AGC_DIFFICULTY_BLOCK_WINDOW` 45, `consensus_constants.rs:254-260`) and the timestamp rules (a stamp must beat the median of the last 11, `validation/helpers.rs:95-125`; and be at most the *receiving node's clock* plus 540 s, `validation/header/header_full_validator.rs:177-190`, `consensus_constants.rs:393-399`).
**Two inputs are round figures, not readings:** Monero's hashrate `hM = 4.6e9 H/s` (only ratios matter: every result below is stated in `p`, a share of Monero's hashrate, or in Monero-blocks of work) and RandomX at 5,000 H/s a core `[ASSUMED]`. I did not look up Monero's pool shares, so no row below names a real pool. `[READ]` Monero pays 0.6 XMR a 120 s block in the tail (`aggora-coin@b4dbe48`, `node/monero/src/cryptonote_config.h:56, :95`).
Statuses: **CLOSED** (settled by arithmetic) · **OPEN** (an analysis owed) · **SENDS-THE-NUMBERS-BACK** (a figure or a sentence in a decision or on this page needs the founder's eyes again) · **THE FOUNDER'S CALL** (a decision only he can make; my recommendation is stated, not applied).

| # | attack / finding | cost to the attacker vs harm done | status |
|---|---|---|---|
| **JL-1** | **LS-1: the estimator cannot be cheated on *work*, only on *time*, and time is what a majority has. The page's bound reproduces; it is the wrong comfort.** `E_k` sums each block's *target* difficulty (`accumulated_data.rs:127-131`), so `E_k ≥ H` over an epoch means `21,600·H` expected hashes were really spent. **What a timestamp liar changes is how long that takes.** The attack: stamp each block at *median of 11, plus 1* (the lowest legal, `helpers.rs:107`); the LWMA reads 1 s blocks and multiplies the target by up to 120 a window (`lwma_diff.rs:106-193`); then *hold* the target at `H` by stamping 120 s a block while real blocks take `H/h`. **Numbers `[DERIVED]`:** (a) the lie has to be nearly the whole chain. Mean target against the honest equilibrium for a liar with share `q` of blocks: **0.5: 1.11×, 0.6: 1.21×, 0.7: 1.5-1.7×, 0.75: 2.4×; at 0.78 the target reaches 100× in 236 blocks, at 1.0 in 34.** The tip-over is near **75-78% of blocks**, not "a majority" (the page says "a majority of blocks"). Two other stamp policies do no better at `q ≥ 0.5`; that is not a proof of the optimum. (b) A sole miner with share `p` of Monero ramps from the floor to `H` in **42 blocks (about two hours)** and holds it exactly (E/H = 1.000). **Twelve counted epochs then take `0.5/p` years: 9.9 y at p = 5%, 4.9 y at 10%, 2.0 y at 25%, 0.99 y at 50%.** The page's "about 10 years at s = 10%" reproduces (9.85). (c) The work is the same whoever does it: 12 × 21,600 × `H` = **129,600 Monero-blocks of work** (360 days of half of Monero's hashrate). Cheaper shapes, tried: lying only in the last blocks of each epoch buys nothing (the mean is `ΣD/21,600` wherever it is concentrated; one block of difficulty `21,600·H` costs `21,600·H/h` seconds); a rented burst for the counted epochs is the same 129,600 Monero-blocks (about 78,000 XMR of miner revenue at 0.6 XMR a block); a pool that is honest until graduation is JL-2 | **Cost: time, not money, and merge-mining makes the hashes free**, since a pool already spends them on Monero, and the pool is *paid* in AGC while it does it (year one is ~2.17B AGC, D-28). **Harm: binding checkpoints end years early, for the party that then holds the majority.** A 25%-of-Monero pool holding three quarters of AGC's blocks graduates the chain in about two years instead of 14.6. **Two wordings are off: D-29's "renting half of Monero for two years" is 12 epochs, ONE year of work** (the median needs 12 of 24, JL-9), **and the deterrent is not money.** No consensus fix found: the only real-time anchor a node has is the FTL, and it bounds stamps from above only | **SENDS-THE-NUMBERS-BACK** (D-29 "two years"; P-1's reason). Options for the founder, none decided: (i) accept, with the wording corrected; (ii) N = 48, which doubles the faker's work (24 epochs) and the earliest graduation (4 y); (iii) drop trigger (a) and rely on (b) alone, which makes the founders' key bind for 14.6 years always. None makes the fake impossible |
| **JL-2** | **LS-2: graduation hands the off switch to the party the checkpoints guard against, and there are two routes, not one.** *Honest:* total AGC hashrate ≥ 50% of Monero's in 12 of 24 epochs. The cheapest *majority at graduation* is a pool just over **25% of Monero** with everyone else just under 25%: it then holds 52% of AGC on the day binding ends. *Faked (JL-1):* a pool with ≥ ~75% of AGC's blocks and any `p` from 5% up, in `0.5/p` years. After graduation the capture is a 51% attack whose marginal cost is zero (the hashes are already spent on Monero), and the only cost is exposure | Cost of capture: **~0**. What stops it: nothing in consensus (I-2, and any identity-free diversity measure is free to fake: addresses cost nothing). §B's report cannot see a split identity (JL-5), and rung 3 needs pool-scale hashrate (JL-5). **This is the design's honest state, not a break:** it is what D-27 traded for "nobody can bind a node again" | **THE FOUNDER'S CALL** (P-8). Recommend **accept, on the record**, with three additions that cost nothing: (i) the share report runs **for ever**, not "until R": after R it is the only defence left (B.5 says it stops); (ii) the launch page says "after graduation AGC is as safe as the spread of its merge-miners, and nothing enforces the spread"; (iii) LS-1's options above if he wants the fake harder |
| **JL-3** | **LS-7: the guard offered for a coerced checkpoint raises the harm, not the cost; and the docs define a checkpoint two ways.** *Selection:* `design.md` §2.3 ("block N is canonical") and LS-7 ("bind history to an attacker's branch"): a node whose chain conflicts switches to the named branch. *Finality:* Story 4.3 (`spec-4-3-founder-checkpoints.md:24, :75`, "reject any reorg whose fork point is at or before the latest") and §A.4: a checkpoint only forbids reorging away from a chain the node already follows. **Under selection, a key that is coerced, leaked or wrong can erase history for the price of a cheap fork.** A branch stamped 6T a block makes the LWMA drop from `D_main` to the 12,000,000 floor in **152 blocks**, then holds it at 120 s a block. **A 21,600-block branch costs 3.27e12 hashes = 5.9 Monero-blocks = 0.055% of the honest epoch's work (5.96e15)**; three epochs cost 6.9; **a one-block rewrite costs 0.5** (mine the first block after the fork at `D_main`). Its stamps span 31 days, the real time since the fork, so they are legal (the FTL is one-sided). *Candidate guard, "name only a block at least one epoch below the tip":* under selection it **forces every rewrite to be ≥ 21,600 blocks** (30 days of everyone's payments) and costs the attacker the same 5.9 Monero-blocks; under finality it does nothing. **A guard that bounds the cost: work-parity.** Honour a checkpoint only if its branch carries at least `X` of the heaviest known branch's work since the fork. `X` = 50% prices the 21,600-block rewrite at **2.98e15 hashes = 5,400 Monero-blocks, 913 times more**, and needs an attacker with a third of the chain's hashrate for the whole span; `X` = 80% needs 44%. It costs a node nothing (accumulated difficulty is in every header) | Cost to the attacker today: **one Monero-block to six, plus the key.** Harm under selection: **I-8's "cannot move money" is false in effect**: pay a merchant, wait for confirmations, have the coerced key name the cheap branch, and the payment never happened. Under finality the harm moves to fresh and resyncing nodes, which take whichever branch first shows the named block: a chain split, at the same price. Not fixable for a node that sees only the cheap branch (that is an eclipse, and needs no key) | **THE FOUNDER'S CALL** (P-7) and **SENDS-THE-NUMBERS-BACK** (I-8's sentence). Recommend: **not** the "one epoch below the tip" guard; write **finality semantics** into Story 4.3 and make §2.3 and LS-7 say the same thing; add the **work-parity** guard (start at `X` = 50%); re-word I-8 to "cannot create, destroy or redirect a coin, and cannot choose a branch that carries less than `X` of the work" |
| **JL-4** | **P-1 × P-7: "checkpoints held at R keep binding what they named" makes a coerced early checkpoint permanent.** With selection semantics and no guard, the cheap fork of JL-3 signed at year 1 is still binding at year 15, because graduation retires only *later* checkpoints (§A.4). D-27's "nobody can bind a node again" is true of new ones only. Under finality it freezes the chain nodes already follow: harmless | The attacker pays once (JL-3) and the harm outlives the key, the founders and the rule | **THE FOUNDER'S CALL** (P-1's last clause). Options: a sunset per checkpoint (it binds until R or until N epochs after signing, whichever first), or JL-3's work-parity guard, which makes the permanence harmless. I would take the guard and keep the clause |
| **JL-5** | **§B.3-B.4: the numbers hold; the ladder's rung 3 has no lever.** *Numbers `[DERIVED]`:* the noise at a true 25% is 0.72% (`sqrt(.25·.75/3600)`, reproduces). A true-25% pool trips the 27% trigger in **0.28%** of windows, two in a row in 8×10⁻⁶; a pool at 27% trips it in 50% of windows and rung 2 (two in a row) in 25% of window pairs; so the effective tolerated share is **27-28%, not 25%**, and the trigger is a good one. Eyal-Sirer's thresholds check (1/3 at γ = 0, 1/4 at ½, 1/6 at ¾). *Rung 3, "dilute":* to bring a pool at 33% of blocks to 25% the founders must **add 33.3% of the current network hashrate, equal to the pool's own (1.0×)**; 1.5× at 40%, 2.0× at 50%. Year-one founders mine "from a published address" beside P2Pool: the lever exists only if they hold pool-scale hashrate. *Sybil:* four payout identities at 24% are 96% of blocks and no rung fires (the page says attribution is best-effort; this is what that means). *Founders' own address over the line:* they throttle their own hashrate, which lowers the chain's security in the year the key works hardest (rung 4), so it is a real cost and not free | To split an identity costs nothing; to dilute a pool costs as much hashrate as the pool has. Harm: the ladder reads as a remedy and is a report plus a conversation plus the key | The 25 / 27 / 33% numbers: **CLOSED**. Rung 3's claim: **SENDS-THE-NUMBERS-BACK** (P-3, P-4): say plainly that the real levers are rung 2 (a conversation) and rung 4 (the key) |
| **JL-6** | **Rung 4 ("protect") and I-8 / I-10.** More, shallower checkpoints while a pool is over 27% puts the key to work when the chain is most contested. Under selection semantics (JL-3) the exposure grows with every signing: leak, coercion or a mistake each costs 0.5-6 Monero-blocks to exploit. With finality semantics and the work-parity guard a shallow checkpoint can only confirm the heaviest known branch, and rung 4 is safe. **I-10 passes:** a node keeps one record, the latest binding checkpoint (the page's reading holds) | More signatures, more chances; cost to a node: none | **OPEN, conditional on P-7:** do not adopt rung 4 without JL-3's semantics and guard. I-10 part **CLOSED** |
| **JL-7** | **§B.6: the gate is not a gate for independence.** Its numbers are testnet blocks: at `testnet()`'s floor of 60,000 (`consensus_constants.rs:687-690`) the **1,801 or more** non-founder blocks the gate needs to push founders and supporters under 50% are **1.08e8 hashes: about 6 core-hours at 5,000 H/s `[ASSUMED]`, minutes on a rented server**, from ten identities and one person. The page says a Sybil counts five times; it is worse: it counts ten, for about a dollar of compute `[ASSUMED]`. What the gate does measure is that a stranger *could* follow the operator path (Story 4.6's real test). *Option B's cost:* stated fully except one line: **under B the founders and their supporters hold ≥ 75% of blocks for the year, which is JL-1's condition, so the retirement rule is exactly as strong as their restraint** | To pass: ~$1 of compute. Harm: a launch decision that looks evidence-based and rests on nothing the founders cannot fake | **SENDS-THE-NUMBERS-BACK** (P-6's word "gate"). **THE FOUNDER'S CALL:** call it a *readiness* test, not an independence test; ask for *named* operators with public keys announced beforehand (still Sybil-able, but socially costed); and say aloud what B.6 already says in its last line: **the delay is the founder's judgement, and the gate is only what he decides to look at** |
| **JL-8** | **LS-9 / P-9: the instamine is small, and B_g is worth its price for a different reason than the page gives.** *Pre-release head start:* stamps are capped at the receiver's clock + 540 s (`header_full_validator.rs:177-190`), and a block needs a stamp above the median of 11. The rule maximum, stamping median + 1 from genesis, would let **3,234 blocks** be accepted at genesis time, **but it is infeasible**: the LWMA reads 1 s blocks and the target reaches `u64::MAX` within ~10 blocks; 3,234 such blocks are about **6e22 hashes**. The feasible pre-mine keeps the recorded pace at 120 s a block, so **540 s admits 4 blocks**. *Launch flood:* at the mainnet floor of 12,000,000 (`consensus_constants.rs:743`), at a launch hashrate of 0.5%, 5%, 22% or 100% of Monero, **1, 4, 2 or 12 blocks are mined below half of the equilibrium difficulty** before the LWMA catches up; by block 100 it is within 1.3× of equilibrium in every case. **Total: at most ~16 blocks = 140,736 AGC = 0.006% of year one.** *The large variant is a backdated genesis*: a genesis stamped in the past lets its holder mine an honest-looking private chain from that stamp to the announcement, without bound, and nodes cannot see it (a stamp in the past is always valid). B_g is what makes a backdated genesis provable | Cost to follow the published procedure from `T_h`: none; gain: ≤ 16 blocks. The backdated genesis is a founder-side attack; it is closed by publishing B_g, since any auditor can check the genesis stamp against that Monero block's | **CLOSED** for the instamine's size. **THE FOUNDER'S CALL** (P-9): I recommend **embed B_g** (it is free, and it is the only defence against the backdated genesis), **accept the ≤ 16 blocks**, and add to the genesis sanity check (Stories 2.1/2.2) that the genesis stamp is not before B_g's; the check that it is *after the announcement* is a human step in the reproducible build (Story 7.4), because a node cannot read Monero |
| **JL-9** | **P-1's median: the page is right.** Exhaustive over all 2^24 above/below-`H` patterns of a 24-epoch window: **"the 13th smallest ≥ H" ⟺ "at least 12 epochs are ≥ H"**, so graduating needs 12 of 24 and blocking it needs 13 below (D-29's "13 of 24" is the upper median, as §A.1 says); the lower median would swap the two. A blocker may let at most **11 of any 24 consecutive epochs (45.8%)** reach `H`, for ever. The rule fires only at epoch boundaries, so **518,400** is the earliest height (24 × 21,600) ✓. *The quantile is a trade:* the faker needs `25 - k` epochs, the blocker `k` (JL-1's "one year" is `k` = 13). *LS-4, numerically:* mainnet `min_difficulty` is 12,000,000 (`consensus_constants.rs:743`) against `H` ≈ 2.8e11 at the assumed `hM`: `10 × min` is over three orders below it. `localnet` pins `min = max` (`:633-634`), where trigger (a) cannot fire, by design | none: arithmetic | **CLOSED** (P-1's median clause and LS-5: The founder confirms the wording). LS-4: **CLOSED** numerically |
| **JL-10** | **The rest of §C.2, without a finding of my own.** *LS-3:* the founders choose `T_h` (one Monero block), and Monero's difficulty moves day to day, so the choice is worth some percent of `H`; I did not model it `[UNVERIFIED]`, and the procedure is public and recomputable, which is the defence. *LS-6:* a checkpoint set that differs between nodes is JL-3's split, seen from the side of the operator. *LS-8:* out of my remit and needs the real merge-mining RPC (Story 4.6). *Not reviewed:* Part D | | LS-3, LS-6: **OPEN** (as stated); LS-8: **OPEN, Story 4.6** |

**Verdict.** **No cheap way to end binding checkpoints from outside a large majority of AGC's blocks; no way in on the median; the instamine is small.** What matters is that **the retirement rule prices *time* and not money, and the party it protects against pays neither**: a pool that holds most of AGC's blocks graduates the chain in `0.5/p` years and then holds it (JL-1, JL-2); and **a binding checkpoint, under the selection semantics the docs half-state, lets one key plus a five-Monero-block fork unspend any payment** (JL-3, JL-4). **Three things go back to the founder in words:** D-29's "two years" is one year of work (JL-1); I-8's "cannot move money" is not true as written unless checkpoints are finality-only and guarded (JL-3); the §B.6 "gate" measures readiness, not independence (JL-7). **Decisions that are his:** P-7 (I recommend finality semantics + work-parity, not the epoch-below-the-tip guard), P-8 (accept on the record; keep the share report for ever), P-1's last clause (JL-4), P-9 (embed B_g, accept ≤ 16 blocks), P-6's wording. **Owed by others:** Story 4.3 must state one checkpoint semantics; Story 4.4 must test against it; §B.5's "until R" for the share report (JL-2).
**Assumptions my clearances rest on, so they can be re-opened when one moves:** (1) `hM` and RandomX's rate are round figures; (2) the LWMA and timestamp rules are as ported today (window 45, floor 12,000,000, FTL 540, median of 11): a change to any of them moves JL-1 and JL-8; (3) "binding" means a node rejects a branch that lacks the named block, whatever its work, as in §2.3 (JL-3); (4) I searched three stamp policies, not all; (5) no real pool's share is used. **Not certified: I have not found a way in, and that is not the same as safe.**

**Resolved by D-42 (2026-09-28):** JL-1 to JL-10 are answered by the rulings in the D-42 section above (P-7 replaced, P-4 to P-6 amended, D-29's wording corrected). Nothing of Jean's is left open except LS-8, which is Story 4.6's.

### C.2 The implementation pass's own attack (not Jean's)

Written as Story 1.7's pass was: an attack by the author, so that Jean starts from findings and not from a blank page. **Every status below is `open`**: none is closed or accepted, because closing is the founder's, after Jean.

| # | finding | attack, and what stops or bounds it `[DERIVED]` | status |
|---|---|---|---|
| **LS-1** | `E_k` is a *proxy* for hashrate: target difficulty comes from the LWMA, which reads header timestamps (miner-set, within `future_time_limit` = 540 s when written, 240 s since Story 17.15 (D-833), and the median-of-11 rule, `node/base_layer/transaction_components/src/consensus/consensus_constants.rs:643-647`; D-21 §6 already flags this) | A party that stamps most of a window's blocks low makes blocks look fast, so the LWMA raises difficulty above the true equilibrium. **What bounds it:** it needs the median of 11 to be low, so **a majority of blocks**; and the epoch is a *block count*, so inflating `E_k` by a factor `f` stretches the epoch's wall-clock time by about `f`. To fake `H` with a share `s` of `H`'s hashrate needs `f = 1/s`: at `s = 10%`, blocks take ~10x longer and 12 epochs take **~10 years**. The remaining slack is the FTL and MTP window at an epoch's ends: ~540 s of 732 h, about 0.02% (240 s of 726.8 h, about 0.009%, at the 60 s block and the 240 s limit in force; `[DERIVED]` 2026-12-06) | open; Jean to confirm the bound · **Jean: JL-1** · **D-42: ACCEPTED (N stays 24; D-29's wording corrected; the fake is made visible)** |
| **LS-2** | **Graduation measures the *total* hashrate on AGC, not its spread.** The predicate cannot tell "50% of Monero spread over hundreds of miners" from "one pool that holds it". A large Monero pool that merge-mines AGC honestly for a year, at ~zero extra cost, can graduate the chain and then hold a majority | The consensus cannot see pools (I-2), so **no consensus fix exists**. What answers it is Part B (the per-pool watch, the ladder) and D-27's advisory checkpoints, which nodes can enforce by opt-in. The exposure is exactly M-1's, and it does not go away at graduation: it loses its *binding* backstop. **This is the finding most worth the founder's time.** | open; **the founder's call** · **Jean: JL-2** · **D-42: ACCEPTED on the record (P-8)** |
| **LS-3** | `H` is measured by the founders once, so a low `H` graduates early | §A.3: `B_g`, `D_M` and `H` published before any AGC block, recomputable with any monerod; a one-line reproducible-build release | open; procedure is `[DECIDED, D-42]` · **Jean: JL-10** · **D-42: CLOSED (a public, recomputable procedure; P-2)** |
| **LS-4** | A difficulty floor at or above `H` graduates the chain at epoch 24 by parameter | §A.3 item 4: genesis sanity asserts `min_difficulty < H` | open; Story 2.1/2.2's genesis sanity checks · **Jean: JL-9** · **D-42: CLOSED (numerically, JL-9)** |
| **LS-5** | Two readings of "median of 24" differ by one index | §A.1: the upper median is what D-29's "13 of 24" means | open; **the founder confirms (P-1)** · **Jean: JL-9** · **D-42: CLOSED (upper median confirmed, P-1)** |
| **LS-6** | Checkpoints are out-of-band, so two nodes can hold different sets, and a checkpoint arriving around `R` can be honoured by one node and not by another | `R` is identical on every node; a checkpoint's *force* depends on when it arrived. A checkpoint can only choose between branches (I-8), so the exposure is a divergent choice, not a divergent ledger. **Candidate rule:** a checkpoint binds only if it names a height below `R` and was accepted while the node's tip was below `R`; the founders publish none in the epoch before `R` becomes foreseeable (for (b), it is a known height) | open; Story 4.3/4.4 · **Jean: JL-3, JL-10** · **D-42: CLOSED by P-7's semantics; Stories 4.3 and 4.4 test it** |
| **LS-7** | **D-27 item 5, still open:** a *coerced* binding checkpoint in the early years | A coerced key can bind history to an attacker's branch for up to 14.6 years (14.55 years by block count at 60 s, `[DERIVED]` 2026-12-06). `[DECIDED, D-42]` guard, not decided: a binding checkpoint may only name a block **at least `d` blocks below the tip** (for example one epoch), so a coerced key can fix only history that is already old | open; the founder, Jean · **Jean: JL-3, JL-4** · **D-42: CLOSED by P-7 (finality semantics and a 50% work-parity guard)** |
| **LS-8** | The P2Pool document does not state how a merge-mined chain's reward is split among P2Pool's miners | §B.2: Story 4.6 must establish it before "no dominant pool" is claimed | ~~open; Story 4.6~~ **CLOSED by Story 19.16 (2026-12-11): P2Pool does not split it; the AGC node's operator is paid (§B.2, `testnet/results/story-19-16/reward-split.md`)** · **Jean: JL-10** · ~~**D-42: OPEN, Story 4.6 (needs the real RPC)**~~ answered from the pinned source by Story 19.16 |
| **LS-9** | **Launch-day instamine:** the first blocks are cheap and the reward is 8,796 AGC. archive/eras/monero §10.5 (G9) embeds a public value that postdates the announcement; D-28 does not restate it | Whoever can mine a hidden chain before the announcement is understood takes the first blocks. **`[OPEN]`, not assumed.** Read archive/eras/monero §10.5 as what the Monero era did (a change of base clears no gate) and re-ask it; reusing `B_g` would cost nothing | open; the founder · **Jean: JL-8** · **D-42: CLOSED (P-9: embed B_g, accept about 16 blocks)** |

### C.3 What the founder must answer (the same list as [D-40](../decisions/decision-record.md), items 4-6)

**All of it is decided by D-42 (2026-09-28).** The right-hand column is what was recommended; the D-42 mark on each row is the ruling.

| | question | recommended |
|---|---|---|
| **P-1** | the per-epoch estimator, which median of 24, and where the rule bites | mean target difficulty per block; the upper median (the 13th smallest); binding checkpoints apply to a block at height `h` iff `h < R`; checkpoints held at `R` keep binding what they named, later ones only warn (§A.1, §A.2, §A.4) · **Jean: JL-9, JL-1, JL-4** · **D-42: ACCEPTED (its last clause holds because of P-7)** |
| **P-2** | how `H` is frozen | `floor(D_M / 4)` (Story 1.25; `/ 2` at 120 s) at a Monero block 10 deep at a published time an hour before genesis, published first, one-line reproducible release, `H` in the network identity, `10 x min_difficulty <= H` asserted (§A.3) · **Jean: JL-9, JL-10** · **D-42: ACCEPTED (+ vk hash and maturity in the network identity, Story 7.4)** |
| **P-3** | the per-pool limit | 25% per attributable entity (the founders' address included), in non-overlapping 3,600-block windows, acted on above 27%; a watch line only (§B.3) · **Jean: JL-5** · **D-42: ACCEPTED as a watch line (27-28% tolerance; a split identity evades it)** |
| **P-4** | the remedy when a pool exceeds it | the five-rung public ladder, applied by the launch operator, the founder deciding rungs 2 and 5; it is not an answer to an attack in progress (§B.4) · **Jean: JL-5, JL-6** · **D-42: AMENDED (rung 3 needs founder hashrate at least the pool's; rung 4 waits for P-7's guard)** |
| **P-5** | how long the plan is active | the first 12 epochs, then a year-one report; the ladder stays in force until the founder records otherwise; the share report runs until `R` (§B.5) · **Jean: JL-2** · **D-42: ACCEPTED, AMENDED (the share report runs for ever)** |
| **P-6** | if no pool joins | gate the launch on the public-testnet condition (5 operators, 1% of a window each, none over 25%, founders and supporters under 50%), re-run the week before genesis; launching anyway needs its own decision (§B.6) · **Jean: JL-7** · **D-42: AMENDED (a readiness gate, plus three named external operators; the go/no-go is the founder's)** |
| **P-7** | D-27 item 5: a guard against a coerced binding checkpoint | candidate only: bind only blocks at least one epoch below the tip (LS-7) · **Jean: JL-3, JL-6** · **D-42: REPLACED (finality semantics + a 50% work-parity guard; not 'one epoch below the tip')** |
| **P-8** | **LS-2:** graduation measures total hashrate, not who holds it | **accept it as D-27's trade, on the record**, with Part B's watch and the operator-opt-in checkpoints as the only answers; or reopen D-27. No consensus fix exists (I-2) · **Jean: JL-2, JL-1** · **D-42: ACCEPTED on the record, plus the launch-page sentence** |
| **P-9** | **LS-9:** launch-day instamine; the Monero-era defence (archive/eras/monero §10.5, G9) is not restated in D-28 | embed `B_g`'s hash (§A.3 item 5) in the genesis block, at no cost, so nobody can mine on the genesis block before that Monero block exists; or accept the exposure · **Jean: JL-8** · **D-42: ACCEPTED (embed B_g's hash; about 16 blocks residual)** |

---

## Part E — Difficulty laboratory findings DR-2, DR-9, DR-10 (Story 17.9, 2026-11-21) `[CANDIDATE]` `[SIMULATION]`

Measured with `bench/difficulty_lab/` (the node's real `LinearWeightedMovingAverage`, not a port; results and method in its `RESULTS.md`). Constants in force, read from the node and not set here: block target 60 s (`mechanisms.md` §2, D-805), window 90, future-time limit **240 s** (Story 17.15, D-833; it was 540 s when this part was first written, and the DR-2 and DR-9 figures below were re-measured at 240 s on 2026-11-27), median of 11, floor `min_difficulty` 600,000 (D-816), solve-time cap 360 s (`LWMA_MAX_BLOCK_TIME_RATIO` 6 in `lwma_diff.rs`), same-algorithm backoff off. No rule changes here (D-827 R6, R15). ⭐ **Since Story 19.3 (2026-12-10, D-857 (a)) the node also caps each block's target at 1.010 times the target recorded for its parent** (`AGC_DIFFICULTY_RISE_CAP_PERMILLE`); figures below measured before it say so where the cap moves them.

**R15, rewritten to the answers of Story 19.2's sitting (D-905, 2026-12-07) `[CANDIDATE]` `[SIMULATION]`.**

- **DR-10 at pool scale, a pool that leaves: ACCEPTED in writing on the rise cap's terms since Story 19.3 (D-855 item 4, option (a), which accepts it only with the 1.010 cap; D-857 (a) had Story 19.3 build that cap; D-911).** History: NOT ACCEPTED (D-908, 2026-12-08), pending a round of named rules; Stories 19.2b to 19.2f measured them (19.2b's five candidates all failed their lines) and the room chose the cap alone (D-857). Before that: OPEN FOR THE FOUNDER (D-905, the room split two to two). Settled pool (DR-10): after a 100x drop the first block takes about 100 minutes, ten blocks 11.7 h, and blocks are back under 2 minutes after 34.7 h; after 1,000x, 16.7 h, 116.8 h and 14.6 days. A pool that stayed 90 or 180 blocks ([`RESULTS.md`](../../bench/difficulty_lab/RESULTS.md) S1, 100 kH/s base assumed): at 1,000x the first block takes 10.2 h or 15.4 h, back after 59 h or 295 h; at **10,000x, 4.2 or 6.4 days, back after 24.6 or 121 days**. No rule that reads only past blocks can shorten the first block. (History, before Story 19.2b: "No candidate rule has been modelled" and "Story 19.2b measures candidates and brings the question back before the freeze"; both are done.) **Story 19.3 (2026-12-10, D-855 item 4 option (a) on the cap's terms, D-857):** the 1.010 per-block rise cap is now the node's rule, and it changes nothing here in plain words: **the first block after a long stay still depends on the leaving miner's own stamp, about 16.7 h at 1,000 times**; after a long stay under the cap the wait can exceed 24 h: the first published stay whose **mean** wait passes 24 h is **740 blocks** at shares 0.95 and 0.99 (770 at 0.90; Story 19.2e, `RESULTS.md`, "The cells stop at 600 published blocks"), and the first that fails Story 19.2f's **tail bar** (the 95th percentile of the wait) is **621 blocks** (660 at 0.90; `RESULTS.md` F8x), which is the "about 600" of D-855; the remedy is hashpower, the cap (which bounds how high a stay can push the target) or a hard fork. No rule that reads only past blocks shortens the first block.
- **A majority that stamps median + 1 (DW-1912, D-908, D-857): the 1.010 rise cap is BUILT (Story 19.3, 2026-12-10); DW-1912 stays OPEN, a freeze blocker, bounded by the length of a stay.** Under the rule before Story 19.3 stamps needed only beat the median of 11, so a pool holding 6 of 11 stamps stopped them advancing and the difficulty climbed about 1.3 to 1.67 per block: a 99 % pool over 90 blocks left a next block of 6,175 h; from about 120 blocks the difficulty reached `u64::MAX` and the chain was dead until a hard fork. Since Story 19.3 every node caps each block's target at `max(floor(p x 1,010 / 1,000), p + 1)` over the target recorded for its parent (`AGC_DIFFICULTY_RISE_CAP_PERMILLE`, register row and argument A31), so the same stay climbs at most 1.010 a block: **the first published stay found with a wait over 24 h is 740 blocks** (a withheld branch released early waits up to 25.3 h over 20 seeds), and **the chain saturates at `u64::MAX` after 2,890 blocks of stay** from a settled 6,000,000 (3,122 from the 600,000 floor); D-855's "about 2,600 at any cap" is corrected (it depends on the cap). A stay long enough still stalls the chain: **a founder checkpoint cannot restart a stalled chain** (it pins, it does not re-point or lower a target). What closes DW-1912 is owed (D-857 (d)): the ten-node two-stamp reorg leg on Story 19.13b's profile (Story 19.17b of epics.md), beside the in-process legs Story 19.3 ran (a later-joining header-sync node, a pruned node, a restart, two nodes fed different stamps, reorgs to 1,440 deep). ⚠️ The header-sync leg drives `TargetDifficulties` (`chain_storage/target_difficulties.rs`), which no live path calls today; a live joining node reads `AgcChainState::target_for`, which the other legs exercise, so that leg shows the type agrees, not that a live sync path does. `[SIMULATION]` for every stay figure (`bench/difficulty_lab/RESULTS.md`, Story 19.2e and 19.2f).
- **DW-1305, stamp-lying minorities against D-833's 2 % bar: ACCEPTED (D-857 (b), 2026-12-08; written here by Story 19.3).** The slowest mean block under the 1.010 cap is **62.6 s against the 61.2 s bar** (62.64 s; today's rule 64.22 s). The cap does not bound it; ASERT would (ASERT 1 h and 4 h held it at 60.0 s), and ASERT is not built (D-857 (e) names ASERT 4 h plus the cap as a successor candidate, on conditions). `[SIMULATION]`.
- **The accepted residuals of the cap alone (D-857 (c)), written down.** Measured against today's rule the cap alone is red on lines 4 (back-dating), 5 (nothing worse) and 12 (the launch anchor), and on fake lateness, long stays, early release and lying stamps. **A launch miner gets about 643 blocks in the first hour** (about 2.8 M AGC at about 4,398 AGC a block, against 60 blocks and about 0.26 M AGC on schedule `[ARITHMETIC]`; the cap lets the target climb from the floor at most 1.010 a block, so a prepared miner runs far faster than schedule until the target catches up; see the ramp below). **Hopping beyond 20 hops is unbounded**: a lead of 4,435 blocks at 100 hops, and growing. What the cap does NOT do: it does not close DW-1912, it does not bound DW-1305, and it makes a launch faster than schedule for a prepared miner. `[CANDIDATE]` `[SIMULATION]`; nothing clears I-9.
- **Back-dating after a gap: ACCEPTED, no window rule.** A returning miner stronger than the difficulty stands for gains `G / T - 1` blocks over true stamps (S3): 59 after 1 hour, 1,439 after 1 day, 10,079 (44.33 M AGC) after 1 week. Issuance brought forward to one miner, not above the curve. Does not cover the launch gap (below); honest competitors were not simulated.
- **RandomX key churn: ACCEPTED as a bend of I-10, no consensus bound** (`design.md` §9). Two conditions, Story 19.4c: the reorg delay and the key cycle are measured and fixed in node policy, or the question returns to the room. Story 19.4c (2026-12-07): the delay is bounded except a stranger's first build and the other cases under "What is not bounded" in `../testnet/results/story-19-4c/RESULTS.md`; the cycle is measured and unchanged; the refund adds costs that are for the room (`design.md` §9).
- **Monero's version number: BUILT (Story 19.2c, 2026-12-10) `[CANDIDATE]`:** no header is refused for a number nobody has confirmed. The number is a field of the consensus entry (`randomx_v2_first_major_version`), empty at genesis on every network; a version-17 header with v1 work is accepted and one without it fails as bad work. What still depends on a release: a Monero fork that changes the proof of work or the formats still stops merge mining until AGC ships a release (a header mined under a changed proof of work fails as bad work and its sender is banned, D-905; `docs/design.md` M-3) (which sets the number from Monero's released fork code and carries the verifier), which is the first bullet at its largest.

**Zero-gap launch row, for the founder's B1.** ⚠️ **Every figure in this paragraph was measured BEFORE Story 19.3's rise cap and is not re-measured under it; the capped figures in this Part supersede them: about 643 blocks in a prepared miner's first hour (D-857 (c)) and the 10.23 s mean of an honest launch's first 100 blocks.** A prepared miner of 10 MH/s that back-dates stamps from the genesis timestamp with NO gap takes about **100 blocks (0.44 M AGC) in the first hour against 60 honest (0.26 M AGC): about 0.18 M AGC extra** (DR-2, at the 240 s limit; at the old 540 s limit it was 123 blocks and 0.28 M extra, against the assessor's 127 blocks). Longer gaps give more: 1,603 blocks in the first real hour at a 1-day gap, 90,815 blocks at the floor at 63 days (about 91,420 blocks to catch up). Cause: the limit lets stamps run 4 intervals ahead and the floor is 0.06 s of work at that hashrate.

**The remaining start-up ramp, for the founder's record (Story 17.25, D-828) `[CANDIDATE]` `[SIMULATION]`.** ⚠️ **The 0.18 M, 0.28 M, 0.56 M and per-hashrate extras below are pre-Story-19.3 figures (no rise cap), superseded by the capped launch figure of D-857 (c): about 643 blocks in a prepared miner's first hour.** Even with the genesis stamped exactly at the launch instant `T_L`, **a prepared miner takes about 0.18 M AGC more than schedule in the first hour** at a zero gap: 100 blocks (0.44 M AGC) against 60 honest (0.26 M) at 10 MH/s in the lab ([`bench/difficulty_lab/RESULTS.md`](../../bench/difficulty_lab/RESULTS.md), L1; 0.28 M at the old 540 s limit), and, **at 540 s**, Jean's `d_launch.py` (an internal security record (not published)) gives the prepared miner 127 blocks in 1.05 h, 0.56 M AGC, against 0.28 M AGC on schedule over that same 1.05 h (its window is a little longer than the lab's hour, so the totals differ). **The 0.18 M is the 10 MH/s figure at 240 s.** At 540 s the same script's gap-0 rows gave an extra of about 0.18 M at 100 kH/s, 0.24 M at 1 MH/s, 0.28 M at 10 MH/s and 0.31 M at 100 MH/s, so the 10 MH/s figure is not a ceiling; **the other hashrates have not been re-run at 240 s** (the script holds 540 and is a dated repro). An honest launch at 100 kH/s from `T_L` does not stall: **its first 100 blocks average 10.23 s** and none takes longer than 60 s (exact solves, true stamps, the node's real difficulty function with MainNet constants; `story_17_25.rs` `a_launch_at_100_khs_from_t_l_does_not_stall`, re-pinned by Story 19.3's run on 2026-12-10). It was 57.11 s before Story 19.3: under the 1.010 rise cap the target climbs from the floor of 600,000 at most 1.010 a block, about 231 blocks to the 6,000,000 equilibrium of 100 kH/s, so the first 100 blocks arrive FAST: **an honest 100 kH/s launch runs about 6 times faster than schedule (a mean of 10.23 s against 60 s over its first 100 blocks) for about 231 blocks, and this is part of D-857 (c)'s accepted launch residual**. That is one hashrate with no solve-time variance: it says nothing about random solve times, a hashrate below 100 kH/s or hashrate leaving during the ramp.

**What bounds it after Story 17.25.** (1) Block 1 must be stamped after the genesis stamp. (2) A node refuses a stamp more than the future-time limit ahead of its clock: **240 s** on MainNet and TestNet since Story 17.15 (D-833); it was 540 s. Together they refuse **every** block while the clock is before `T_L + 1 − 240 s`; both rules are older than the story, which only tests them at the launch instant. **From that moment, about 4 minutes before `T_L`, a block 1 is acceptable**, so the rules do not give "nothing is mined before `T_L`". ⚠️ **They bound when an honest node ACCEPTS a block, not when its work is done:** neither reads when a block was computed, so whoever holds the final genesis early could compute blocks stamped after `T_L` in advance and send each once the limit lets it in. These two rules do not limit that; when the genesis becomes knowable does (the not-before anchor, Part B), and this story did not model it. Both simulations above start the miner at `T_L`; **what an earlier start gains is not established by any committed run** (open for Jean's read). (3) `genesis/build.sh` step 5b: **if** the not-before text carries a `NOT-BEFORE:` line, the build fails unless the genesis stamp is within 3,600 s of it. ⚠️ **No MainNet or TestNet text carries one today, so the check is off, and the founder's answer to B1 (D-827 part B item 1) decides whether it is switched on for them** (the launch step adds the line). ⚠️ **What the check does not do:** it compares two values written into the genesis and reads no clock, so it cannot see when the chain really starts; and its hour is allowed on either side, so a stamp one hour before the real launch passes it and is the lab's **1-hour row: 223 blocks in the first hour, 0.72 M AGC extra**, not 0.18 M (both pre-Story-19.3 figures, not re-measured under the cap; superseded by D-857 (c)'s 643 blocks in the first hour). The 0.18 M holds only if the stamp **is** the instant mining starts for everyone. No launch-difficulty rule is added.

**Launch procedure: block 1's stamp (D-857 (d), D-911 Q2; written by Story 19.3, 2026-12-10) `[CANDIDATE]`.** No new validity rule: block 1 already cannot be stamped at or before the genesis stamp nor more than 240 s past a node's clock (the two bounds above), so what the procedure fixes is the genesis stamp `T_L`, not the miner. **Who stamps block 1:** whoever mines it first, honest or not; the procedure makes any stamp far from `T_L` visible and recoverable. **The steps:** (i) the launch instant `T_L` is published weeks ahead, the genesis stamp equals `T_L` to the second, and **`T_L` is the real start of mining** (a MUST of [AIP-0001](../../proposals/aip-0001.md), D-930): if the start slips, the genesis is stamped again, because every hour between the stamp and the start is a gap the first miners can stamp into and mine fast; (ii) the final genesis `G` and the binaries are published at `T_L`, not before (so no one can compute blocks of the final chain in advance); (iii) `genesis/build.sh` step 5b's `NOT-BEFORE:` line is the means for MainNet and TestNet, with its tolerance tightened from 3,600 s to 60 s or less, ⛔ **but switching it on stays the founder's question B1 (D-827 part B item 1); this procedure chooses nothing there**; (iv) the miner software stamps `max(now, median + 1)` and never back-dates (a default, not consensus). **The check:** (v) the launch report publishes `T_L`, block 1's stamp and the Monero block the genesis follows, and a launch whose block 1 sits more than 240 s plus a solve time from `T_L` is re-done while nothing of value exists. A rule binding block 1 to a window of `T_L` would be a validity rule needing its own ruling, and risks a launch stall; the room recommended against it (D-911). Under Story 19.3's rise cap a prepared miner still runs fast from the floor (about 643 blocks in the first hour, D-857 (c)): the procedure bounds when the chain starts, not how fast the first blocks come.

**DR-9, fixed at a 10 % share by Story 17.15 (D-833).** ⚠️ **The figures in this paragraph (61.14 s at 10 % and the rest) are pre-Story-19.3, measured without the rise cap and not re-measured under it; under the cap the stamp-lying figure of record is DW-1305's 62.6 s (accepted, above).** At the old 540 s limit, which exceeded the 360 s solve-time cap, the mean block time was 63.02 s at 1 % of blocks stamped at the limit, **74.17 s at 10 %** (the assessor: 74.1 s) and 74.94 s at 20 %. At 240 s it is 60.67 s at 1 %, **61.14 s at 10 %** (five seeds 61.14 to 61.18 s; the bar is 61.2 s), 61.28 s at 15 % and 61.34 s at 20 %. ⚠️ **The margin at 10 % is 0.02 to 0.06 s, and shares of 15 % and 20 % are above 2 %**; the bar is ruled at 10 % only. At 300 s the 10 % figure was 62.04 s and failed (DW-1230). The lab's threshold test is no longer `#[ignore]`d. `[SIMULATION]`

---

## Part D — What the consumers must do

**Nothing below hard-codes a value that D-42 did not decide.** Story 4.4 and 4.6 build from D-27, D-28 and D-29; each value of P-1 to P-9 is a named constant in one place, so an answer changes one line.

**Story 4.4 (implements Part A).**
- Implement exactly §A.1, with `H` as a `u64` genesis constant and `T` as a `u128` constant. `already_generated` is the crate's own counter (`reference/phase1-math`, `block_reward`), never re-implemented.
- Tests that follow from this page: the 13th-smallest reading (12 of 24 at or above `H` graduates; 11 does not); nothing before height 1,036,800 (518,400 at 120 s); a below-`H` epoch after the trigger does not un-retire; **a reorg across `R` recomputes `R` on the new branch**;
  (b) fires at exactly block 7,650,100 (3,825,050 at 120 s) and agrees with `already_generated` (`reference/phase1-math/tests/emission.rs` already pins the height); `10 x min_difficulty <= H` and `initial_difficulty < H` at genesis; the height `R` itself, `R - 1` and `R + 1`
  (binding checkpoints at `R - 1`, none at `R`); two nodes given the same headers report the same `R`; a post-`R` reorg below a held checkpoint is rejected, and a post-`R` checkpoint that contradicts the chain only warns.
- **A calibration on the public testnet:** a measured hashrate gives `E_k` within a few percent of `hashrate x 60 s` (plus the ~0.95% epoch overrun at 60 s; `hashrate x 120 s` and D-21's ~1.7% at 120 s), so §A.2's unit claim is measured and not only read from source.
- After `R`: checkpoints are advisory (warn, keep most-work, enforce on operator opt-in). The Story 4.4 matrix row reading "new checkpoints ignored" means **no longer binding by default**.

**Story 4.6 (executes Part B).**
- `testnet/scripts/pool_share_report.sh` (built by Story 19.20, 2026-12-06, with its fixture test `pool_share_report_test.sh`; it reads a CSV of `height,entity[,group]`, and turning a node's coinbase tags into that CSV is Story 4.6's) reports every attributable entity's share over each non-overlapping 3,600-block window, flags readings over 25%, marks readings over 27% as ladder triggers, shows the unattributed share, and reports P2Pool's aggregate and the founders-plus-supporters figure separately. It is an operational assertion, not a consensus rule.
- Establishes LS-8 (the reward split) before claiming the plan works, and records the M-2 verdict, including a "no". ⭐ **LS-8 was established by Story 19.16** (2026-12-11, `testnet/results/story-19-16/reward-split.md`); the M-2 verdict stays this story's.
- Any outreach to a named pool is an `Ask First` for the founder.

**Story 4.3.** Its cadence and depth are the levers of rung 4 (§B.4) and the place for LS-6 and LS-7.

**Story 19.21 (2026-12-11).** A change in Monero or P2Pool is a procedure with roles, a lead time and a release check: [`monero-p2pool-change-procedure.md`](../operations/monero-p2pool-change-procedure.md). `[CANDIDATE]`; **its role slots are open until the founder names the holders** (`python3 testnet/scripts/monero_release_check.py slots --require-names` exits 1 while any is open).

---

## Part F — The cost of attacking AGC by merge mining (Story 19.20, D-834, 2026-12-06) `[CANDIDATE]` `[SIMULATION]` `[DERIVED]`

Computed by `bench/difficulty_lab/` (`src/attack_cost.rs`; tables, inputs and method in its `RESULTS.md`, "Story 19.20"; re-run: `cargo +1.95.0 run --release --no-default-features --bin attack_cost`).
The block target (60 s), the epoch (43,200) and the rewind cap (1,440) are those of `mechanisms.md` §2, and the floor (600,000, `AGC_MIN_DIFFICULTY_MAINNET`, D-816 item 2) is the node's constant; the model reads them from the node and the reference model, not retyped. **Inputs:** Monero's difficulty is read from a real header (block
3,822,000, 674,683,564,831, 2026-12-06, 5.62 GH/s at 120 s); the XMR price (150 USD) and the rental multiple (1.0: the opportunity-cost price, neither a floor nor a ceiling) are **ASSUMED**; pool shares and participation are columns; gamma is **ASSUMED** (0, 0.5, 1).

**F.1 The selfish miner (two branches).** The simulation reproduces Eyal and Sirer's closed form to within 0.008 at nine points. The threshold is `a > (1 - g) / (3 - 2g)` (DW-933): exactly 1/3 at gamma 0, 1/4 at gamma 0.5, zero at gamma 1. So at gamma 0 a pool's share of blocks is below its hashrate share at 25 % (0.195) and at 33 % (0.327 against 0.33, the break-even), and above it at 40 % (0.484); at gamma 0.5 it breaks even at 25 % (0.250) and beats it at 33 % (0.379) and 40 % (0.526); at gamma 1 it beats it at every size (25 %: 0.305). The **stale rate depends on the pool's size alone: 18.0 % at 25 %, 23.3 % at 33 %, 29.6 % at 40 %** of the blocks found. The cost of starting is the first window's shortfall while the LWMA retargets: a 25 % pool at gamma 0 earns 1.01 M AGC a day instead of 1.58 M. The "after retarget" figures (1.23 M for that pool: a loss of 0.35 M a day; at gamma 1, a gain of 0.35 M) are **`share x 1,440 x 4,398 AGC`, an assumed end state, not simulated**: difficulty is held fixed in the two-branch runs, and there is no LWMA, no timestamp play on the private branch and no propagation delay in them (so DW-1068 is narrowed only; the one-chain S9 of Part E and RESULTS.md has the LWMA). **Merge-mining caveat:** a pool cannot withhold an AGC block that also solves a Monero block without forfeiting that Monero reward (the same hash is both), so the model's costless withholding is an upper bound on what a merge-mining pool can do. **So the 25 % line of §B.3 holds only if gamma stays at or below 0.5: P2Pool's gamma is not measured, and a well-connected pool profits below 25 %.** DW-933 and DW-1068 are narrowed, and stay open until gamma is measured on a real pool.

**F.2 A pool against total Monero hashrate.** A pool's marginal hashes for AGC are zero (the same hash solves both chains), so an attack costs the AGC it forgoes (F.1), not hashes. What decides who holds AGC is
participation: a pool can hold at most the participating share of Monero, and with 1 % of Monero's hashrate merge-mining, a pool with 0.51 % of Monero's is a majority of AGC; with 10 %, a 5.1 % pool; with 50 %, a 25.5 % pool.

**F.3 Rewriting history, and a split past the rewind cap.** `n` is the history (blocks above the fork) when the attacker starts; the honest chain keeps growing, so with an attacker `r` times the honest hashrate the reorg is `n r / (r - 1)` blocks deep when it overtakes, and costs that many blocks of work: **hashes = reorg depth x D**. USD is hashes at 1.334e-10 USD a hash, an **opportunity-cost price (what the hashes would earn mining Monero), neither a floor nor a ceiling**: an owner of hardware pays electricity, a market may charge more, a merge-miner's marginal hash for AGC costs about nothing (F.2), and a winning branch also earns its own block rewards. **A row whose reorg depth is past the 1,440 cap (every row below except the split's own, which is one past it) applies only to a node that accepts a deep branch (a fresh sync, or while checkpoints still bind), because a node already synced refuses a reorg deeper than the cap whatever the work.** At `r = 2` a day is 2,880 deep, at `r = 10` 1,600.

| difficulty in force | a day (n = 1,440), r = 2, depth 2,880 | a week (n = 10,080), depth 20,160 | a month (n = 43,200), depth 86,400 | the split: a reorg 1,441 deep (any r; 12 h at r = 2) |
|---|---|---|---|---|
| the floor, 600,000 | 1.7e9 hashes, 0.23 USD | 1.2e10, 1.6 USD | 5.2e10, 6.9 USD | 8.6e8, 0.12 USD |
| the 100 kH/s launch assumption | 1.7e10, 2.3 USD | 1.2e11, 16 USD | 5.2e11, 69 USD | 8.6e9, 1.2 USD |
| 1 % of Monero participates | 9.7e12, 1,300 USD | 6.8e13, 9,100 USD | 2.9e14, 39,000 USD | 4.9e12, 650 USD |
| 10 % participates | 9.7e13, 13,000 USD | 6.8e14, 91,000 USD | 2.9e15, 390,000 USD | 4.9e13, 6,500 USD |
| 50 % participates | 4.9e14, 65,000 USD | 3.4e15, 454,000 USD | 1.5e16, 1.9 M USD | 2.4e14, 32,000 USD |

At the floor and at the assumed 100 kH/s a month costs tens of dollars of hashes at this price: **in the first weeks the founders' checkpoints, not the work, hold the chain**, which is what Part A's `H` (0.25 of Monero's difficulty,
about 1.7e11 on the day of the header) exists to end only when that is no longer so. Past the cap a rewrite is refused by synced nodes and becomes a standing split, priced as the last column, needing a person to resync
the losing side. **Sensitivity (what moves a figure by 2x):** the XMR price, the rental multiple, participation and the depth each scale the USD by 2; an attacker twice as fast (`r` 2 to 4) pays two thirds of the hashes
for the same history (the reorg is `n r / (r - 1)` deep: 2n at r = 2, 1.33n at r = 4) in a third of the time.

**F.4 The retirement threshold, computed.** `bench/difficulty_lab/src/bin/retirement_h.rs` computes `H = floor(D_M / 4)` from a Monero header reply and refuses what §A.3 refuses (a `get_info` reply, a block under 10
deep, an orphan, disagreeing difficulty fields, an `H` under `10 x min_difficulty`). On the real header it gives `H = 168,670,891,207` (by hand: 674,683,564,831 / 4). That number is an illustration; the frozen `H` is genesis day's.

**What Part F does not show.** No real pool, P2Pool run or rental market was measured: the price and rental multiple are assumed, gamma is a parameter, the difficulty is held fixed inside each selfish run,
and Monero's hashrate moves. A model is not evidence of safety, nothing here is `[VERIFIED]`, nothing clears I-9, and no rule moved.

---

## Sources

`docs/decisions/decision-record.md` D-8, D-10, D-11, D-18, D-21, D-26, D-27, D-28, D-29, D-34 · `docs/design.md` §2.3, §8 (M-1, M-2), §10 (I-8, I-10) · `docs/economy.md` §2-§3 · `docs/research/spike-tari.md` S-4 · `docs/research/spike-block-timing.md` §6 ·
`reference/phase1-math/tests/emission.rs` · `archive/eras/monero/architecture.md` §10.2 and §10.5 (read-only) · Monero source at `aggora-coin@b4dbe48` (its `node/monero` checkout, `3ca4c30`; every Monero path above is under `node/monero/`) · AGC's node at `7e1d196` ·
`SChernykh/p2pool` `docs/MERGE_MINING.MD` (read 2026-09-28, no commit pinned: Story 4.6 pins one) · Eyal and Sirer, "Majority is not enough: Bitcoin mining is vulnerable" (2013).
