# The MVP acceptance test — Story 6.0

> 💻 **Amelia, 2026-10-22.** Story 6.0, the MVP's acceptance test (`planning-artifacts/mvp-plan.md`, M4), on D-72 (it says ALL FOUR mechanisms, not "both"). **One scripted
> scenario on Story 4.1's ten-node private network, from a clean genesis, that exercises Mechanisms 1 to 4 and their interactions, and then checks the final state
> against `reference/phase1-math` replayed over the same inputs.** `[MEASURED]` came out of a run of `testnet/scripts/mvp_end_to_end.sh` on this machine (the files the tables quote
> are committed under `testnet/results/story-6-0/`); `[READ]` was read in a source file; `[DERIVED]` is arithmetic on measured values.
>
> ⛔ **Read section 5 before quoting any line of this document.** This is evidence of **agreement and arithmetic** on ten processes on one machine. Difficulty is 1, so **no proof of
> work is exercised**; the network is loopback, so **no propagation is measured**; it is a few dozen payments and items, so **nothing about scale**; and **nothing here is audited: I-9 stands.**

## 0. The answer

- ✅ **Green from a clean genesis, twice in a row, with no manual step between** `[MEASURED]`: two consecutive `mvp_end_to_end.sh` runs on a freshly started ten-node network each, 2026-10-22
  (`mvp_acceptance-20261022T030811.json`, `…T031349.json`; the logs are beside them). Each run brings the network up, runs the scenario (123 blocks, 13 epoch boundaries, two Foundation mints) and takes it down; the network was
  **down** afterwards (no `agc_node`, no `monerod`, no tmux session).
