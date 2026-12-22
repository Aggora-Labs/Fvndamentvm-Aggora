# Story 19.4: how many RandomX caches a chain's keys make a syncing node build (D-834, F6)

The input of Story 19.2's brief for question 3. A measurement: no rule, constant, key or genesis byte changed. `[CANDIDATE]`. Internal; nothing clears I-9.

## In short

- **One key per block costs a syncing node one 256 MiB cache build per block.** 256 blocks on 256 keys: **256 builds**, 89.4 s of building in a 99.1 s sync.
- **A build took 0.35 s** on this machine, with JIT (median 348 ms, 344 to 404 ms).
- **At Monero's rotation the same node builds one cache per key.** 4,608 blocks, 3 keys, 2 switches with both keys alternating: **3 builds**, 1.1 s in a 110.6 s sync.
- **The build budget did not stop either chain: refused 0 times.** On the many-key chain every verified header earned back the credit it spent, one for one.
- **That holds only above the node's tip.** A header at or below the tip spends from the budget and earns nothing (code and an existing test, not this run).

F6 (an internal security record (not published)) inferred that a chain with a new key in each block makes a syncing node build one cache per block, and that the build budget does not stop it. That holds on the sync path that was run: an extension from genesis, from one peer, with the strangers' bucket full.

## Machine and run

