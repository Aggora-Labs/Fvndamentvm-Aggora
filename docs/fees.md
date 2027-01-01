# Fees: the price per byte and the width of a block (Q-C4)

> ⚠️ **D-234 (founder, 2026-11-06): D-25's formula is kept, and Story 14.2 has re-derived these constants for the 778 B payment: ceiling 2²⁶ B, C1 = 894, floor 27,230 B, a payment 0.000696 AGC ([§9](#9-the-778-b-payment-story-142-d-234-5-dw-710)). §§1-8 below are the dated record on the 8,392 B basis (and the 6,920 B basis of D-33, `circuits/payment`'s wire form, which Story 14.8 removed); ⭐ **the code now carries §9's constants (`FEE_PRICE_PER_BYTE` = 894, `MEDIAN_FLOOR_BYTES` = 27,230, `WIDTH_PENALTY_C1` = 894 in `reference/phase1-math/src/lib.rs`; the ceiling is 2²⁵ B, `BLOCK_CEILING_BYTES`, since the 60 s block of Story 1.25 (`BLOCK_TARGET`, `mechanisms.md` §2; the ceiling's derivation is §9)), priced on the 778 B payment.** §9 is what the freeze uses. Without that move, a smaller payment breaks I-10 (DW-710).**

> ✅ **DECIDED 2026-09-27 by the founder: D-25** (the price, f = 10%, and the median rule for the width), **D-30** (its numbers) and **D-31**
> (a one-year long window, and the lean node). **Q-C4 is closed.** The width is **not** a fixed 2²⁹ B cap: 2²⁹ B is a *ceiling*, and the working width is the median of
> recent blocks, so a miner with under half the hashrate cannot widen it (D-26, I-10).
>
> ✅ **Q-C29 CLOSED by D-34 (founder, 2026-09-27): the width penalty is charged in fees, `P = C1·(W−M)²/M`, not in block reward** (C11 below), with `Ml`
> floored (C9) and a rational default template. Floor-fee demand now widens the road (to ~1.5 M a block; the floor to 3 MB in ~10 h), a payment stays
> 0.000775 AGC, and the block reward is never touched. `../bench/fee_model/penalty_in_fees.py` asserts it. F-1's arithmetic below is the record of the
> rule it replaced.
>
> ⛔ **Not yet a genesis constant.** Every number here is a consensus constant, and changing one after launch is a hard fork. Two things stand between this page
> and a frozen one: **(1) Jean's review** of the median parameters and for a cheaper spam attack (§5): **not yet done**, and the implementation pass found
> one thing that sends the numbers back (**F-1**, and open question **Q-C29**); **(2) Story 1.12's freeze**, which confirms the price per payment and the ceiling's headroom
> against Story 1.6's measured bytes (D-32), moved there from this story by the founder on 2026-09-27.
>
> Tags: `[DECIDED]` the founder's call · `[INHERITED]` a frozen decision elsewhere in `docs/` · `[MEASURED]` recorded from a run · `[READ]` read in source · `[DERIVED]` arithmetic on tagged inputs ·
> `[ASSUMED]` a judgement · `[CANDIDATE]` proposed, undecided · `[OPEN]` not yet pinned. Every figure is produced by [`../bench/fee_model/model.py`](../bench/fee_model/model.py) and
> [`../bench/fee_model/median_sim.py`](../bench/fee_model/median_sim.py), and both assert the figures quoted here (§8). ⚠️ Research-grade: no AGC node exists yet, so nothing here is a measurement of AGC, and I-9 (an external audit) stands.

## 1. What is decided, as genesis constants

| | constant | value | how it is derived | tag |
|---|---|---|---|---|
| C1 | **fee per byte** | **112 atomic units** (0.000000112 AGC) a byte, a fixed constant: `fee ≥ bytes × 112`, one multiplication, no division | `round(f × 600 AGC × 10⁹ ÷ 2²⁹)`, f = 10% (§2.2) | `[DECIDED]` D-25 |
| C2 | **block ceiling** | **2²⁹ = 536,870,912 B** | carries the 1B-wallet block (388.5 MB) at 72% (§2.3) | `[DECIDED]` D-25 |
| C3 | penalty-free floor | **300,000 B** (35 payments a block) | Monero's `CRYPTONOTE_BLOCK_GRANTED_FULL_REWARD_ZONE_V5` | `[DECIDED]` D-30 |
| C4 | short window | **100 blocks at 120 s; 200 at 60 s** (Story 1.25: the same wall time; `docs/mechanisms.md` §2) | Monero's `CRYPTONOTE_REWARD_BLOCKS_WINDOW` | `[DECIDED]` D-30 |
| C5 | long window | **262,800 blocks at 120 s; 525,600 at 60 s** (one year, 12 epochs; Story 1.25, `docs/mechanisms.md` §2) | D-31 (Monero: 100,000) | `[DECIDED]` D-31 |
| C6 | long-term weight clamp | each block counts as `W` bounded to **[Ml/1.7, 1.7·Ml]**; in integers `max(W, Ml·10/17)`, then `min(·, Ml + Ml·7/10)` | Monero, `blockchain.cpp:4699-4718` | `[DECIDED]` D-30 · `[READ]` |
| C7 | **surge factor** | **3** (Story 17.28; 10 before) | founder, D-30 chose 10 on Jean's and Ege's case (Monero: 50); D-919 item 1 (B3 (b), Story 17.28) lowers it to 3: with `Ml` at the floor the surge cap is 81,690 B and a block weighs at most 163,380 B (§4.4) | `[DECIDED]` D-30, D-919 |
| C8 | **genesis prefill** | both windows **start full of 300,000 B entries** | Heiko's fix, not optional (§5, F-5) | `[DECIDED]` D-30 |
| C9 | effective median | `M = max(floor, min(max(Ml, Ms), 3·Ml))` (`10·Ml` until Story 17.28) | **Ml the floored long-term median, `max(300,000, raw median)`** (D-34 (i); H-4, JR-3), Ms the short-term median | `[DECIDED]` D-30, D-34 |
| C10 | maximum block | `min(2M, 2²⁹)` | | `[DECIDED]` D-30 |
| C11 | **width penalty, in fees** | a block of weight `W > M` burns **`P = C1·(W − M)²/M`** atomic units (u128, floor division); **the coinbase claims at most `R + fees − P`**, and `P ≤ C1·(W−M)` always, so **the block reward is never penalised** | D-34 (replaces D-30's `base × ((W − M)/M)²` on the reward, Monero's) | `[DECIDED]` D-34 |