- ✅ **Every one of the 34,100 city counters, on every one of the ten nodes, equals the model's to the unit** `[MEASURED 2026-10-22, on the 34,100-city roster before D-806; not yet re-run on the 28,414-city roster of D-808, landed with Story 1.24 (nor on D-806's 28,536)]`: `agc_pay counters` reads `(demurrage_in, outflow)` of every roster city on each node; the model is
  `reference/phase1-math`'s own `Treasury`, `Award` and `FoundationState` replayed over the scenario's recorded inputs (`mvp_replay`, section 3). 3,900 cities held a non-zero counter; all 34,100 on all ten nodes matched.
- ✅ **All four mechanisms, and the interactions D-72 added this story for** (section 2): a payment, its demurrage settlement and the Foundation's boundary spill in **one block**; a Foundation spill and a city payout in
  **one epoch**; a Foundation payment to a person with a stated purpose; **a reorg across an epoch boundary** with all ten nodes byte-identical afterwards; the **year boundary** minting 3,000,000 AGC; **the block reward identical** with
  and without the Foundation (R-23, D-69).
- ✅ **DW-531 is closed by this story**: the Foundation's payment to a person is built and signed (`agc_pay foundation-pay`, LocalNet 1-of-1 signer), submitted as kind 5 to **a node that does not mine**, mined elsewhere, and in the body on all ten nodes.
  `check_no_localnet_seed.sh` is still green (section 4).
- ⛔ **This is not readiness for mainnet.** I-9 stands; the circuit, the award format and the Foundation payment format are `[CANDIDATE]` and unaudited (section 5).

## 1. What runs, and how to run it

```bash
testnet/scripts/mvp_end_to_end.sh            # the acceptance run: stops any network, starts a FRESH ten-node one, runs the scenario, stops it (also on failure)
testnet/scripts/mvp_end_to_end.sh --quick    # the development smoke run: ONE node, no partition, no year boundary (~3.5 min with the bring-up)
testnet/scripts/mvp_end_to_end.sh --build    # first build agc_node, agc_miner and agc_pay WITH the LocalNet Foundation signer feature, and the model replay
python3 -m unittest testnet/scripts/test_agc_live.py            # the harness's own logic, including the scenario's refusals and its independent value arithmetic
(cd reference/phase1-math && cargo test --release --bin mvp_replay)   # the model replay's own tests
```

~5 GB of free RAM for ten nodes: stop the loop's sessions first (`up.sh` refuses otherwise). On this machine the scenario itself took about **3 minutes** after the network was up and the whole wrapper
about 5 (`[MEASURED]`: the scenario includes a partition that healed in about 51 s; the full-roster read took about 41 s for ten nodes in parallel). Watch it read-only with `tmux attach -r -t agc-testnet`.

| piece | where |
|---|---|
| the scenario | `testnet/scripts/agc_live.py mvp` (the established harness: it reuses `mine`, `pay`, `counters_on_all`, `require_foundation_agreement`, `cmd_partition_heal`, the Mechanism 4 permutation model) |
| the wrapper | `testnet/scripts/mvp_end_to_end.sh` (beside `mechanism4_e2e.sh`): fresh network up, scenario, network down |
| the model replay | `reference/phase1-math/src/bin/mvp_replay.rs` (no dependency; the crate's own arithmetic) |
| the wallet tool | `node/applications/agc_node/examples/agc_pay.rs`: new `foundation-pay` (needs `--features localnet-foundation-signer`), `award --sign-as`, `counters`, `value` |
| the epoch | consumed, not built (D-52): LocalNet's `AGC_BLOCKS_PER_EPOCH` is 10, by configuration; the script reads `constants/src/lib.rs`, asserts MainNet is still 21,600 and TestNet 720, and refuses to run on an uncommitted edit of it |

The Foundation payment is signed with **LocalNet's published, worthless 1-of-1 key** (Story 8.7d, D-206). The key's seed is compiled only under the `localnet-foundation-signer` Cargo feature, which no release profile enables: the
`agc_pay` that signs is a feature build, a default-features `agc_pay` has the subcommand and **refuses** it (and carries no seed), and the wrapper refuses to start with a node or `agc_pay` that lacks the feature.

## 2. The scenario, step by step `[MEASURED]`

The cities are chosen from the frozen permutation so the interactions land where D-72 asks for them: the **payer's city** is the first city spilled to in epoch 1; the **award city** is a Z5 city spilled to in epoch 3.
Blocks 1-2 pay the payer's note key; every other block pays a miner wallet whose coinbases the script reads back through the nodes' own routes (R-23).

| height (epoch) | what happens | what is asserted, and against what |
|---|---|---|
| genesis | the network starts | all ten: one tip, one Foundation digest, balance `2,985,000,000,000,000` (3,000,000 AGC minted, epoch 0's decay taken), one signer, threshold 1; equal to the harness's Python model |
| 10 (1) | **a person pays a person**: a real proof (6,920 B), the note one epoch old, `owed = 43,980,444,140`, to city 3443. The block also opens epoch 1, where the Foundation spills to 300 cities, city 3443 among them | spent on all ten; **city 3443's counter moved by exactly `owed` + the spill (49.75 AGC) = 93,730,444,140** on every node; a second spilled city moved by the spill only; the award city by nothing; the Foundation equals the model. **One block carries the payment, its demurrage settlement and the boundary spill** |
| 10 | the same note offered again to another node | refused with the node's own reason, `NullifierAlreadySpent`; the note is spent once; the counter does not move |
| 10 | the recipient's wallet scans each node | finds the 100 AGC note **without the sender's help**, at one leaf on all ten (`GetAgcEncryptedOutputs`, `GetAgcCiphertexts`) |
| 19-20 (2) | **city 4747's key signs three awards**; first, an award for city 4747 **signed by another city's key** | the wrong-key award is refused (`the signature does not verify under the city's own key`); the three are accepted (live 3); the nodes' counters equal the model |
| 21 (2) | **the cap, to the unit**: the model says the largest award the city can still claim this epoch is `133,333,263,214`; the node is offered one unit more, then exactly that | `133,333,263,215` refused by `§5.2a, the fee exceeds the epoch's commitment cap`; `133,333,263,214` accepted. The model's own `Treasury` reached the same verdict for both |
| 21 (2) | **two workers claim from their own wallets**: each award's first sync binds the payee | accepted; the award table (counts and digest) agrees on all ten |
| 29 → 30 (3) | **epoch 3 opens**: the Foundation spills 49.25 AGC to city 4747 | in that one block, with no item of the city's in it, the award that expired in epoch 2 (never synced) **leaves the live set (4 → 3)**: lazy expiry by a credit (D-129); the spill moved the counter by exactly the equal share |
| 31 (3) | **release 1 in the epoch the city was spilled to** (a Foundation spill and a city payout in one epoch); a sync against the expired award; the same link offered again | release 1 paid `25,000,000,001`; the sync is refused (`no live award … never registered, or pruned`); **the replayed link is refused** (`progress must strictly increase`) and pays nothing |
| 41 (4) | release 2, and award x's first tranche (45 AGC); the edge award, expired after epoch 3, is pruned by the city's own items | live 3 → 2 (a city that acts regains its cap, D-132); counters equal the model |
| 42 (4) | **award x cancelled mid-flight** | the paid 45 AGC stays paid; **only the remainder, 45 AGC, returns** (in the model: every award's whole total went in at registration, and exactly what was paid plus the remainder came back); the city's outflow moved by the **item's fee only** (14,784 = 132 B x 112); a release against the cancelled award is refused |
| 51 (5) | the last link of award w | **the payee's own scan on all ten nodes finds `25,000,000,001 + 25,000,000,002 + 50,000,000,004 = 100,000,000,007` exactly**: no dust (the total carries 7 spare units so a per-slice floor would show) |
| 52 (5) | **the Foundation pays a person**: 5,000 AGC for *"Lagos translation of the wallet guide"* (the purpose names the work, never a person: I-2), signed with the LocalNet signer, **submitted to node 5, which mines nothing**, relayed, mined at node 0 | `paid = 1`, one digest and the model's balance on all ten; the recipient's own scan finds the note on every node; refused with a named reason: a replay of the sequence number, a payment below 1 AGC, a payment with no stated purpose |
| 57-71 (5-6) | **a reorg across an epoch boundary**: the network splits 5 \| 5 at height 57; the boundary at 60 is inside both sides (A mines 6, B mines 11); the Foundation's second payment (2,500 AGC) is offered to half B only | before the heal, half A has paid 1 and half B 2, with different digests; after it all ten are on B's tip, **byte-identical at every height 0..71 (720 hashes)**, paid 2, the Foundation equal to the model (healed in 51.8 s and 51.1 s) |
| 119 → 120 (12) | **the year boundary** | cumulative issuance rises by exactly **3,000,000 AGC in the one block** on all ten, one digest, equal to the model |
| 123 | **the final state** | see section 3 |

At the end the script also checks:

- **R-23 / D-69, the block reward identical with and without the Foundation** `[MEASURED]`: the miner wallet's and the payer's coinbases (blocks 1 to 121, every matured one) are read back through the nodes' routes; **each equals the emission
  curve's reward (`reference/phase1-math`'s `emission_schedule`) plus exactly the fees the harness knows that block carried**, on a chain with two Foundation mints, thirteen spills and two Foundation payments. The only residue is block 10's, and it is
  exactly the payment's own fee, `112 x 6,920 B = 775,040`.