| | |
|---|---|
| Machine | `server` (the server): Intel i7-8700, 6 cores / 12 threads, 15 GiB, Linux 7.0.0-38, rustc 1.95.0 |
| Code | `71365b2d` plus this story's change (a test file and two counters compiled for tests only) |
| RandomX | light mode, `RandomXFactory::for_node(5, false)`: `FLAG_HARD_AES`, `FLAG_JIT`, `FLAG_ARGON2_SSSE3`, `FLAG_ARGON2_AVX2`, `FLAG_ARGON2` |
| Command | `cd node && cargo test --release --no-default-features -p tari_core --lib -- --test-threads=1 --nocapture story_19_4_` |
| Result | 2 passed, 0 failed, 218.04 s in all (2026-11-28; one run) |
| Test | `node/base_layer/core/src/chain_storage/agc_state/tests/story_19_4.rs` |
| Output | `run.log`, beside this file (the run's own lines) |

## What ran

A fresh `ChainModelHost` on **TestNet**, holding the genesis alone, synced by the real `AgcSynchronizer`: headers through the engine's gate, then the bodies, each block applied. It used the node's real header authentication, real RandomX, the real seed budget charged to the one serving peer, and the factory a node starts with (5 VM slots, `agc_node`'s default `max_randomx_vms`).

- **One rule changed:** the RandomXM difficulty is held at the minimum, as in `story_17_15.rs`. The seed-age limit is TestNet's own.
- **The peer serves from memory.** No figure here includes a network. The node's poll also wraps its peer in `CompactSyncPeer` (compact bodies for a small gap); that did not run.
- **The host kept its served blocks in memory** (`ChainModelHost::start_with`, a test entry, with no checkpoint file). A running node also writes each kept block to a file. So the sync times, "everything else" and the shares below leave that cost out. The build counts and the time of one build do not depend on it.
- **The chain served is a fixture.** Its builder was told each header was already measured, so building it cost no RandomX (asserted: 0 hashes). The syncing node was told nothing.
- Blocks are empty (a coinbase, no payment), one second apart.

## The figures

| | Chain 1: a key per block | Chain 2: Monero's rotation |
|---|---|---|
| Blocks | 256 | 4,608 |
| Distinct keys | 256 | 3 |
| **Cache builds** | **256** | **3** |
| Time building | 89.4 s | 1.1 s |
| One build: min / median / mean / p95 / max (ms) | 344 / 348 / 349 / 355 / 404 | 349 / 352 / 351 / 352 / 352 (3 builds) |
| Whole sync | 99.1 s | 110.6 s |
| Building, as a share of the sync | 90.2 % | 1.0 % |
| Everything else, per block (derived) | about 38 ms | about 24 ms |

"A build" is what the factory counts (`RandomXFactory::builds`): one `RandomXCache` and its VM. The time is that call alone. When the slots are full, the evicted VM is dropped before the timer starts, so any cost of freeing it is in "everything else" (nearly every build of chain 1 evicts one; not measured separately). "Everything else" is the rest of the sync divided by the blocks (the hash, the other header checks, decoding, applying, the store); it was not split further, and the two chains differ in length, so the two numbers are not a comparison.

### The mapping for chain 2

| Number | Value | Where it comes from |
|---|---|---|
| AGC block target | 60 s | the node: `AGC_TARGET_BLOCK_TIME` |
| Monero block target | 120 s | Monero's; the node's `MONERO_TARGET_BLOCK_TIME` is private, so the test writes the value again |
| Monero blocks per RandomX key | 2,048 | Monero's; the node's `MONERO_SEED_EPOCH_BLOCKS` is private, so the test writes the value again |
| Monero's key lag | 64 blocks | Monero's; the node's `MONERO_SEED_LAG_BLOCKS` is private, so the test writes the value again |
| AGC blocks per key | 4,096 | 2,048 x 120 / 60 |
| Both keys live, each side of a switch | 128 AGC blocks | a **modelling choice** of this story: 64 x 120 / 60, with the key alternating at every AGC block inside the window |

The node's three constants are in `consensus_constants.rs`. The test checks one combination of its copies against the seed-age limit the node derives from its own (2 x 4,096 + 64 = 8,256). It does not pin each constant by itself: a change in the node that kept that sum would pass. That assertion and the others added at review came after the run above.

The switches are at AGC heights 256 and 4,352, and the chain ends at 4,608. The key differs from the previous block's at 510 heights. That interleaving is harsher than a Monero chain, which switches at one height; here it stands for miners on different Monero tips. ⚠️ With 3 keys and 5 slots nothing can be evicted in any order, so the count of 3 does not depend on the interleaving, and this chain says nothing about a node whose slots are full. The oldest key age reachable stays inside TestNet's seed-age limit (asserted).

## The build budget, from the run

The code (`chain_storage/agc_state/mod.rs`, `verify_pow_once`): a build for a key that is neither cached nor pinned is charged at line 2720 (`seeds.admit`); a header above the node's tip that verifies for the first time earns its sender a credit at lines 2748-2749 (`seeds.earn`). (The spec cites 2745-2750.) The record below is the budget's own, in order (`SeedEvent`, compiled for tests only).

| | Chain 1 | Chain 2 |
|---|---|---|
| Builds paid with a token of the strangers' bucket | 1 (the first) | 1 (the first) |
| Builds paid with the sender's credit | 255 | 2 |
| Refusals | 0 | 0 |
| Credits burned | 0 | 0 |
| Earn events (one per verified header) | 256 | 4,608 |
| Balance after an earn | 1, all 256 times | 1 once, 2 (the cap) 4,607 times |
| Credits held at the end | 1 | 2 |

- **Chain 1: yes, every verified header earned back the credit it spent.** The whole record is asserted in order: one stranger token, earn, then (spend a credit, earn) 255 times. The balance goes 1, 0, 1 for ever. The first build spends no credit (the sender has none yet): it takes one of the strangers' tokens, and its header earns the first credit.
- **Chain 2:** nearly every header builds nothing and so spends nothing. It still calls earn, which the cap of 2 absorbs. The two later keys each took one credit.
- So on the two syncs run, the budget refused nothing, with one key or 256. It does not bound how often a chain's keys may change.

**Where valid work can be refused (read from the code, not run):**

- **At or below the tip.** A build there is charged like any other, but only a header **above** the tip earns (line 2748; held by the existing test `seed_admission_a_header_at_or_below_the_tip_earns_no_credit`). So on a competing branch with a new key in each block, the part at or below the node's tip is paid from the sender's credits (at most 2) and the strangers' bucket (2 at once, then one per 90 s: `pow_gate.rs`). When both are empty the header is refused "retry later" (`SeedNotAdmitted`, which the sync reports as `TryLater`). By this reading, key churn can **delay a reorg**, not only add build time to a sync. How long was not run.
- **A sender with no credit and an empty bucket** is refused even on a straight extension (the report's F5). This run had one peer and a full bucket.

## Arithmetic for the brief (derived, not run)

Using the 0.349 s mean of chain 1 on this machine, one thread, and 525,600 blocks a year (60 s):

| Chain's behaviour | Builds per year of chain | Build time a syncing node pays per year of chain |
|---|---|---|
| a new key in every block | 525,600 | about 183,000 s, **about 51 hours** |
| Monero's rotation (a key per 4,096 AGC blocks) | about 128 | about 45 s |

These assume the cost per build stays what it was over 256 builds. Every node that syncs that history pays it again.

⚠️ **Who can impose it.** The first row needs a new key in **every** block of the year, so whoever does that mines all of them. A miner with a share *s* of the blocks who changes the key in each of its own would add roughly *s* x 51 hours, if the other miners' key stays cached or pinned. That was not run.

## What this run does not show

- **Keys that repeat.** Only the two chains above ran. A chain that cycles through more keys than the node has slots (6 or more, against 5) was not run. By the factory's eviction rule (the least recently used unpinned VM goes) a strict cycle would rebuild at nearly every block, so **a miner may not need fresh keys**. This is a reading, not a measurement. It does not work through how the pinned key (the majority of the last 100 blocks, a tie going to the most recent) moves during such a cycle. On TestNet and MainNet a key also has a limited life (`check_seed_age`: 8,256 blocks), so a cycling miner would have to replace its keys from time to time. It matters to the choice of a bound: by the same reading, a rule that limits only keys never seen before would not stop it; a limit on key **changes**, or on distinct keys within a window, is a different rule.
- **Other machines and flag sets.** One machine, with JIT. No figure for the no-JIT profile, a slower CPU or a phone. (Story 16.29 measured a no-JIT build at 0.55 s on this server, separately: `bench/randomx_verify/results/`.)
- **Other doors.** Only an extension sync from genesis ran. A branch sync (see the budget section), a pushed block and a restart were not measured.
- **Memory and parallelism.** Peak memory was not measured. Story 19.4 did not measure what waits while a build holds the factory's write lock (F9).
- **The miner's side.** What changing the key every block costs a miner was not measured.
- **Chain length.** 256 blocks on distinct keys, not a year of them.
