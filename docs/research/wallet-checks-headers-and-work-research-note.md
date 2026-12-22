# A wallet that checks headers and work: what it would take (research note, D-803, Story 21.27)

`[RESEARCH-GRADE]` `[CANDIDATE]`. Written by reading and by arithmetic, 2026-12-09; nothing was built or run for it. Nothing here is external review (I-9), and a wallet's
own check of work would not be one either. **No decision is recorded here.** The note proposes a trigger (section 6); a ruling is the founder's or the room's.

**In three lines.** Cheapest variant: the checkpoint-anchored one, at most about 8.6 minutes of RandomX a month on a desktop (a floor: no phone figure exists). Its cost beyond
that: a second implementation of about 2,500 lines of consensus code, plus a full-header read no node serves. What blocks it: no founder checkpoint can be verified on MainNet or
TestNet until Story 23.8, no phone measurement exists, and the difficulty check is not costed.

D-803 (founder, 2026-11-13) ruled that a wallet trusts its own node, with a second node of the user's choosing, and that a wallet checking headers and work itself is a
research note with a trigger, not a story. This is that note. Every figure carries its source and is worked out in the text; where two sources disagree, it says so.

## 1. What Story 21.18 already gives, and what it does not

Source: `docs/wallet/wallet-ux.md` section 6.7a; `wallet/src/chain.rs` (`read_header`, `check_tip`); `wallet/src/words.rs` (`chain_checked`, `NO_WORK_CHECKED`).