- **The three issuance streams** `[MEASURED]` (a figure of the model for the second): block rewards for blocks 1..123, Mechanism 1's mint at payout (95.746 AGC, the part of the awards' payouts that collected demurrage did not cover), and the Foundation's 6,000,000 AGC. The
  identity the nodes' own numbers allow is checked: **the Foundation's issuance = its balance + what it spilled + what it paid out**, and **the sum of every city's `demurrage_in` = the payments' `owed` + the spill**.
- **D-7, the wallet shows what it really owns** `[MEASURED]`: B's 100 AGC, received in epoch 1, is shown 11 epochs later as **94.635457981 AGC** (owed 5.364542019), the figure the consensus rule gives, computed here independently in Python.
- **Thirteen distinct spills** (epochs 0 to 12): every epoch's group is exactly 300 distinct cities, and consecutive epochs' groups are disjoint; the equal split's remainder (0..299 base units) stays with the Foundation.

## 3. How the check is against the model, not against itself

The harness **records what it did** (a payment's `(city, owed, age)`, each award's city, total, expiry and wire size, each sync, release and cancellation, each Foundation payment's amount and fee, and every item the node refused) in a line-based event
log, and feeds it to `mvp_replay`. That binary replays it through `reference/phase1-math`: `Treasury` (the cap, `available`, the fee, mint at payout, encumbrance), `Award` (the ratchet, `due` from the total), the lazy prune, `FoundationState`
(mint, decay 995/1000, equal split over the epoch's 300 cities of the frozen permutation) and `owed` from the frozen `k_table.bin`. It prints the counters the model says the network must hold. The script then diffs.

- **Order is the node's** (`judge_items`): the boundary settles and every credited city's epoch opens first (the cap is a snapshot of the boundary), then the payments' credits, a touched city's expired and settled awards are pruned, then awards, stage actions, cancellations, then the Foundation's payments.
- **A refusal is also an input.** Every item the node refused is recorded as `refuse at H ...`; the model must refuse it too, and the replay exits non-zero if it would **accept** an item the node refused. (The cap probe, the replayed link, the sync against an expired award and the release against a cancelled one are checked this way; a signature is not modelled, so the wrong-key award is checked by the node's stated reason.)
- **The cap is probed to the unit**: the model says the largest award it accepts (`probe`), the node is offered one unit more (refused) and exactly that (accepted).
- **A payment's `owed` is checked too**: the replay requires that some note the payer held explains `owed = owed(amount, k(age))` through the frozen table.
- **The result is compared after every step that moves a counter, and at the end**, on every node, to the unit: counters of the payer's and the award city after each step, the Foundation (`/get_agc_foundation`: balance, cumulative issuance, paid, and one digest across all ten), and at the end every roster city (34,100 in the 2026-10-22 runs; 28,414 since D-808 landed with Story 1.24; 28,536 under D-806 between). The Foundation is cross-checked three ways before its first payment (the nodes, the harness's Python model, the replay).
- `mvp_replay` has its own tests (`cargo test --release --bin mvp_replay`): the cap probe is exact (`max + fee` = 100 AGC, 10 % of a Z5 city's 1,000 AGC at epoch 3; D-209, no floor), the tranches sum to the total with the dust test, a cancellation returns only the remainder, a payment whose `owed` no note explains is refused.

## 4. Checks run beside it

- `testnet/scripts/check_no_localnet_seed.sh --no-self-test` **green** `[MEASURED]`: the default-features release `agc_node` does not carry the signer's seed. A default-features `agc_pay` does not either and refuses `foundation-pay` by name. (The script's own self-test builds a second feature binary into a separate target directory; this story did not repeat it: the grep was shown to find the seed in the feature binary and in the feature `agc_pay` directly. The script overwrites `node/target/release/agc_node`: run `up.sh --build` or `mvp_end_to_end.sh --build` afterwards.)
- `python3 -m unittest testnet/scripts/test_agc_live.py`: 74 tests (4 are this story's). `cargo test --release` in `reference/phase1-math`: green, 4 of them the replay's. `cargo test --release --example agc_pay`: 5 green (one new: an award signed as another city verifies under that city's key only).
- The first quick run (two nodes) found one harness defect, a missing directory for the award files, fixed before any committed run. A first pair of green ten-node runs (`earlier-revision/`) ran on an earlier revision of the harness (before the
  control-city assertions in block 10 and before `--quick` ran on one node); it is kept as a dated record, and the pair named in section 0 ran on the committed harness (each result's `harness_sha256` equals the scripts in the tree). A one-node `--quick` run
  also passed (`mvp_end_to_end.sh --quick`, 1 node, 1 minute 12 s of scenario). The results' build record shows `node_tree_uncommitted_files: 1`: that file is `agc_pay.rs`, this story's own change, uncommitted when the runs were made.

## 5. ⛔ What this does NOT show

**Named, not footnoted.** None of this is a gap in the test; each is a different test, or a different story, or I-9.

1. **No proof of work.** LocalNet fixes AGC's difficulty at 1 and the regtest `monerod` runs at difficulty 1: the miner never searches for a nonce. "Heaviest chain" is "longest chain" here. Monerod and every node verify the tag and the RandomX hash, but nothing exercises mining (`private-testnet.md` section 6).
2. **No propagation.** Ten processes on one loopback interface: no latency, bandwidth or loss. The run shows the nodes **agree**, not how a block or an item travels a real network. Items (awards, syncs, releases, a cancellation) were offered to the miner's own node and travelled only in the block that carried them; the one item that crossed the relay was the Foundation's first payment (submitted to a node that mines nothing). Relay is Story 9.9's leg (`agc_live.py relay`), block push Story 9.10's, large blocks Story 4.5's.
3. **No scale and no throughput.** A few dozen payments and items in 123 blocks of an epoch length of ten. A ten-block epoch runs demurrage about 2,160 times faster in wall clock than a real one, so **no rate** a holder would experience is measured (D-89 section 3). Epic 6's 6.2 and 6.3 are the scale stories, deliberately outside the MVP.
4. **No audit: I-9 stands.** The payment circuit, the award and cancellation formats, the first-sync scheme and the Foundation payment's format are `[CANDIDATE]`; Noir and Barretenberg are pre-release. A green run clears no gate and is **not** readiness for mainnet.
5. **No real Foundation key, no m-of-n in a block.** The signer is LocalNet's published 1-of-1 key (D-206); on every other network it is a placeholder nobody holds. The founder's real key is an operations task before genesis (DW-532). A 2-of-3 council is a unit test, **not** a live run.
6. **The model covers the money, not the cryptography.** A signature, a hash-chain link and a proof are the node's: the replay takes a recorded item as accepted (the node accepted it) and a `refuse` line as a refusal it must reach **on the money rules alone**. The wrong-key award is therefore checked by the node's reason, not by the model.
7. **No node read exposes `minted`** (Mechanism 1's mint at payout) **or a city's `available`**, so the three-stream identity's middle term and "the remainder returns" are shown through the model and the nodes' counters (the cancellation moved the outflow by the item's fee only, the cancelled award pays nothing more, and the model's encumbrance returns exactly the remainder), not by a direct read of the encumbrance.
8. **Mechanism 4's cities are the model's.** There is no node read of which 300 cities a spill selected; the 300 are the model's and each one's credit is read off every node (all 28,414 counters since D-808 landed with Story 1.24; 28,536 under D-806), as Story 8.7 did.
9. **One partition, 6 blocks deep, one topology, one machine.** Nothing here goes near `MAX_REWIND_DEPTH` = 720; there is no restart, no kill and no failpoint in this scenario (Stories 2.10, 8.7 and 9.4 hold those legs); a near-complete mesh of ten nodes.
10. **One city's awards.** The Mechanism 3 walk is one city, three awards and a Z5 zone's numbers; a Z1 city's cap and a city across a term boundary are model tests (`phase1-math/tests/terms.rs`), not this scenario.
11. **Anonymity is not tested.** The payment publishes `(city, owed, age)` (this run's statement; `(city, owed)` since Story 24.7a, 2026-12-09) and the Foundation payment's recipient key is public (D-89 section 5); that is design (K-2), recorded, not exercised; the amended K-2 of 2026-12-11 (`docs/design.md`, Story 22.30, D-923) says what else it makes public.

## 6. For the stories after it

- **Story 1.12 / Epic 7** (freeze and audit): this is the live evidence the frozen formats and arithmetic ran together; it is not a substitute for the review.
- **Story 4.5, Epic 6** (relay of large blocks, a public testnet): run this scenario on whatever network they stand up; `--quick` needs only one.
- **Wallet stories** (Epic 3, 9.13): `agc_pay value` and `scan` are the wallet crate's own functions, so a change to them shows here.
