---
title: 'technical research: faster confirmation for AGC'
type: technical
topic: faster confirmation for AGC
decision: whether the founder shortens the 120 s block target before the Story 1.12 freeze, and what else can cut the wait
source: native run, inline; web search and page reads, no subagent fan-out for research
status: complete, for the founder's ruling
preset: inline
validation: normal, with the gaps stated
created: 2026-11-06
updated: 2026-11-06
---

# Can AGC confirm a payment as fast as Aleo?

`[CANDIDATE]` A research record for the founder's ruling (P5, T1). It changes nothing. No room has read it. Nothing here clears I-9.

## The answer

**AGC can get close to Aleo's first confirmation, but not to Aleo's finality.**

- **Monero does not hold AGC at 120 s.** AGC's pace comes from its own difficulty (D-21, measured). Dogecoin at about 60 s on Litecoin's 150 s [1][2] and Rootstock at about 24-30 s on Bitcoin's 10 minutes [3][4] show the same in production. The 120 s is an inherited number that `docs/economy.md` §9 freezes, and it is free to change until Story 1.12.
- **A 30 s target would cut the typical first confirmation from about 83 s to about 21 s** (1 payment in 20 waits over 90 s, against about 6 minutes today) `[DERIVED]`. Aleo's block figure is disputed, from 3 s [5] to 13-19 s [6], so 30 s lands near it for a typical payment.
- **Aleo's finality comes from staked validators, not from a short block.** AleoBFT finalises each block, on validators holding at least 10 million ALEO [7]. A proof-of-work chain never gets that, so an AGC merchant still waits for several confirmations. Getting it would reopen D-8.
- **The transaction stays 778 B on every option below.** The founder's first priority is untouched. What grows is the fixed cost of a node with no users, which is the I-10 question.

**Recommendation, medium confidence:** (1) add a "seen by the network" wallet state, with no consensus change; (2) take 30 s as the candidate, with 60 s as the fallback; (3) rule only after measuring the stale rate between two machines with a real pool's reaction time. **Do not pick 10 s.** The biggest caveat: AGC's real stale window has never been measured, and every stale figure below rests on assumed windows.

⚠️ **Timing, corrected by the room the same day.** The deadline is Story 1.12, not 14.8. C1 is `f × tail ÷ ceiling`, so 14.2 and 14.8 can land at 120 s and one separate story can then scale the constants, with no interruption to the server. ⚠️ The measurement this recommendation asks for needs a real pool, which is road-to-genesis step 13, and step 13 sits after the freeze today. See "The room's sitting" below.

## What each option costs

| Option | Typical first sign | Final enough for a shop | Consensus change | I-10 cost | Verdict |
|---|---|---|---|---|---|
| Today, 120 s | 83 s | about 10 min (10% attacker) | none | baseline | the base case |
| **"Seen by the network" state** | seconds (unmeasured) | no, a risk the merchant accepts | none | one relayed conflict per spend, if built | **do it** |
| **60 s blocks** | 42 s | about 6 min | constants | baseline ×2 | fallback |
| **30 s blocks** | 21 s | about 3 min | constants | baseline ×4 | **candidate** |
| 10 s blocks | 7 s | about 1-2 min, worse if the window is 5 s | constants, and probably uncle rewards | baseline ×12 | no |
| DAG (Kaspa style) | seconds | unknown for AGC | replaces the chain model | high | no, not before genesis |
| Weak blocks (Tailstorm) | seconds | unknown | new block structure | unknown | no, research-grade |
| BFT finality (Aleo, Crosslink) | seconds, final | yes | adds stake | a validator set | no, unless D-8 reopens |

"Final enough" is the wait for a 0.1% chance of reversal against a 10% attacker with a 2 s stale window, computed below. It is a model, not a measurement.

## Shorter blocks

**Precedents.** Zcash halved its spacing from 150 s to 75 s in Blossom, scaling the subsidy and the halving interval so that emission stays about the same in time, and keeping many block-count constants and its difficulty window in blocks [8]. Its stated reason is lower confirmation latency, and it notes the argument assumes that validation and propagation stay small against the spacing [8]. Monero went the other way in 2016, from 60 s to 120 s [9], after developers argued that reorgs and rising orphans were a danger; that is forum reasoning, with no measurement found [10]. Rootstock's experience is the closest to AGC's: pools that refresh templates late mine on old work and produce siblings, and better refresh moved its effective block time from about 30 s to about 24 s [3][11]. These pool-level figures come from Rootstock itself.

