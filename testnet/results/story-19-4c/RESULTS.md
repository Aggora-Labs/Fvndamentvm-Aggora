# Story 19.4c: key churn on a competing branch, before and after; a key cycle against the five cache slots (D-905)

Node policy on the RandomX build budget. No validity rule, `mechanisms.md` §2 constant, key, wire or store format or genesis byte changed; no new constant. `[CANDIDATE]`. Internal; nothing clears I-9.

## In short

- **Before the rule (DW-1314): a heavier branch with a new key in each block, forking below the tip, was not adopted in one sync.** The sync ended `TryLater`. By the budget's own arithmetic against a tip growing one block a minute: from a stranger **never**; from a dialled peer **17,010 s (4.7 h)** at 100 blocks deep, and **never** at 400.
- **After the rule: adopted in one sync call, one build per fresh key, no refusal**, from a dialled peer and from a stranger (16 keys, 16 builds).
- **A cycle (DW-1315) of 6 or more keys costs one build per block**, the same as fresh keys. **5 keys also cost one per block** in a sync on a node whose pinned key is outside the cycle.
- ⚠️ **The rule has a price the spec did not state in full** (Vikram's read, below): the "one refunded build per mined header" row of the spec is **false** once more than 4,096 headers are cycled, and a refunded build can cost far less than a block at today's difficulty. Both need real work; neither is the free-identity attack of D-216. They are filed for the room, not fixed here.

## Machine and run

| | |
|---|---|
| Machine | `server` (the server): Intel i7-8700, Linux 7.0.0-38, `--release --no-default-features` |
| Code | `dad039de` plus this story's change |
| Command | `cd node && cargo test --release --no-default-features -p tari_core --lib -- --test-threads=1 --nocapture story_19_4c_` |
| Tests | `node/base_layer/core/src/chain_storage/agc_state/tests/story_19_4c.rs` |
| Result | 10 passed, 0 failed (191.15 s, 2026-12-07); an 11th test, added after Heiko's read, run alone: 1 passed |
| Output | `run.log`, beside this file (the runs' own lines) |

The adoption and cycle tests run a real `ChainModelHost` or chain state with real RandomX and the real seed budget; the adoption tests and the "synced" cycle go through the real `AgcSynchronizer`. The peer serves from memory, so nothing here is a network's. LocalNet rules (difficulty 1), except the junk and stale-sibling tests (difficulty 32). Every figure is a count; **no time was measured by this story**.

## The rule

In `verify_pow_once`, a header whose proof of work verifies for the first time earns its sender one credit if it is above the tip (as before), **or** its cache build was admitted and charged for this header and the branch forks at most `max_rewind_depth` (1,440) below the tip and not below the rewind floor. The cap (2), the buckets, their rates and the burn are unchanged.

## DW-1314: the delay

The node: 2 common blocks, then 12 of its own. The branch: 16 blocks above the fork, heavier.

| Offered by | Before (rule reverted) | After |
|---|---|---|
| a dialled peer, a key a block | `TryLater`, not adopted | adopted in one sync, 16 builds, 0 refusals |
| a stranger, a key a block | `TryLater`, not adopted | adopted in one sync, 16 builds, 0 refusals |
| a dialled peer, 8 keys each used twice | `TryLater`, not adopted | adopted in one sync, 8 builds, 0 refusals |

Against a growing tip, the budget alone with its clock injected (`story_19_4c_pinned_todays_walk_against_a_growing_tip`): the sender holds 2 credits to start and retries at each refill.

| Fork depth | Dialled, before | Stranger, before | Either, after |
|---|---|---|---|
| 100 | 17,010 s | never within 1,440 | no wait |
| 400 | never within 1,440 | never within 1,440 | no wait |

These are figures of a model of the budget, not of a node: the test makes the `earn` calls itself (it passes with the rule reverted). "No wait" for a stranger holds only because the modelled sender already holds credit; a stranger with none still waits for its first build.

**The bound after the rule** (`story_19_4c_the_stated_bound_is_one_refill_wait_then_none`, the budget alone): for a heavier branch of at most 1,440 blocks above a fork the node can rewind to, offered by a dialled peer, **at most one refill wait (90 s) before the first build, none after**. The time is then one cache build per fresh key, one hash per header and the fetch. `[DERIVED]`, not run, from Story 19.4's 0.349 s a build: 1,440 keys are **about 8.4 minutes** of building with JIT; **about 13 minutes** at the 0.55 s without (Story 16.29's figure). The hashes come on top: about 19 s with JIT (13 ms each) and about 7 minutes without (284 ms, Story 16.29's worst p99), so **about 9 minutes with JIT and 20 without**, before the fetch and the apply. For a stranger the same holds **after its first build**.

A build paid from the strangers' bucket or the dialled allowance turns a shared token into a credit of the sender's own; that is why a stranger waits once only. The credit goes to whoever delivers the header first, who need not have mined it.

Through the state, with the strangers' bucket spent by others, one credit walks a branch of 5 fresh keys below the tip (`story_19_4c_with_the_shared_budget_spent_one_credit_walks_a_whole_branch`). The 90 s wait itself is shown at the budget alone, whose test makes the `earn` calls itself.

**What is not bounded:**

- **A stranger's first build** while other strangers keep the bucket empty. This is D-216's price and it is kept.
- The one-wait figure assumes no other dialled peer takes the shared allowance's refill. A second peer that takes over a half-verified branch holds no credit and may wait once too.
- A branch close to 1,440 deep: the tip keeps growing while the node builds, so the fork can pass the rewind bound before the sync ends. At 9 to 20 minutes of building and hashing that is about the last 10 to 20 blocks of the depth, plus the fetch.
- An inbound peer's single credit can be pushed out of the 1,024-entry ledger by others' verified work.
- The 90 s is the budget's wait only. A refusal ends the whole sync as `TryLater`, so the wall-clock delay also holds the time until the node asks that peer again. Not run.
- A heavier fresh-key branch **past** the rewind bound or floor gets no refund, so the header gate still answers `TryLater` until the budget has admitted every key, and the "cannot follow the heaviest chain" report waits as long. As before this story; by reading, not run.
- No 1,440-key branch, no real network and no no-JIT node was run.

## DW-1315: the cycle

5 cache slots; 4 turns of each cycle. "History" is 3 blocks on one honest key.

| Keys in the cycle | Blocks | Applied, no history | Applied, after history | Synced (headers first), after history |
|---|---|---|---|---|
| 5 | 20 | 5 builds (turns 5, 0, 0, 0) | 12 (5, 5, 2, 0) | 20 (1.00 a block) |
| 6 | 24 | 24 (1.00) | 24 (1.00) | 24 (1.00) |
| 8 | 32 | 32 (1.00) | 32 (1.00) | 32 (1.00) |
| 16 | 64 | 64 (1.00) | 64 (1.00) | 64 (1.00) |

**The pin.** Applied with no history, the pin is always the key of the block just applied (all tied, the latest wins), so it protects nothing a cycle needs next. After history, the honest key holds the pin for two turns and loses it on the first block of the third, when a cycle key reaches 3 votes too. In one round of a sync the headers are all verified before a block is applied, so the pin does not move (these cycles fit one round; a longer sync's pin can move between rounds): the honest key keeps one slot, and the four left rebuild even a 5-key cycle at every header.

**So a miner needs no fresh keys:** 6 keys, or 5 against a pinned key of someone else's, cost a node one build a block. Nothing was changed for this; it is at most the cost D-905 accepted for a new key a block. On TestNet and MainNet a key also expires 8,256 blocks after the chain first saw it (`check_seed_age`; LocalNet turns it off), so a cycling miner replaces its keys about that often. That limits no cost: a new key is free to choose.

## What the rule must not reopen

| Attack | Result | Evidence |
|---|---|---|
| free identities, no work | holds: the strangers' burst of 2 builds, as before; nothing earned. Junk headers only: a fresh identity that copies **someone else's** mined side header, once it has left the verified set, is refunded with no work of its own (by reading, not run) | `..._free_identities_with_no_work_get_no_more_builds_than_before` |
| a header below its target | holds: earns nothing, burns | `..._a_header_below_its_target_earns_nothing_and_burns` |
| replaying a verified header | holds **while the header is in the verified set**: no build, no credit | `..._a_replayed_header_earns_nothing` |
| a deep fork from cheap early difficulty | holds: past the rewind bound or floor nothing is given back | `..._a_branch_past_the_rewind_bound_earns_nothing` |
| one real stale block, then junk | **new:** it buys one more build, once, before the burn | the below-target test |
| stale headers replayed after a restart | **new:** one refunded build per mined header per restart (for a stock the verified set holds) | the replay test |
| stale headers replayed after 4,096 newer ones | **new, and not bounded by the number mined:** see below | by reading, not run |
| a branch whose own difficulty has fallen | **new:** see below | by reading and a model, not run |

The two existing tests `seed_admission_a_header_at_or_below_the_tip_earns_no_credit` and `a_sibling_at_the_tips_height_earns_no_credit` are unchanged.

## Vikram's read (2026-12-07): no blocker, two medium points on the price

A separate agent loading `agc-agent-tari-expert`, reading only. Nothing below was run in the node; the difficulty figures are from his own model of the LWMA. Not external review.

- **M1, a refunded build can be cheap.** A branch may stamp up to 360 s of solve time per block, so its difficulty falls while it stays inside 1,440 blocks: about 10x after 60 blocks, 100x after 131, 1,000x after 203, about 3,400x after 240, for about 18 to 21 honest blocks' work in all. The floor caps it: at the assumed 100 kH/s launch difficulty, MainNet's floor (600,000) allows only 10x; on a large network it does not bind. Siblings at the top of that branch are each one refunded build. With a share `a` of the hashrate and a reduction `r`, about `1440 x a x r` builds a day (5 % and 100: about 7,200), against about 960 a day a stranger could draw from the bucket before.
- **M2, a finite set of mined headers can be cycled.** The verified set holds 4,096 entries, least recently used out. With more siblings than it holds (about 3,900 if each offer also touches a long prefix), on 6 or more keys, offered in turn, every offer misses both the set and the cache: a build, refunded, **with no new work**, for as long as the fork stays within 1,440 blocks. His estimate of the stock: about 4 block works plus the descent at a 1,000x reduction, about 60 in all at 100x, about 400 at the launch floor (impractical within a day).
- **Minor:** the refund ignores founder checkpoints (a fork below a held one is refused later, by fork choice, but its header builds are given back), and it does not require the branch to be heavier (the header gate cannot know).
- **His suggested fix**, not made because the spec allows no new constant: give the credit back only if the header's target is at least the node's tip target divided by a small number (4 or 8).
- He found no way to make the fork look shallower than it is, and no refund on the doors that carry no sender (`choose_fork`, `consider_stuck`).

**Why the rule still lands:** the spec stops it if it reopens the free-identity build attack of D-216. It does not: every refunded build needs a header that met its branch's target. M1 and M2 are costs that real, if cheapened, work can now impose; whether they need a bound is the room's.

## Heiko's read (2026-12-07): no blocker

A separate agent loading `agc-agent-cryptographer`, reading only. Not external review.

- The rule is what the spec says; no validity rule, section 2 constant, key, genesis, wire or store format moved.
- M1 and M2 are **not** D-216's free-identity attack: both need real work before the first refund. **M2 is the more serious:** after a one-off stock of work the further builds cost none, one identity keeps its refunded credit and never meets the refill again, and the limit is then how fast the chain host's one thread works, until the fork ages past 1,440. He would put M2 to the room, with an owner and a ledger id, **before Story 1.12**.
- Minor points taken above: the hashes were not priced; the bound had no test through the state with the shared budget spent (added, run once alone; it was not part of the red run); the banked token, the relayer and the pin between rounds were not said.

## Red first

2026-12-07, in a throw-away worktree of `dad039de` with this story's change and the earn condition put back to `header.height > tip` (its own target directory; both removed afterwards), the command above: **6 failed, 4 passed** (177.60 s).

- Failed: the three adoption tests, each with `TryLater` (dialled: 4 builds, 1 refusal; stranger: 2 builds, 1 refusal; keys twice: 4 builds, 1 refusal; the node stayed on its tip at height 14), and the stale-sibling, replay and rewind-bound tests (no credit was given back).
- `run.log` keeps only the panic locations and totals of the red run: the `TryLater`, build, refusal and height details above are not in it. Its line numbers are of the test file before the 11th test was added.
- Passed either way, as they should: the cycle measurement, the walk (it models both rules), the bound at the budget alone and the free-identity test.