- **Gives:** the blocks a scan reads are checked, by their stripped headers, to form one chain from the network's genesis (hash, parent, note root), and the newest
  block's date is checked against the wallet's own clock (`check_tip`, the network's future-time limit).
- **Does not give:** any proof of work, any merge-mining check, any check of difficulty. The wallet's own sentence is `NO_WORK_CHECKED` (`words.rs:243`): "The wallet does not check proof of work: a chain a node
  invented, consistent with itself, passes this too." `chain_checked` (`words.rs:355-360`) says: "{blocks} block(s) read by this scan were checked against their headers (hash,
  parent, note root). No proof of work is checked: a chain a node invented, consistent with itself, passes this too."
- **What that leaves:** a node that invents a whole chain from the genesis, with correct hash links and note roots, passes. Making it costs the inventor no work, because
  nothing the wallet reads asks for any. This is why every "mined" and "deep" statement of the wallet is worded as the node's word about the chain it served.

## 2. Sizes

Block interval: 60 s, so a chain-year is 525,600 blocks (60 s at `docs/mechanisms.md` section 2, quoted, never defined here; 365 days x 1,440 = 525,600).

| header form | per block | per chain-year (x 525,600) | source |
|---|---|---|---|
| stripped (every header field but `pow_data`, `H(pow_data)` in its place) | 155 B | 155 x 525,600 = 81,468,000 B, about **81.5 MB** | `docs/design.md:332` |

Full header = `pow_data` + 123 B (the 155 B stripped header less the 32 B `H(pow_data)` it holds in `pow_data`'s place). How `design.md:1617` relates its figures: a pruned block
saves `pow_data` less 36 B (the pruned record is 255 B whatever the prefix), and the source gives the saving, so `pow_data` = saving + 36 B: 214 + 36 = 250 B on the regtest
fixture (which agrees with the 250 B in `design.md:1617`), 2,106 + 36 = 2,142 B, 18,166 + 36 = 18,202 B, 31,146 + 36 = 31,182 B. (The 36 B is the source's own figure; this
note does not re-derive it.)

| full header, by source | `pow_data` per block | full header per block (+ 123 B) | per chain-year (x 525,600) | source |
|---|---|---|---|---|
| regtest fixture | 250 B | 373 B | 196 MB | `design.md:1617` |
| P2Pool main median (43 outputs) | 2,142 B | 2,265 B | 1.19 GB | `design.md:1617` |
| P2Pool nano median (408 outputs) | 18,202 B | 18,325 B | 9.63 GB | `design.md:1617` |
| P2Pool mini median (703 outputs) | 31,182 B | 31,305 B | 16.45 GB | `design.md:1617` |
| the "1.7 KB to 28 KB" coinbase prefix range (prefix only, so a floor of `pow_data`) | at least 1.7 KB to 28 KB | at least 1.8 KB to 28.1 KB | at least 0.95 GB to 14.8 GB | `design.md:332` |

The last row is the prefix alone. Its 28 KB top is below the mini median's 31 KB of `pow_data` (`design.md:1617`): the two sources do not agree on the top of the P2Pool range.
This note reports both and takes **0.9 to 16.5 GB a year** as the full-header range for P2Pool (196 MB for regtest), so the 16.4 GB mini row is inside it.

**Sources disagree, or do not say it:**

- The story text gives "0.4 to 28 KB" and the lines 330, 340 and 1375. Those lines have drifted: the sizes are at `design.md:332` (a 155 B stripped header; "1.7 KB to 28
  KB a block on P2Pool" for the coinbase prefix) and `design.md:1617` (the measured figures above). **I found no 0.4 KB** in `docs/design.md` (searched for "0.4", "0.4 KB", "28 KB" and "400 B"; the rest of the
  repository was not searched); the nearest is the 250 B regtest fixture, a test network and not a P2Pool figure. This note therefore uses 1.7 to 28 KB for P2Pool and 250 B for regtest, and does not use 0.4 KB.
- `design.md:1617` converts its savings at 0.55, 4.77 and 8.19 GB a year at a 120 s target and 1.11, 9.55 and 16.37 GB at 60 s. Re-computed here at 525,600 blocks: 2,106 x 525,600 =
  1.107 GB, 18,166 x 525,600 = 9.548 GB, 31,146 x 525,600 = 16.37 GB. They agree. (The 36 B in the table above is `design.md:1617`'s own difference between the
  prefix bytes saved and the record's size; this note uses it only to name the whole `pow_data` as the source says.)
- The MAXIMUM a node accepts is larger than any observed figure: `MAX_MONERO_COINBASE_PREFIX_SIZE` is a fixed part plus 1,000 outputs of 44 B
  (`node/base_layer/transaction_components/src/consensus/consensus_constants.rs:370-376`); an attacker's block can approach it, a P2Pool block does not.

**What a wallet would receive today:** `GetAgcHeaderRange` serves the 155 B form only, and only for blocks a node keeps whole (`design.md:333`). It carries no `pow_data`.
So a wallet that checks work needs a **new read** (full headers) that no node serves, and a pruning node cannot serve it below its floor (`design.md:332`: "a pruned node
serves no header below it"). The full read would come from an archive node only. I-10 (D-26): a full-header read from archive nodes is a cost a wallet could request without real use (up to
16.5 GB a year of reads for each wallet that asks from the genesis); **no bound on it is proposed here**, and any such read would have to pass D-26's test.

## 3. RandomX verify time

Source: `bench/randomx_verify/README.md` (results table) and `bench/randomx_verify/results/server-20261116.txt`, an i7-8700 at 3.2 GHz, a quiet machine, n = 200 distinct
76 B inputs, cold, light mode.

| profile | hash median | hash p99 | VM build p99 |
|---|---|---|---|
| JIT (the recommended flags) | **12.0 ms** | 12.9 ms | 0.36 s |
| no JIT (`FLAG_DEFAULT`, slowest supported) | 253 ms | 283 ms (worst of three runs) | 0.55 s |

(The README's results table, lines 25-26, gives 12.0 ms and 253 ms; the story text's "about 12 ms a header on a desktop" is the JIT row.)

Worked out, one chain-year of headers, hashes only. **Both totals are LOWER BOUNDS: they exclude the RandomX VM rebuild at every key change**, which the README
measures at 0.36 s (JIT) or 0.55 s (no JIT) p99 a build. How many key changes a chain-year brings is **unknown here**: no repository source I looked at states the key-change
interval (searched `bench/randomx_verify/` and `randomx_factory.rs`), so no count is given.

- JIT: 525,600 x 12.0 ms = 6,307 s = **105 minutes**, plus the rebuilds.
- no JIT: 525,600 x 253 ms = 132,977 s = **36.9 hours**, plus the rebuilds.
- **First sync** (a new wallet, from the genesis): the chain-year figure for each year of chain age, plus the download of section 2. **Steady state** (a wallet that keeps a
  verified tip): about 12 ms a block, that is once per 60 s block interval, on this desktop, before the difficulty work at the end of this section.
- **The desktop figure is a floor for a phone, not an estimate of one:** a phone is not expected to be faster than an i7-8700, and may be much slower; no phone figure exists.

**Phone figure: ABSENT.** No phone or ARM RandomX measurement exists in the repository (searched `bench/` and `testnet/results/`; the only RandomX measurement is the
i7-8700 file above, and the README says the main machine's figure is NOT YET MEASURED). Nothing here estimates one. What would produce it: the same example,
`randomx_verify_bench` (`node/base_layer/core/examples/`), built for the phone's architecture and run on it, and the result committed as `results/<device>-<date>.txt`.
Story 3.6 (the phone proof) is the natural carrier; it has not measured RandomX.

**Not in the repository, from the room's knowledge of RandomX and not re-read for this note:** light mode needs a cache of about 256 MiB, and the key changes on a
fixed schedule of Monero blocks, so a long check rebuilds the VM at each key change. The README measures one build at 0.36 s JIT; how many a chain-year needs is not
counted here. Memory of that size is the likelier limit on a phone than time.

**Beyond RandomX:** a header's work is only meaningful against the difficulty it must meet. The node derives that from a window of earlier headers
(`node/base_layer/core/src/proof_of_work/lwma_diff.rs`, `target_difficulty_window.rs`), so a wallet that checks work must also carry the window's timestamps and
difficulties, and recompute them. That is more code and more data than the hash. It is not costed here.

## 4. Three variants

**Full.** Check every header's merge-mining data, RandomX hash and difficulty from the genesis. Cost: section 2 and 3, 0.9 to 14.7 GB and 105 minutes (JIT, desktop) per
chain-year, and again every year after. Proves: the chain the wallet holds carries the work its headers claim, and which of two forks has more of it. Does not prove:
that this is the chain other people follow (an eclipse of every connection is still possible), nor that the work was honest to Monero (the check is the same one a node does).

**Sampling.** Check k headers chosen at random from N, not all. Arithmetic: if a fraction f of the headers is forged, the probability that k random picks all miss is
(1 - f)^k.
- f = 1 %, k = 300: 0.99^300 = e^(-3.015) = 0.049 (about 5 % miss); k = 459 gives 0.0099.
- f = 0.1 %, k = 3,000: 0.999^3000 = e^(-3.0) = 0.050.
- Time at 12 ms: 300 headers = 3.6 s; 3,000 = 36 s.
- **The cost is understated until difficulty is costed.** A sampled header's work cannot be judged without the difficulty it must meet, and the node derives that from a
  contiguous LWMA window of the headers before it (section 3). A sampled header therefore needs its window, so 12 ms a pick is not the whole cost of a pick.
- **A wholesale invented chain has f = 100 %**, so it fails any sample, but only if the wallet checks each header's work against a known minimum or the accumulated work; a
  chain whose difficulty is whatever its headers say passes any sample.
- **What it does not prove:** that no header is forged. A forged SUFFIX is the likely attack (a node serving its own fork of the last m blocks). To catch it with 95 %
  probability needs about k = 3N/m picks: for m = 1,440 (the rewind cap, `mechanisms.md` section 2, quoted) and N = 525,600, k is about 1,095, 13 s at 12 ms. A suffix is
  better caught by checking the **newest headers all the way**, and sampling the rest. Sampling also does not give a total of work, which is what decides between forks.
- A forged header that passes would be one a random pick did not touch; a determined inventor can forge ALL of them at no work cost if the wallet picks none it must
  answer for. Randomness must be the wallet's own and unpredictable to the node, and the node must not know which are checked until it has answered.

**Checkpoint-anchored.** Start from a founder checkpoint (I-8, `design.md` section 2.3) and check only the headers after it.
- **What it trusts:** the founder checkpoint key (one key, D-801), and the channel that delivers the checkpoint to the wallet. A checkpoint can vouch for history and
  cannot move money (I-8) but here it would stand in for all the work below it, which is a larger role than I-8 gives it for a node.
- **The chain before the checkpoint** is still only link-checked, as in Story 21.18 (hash, parent, note root); it is not work-checked.
- **Unavailable today:** no verifiable founder checkpoint exists on MainNet or TestNet until Story 23.8, so this variant cannot run there. Checkpoint delivery today is
  node-side (`SubmitAgcCheckpoint`, an operator's call to a node, `AGENTS.md`), not wallet-side: the wallet has no way to receive one.
- **What it needs that does not exist in the wallet:** the checkpoint's signature check. Since Stories 23.4 and 23.5 (D-844) the signature is hybrid, and **the SLH-DSA half
  on MainNet and TestNet is a placeholder until Story 23.8** (`AGENTS.md`, State of the code), so no founder checkpoint can be verified on those networks today. A wallet
  would also carry a second signature implementation.
- **Cost:** headers since the last checkpoint only. At a checkpoint every month (43,200 blocks, `mechanisms.md` section 2's epoch, quoted) the check is at most 43,200 x 12 ms
  = 518 s = 8.6 minutes on a desktop. The cadence of checkpoints is an operations choice and is not ruled.

## 5. A second implementation of the merge-mining check, outside `node/`

`wallet/tests/no_node_dependency.rs` keeps the wallet from importing anything from `node/` (D-41 item 3, D-91 section 2; it reads the manifest's dependency tables and refuses
any `path`, `git` or crate name of the node). The wallet's `Cargo.toml` has no `monero` and no RandomX crate today. So the check cannot be reused: it would be **written again**.

The code to repeat is in `node/base_layer/core/src/proof_of_work/` (non-test lines counted from the first `#[cfg(test)]`; the files also hold tests):

| symbol / file | what it does | non-test lines |
|---|---|---|
| `monero_rx/pow_data.rs` (`MoneroPowData`, `deserialize_with_mode`, `is_coinbase_valid_merkle_root`, `to_blockhashing_blob`, `randomx_key`) | the Monero data parse and the coinbase-prefix checks, including the two prefix wire formats of GHSA-3qmx-q9pv-f3m4 | about 703 |
| `monero_rx/helpers.rs` (`verify_header`, `monero_randomx_difficulty`, `try_parse_extra_bounded`, `aux_hash_position`, `create_block_hashing_blob`) | the header check, the extra-field parse, the merge-mining tag, the aux-chain position | about 713 |
| `monero_rx/merkle_tree.rs` and `merkle_tree_parameters.rs` (`MerkleProof`) | the merkle proof of the aux root | about 447 + 227 |
| `monero_rx/fixed_array.rs`, `error.rs`, `mod.rs` | bounded types and errors | about 152 + 94 + 50 |
| `randomx_factory.rs` | VM cache and the RandomX call | about 123 |
| `lwma_diff.rs`, `target_difficulty*.rs` | the difficulty a header must meet | not counted |

That is about **2,500 lines** of consensus code before the difficulty files, built on the `monero` crate (0.21, `node/base_layer/core/Cargo.toml:121`) and `randomx-rs` (1.6,
line 125), neither of which the wallet has.

- **Audit surface it adds:** the wallet gains a parser of attacker-supplied bytes (a Monero coinbase and its extra field), a merkle verifier, a native RandomX build and a
  difficulty recomputation: the same classes of code that GHSA-3qmx-q9pv-f3m4 was found in. The wallet would run this on a phone, where a parsing flaw is harder to patch quickly (an assumption of this note, not a measured fact).
- **Divergence risk:** it is consensus code twice. The two would have to accept and refuse exactly the same headers, or the wallet either refuses the true chain (a
  halt) or accepts a header the nodes refuse (a false assurance). The node's own rules change with height (`for_height`, `CoinbasePrefixMode`), so every rule change is
  two changes. The only guard would be shared test vectors, as the other cross-implementation pieces (hash, tree) have in `circuits/plonk/REGISTRY.md`.
- **Alternatives to a rewrite, not costed:** a small separate crate both the node and the wallet depend on (this changes the node's layout, which D-41 item 3 does not
  forbid but the guard test would need to allow for), or the wallet calling a verifier binary. Each is its own decision.

## 6. The trigger, and what it would change in the wallet's words

**Trigger (written so a later session can tell it fired).** Build this when ANY of these holds:

1. A `bench/randomx_verify/results/<phone>-<date>.txt` exists with a hash median of at most 50 ms (my proposed line, for the room to accept or change). The memory
   condition has no number and is **unmeasurable until a phone run names a ceiling**. Tell it fired: that file exists and its `hash_median_us` is 50,000 or less.
2. The wallet is offered to people who cannot run their own node or choose a second one (the premise of D-803). Tell it fired: `docs/wallet/wallet-ux.md` section 6.5 no longer says
   the wallet trusts its OWN node, or a release note offers the wallet without one.
3. The founder or the room rules that "mined" and "N blocks deep" must stop being a node's word for a hobbyist wallet. Tell it fired: a `D-` entry in `docs/decisions/decision-record.md` says so.
4. The public testnet shows a node serving an invented chain to a wallet in the field. Tell it fired: a deferred-work or findings entry names it with the logs.

Until one of them is true, nothing here is built. Triggers 1 to 3 are checkable from the repository; 4 is a recorded finding.

**What it would change in the wallet's words** (`wallet/src/words.rs`). Today these claim less because work is not checked; each would be revisited:

- `NO_WORK_CHECKED` (`words.rs:243`), used at `words.rs:223, 444-446, 600, 638, 747, 763, 780, 795, 800` (found by `grep` on 2026-12-09). It would be dropped or narrowed to say
  which variant ran (full, sampled, anchored) and what that proves.
- `chain_checked` (`words.rs:355`): "No proof of work is checked" would say how many headers' work was checked.
- `scanned_chain` (`words.rs:432`) and its callers (`words.rs:438, 457`): "the chain your node served and this wallet scanned" would become a chain with known work, and could say so.
- The evidence line at `words.rs:501` ("the work behind it is not checked").
- `docs/wallet/wallet-ux.md` sections 6.5 and 6.7a, which state that the header check asks for no work.
- **Tests that assert on `NO_WORK_CHECKED` and would change with it:** `wallet/src/words.rs:1451, 1454, 1457, 1495, 1497` (and 1490, a sentence of the same family),
  `wallet/tests/cli_send.rs:1062` and `wallet/tests/route.rs:749` (found by `grep`; not run).
- It would **not** change what a node can hide (a withheld payment, a false "not mined"), nor the wallet's trust in its node about which chain other people follow. Work
  shows that a chain cost something to make; it does not show that it is the chain the network follows.

**Dated note, 2026-12-11 (Story 21.31): the checkpoint half is built; the work check remains this note's.** The wallet now checks a founder checkpoint's hybrid signature
against the founder key compiled into it, keeps the newest one, and refuses a scanned chain that does not hold the checkpoint's block (`wallet/src/founder.rs`; `docs/wallet/wallet-ux.md`
section 6.7b). It checks no proof of work, before or after the checkpoint, so the checkpoint-anchored variant of section 4 is half built: its anchor exists, its work check does not.
On MainNet and TestNet no checkpoint can be made or checked until Story 23.8. The wallet's words say it: "This wallet checks no proof of work: a stolen founder key could vouch for an invented chain, and this wallet would call it vouched for."

`[CANDIDATE]`: nothing here clears I-9.