**What is measured here.** Real block gaps are exponential, so a target `T` gives a median of `0.69 T` and a 95th percentile of `3 T` (`docs/design.md` §2.5, measured at 120 s). The repo's stale model is `1 − exp(−w / T)`, where `w` is the conflict window (`docs/operations/private-testnet.md` §5.4). Its measured `w` of about 150 ms is on loopback and is mostly the test miner's own reaction time, so it is a floor. Story 4.5 built compact relay, but its measuring half never ran (D-201), and P2Pool has never been run (DW-312). The 2 s and 5 s columns are assumptions.

| Target | Blocks a year | First block, median / p95 | Stale at `w` = 0.15 / 2 / 5 s | Edge of a 30% pool at 2 s | Empty blocks a year | Worst-case `pow_data` a year | RandomX check, core-hours a year of sync |
|---|---|---|---|---|---|---|---|
| 120 s | 262,800 | 83 s / 6 min | 0.12 / 1.7 / 4.1% | 0.5% | 0.3 GB | 17 GB | 1.0 |
| 60 s | 525,600 | 42 s / 3 min | 0.25 / 3.3 / 8.0% | 1.0% | 0.6 GB | 34 GB | 2.1 |
| 30 s | 1,051,200 | 21 s / 90 s | 0.50 / 6.5 / 15.4% | 2.1% | 1.2 GB | 69 GB | 4.2 |
| 20 s | 1,576,800 | 14 s / 60 s | 0.75 / 9.5 / 22.1% | 3.2% | 1.8 GB | 103 GB | 6.3 |
| 10 s | 3,153,600 | 7 s / 30 s | 1.5 / 18.1 / 39.4% | 6.6% | 3.6 GB | 207 GB | 12.5 |

All `[DERIVED]`. Empty blocks use the estimated 1,127 B of `docs/operations/private-testnet.md` §2. Worst-case `pow_data` is the 65,535 B ceiling of DW-107. RandomX uses the ~70 H/s of `bench/block_timing`. The pool's edge uses the formula of [12]: a pool never races its own blocks.

**The security trade.** Each confirmation is weaker on a faster chain, but more of them fit in the same time [13][14]. Gervais et al. found a 1-minute interval at 1 MB did not substantially hurt security [14], and 37 confirmations on Ethereum matched 6 on Bitcoin against a 30% attacker, about 12.4 minutes against 60 [14]. Their paper itself could not be fetched; those figures are from the talk transcript. Using Nakamoto's catch-up formula, with stale blocks lowering the honest rate, here is the time to a 0.1% reversal chance:

| Attacker, window | 120 s | 60 s | 30 s | 20 s | 10 s |
|---|---|---|---|---|---|
| 10%, 2 s | 10 min | 6 min | 3 min | 2 min | 1 min |
| 10%, 5 s | 13 min | 7 min | 4 min | 3 min | 2 min |
| 30%, 2 s | 51 min | 26 min | 14 min | 11 min | 8 min |
| 30%, 5 s | 54 min | 30 min | 21 min | 19 min | **33 min** |

So faster usually wins on time, until a long window turns it around. That bottom row is why 10 s depends on a number nobody has measured. The model ignores selfish mining, which also grows with the stale rate [13][14].

**Why not 10 s.** A 2 s window orphans 18% of blocks, the 30% pool gains 6.6%, and AGC has no uncle reward to return that loss to a small miner. Rootstock and P2Pool run fast with some form of sibling handling or a dedicated share chain; P2Pool's default block time is 10 s, on its own sidechain [15]. At 10 s, proving on a budget phone (about 12 s) would also exceed the block wait.

**What it does to I-10.** Payment bytes stay put if block width scales down with `T`, so real use costs the same. But the fixed cost grows with the block rate, and nobody has to pay for it, which is exactly what D-26 asks about. Two items bind first: **DW-107** (a miner chooses up to 65,535 B of `pow_data` on every header, kept for good; a shorter block multiplies it, so it needs a cap first) and **DW-108** (about 200 B a block kept forever, so about 0.2 GB a year at 30 s).

**What moves in the code, at 30 s.** Before genesis this is an edit, not a fork. A room must go through each one, since Zcash kept several of its constants unchanged [8].