⛔ **Block weight (Story 17.18, D-829 A4, DR-3; the definition is [`mechanisms.md`](mechanisms.md) §2).** **A block's fee weight is its encoded length minus its header's (`pow_data` included).** The width penalty, both median windows and the 2x-median block limit (`max_block_bytes(M)`) use the fee weight; the absolute ceiling (2^25 B, D-815) stays on the whole encoding. So every `W`, `M`, `Ms` and `Ml` in this table and below is a fee weight. **The invariant `P ≤ the fees` at `W ≥ M`:** the only bytes of a fee weight that pay no fee are the coinbase and the counts (92 B at list-set version 0), which are fewer than the 27,230 B floor (C3 on the 778 B payment, §9), and `M` is never below the floor; every other byte pays at least C1, so `fees ≥ C1·(W − 92) ≥ C1·(W − M) ≥ P`. With the header inside the weight that argument failed as soon as a header passed the floor (a merge-mined header carries Monero's coinbase, up to 46,544 B in all). A node checks a received block's length before decoding it against `min(max_block_bytes(M) + 46,544, 2^25)`.

⚠️ **Story 14.2 (D-234 §5): on the 778 B payment C1 = 894, C2 = 2²⁶ B, C3 = 27,230 B and C11 uses C1 = 894 ([§9](#9-the-778-b-payment-story-142-d-234-5-dw-710)); C4-C10 are byte-free and do not move.** The values in the table are what the code carries until Story 14.8.

**The lean node** `[DECIDED]` D-31 item 2 is a mode, not a consensus constant. It keeps the nullifier set (forever), the last 100 roots (D-18) *(note of 2026-11-28, Story 22.6: the window is 200 since Story 1.25)*, the note-tree frontier, the city counters and its own
wallet's notes, verifies every payment as it arrives and discards other people's ciphertexts and proofs. **Recommended for hobbyists**; wallet-serving and archive nodes keep more. Its size is
`[CANDIDATE]`: **32-64 B a payment against 356 B** for a full node (§2.4), until Stories 2.5 and 6.4 measure it. It saves state only: a lean node still downloads and verifies every payment.

**Not yet pinned, and each is a fork if two implementations differ** `[OPEN]`, for Story 2.6 and the Story 1.12 freeze: the **median convention** (Monero takes the mean of the two middle values of an even window,
`epee/misc_language.h:51-69`; the D-30 simulation took the lower one, which moves the block at which the ceiling is reached by 5 in 1,182,604 `[DERIVED]`); **integer arithmetic throughout**
(the D-30 simulation used a float 1.7; the rule above is the integer form Monero uses); **the penalty's rounding** (✅ D-34: `P` rounds down, one floor division; *the rest of this item described D-30's reward penalty:* Monero truncates the *reward*, `floor(base × W × (2M − W) / M²)` in 128 bits, so the penalty is base minus that and rounds *up*; `cryptonote_basic_impl.cpp:83-123`; the two scripts
now do the same, and a u64 `base × (W − M)²` would overflow); **whether the long-term median is floored at 300,000 B** (✅ **yes, D-34 (i)**; Monero floors it, `blockchain.cpp:4712`, and `median_sim.py` follows it; C9 above does not say so, and a
floored and an unfloored median differ once honest blocks average under the floor); and **which bytes the fee is charged on** `[ASSUMED]`: the whole serialised transaction, proof included.

**Where `[READ]` reads.** The Monero source cited on this page is the `node/monero` checkout in `aggora-coin` (`AGENTS.md`), which is **gitignored: it is not in `aggora-coin@b4dbe48`'s tree**, and the line numbers are that checkout's.

## 2. The derivation

### 2.1 The node cost a miner must cover `[ASSUMED]`

Miners merge-mine AGC with hashrate they already run, so the cost the fee is meant to cover is **running an AGC node** (M-2, `design.md` §3.2). That cost is **not measured**, and the repo disagrees with itself about it:

| source | node cost | 100 nodes a year | per payment at 1B wallets (12 × 10⁹ a year) |
|---|---|---|---|
| `design.md` §9 `[ASSUMED]` | ~$300 a node-month | $360,000 | **$0.0000300** |
| `archive/experiments/money-flow/cost_1B.py` `[ASSUMED]` | Hetzner AX42 €57.30 (a price read that day) to €150 with storage `[ASSUMED]` | $75,636 to $198,000 | $0.0000063 to $0.0000165 |

**What would turn it into `[MEASURED]`:** an operator's real monthly bill for a node carrying a known load. The resource figures come from Story 6.2 (sustained load) and Story 6.4 (state); the dollar figure
needs an operator to report a bill. Story 6.5's runbook is the natural place to collect one, and its spec does not ask for it yet.

### 2.2 The price: anchored to what AGC does have

A price for node cost needs an AGC/USD rate, and **AGC has none.** A per-byte constant frozen against a guessed rate could be wrong by four orders of magnitude for years. So the price is set against
something AGC has and never changes: **the permanent tail, 300 AGC a block, forever** (D-11, `economy.md` §4). `[DECIDED]` D-25. *(D-25 was made at the 120 s block, where the tail was 600 AGC a block; the formula below is its record. The tail a day is the same.)*

> **price = f × (600 AGC × 10⁹) ÷ 2²⁹**, where f is the fraction of one day's permanent issuance (432,000 AGC) that a day of blocks filled to the **ceiling** pays the miners.

f is a **values choice, not a derivation**: no threat model turns "expensive" into a number. The founder's dial.

| f | atomic/B | a payment (8,392 B) | a ceiling-day of spam | 1 TB of permanent state costs |
|---|---|---|---|---|
| 1% | 11 | 0.000092 AGC | 4,252 AGC | 259,303 AGC |
| **10%** | **112** | **0.000940 AGC** | **43,293 AGC** | **2,640,180 AGC** |
| 100% | 1,118 | 0.009382 AGC | 432,160 AGC | 26,354,652 AGC |

`[DERIVED]` (`model.py` §1). **Why 10%** (D-25): the payment fee equals one epoch's demurrage (0.5%) on **0.188 AGC**, so anyone holding more than that pays more in demurrage a month than one payment costs
(D-8: costs kept low); at 1% a ceiling-day costs an attacker 1% of a day's issuance. `[DECIDED]` ⚠️ **The 10% describes a day at the ceiling, and the ceiling is not the working width (§4.2).**
Heiko re-ran the model: **the price per byte does not depend on bytes per transaction**, so Story 1.6's measurement moves only the fee per payment and the ceiling's headroom, never C1. `[DERIVED]`

### 2.3 The width: a ceiling that carries 1B wallets, and a median that decides the working width

**The ceiling** must carry the 1B-wallet load or the founder is asked first (Story 1.7, Ask First): **46,296 tx a block × 8,392 B = 388.5 MB** `[DERIVED]` (`design.md` §9; D-32 item 4: an 8,000 B proof of the *test* circuit
plus 392 B; D-33 then fixed the basis at **6,920 B**, `circuits/payment`'s wire form: §2.5; history, before D-234's 778 B).

| ceiling | utilisation at 1B | a one-block backlog clears in | ceiling-full, per node | permanent state at ceiling-full (lean, 32-64 B) |
|---|---|---|---|---|
| 388.5 MB (exactly the load) | 100% | never | 25.9 Mbit/s · 2.3 cores | 4.3 TB/yr (0.39-0.78) |
| **537 MB (2²⁹)** | **72%** | **~3.6 blocks (7 min)** | **35.8 Mbit/s · 3.1 cores** | **6.0 TB/yr (0.54-1.08)** |
| 777 MB (2× the load) | 50% | ~2 blocks | 51.8 Mbit/s · 4.6 cores | 8.7 TB/yr (0.78-1.56) |

A ceiling equal to the average load has no room for bursts or long gaps between blocks, so a backlog never drains; 2× doubles what every node must absorb whenever a miner fills a block. 2²⁹ is the middle: it carries
1B wallets at 72% and stays inside a Hetzner-class box (`archive/experiments/money-flow/cost_1B.py`). `[DERIVED]` ⚠️ **A block this large is unproven end to end.** `design.md` §9 argues compact-block relay makes a 388 MB block ~1.5 MB of
announcement, but that is `[READ]` from Tari's code, not measured: Story 4.5 measures it (`[OPEN — G-2]`).

**The working width is the median M, not the ceiling** `[DECIDED]` D-25 item 2. Monero's rule, as modelled by C3-C11: a block above M costs its miner part of the block reward, so **a miner with under half the hashrate
cannot widen the road**: the median needs more than half the blocks. ⚠️ *In expectation*: the short window is 100 blocks, and a 45% miner has more than half of a given window about one time in
eight (`P(Binomial(100, 0.45) ≥ 51)` = 13.5%; at 40% 1.7%, at 49% 38%). Whether that moves M is unmodelled (J-1, §5). Why not a fixed 2²⁹ from block 1 (Heiko, H-F1): the fee does not bind a miner filling its own blocks, so at launch a 25% merge-miner could force ~1.5 TB a year
of permanent state (25% of a ceiling-full 6.0 TB at 356 B a payment; 1.2 TB at D-31's 288 B) on every node at no net cost, which is chain capture by disk. Why not a small launch cap widened later by hard fork (Jean): whoever schedules that fork holds a valve on throughput. `[DERIVED]`

The rule and its constants are **new consensus code**: the inherited Tari code caps a block by *weight* (`max_block_transaction_weight`, 90,000 on mainnet) and prices per "gram". AGC needs a byte-denominated median rule and a
per-byte floor as new code: **Story 2.6** (validation) and **Story 4.5** (relay). `[READ]`

What each width carries, and what it costs to fill (`model.py` §3):

| block width | tx a block | payments a month (= wallets, one each) | who can force it |
|---|---|---|---|
| floor, 300,000 B | 35 | 756,000 | anyone: it is the penalty-free minimum |
| 3 MB (10 × the floor) | 357 | 7.7M | a majority miner, on day 1, after ~4 doublings (§4.4) |
| 6 MB | 714 | 15.4M | a majority miner: the largest day-1 block, at the full reward penalty |
| 2²⁹ ceiling | 63,974 | 1.38B | a majority miner, sustained ~4.5 years (`median_sim.py`) |

Every row counts whole payments in the block's full width: **the miner transaction and the block header share it, so a real block holds fewer** (35 is an upper bound; the miner
transaction's size is `[OPEN]` until Story 2.3).

### 2.4 What a payment leaves on a node

Permanent state is **356 B a payment** once proofs are pruned `[DERIVED]`: the nullifier (32), two output records (2 × 152 `[MEASURED]`, D-32), the 12-byte accounting record and the fee (8). It was 288 B `[ASSUMED]` when
D-31's tables were computed; they scale by ×1.236 and are recomputed in §4.4a (the dated record). **The lean node** keeps 32-64 B of that `[CANDIDATE]` (5.6-11× less), so real use at 1B wallets is ~0.4-0.8 TB a year instead of 4.3 (`design.md` §9).

### 2.5 The transaction size the per-payment figure rests on

| basis | bytes | a payment at 112/B | 1B block | % of the ceiling |
|---|---|---|---|---|
| the test circuit, 2¹⁴, uncompressed (`design.md` §9's basis) | 8,392 | **0.000940 AGC** | 388.5 MB | 72.4% |
| the test circuit, compressed points (D-23 alone) | 7,528 | 0.000843 AGC | 348.5 MB | 64.9% |
| `circuits/payment`, 2¹³, uncompressed (Story 2.4) | 8,008 | 0.000897 AGC | 370.7 MB | 69.1% |
| `circuits/payment`, compressed points only | 7,176 | 0.000804 AGC | 332.2 MB | 61.9% |
| **`circuits/payment`, D-33's wire form (points compressed, no pairing object); history, removed by Story 14.8** | **6,920** | **0.000775 AGC** | **320.4 MB** | **59.7%** |

`[DERIVED]` (`model.py` §11). ✅ **D-33 (founder, 2026-09-27) decides the basis: 6,920 B** (a 6,528 B proof on the wire `[MEASURED]` + 392 B). **The figures in this
document are still computed at 8,392 B** and are not recomputed here: that belongs with Q-C29 (Story 1.7's open decision), and **Story 1.12 confirms the basis at
the freeze.** At 8,392 B they overstate a payment's size by 21%, so each per-payment fee here is 21% high and each "payments a block" count is 18% low. The price per byte is the same on every row.

## 3. What the fee means for an ordinary payment

**A payment pays 0.000940 AGC (939,904 atomic units)**; the story's matrix says ~15 KB, which is the size before D-22, and at 15,008 B the fee would have been 0.001681 AGC. `[DERIVED]`

| a payment of | the fee is |
|---|---|
| 0.01 AGC | 9.4% |
| 0.1 AGC | 0.94% |
| **1 AGC** | **0.094%** |
| 10 AGC | 0.0094% |
| 100 AGC | 0.00094% |

**It stays economic for any payment of about 0.1 AGC or more** (under 1%), and a holder of more than 0.188 AGC already pays more in demurrage each month than one payment costs. At 0.01 AGC the fee is 9.4% of the payment and it passes a tenth just below that: that is the price of a
floor that makes spam cost something.

**In node-cost terms** `[DERIVED]` from §2.1's `[ASSUMED]` costs: the fee covers the per-payment node cost **at 1B wallets** once AGC is worth more than **$0.0067 to $0.0319**.

| AGC price | payment fee | ÷ node cost per payment at 1B wallets ($300 basis) |
|---|---|---|
| $0.001 | $0.0000009 | 0.03× |
| $0.01 | $0.0000094 | 0.31× |
| $0.10 | $0.0000940 | 3.1× |
| $1.00 | $0.0009399 | 31× |
| $10.00 | $0.0093990 | 313× |

**⚠️ Fees do not fund launch** `[DERIVED]`: at 1B wallets fees are 7.3% of the tail reward, at 100M 0.73%, at 10M 0.073%, at 1M 0.007%. **Fee income never carries a miner at any scale below a billion wallets**, so
M-2 is Q-C2's problem (D-28: a launch plan), not this page's. Miners are paid by the reward (D-10, D-13); the fee is an anti-spam floor.

## 4. What spam costs (K-3)

**"Low" means the lowest price at which spam is still expensive** (K-3). Every figure below is fees paid to the miners, in AGC; AGC has no price yet, so the dollar cost of any of it is unknown.

### 4.1 The cheapest spam shape: there is one

Minimum-size transactions maximise block space consumed per AGC, so the question is the smallest valid transaction. **A spend is one input and two outputs** (`design.md` §3.1) with a fixed-size proof and fixed 152 B records
(D-32), and the node rejects any other size, so **every valid transaction is the same 8,392 B** and a per-byte fee and a per-transaction fee are the same number. There is no cheaper shape to find at the level of bytes. `[DERIVED]`
What one transaction (0.000940 AGC) buys a node to pay for:

| resource | one transaction | what the attacker pays per unit |
|---|---|---|
| bandwidth | 8,392 B in, to every node | 112 atomic a byte |
| verification | 5.9 ms of one core `[MEASURED]`, on every node | 0.000940 AGC per 5.9 ms |
| permanent state | 356 B on a full node (32-64 B lean `[CANDIDATE]`) | **2.64M AGC per TB** (14.7-29.4M on a lean node) |
| wallet scan | 253-370 µs on **every wallet** (two outputs at 126.7-185.0 µs `[MEASURED]`, D-32) | not priced by the fee (Q-C28) |
| demurrage | **none** | a note spent in the epoch it was made has age 0, `k(0) = 2⁶⁴`, `owed = 0` (`reference/phase1-math`, `spec_claims.rs`: "age 0 owes nothing") |

The last row is the one to notice: **a spammer recycling one note within an epoch pays the fee and nothing else**, and needs little capital (a flood of 35 transactions a block needs 35 notes worth 0.033 AGC).
`[DERIVED]`; no node exists to confirm that a same-epoch spend is allowed, so that part is `[ASSUMED]`. A junk proof costs the sender nothing and never reaches a block: D-25 item 4, Story 2.9.

### 4.2 The cost of filling every block for a day, at each width

Priced at the floor fee, in whole transactions (`model.py` §4). **A minority spammer pays all of it.**

| block | tx a block | AGC a block | **AGC a day** | share of a tail day (432,000 AGC) | share of a year-1 day (6.33M AGC) |
|---|---|---|---|---|---|
| floor, 300,000 B | 35 | 0.0329 | **23.7** | 0.0055% | 0.0004% |
| 3 MB | 357 | 0.3355 | **241.6** | 0.056% | 0.0038% |
| 6 MB | 714 | 0.6711 | **483.2** | 0.112% | 0.0076% |
| **2²⁹ ceiling** | 63,974 | 60.13 | **43,293** | **10.02%** | 0.68% |

**The 43,293 AGC a day is the ceiling's figure, and only a sustained majority miner ever gets there** (~4.5 years, §4.4a's ceiling arithmetic; the penalty it was priced with is superseded by §4.4). What a spammer who is not a miner can fill is the median, **which starts at the floor: 23.7 AGC a day**
(0.0055% of a tail day). `[DERIVED]` ⚠️ **f = 10% is anchored to a width the chain will not have for years** (F-2, §5).

Two things keep that from being the whole story. **(1) The damage is bounded by the width, and the width is what real use earned** (D-26 passes against every minority): at the floor a spammer can add
35 × 356 B = 12.5 KB of state a block, ~3.3 GB a year. **(2) With honest demand it is an auction, not a fixed price:** the floor is the *minimum*, so displacing honest payments costs the clearing price
times the width, and an honest user can always outbid. Neither is a number the fee floor sets, and neither is measured: Story 6.3.

### 4.3 The self-dealing miner

A miner filling its own blocks **recovers the fees it paid**, so the floor does not bind it: `[DERIVED]`

- **Up to M, net cost 0** at any share. Its reach is M, the width real use has earned. (The first draft of this page said "only the cap binds"; the **median** binds, and the ceiling binds only a majority.)
- **Above M it pays the reward penalty, and the fee does not cover it** (`model.py` §6). A block of 35 transactions plus *k* more, at the tail reward of 600 AGC and year-1 reward of 8,796 AGC:

| transactions above M | block | penalty at the tail | penalty in year 1 | fees it recovers | net cost at the tail |
|---|---|---|---|---|---|
| 1 | 302,112 B | 0.0297 AGC | 0.436 AGC | 0.000940 | 0.0288 AGC |
| 2 | 310,504 B | 0.736 | 10.78 | 0.001880 | 0.734 |
| 5 | 335,680 B | 8.49 | 124.4 | 0.004700 | 8.48 |
| 10 | 377,640 B | 40.2 | 589.1 | 0.009399 | 40.2 |
| 35 (a block near 2M) | 587,440 B | 550.8 | 8,074.9 | 0.032897 | 550.8 |

- **A miner with under half the hashrate can widen nothing in expectation** (J-1: a 100-block window can still tip by chance), and each block it fills past M costs it the penalty above. If it *broadcasts* its spam instead of keeping it, a rival wins the fee in (1 − h) of blocks:
  filling every block at the floor then costs it (1 − h) × 23.7 AGC a day.
- **What bounds a miner's spam is therefore M and the penalty, not the price.** What a *majority* miner pays to move M is §4.4.

### 4.4 What a majority miner pays to widen, and how far it gets (H-8, Story 17.10, DW-869)

`[DERIVED]` by [`../bench/fee_model/h8_sim.py`](../bench/fee_model/h8_sim.py) (`--check` asserts every figure below and the Python rule against the Rust, pair for pair; raw output in
[`../testnet/results/story-17-10/`](../testnet/results/story-17-10)). Nothing here is a measurement of AGC and nothing clears I-9.

**The rule as built (D-34).** The effective median is `effective_median`'s `max(FLOOR, min(max(Ml, Ms), SURGE_FACTOR * Ml))`; a block of weight `W` up to `min(2M, BLOCK_CEILING_BYTES)` burns
`width_penalty(W, M) = WIDTH_PENALTY_C1 * (W - M)^2 / M` **from its fees and never from the block reward** (`reference/phase1-math/src/lib.rs`; constants defined in `mechanisms.md` §2 and `lib.rs`:
`MEDIAN_FLOOR_BYTES` 27,230, `SHORT_WINDOW_BLOCKS` 200, `LONG_WINDOW_BLOCKS` 525,600, `SURGE_FACTOR` **3** (since Story 17.28, D-919 item 1, 2026-12-11; 10 before, D-30, the value Story 17.10's run below was made at), `WIDTH_PENALTY_C1` 894, the 60 s target). A miner filling its own blocks with its own payments
pays their fees to itself: **up to M its width costs nothing, above M it costs only the burned penalty**, and `C1 * (2M - M)^2 / M = C1 * M` is the most one block can burn
(0.0243 AGC at the floor).

⭐ **The rule since Story 17.28 (D-919 item 1, B3 answered (b), 2026-12-11): `SURGE_FACTOR` = 3.** The short window may lift the effective median to at most 3 times the long-term median. **The block cap at the surge, stated:** with `Ml` at the floor the surge cap is `M` = 3 × 27,230 = **81,690 B**, and a block may weigh up to `max_block_bytes(M)` = 2M = **163,380 B**: about **108 payments of 751 B** penalty-free (at `M`) and about **217** at 2M (it was 272,300 B and 544,600 B, about 362 and 725 payments, at 10; a 3.3x cut in the widest block a majority can force through the short window alone, without real use. The slow climb to the 2^25 B ceiling through the long window remains, and takes longer: 5.5 years at 3 against 4.0 at 10, §9). **Launch throughput at 3:** at the surge cap a block carries about 108 payments of 751 B penalty-free (about 1.8 a second at 60 s) and about 217 at 2M (about 3.6 a second), against 36 penalty-free at the floor median of 27,230 B, which is unchanged; beyond that only real use sustained across the long window moves `Ml`, and so the cap. **The recorded cost at 3 is Story 17.10's run, not a new one** (B3's table below, row (b)): a majority filling its own blocks reaches the cap in **201 blocks (3.4 hours) for 7.4 AGC**, and holding it costs nothing, as at 10. A smaller majority, from the same run (`testnet/results/story-17-10/h8_table.txt`, surge 3, 2M every block): a 50 % share reaches the cap in about 830 blocks (13.8 hours) for 14.8 AGC, and a 25 % share never does in 14,400 blocks. `[DERIVED]`; `[CANDIDATE]`; nothing clears I-9.

**What it takes (the 100 % majority, honest demand zero, the long window not yet moved). These two tables are Story 17.10's run at `SURGE_FACTOR` 10, the code until Story 17.28; the run at 3 is row (b) of B3's table below.**

| attacker policy | blocks to the surge cap at the factor 10 (10 x Ml = 272,300 B) | burned to get there | to hold it a day |
|---|---|---|---|
| **2M every block** (the assessor's EA-9 path) | **401** (6.7 h) | **36.5 AGC** | **0 AGC** (a block of weight M is penalty-free) |
| 2M, never wider than the cap needs | 402 | 18.4 AGC | 0 |
| 10 % steps (slower, quadratically cheaper) | 2,511 (41.9 h) | 2.2 AGC | 0 |

**The assessor's figure is reproduced** (about 36.5 AGC, about 400 blocks, EA-9): 401 blocks and 36.5 AGC on the 2M-every-block path. A miner that does not overshoot the cap on its last block pays half of that, and one that takes
10 % steps pays 2.2 AGC and waits 42 hours. Against the 1.77M AGC §4.4a prices to reach the cap on D-30's rule (year-1 reward) the cost is some 48,000 times lower (36.5 against 1.77M), and holding, which D-30's rule priced at 6.33M AGC for a day, is free. **Under I-10 this is a party raising every node's cost without
real use, for the price of proving its own payments** (at the cap a floor block is 272,300 B, 350 payments of the miner's own making); that is a fact the design must now weigh (B3, the founder's), not one this section settles. *(Ruled (b) by D-919 item 1, 2026-12-11; built by Story 17.28: the cap at 3 is 81,690 B, about 108 payments of 751 B.)*

**By share** (`h8_sim.py --sweep`, raw output `h8_share_sweep.txt`: 40 seeds for every share below 100 %, one deterministic run at 100 %; honest blocks empty; each run has a 10-day horizon, 14,400 blocks, to reach the cap, and "never" below means never within that horizon). What the runs show:

| share | reaches the cap (seeds that did) | burned (median) | held, of the next day |
|---|---|---|---|
| 100 % | 401 blocks (one run) | 36.5 AGC | all of it, 0 AGC |
| 75 % | 533 blocks (40 of 40) | 36.5 AGC | 100 % |
| 60 % | 672 blocks (40 of 40) | 36.5 AGC | 99 % |
| 55 % | 732 blocks (40 of 40) | 36.6 AGC | 58 %, 34.9 AGC burned |
| **50 %** | 6,063 blocks (101 h), in **26 of 40** seeds | 152.7 AGC | 9 %, 25.2 AGC burned |
| 45 %, 40 %, 30 %, 25 % | **never within 10 days** (0 of 40 each) | | |

So with honest blocks empty: at 45 % and below the cap was never reached within the 10-day horizon, at 50 % it is reached in some runs and held only about 9 % of a day, and at 55 % and above it is reached in every run. Whether 45 % and below could get there given longer than 10 days is not run; the 25 % row is the one D-26 needs. Honest blocks at the floor instead of empty change none of the 100 % rows; at 50 % they change the figures (`h8_table.txt`, second half: 6,057 blocks and 160.4 AGC on the 2M path over 20 seeds, reached in 15 of them, against 6,025, 151.8 and 13 with empty honest blocks). `[ASSUMED]` that a minority behaves as honest blocks; a minority that also fills its own blocks would help a majority and is not modelled.

**B3's three options in one table** (the option letters (a), (b), (c) are B3's own and are NOT the (c) and (d) of D-34 or JR-12; 100 % share, the 2M path; no constant moves, and (b) and (c) are scenarios, never the code). *(2026-12-11: ruled (b) by D-919 item 1; built by Story 17.28, so (b) is now the code and (a) the old code; the figures are Story 17.10's and do not change.)*

| option | to the cap | burned or forfeited to get there | to hold it a day |
|---|---|---|---|
| (a) `SURGE_FACTOR` 10 (the code until Story 17.28), penalty from fees | 401 blocks (6.7 h) | 36.5 AGC | 0 AGC |
| **(b) `SURGE_FACTOR` 3 (the code since Story 17.28), penalty from fees; the cap 81,690 B, a block up to 163,380 B** | **201 blocks (3.4 h)** | **7.4 AGC** | **0 AGC** |
| (c) a penalty on the REWARD above the long-term median `Ml` (`R*(W-Ml)^2/Ml^2`, capped at R) | 401 blocks | 120,600 AGC at the 300 AGC tail reward; 1,768,015 AGC at year 1's 4,398 AGC | **432,000 AGC** (the whole tail reward, every block); 6,333,187 AGC in year 1 |

**The room's one line for the founder (B3's premise):** *on the rule the code enforces, a majority takes the median to the cap in under seven hours for about 36.5 AGC and then holds it for nothing; lowering the cap to 3 (b) shortens
that to 3.4 hours and 7.4 AGC and does not make holding cost anything, while a penalty on the reward above `Ml` (c) is the only option that prices holding (432,000 AGC a day at the tail), and is a validity-rule change.* The ruling is the founder's; this
story does not make it. *(2026-12-11: ruled (b) by D-919 item 1, the room on the founder's standing delegation, three of three; built by Story 17.28. I-10 (D-26) favours the smaller widening; the founder may reverse it before Story 1.12, and after the genesis either value is a hard fork.)*

**What the model assumes and does not know.** One majority, one policy at a time; honest demand zero (empty honest blocks); the attacker's blocks carry only its own payments, so no rival wins its fees; the long window
is not simulated and stays at the floor (the run is far shorter than half of it, asserted); AGC's price; a fee market. Not computed here: the cost of walking from the surge cap to the ceiling, which depends on the long window (§4.4a's
timeline, 4.0 years at 60 s, is derived without a penalty and stands). `penalty_in_fees.py --basis778` reaches 304 blocks and 175.3 AGC a day to hold by a different route (honest floor-fee demand filling to 1.5 M); it is a
different question and its figures are unchanged.

#### 4.4a History: the same question on D-30's rule (a forfeited reward), which the code does NOT enforce

⛔ **Dated record (120 s world, 8,392 B basis). The code burns D-34's fee penalty and never touches the reward, so every AGC figure in this subsection prices a rule that does not exist (EA-9, DW-869; the current figures are in §4.4, the section above this subsection). The ceiling-year arithmetic (the long window's growth) does not depend on the penalty.**

Model: one miner mines every block (100% share, the fastest it can move the long window; a 51% miner turns the whole window over before its blocks are half of it, so it is ~2× slower `[ASSUMED]`: `median_sim.py` has no share parameter, J-2), on Monero's rule as
`[READ]` in `blockchain.cpp:4699-4788`. `median_sim.py`, surge 10, prefilled, Monero's median convention, 356 B of state a transaction:

| | free width M | block W | tx a block | pruned state so far (path max) | reward forfeited, path **max** | path **cheap** |
|---|---|---|---|---|---|---|
| day 1 | 3.00 MB | 6.00 MB | 714 | | 6.3M AGC | **1.77M AGC** |
| 1 year | 5.10 MB | 10.20 MB | 1,215 | 0.090 TB | 2.31B | 2.19M |
| 2 years | 14.74 MB | 29.48 MB | 3,512 | 0.351 TB | 4.62B | 2.96M |
| 3 years | 42.60 MB | 85.19 MB | 10,151 | 1.105 TB | 6.93B | 3.63M |
| 5 years | 355.76 MB | 536.87 MB | 63,974 | 8.610 TB | 10.69B | 4.76M |

- **Path *max*** is D-30's and D-31's: mine `min(2M, ceiling)` every block, so the penalty is the whole reward every block. It is the fastest path and the widest block, **not the cheapest**. The ceiling is reached at block 1,182,604,
  **day 1,642 (4.5 years)**. It reproduces D-31's table at D-31's own 288 B a payment (end of year 1/2/3/5: 0.073 / 0.284 / 0.894 / 6.97 TB, against D-31's 0.07 / 0.29 / 0.9 / 7.0: within 5%, D-31 having printed one or two figures). At 356 B the same
  worst case is **0.090 / 0.351 / 1.105 / 8.61 TB**, and on a lean node (32-64 B) **0.008-0.016 / 0.03-0.06 / 0.10-0.20 / 0.77-1.5 TB** `[DERIVED]`.
- **Path *cheap*:** mine `2M` only until M reaches the surge cap, then `W = M`, penalty-free. **The same free width M, at ~1,000× less forfeited reward over the first year (2.19M against 2.31B)**: getting to a 3 MB median costs **~1.77M AGC of forfeited reward**
  (a doubling is 51 blocks at the full penalty: 448,596 AGC in year 1, 30,600 AGC at the tail, so ≤ 4 doublings ≈ 1.79M), ~28% of one year-1 day's issuance. **The blocks then cost nothing to fill.** D-30 item 3 is right that
  the rule "counts blocks, it does not charge money", and it is also wrong that it costs nothing: the forfeited reward is real AGC, worth whatever AGC is worth.

Surge factor sensitivity (`median_sim.py 5 20 50`, path *cheap* for the cost and *max* for the ceiling; `[DERIVED]`):

| surge | day-1 M | day-1 forfeited reward | M at 1 year | ceiling reached |
|---|---|---|---|---|
| 5 | 1.50 MB | 1.33M AGC | 2.55 MB | not within 5 years |
| **10 (D-30)** | **3.00 MB** | **1.77M AGC** | **5.10 MB** | **year 4.5** |
| 20 | 6.00 MB | 2.22M AGC | 10.20 MB | year 4.0 |
| 50 (Monero) | 15.00 MB | 2.67M AGC | 25.50 MB | year 3.0 |

**Without the prefill** (C8): the ceiling is reached at **block 359 (12 hours)**, having forfeited **2.55-3.17M AGC** of reward by then (block 363 on the cheap path, 359 on the max), against 4.5 years with it (10.4B AGC forfeited on the max path by then). `[DERIVED]` (`median_sim.py --no-prefill`).

### 4.5 What the floor does not do

1. **It cannot fund launch** (§3).
2. **It does not bind a miner** (§4.3): the median and the penalty do.
3. **It does not stop a free flood of invalid proofs.** A garbage 8 KB blob costs the sender nothing and costs each node ~5.9 ms to reject, and checking the fee first does **not** stop it: the fee is a number the sender writes and
   is unbacked until the proof verifies (D-25 item 4, Heiko H-F2, Jean). Junk can clog the mempool, never a block. The defence is peer scoring and a per-peer verify budget: Stories 2.6 and 2.9.

## 5. Review record

⛔ **Jean has not reviewed this page.** The task "Jean's review" and the acceptance criterion "each finding is closed or accepted by the founder" are **open**. Jean is a standing agent, run between loop runs, and the implementation pass
did not run him. **What follows is the implementation pass's own attack**, made while writing §4, on Jean's two named targets (the surge factor and the genesis
prefill), on the cheapest spam shape, and on the interaction of the price with the width rule. It is an input to Jean's review and **not a substitute for it**; none of it is Jean's or Heiko's finding, and none of it is the founder's decision.
Every row's status is what it is on the day this page was written; Jean adds his own and sets each row's status, and the founder closes or accepts each.

| # | finding | evidence | status |
|---|---|---|---|
| **F-1** | ⚠️ *(Story 17.10: the forfeited-reward penalty in this row is D-30's rule, which the code does not enforce; the code burns the penalty from fees (§4.4). The 0.0297 / 0.436 AGC figures and the 32× / 464× ratios price D-30's rule, in §4.4a, not the code.)* **The floor fee cannot pay a miner to widen the road for real demand, so the median never leaves the floor.** A block above M forfeits `R × ((W−M)/M)²` of its base reward and keeps its fees whole. The **36th** payment in a block (302,112 B, 2,112 B over M) costs its miner **0.0297 AGC at the tail, 0.436 AGC in year 1**, against a fee of 0.000940 AGC: **32× and 464×**. One transaction *wholly* above M costs 0.47 / 6.88 AGC: **500× / 7,300×** the fee. No rational miner adds it, so no block exceeds M, so M stays at 300,000 B: **35 payments a block, 0.29 tx/s, ~756,000 payments a month**. The floor fee first covers a transaction wholly above M at `M* = √(R·s/f)` = **6.7 MB (tail), 25.7 MB (year 1)**, and the hill from 0.3 MB to M* is one the floor fee cannot climb. **Monero's own nodes reject a transaction below ≈ `0.95 × R × 3000 / M²` a byte** (`check_fee`, `blockchain.cpp:3629-3648, 3695`; the code truncates twice and takes off a twentieth, its comment says `round_up`), 0.95 × the penalty a 3,000 B transaction costs its miner above M: at M = 300,000 that is **19,000 atomic/B at the tail (170× AGC's 112; 0.159 AGC a payment) and 278,540 in year 1 (2,487×; 2.34 AGC)**, falling as 1/M². D-25 item 1 chose "a fixed constant, not a formula" against *"price ∝ reward ÷ cap"*, not against this. D-30 item 2's "real demand is served at once only up to ~8M wallets, then grows ~1.7× per couple of months" **needs a majority of miners to forfeit ~1.77M AGC (§4.4a, D-30's rule) to reach a 3 MB median; honest miners at the floor fee never do.** Not a spam attack: the same penalty acting on honest demand, because the rule cannot tell an attacker from real people arriving and the fee is what should. **⚠️ Qualification (review pass):** the *floor* is a minimum. If demand exceeds 35 a block, payers can bid, and widening pays once the clearing fee reaches the penalty: **32× to 7,300× the floor, 0.03 to 6.9 AGC a payment** (§4.2's auction). So the road *can* widen, but only at a price that is not "low" (D-8), and only after users have paid it; F-1's "never" holds at the floor fee, not under bidding. | `model.py` §8; `median_sim.py`; Monero source `[READ]` | **OPEN.** `[DERIVED]`, unreviewed by Jean or Heiko. **Q-C29.** By the Ask First on a block cap that cannot carry the 1B-wallet load, **this is the founder's to decide before the constants freeze**; options in §7 · **Jean: JR-2, JR-4** |
| F-2 | **Spam is priced at the working width, not the ceiling.** f = 10% describes a ceiling-day (43,293 AGC). The width starts at the floor, where a day costs **23.7 AGC** (0.0055% of a tail day), and a minority spammer can force nothing wider. Damage is bounded by M (D-26 passes against every minority); against honest demand it is an auction. | §4.2 | **OPEN**: whether that meets K-3's "still expensive" is the founder's judgement · **Jean: JR-5** |
| F-3 | ⚠️ *Superseded by §4.4 (Story 17.10): D-34 burns the penalty from fees and a miner recovers its own fees, so a majority's cost above M is only the burned penalty (36.5 AGC to the cap), and a cheaper path (10 % steps, 2.2 AGC) exists.* **The self-dealing miner.** Net cost 0 up to M; above M it pays the penalty, which no fee covers (§4.3). The first draft's "only the cap binds" is corrected: the median binds. No cheaper attack found. | §4.3 | **Answered** by arithmetic; awaiting Jean · **Jean: JR-13** |
| F-4 | **The surge factor.** D-30's day-1 6 MB block and 54 GB a year reproduce (at 288 B; 67 GB at 356 B). A majority miner gets a 3 MB median for ~1.77M AGC of forfeited reward, then fills blocks free. ⚠️ **(Story 17.10: that is D-30's rule; the code's rule costs 36.5 AGC to reach the cap, §4.4.)** Doubling surge to 20 doubles day-1 width for +25% of the price; Monero's 50 reaches the ceiling in 3 years. D-30's "a >50% miner fills EVERY block" is a 100% share; a 51% miner is ~2× slower on the long window `[ASSUMED]`, not run (J-2). The numbers 5, 10, 20, 50 have no derivation, only a trade between early-launch exposure and how fast real demand is served. | §4.4a | **OPEN**: The founder's dial; Jean to attack · **Jean: JR-7, JR-8** |
| F-5 | **The genesis prefill.** It is what stops the launch-era exposure: without it the ceiling is reached at **block 359** (12 hours) for a miner of the first blocks (modelled at 100% share), because the window is that miner's blocks. With it, 4.5 years. It is **consensus state that must be specified exactly**: window lengths (100; 262,800), the entry value (300,000, in *both* windows: the short window holds block weights, the long one long-term weights), the median convention, and integer clamps (§1 "Not yet pinned"). The prefill is displaced by real blocks after 262,800 blocks and costs a node nothing. | §4.4a; `median_sim.py --no-prefill` | **OPEN**: needs an exact statement in Story 2.6's spec · **Jean: JR-12, JR-8** |
| F-6 | **The cheapest spam shape.** There is one shape and it costs the same per byte as any payment; a same-epoch self-send owes no demurrage; a junk proof is free and never reaches a block. No cheaper attack at the level of the fee. | §4.1 | **Answered** by arithmetic; awaiting Jean · **Jean: JR-9, JR-13** |

### 5.1 Heiko's review, 2026-09-27: F-1 and the reading of Monero's rule

`[REVIEW]` `∎` **Neither Jean nor Ege has reviewed this; I do not choose an option, and Q-C29 stays the founder's. This supersedes §7's remark that Heiko has not seen F-1.** I re-derived F-1 in a script written
before I opened `model.py` or `median_sim.py` (`../bench/fee_model/heiko_f1.py`), read Monero's source at the lines the dev cited, and ran both of the dev's scripts (`model.py` reproduces 35 figures, `median_sim.py --check` 40, exit 0).
Every result is relative to: the inputs of §1 (C1 = 112, C3 = 300,000 B, 8,392 B a payment, D-32), Monero's tree in `the archived Monero-era repository/node/monero` (read-only), and the reward at year 1 (8,796 AGC) and at the tail (600 AGC).
Statuses: **CLOSED** (settled by arithmetic or source) · **OPEN** (a decision or an analysis owed) · **WRONG** (the text and the source disagree).

| # | finding | evidence | status |
|---|---|---|---|
| **H-1** | **F-1's arithmetic is correct.** The 36th payment (302,112 B, 2,112 B over M) costs its miner **0.0297 AGC at the tail, 0.4359 in year 1** against a fee of 0.000940 AGC: **31.6× and 463.8×**. One payment wholly above M costs **0.4695 / 6.883 AGC = 499.5× / 7,323×** its fee. At C1 the largest excess that pays is **16.8 B at the tail, 1.146 B in year 1**, so no whole payment (8,392 B) ever pays. **35 payments a block, 0.2917 tx/s, 756,000 a 21,600-block epoch** (9,198,000 a year). | `heiko_f1.py` §1, §2, §5; penalty from `cryptonote_basic_impl.cpp:83-123` | **CLOSED** |
| **H-2** | **F-1 is real, and narrower than "the median never leaves the floor".** It says the *floor fee alone* cannot pay a miner to widen *from 300 KB*. The barrier is **the fee per byte at which one payment above M pays, φ ≥ R·t/M²**, so it falls as 1/M²: at the tail it is **500× C1 at 0.3 MB, 45× at 1 MB, 5× at 3 MB, 1× at 6.7 MB**; in year 1 **7,323×, 659×, 73×, 14.7×, and 1× only at 25.7 MB**. A user fee market bidding above the floor *can* widen, and F-1 does not model one. What a first-step payment must pay is **(t/M)² = 0.0782% of a block's base reward**, whatever the reward, so its price in AGC is set by R and its price in dollars by AGC's price, which is unknown. What F-1 establishes is **the price of the first step (0.47 AGC at the tail, 6.88 in year 1), not impossibility**. | `heiko_f1.py` §3 | **OPEN**: Q-C29, the founder's. Whether real demand pays that price is not answerable from this page |
| **H-3** | **The dev's readings of Monero's rule are correct:** (i) the penalty is `reward = floor(floor(base·W·(2M−W)/M)/M)`, two 128-bit floor divisions, equal to one floor by M², so **the penalty rounds up**; (ii) **fees are not penalised**: `base_reward + fee ≥ money_in_use`, with the penalty inside `base_reward` only; (iii) the long-term clamp is exactly `max(W, Ml·10/17)` then `min(·, Ml + Ml·7/10)`; (iv) the even-window median is the mean of the two middle values (`get_mid`, a floor-average); (v) windows 100 and 100,000 (D-31: 262,800), surge factor 50 (D-30: 10), maximum block `2M`. | `cryptonote_basic_impl.cpp:83-123`; `blockchain.cpp:1369-1393`, `:4712-4719`, `:4779`; `misc_language.h:51-69`; `cryptonote_config.h:58,62,63` | **CLOSED** |
| **H-4** | **⚠️ `Ml` is unpinned in D-30's prose, and read literally it traps the width.** Monero uses the **floored** long-term median, `Ml_eff = max(300,000, raw median)`, in the clamp (`:4712`, `:4718-4719`) and in the effective median and its surge cap (`:4753`, `:4764`), then floors `M` again (`:4776-4777`). D-30's `M = max(floor, min(max(Ml, Ms), 10·Ml))` and C6 say only "Ml". **`median_sim.py:70` floors it (`Ml = max(ZM, median(...))`), so the simulator is right and the prose is under-specified.** Read literally, with the raw median: if blocks stay light, the long-term median follows them down and the surge cap `10·Ml` drops to the floor, after which **no fee can widen the road**. Measured (prefill on, quiet blocks of one constant weight): a chain averaging **≤ 30,000 B a block (≤ 3.6 payments, ~78,000 payments a month) for ~3 years** loses the surge cap (`10·Ml ≤ 300,000`); at **31,000 B it never does**. Floored: the cap is 3,000,000 B in every case. A launch chain with few users for three years is the ordinary case. | `../bench/fee_model/heiko_ml_trap.py --table`; `median_sim.py:17,70`; `blockchain.cpp:4712,4718-4719,4753,4764,4776-4777` | **OPEN**: **pin `Ml = max(300,000, raw long-term median)` in D-30 C6 and C9, Story 2.6 and Story 1.12's freeze.** It is a fork if two implementations differ |
| **H-5** | **The fee floor formula is read correctly; its rounding is not, and its median is not `M`.** The code (2021 scaling) is `lo = R·3000; lo /= Ml; lo /= Ml; lo −= lo/20; return lo == 0 ? 1 : lo`: **two truncations, `lo − lo/20`, and a minimum of 1**. The comment says `round_up(0.95 · …)`; the code does not, so the two can differ by 1-2 atomic units: irrelevant as an economics figure, **a fork if it were consensus**. And the median it divides by is **`min(effective median, long-term effective median)`** (`:3695`), so option (b)'s floor falls as `1/Ml²`, with the slow long-term median, **not** with the working width M during a surge. | `blockchain.cpp:3629-3650`, `:3695` | rounding **WRONG** as quoted in §7(b); formula **CLOSED** |
| **H-6** | **In Monero the fee floor is mempool policy, not consensus.** `check_fee` has exactly one caller, `tx_pool.cpp:174`, `fee_good = kept_by_block ‖ check_fee(...)`: it decides what a node accepts into its pool and relays. Block validation demands no minimum fee (`validate_miner_transaction` checks the coinbase only). That answers §1's and §7(b)'s `[OPEN]`. Copying Monero exactly makes option (b) **policy**; making it **consensus** is a new rule with the proof-anchoring problem §7(b) names. | `tx_pool.cpp:174`; `blockchain.cpp:3675`, `:1344-1393` | **CLOSED** (the fact); **OPEN** for the founder (which AGC wants) |
| **H-7** ⚠️ *(this file's H-7; [`spike-proof-size.md`](research/spike-proof-size.md) §306 defines a DIFFERENT H-7, the transaction id — D-86 §9)* | **"No rational miner adds it" is Monero's template software, not consensus.** A miner's block template adds a transaction above the median only if the coinbase (penalised reward + fees) does not fall: `coinbase < template_accept_threshold(best_coinbase) → skip`, threshold **1.0**. AGC's block template is built by AGC's node (Tari-derived), not Monero's `tx_pool`. **Story 2.6 must implement the same rule**, or the default builder fills blocks to the ceiling and a pool running it forfeits reward for nothing. | `tx_pool.cpp:1556-1690, 1620-1628`, `:95` (`ACCEPT_THRESHOLD = 1.0f`) | **OPEN**: a requirement on Stories 2.6 and 4.1 |
| **H-8** | **Widening is a coordination outcome, not a per-miner choice.** `Ms`, the median of 100 block weights, leaves 300,000 only if **at least 51 of 100 blocks are strictly above M**, each paying at least the first-step penalty (0.4695 AGC at the tail, 6.883 in year 1) out of its own fees. A lone rational miner never starts it. That supports D-26's "a minority cannot widen" and it means real demand widens the road only if the *fee market* clears that price in a majority of blocks. **I have not simulated a fee market**, and `median_sim.py` has none (it has a 100%-share attacker only: J-1, J-2). | derivation; `median_sim.py` | **OPEN**: analysis owed (Jean's J-1/J-2, Ege) |
| **H-9** | **The options' arithmetic, verified (no option chosen).** **(b)** at `Ml = 300,000`: **19,000 atomic/B at the tail (0.1594 AGC a payment, 170× C1), 278,540 in year 1 (2.3375 AGC, 2,487×)**. **(c)** raising the floor: **3 MB carries 357 payments a block (7.7M a month); a party filling every block imposes 0.20 Mbit/s and 33 GB a year of state at 356 B a payment; 30 MB: 3,574 a block, 2.0 Mbit/s, 334 GB a year.** And at a **3 MB floor the first-step barrier falls to 5.0× C1 at the tail and 73× in year 1** (H-2's row), so (c) also lowers what the fee market must pay to widen from there. Every figure is `[DERIVED]` from §1's inputs. | `heiko_f1.py` §3, §6 | **CLOSED** (arithmetic only) |

**Verdict.** F-1's arithmetic is correct and its mechanism is real: at C1 nothing pays a miner to leave 300,000 B. **What F-1 does not show is that the road can never widen**: the barrier is the price of the first step and it falls as 1/M² (H-2), and nobody has modelled the fee market that would pay it (H-8). **Two things to pin before Story 2.6 and Story 1.12 freeze anything:** `Ml` is the *floored* long-term median (H-4, a real trap if read as written), and every integer form (H-4, H-5). **Two requirements pass down:** the template rule (H-7) and whether the fee floor is policy or consensus (H-6). **Open for the founder: Q-C29. Open for Jean and Ege: the fee-market model (H-8).** Not certified: I-9 stands.

### 5.2 Jean's review, 2026-09-27: D-26 as the yardstick

`[REVIEW]` ⚔️ **I have not found a way to break consensus. I found where the deterrence is nominal, and three numbers on this page that go back to the founder.** The yardstick is D-26 / I-10: *who can make a node more expensive to run, and must they be real usage to do it?*
`JR-n` are my findings; `J-n` are the implementation pass's inputs to me (§5); `H-n` are Heiko's (§5.1). Every figure is produced by [`../bench/fee_model/jean_attacks.py`](../bench/fee_model/jean_attacks.py) (about 5 s; `--poison` about 4 minutes), which shares no code with `model.py` or `median_sim.py`.
Costs are `[DERIVED]` from §1's inputs and D-32; dollars use `archive/experiments/money-flow/cost_1B.py`'s `[ASSUMED]` $0.04 a vCPU-hour and EUR57.30 a month for an unmetered 1 Gbit link; the 0.29 s to prove is Story 2.4's measurement. No AGC node exists: nothing here is a measurement of AGC.
**The fact under every row: AGC has no price at launch, so every AGC-denominated deterrent (the fee, the penalty, C1's f) is nominal until it does.** D-30 item 3 said so; the rest of this page still prices attacks in AGC. The costs that are real from day one are **hashrate (merge-mined, close to free), bandwidth, and proving CPU ($3.2e-06 a payment)**.
Statuses: **CLOSED** (settled by arithmetic) · **OPEN** (a decision or analysis owed) · **SENDS-THE-NUMBERS-BACK** (a figure on this page or in a decision needs the founder's eyes again).

| # | attack / finding | cost to the attacker vs cost imposed | status |
|---|---|---|---|
| **JR-1** | **I-10's own floor is a cost anyone can impose for free, and I-10 does not say so.** At the floor width (C3, 300,000 B) **a miner raises node cost at zero net cost (F-3), a non-miner at 24 AGC a day (0.0056% of a tail day's issuance)**: 0.02 Mbit/s, 3.3 GB a year of state at 356 B a payment, 35 verifications a block, 10 s of wallet scan a day. That is the standing baseline. Taken literally ("grows only when real people use AGC") I-10 fails on day 1 against its own floor. Constants, for the record: C1 is the price (JR-2, JR-5); C2 and C10 are bounds (JR-8, JR-11); C3 is this row; C4-C5 (JR-6, JR-7); C6-C7 set the rate (JR-8); C8 (JR-12); C9 (JR-3); C11 (JR-2). | free, or 24 AGC a day, against 0.02 Mbit/s and 3.3 GB a year on every node | **OPEN**: state the baseline in I-10 as an accepted fixed cost that does not grow with use |
| **JR-2** | **Above the crossover M\* the penalty no longer protects the road, and D-30 item 2's "a minority miner cannot move the width at all" holds only below it.** Attack: **no hashrate, only fee-paying traffic.** A rational miner takes `x` above `M` while `112·x > R·(x/M)²`, that is `x* = 112·M²/R`. Below **M\* = √(R·t/112) = 6.71 MB at the tail, 25.67 MB at year-1 rewards** not one 8,392 B payment above `M` pays (F-1, H-2). Above it every rational miner includes floor-fee payments beyond `M`, and **the median moves by g = 56·M/R per 100-block window: 0.06% (a 154-day doubling) at 6.7 MB, 0.28% (34 d) at 30 MB, 0.93% (10 d) at 100 MB, 2.5% (3.9 d) at 268 MB** at the tail; at year-1 rewards 589 d at 25.7 MB and 151 d at 100 MB. Only the long-term clamp bounds it (JR-8). **Decoupling:** a majority forfeits rewards to cross M\* (D-30 prices that), then need not stay: a funded non-miner holds the road open, and D-30's and D-31's worst-case tables assume the attacker keeps the majority. The mechanism that stalls real demand (F-1) protects the low road, and stops protecting it above M\*. | holding the width: **`M·112·720` a day: 541 AGC (0.125% of a tail day's issuance) at 6.7 MB, 2,419 (0.56%) at 30 MB, 8,064 (1.9%) at 100 MB, 21,612 (5.0%) at 268 MB**, against, at width `2M`, **0.9-36 Mbit/s, 149-5,976 GB a year of state, 7-283 minutes a day of wallet scan** on every node and wallet. Real use does the same for free | **SENDS-THE-NUMBERS-BACK** (D-30 item 2; D-26 for minorities); **OPEN**: whether 112 atomic/B is "expensive" at those widths (JR-5) |
| **JR-3** | **H-4 as an attack: the un-pinned `Ml` is a poison pill a majority can swallow for free.** A >50% miner mines **empty blocks** (free; the fee it forgoes is worthless before AGC has a price). If `Ml` is the *raw* long-term median the entries follow the blocks down: **after 3.5 years of empty blocks the long-term median is 12,387 B and **the surge cap `10·Ml` is at or below the floor from year 2.50**.** Then the attacker leaves and honest full blocks arrive: the cap recovers only after a further **1.00 year** (the clamp is 1.7× per half-window). For that whole span **no fee can widen the road**, and the attacker's cost was nothing. With the floored `Ml` (Monero, and `median_sim.py:70`) none of it happens. | free, against a road stuck at the floor for ~2 years | **OPEN**: pin `Ml = max(300,000, raw long-term median)` in D-30 C6 and C9 (H-4); with the pin this row closes |
| **JR-4** | **The default block template is the consensus for the first years, and it is the same decision as Q-C29.** H-7: a rational template never widens (F-1). At launch AGC has no price, so a miner does not optimise AGC and follows whatever his node builds. If the default fills blocks to `2M` (a bug, or a "be generous" setting) and ≥ 51 of 100 blocks come from default-following miners, **the median widens with no attacker at all**: a spammer needs only floor-fee payments, and the miners forfeit rewards they do not value. If the default is rational, the road stays at 300,000 B. **F-1 and H-7 are one decision seen from two sides.** P2Pool (D-28) does not choose transactions for an aux chain, so every AGC block's contents come from the finder's own AGC node and the default reaches every pool member. | floor-fee payments (worthless coins) against a road that widens or does not by a default nobody has specified | **OPEN**: decide Q-C29 **together with** the template default; requirement on Stories 2.6 and 4.1: the default template implements Monero's rule (threshold 1.0, `tx_pool.cpp:1626`), a test proves it, and a change to it is a consensus-adjacent change |
| **JR-5** | **"Still expensive" has no yardstick, and C1's f = 10% is the price at the ceiling, not at any width the chain will occupy for ~5 years.** C1 prices a full-`M` day at **0.0056% of a tail day's issuance at 300 KB (24.2 AGC), 0.19% at 10 MB, 0.56% at 30 MB, 1.9% at 100 MB, 10% at the ceiling**. A Monero-style floor prices it at **0.95·3000/M whatever the reward: 0.95% at 300 KB (4,104 AGC), 0.285% at 1 MB**, falling as 1/M; **the two meet at M = 3.91 MB**, and below that a Monero-style floor is dearer (170× at 300 KB). Candidate yardsticks, none chosen: (i) the share of a day's issuance at the *working* width; (ii) attacker spend per unit of node cost imposed; (iii) dollars, once AGC has a price (none at launch). | 24.2 AGC a floor-width day against a network's whole capacity: what a competitor pays to monopolise 36 payments a block | **SENDS-THE-NUMBERS-BACK** (C1's justification; F-2); **OPEN**: The founder's yardstick |
| **JR-6** | **J-1, the minority's lucky window: bounded and transient.** The page's binomial figures reproduce (45%: 13.5% of windows hold ≥ 51 of 100; 40%: 1.7%; 49%: 38.2%). **But the even-window median is the mean of the middle two, so 50 wide blocks already move `Ms` by half the gap: P(≥ 50) is 18.3% at 45%, 2.7% at 40%, 46.0% at 49%.** Cost: 51 blocks each forfeit `R·g²`: **306 AGC at g = 0.1 (tail), 30,600 at g = 1 (448,596 at year-1 rewards)**. Gain: `Ms` up by `g` until honest blocks refill the 100-block window (~3.3 h), at most `100·g·M` extra bytes once (30 MB at M = 300,000, g = 1). The long-term median needs 131,400 entries; a minority cannot move it. | 306-30,600 AGC (tail) per event against ≤ 30 MB once, for ~3 hours | **CLOSED** below M\*; above it moot (JR-2: fees do it) |
| **JR-7** | **J-2, the majority: F-4's "a 51% miner is ~2× slower on the long window" is not supported.** The short window: a 51% miner holds ≥ 51 of 100 blocks in **54.0%** of windows (≥ 50: 61.8%; 55%: 81.7%; 60%: 97.3%). **The long window needs only more than half of its 262,800 entries: 51% is +10.3σ**, and each of his entries is clamped at `1.7·Ml` whatever `M` is (his block may be `2M ≥ 2·Ml > 1.7·Ml`), so his long-term growth is a 100% miner's: **1.7× per half-window**. What differs is his bill: when the short median is low his wide block pays a 49% reward penalty. `[DERIVED]`, not simulated: `median_sim.py` has no share parameter. **D-31's table (100%) is the 51% table.** | forfeited reward (nominal before AGC has a price) against the same growth as 100% | **SENDS-THE-NUMBERS-BACK** (F-4, §4.4's majority rows); **OPEN**: a share parameter in `median_sim.py` |
| **JR-8** | **The growth schedule is 1.7× per 182.5 days and no fee changes it.** It is the attack schedule and the demand schedule at once. The surge cap `10·Ml` by year: **day 1 3.0 MB (7.7M wallets at one payment a month; D-30's "~8M"), 0.5 y 4.05 MB (10.4M), 1 y 6.0 MB (15.4M), 2 y 15.4 MB (39.6M), 3 y 43.1 MB (111M), 4 y 123 MB (318M), 5 y 356 MB (916M), 5.5 y the ceiling.** The first half-window gives ×1.35, not ×1.7, because an even window's median averages the middle pair. D-30 said "~1.7× per couple of months": that was the 100,000-block window; D-31's 262,800 makes it six months. | none: a property of C4-C7 | **CLOSED** (arithmetic); note for the founder: this is the throughput promise D-31 buys |
| **JR-9** | **J-3, the junk-proof flood: I-10 fails as written until the defence exists.** Cheapest attack: a valid proof with **one scalar mutated**. It decodes (~0.5 ms) and fails verify (~5.9 ms), with any public inputs the sender likes (a fresh nullifier, a current root, a fee above the floor): every cheap pre-check tests only what the sender chose, and the fee is unbacked. **One victim core absorbs 156 junk payments a second = 10.5 Mbit/s; a 4-core hobbyist box 42 Mbit/s; one EUR57 1 Gbit server saturates 24 of them; 1,000 nodes need 42 Gbit/s.** Junk is not relayed, so there is no amplification: the cost scales with the victims. **A valid spam payment** costs its sender 0.29 s of proving ($3.2e-06) and each node $7.1e-08 to verify (×1,000 nodes = $7.1e-05); filling the ceiling needs ~155 cores proving. | attacker $7.6e-07 a junk payment at AWS egress, $8.4e-08 at $10/TB, **$1.6e-09 on an unmetered link**, against $7.1e-08 of victim CPU: **10.6×, 1.2×, and 0.02× the victim's cost** | **OPEN**: Stories 2.6 and 2.9. **The defence must guarantee:** (1) a per-peer and a global verification budget, new peers on a small quota; (2) the cost of a bad proof is charged to the *connection* (score, disconnect), never to a payment id; (3) block validation never waits on the mempool's budget; (4) the node's own wallet's sends are exempt; (5) the default budget is one a hobbyist box cannot exceed by construction |
| **JR-10** | **J-4, the wallet-scan externality: I-10 passes for nodes and fails for the people it exists to protect.** Every scanning wallet tests every payment (D-32: 253-370 µs). Seconds a day per wallet at 370 µs: **10 at 300 KB, 95 at 3 MB, 190 (3.2 min) at 6 MB (D-30's day-1 majority case), 2,698 (45 min) at 85 MB (D-30's year-1 case), 17,043 (4.7 h) at the ceiling.** A spammer at the floor fee makes every wallet pay. D-26 is worded for nodes ("run a node", "store, download or verify"); a phone is not a node. Mitigations live outside this page (delegated scanning is Q-C28 and has its own leak). | a floor fee per payment against `wallets × 370 µs` per payment | **OPEN**: The founder: does I-10 cover wallets? (it is JR-2's regime: the width moves the cost) |
| **JR-11** | **J-6, peaks: real usage, so D-26 allows it; the Ask First is met on the mean, not at a peak.** The 1B-wallet average block is **72% of the ceiling**, so the ceiling carries a sustained **1.38×** the mean: a 2 h peak at 2× backs up **14.4 GB (1.72M payments) and drains 3.2 h after it ends; a 6 h peak at 2×: 43 GB (5.15M payments), 9.7 h.** At that scale `2M` exceeds the ceiling, so the ceiling binds. A 43 GB backlog is beyond any hobbyist's mempool; nodes must drop by fee density, and the mempool limit is unspecified (Monero's is 3 days at 300 KB). | none: honest demand | **CLOSED** with numbers; **OPEN**: a mempool limit (Story 2.6) |
| **JR-12** | **J-7, the prefill: the floor is the day-1 majority exposure, so option (c) multiplies it.** The prefill is floor-sized and `Ml` is floored, so `10·floor` is the launch-era surge cap. D-30 accepted a day-1 majority forcing **6 MB blocks, 67 GB a year of pruned state at 356 B** (54 GB at 288 B). **At a 3 MB floor that is 60 MB blocks and 669 GB a year; at 30 MB the ceiling (537 MB blocks) on day 1, ~6 TB a year.** Option (b), a consensus fee floor, does not change it: a majority pays its own fees. The prefill also holds the long window at the floor for the first half-year (JR-8). | a majority's forfeited reward against ×10 the state per 10× of floor | **OPEN**: an input to Q-C29 option (c), not a decision |
| **JR-13** | **F-3, the self-dealing miner, agreed.** Net cost 0 up to `M`. Above `M\*` it is JR-2's regime: he recovers his own fee and pays only `R·(x/M)²`, which is small there. F-6's "a junk proof is free and never reaches a block" is true and understates: it never reaches a block, and its cost lands on verifiers (JR-9). | | **CLOSED** (F-3); F-6 **corrected** by JR-9 |

**Verdict.** **No consensus break found. Three figures go back to the founder:** (1) D-30 item 2 and D-26's claim for minorities hold only below M\* = 6.71 MB at the tail (25.67 MB at year-1 rewards); above it floor-fee traffic widens the road and the price of holding it open is 0.125-5.0% of a day's issuance (JR-2); (2) C1's f = 10% is a ceiling-day price and the effective f at any width the chain occupies for five years is 0.006-0.6% (JR-5); (3) F-4's "51% is ~2× slower" is wrong: 51% grows the long window as fast as 100% (JR-7).
**Two decisions:** the default block template, together with Q-C29 (JR-4); whether I-10 covers wallets (JR-10). **Requirements to pass down:** the junk-proof defence list (JR-9), the `Ml` pin (H-4, JR-3), a mempool limit (JR-11). **Owed:** a share parameter and a fee-market model in `median_sim.py` (JR-7; Heiko's H-8). Not certified: I have not found a way in, and that is not the same as safe.

### 5.3 the founder's decision on Q-C29, 2026-09-27 (D-34), row by row

Heiko, Jean and Ege met on F-1 and proposed option (d) together; the founder accepted it with its conditions. The rows above keep their reviewers' words; this is where each now stands.

| row | now | how |
|---|---|---|
| **F-1**, H-1, H-2, H-9 | **CLOSED** by D-34 | the penalty is in fees; floor-fee demand widens to ~1.5 M (`penalty_in_fees.py` §2); the record of the old rule stays above |
| **H-4**, **JR-3** | **CLOSED** by D-34 (i) | `Ml` = max(300,000, raw long-term median), C9 |
| **H-7**, **JR-4** | **passed down** by D-34 (ii) | the default template is rational (threshold 1.0) with a test: Stories 2.6 and 4.1 |
| **JR-1** | **CLOSED** by D-34 (iii) | I-10 states the baseline: up to 3 MB anyone can impose; beyond it, sustained paid use (`design.md` §10) |
| **JR-2** | **accepted** by D-34 items 4-5 | ⚠️ *(the 241.9 AGC a day to hold is a NON-miner's floor-fee figure; a majority's own payments hold the cap for 0 AGC, §4.4, Story 17.10)* a non-miner can widen from day 1; to hold 3 MB costs 241.9 AGC a day, and reaching the ceiling takes 5.5 years of unbroken payment. The majority's price falls to the burned `P` |
| **H-8** | **run 2026-11-21 (Story 17.10)**, on the code's rule: `h8_sim.py`, §4.4. (A fee market with honest demand is still not modelled.) | a fee-market simulation with a share parameter, before Story 1.12's freeze |
| **JR-12** | **moot** | it was an input to option (c), which was not chosen |
| H-5, H-6 | **moot for AGC's rule** | they read Monero's fee *floor*, option (b), which was not chosen; C1 is consensus in AGC (the fee is inside the proof) |
| **F-2**, **JR-5** | **ACCEPTED** by D-35 item 1 | 112/B meets K-3; the yardstick is attacker spend per unit of node cost, over time |
| **F-4**, **JR-7** | **ACCEPTED** by D-35 item 2 | surge 10 stands; D-31's worst-case table is the 51% table |
| **JR-10** | **routed** by D-35 item 3 | to Q-C28 (Story 3.2); I-10 stays about nodes |
| **F-5**, **JR-11** | **passed down** (D-35) | the exact prefill and a mempool limit: Story 2.6 |
| **JR-9** | **passed down** (D-35); ✅ **the floor is BUILT in Story 2.6d** | the junk-proof defence: its floor shipped with the cutover story (Jean's requirement, D-41), `node/base_layer/core/src/agc_service/junk_defence.rs` and `AgcMempool::submit_from`: cheap checks first, then a per-peer and a global verification budget (a new peer on a small quota; the global ceiling is half a core, pinned by a `const` assertion), a failed proof scored to the *connection* and never to the payment, the fourth bad proof dropping and banning the peer, the node's own wallet exempt, block validation never waiting on it. ⚠️ The numbers are placeholders; **Story 2.9 tests and extends it**, and the floor is not wired to the p2p receive path until the live cutover wiring lands (see Story 2.6d's spec) |
| F-3, F-6, JR-6, JR-8, JR-13 | **CLOSED** | by arithmetic, as their rows say |

✅ **Every §5 finding is closed, accepted, routed or passed down (D-34, D-35). Story 1.7 is done.** The figures on this page were to be recomputed at 6,920 B at Story 1.12's freeze (D-35 item 4); that basis is history, and §9 is the 778 B recomputation.

### Open inputs for Jean, from the review pass

The review pass on this story (four context-free reviewers over the diff) raised these. **None is a finding and none is Jean's**; each is either an analysis this page has not done or a claim it states more firmly than it has
shown. They are here so that Jean's review starts from them, not from a clean page.

| # | input | why it matters |
|---|---|---|
| J-1 | **A minority miner and the 100-block window.** "Under half cannot widen" is true of the long-run share, not of a window: at 45% a miner holds more than half of a given 100 blocks 13.5% of the time (40%: 1.7%; 49%: 38%). Does a lucky window move Ms, and through `M = max(Ml, Ms)` M itself, even briefly? What does the wide block cost then? | D-26 says the rule "passes against every minority"; §4.3's net cost assumes M cannot move. **Jean, 2026-09-27: JR-6 (closed).** |
| J-2 | **The attacker is modelled at 100% share only** (`median_sim.py` has no share parameter). "A 51% miner is ~2× slower" is an argument, not a run. A share model needs an order-statistic structure: with honest blocks mixed in, the long-term weights are no longer non-decreasing and the median can no longer be read by position. | F-4's surge trade and the "majority miner" rows of §2.3 and §4.4 are all at 100%. **Jean, 2026-09-27: JR-7 (sends the numbers back).** |
| J-3 | **The junk-proof flood has no row and no number.** A free 8 KB blob costs each node ~5.9 ms of one core (~170 a core-second) and the sender nothing (§4.5). That is an I-10 failure if it is sustained, and the defence (peer scoring, Stories 2.6 and 2.9) is unbuilt. | The old draft named it "the first thing for Jean to attack". **Jean, 2026-09-27: JR-9 (open: Stories 2.6, 2.9).** |
| J-4 | **The wallet-scan externality.** Every wallet pays 253-370 µs per transaction and the spammer pays nothing for it (Q-C28). Fails D-26's test as written, and F-1…F-6 have no row for it. | Real people bear a cost a spammer sets. **Jean, 2026-09-27: JR-10 (open: The founder).** |
| J-5 | **"Expensive" has no yardstick.** F-2 hands K-3's test to the founder, but no attacker budget, no comparison to what spamming Monero or Zcash costs, and no price of displacing a given share of honest capacity is given. | K-3 cannot be checked against nothing. **Jean, 2026-09-27: JR-5 (open: The founder).** |
| J-6 | **Peaks.** The 1B-wallet load is an average (72% of the ceiling). A daily or seasonal peak of 2-3× exceeds it, and only a one-block backlog is analysed. | The Ask First is about carrying that load. **Jean, 2026-09-27: JR-11 (closed).** |
| J-7 | **The prefill holds the long window at 300,000 B for about half a year** even if F-1 is solved (`C8`), and Q-C29's options do not say how each interacts with it. | Option (b)-(d) timing. **Jean, 2026-09-27: JR-12 (open: Q-C29).** |

## 6. What Story 6.3 tests, and where a defect goes

Story 6.3 runs a real spam campaign against these predictions (`model.py`, `median_sim.py`):

1. **A floor block of 35 payments costs 0.0329 AGC; a day of them 23.7 AGC.** A cheaper measured cost is a defect against this story.
2. **There is no transaction cheaper than 8,392 B (or 7,176-8,008 B on the payment circuit), and a spend costs 939,904 atomic units at the floor.** A cheaper valid shape is a defect against this story.
3. **A self-dealing miner recovers its fees up to M and pays the penalty above it** (0.0297 AGC for the 36th transaction, at the tail). Confirm spam is not *profitable* for it; escalate if it is.
4. **Under honest load paying the floor fee (no bidding above it), no block exceeds M** (F-1): the median stays at 300,000 B. This is a prediction of *failure*: measuring it confirms Q-C29. **If payers bid** (§4.2), record the clearing fee at which the first block above M appears: it is the price of widening.
5. **Honest payments during a run** pay the clearing price; measure the confirmation time and the fee they paid.

**If Story 6.3's measurement comes in below any of these, the defect is recorded in the log below against Story 1.7, not absorbed into Story 6.3.**

| date | prediction | measured | machine, load, duration | recorded by |
|---|---|---|---|---|
| | | | | |

## 7. For the founder

**Decided and standing:** D-25 (112 atomic units a byte, a fixed constant; f = 10%; the median width rule under 2²⁹ B), D-30 (the numbers), D-31 (the one-year window; the lean node). Nothing in `economy.md`'s design is changed (its header and §6 now point at these numbers).

1. ✅ **CLOSED 2026-09-27 by D-34: option (d), the penalty in fees** (§5.3). *As it stood:* **Q-C29 (F-1), before the constants freeze:** does the fixed 112 atomic/B let the median ever widen for real demand? If not, the chain carries at most 35 payments a block until a hard fork, which is option C that D-25
   rejected ("whoever schedules that fork holds a valve on throughput") reached by accident, and it cannot carry the 1B-wallet load (this story's Ask First). None of the options is recommended here; Jean, Heiko and Ege
   have not seen it:
   - **(a) Accept** a floor-pinned chain and a hard fork to widen it.
   - **(b) Take Monero's own floor**, `round_up(0.95 × R × 3000 / M²)` a byte, enforced by every node. It makes widening pay for the miner and falls as 1/M², but it **reopens D-25 item 1** and a payment then costs
     **0.159 AGC at the tail and 2.34 AGC in year 1** at a 300 KB width (0.0016 / 0.023 AGC at 3 MB), highest at launch when the reward is highest. It also adds consensus arithmetic to audit (I-9) and gives up the scale-free, tail-anchored constant; and because the fee sits inside the proof (`economy.md` §6) while a proof
     anchors to a root up to 100 blocks old (D-18), a floor that moves with M and R can rise between a wallet proving and a node checking, so it needs a rule for which value binds (whether Monero's is consensus or only mempool
     policy is `[OPEN]`).
   - **(c) Raise the floor** (a genesis constant, C3): 3 MB carries 357 tx a block (~7.7M wallets at one payment a month); a party filling every block at F imposes at most 0.2 Mbit/s and 33 GB a year of state on a
     full node at 3 MB, 2 Mbit/s and 334 GB at 30 MB (`model.py` §8), and every miner can do it at no net cost, which is D-26's test to apply. The floor stays low only if the median can widen from it.
   - **(d)** Something Jean, Heiko or Ege propose.
2. **f:** 10% (recommended, decided). It moves the price linearly: 1% is 11 atomic/B, 100% is 1,118.
3. **Whether K-3 is met at the working width** (F-2): a floor-width day costs 23.7 AGC.
4. **The surge factor** (F-4): 10 is decided; 5-50 is the range.

## 8. Reproduce

```
python3 bench/fee_model/model.py                       # every table above, except §4.4a's; §12 asserts the figures quoted here and the story's two matrix rows
python3 bench/fee_model/median_sim.py --check          # asserts §4.4a's, F-4's and F-5's figures and D-31's table (within 5%), then §9's 778 B figures; ~40 s
python3 bench/fee_model/basis_778.py                   # §9: the derivation, the I-10 table, the junk-defence check, the code constants, and that §9 quotes the model
python3 bench/fee_model/basis_778.py --mutants         # §9: C1, the ceiling, the floor and the payment size each changed by one unit go RED; ~30 s
python3 bench/fee_model/median_sim.py 10               # §4.4a: surge 10, both attacker paths (D-30's rule; §4.4 is h8_sim.py)
python3 bench/fee_model/median_sim.py 5 20 50          # the surge sensitivity
python3 bench/fee_model/median_sim.py 3 --basis778 --years 6.5   # §9: surge 3, the code's since Story 17.28 (the ceiling at block 2,890,802, 5.5 years)
python3 bench/fee_model/median_sim.py --no-prefill 10 --years 0.02    # the prefill removed
python3 bench/fee_model/median_sim.py --median lower --state 288 10   # D-31's own convention and 288 B
```

## 9. The 778 B payment (Story 14.2, D-234 §5, DW-710)

`[CANDIDATE]` · `[DERIVED]` by [`../bench/fee_model/basis_778.py`](../bench/fee_model/basis_778.py) (`model.py` §13 runs it), and every figure below is looked up in this section by that script, so a drifted figure fails there. Nothing here clears I-9, and nothing is a genesis constant until Story 1.12 freezes it.

**What changed and what did not.** D-25's formula is kept: `C1 = round(f × 600 AGC × 10⁹ ÷ ceiling)`, f = 10%. Only the bytes of a payment moved (D-234 §2: 32 + 32 + 32 + 32 + 4 + 2 + 2 + 8 + 8 + 32 + 40 + 1 + 40 + 1 + 512 = **778 B**, against 6,920 B). Fees and block width are per byte, while verification and kept state are per payment, so the constants follow the size and the saving goes to node operators (D-234 §5). Fees are not cut.

| | constant | 6,920 B (the code today) | **778 B (Story 14.2)** | how |
|---|---|---|---|---|
| C2 | block ceiling | 2²⁹ B | **2²⁶ = 67,108,864 B** | the 1B-wallet block is 46,296 × 778 B = **36.0 MB**, so at 72% the ceiling must reach **50.0 MB**; the smallest power of two is 2²⁶, which carries it at **53.7%** (2²⁵ would be **107%**: too small) |
| C1 | fee per byte | 112 | **894** atomic units | `round(0.1 × 600 × 10⁹ ÷ 67,108,864)` |
| | a payment | 0.000775 AGC | **695,532 atomic units = 0.000696 AGC** | 894 × 778; one epoch's demurrage on **0.139** AGC |
| C3 | penalty-free floor | 300,000 B (43 payments) | **27,230 B** | the same 35 payments × 778 B |
| C11 | `WIDTH_PENALTY_C1` | 112 | **894** | numerically C1 (`lib.rs`); `C1·d²` stays under 2⁶² (d ≤ M ≤ 2²⁶), far inside `u128` |
| | surge cap `SURGE_FACTOR·Ml` at the floor | 3,000,000 B at 10 (D-30) | **81,690 B at 3** (Story 17.28, D-919 item 1; 272,300 B at 10) | C7 × C3; C4-C10 are byte-free and do not move; a block at the surge cap weighs at most 163,380 B |

**The 10% is unchanged.** A ceiling-day still pays 43,197 AGC, 10% of a tail day (today 43,293: the 0.22% is C1's rounding).

⭐ **At the 60 s block (Story 1.25, D-805, D-815 §1).** Every per-block figure re-derived, every per-day figure kept: the tail per block halves (300 AGC), so
the ceiling halves with it, to **2²⁵ = 33,554,432 B**, and `C1 = round(0.1 × 300 AGC × 10⁹ ÷ 2²⁵)` is **still 894**: nobody's fee moves. The 1B-wallet block
is now 23,148 × 778 B = **18.0 MB**, which at 72 % needs **25.0 MB**, so 2²⁵ carries it at **53.7%** and half of it would be **107%**. A ceiling block holds
**43,129** payments (86,258 at 120 s), twice as many blocks a day, so the ceiling-day row of the table below is the same per day at both targets (3.2 cores,
46.5 GB, 43,197 AGC, 930 AGC a GB). ⛔ **The floor STAYS 27,230 B a block, a named exception to D-805 §3** (`M3_BLOCK_FLOOR_BYTES`, 32,768 B since D-846 (16,384 B before), cannot exceed a halved
floor of 13,615 B): **its cost, stated**, is that a hobbyist's penalty-free day doubles, to **37.7** MB of kept state and **35.1** AGC at full floor blocks
(18.8 MB and 17.5 AGC at 120 s), and that a sustained majority reaches the ceiling one doubling sooner, at block 2,102,405, **4.0 years** (5.0 at 120 s;
`reference/phase1-math/tests/fee_model.rs`), at the factor 10; at 3 (Story 17.28) it is block 2,890,802, **5.5 years**. The windows keep their wall-clock length: C4 = **200** blocks, C5 = **525,600**. Kept state a payment was
**measured at 708.1 B** (2026-11-14, DW-803 closed), under the 748 B the rows below assume, so every kept-state figure in them is an upper bound. *(Story 17.11, 2026-12-09: this holds for the engine's own 708.1 B only; the live figure is 1,111 B, above the 748 B, so for sizing a disk the rows are low: see the measured-kept-bytes block below.)*

📐 **Measured kept bytes (Story 4.8 L1, applied by Story 17.11, 2026-12-09) `[MEASURED]` `[CANDIDATE]`:** what was measured is ten real `agc_node` on two machines (main and server), 10,060 payments in 1,000 blocks against a control run of empty blocks, on a young chain of 22,728 notes, on the **778 B** payment, per payment per node (`testnet/results/story-4-8/L1-kept-bytes-20261120.md`). **A pruned node keeps about 1,111 B a payment**: 297.8 B of kept block file (the 298 B above) plus 813 B of LMDB pages in use (the 4 KiB-page overhead of tables with random keys: nullifiers and tags). **An archive node keeps about 5,528 B**: 777.6 B of block file plus 3,893 B of the note undo journal (a local policy that no rule requires below the rewind floor). The **708.1 B above is the engine's own bytes measured in process** (`prune_measure_steady_state_bytes_per_payment`); both are true and they count different things, and **the figure for sizing a disk is the live one**. So the sentence above, "every kept-state figure in them is an upper bound", is **false for the live figure**: 1,111 B is above the 748 B the rows assume, and for a disk it is the rows that are low. `[DERIVED]`, from these figures: a floor day (35 payments a block, 1,440 blocks: 50,400 payments) keeps 37.7 MB at 748 B and **56.0 MB** at 1,111 B (278.6 MB on an archive node); a ceiling day (43,129 payments a block: 62,105,760 payments) keeps 46.5 GB at 748 B and **69.0 GB** at 1,111 B (343.3 GB archive); the AGC a ceiling day pays per GB kept falls from 930 to **626** (930 × 748 ÷ 1,111). Since Story 24.7a the payment is **751 B** (793 B with two inputs) and the kept file holds its statement; **none of this was re-measured on the pair-key layout**, and Story 4.8's L1 harness is the tool to do it (DW-1689). The rows below keep their 748 B basis because `bench/fee_model/basis_778.py` looks them up; read them with this block.

**The two-input payment (Story 14.8a, D-234 §3, D-813):** the same formula on its own bytes, 894 × 822 = **734,868** atomic units (0.000735 AGC) at the floor; no constant is added or moved. Merging two notes this way saves 656,196 atomic units against two one-input payments.

**I-10 in numbers (DW-710).** What the same AGC a day buys a node at the ceiling, `[DERIVED]` from `bench/plonk_spike/results/spam_model.txt` (which the script reproduces for its `bb today` and `PLONK fixed` rows) and these constants. Kept state is 874 B a payment today (`design.md` §3.3a) and **748 B** on the new layout (874 − the 126 B the statement trims remove, D-234 §1; `[ASSUMED]` that they come off kept state one for one, and the 128 B stored twice is not taken). ⭐ **Measured 2026-11-14 (D-815 §6, DW-803 closed): 708.1 B a payment** pruned on the 778 B layout (engine rows 410.1 + kept files 298.0, `prune_measure_steady_state_bytes_per_payment`), so every kept-state figure below that uses 748 B is an upper bound. ⚠️ (Story 17.11, 2026-12-09: false for the live figure of 1,111 B, which is above 748 B; see the measured-kept-bytes block above.) Verification is 3.5 ms on `bb` and 4.5 ms on PLONK (the midpoints of 3.0-4.0 and 4.1-5.3 ms, `[MEASURED]`, the values `spam_model.txt` implies).

| path | payments a floor block | payments a ceiling block | cores to verify | kept state a day | AGC a ceiling day | AGC per GB kept | AGC per core-day |
|---|---|---|---|---|---|---|---|
| `bb` today (6,920 B, 112, 2²⁹) | 43 | 77,582 | 2.3 | 48.8 GB | 43,293 | 887 | 19,133 |
| PLONK 904 B at today's constants (DW-710's row) | 331 | 593,883 | 22.3 | 373.7 GB | 43,293 | 116 | 1,944 |
| **778 B at today's constants** (the interim DW-710 warns of) | 385 | 690,065 | 25.9 | 371.6 GB | 43,293 | 116 | 1,673 |
| **778 B at Story 14.2's constants** | **35** | **86,258** | **3.2** | **46.5 GB** | **43,197** | **930** | **13,354** |

**The new row is no worse than DW-710's table on any column** (payments, cores and kept state are far below its PLONK rows: **8.0×** fewer payments than the 690,065 above, and a day's spam at the floor leaves 18.8 MB of state against 27.1 MB today). **Against `bb` today it is mixed, and this page says so:** 11.2% more payments fit a ceiling block, kept state a day is 4.8% lower, but **cores at the ceiling are 43% higher (3.2 against 2.3)** because a PLONK verify costs 1.29× a `bb` one. Priced per unit of node cost (D-35's yardstick), a spammer pays **5% more per GB kept and 30% less per core-day** than today. At Story 14.5's 10 ms verify gate the ceiling needs **7.2 cores**. Each is a fixed cost to every node that a spammer can impose only by paying the AGC above, so I-10 holds in the sense D-34 (iii) states it, but the CPU column is the one the room should look at (DW-800).

**A hobbyist's day at the floor width** (the working width, `§4.2`): 35 payments a block cost **17.5 AGC** a day (today 24.2 at 112 × 300,000 B × 720) and leave 18.8 MB of state (today 27.1 MB). The ceiling carries a sustained **1.86×** the 1B-wallet mean (the 8,392 B basis above gave 1.38×).

**The median parameters, re-checked** (`median_sim.py --check`, `--basis778`; `penalty_in_fees.py --basis778`; `jean_attacks.py --basis778`). Every one is a count of blocks, a ratio or a formula, not a byte figure, except the floor and the ceiling:

| parameter | verdict | why |
|---|---|---|
| surge factor C7 = 3 (10 until Story 17.28) | **lowered to 3 by Story 17.28 (D-919 item 1, B3 (b)); its cost is §4.4's, not a forfeited reward** | at 3, day 1: an 81,690 B median, 163,380 B blocks of 210 payments of 778 B (217 of 751 B); at 10 it was a 272,300 B median, 544,600 B blocks of 700 payments; ⚠️ **the "6.33M AGC of forfeited reward" this row once quoted priced D-30's rule, which the code does not enforce: on D-34's rule a majority reaches the cap in 401 blocks for 36.5 AGC and holds it for nothing (§4.4, Story 17.10, DW-869)**. Surge 5 reaches the ceiling in 5.5 years, surge 20 in 4.0, surge 50 in 3.5 at 120 s and 2^26 B (at 60 s and 2^25 B, `median_sim.py --check`: 5.0, 3.5 and 2.5 years, and 1.76M AGC on the cheap path) |
| windows C4 = 100, C5 = 262,800 | **unchanged** | block counts (200 and 525,600 at 60 s: the same wall time). The growth schedule is still 1.7× per 182.5 days (JR-8) |
| ceiling reached by a sustained majority | **moves from 4.5 to 5.0 years** (block 1,314,003) at 120 s; **4.0 years at 60 s** (block 2,102,405, Story 1.25) at the factor 10; ⭐ **5.5 years at the factor 3** (block 2,890,802, Story 17.28, `median_sim.py --check`) | the floor is 11× lower and the ceiling 8× lower, so the climb is longer. 📐 *2026-12-09, Story 17.11: this row is the climb of the LONG median to the 2^25 B ceiling on the growth schedule; the surge cap (10 × the long median, 272,300 B at the floor; 3 × and 81,690 B since Story 17.28) is reached in hours by a majority that fills its own blocks, as §4.4 shows.* |
| prefill C8 | **unchanged in kind** | both windows start full of 27,230 B entries; without it the ceiling is reached at block 540 (18 hours) at 120 s and 355 (about 6 hours) at 60 s, against 359; at `SURGE_FACTOR` 3 (Story 17.28) at block **1,051** (about 17.5 hours; `median_sim.py --check`, `fee_model.rs`) |
| floor C3 | **27,230 B, and it has no slack** | 35 payments fill it exactly, so a block that also carries a coinbase and a header is a few bytes over M and pays `C1·d²/M` (a few thousand atomic units, negligible but not zero). Recorded as DW-801; the figure is D-234 §5's and is not changed here |
| width penalty C11 | **unchanged** | `P ≤ C1·(W − M)` holds at 894 (`penalty_in_fees.py --basis778`: a rational miner fills to 1.514 M, the surge cap is reached from the floor in 304 blocks = 10.1 hours, holding the surge cap for a day costs 175.3 AGC: that is honest floor-fee demand; a majority's own payments are priced in §4.4: 36.5 AGC and 401 blocks to the cap, nothing to hold it) |
| JR-2 crossover `M*` | **moves down, in proportion** | √(R·t/C1) = 0.72 MB at the tail and 2.77 MB in year 1, against 6.71 and 25.67 MB: about 1.1% of the ceiling, against 1.25% |

📐 **Story 17.10's result, carried here (Story 17.11, 2026-12-09; the derivation is §4.4, `[DERIVED]`, nothing measured on AGC).** A majority that fills its own blocks reaches the surge cap (10 × the long median, 272,300 B at the floor) in 401 blocks (6.7 hours) for 36.5 AGC burned and holds it for nothing; stepping by 10 % takes 2,511 blocks (41.9 hours) and burns 2.2 AGC. The width penalty is burned from fees and never from the reward (D-34), so D-30's "forfeited reward" figures (the 6.33M AGC of the surge row above, F-3) are history. By share, the cap is reached in every run at 55 % and above and in about two runs of three at 50 % (26 of 40 seeds); at 45 % and below it was never reached within the 10-day horizon (§4.4's table). Story 1.12 and the founder's B3 weigh it under I-10; ruled (b), 3, D-919 item 1, built by Story 17.28: **Story 17.10's run at 3 is the recorded cost** (201 blocks, 3.4 hours, 7.4 AGC to the cap of 81,690 B, a block up to 163,380 B; nothing to hold it).

**The junk-defence budgets (JR-9), `junk_defence.rs`: unchanged.** `VERIFY_COST_US` is 6,400, `GLOBAL_REFILL_PER_SEC` 78 and `GLOBAL_BURST` 156. PLONK's measured verify (4.1-5.3 ms) plus a 0.5 ms decode is at most 5,800 µs, inside 6,400, and all three `const` asserts still hold. The budgets are a CPU cap (half a core), so they do not depend on payment size, and they are what holds I-10 against junk: ⚠️ **the attacker's price per junk payment falls with the bytes** (one victim core absorbs 200 junk payments a second, which is 1.2 Mbit/s of attacker bandwidth against 10.5 today, and saturating 1,000 four-core nodes takes 5.0 Gbit/s against 42.0). They carry any per-payment cost up to 6,410 µs; **if Story 14.5's Rust verifier measures above 5.9 ms, `VERIFY_COST_US` must rise with it** (at the 10 ms gate, 10,500 µs, 47 and 95).

**The charge as a multiple of the recorded verify time (DW-802, Story 18.17; no constant changed).** Measured quiet on server (i7-8700, load 0.5, `testnet/results/story-18-17/verify-speed-server-2026-11-23.md`, machine-readable in `verify-speed-record.json`): one-input median 1.88 ms, p99 2.19 ms; two-input median 1.90 ms, p99 2.25 ms. `VERIFY_COST_US` 6,400 us is 3.4 times the one-input median and 2.9 times its p99; `VERIFY_COST_TWO_INPUT_US` 7,178 us is 3.8 times the two-input median and 3.2 times its p99; the junk budget is 78 a second and a burst of 156 at those charges. A ceiling-day fill (2^25 B of 778 B payments in a 60 s block, 718.8 a second) is a 4-core load only if a verify costs 5.56 ms or less; at the recorded 1.88 ms it is 1.35 cores. The charge is above every recorded p99, so it does not understate the cost on that machine; `plonk-verifier/tests/speed.rs` holds these figures to the constants.

**History: the code did not move in Story 14.2 (the start gate); Story 14.8 moved it.** `FEE_PRICE_PER_BYTE`, `WIDTH_PENALTY_C1`, `MEDIAN_FLOOR_BYTES` and `BLOCK_CEILING_BYTES` now carry the 778 B set, and the paragraph below is the reasoning for moving them together. Until Story 14.8 the node accepted 6,920 B payments, so 894 a byte now would charge today's payment 0.0062 AGC (eight times its price), 27,230 B would hold three of them, and 2²⁶ B could not carry the 1B-wallet block (320 MB). `FEE_PRICE_PER_BYTE`, `WIDTH_PENALTY_C1`, `MEDIAN_FLOOR_BYTES` and `BLOCK_CEILING_BYTES` in `reference/phase1-math/src/lib.rs` move together in **Story 14.8's task list**, with `junk_defence.rs` re-checked against Story 14.5's measured verify time. The script fails if `lib.rs` carries any set that is neither this one nor the 6,920 B one.

**Review.** The room's attack on these numbers, with Jean's sitting on the median parameters owed since D-34, is recorded in D-142; what that sitting still owes is DW-800.

## 10. A city's authority items at the hybrid size (Story 23.3, D-844 item 6, D-846)

`[CANDIDATE]` · `[DERIVED]` from the wire sizes of `mechanisms.md` §5 item 1 and §1.5, priced at `FEE_PRICE_PER_BYTE` = 894 atomic units a byte (§9). Nothing here moves
a fee constant: **the price per byte is unchanged and the item got bigger**, so the fee of an item follows its bytes.

**What a city key now signs.** An award or a cancellation carries the 7,920-byte hybrid signature (`ed25519_sig 64 ‖ slh_dsa_sig 7,856`), against 64 bytes before. The
fee is paid from the CITY's treasury when the item is mined (D-128), never by the sender:

| item | wire bytes before | wire bytes now | fee now (atomic units, AGC) |
|---|---|---|---|
| award, 4 checkpoints | 161 | **8,017** | 7,167,198 = 0.007167 AGC |
| award, 16 checkpoints (the largest) | 185 | **8,041** | 7,188,654 = 0.007189 AGC |
| cancellation | 132 | **7,988** | 7,141,272 = 0.007141 AGC |
| first sync (`K1`, DW-1562: NOT hybrid) | 161 | 161 | 143,934 = 0.000144 AGC |
| a re-key batch, one city, 1-of-1 sets, 20-byte reason | 209 | 241 (8,097 after Story 23.4, **15,953** since Story 23.5, §11) | 14,261,982 = 0.014262 AGC at 15,953 B (215,454 = 0.000215 AGC at the 241 B of Story 23.3, while the other two signatures were Ed25519) |

**The per-key byte figure (D-844 item 6): one stolen city key.** A thief with one city key can put at most `MAX_AWARDS_PER_CITY_PER_BLOCK` = **2 awards a block**
(and as many cancellations as the stage-item limit leaves), now about **8 KB each: 16,082 B a block, against 370 B before**, a factor of 43. That costs the city's
own treasury **14,377,308 atomic units (0.0144 AGC) a block, about 20.7 AGC a day if it did so in every block**, and it counts against the city's 10 % monthly
commitment cap. It cannot cross a city line: the Mechanism 3 budget is the floor, `M3_BLOCK_FLOOR_BYTES` 32,768 B, **four** largest awards a block for ALL cities
together, so a flood of keys can occupy the budget but never exceed it, and the item lane's byte cap (`LANE_MAX_BYTES` = four floor blocks) bounds what a node holds
for them. What it cannot do is raise a node's cost without real use: a node's CPU for the junk (`ITEM_CHECK_COST_US` 3,000 `[ESTIMATE]`, `docs/mechanisms.md` §1.5
"Order") is a tenth of a core at most, with a second tenth for the Ed25519 look that comes first, and a copy of an item already pending or applied costs a lookup.

**The honest cost of a hybrid award to the network.** A year of the roster's real awards at 8 KB each is bytes the chain carries once and a pruned node drops (§9's
kept-state figures are payments', and an award row is a few hundred bytes; the 8 KB signature lives in the block, not in the award row, `awards.rs`). The decision to
spend those bytes is D-844's: a city's treasury is the one thing a quantum computer could drain, and 7,920 bytes is the price of it not being drainable.

## 11. The Foundation's items at the hybrid size (Story 23.4, D-844, D-846)

`[CANDIDATE]` · `[DERIVED]` from the wire sizes of `mechanisms.md` §3 item 9, §5 item 11 and §6.6, priced at `FEE_PRICE_PER_BYTE` = 894 atomic units a byte. **No
fee constant moves.** A Foundation signature on the wire is now **7,924 bytes** (a 4-byte index and the 7,920-byte hybrid signature), against 68 before, and the
fee of an item follows its bytes. The fee is drawn from the FOUNDATION's balance, never from the recipient.

| item (one signature unless said) | wire bytes before | wire bytes now | fee now (atomic units, AGC) |
|---|---|---|---|
| a payment, 1-byte purpose | 169 | **8,025** | 7,174,350 = 0.007174 AGC |
| the largest payment (256-byte purpose; two signatures now, was 64) | 4,708 | **16,204** | 14,486,376 = 0.014486 AGC |
| a term seal with no removals | 125 | **7,981** | 7,135,014 = 0.007135 AGC |
| the largest term seal the item limit allows (`TERM_SEAL_MAX_BYTES`, unchanged here: Story 23.3 raised it from 8,192) | 24,576 | 24,576 | 21,970,944 = 0.021971 AGC |
| a re-key batch, one city, 20-byte reason (the founder's signature hybrid too since Story 23.5) | 241 | **15,953** (8,097 while the founder's half was Ed25519) | 14,261,982 = 0.014262 AGC |

A one-signature payment therefore costs the Foundation about 47 times what it did, about 0.0072 AGC against 0.00015 AGC, on a payment of at least 1 AGC
(`MIN_FOUNDATION_PAYMENT`). At most one payment a block (`FOUNDATION_MAX_PAYMENTS_PER_BLOCK`), so the Foundation can add at most about 16 KB a block through
payments, and only by paying for it from its own balance (I-10). Term chunks carry no signature and are unchanged.