| Constant | Today | At 30 s if time is preserved |
|---|---|---|
| Block reward start, tail | 8,796 AGC, 600 AGC | 2,199 AGC, 150 AGC (`>> 23`) |
| `EPOCH_BLOCKS`, windows | 21,600, 3,600 | 86,400, 14,400 |
| `MAX_REWIND_DEPTH`, mainnet coinbase maturity, first-release depth | 720 each | 2,880 each |
| `ROOT_WINDOW_LEN` | 100 | 400 |
| `LONG_WINDOW_BLOCKS` | 262,800 | 1,051,200 |
| `BLOCK_CEILING_BYTES` | 2²⁹ in the code; 14.2 takes it to 2²⁶ | 2²⁴ |
| `MEDIAN_FLOOR_BYTES` | 300,000 today; 14.2 rescales it | a quarter of 14.2's figure |
| Per-block caps (awards, prunes, Foundation payments) | 64, 256, 2 | a room's call |

**What does not move:** the 778 B transaction, the `k` table and the 995/1000 per epoch (both counted in epochs), the 3M Foundation mint, the zone deposits, and the term decisions in epochs. The fee stays about 0.0007 AGC, because C1 is `f × tail ÷ ceiling` (D-234 §5) and both scale by the same factor. Annual emission holds, so D-13's economy is unchanged in time, though `docs/economy.md` §9 and `docs/mechanisms.md` §2 must be edited. The difficulty window of 45 blocks would shrink from 90 to about 22 minutes unless it is scaled; Zcash left its window in blocks [8].

## The "seen by the network" state

This costs no consensus change. Today the wallet already says "Sent" on the node's verdict, and change appears once on chain (`docs/wallet/wallet-ux.md` §6.4). It could show a receiver "seen by the network, not yet confirmed" within seconds. The proof is valid when a node accepts it, so only a double spend can undo it.

Bitcoin Cash's double-spend proofs show the pattern: the merchant waits a few seconds for a conflict notice and otherwise hands over the goods [16]. Critics argue an attacker can time propagation to beat the notice, and supporters reply that the merchant's own node would still see the conflict [17]. It remains a merchant's accepted risk, for small amounts. AGC has an advantage here: two valid payments naming one nullifier are themselves the proof of conflict, so no new cryptography is needed. Relaying that conflict is new work, and it needs a limit so it cannot be used for spam `[CANDIDATE]`.

## Other routes

- **DAG.** Kaspa runs at 10 blocks a second since May 2025, keeping parallel blocks instead of orphaning them, with the per-block reward cut to a tenth [18]. Reports on its node cost disagree, and I found no measured confirmation or disk figure [18][19]. Kaspa is neither merge-mined nor private. For AGC this replaces fork choice, the note tree's order, `body_root` and checkpoints, which is too much to bring to an audit.
- **Weak blocks.** Tailstorm (AFT 2023) confirms through a tree of partial proofs of work [20], and Bitcoin Cash is still debating it [21]. A forum commenter reports withholding attacks on Bobtail, its ancestor [21]. I found no production deployment and no merge-mined case.
- **BFT finality.** Aleo's speed comes from this [7]. Zcash's Crosslink would add a BFT layer to proof of work, and its community is divided over the added assumptions [22]; one analysis estimates about 75-100 s to finality [23], which is not fast. Sources conflict on its schedule [22][23]. It needs stake, and AGC has no staking.
- **Faster proving.** On a mid-range phone proving takes about 2 s of the wait, so it is not the limit. It would only matter at a block target near 10 s.

## Cross-dimension insights

1. **Two different numbers were being compared.** First confirmation can reach Aleo's range. Finality cannot, without stake.
2. **The founder's rule and the shorter block pull apart only on the empty chain.** Real use costs the same; the unused network costs up to 4× more at 30 s. DW-107 is the part that fails I-10 outright, and it fails today at 120 s too.
3. **The missing number is the same one for three other questions.** The two-machine test in road-to-genesis step 9 and a real pool (step 13) would also answer whether 30 s is safe.

## The room's sitting, 2026-11-06

Heiko, Ege and Jean, at the founder's word, voiced in one session by the orchestrator, so this is not independent review. No D or DW id was filed (hand-off #4). Nothing here is a ruling.

**What it changed.**

1. **The attacker in the headline table is too kind.** `docs/design.md` M-1 already says a large Monero pool can capture AGC at about zero cost. Qubic reportedly held over 25% of Monero's hashrate in 2025, and Monero saw an 18-block reorg that September, after which its research lab advised waiting longer than 10 confirmations [25]. Read the 30% rows, not the 10% rows. Parent miners attacking a merge-mined chain at no extra work is an old argument [26].
2. **The window may be longer than 5 s.** Rootstock's difficulty reference is 14 s and its effective time about 24 s, and its own draft warns that a lower target may raise siblings [11]; the draft does not say how much of that gap is siblings. Adding `w` = 10 s `[DERIVED, assumed window]`:

| At `w` = 10 s | 120 s | 60 s | 30 s | 20 s | 10 s |
|---|---|---|---|---|---|
| Lost blocks | 8.0% | 15.4% | 28.3% | 39.3% | 63.2% |
| Edge of a 30% pool | 2.6% | 5.5% | 11.9% | not computed | not computed |
| Minutes to a 0.1% reversal, 30% attacker | 61 | 41 | 40 | 65 | the attacker wins |

3. **Only the fixed part of the window hurts.** If block bytes scale with the target, verification and transfer shrink with it, so their share of the interval is unchanged. Latency and pool reaction do not shrink. Pool reaction is what to measure, and it is software that can improve, as on Rootstock [3][11].
4. **Constants the first table missed:** `H` in `docs/security/launch-security.md` (`floor(Monero's difficulty / 2)`) holds only because both chains use 120 s, so at 30 s it needs a factor of 4; D-21's bit-for-bit LWMA check and the 1.7% epoch drift must be redone; the `min_difficulty` bound moves. `ROOT_WINDOW_LEN` may be better left at 100.
5. **The wallet state has a hole and a false alarm.** An attacker can hand the conflicting payment straight to a pool, so no notice does not mean no double spend. A second valid proof with the same fields (DW-711's variant) is not a double spend, so the conflict test must compare the payment's fields, not its proof bytes. Relay at most one conflict per nullifier, since no fee is paid unless one is mined.
6. **The fork path exists both ways.** Zcash shortened after launch [8] and Monero lengthened after launch [9]. Waiting costs a hard fork and permanent height-dependent emission code; moving now costs a measurement that cannot be taken before the freeze as the road stands.

**Where each stands, unreconciled.** Ege: 30 s, gated on the pool measurement, with step 13's solver moved ahead of the freeze. Jean: 60 s at most, or stay at 120 s until a real pool's window is known; no number moves until DW-107 is capped. Heiko: no cryptographic objection to any of them; a separate story after 14.8, and a named `w` limit agreed before the measurement is taken.

## DW-107 measured, 2026-11-06: this overturns the empty-chain figures above

⚠️ **The empty-block columns above hold only for a coinbase with one output, and AGC's launch plan is P2Pool (D-28).** P2Pool pays every miner in its window from the Monero coinbase, and a merge-mined AGC header must carry that whole prefix. The last 200 found blocks of each sidechain [27], `window_outputs`, at about 40 B an output `[DERIVED]`:

| P2Pool sidechain | Dates sampled | Outputs, median (max) | Prefix in each AGC header | A year at 120 s | At 60 s | At 30 s |
|---|---|---|---|---|---|---|
| main | 2026-11-02 to 11-06 | 43 (52) | 1.7 KB | 0.5 GB | 0.9 GB | 1.8 GB |
| nano | 2025-09-22 to 2026-11-05 | 408 (506) | 16 KB | 4.3 GB | 8.6 GB | 17 GB |
| mini | 2026-09-06 to 11-05 | 703 (747) | 28 KB | 7.4 GB | 15 GB | 30 GB |

The real figure depends on which sidechains mine AGC, which nobody knows. `window_outputs` is read as the coinbase's output count from the field's name, and no block's bytes were decoded.

**Worst case corrected.** `MoneroPowData::from_header` rejects bytes that do not re-serialise, so the 65,535 B ceiling is not reachable. The fields' own bounds give about 46 KB (`[READ]`, no test): about 12 GB a year at 120 s and 49 GB at 30 s, not 17 and 69.

**A cap does not solve this.** The largest seen is 747 outputs against the limit of 1,000. A cap above that saves about 20% of the worst case and nothing of the honest case, and refuses AGC's miners if mini grows. A cap of about 100 outputs saves the most and shuts out mini and nano, which reverses D-28's reason for P2Pool and leaves companies with short coinbases.

**What would solve it `[CANDIDATE]`.** The header hash binds `pow_data` raw (`blocks/agc_block/mod.rs`, `hash_for_network`), so no node can ever drop it. Bind `H(pow_data)` instead, before the freeze, and a node can drop old prefixes while keeping the hash. Then keep full `pow_data` for `MAX_REWIND_DEPTH` (720 blocks, about 20 MB at mini's size). ⛔ **The open problem is sync:** a new node cannot check the proof of work of history whose prefix was dropped, so it needs archive peers or a trust rule such as checkpoints. That is the room's question, and P5.

**Correction, same day: the sync problem is not new.** D-224 §3 and §7 already stage it as Story 6.4b (P5): a new node syncs from an archive node and checks every proof. D-225 applies the same hash-the-large-part fix to the transaction id, and the founder accepted it. Pruned mode today (Story 6.4) drops only the proof and keeps every header, so the prefixes are kept forever on every node. The founder accepted the hash change (option 1) in this session; the brief is an internal planning record (not published). The hash alone saves no bytes.

**Effect on the block target.** Until pruning exists, a shorter block multiplies a real, honest cost: 30 s could reach 30 GB a year with no payments at all. This strengthens Jean's position over Ege's.

## Contrary evidence

- Monero, AGC's parent, moved away from 60 s on this very worry [9][10].
- RSKIP 491's own draft warns that a lower target may raise siblings [11].
- A shorter block adds work to an audit already scoped, and shifts every block-denominated constant just before a freeze.

The red-team pass was not run (off by default).

## Open questions

| Question | What settles it |
|---|---|
| The real stale window with a pool | Road-to-genesis step 9 and step 13: two machines and a real solver |
| How often P2Pool polls an aux chain | P2Pool's source; its docs give no rate [15] |
| Real `pow_data` size from P2Pool | One real P2Pool block; it decides how much DW-107 bites |
| Aleo's real block time | A live explorer reading; the figures here disagree [5][6] |
| Rootstock's sibling rate | Its Q2 2026 PDF [24], not read; the summary page gives none |
| Gervais's full stale table | The paper [14], whose PDF refused the fetch |
| Dogecoin's and Litecoin's protocol values | Their own repositories; the sources here are secondary [1][2] |

## Source appendix

| # | Supports | Publisher | Published | Accessed | Confidence |
|---|---|---|---|---|---|
| 1 | Litecoin 2.5 min; Dogecoin about 1 min | [Wikipedia, Litecoin](https://en.wikipedia.org/wiki/Litecoin) and [CryptoTicker](https://cryptoticker.io/en/dogecoin-block-rate-emission-28-october-2026/) | 2026 | 2026-11-06 | medium |
| 2 | Dogecoin merge-mined with Litecoin since 2014 | [CoinDesk](https://www.coindesk.com/dogecoin-celebrates-litecoin-merge-mining) | 2014 | 2026-11-06 | medium |
| 3 | Rootstock about 24 s, late templates cause siblings | [Rootstock](https://rootstock.io/blog/leveraging-bitcoins-security-exploring-the-dynamics-of-merged-mining/) | undated | 2026-11-06 | medium |
| 4 | Rootstock 30 s and about 33 s, merged with Bitcoin | [Rootstock docs](https://dev.rootstock.io/guides/quickstart/overview/merged-mining/) | undated | 2026-11-06 | medium |
| 5 | Aleo about 3 s, estimate | [Hyperlane](https://docs.hyperlane.xyz/docs/reference/addresses/validators/latencies.md) | undated | 2026-11-06 | low |
| 6 | Aleo 12.94-18.7 s snapshots | [WhatToMine](https://whattomine.com/coins/432-aleo-zksnark) | live page | 2026-11-06 | low |
| 7 | AleoBFT finality, 10M stake minimum | [Aleo developer docs](https://developer.aleo.org/concepts/network/consensus) | undated | 2026-11-06 | high |
| 8 | 150 s to 75 s, what scaled and what did not | [Zcash ZIP 208](https://zips.z.cash/zip-0208) | 2019 | 2026-11-06 | high |
| 9 | Monero's 2016 fork to 120 s | [Monero README mirror](https://git.hackliberty.org/Git-Mirrors/monero/commit/90498f00130236ca7b0acb1383040c2cb5efd2a7) | 2016 | 2026-11-06 | medium |
| 10 | Reasoning for the change | [Monero forum](https://forum.getmonero.org/20/general-discussion/2401/increasing-the-block-time) | 2015-16 | 2026-11-06 | low |
| 11 | Refresh moved 30 s to 24 s; sibling warning | [RSKIP 491, draft](https://ips.rootstock.io/IPs/RSKIP491.html) | undated | 2026-11-06 | medium |
| 12 | Stale blocks favour large pools | [Ethereum blog, 2014](https://blog.ethereum.org/2014/07/11/toward-a-12-second-block-time) | 2014-07-11 | 2026-11-06 | medium |
| 13 | Fewer minutes for the same safety on a fast chain | [Ethereum blog, 2015](https://blog.ethereum.org/2015/09/14/on-slow-and-fast-block-times) | 2015-09-14 | 2026-11-06 | medium |
| 14 | 37 against 6; 1-minute interval result | [Scaling Bitcoin transcript](https://scalingbitcoin.org/transcript/milan2016/on-the-security-and-performance-of-proof-of-work-blockchains) of [the paper](https://eprint.iacr.org/2016/555) | 2016 | 2026-11-06 | medium |
| 15 | P2Pool 10 s default; merge-mining spec, no poll rate | [P2Pool README](https://raw.githubusercontent.com/SChernykh/p2pool/master/README.md) and [MERGE_MINING.MD](https://raw.githubusercontent.com/SChernykh/p2pool/master/docs/MERGE_MINING.MD) | live | 2026-11-06 | high |
| 16 | Double-spend proof procedure | [Bitcoin Cash Node spec](https://upgradespecs.bitcoincashnode.org/dsproof/) | undated | 2026-11-06 | medium |
| 17 | The timing dispute | [Bitcoin Cash Research](https://bitcoincashresearch.org/t/chip-2021-08-zces-zero-confirmation-escrows/537/29) | 2021 | 2026-11-06 | low |
| 18 | Kaspa 10 per second, May 2025, reward cut, parallel blocks | [KaspaHub](https://kaspahub.pages.dev/post/what-is-kaspa-block-time) | undated | 2026-11-06 | medium |
| 19 | Opinion that node load remains high | [getquin post](https://app.getquin.com/en/post/uuyOqzfrkN) | undated | 2026-11-06 | low |
| 20 | Tailstorm's design | [Keller et al., via DeepAI](https://deepai.org/publication/tailstorm-a-secure-and-fair-blockchain-for-cash-transactions) | 2023 | 2026-11-06 | medium |
| 21 | Weak-block debate, Bobtail attack claim | [Bitcoin Cash Research](https://bitcoincashresearch.org/t/spearheading-the-future-implementation-of-weak-blocks-intermediate-blocks-for-bch-proof-of-work/1333) | 2024 | 2026-11-06 | low |
| 22 | Crosslink design, division, schedule conflict | [ZecHub](https://zechub.wiki/zcash-tech/crosslink-protocol) and [KuCoin news](https://www.kucoin.com/news/flash/zcash-ecosystem-divided-over-crosslink-hybrid-consensus-proposal) | 2026 | 2026-11-06 | low |
| 23 | About 75-100 s finality estimate | [MEXC news](https://www.mexc.com/news/655768) | 2026 | 2026-11-06 | low |
| 24 | Rootstock merged-mining share 83.96%; no sibling figure on the page | [Rootstock Q2 2026](https://rootstock.io/blog/rootstock-x-bitcoin-merged-mining-insights-report-q2-2026/) | 2026-08-27 | 2026-11-06 | medium |
| 25 | Qubic's share, the 18-block reorg, the longer-wait advice | [The Block](https://www.theblock.co/post/370628/monero-shaken-by-block-reorg-reviving-tensions-with-qubic) and [Halborn](https://www.halborn.com/blog/post/explained-the-monero-51-percent-attack-august-2025) | 2025 | 2026-11-06 | medium |
| 26 | Parent miners can attack at no extra work | [bitcoin-dev, Spilman](https://gnusha.org/pi/bitcoindev/op.w8x4c8vbyldrnw@laptop-air.hsd1.ca.comcast.net) | 2013 | 2026-11-06 | low |
| 27 | Outputs in found P2Pool blocks, 200 per sidechain | [P2Pool Observer API](https://p2pool.observer/api/found_blocks?limit=200), also [mini](https://mini.p2pool.observer/api/found_blocks?limit=200) and [nano](https://nano.p2pool.observer/api/found_blocks?limit=200) | live | 2026-11-06 | medium |

Repo facts are cited in place by path or id. They shaped the questions and supply AGC's own numbers; none is offered as outside evidence.

## Staleness map

Re-check first: Aleo's block time and Crosslink's status (both moving, by 2027-02), then Rootstock's block time (by 2027-05). The Zcash, Monero, Gervais and Buterin claims are historical and do not age. Computed by hand from the pack's windows; the kit's `staleness` command was not run.

## Method notes

Run inline, as with the 2026-11-06 proof-system record: searches and page reads only, one lead, no research fan-out. The plan gate was taken as passed by the founder's own request. The fresh-context source check, the briefing page and the editorial polish were not run. The source claims were checked by me against what each search or page returned.
