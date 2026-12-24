# Known-issue ledger (index)

`DW-nnn` ("deferred work") ids are cited throughout the code. Each names a gap, a finding or a piece of owed work recorded during development. This is the index at source commit `b112ac868ad5`: 1944 entries, 1428 of them not closed.

- New issues are **not** added here. Use the issue tracker, or [`SECURITY.md`](../../SECURITY.md) for anything exploitable.
- The summaries of 536 open entries rated medium or above, or unrated, are withheld until the maintainers have decided how each is disclosed. If your work touches one, ask a maintainer.
- "Resolved by" lists the story or decision the record names, where it names one.

| Id | Severity | Status | Resolved by / see | Summary |
|---|---|---|---|---|
| DW-1 | low | Open |  | Treasury::inflow/available panic via .expect() on an out-of-range zone instead of propagating an error, unlike deposit_in's own Result-based rejection. |
| DW-2 | medium | Resolved |  | Treasury.zone: usize derives Default, silently defaulting to 0 (Z1, the largest annual rate) for any Treasury built without explicitly setting zone. |
| DW-3 | low | Open |  | Three planning-artifact docs still describe the pre-D-9 contradiction this story fixed. |
| DW-4 | low | Open |  | The R-14 random-walk test only exercises zone 0 (Z1); the other four zones never get a long random walk at their own magnitudes. |
| DW-5 | low | Open |  | annual_deposit_matches_economy_md_zone_table pins ANNUAL_DEPOSIT against a second hardcoded literal in the test, not a live read of docs/economy.md. |
| DW-6 | low | Open |  | Treasury::available has no check for outflow exceeding inflow (pre-existing, not caused by this story, but now compounds with the new zone-related panic paths in inflow). |
| DW-7 | low | Open |  | Follow-up review still recommended for 1-18-realign-reference-phase1-math-with-the-final-economy after the damping cap was spent |
| DW-8 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-9 | low | Open |  | The 45 sub-threshold territorial-capital rows `cities15000.txt` carries below the roster's population cutoff (largest: Nuuk at 14,798) are named only in a code comment *(D-806/D-807, 2026-11-13: the roster is now the UN-first list and it... |
| DW-10 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-11 | low | Open |  | Follow-up review still recommended for 1-17-freeze-and-commit-the-city-roster-with-its-sha256 after the damping cap was spent |
| DW-12 | high | Resolved |  | Tari's inherited security-fix activation heights (c29 bipartite verification at 350,000 on mainnet, 900,000 on testnet, plus the RandomXT pow_data, strict Merkle, aux-chain depth and derived-coinbase |
| DW-13 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-14 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-15 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-16 | low | Open |  | Stale Tari identity remains around the renamed binary: `start_minotari_node*` launch scripts, the executable finder in minotari_mcp_common, `TARI_NETWORK` in scripts and workflows, and a silent fallba |
| DW-17 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-18 | low | Open |  | The console wallet's pre-mine commands still exist, and `get_pre_mine_file_name` names `mainnet_pre_mine.json` and `testnet_pre_mine.json`, which do not exist. They now find no pre-mine items instead  |
| DW-19 | low | Open |  | The config presets still carry `[igor\|esmeralda\|stagenet\|nextnet.base_node]` sections and no `[testnet.base_node]` section. |
| DW-20 | low | Open |  | CI still does not run the integration test targets (`tari_core` `tests/`, the cucumber suite) or `minotari_offline_signer` and `tari_integration_tests`, which need `libdbus`. Their stale Tari address  |
| DW-21 | low | Open |  | GitHub Actions in every CI job are referenced by mutable tags (`actions/checkout@v4`, `actions/cache@v4`, `actions/setup-python@v5`, `dtolnay/rust-toolchain@stable`), not commit SHAs. |
| DW-22 | low | Open |  | With the pre-mine gone, the inherited Tari curve's inflating tail (1% a year of current supply) starts earlier and lower. On testnet it starts at block 3,628,821 at 577 T/block, where Tari's started a |
| DW-23 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-24 | low | Open |  | The spike harness (start_case.sh, driver, analyze.py) has no timeouts, argument validation or duplicate-run guards, and hard-codes machine-specific addresses. |
| DW-25 | low | Open |  | Follow-up review still recommended for 1-8-settle-block-timing-under-merge-mining after the damping cap was spent |
| DW-26 | medium | Resolved | Story 14.8 | Remove the empty-pow_data tolerance from LMDBDatabase::insert_best_block and BlockBodyFullValidator by giving every test fixture real Monero merge-mining data. |
| DW-27 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-28 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-29 | low | Open |  | The cucumber harness never spawns the merge-mining proxy, so MergeMining.feature cannot pass. |
| DW-30 | medium | Resolved | D-919, D-816, Story 1.25 | Settle the MainNet RandomXM genesis min_difficulty, which D-21 handed to Story 2.2 and which is still Tari's 12,000,000; it needs a launch-hashrate figure that depends on Q-C2 and a stop-and-ask on a genesis-frozen constant. |
| DW-31 | medium | Resolved | Story 14.8 | get_fork_height_for_candidate_header errors with ValueNotFound when an orphan's parent sits above the local tip height, instead of continuing the walk. |
| DW-32 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-33 | medium | Resolved | Story 17.3, Story 14.8 | No CI job runs the compressed-point codec's unit tests or its committed-proof test, although they gate the wire format Stories 2.6 and 3.3 will reuse. |
| DW-34 | low | Resolved | Story 14.8 | The codec must move out of the bench tree, into a shared crate with its own committed lock and a hash pin, before the node (Story 2.6) and the wallet (Story 3.3) can call it as the one consensus imple |
| DW-35 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-36 | low | Resolved | Story 17.3 | vbench's "in-process" verify is a `bb` child process spoken to over pipes, so its timings include pipe overhead and the docs' "in-process" is imprecise. |
| DW-37 | medium | Resolved | Story 13.11, D-227 | Settle how the note tree's 2^32-leaf capacity is handled before the verification key is frozen: the circuit and the design fix depth 32, and nothing in docs/ says what happens when the tree fills. |
| DW-38 | medium | Resolved | Story 17.3, Story 14.8 | Run the payment circuit's tests in CI: nargo test, nargo fmt --check, the harness suite and mutants.py. |
| DW-39 | low | Resolved | Story 17.3 | Correct the "in-process" label on the barretenberg-rs verify timing: the measured backend is PipeBackend, a child bb process over a pipe. |
| DW-40 | high | Resolved | Story 14.8, D-234, D-811 | The consensus rule for the 31 reserved tag-field bytes (1..31) is unstated, so D-17's "tag lookup can follow without a format fork" is unproven. |
| DW-524 | high | Resolved | Story 9.12, D-205 | A first release is accepted the moment the sync is in a block, so a reorg that orphans both lets a miner re-bind the award (the first release publishes k1). |
| DW-525 | medium | Resolved | Story 9.11, D-205 | A city at its epoch cap cannot pay a sync or release fee, so a key holder or an exact-cap award strands every worker of that city for the epoch. |
| DW-526 | high | Resolved | Story 9.13, D-141, D-205 | The wallet cannot do D-203 option A's duties: one pk per seed in the address text, a scanner that matches one pk, a selector that prefers older notes, no sweep. |
| DW-41 | high | Resolved | Story 17.3, Story 2.6 | Downstream specs and fees.md still carry the superseded scan and byte figures, and Story 2.6's "serve byte 0 of each tag field" endpoint is wrong as written. |
| DW-42 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-43 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-44 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-45 | low | Open |  | AGENTS.md's "Compute never does. Bytes do." is now incomplete: true for a verifying node, not for a wallet scanning every output. |
| DW-46 | low | Resolved | Story 16.2 | With no outgoing ciphertext, a sender cannot recover sent notes after a restore or prove payment; this is written only in a code comment. |
| DW-47 | low | Open |  | The bench scanner takes one epoch per block context, but a real transaction carries its own epoch, so Story 3.2's scanner must take it per transaction. |
| DW-48 | medium | Resolved | Story 17.3, Story 14.8 | The third deferral above (ledger DW-42) was written before review pass 2 and now points at the wrong hash: it asks for the labelled-alternative BLAKE2b ct_binding() to be frozen as consensus, but |
| DW-49 | low | Open |  | D-31 says the city counters are about 480 KB while design.md §4.7 says 1.09 MB. *(Both superseded by D-806: 28,536 × 32 B = 913,152 B, about 0.9 MB.)* *(2026-11-14: today's figures are 28,414 cities (D-808, `CITY_COUNT` in `mechanisms.md... |
| DW-50 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-51 | low | Open |  | epic-1-context.md and planning-artifacts/epics.md still list Q-C4 as open. |
| DW-52 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-53 | low | Open |  | No CI job runs the fee model's assertions, so a drifted model is caught only when someone runs it by hand. |
| DW-54 | low | Open |  | check-stories.py reports Q-C28 as an orphan question (consumed by Story 1.6, closed by no story). |
| DW-55 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-56 | medium | Resolved | Story 1.25 | EmissionSchedule::supply_at_block panics once cumulative AGC supply exceeds u64::MAX (~year 30, economy.md §8), because MicroMinotari is u64 everywhere in the forked node; nothing in |
| DW-57 | low | Open |  | Two node-side regression tests now pin values computed from the same EmissionSchedule code they test, rather than an independent oracle; Tari's own mainnet schedule served that role before this story |
| DW-58 | low | Resolved | Story 2.6t | The disabled test file chain_storage_tests/chain_storage.rs still calls the removed ConsensusConstantsBuilder::with_emission_amounts, so it would fail to compile if its module were ever re-enabled. |
| DW-59 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-60 | medium | Resolved |  | RootWindow and NoteTree's backing stores grow without bound — nothing evicts roots or undo-journal entries older than the 100-block window. |
| DW-61 | medium | Resolved | Story 2.6b, Story 2.5 | No shared/atomic transaction spans the note-tree, nullifier-set and root-window commits, so a crash mid-block could leave the three stores at inconsistent heights. |
| DW-62 | medium | Resolved | Story 2.6b | Within one store, an open block's writes reach disk before its undo data does, and there is no way to abort an open block, so a crash or a failed transaction mid-block leaves uncommitted state that |
| DW-63 | low | Open |  | The nullifier set writes a by_height record for every block, even one that spends nothing, and never removes it, so its storage grows with block count rather than with use. |
| DW-64 | high | Resolved | Story 2.6o, D-110, D-126 | Story 2.6's own validator, mempool, block-width state and view-tag logic are real and tested, but none of them is wired into the live node — D-38's "physical swap-in" (retyping `Block`/`BlockHeader`/`Transaction` off Mimblewimble) remain... |
| DW-65 | high | Resolved |  | `PaymentValidator` has no genesis-frozen, sha256-pinned verification key to check against, unlike `k_table.bin`. |
| DW-66 | medium | Resolved | Story 2.6 | The node does not read or sha256-verify `k_table.bin` from disk at startup; `PaymentValidator` rebuilds the table in-process via `KTable::frozen()` instead. |
| DW-67 | low | Resolved | Story 17.3, Story 14.8 | Two I/O-matrix rows ("wrong k", the D-17 ciphertext binding) surface as the generic `ProofVerificationFailed` reason rather than a row-specific named reason, because the node never accepts a wire-supplied `k` or ciphertext digest to comp... |
| DW-68 | medium | Resolved | Story 2.6o, Story 4.5, Story 2.6c | Compact block relay is not re-keyed on the nullifier; `PaymentTransaction::short_id()` exists but nothing in the live comms/gRPC surface calls it. |
| DW-69 | medium | Partly open | Story 2.6c, D-33, Story 2.6d | *Summary withheld pending a disclosure decision.* |
| DW-70 | high | Resolved | Story 2.6o, D-110 | None of this story's validation/mempool/fee-arithmetic code is wired into the live node yet (BlockchainBackend, blockchain_database.rs, reorg.rs, ConsensusManager's real coinbase call site, the live |
| DW-71 | medium | Resolved | Story 2.6b | BlockWidthWindows::effective_median/max_block_bytes/width_penalty/push all rebuild their short and long-term windows from scratch on every call, an O(window) LMDB read (up to 262,800 heights) with no |
| DW-72 | low | Open |  | No test drives PaymentValidator::validate through a genuine Err from RootWindow::contains or NullifierSet::contains (a storage failure), only their normal true/false lookup paths. |
| DW-73 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-74 | medium | Resolved | Story 17.3 | vbench (from archive/experiments/noir-proof-size/vbench) becomes a direct production dependency of tari_core, in tension with AGENTS.md's framing of bench/ generally as dated measurement/evaluation scripts. |
| DW-75 | low | Open |  | BlockWidthWindows::rollback_to deletes abandoned heights one at a time in a loop rather than a ranged/batched delete -- a linear number of individual KV operations for a deep reorg. |
| DW-76 | low | Open |  | PaymentMempool::select_for_block's greedy fill assumes every transaction is the same wire size (true today, per D-33's fixed-size proof, but enforced only by a doc comment, not a runtime check). |
| DW-77 | low | Open |  | PaymentTransaction derives Serialize/Deserialize with no explicit wire-schema version/tag, unlike the frozen-vk/log_circuit_size discipline used elsewhere in the same module. |
| DW-78 | medium | Resolved |  | RejectReason::Internal(String) folds arbitrary lower-layer error text (storage, hashing) into the same enum whose stated purpose is to let a wallet show the user something true, with nothing |
| DW-79 | low | Open |  | BlockWidthWindows::rollback_to deletes abandoned heights one at a time in a loop rather than a ranged/batched delete -- a linear number of individual KV operations for a deep reorg. Distinct from the |
| DW-80 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-81 | low | Open |  | block_width.rs's new a_rollback_survives_a_reopen test proves the rolled-back state survives a reopen, but never actually interrupts execution mid-transaction, so it cannot distinguish real LMDB |
| DW-82 | low | Open |  | PaymentMempool::select_for_block calls phase1_math::width_penalty, which asserts m > 0; m == 0 is unreachable via the only real call site today (BlockWidthWindows::effective_median floors at |
| DW-83 | low | Open |  | BlockWidthWindows::rollback_to's rewrite (2026-09-27, the atomic-write fix) now collects every abandoned height into a Vec before batching the delete, adding O(reorg depth) memory on top of the |
| DW-84 | low | Resolved | Story 14.8 | toolchain_pins::find_on_path selects the first PATH entry matching the name that is_file(), with no executability check. |
| DW-85 | low | Resolved | Story 14.8 | verify_pinned's hash check and the caller's later spawn of the same path are not atomic (a TOCTOU window between hashing and exec). |
| DW-86 | low | Open |  | PaymentMempool::revalidate returns RejectReason (the transaction-validity enum) for what is actually a mempool-internal storage failure, blurring this module's own stated |
| DW-87 | low | Open |  | No test confirms PaymentMempool::total_bytes() stays correct after revalidate() removes stale entries, nor exercises with_byte_limit combined with revalidate (e.g. a stale eviction freeing byte budget |
| DW-88 | low | Open |  | MAX_VIEW_TAG_RANGE (1,000,000) is a new operational limit recorded only as a source comment, with no design-doc record. |
| DW-89 | low | Open |  | The suite count "36 tests" in AGENTS.md and reference/phase1-math/README.md is stale: the crate now runs 57 tests. |
| DW-90 | low | Open |  | an internal planning record (not published) crashes on spec-2-6a-wire-payments-into-the-node.md. |
| DW-91 | medium | Resolved | D-27, D-29, D-28 | epic-1-context.md still lists Q-C1, Q-C2 and Q-C4 as open and blocking genesis; all three are closed (D-25 to D-31). |
| DW-92 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-93 | medium | Resolved | Story 17.3 | D-34 (ii), "the default block template is rational", cannot be checked on the running nodes yet: the private network mines coinbase-only blocks, because no AGC payment can enter a live node's mempool. |
| DW-94 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-95 | low | Resolved | Story 14.8 | Nodes' `list-reorgs` does not record a reorg that arrives through header sync (the partition test's heal is one): only tip switches from propagated blocks are recorded. Story 4.3's checkpoint rule has |
| DW-96 | low | Open |  | localnet fixes AGC's difficulty at 1 (RandomXM min = max = 1), so the private network can only show "heaviest chain = longest chain": the heaviest-chain rule has never been exercised with unequal |
| DW-97 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-98 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-99 | low | Resolved | Story 20.23 | Restart is tested for one node only (a non-miner that is not the seed). Not tested: restarting node 0 (the only configured seed; a cold node with no peers waits out a 120 s DHT bootstrap timeout), |
| DW-100 | low | Open |  | The partition test has one winner and one topology: B (nodes 5-9, no seed) must be heavier (--blocks-b > --blocks-a is enforced), so "heaviest" cannot be told from "longest", "latest" or "side B"; the |
| DW-101 | low | Open |  | The harness's own tests (python3 -m unittest testnet/scripts/test_agcnet.py, 50 tests) run in no automation: .github/workflows/ci.yml does not call them, so a change that breaks the emission oracle or |
| DW-102 | high | Resolved |  | AgcBlock's note_leaves takes ONE coinbase maturity M, but mainnet inherits Tari's launch ramp (720, 540, 360, 180 blocks at heights 0, 5,040, 10,080, 15,000), so a lookup of M at height h skips the coinbase notes of the blocks between h-... |
| DW-103 | low | Open |  | A block is decoded (every proof run through vbench::codec::decompress) and then validated (PaymentValidator::validate decompresses the same proof again), so each payment pays the 8-13% decode cost twice. |
| DW-104 | low | Open |  | PaymentValidator::validate does not check that root, nullifier, out_recipient and out_change are canonical field elements, so a hand-built in-memory transaction with one at or above r reaches bb, which refuses it as an error and forces a... |
| DW-105 | low | Resolved | Story 14.8 | circuits/payment/vk/regenerate.sh --check runs in no automation, so a circuit change that forgets to regenerate the committed vk is caught only by the tari_core payment tests. |
| DW-106 | medium | Resolved | D-86, Story 2.6d | A block's hash and proof of work do not cover its proof bytes (body_root leaves them out, H-7), so a relayed copy of an honest block carrying a canonical but invalid proof shares its hash: Story |
| DW-107 | medium | Open | Story 15.1, Story 15.2, Story 15.3 | *Summary withheld pending a disclosure decision.* |
| DW-108 | low | Open |  | AgcChainState keeps one chain-index record per height forever (the block hash, the difficulty facts, the cumulative emission and the coinbase `(pk, tag_field, amount)`), and the coinbase queue is therefore never pruned: about 200 B a block. |
| DW-109 | medium | Resolved | Story 2.6b, D-53 | RootWindow::contains reads up to 100 stored roots per payment, one point read each, so validating a block of ~77,000 payments does up to 7.7M reads (each a lock and, on LMDB, a read transaction) before any proof is verified. |
| DW-110 | medium | Partly open | D-53, D-42, Story 2.6c | *Summary withheld pending a disclosure decision.* |
| DW-111 | low | Resolved | Story 2.6b, D-53, Story 2.6d | AgcChainState hands the merge-mining check the AGC genesis block's hash as the aux-chain id, while the live merge-mining id is still the Mimblewimble genesis's until Story 2.6d swaps the genesis. |
| DW-112 | high | Resolved | Story 2.6c | AgcChainState has no bad-block list, which the legacy header validator checks first (`check_not_bad_block`): a block with valid proof of work and one bad proof can be resubmitted, and the node pays for its payments every time. |
| DW-113 | medium | Resolved | Story 2.6c, D-62, D-42 | MAX_REWIND_DEPTH is a bound without a policy: a legitimate reorg deeper than it is refused with `RewindTooDeep` and nothing says what the node then does. |
| DW-114 | medium | Resolved | Story 2.6c | `AgcChainState::reorg` leaves the chain at the last block applied when a block of the new branch is refused; legacy `reorganize_chain` restores the old branch. The caller owns the restore, and no caller exists yet. |
| DW-115 | medium | Partly open | Story 2.6i, D-97, D-94 | *Summary withheld pending a disclosure decision.* |
| DW-116 | high | Resolved | Story 2.6c, Story 6.3 | `PaymentMempool::new()` sets `max_bytes: None`, an unlimited pool, and `revalidate` runs once per block over every pending transaction. |
| DW-117 | low | Resolved | Story 2.6d | Two legacy `lmdb_db/` doc-test examples could never build and were deleted, not repaired. |
| DW-118 | high | Resolved | D-62, Story 2.6c, D-53 | Duplicate output commitments are in no Story 2.6c frozen matrix: an owed renegotiation that blocks 2.6c's START. |
| DW-119 | low | Open | Story 6.4 | The root window's undo records and the note tree's journal are kept for every height; only the root window's rows, undo records and index entries are now evicted. |
| DW-120 | medium | Resolved | Story 2.6q, Story 2.6d | `tests::horizon_sync::test_consecutive_horizon_sync_from_prune_node_happy_path` wedged for about 2 h, twice, during Story 2.6b's first fix round, and has not reproduced since. |
| DW-121 | medium | Resolved | Story 2.6b, Story 4.2 | `merge_mining_every_leaf_order_of_two_chains_and_more_is_accepted` (Story 4.2's `dual_aux_merge_mining` test) fails about 3 runs in 100, alone or in the suite, so the stated CI command is intermittently red. |
| DW-122 | low | Ruled | D-63 | The post-commit committed-root check is owed: `stage_and_commit`'s equality was deleted as a tautology, and the one check that would mean something is not built. |
| DW-123 | medium | Resolved | Story 16.12, D-55 | The inherited `LMDBDatabase::insert` resize (`node/infrastructure/storage/src/lmdb_store/store.rs:576-587`) is a `&self` method on a `Clone` handle that calls `unsafe` `LMDBStore::resize` while another handle's transaction may be active. |
| DW-124 | high | Ruled | D-63, D-55, D-56 | A reorg's refusal and commit are two code paths: the property "every check that can refuse a block runs before the first write of a reorg, and the two paths call one function" is not yet a universal. |
| DW-125 | medium | Ruled | D-63 | `check_aligned` compares tips and the chain index only, not content counters: what "aligned" means is a design decision entangled with fork choice. |
| DW-126 | medium | Ruled | D-63 | `reload` does not call `check_aligned`: a recovery that rebuilds the engines can come back misaligned and not know it. |
| DW-127 | high | Ruled | D-63, D-42, D-62 | Poison is not durable and has no operator repair path. |
| DW-128 | low | Ruled | D-63 | `apply_genesis` skips the width windows silently (D-30's implicit prefill): the skip is a convention `check_aligned` honours, not a named state. |
| DW-129 | medium | Ruled | D-63, D-55 | There is no rejection-set pinning test: nothing fails by name when a new variant of `AgcStateError` can refuse a block or a rewind. |
| DW-130 | low | Open | Story 6.4 | The root window's `root -> height` index leaks an entry when a rewind restores a height below the floor; the note-tree and chain-index journals are not pruned. |
| DW-131 | high | Resolved | D-62, D-92 | Four room-authored consensus semantics in Story 2.6b are unratified, and until this entry existed NOTHING held the hold — 2.6b's `renegotiated:` line asserted that Story 2.6c may not start until the founder has them, while 2.6c's own `ow... |
| DW-132 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-133 | high | Resolved | Story 14.8a, D-813, D-234 | The payment circuit is structurally 1-in-2-out, so notes can only fragment and never merge — there is no consolidation path, and paying from n notes publishes n K-2 tuples for one logical payment. |
| DW-134 | medium | Resolved |  | agc_state_a_reorg_whose_first_block_fails_any_header_check_deletes_nothing_and_the_apply_gives_the_same_reason fails intermittently: its late-fault case races the wall clock. |
| DW-135 | medium | Resolved | Story 17.3, Story 2.6u | The suite runs against PaymentValidator standalone at agc_note_model false; it must be re-run flag-on and gain block-path cases after Story 2.6d. |
| DW-136 | medium | Resolved | Story 2.6d, D-92 | JR-9 junk-proof-flood defences (per-peer verify budget, scoring) are untested because the peer-layer code does not exist yet. |
| DW-137 | low | Open |  | A transaction whose root is not below the field modulus returns Internal(Non-canonical public input) rather than a named RejectReason. |
| DW-516 | low | Open |  | Whether an AGC wallet may editorialise about a city's size at all is a purpose question, not a UX or privacy one. |
| DW-138 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-139 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-140 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-141 | low | Open |  | Epoch 0 is never opened (no genesis open_epoch_all), so a claim in epoch 0 is rejected; Story 5.2 must wire claim/expire and decide who calls expire. *(2026-11-14: today's figures are 28,414 cities (D-808, `CITY_COUNT` in `mechanisms.md`... |
| DW-142 | medium | Resolved | Story 9.1, D-127 | CityCounters::release_tranche and ::expire take a caller-supplied epoch that is never checked against the open block's epoch, so a wiring that passes a future epoch expires an award early or releases |
| DW-143 | medium | Resolved | Story 17.3, D-224, Story 6.4 | The city journal is never pruned, and Story 5.5 makes every epoch-boundary record about 3.5 MB (34,100 whole-row before-images), so node state grows about 42 MB a year with no usage at all. *(D-806: about 3.0 MB, 28,536 before-images, so... |
| DW-144 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-145 | medium | Resolved | Story 17.3 | Hasher::new resolves `bb` from PATH and sends the spend key to it before only a single known-answer check; no absolute-path or checksum pin. |
| DW-146 | low | Open |  | Store::notes() does not filter spent notes, mark_spent does not check the nullifier matches a held note, and in-memory state is not rolled back when save fails. |
| DW-147 | low | Open |  | Header KDF caps (256 MiB, t up to 64) let a hostile wallet file force a long derivation before the tag check. |
| DW-148 | medium | Resolved | Story 9.1, D-130, D-129 | No lower bound on award `total`, no upper bound on `expiry`, and no per-block or per-city award count limit. |
| DW-149 | medium | Resolved | Story 2.19, Story 5.3, D-61 | Payee binding at first sync (H(k1) = C) is not implemented; it needs Story 5.3's hash. |
| DW-150 | medium | Resolved | Story 2.18, Story 9.1, D-127 | Awards are not carried in block bytes; apply_block_with_awards is cfg(test) only until Story 2.6d. |
| DW-151 | low | Resolved | Story 9.1 | The per-block award journal row is never pruned past MAX_REWIND_DEPTH (same pattern as the city journal). |
| DW-152 | low | Open |  | The stored award record layout changed (a 32-byte `code` prefix) with no FORMAT_VERSION bump or record version byte. |
| DW-153 | low | Resolved | D-61, D-52 | Is `AWARD_DIGEST_TAG`'s SHA-256 correct for the award's signature digest, or should that be Poseidon2 too? |
| DW-154 | medium | Resolved | D-61, Story 5.3, D-47 | `code` and `k` are 32-byte values but the Poseidon2 sponge takes BN254 field elements; a value at or above the modulus has no defined behaviour in `award_commitment` / `progress_link`. |
| DW-155 | low | Open |  | `Field` is a bare `[u8; 32]`, so canonicality is a rule enforced at one chokepoint rather than a property of the type. |
| DW-156 | medium | Resolved | Story 17.3, Story 13.1, Story 14.3 | A `bb` IPC failure from any cause still poisons the node's one long-lived `Poseidon2` handle, with no respawn. |
| DW-157 | high | Resolved | Story 9.7, D-132 | A stranger who sees k1 in the mempool can front-run the first sync and bind their own payee. |
| DW-158 | medium | Partly open | D-62, D-44, D-61 | *Summary withheld pending a disclosure decision.* |
| DW-159 | medium | Resolved | Story 17.3 | Every hasher error, including a dead bb process, maps to the rejection ERR_UNHASHABLE, so a broken local hasher makes a node reject valid blocks. |
| DW-160 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-161 | low | Open |  | The stored award record grew by 65 bytes with no version byte or migration, and a zero due tranche still advances the chain. |
| DW-162 | high | Resolved |  | The relay types, the AgcMempool, the view-tag source and the stuck() report are not wired into the live p2p/mempool/gRPC/readiness surfaces. |
| DW-163 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-164 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-165 | medium | Partly open | Story 2.6d, Story 2.6i | *Summary withheld pending a disclosure decision.* |
| DW-166 | medium | Resolved | Story 2.6d | The marker write in poison() lives in the store that may be faulty; if it fails only a log line remains and a restart opens unmarked. |
| DW-167 | medium | Resolved | Story 2.6d | Repair is a bare rewind with no dry-run or confirmation; a mistyped height discards blocks. |
| DW-168 | low | Open |  | `presented()` feeds the comparer a synthetic header whose randomx accumulated difficulty is a copy of its total accumulated difficulty. |
| DW-169 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-170 | low | Open |  | consider_stuck re-authenticates a repeated over-bound branch's headers every time it is sent, with no memo or rate limit. |
| DW-171 | low | Open |  | docs/mechanisms.md §6.3 says the Foundation's one-step floor "is exactly the frozen table's meaning", but balance - floor(balance*995/1000) and owed(balance, k(1)) differ by one base unit on some |
| DW-172 | low | Open |  | The build_template last-resort arm (coinbase-only preview also refused after 16 drops) has no test. |
| DW-173 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-174 | medium | Resolved | Story 2.19, Story 9.2 | Released.mint is recorded but nothing yet creates the payee's coin or note. |
| DW-175 | medium | Resolved | Story 2.19 | mint::check_entitlement, the node-level mint invariant, has no non-test caller; no block-apply or audit path runs it. |
| DW-176 | medium | Resolved | Story 9.2 | Notes added by Story 3.1's add_note carry height 0 and so survive any rollback. |
| DW-177 | medium | Resolved | Story 9.2 | rollback_to leaves spent_nullifiers untouched, so a re-found note may show as spent after its spend was reorged out. |
| DW-178 | high | Resolved | Story 9.5 | Pass-1 needs a node endpoint serving epk+tag and one serving ciphertexts by position; 2.6c serves tag bytes only. |
| DW-179 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-180 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-181 | medium | Resolved | Story 21.18 | Block data served by the node (epoch, outputs, hashes) is not authenticated against the header, so a lying node can censor payments, mark them griefed for good, or force a rescan from genesis. |
| DW-182 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-183 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-184 | low | Open |  | TAINTED detection samples /proc once a second and misses foreign processes that start and exit between samples. |
| DW-185 | low | Open |  | Plan checksum is a custom 64-bit fold duplicated in the simulator and the driver; catches corruption, not tampering. |
| DW-186 | medium | Resolved |  | The default test run never drives the real apply_block/rewind_one_block through a non-genesis boundary; only the rig and one ignored 21,600-block test do. |
| DW-187 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-188 | low | Open |  | The Foundation's per-boundary before-image rows (journal_key(height)) are never pruned, so the table grows by one row per epoch for ever, with time rather than use. |
| DW-189 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-190 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-191 | low | Open |  | Stories 7.1 and 7.2 (audit scope) must gain Mechanism 4; this story is accounting, not audit (I-9). |
| DW-192 | low | Open | D-204, D-67, D-205 | economy.md §7/§8 mix two "year" clocks: the block-reward column is measured at height 262,800·N (BLOCKS_PER_YEAR), the city and Foundation columns at 12·N epochs (259,200·N blocks), so a row is a |
| DW-193 | medium | Resolved |  | A Foundation payment's signed digest binds no network or genesis identifier, so a signature made on one network (same signer keys, same seq) is replayable on another. |
| DW-194 | low | Open |  | No fault-at-every-write-index test covers a block that carries a Foundation payment. |
| DW-195 | medium | Resolved | Story 8.7d, D-206 | Foundation payments have no production route and the reorg / apply_prechecked paths pass an empty payment list, so they would drop payments once Story 2.6d carries them in the block body. |
| DW-196 | low | Open |  | The audit takes payment heights, amounts and fees from the Foundation's own records, so it cannot catch a record the node itself wrote wrongly. |
| DW-197 | low | Open |  | The test agc_state_a_reorg_whose_first_block_fails_any_header_check_deletes_nothing... is wall-clock sensitive and failed once in a 15-minute full-module run. |
| DW-198 | medium | Resolved | Story 22.12, D-836 | A Foundation payment's recipient is linkable across payments if the wallet reuses `pk`, and no rule can stop it. |
| DW-199 | medium | Resolved | D-90, Story 8.3, D-55 | agc_block_types_are_reachable_from_no_live_path fails on foundation.rs (derive_foundation_note's crate::blocks::agc_block::NoteLeaf uses), identically before this story. |
| DW-200 | low | Open |  | The epoch length is not recorded in the store or genesis, so reopening a store under another network's epoch length is caught only by NotABoundary/NotAligned. |
| DW-201 | low | Open |  | The read-cost test skips boundary blocks on localnet, so it no longer bounds the boundary block's cost (DW-187). |
| DW-202 | medium | Resolved | Story 3.4, D-91, Story 3.1 | The wallet's epoch_of_height (wallet/src/view.rs:52-54, used by agc-wallet list) still divides by mainnet's 21,600, so on testnet or localnet its now_epoch, ages and owed disagree with the node's |
| DW-203 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-204 | high | Resolved | D-55 | `--features fault-injection` trips D-55's compile_error! guard for ANY integration test, and the first attempt silenced it with `any()`, which disables the guard entirely |
| DW-205 | medium | Resolved | D-91, D-89, Story 3.4 | Where does the WALLET learn the per-network epoch length? The number exists in exactly one place the wallet cannot reach — FOR THE ROOM |
| DW-206 | low | Resolved |  | The 15-20 minute, ~3 GB scenario test is not #[ignore]d, so CI's workspace-wide lib run executes it on every push. |
| DW-207 | low | Open |  | The AGCPLAN1 reader/writer and checksum are a copy of examples/agc_replay.rs rather than shared code. |
| DW-208 | medium | Open | Story 1.12, D-55 | *Summary withheld pending a disclosure decision.* |
| DW-209 | low | Open | D-55, Story 2.9 | A peer's junk score is FORGOTTEN on LRU eviction and on ban, so an attacker cycling more than `MAX_TRACKED_PEERS` identities never reaches `DROP_SCORE` — and the comment calls it a QUOTA property when it is a MEMORY property |
| DW-210 | medium | Resolved |  | ⛔ D-89 §7's `--launchable` GATE AND `held_by:` FRONTMATTER WERE NEVER BUILT — and D-90 §7 then cited `--launchable` BY NAME. Plus the `premise_check:` block D-91 §6 rules into existence |
| DW-211 | high | Resolved |  | The checkpoint refusal gates only the block-add reorg path (swap_to_highest_pow_chain); the header-sync path is not gated. |
| DW-212 | high | Resolved |  | Nothing calls submit_founder_checkpoint outside tests: no RPC, p2p, CLI or config path delivers a runtime checkpoint to a live node. |
| DW-213 | medium | Resolved |  | Runtime checkpoints are in-memory only and lost on restart; a checkpoint for a block the node has not yet downloaded is dropped, not queued. |
| DW-214 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-215 | medium | Resolved | Story 17.3, Story 14.8 | Prover::pinned() compiles the circuit at runtime from CARGO_MANIFEST_DIR/../circuits/payment, so a wallet binary proves only inside a repository checkout. |
| DW-216 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-217 | medium | Resolved | Story 3.4 | constants/ has its own workspace and no CI job runs its tests (the empty-dependency and mainnet-21,600 guards). |
| DW-218 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-219 | low | Open |  | Spec task says a note one epoch before absorption owns > 0, which is unreachable for a u64 note (k(7908)=1); the test asserts the exact crate integer instead. |
| DW-220 | low | Open |  | A per-spend override to the smallest-zone (Z5) city shows only the short override warning, not the small-city stand-out warning. |
| DW-221 | low | Open |  | Roster rows are not validated beyond the sha256 (zone in Z1..Z5, unique geonameid); the hash makes this inert today. |
| DW-222 | medium | Resolved | Story 3.3b, D-49 | No send command calls city::resolve, so the stored default and the per-spend override reach no user-facing spend; Story 3.3b's spec does not name the hand-off. |
| DW-223 | medium | Resolved | D-91, D-89 | A spec's `owed_renegotiation:` naming a DW whose ledger `status:` begins RESOLVED is a STALE POINTER, and nothing checked it — so an obligation outlived its own resolution and re-escalated twice |
| DW-224 | medium | Resolved | Story 2.6e, D-95 | agc_state_is_reachable_from_no_live_path fails on Story 4.3's consensus/checkpoints.rs:59 (city_keys import). |
| DW-225 | medium | Resolved |  | The adapter takes a data dir and sits beside BlockchainDatabase; BlockchainDatabase never holds the engine and nothing drives it. |
| DW-226 | low | Open | D-94, Story 2.6h | Adapter hardening not done: dual-open of one LMDB path, stale agc_state dir when the flag is false, LMDBConfig sizing for a second environment, no crash consistency note between db and agc_state, no |
| DW-227 | medium | Resolved | Story 2.6f | No test drives the builder's wiring: build_node_context calling ChainModelHost::start and filling BlockchainDatabase's slot (flag true), or turning StaleAgcState into a DatabaseError exit. |
| DW-228 | low | Resolved | Story 2.6f | Health-thread failure is reported as a Store error with an empty path, so a dead engine cannot be told from a store failure. |
| DW-229 | medium | Resolved | Story 2.6f | The differential test runs with clamping disabled (rules_unclamped) and an empty branch, so the min/max clamp and fork-branch window assembly are not compared. |
| DW-230 | medium | Partly open | Story 2.6f, Story 2.6g | *Summary withheld pending a disclosure decision.* |
| DW-231 | medium | Resolved | Story 3.3b, Story 3.3c, D-100 | The nullifier offset (bytes 32..64) in submit::read_payment is a literal, tied to send.rs's layout only by a comment, and tests use synthetic bytes. |
| DW-232 | medium | Resolved | Story 3.3c, D-100 | confirm deletes the outbox file on the node's say-so alone, with no depth or reorg margin. |
| DW-233 | low | Open | Story 3.3c, D-100 | The send CLI test does not pin exit status/messages on the default+override combination, and usage-error paths are untested. |
| DW-234 | low | Resolved | Story 3.3c, D-100 | Store::mark_spent inserts the nullifier in memory before save() and does not roll it back when the save fails, unlike set_default_city. |
| DW-235 | medium | Resolved | Story 2.6j, D-102 | Driving verbs (apply, reorg, tip, genesis) wait on the host thread with no timeout; only health() is bounded. |
| DW-236 | medium | Resolved | Story 2.6j, D-102 | The byte door decodes a whole branch before proofs of work are checked and does not cap total branch bytes; any peer-facing caller needs a cheaper gate first. |
| DW-237 | low | Resolved | Story 2.6h | apply_genesis has no driver-level guard or test against a second call or a non-empty store; the caller is the cutover (2.6h). |
| DW-238 | low | Open | D-102, D-98 | DW-229 is covered by a tripwire that fails when a constants entry changes a difficulty/PoW constant, not a cross-height test, because no such entry exists today. |
| DW-239 | medium | Resolved | Story 2.6s, D-108, Story 2.6n | Reachability-guard allowlists were widened (four whole files plus a `chain_model` substring line exemption in blockchain_database.rs); the invariant is enforced by convention inside those files. |
| DW-240 | medium | Resolved | Story 2.6h | No test goes through BaseNodeGrpcServer itself (check_method_enabled gate, slot read, readiness stubs); tests call the handler free functions. |
| DW-241 | low | Resolved | Story 2.6h | Template RPC does not tell the miner it was degraded to coinbase-only, and the spawn_blocking handlers have no concurrency bound (I-10). |
| DW-242 | low | Open |  | choose_fork_bytes and reorg_or_restore_bytes (Story 2.6f's verbs) still map every engine error as the caller's (model_err), so a poisoned or storage-failing engine reads as Model there while |
| DW-243 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-244 | medium | Open | Story 2.6h, D-136, Story 9.10 | *Summary withheld pending a disclosure decision.* |
| DW-245 | medium | Open | Story 2.6k, D-106 | *Summary withheld pending a disclosure decision.* |
| DW-246 | low | Open |  | Serving is not a consistent snapshot across a mid-stream reorg, headers are served by reading whole block files, and file I/O runs on the engine thread. |
| DW-247 | low | Open |  | Proof of work is verified about 5N times per reorg (gate, fork choice, reorg), and the old-branch byte cap also applies to the node's own branch. |
| DW-248 | medium | Resolved | Story 2.6k, D-106, D-36 | The 1 GiB held-branch bound (MAX_BRANCH_BYTES) will refuse an honest reorg once blocks are large, and the synchronizer reports that as a PeerFault. |
| DW-249 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-250 | low | Open |  | If the block directory cannot be created, the host falls back to an in-memory KeptBlockStore that keeps every applied block and never shrinks. |
| DW-251 | low | Open |  | One sync reorg checks each header's proof of work up to five times: once in check_headers_bytes, twice in choose_fork_bytes (gate, then validate_branch), and twice more in reorg_or_restore_bytes. |
| DW-252 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-253 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-254 | low | Open |  | Startup hole check reads whole kept blocks on the host thread (unmeasured cost) and an upgraded pre-2.6j node will report holes for history it never kept. |
| DW-255 | medium | Resolved | Story 3.3d, Story 4.1, Story 8.7d | The live test submits no real payment proof, no nullifier is shown spent on ten nodes, and no double spend is tried. |
| DW-256 | medium | Open | Story 4.5, D-136, Story 9.10 | *Summary withheld pending a disclosure decision.* |
| DW-257 | low | Resolved | D-217, Story 12.4 | Nothing acts on a `PeerFault` from the AGC sync: the loop logs it and does not ban. |
| DW-258 | low | Resolved | Story 2.6n | A flag-true node's legacy observers (`/get_tip_info`, gRPC `get_tip_info`, `get-chain-metadata`, `list-headers`) report the legacy chain, i.e. the Tari genesis, not the AGC chain. |
| DW-259 | low | Open |  | The kill tests reproduce on disk what a kill leaves between the steps of the two-store order; they do not kill a process at each step. |
| DW-260 | low | Open |  | A restarted node's catch-up took 32 s for 23 blocks in one run and 125 s for 30 in an earlier one (before the 20 s per-request deadline); a partition heal took 12 s in one run and 93 s in another. Causes not isolated. |
| DW-261 | medium | Resolved | Story 14.8 | Only add_block and insert_valid_headers are guarded; commit, rewind_to_height/hash and other legacy write doors are not enumerated or tested. |
| DW-262 | medium | Resolved | Story 17.3, Story 9.10, D-137 | agc_peer_sync polls peers serially with a 120 s PEER_TIMEOUT, includes inbound peers, and checks shutdown only between peers. |
| DW-263 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-264 | low | Open |  | Default up.sh mode starts proxies that cannot mine LocalNet; AGENTS.md and design docs still say the flag is false on every network. |
| DW-265 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-266 | medium | Resolved | Story 14.8 | GroupedPipeBackend reads bb's reply with a blocking read_exact and no deadline, so a bb that stays alive but stops answering blocks the chain model's thread for ever and poisoning never fires. |
| DW-267 | high | Resolved | Story 17.3 | The scanner leg of the e2e reads a test-built ChainSource, not the node, because no wallet-facing block reader exists (DW-69); `agc-wallet send` still cannot send, so DW-233 stays open. |
| DW-268 | medium | Resolved |  | A submit that times out after the node pooled the payment returns Rejected(NullifierConflict) on retry; the wallet should consult status() first. |
| DW-269 | medium | Resolved |  | Included-then-evicted (reorg) payments give the wallet no signal to resubmit; confirm cannot tell Pending from Unknown. |
| DW-270 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-271 | medium | Resolved | Story 3.3d | When two payments of the same note are offered and the other one is mined, `confirm` returns `Confirmation::Included` for the payment that LOST, so a wallet would tell its user that a payment reached |
| DW-272 | medium | Resolved | Story 13.2, D-217, D-223 | A proof that decodes but that bb cannot verify (all-zero: "incoming pairing points are at infinity") is refused as RejectReason::Internal, not as a failed proof, so JR-9 scores it 0 and the engine |
| DW-273 | medium | Resolved | D-107 | Nothing checked a ledger BOUND against the owning story's `done`: DW-255 said "3.3c does not reach `done` without it", 3.3c reached `done`, and nothing failed. |
| DW-274 | low | Open |  | The Foundation read takes no height or hash, so it can only report the node's current chain. |
| DW-275 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-276 | medium | Resolved | Story 8.7 | The ten-LocalNet-host acceptance criterion (equal digests on ten live nodes over GET /get_agc_foundation) has never been run; the release agc_node binary cannot be linked on this machine. |
| DW-277 | medium | Resolved | Story 16.12, Story 2.10 | `agc_live.py restart` is flaky: of three runs on 2026-10-16 one passed; one died on a mining race and one stranded the killed node. |
| DW-278 | low | Open |  | A payment truncated to a prefix of the winner (nullifier bytes intact) is answered `This`; it only misleads the caller who sent it. |
| DW-279 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-280 | medium | Resolved | Story 14.8 | agc_node's lib tests are red when run in parallel: a_payment_submit_is_charged_to_the_callers_address fails whenever it runs beside the other agc_payment_e2e tests, and passes alone or with |
| DW-281 | medium | Resolved | Story 21.20 | GetAgcPaymentStatus answers `Other` (so the wallet says `Superseded`, "your payment lost") for a WINNING payment whose kept block is damaged on disk anywhere except the nullifier's own 32 bytes. |
| DW-282 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-283 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-284 | low | Open |  | controls_for can return fewer than six control cities late in the walk, and only two nodes get the full 34,100-counter (28,536 since D-806) wrap read. *(2026-11-14: today's figures are 28,414 cities (D-808, `CITY_COUNT` in `mechanisms.md... |
| DW-285 | medium | Resolved |  | The "a payment with a purpose" row was not run; it is deferred to Story 8.7d (D-107), which is held. |
| DW-286 | low | Open |  | The offline repair command does not check that the node is stopped before it opens the AGC store and, since Story 2.6p, trims the kept-block files. |
| DW-287 | low | Open |  | Comments elsewhere in node/ still say agc_note_model is false or off on every network, stale since Story 2.6h and now also wrong for TestNet and MainNet. |
| DW-288 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-289 | medium | Resolved | Story 14.8 | reconcile_block now always requests the full block when any transaction is missing, and no test drives that path. |
| DW-290 | low | Open |  | testnet/tools/dual_aux_pool (Story 4.2) still calls the deleted get_new_block_template_with_coinbases; docs/operations/merge-mining-beside-tari.md and docs/operations/private-testnet.md still describe it as runnable. |
| DW-291 | low | Open |  | Wire and tool leftovers that only the deleted RPCs used, not on 2.6g's list and so not deleted here, remain for Story 2.6n's sweep. |
| DW-292 | low | Open |  | Two doc-tests generated from wallet.proto comments fail to compile (WalletClient::get_address and Wallet::get_address in the generated tari.rpc.rs, "expected item, found `*`"), so `cargo test -p |
| DW-293 | low | Resolved | Story 14.8 | The `disable_add_block_flag` and `is_add_block_disabled` guards are now dead (nothing sets the flag). |
| DW-294 | low | Open |  | Unreachable `StateInfo::{HeaderSync,BlockSync,Connecting,SyncFailed}` variants and the proto HorizonSync value remain. |
| DW-295 | low | Open |  | The out-of-workspace cucumber suite still drives the deleted legacy sync. |
| DW-296 | low | Open |  | The node's design diagrams still describe the deleted sync states. |
| DW-297 | medium | Resolved | Story 14.8 | The stubbed external answers (submit refused, empty fee stats, empty gRPC mempool stream, compact block always asks for the full block) have no behaviour-level test. |
| DW-298 | low | Open |  | minotari_mcp_node mempool tools and operator docs may still reference the removed get-mempool commands and stats. |
| DW-299 | medium | Resolved | Story 2.13, D-119 | Nothing in the node calls `legacy_retirement::retire_legacy_db`; the trigger is Story 2.6t's, bound to the deletion of the code that opens the legacy db. |
| DW-300 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-301 | low | Open |  | The retired/pending checks test agc_state with is_dir(), so an empty agc_state directory passes; ChainModelHandle::set can replace a driver and default() handles never close the legacy doors. |
| DW-302 | low | Open |  | HttpCacheConfig, apply_cache_control and the http_cache config keys are dead now that no route sets cache headers. |
| DW-303 | low | Open |  | utoipa-swagger-ui is declared in agc_node/Cargo.toml but no longer used; node/docs http_api docs still describe removed endpoints. |
| DW-304 | high | Resolved | Story 2.10, D-115 | The host writes the kept-block file AFTER the engine commit, so a SIGKILL (or OOM kill, or power cut) between the two strands an honest node on a fork it cannot reorganise away from; the node reports itself healthy while it holds a heigh... |
| DW-305 | medium | Resolved | Story 2.15, D-117 | The harness's restart leg can read a refused Health request ("a Health request is already queued behind a long command", agc_selector.rs:384) as a non-healthy node. |
| DW-306 | medium | Resolved | Story 2.15, D-117 | Runtime path (stage/promote failure -> Unservable.mark -> health Stuck) has no fault-injection test. |
| DW-307 | low | Resolved | Story 2.15, D-117 | A kill between the reorg commit and truncate_above leaves old-branch final files above the tip that startup does not sweep. |
| DW-308 | low | Resolved | Story 2.15, D-117 | heal_refused is never cleared by a later forget_above; state.tip() errors at Apply are swallowed (block applies unstaged). |
| DW-309 | medium | Resolved | Story 2.15, D-117 | A block already on the engine's bad-block list (authentic header and body_root, refused payments) is re-staged on every resend. |
| DW-310 | medium | Resolved |  | From Story 2.6t until Story 4.3, no test proves a founder checkpoint refuses a reorg end to end; Story 2.12 tests the predicate over AGC only. |
| DW-311 | medium | Resolved | D-133 | Story 2.8's replay drives the city counters OFFLINE (examples/agc_replay.rs), while its Intent says the plan is replayed "through the node". |
| DW-312 | medium | Open | Story 4.6 | *Summary withheld pending a disclosure decision.* |
| DW-313 | medium | Resolved | Story 2.6y | get_network_state recomputes the RandomX hash-rate estimate per call now that DataCache is deleted (D-117), with no test pinning the field. |
| DW-314 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-315 | low | Open |  | Docs still describe the proxy path (testnet/README.md:25, docs/operations/private-testnet.md:81,320, down.sh proxy* windows); a_payment_submit_is_charged_to_the_callers_address flaked once under parallel load. |
| DW-316 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-317 | low | Open |  | DW-306 is covered by a read-only-directory test (failed stage plus failed keep), not a promote-failure failpoint; the test skips as root. |
| DW-318 | low | Open |  | The announce path has no seen-hash dedupe; bounded, not built, because the gate fix removes the disk cost. |
| DW-319 | low | Resolved | Story 2.6t | common/rolling_avg.rs (RollingAverageTime, four tests) has no user after the machine's replacement and warns dead_code. |
| DW-320 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-321 | low | Open |  | gRPC maps StateInfo::StartUp to BaseNodeState::HeaderSync and the Connecting/BlockSync/SyncFailed values can no longer be produced; no proto note records it. |
| DW-322 | low | Open | Story 12.15, D-217, Story 12.3 | `--force-sync-peers` still prints "This node will only sync to the nodes in this set", but no AGC sync path reads forced_sync_peers. |
| DW-323 | medium | Resolved | D-118 | agc_open_guard::only_the_named_callers_open_an_agc_chain_state fails on agc_selector.rs start_with_failpoint (Story 2.10), identically without this change. |
| DW-324 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-325 | low | Resolved | Story 2.6t | common/rolling_avg.rs (4 tests) is now unused after the deletions. |
| DW-326 | low | Open |  | `minotari_mcp_node` (`cli.rs:206`, `:296`) still passes `--rebuild-db`, which `agc_node` no longer accepts. |
| DW-327 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-328 | low | Open |  | `ReadinessStatusHandler::lmdb_migration_status_tx` is never read now (dead-code warning); Recovering* readiness states have no emitter. |
| DW-329 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-330 | high | Resolved | Story 2.17, D-122 | A restarting `agc_node` exits 115 when its start-up gate's Health collides with any concurrent Health caller (the HTTP `get_agc_tip` poll), because "busy" is read as "unavailable". |
| DW-331 | high | Resolved |  | A behavioural I-8 checkpoint-refusal test is owed now that the end-to-end tests went with refuse_reorg_at_or_below_checkpoint. |
| DW-332 | low | Open |  | The legacy-write-door test is vacuous once the doors are gone. |
| DW-333 | low | Resolved | Story 2.18, Story 2.6u | Code comments in node/ still say agc_note_model is "false on every network" or that the cutover has not happened; it has (D-110). |
| DW-334 | medium | Open | Story 1.12, D-125 | *Summary withheld pending a disclosure decision.* |
| DW-335 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-336 | low | Open |  | Grep scan ignores block comments and stops at the first test module, so production code after it is unscanned. |
| DW-337 | low | Open |  | Dead wasm feature and wasm-bindgen dependency remain in node_components/Cargo.toml. |
| DW-338 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-339 | low | Open |  | Guard 1 (agc_state_is_reachable_from_no_live_path) keeps bare prefixes (chain_storage/awards, foundation, mint) that also cover any future awards_*.rs, and an entry (agc_state/tests/story_8_7b.rs) |
| DW-340 | low | Resolved | Story 9.5 | GetViewTags has no live view-tag source: nothing installs one, and no wallet calls the rpc. |
| DW-341 | low | Open |  | DW-340 (opened by this story) duplicates the no-live-source half of the still-open DW-69, and neither entry names the other. |
| DW-342 | medium | Resolved | Story 9.1 | An award whose expiry_epoch is already past at registration is accepted and encumbers funds until expiry is wired. |
| DW-343 | low | Open |  | Serde derives were removed from AgcBlockBody and AgcBlock; no search for external serde consumers is recorded. |
| DW-344 | low | Resolved | Story 9.11, D-205 | Cancellation shares the monthly cap and fee with awards, so a city at its cap cannot cancel a mistaken award. |
| DW-345 | medium | Partly open | Story 9.1, D-136, Story 9.10 | *Summary withheld pending a disclosure decision.* |
| DW-346 | low | Resolved | Story 9.1 | The award undo-journal key length and the two index families changed with no format-version bump or migration. |
| DW-347 | medium | Resolved | Story 9.1 | Pruning one city re-seeks from the stream start after each deleted row, quadratic in seeks (up to about 256^2/2 per block). |
| DW-348 | medium | Resolved | Story 9.6, D-132 | Permanent 32-byte C tombstones are not bounded by D-130 (about 1.1 GB a year at the network cap), an open I-10 residue. |
| DW-349 | medium | Resolved | Story 9.8, D-132 | Readings awaiting the founder's confirmation in mechanisms.md: M3_BLOCK_SHARE as 5% of the effective median, global oldest-expiry prune order, cap relief at prune time, a deposit is not a touch. |
| DW-350 | medium | Resolved | Story 9.8, D-132 | Together, two of the readings in the item above (a Mechanism 1 deposit is not a touch; an expired award disencumbers only when pruned) mean a city credited only by its zone deposit is never touched, |
| DW-351 | medium | Resolved | Story 13.1, D-217 | The matured coinbase's note derivation (agc_state/mod.rs matured_coinbase, derive_coinbase_note with a bare ?) maps a local hasher failure to AgcStateError::Block(AgcBlockError::Hash), which |
| DW-352 | low | Open |  | The new u64 bound on an award's total (phase1-math AwardTerms::validate_shape) is a consensus refusal that no normative document states; docs/mechanisms.md §2 states MIN_AWARD_TOTAL's refusal but not |
| DW-353 | low | Open |  | agc_pay.rs's release-note mirror is exercised by no test, and the mirror still does not model Foundation leaves. |
| DW-354 | low | Open |  | agc_pay.rs's tree mirror derives a coinbase note's amount as block_reward + payment fees only, omitting the Mechanism 3 item fees that D-128 pays to the miner, and computes every note stamp as height |
| DW-355 | medium | Resolved |  | A hostile node can serve a self-consistent public note for the wallet's pk that the note tree does not hold; the wallet cannot check membership against note_root. |
| DW-356 | medium | Resolved | Story 9.5 | decode_public_notes does not check prev_hash chaining, first_index contiguity across blocks, or that notes.len() <= output_count; a reorg between window loads can mix chains. |
| DW-357 | low | Open | Story 9.5 | GetAgcPublicNotes shares the STATUS_CALLS semaphore (8) with status and counter reads, so scans can starve them. |
| DW-358 | low | Open |  | FORMAT_VERSION 9 -> 10 refuses old stores with no documented resync procedure; wallet hand-writes prost messages with no sync check against base_node.proto. |
| DW-359 | low | Open | Story 9.5 | GetAgcPublicNotes has no byte bound: one range is capped at 256 blocks, but stage releases per block are bounded only by D-130's per-city counts and Mechanism 3's byte share, so a range's openings can |
| DW-360 | low | Resolved |  | GrpcChainSource's obedience to a node cap smaller than PUBLIC_NOTES_WINDOW (128), and its downward window for reconcile's walk, are not exercised over the wire. |
| DW-361 | medium | Resolved |  | Pass-2 positions reveal to the serving node which outputs matched the wallet's view tag. |
| DW-362 | medium | Resolved |  | No test drives GrpcChainSource's same-chain guards (check_window call in load, pass-1 vs public hash/first_index/count, pass-2 hash) through the source, nor a block that mixes payments with Foundation |
| DW-363 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-364 | low | Open |  | GetAgcCiphertexts accepts duplicate or unsorted positions, so one request can repeat the same ciphertext up to the 4,096 cap. |
| DW-365 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-366 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-367 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-368 | low | Open |  | The 257-candidate scenario proving MAX_PRUNE_PER_BLOCK bounds item-touched plus credit-touched cities together is not built. |
| DW-369 | medium | Resolved |  | docs/design.md (about line 263) and mechanisms.md still describe the sync as 0x00 \|\| C \|\| k1 \|\| payee (97 B); it is now 161 B with K1 and a signature. |
| DW-370 | low | Open |  | A sync signature signs TAG \|\| C \|\| payee with no network or genesis binding, so it is replayable on another network that registers the same C. |
| DW-371 | low | Open |  | The sync path checks the hash and signature before the cheap canonical-payee refusal, so a junk sync costs more than it needs to. |
| DW-500 | high | Resolved | D-210 | The Foundation's genesis signer key is still the hash-to-point placeholder; nobody holds its private half |
| DW-501 | high | Resolved |  | No push/gossip transport exists for a new block, full or compact — only pull-based sync RPC |
| DW-372 | low | Open |  | mechanisms.md §5 item 10 (normative) says drops sit "inside the same MAX_PRUNE_PER_BLOCK" but does not state the consensus-visible order (row prunes first, drops get the remainder) or the drop |
| DW-502 | unrated | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-503 | high | Resolved |  | ⛔ STILL OPEN (reworded, D-200): nothing calls checkpoints::evaluate_reorg from the live reorg path. Story 2.12 already built the read side (AgcChainState implements CheckpointChainView, |
| DW-504 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-505 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-506 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-507 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-508 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-373 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-374 | low | Open | D-136, Story 9.9 | Items are not relayed between nodes; a key holder must submit to the node of the miner they hope will mine it. |
| DW-375 | low | Open |  | AGENTS.md still says no mempool lane or template carries Mechanism 3 items; docs and a decision record need updating, and the widened story_2_6c reachability allowlist entry needs the room's eye. |
| DW-376 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-377 | medium | Resolved | Story 17.3, D-136, Story 9.9 | The item lane has no per-city quota, so one city's key holder can fill it with items that are valid alone but never mined together (paying no fee) and evict every other city's pending items. |
| DW-378 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-379 | low | Open |  | AGENTS.md still says the city key set is a placeholder nobody holds; that is now true only on TestNet and MainNet. |
| DW-380 | medium | Resolved | Story 9.4, D-137 | agc_pay offer() (the SubmitAgcItem call) has no test and no live leg yet; the ten-node Mechanism 3 leg is Story 9.4. |
| DW-381 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-509 | medium | Resolved | Story 17.3, Story 16.17, D-814 | The --enforce-retired-checkpoints config flag is not applied to AgcChainState (agc_selector.rs opens the state with enforce=false); no live caller of receive_checkpoint exists yet. |
| DW-510 | unrated | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-527 | low | Resolved | D-41, Story 9.13 | Text and test hygiene from Jean's 1.12 review: T5's integer vector, the refresh property, stale "unlinkable" texts, small comments. |
| DW-528 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-511 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-512 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-513 | low | Open |  | No state-level test reorgs between two branches whose R differs; per-branch R is proved only on the pure function (story_4_4_a_branch_forking_before_r_computes_its_own_r). |
| DW-514 | medium | Resolved |  | After a restart past R, a checkpoint the founders published BEFORE R can never be held again, so it stops binding the history it named; A.4 says such checkpoints keep binding forever. |
| DW-515 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-382 | low | Open |  | agc_pay's spendable_notes does not filter notes already spent on chain, so a second build may re-select a spent note. |
| DW-517 | medium | Resolved | Story 4.7 | Compact relay is not wired into a live node: no caller of with_payment_source or CompactSyncPeer outside tests; agc_node sync still uses the full-block peer. |
| DW-518 | medium | Resolved | Story 4.7 | CompactSyncPeer holds the mempool std mutex across up to two fetch round trips with no timeout, which can stall payment submission. |
| DW-519 | medium | Resolved | Story 16.16 | Fetch RPC cache is single-slot and the fetch path has no per-peer or response-size budget (I-10 amplification: alternating heights re-read and re-index a full block). |
| DW-520 | low | Open |  | No fallback to the full-block path when a peer answers not_implemented for methods 5/6. |
| DW-521 | low | Open |  | RpcAgcSyncPeer's AgcCompactTransport impl is not exercised over a real RPC loopback; only its shared checks are. |
| DW-522 | medium | Resolved |  | GetAgcCityCounter answers only the city asked for; I-7 (D-54 §2) says a counter RPC returns every city's counters, never only the one asked for. |
| DW-523 | high | Resolved | D-205 | A release note's tag field is 32 zero bytes with no ciphertext, so the leaf is marked as a release; D-54 C-3 asked for indistinguishable from an ordinary output. |
| DW-383 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-384 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-385 | medium | Resolved | D-217, Story 12.4 | RELAY_CALLS is a process-wide 4-permit semaphore, so one peer's slow relays can make others see busy; LaneRefusal::CityFull is answered as a refusal though it is node-local state. |
| DW-386 | low | Open |  | Sync-applied blocks carry no from_peer, so the tip is pushed back once to the peer that served it (answers already-known; one wasted send). |
| DW-387 | medium | Resolved | Story 17.3, Story 12.2, Story 12.18 | No per-peer cap on method 8 (a global 2-permit semaphore only) and no ban path wired as method 7 has. |
| DW-388 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-389 | low | Open |  | The max_block_bytes check (cap for tip+1) runs before the block is classified by height, so a known or branch block larger than the next-height cap is answered Refused rather than AlreadyKnown or |
| DW-529 | high | Resolved | Story 8.7d, D-206 | The LocalNet Foundation signer feature must be shown to refuse a TestNet node on a live process, not only in a unit test. |
| DW-530 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-531 | medium | Resolved | Story 6.0 | No live ten-node leg submits a Foundation payment and no wallet route or agc_pay subcommand builds one, so Story 8.7's payment row and Story 6.0 row 4 are not demonstrated. |
| DW-532 | low | Open |  | The real Foundation signer key is only a placeholder with no tracked pre-genesis operations item. |
| DW-533 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-534 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-535 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-536 | low | Open |  | MAX_FOUNDATION_WIRE_BYTES (4096) is sized for 32 signers while MAX_SIGNERS is 255, so a legal council larger than about 55 signers could sign a payment the lane, relay and gRPC route refuse. |
| DW-537 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-538 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-539 | low | Open |  | Admission and revalidation re-verify the whole pending run (up to 16 payments) per submission and per block, while the budget charges one token and the comments say one signature. |
| DW-540 | low | Open |  | The I-10 note covers the mempool but not permanent chain-state growth (a payment row and a note leaf per payment, 2 a block, 1 AGC floor, no cap); an explicit analysis in design.md or mechanisms.md is |
| DW-390 | low | Open |  | A wallet restored from its phrase cannot rediscover the awards it bound a pk for; the wallet has no read route for a block's sync items. |
| DW-391 | medium | Resolved |  | value::preview calls select_note without excluding award notes, so the preview can disagree with build_payment_excluding. |
| DW-392 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-393 | medium | Resolved |  | build_payment (no exclusion list) can still select a release note at age >= 1; only build_payment_excluding is safe. |
| DW-394 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-395 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-541 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-542 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-543 | low | Open |  | `agc-wallet` award-pk, sweep and the list filter for award notes have no binary-level test (Story 9.13 wallet code). |
| DW-544 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-545 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-546 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-547 | medium | Resolved |  | Vikram's attack on the young-city-cap leg has not been run (agents run only between loop runs). |
| DW-548 | low | Resolved |  | The young-city-cap leg was not rerun live after the stricter cap-refusal match. |
| DW-549 | medium | Resolved |  | cmd_young_city_cap's body (epoch loop, partition hook, post-heal edge) has no offline test; only the live run exercises it. |
| DW-550 | medium | Resolved |  | young-city-cap's `check_counters` is vacuous for what it claims: an award touches neither `demurrage_in` nor `outflow`, so it compares (0,0) with (0,0) at every step. |
| DW-551 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-552 | low | Open |  | The node reports available at the tip epoch while epoch_cap is the stored row's cap_epoch; a stale cap row near a boundary is not flagged to the client. |
| DW-553 | medium | Resolved | Story 17.3, Story 16.25, D-815 | The RPC frame cap (6 MiB) sits below the consensus block cap, so a valid block over about 6 MiB can be neither pushed nor synced. |
| DW-554 | low | Open |  | The verifier's RandomX JIT runs without the secure (W^X) flag on Linux x86_64; measure the verify-time cost before deciding whether to set it. |
| DW-555 | medium | Resolved | Story 14.8, D-146, D-217 | The pinned barretenberg (`5.0.0-nightly.20260522`) sorts inside the affected range of GHSA-2hc8-mq24-76v2 (native UltraHonk verifier skips the deferred pairing check when one accumulator point is at infinity); whether it reaches AGC's no... |
| DW-556 | high | Open | Story 4.8 | *Summary withheld pending a disclosure decision.* |
| DW-557 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-558 | low | Open |  | Story 11.3's docs task is half done: no wallet README exists to say what the monthly commitment cap allows. |
| DW-559 | low | Open |  | "Make the known-attack suite a required merge check" cannot be done as written: GitHub branch protection and rulesets answer 403 on this private free-plan repository. |
| DW-560 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-561 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-562 | medium | Resolved |  | Vikram's attack (standing agent, run between loop runs) has not been run. |
| DW-563 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-564 | medium | Open | Story 16.7, Story 1.12 | *Summary withheld pending a disclosure decision.* |
| DW-396 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-397 | low | Open |  | The panic log appends without bound or rotation and concurrent panics can interleave lines. |
| DW-398 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-399 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-565 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-566 | medium | Resolved | Story 17.19, D-829, Story 12.9 | No bound on how far ahead expiry_height may be (u64::MAX never expires), and no template or lane eviction of already-expired Foundation items. |
| DW-400 | low | Open |  | The audit job runs only on push and pull request, so an advisory published against an unchanged lock is not seen until the next push. |
| DW-401 | low | Open |  | The self-test downgrades only the first rustls entry and does not assert the lock holds exactly one. |
| DW-402 | low | Open |  | The audit.toml reasons (no custom allocator, verify-only RSA) are asserted in comments and nothing guards them. |
| DW-403 | low | Open |  | Vikram's attack and the wire-size before/after comparison remain owed. |
| DW-404 | low | Open |  | node/supply-chain/config.toml still carries an exemption for the removed utoipa-swagger-ui; cargo vet runs only in the inert inherited node workflow. |
| DW-405 | low | Open |  | Other Rust lockfiles (reference/phase1-math, circuits, wallet) are outside the gate, and the README does not name them. |
| DW-406 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-407 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-408 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-409 | low | Open |  | On the extension path ClaimNotMet can only be raised after the peer's blocks are applied, so a lying peer's chain is already adopted when the fault is detected. |
| DW-410 | medium | Resolved | Story 20.6, Story 18.8, Story 20.12b | A stalled reader holds its per-peer stream session until the task ends; there is no idle timeout. |
| DW-411 | low | Open |  | A peer from an older build sends no claimed_work and is never synced from by the poll (pushes still work); a forced peer that never connects leaves the node silent. |
| DW-412 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-413 | low | Open |  | Per-peer isolation of stream sessions is tested only on the StreamSessions set, not through the service with two distinct peer contexts; run/poll_one wiring of force_sync_peers is likewise untested. |
| DW-414 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-415 | low | Open | Story 20.14, D-834, Story 12.14 | Sync header-gate proof-of-work failures are not banned (no typed variant in synchronizer.rs); ban ledger is in memory and a restart forgets bans. |
| DW-416 | medium | Resolved | Story 20.16 | Configured sync peers and founder-checkpoint peers can be banned with no operator override; malformed-item threshold reuses junk-defence constants and awaits room review. |
| DW-417 | low | Open |  | A short stall ban (StalledStream) in force blocks a later long-ban fault from the same peer; the longer class is not escalated. |
| DW-418 | low | Open |  | Item-lane (award, stage, cancel, Foundation) over-budget or flooding senders reach no connection-level ban; only undecodable items score MalformedItems, and the item lane returns no PeerAction. |
| DW-419 | low | Resolved | Story 17.3, Story 14.8 | The circuit error string and test names still say "on the roster" though the bound is now headroom. |
| DW-420 | low | Resolved | Story 14.8 | README prose and mutant-run results still describe 34,099/34,100 (the targets are now 28,535/28,536, D-806) and 48 mutants; mutants.py and the Python testnet scripts were not re-run. *(2026-11-14: today's figures are 28,414 cities (D-808... |
| DW-421 | low | Open |  | Membership of a city is now enforced by the node alone (the circuit bound is headroom): Story 10.4 must move ROSTER_SIZE (validation/payment/mod.rs:59) and ROSTER_LEN together, and re-check the live roster on every credit path, not only ... |
| DW-567 | high | Resolved |  | Running out of relay budget alone gets an honest relayer banned at the connection for 2 h: the junk defence scores OVER_BUDGET_PENALTY, reaches DROP_SCORE on valid-only traffic, and every Drop becomes a comms ban. |
| DW-568 | medium | Resolved | Story 20.6, Story 12.15 | StalledStream bans the honest holder of a heavier branch: "stall" means our tip hash is unchanged, and the branch path holds blocks and moves the tip only at the end of the sync. |
| DW-569 | low | Open |  | ban_policy.rs claims to be the ONE place the node decides which verdicts become a ban; inherited Tari ban sites are still live on the comms/DHT path and liveness bans for ever. |
| DW-570 | high | Resolved | Story 12.14, D-216 | ClaimNotMet is opt-in for the liar: four free escapes (fresh tip hash each tip(), claim only on the poll's first answer, a height more than 720 past the fork, serving no headers) mean the 2 h ban 12.4 attaches to it never lands. |
| DW-571 | high | Resolved |  | The sync gate is shared by all peers and goes to whoever answers first, so a fast liar with no mining work (even an inbound stranger) can hold it about 57 s at a time, and a node on a lighter fork stays there while the liar stays connected. |
| DW-572 | medium | Resolved | Story 12.14, D-216 | The peer_moved excuse also forgives a header with bad proof of work, so each round costs the chain-model thread one RandomX check (up to 4096 rounds per sync) while the liar computes nothing. |
| DW-573 | low | Resolved | Story 17.3, Story 12.22 | The header read budget limits each request, not each peer: a requester can re-ask back to back for up to 64 MiB of block reads each time; and the byte check before a rewind refuses only above 2^29 bytes, so the 6 MiB RPC frame is the rea... |
| DW-574 | high | Resolved |  | The seed budget limits one node id at a time: the node-wide limit of 4 RandomX VM builds in flight can never be reached (one thread, at most one build in flight), there is no node-wide rate, and every new node id starts with 2 tokens, so... |
| DW-575 | low | Open |  | Low and info findings from the attack on Story 12.2: a pushed block that misses its target costs 2 RandomX hashes on every resend; ~~no test pins what the PoW cache is keyed on~~ (RETRACTED by Vikram's attack on Story 12.7, 2026-10-24: a... |
| DW-576 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-577 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-578 | low | Open |  | Low and info findings from the attack on Story 12.8: chacha20 0.10.1 is yanked and passes as a warning (fix 0.10.2, lock-only; in the DNS random path rand -> hickory-net -> tari_p2p); tokio 1.52.3 unsoundness advisory RUSTSEC-2026-0386 p... |
| DW-579 | medium | Resolved |  | Story 12.7's commit left main's tari_core lib suite RED: 2 tests fail on HEAD with no mutant, because the new known_attacks.rs row names AGC state and block types that the reachability allowlists at agc_state/tests.rs:2310 and agc_block/... |
| DW-580 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-581 | low | Open |  | Low and info findings from the attack on Story 12.5a: the accept-task call site of the liveness gate is untested (changing it to .is_none() or true reopens the echo to any address and all 22 connection_manager tests stay green); a config... |
| DW-582 | low | Resolved | Story 14.8 | No timeout on a `bb` verify: a hung `bb` child stops the single chain-model thread (`bb_pipe.rs` reads with `read_exact` and no deadline). A suspicion only: no input has been found that hangs `bb`, and a timed-out verify carries the ambi... |
| DW-583 | low | Resolved | Story 22.15, Story 24.7a | A recipient of a garbage ciphertext sees nothing: an authentication failure is reported as `NotMine` (`wallet/src/enc.rs`), so the recipient never learns a payment was sent badly. |
| DW-584 | low | Resolved | Story 17.3 | Time-of-check to time-of-use between hashing the `bb` binary and spawning it: `toolchain_pins::verify_pinned` finds `bb` on `PATH`, hashes the file, and spawns that path afterwards, so a file replaced in between runs unhashed. |
| DW-585 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-586 | medium | Resolved | Story 14.8 | Jawad re-runs `all_slots_api` and his CRS probes on the verification key Story 10.4a regenerated (the tree he tested, `ce47d52`, predates it). A TASK, not a story. |
| DW-587 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-590 | medium | Resolved | Story 17.3, Story 13.5 | A per-peer fair share of the junk defence's global verification bucket (follow-up to Story 12.13, D-216 section 5). With over-budget no longer a ban, many peer ids can drain `GLOBAL_REFILL_PER_SEC` / `GLOBAL_BURST` with valid payments (r... |
| DW-422 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-423 | low | Open |  | Chunks arriving out of index order compare city order only against adjacent indices, so a mis-ordered decision can stick at the last chunk and need a new revision. |
| DW-424 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-425 | low | Open |  | Superseded-revision chunk rows and 0x80 fee records are never pruned; no operational recovery path is documented for exhausting the 8 revisions. |
| DW-426 | low | Open |  | check_term_chain admits a term run without first applying the pending Foundation payments that draw on the same balance, so a run may be admitted and then dropped by every template. |
| DW-427 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-428 | low | Open |  | select_term_last's fee-versus-width-penalty branch (used above the median, fee below the marginal penalty) and the template's "no item left to blame" fallback have no test. |
| DW-429 | low | Open |  | A signed seal has no expiry in its digest, so a seal the Foundation abandoned stays includable until the cutoff while its revision exceeds the recorded one; the lane also keeps obsolete lower-revision |
| DW-430 | low | Resolved |  | Story 12.7 landed without running the AgcChainState reachability guard; its known_attacks.rs uses had no allowlist entry and the guard failed on main until 2026-10-24. |
| DW-431 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-432 | low | Open |  | Story 10.2 smaller findings: a chunk arriving before its seal is refused and lost with no retry (V10.2-2); stored decision rows are never pruned, about 8.4 MB per boundary (V10.2-3); block decode allocates about 11.6x wire size for empty... |
| DW-598 | medium | Resolved | Story 18.8, D-828 | Oversize-batch PeerFault returns in sync_inner are not routed through fault_or_unmet, so a peer owing work can escape ClaimNotMet that way. |
| DW-599 | low | Open |  | unmet() swallows driver errors and a None work, silently disabling the claim check; a peer at height 0 that owes work is exempt by the peer_height != 0 guard. |
| DW-600 | low | Open |  | BlockHeaderError(InvalidNonce) is outside is_bad_proof_of_work_in, so a peer sending it is not classed BadProofOfWork and is bounded only by the rounds cap. |
| DW-601 | medium | Resolved |  | A peer that claims heavy work on the poll and then stalls until SYNC_TIMEOUT, or errors on a later request (peer_moved's tip_claim, headers, blocks), ends as never-ban Transport, not ClaimNotMet. |
| DW-602 | low | Open |  | poll_one's own hand-off of `theirs` to sync_and_report is unexecuted by any test (poll_one needs a real PeerConnection); only the seam is pinned. |
| DW-433 | medium | Resolved | Story 10.5 | Until Story 10.5, a sealed decision that removes cities lets the term's real accrual pass CITY_ACCRUAL_CEILING: 10.3 applies only rate entries, so a removed city keeps accruing at its genesis rate while the freed amount is given to anoth... |
| DW-434 | low | Open |  | Story 10.3 low findings: schedule_of (city_counters.rs:497) is dead code; docs/design.md says a decision can be signed on LocalNet alone while AGENTS.md says MainNet and TestNet carry real keys (D-210). |
| DW-435 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-436 | low | Open |  | CityNotOnRoster scores MALFORMED_PENALTY, so an honest peer racing a reorg that removed an added city can be dropped. |
| DW-437 | low | Open |  | known_attacks test name city_34100_is_rejected_by_the_node... no longer matches its assertion; the name is pinned by the SUITE list. *(D-806, 2026-11-13: renamed `city_28536_is_rejected_by_the_node_and_65536_refused_by_the_circuit`, asse... |
| DW-438 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-603 | medium | Resolved | Story 18.8, D-828 | A proven peer can pre-empt after the holder verifies a header between the verified() check and cancel delivery; a dropped sync may leave a spawn_blocking drive running beside the next holder. |
| DW-604 | medium | Resolved | Story 18.8, D-828 | Ghost waiters (disconnected, skipped or boxed) keep a free gate refused to live peers for up to WAITER_TTL; a full waiter table of strangers returns Busy to proven and dialed peers. |
| DW-605 | low | Resolved | Story 20.11, D-834 | FaultClass::StalledStream and the pub const SYNC_TIMEOUT are now unused by the poll; declared_len clamps to 720 so a short extension still gets an hour-wide ceiling. |
| DW-606 | medium | Resolved | Story 18.8, D-828 | The 15 s zero-work rule is checked once: a peer that verifies one step and then drips one every 14 s holds the gate up to the whole-sync ceiling (at most about an hour for a 720-block declared |
| DW-607 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-608 | low | Open |  | A sync future dropped by the gate (pre-empt, zero-work, ceiling) skips the synchronizer's trailing set(Idle), so its reported state can stay stale until the next sync. |
| DW-439 | low | Open |  | A removal frees NO room under CITY_ACCRUAL_CEILING even in a LATER decision: a decision is judged by the Foundation's store, which does not read the cities' removed flags, so a city removed at an earlier boundary still counts at its defa... |
| DW-609 | medium | Resolved | Story 12.28, D-219 | The run_base_node_with_cli wiring (spawn, slot, Err return) and the process exit status are not driven by a test through the real startup path; the 5 s bound is measured to the watcher, not to process |
| DW-610 | low | Resolved | Story 12.28, D-219 | The agc_node.service ExecStart path and flags are a guess (no User=, base path, hardening); RestartSteps needs systemd 254+; StartLimitBurst stops restarts after 10 crashes with no alert. |
| DW-611 | low | Resolved | Story 12.27, D-219 | A chain-model thread that ends without unwinding (abort, unexpected clean return) does not fire the guard; only a panic does, as the spec decides. |
| DW-612 | low | Resolved | Story 20.14, D-834, Story 19.5 | Seed credits are in memory only, so a restart empties the ledger and refills the stranger bucket (V12.16-4); and the last token of a failed admission is not refunded on our own failure (V12.16-6). |
| DW-613 | low | Resolved | Story 14.8 | A hang caused by a peer-sent block can repeat after each watchdog restart; a bb read timeout is NOT built. |
| DW-614 | low | Open |  | The ChainModelHost Apply arm in agc_selector.rs is not driven by a host-level test. |
| DW-615 | low | Open |  | A refused junk seed leaves its RandomX VM resident; with a large max_randomx_vms (usize::MAX is accepted) nothing evicts it, about 10 GiB/h of growth with no real use (V12.18-1). |
| DW-616 | low | Open |  | Story 12.18's mutants M1 (any gate error short-circuits) and M2 (< for <= at the byte cap) survive its 43 tests; Vikram's two green tests kill them. Also: the builder's validate() call is untested; the shipped preset says max_randomx_vms... |
| DW-617 | medium | Resolved | Story 20.16 | The `outbound \|\| forced.contains(&peer)` branch in `agc_peer_sync::poll_one` has no test; deleting it leaves every test green. |
| DW-618 | low | Open |  | A `force_sync_peers` list longer than 16 re-marks and evicts reserved slots on every poll, so those peers' credits and proofs churn. |
| DW-619 | low | Open |  | agc_peer_sync::poll_one sends MarkOutbound on every 2 s poll for every dialled peer, even one already marked, onto the host's unbounded queue; with a hung host this roughly doubles the blocking-thread leak (V12.26-3). |
| DW-620 | low | Open |  | A dialled peer banned on an already-cached seed keeps its reserved slot and credits through the ban (credits burn only on an admitted build) (V12.26-5). |
| DW-621 | low | Open |  | A re-dial counts as a use: a dialled peer that brings a credit or proof from the inbound LRU gets the dial's tick, not the entry's own last-use tick, so 16 stale-credit ids once dialled demote 16 active holders instead of one (V12.29-1);... |
| DW-622 | low | Open |  | Four 12.29 mutants survive the story's tests (rule 6): M3 an earn is not a use, M4 an admit is not a use, M6 the proven ledger ignores "unproven first", M10 a proven demotion into a full `seen` never evicts; `a_demotion_into_a_full_seen_... |
| DW-623 | low | Open |  | A watchdog that fails to spawn only logs, so the node runs unwatched while looking healthy. |
| DW-624 | medium | Resolved | Story 17.3 | The bb_pipe heartbeat and the production process::exit wiring are covered by no test (needs a real bb child or a subprocess). |
| DW-625 | low | Open |  | The live chain-model thread's heartbeat `install` is pinned by no test: every 12.27 test installs its own heartbeat, so deleting the install (mutant K1) leaves all 16 tests green while the live node then beats only at command start and f... |
| DW-626 | low | Resolved | Story 12.28, D-219 | In the exit watcher an `error!` log runs before `shutdown.trigger()` and before the hard-exit backstop is spawned, and another before `exit`; a blocked log sink (unread stdout pipe, paused terminal, stuck journald, hung log disk) leaves ... |
| DW-627 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-628 | low | Open |  | write_poison_marker logs at error level before fatal.fire_with_code, so a blocked log sink can delay the 115 exit on the poison path (the DW-626 fix covered only the watcher side). |
| DW-629 | low | Open |  | The startup gate maps "the chain-model thread did not answer" (dead before the gate, or busy past its 5 s wait) to exit 115, which the 12.28 unit never restarts; so a panic in kept-block recovery (signal says 102) or a slow start leaves ... |
| DW-630 | low | Resolved | Story 14.8 | The CI failpoint grep (ci.yml:124-133) has no positive control (the localnet-seed check does), and the story test's positive branch runs only under `--features failpoints`, which CI never passes; rewording the parser message keeps both g... |
| DW-631 | low | Resolved | Story 16.14 | Tari's `SoftwareUpdaterService` is live in `agc_node` and trusts a Tari maintainer's PGP key: the one in-node channel that names "the valid update" vouches through someone outside AGC (Jean, Q-C39 sitting). |
| DW-632 | medium | Open | D-814, Story 16.17, Story 4.6 | *Summary withheld pending a disclosure decision.* |
| DW-633 | low | Partly open | Story 15.3, Story 6.4b | Archive serving has no global budget: sync sessions are capped one per node id and node ids are free to make (Jean, Story 6.4 sitting). |
| DW-634 | low | Resolved | Story 13.2, Story 13.7 | A point coordinate x in [r, p) passes the codec but makes bb return Err, and needs no real proof; 13.2's named identity-slot test does not contain it (Jawad, Story 13.1 attack). |
| DW-635 | high | Resolved | Story 4.8 | The first acceptance criterion's live run (1,000 blocks of 10 real proofs on the ten-node network) was NOT done; the bytes-per-payment figure in design.md section 9 comes from in-process measurement |
| DW-636 | medium | Resolved |  | is_pruned_refusal matches the substring "pruned below" in a peer-supplied Transport string; a peer announcing a floor above its tip is also believed. |
| DW-637 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-638 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-639 | low | Open |  | fees.md still prices permanent state from 356 B in about ten places; design.md section 9 now says 874 B per payment (pruned). |
| DW-640 | low | Open |  | FORMAT_VERSION 11 -> 12 refuses every existing store (no migration); the PRE_STORY digest in story_10_3.rs was re-pinned. |
| DW-641 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-642 | low | Open |  | prune_kept_blocks reads a state.record(height) error as a hash mismatch (.ok().flatten()), so a transient engine read error is logged as "not the chain's block" and the cursor moves past it. |
| DW-643 | low | Open |  | kept_header_checked reads the whole kept file (a whole block or record) to serve one header, and charges its full length to the header stream's budget. |
| DW-644 | low | Open |  | The "never credited proven" exemption for a pruned refusal keys on a text the peer chooses, so a block withholder skips it by saying something else (Vikram, Story 6.4 attack). |
| DW-645 | low | Open |  | An honest pruned peer that delivered applied blocks loses its proven credit when its own floor moves mid-sync, because the exemption reads only the final error (Vikram, Story 6.4 attack). |
| DW-646 | low | Open |  | fetch_agc_payments with an empty id list answers OK below a pruning node's floor, and get_agc_tip reads tip and floor in two host asks (Vikram, Story 6.4 attack). |
| DW-647 | low | Open |  | The node hashes the note tree one level at a time for every leaf on one serial hasher, so it cannot keep up at the billion-wallet design point at ANY tree depth (Heiko, deeper-tree costing). |
| DW-648 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-649 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-650 | low | Open |  | Mempool test uses kill -9 plus a fixed 300 ms sleep (Unix-only, timing-dependent); the reorg test accepts any tip in 6..=9. |
| DW-651 | low | Open |  | The machine-hasher classifier names only `Hash` and `Awards(Hasher)`; other AgcStateError variants that may wrap a dead hasher (Foundation, term) would still poison on a failed restore. |
| DW-652 | low | Resolved | Story 17.3 | reload()/recover() re-hash the zero nodes with a dead hasher (NoteTree::new) and write the durable poison on the plain apply path (Jawad, Story 13.10 attack). |
| DW-653 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-654 | low | Open |  | Other typed variants (PeerFault, TryLater, BadProofOfWork) are bounded only at log time, not at construction. |
| DW-655 | low | Open |  | The compact-relay Bridge bounds its `RelayError::Peer` text (compact.rs fetch) with no test; reverting that line fails nothing. |
| DW-440 | medium | Resolved |  | The term resolver's cache stamp (revision, merkle_root, chunk_count) does not cover the seal's removal list, so a reorg to an equal-stamp seal with different removals leaves the engine serving the other fork's removals (Heiko M-1, Story ... |
| DW-441 | low | Open |  | `phase1_math::validate_decision` counts an added city at its zone rate in a later decision; the node counts zero (D-215 item 2) (Heiko L-1, Story 10.4 review). |
| DW-442 | low | Open |  | A removed city's expired, unpruned award rows can never be pruned, since pruning needs a credit to the city (Heiko L-1, Story 10.5 review). |
| DW-656 | low | Open |  | Relay senders log a peer's RPC error text and `reason` whole, so "every peer string is bounded" (13.12) is false at two senders (Vikram, Story 13.12 attack). |
| DW-443 | low | Open |  | The read_term route recomputes per request with no per-tip cache (unlike read_award_table). |
| DW-444 | medium | Resolved |  | Test a_payment_submit_is_charged_to_the_callers_address fails with a bb pairing-points-at-infinity error; not confirmed pre-existing. |
| DW-445 | low | Open |  | The mining preset's get_agc_term allow-list entry has no test that parses the preset (the same gap holds for every AGC route in it). |
| DW-446 | low | Open |  | The agc_pay example's unit tests (term-decide, term-offer, 15 tests) are run by no CI step, in either feature configuration. |
| DW-657 | low | Resolved | Story 17.3 | The restore's hasher question asks the two Poseidon2 children but not the verifier's `bb`, so a verifier respawn that also fails writes the durable poison (exit 115) on a consistent store (Jawad, Story 13.13 attack, J13.13-1). |
| DW-658 | low | Open |  | `Poseidon2::has_failed()` means "seen", not "delivered", so with no fatal signal installed a dead hasher plus a restore failure returns unpoisoned and exits nothing (Jawad, Story 13.13 attack, J13.13-3). |
| DW-659 | medium | Resolved |  | Condition 5 of D-227 is not done: Heiko's re-read of the widened index decomposition and Jawad's attack on it. |
| DW-660 | low | Open |  | The node's tests prove one note at 2^32 and at the last leaf against a self-consistent root, not a tree holding 2^32 leaves; per-payment state cost at depth 40 and design.md §9 sizing are not |
| DW-661 | low | Open |  | A depth-32 note store reopened at depth 40 fails with DepthMismatch and there is no FORMAT_VERSION bump or resync note. |
| DW-662 | low | Resolved | Story 14.8 | Bit permutations in the index decomposition survive every nargo test and mutants.py (swapping decomposed bits 33 and 34 in tree.nr passes all 61 tests) (Jawad, Story 13.11 attack, J13.11-1). |
| DW-663 | low | Resolved | Story 14.8 | The circuit README's CT_LEN and headroom figures are stale at depth 40: the 2^14 step is at CT_LEN 271, not 376 (Jawad, Story 13.11 attack, J13.11-2). |
| DW-664 | low | Open |  | The wallet does not refuse an index at or above 2^40 before proving (it fails inside nargo, not as BadMembership), and the NoteTreeError::Full text still says "~4.3B" (Jawad J13.11-3, Heiko H13.11-2 and H13.11-3, Story 13.11). |
| DW-665 | low | Open |  | No NoteTree test appends across the 2^32 boundary (Jawad J13.11-4; the same gap as DW-660). |
| DW-447 | low | Open |  | The factory's pinned seed and contains() are variant-blind (contains is hardcoded to v1). |
| DW-448 | low | Resolved | Story 19.2c, D-905, D-912 | RANDOMX_V2_FIRST_MAJOR_VERSION = 17 is a placeholder with an open upper bound, and nothing refuses scheduling v2 on a network while it is a placeholder. |
| DW-666 | medium | Resolved | Story 14.8 | TOCTOU between the CRS hash check and bb opening the file (and a same-length, mtime-restored swap passes the cache). |
| DW-667 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-668 | low | Resolved | Story 14.8 | Only bn254_g1.dat is verified at run time; a bb path reading grumpkin_g1_v2.flat.dat would be unchecked. |
| DW-669 | medium | Resolved | Story 17.3 | No test shows `bb prove` is given `CRS_PATH=<checked dir>`: the wallet refusal tests are satisfied by the earlier check in `Prover::pinned`. |
| DW-670 | medium | Resolved | Story 17.3 | The CRS verification cache (node `verified_crs`, wallet `verified_crs_dir`) has no test that a changed file is re-hashed. |
| DW-671 | low | Resolved | Story 17.3 | The check fires at the first `bb` spawn, and no test starts the agc_node or wallet process against a bad CRS. |
| DW-672 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-673 | low | Resolved | Story 17.3, Story 14.8 | `install.sh` cannot place the 256 MiB CRS: no pinned URL or release asset exists. |
| DW-674 | low | Open |  | The `Err(e)` arm of `submit_from` (a proof verified, then `pool.insert` refused) and a peer being refused by the fair share through `submit_from` have no test of their own. |
| DW-675 | low | Open |  | A valid payment that is admitted (refunded), evicted by other users' higher-fee payments and resubmitted costs the node a verification each cycle with no budget spent; not analysed against I-10. |
| DW-676 | low | Open |  | Window expiry is tested only in the unit test with virtual time, not through the RPC service. |
| DW-677 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-678 | low | Open |  | audit_gate_plant.sh treats any non-zero cargo-audit exit (advisory-db fetch failure, parse error) as a gate FAIL, so a hickory plant could "fail as expected" for the wrong reason. |
| DW-679 | low | Open |  | audit_gate_osv.sh would raise a TypeError (exit 2, a spurious red, not a silent pass) if osv-scanner emitted null for results/packages/groups, and a schema rename would pass silently except that the |
| DW-449 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-450 | low | Open |  | The panic hook is process-global, never restored, swallows panic messages, and --test-threads=1 is only a comment. |
| DW-451 | low | Open |  | No time or allocation bound on hostile inputs (I-10 cost angle), and the 2^22 ToKey case runs in-process where an OOM abort cannot be caught. |
| DW-452 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-453 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-454 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-455 | low | Open |  | Handshake frame limit may stay lowered if recv_next_frame is cancelled mid-await; reject_at_capacity drops a substream silently so the client waits out its handshake timeout. |
| DW-456 | medium | Resolved |  | L-12 read timeout is stall-based, so a peer dripping one byte per under 30 s holds a session indefinitely. |
| DW-457 | low | Open |  | min_peer_version removed (accepted and ignored) and Cache DB profile uses secure_delete OFF; no recorded AGC decision. |
| DW-458 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-459 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-460 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-461 | low | Open |  | is_trimming in the dedup cache is not reset if trim_entries_at panics, so later trims would be skipped. |
| DW-462 | low | Open |  | UPSERT_HIT_SQL keeps the first is_signed value on conflict and number_of_hits is not capped at i32::MAX. |
| DW-694 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-695 | low | Open |  | transaction_id_of_wire_bytes clamps a wire shorter than 392 B (proof hashes as empty) instead of returning an error; pre-existing behaviour, no caller passes a short wire. |
| DW-696 | low | Open |  | No test places a version-1 pruned record in the block store and reads it through payments_of_kept; only the unit test checks the magic byte. Moot pre-genesis (no deployed records), worth a store-level |
| DW-697 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-698 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-699 | low | Open |  | A pending entry whose height is at or below the tip but whose hash is unknown never leaves the pending set until restart, so the dev's Spec Change Log claim "a squatter's entry dies when the tip reaches its height" is not true for an unk... |
| DW-700 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-701 | low | Open |  | Scenario (e) cannot show a live skip of an encumbered removal, and (f) cannot send a payment naming an added city (wallet/src/send.rs refuses ids past the roster). |
| DW-702 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-703 | low | Open |  | The term_schedule bin silently accepts a duplicate city across rate/add/remove lines and a city that is both added and re-rated, where the chain would refuse. |
| DW-704 | high | Resolved | Story 16.15 | CI had never passed (530 of 530 runs failed, AL-1): node job lacked protoc, both nargo extractions asked for `nargo` where the archive lists `./nargo`, and libz-sys 1.1.29 tripped RUSTSEC-2026-0418. |
| DW-705 | high | Open | D-812, Story 16.24, Story 16.8 | *Summary withheld pending a disclosure decision.* |
| DW-706 | high | Open | Story 19.14, D-858 | *Summary withheld pending a disclosure decision.* |
| DW-707 | medium | Resolved | Story 16.7 | No Foundation signing tool exists for any network but LocalNet's feature-gated `agc_pay foundation-pay`, and the testnet faucet policy is unset (AL-3, Story 6.1 Ask First). |
| DW-708 | medium | Resolved | Story 17.3, Story 14.8 | No CI job runs circuits/payment/vk/regenerate.sh --check, so the vk whose sha enters the genesis digest is never rebuilt in CI. |
| DW-709 | low | Open |  | Manifest lines for emission and keys are read from the same constants the tests compare against, so a change to ConsensusConstants emission alone would not be caught. |
| DW-710 | high | Resolved | Story 14.2, D-142, Story 14.8 | A smaller transaction weakens the spam limits unless fees.md's byte constants are re-derived with it (I-10). |
| DW-711 | medium | Resolved | Story 4.7 | The compact relay's nullifier short id does not bind the proof bytes D-86 puts in body_root, so a held proof variant makes a rebuilt block fail to match. |
| DW-712 | low | Resolved | D-233, Story 14.8, Story 3.6 | A phone wallet on `bb` needs the witness solver as a library: today's wallet runs `nargo execute` for each payment, about 0.6 s of recompiling on a laptop. |
| DW-713 | low | Open |  | The wallet's golden test rebuilds the 64-note tree with a local fold instead of a shared tree, a third copy of the fold logic beside the harness and the node. |
| DW-714 | low | Open |  | Nothing checks that agc-poseidon2's mutation-seam feature stays out of the release dependency tree of agc_node and the wallet. |
| DW-715 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-716 | low | Open |  | `phase1_math::Treasury::new`, `deposit_in` and `entitlement` take the annual rate as a bare `u128`, so a caller passing a zone index (0..4), as the pre-1.24 signature took, still compiles and means a few base units a year. |
| DW-800 | medium | Resolved | D-143 | Jean's sitting on the median parameters and the fee constants, on the 778 B numbers, is still owed (owed since D-34). |
| DW-801 | low | Open |  | The 27,230 B floor holds exactly 35 payments and no coinbase or header, so a block of 35 payments is a few bytes over M. |
| DW-802 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-803 | medium | Resolved | Story 17.11, Story 17.3, D-828 | Kept state a payment of 748 B is assumed; if the trims do not come off kept state one for one, section 9's "no worse than today" is false. |
| DW-1689 | low | Open |  | the kept bytes a payment leaves on a node were measured on the 778 B layout; re-measure them on the pair-key payment (751 B, 793 B with two inputs). |
| DW-804 | low | Open |  | The cost of receiving and parsing a junk payment that the admission budget then drops is not budgeted, and a Gbit carries 8.9x more of them at 778 B. |
| DW-805 | medium | Resolved |  | Cross-machine determinism of the setup is unproven: only two runs on one server (i7-8700) were compared. |
| DW-806 | medium | Resolved | Story 16.11 | The G2 pin rests on two observations of the same file from crs.aztec.network, not an independent source; Heiko's check owns it. |
| DW-807 | medium | Resolved | Story 16.11, Story 14.8 | No committed expected sha256 for the PLONK vk/pk, no CI job running circuits/plonk, srs.Load hashes G1 then re-reads it (TOCTOU), pins file path overridable by env, vendored source is not hashed, 778 |
| DW-808 | medium | Resolved | Story 14.8, D-146 | CI has no step for plonk-verifier, and its differential, speed, hostile and key tests need the gitignored corpus (Go oracle plus the Ignition SRS), so a fresh checkout cannot run them. |
| DW-809 | low | Open | Story 18.21 | verify_parsed takes a hand-built Proof whose fields are all pub, so a caller can bypass the identity refusal and the one-encoding rule that Proof::from_bytes enforces. |
| DW-810 | low | Open | Story 18.21 | pub mod seam (doc(hidden)) exposes derive(), which skips the relation check, to any downstream crate; put it behind a non-default feature before the crate is wired. |
| DW-811 | low | Open |  | tests/speed.rs asserts a wall-clock p99 below 10 ms with no release-build guard, so it fails under a plain debug cargo test. |
| DW-812 | medium | Resolved | Story 14.8, D-811 | plonk-verifier: the mutants batch-lambda-no-h1-only and batch-lambda-no-h2-only are real forgeries, not defence in depth, and no test catches them |
| DW-813 | medium | Resolved | Story 14.8, D-146 | plonk-verifier: nothing makes a caller pin the verifying key, and the transcript does not bind the key's size, generator, coset shift or tau G2 |
| DW-814 | low | Open |  | The wallet hashes secret-derived values with arkworks field arithmetic, which is not promised to be constant-time; the threat model is silent |
| DW-815 | low | Resolved | Story 14.10 | The strict codec gives one byte string per proof, not one proof per statement; a second valid proof for a seen one is unattacked |
| DW-816 | low | Open | Story 18.21 | plonk-verifier: the named-asymmetry list omits the degenerate-zeta refusal (zeta equal to 1 or to one of the first twelve roots of unity) |
| DW-817 | medium | Resolved | Story 16.10 | The wallet hashes agc_prover and then runs it by path (TOCTOU), and assets_dir does not check that the directory is owner-only. |
| DW-818 | low | Open |  | The witness JSON and Esk pass through plain Strings and Scalars that are not zeroized; the Go child keeps its parsed witness unscrubbed. |
| DW-819 | low | Resolved | Story 16.2 | Esk::from_bytes_for_test and seal_tx_with are pub in release builds, so a caller can fix esk and repeat a keystream. |
| DW-820 | low | Open |  | assets_dir and PinnedProver::pinned (absolute AGC_PLONK_DIR, HOME fallback) and the TooOld refusal in build_payment_778 have no test. |
| DW-821 | low | Resolved | Story 16.2, D-804, D-234 | A wallet restored from seed cannot recover or prove what it sent: esk is fresh and unstored and there is no outgoing key |
| DW-822 | low | Resolved | Story 16.2 | docs/note-encryption.md overstates what a repeated esk loses: it links two transactions by equal epk, it does not repeat the keystream (cm is in the key) |
| DW-823 | medium | Resolved | Story 16.10 | A swapped agc_prover owns sk, including through the proof's blinding; the pin is the only defence, and hash-then-exec-by-path leaves a gap (sharpens DW-817) |
| DW-824 | low | Open |  | Neither the wallet nor agc_prover locks memory, so sk can reach a swap file (joins DW-818) |
| DW-825 | info | Resolved | Story 16.2 | gnark's prover blinding randomness source is unread; a weak source leaks the witness through the proof and the pin cannot help |
| DW-826 | low | Resolved | Story 14.8, D-146 | wallet/src/send.rs unit tests that read AGC_CRS_DIR race with others that set it (intermittent failure of the_crs_on_this_machine_is_the_pinned_one and two more) |
| DW-827 | low | Resolved | Story 14.8a, D-813 | Story 14.8 must refuse an out-of-roster city on EITHER tuple of an 822 B payment and fix a rule for equal or reordered nullifiers |
| DW-828 | low | Open |  | No test pins that agc_prover refuses a missing or unknown -circuit as usage |
| DW-829 | low | Open |  | select_pair_excluding is O(n^2) in usable notes with no candidate cap |
| DW-830 | high | Resolved | D-146, Story 14.8 | The Mechanism 3 byte budget is 5% of the effective median, and the median floor is now 27,230 B, so a block can carry 1,361 B of awards, stage actions, cancellations, Foundation payments and term items: a term chunk (up to 4,096 B) and a... |
| DW-831 | low | Resolved | D-811, Story 14.8 | The H2-only half of DW-812: no forgery is known, and none is shown impossible |
| DW-832 | medium | Resolved | Story 14.8 | The wallet's five proving test targets run in no CI job: they need Go, the Ignition setup and about 20 s of key generation |
| DW-833 | medium | Resolved | Story 14.8, D-146 | Integration I-D (the ten-node legs on the PLONK payment) was not run by Story 14.8 |
| DW-834 | low | Resolved | Story 14.8 | Two agc_node end-to-end tests that build a real PLONK payment are `#[ignore]`d unless the prover assets exist |
| DW-835 | medium | Open | Story 14.8, D-811, Story 14.9 | *Summary withheld pending a disclosure decision.* |
| DW-836 | medium | Resolved | Story 14.8 | The batch-lambda-no-h1-only mutant is an explained survivor with no killing test (DW-812 half closed; DW-831 is Heiko's to confirm). |
| DW-837 | low | Resolved | Story 16.2 | The node does not check that epk is a valid compressed curve point; a junk epk is relayed and costs scanning wallets a failed decode. |
| DW-842 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-838 | medium | Open | Story 14.8, D-811, Story 14.9 | *Summary withheld pending a disclosure decision.* |
| DW-839 | low | Open |  | The prover job's `toolchain/check.sh` step swallows the script's exit code (`\|\| true`) and fails only on a printed red line that does not mention python3 |
| DW-841 | medium | Resolved | Story 14.8 | `PRUNED_MAGIC` stayed at version 2 although Story 14.8 changed the retained statement from 392 B to 266 B, so a pruned record of either layout carried one version byte |
| DW-843 | medium | Resolved |  | The main machine built `agc_prover` `d56cb353…` against the pinned `96d6b906…`, so 37 wallet proving tests and the two ignored end-to-end tests could not run here |
| DW-844 | high | Resolved | Story 17.3, Story 1.25, Story 16.5 | A Foundation payment signed by a signer set of more than 235 signers is over `M3_BLOCK_FLOOR_BYTES`, so it can never ride a block at any median under the share's crossover (a limit derived from a median, not from `MAX_SIGNERS`) |
| DW-845 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-846 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-847 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-848 | medium | Resolved |  | The Story 16.5 test `story_16_5.rs:367` names `crate::agc_service` and trips the `story_2_6c::agc_service_is_reachable_from_no_live_path` guard, which fails the full suite and `genesis/build.sh |
| DW-849 | medium | Resolved | Story 17.3, Story 16.17, D-814 | The founder-checkpoint pending set can be filled with checkpoints that will never verify: `precheck` checks only that each signing key is a distinct founder key, not the signatures, and a full set (8) refuses every later submission witho... |
| DW-850 | medium | Resolved |  | Jawad's skill (an internal planning record (not published)) still describes only Noir, nargo, Barretenberg and UltraHonk; the stack he must attack is gnark PLONK on Ignition (D-233), cut over by Story 14.8. |
| DW-851 | medium | Resolved | Story 17.3, Story 3.6 | Story 3.6's spec (the phone proof) still names Barretenberg's prebuilt Android and iOS libraries; the prover is gnark PLONK since D-233 and Story 14.8. |
| DW-852 | low | Open |  | The two-input junk charge rests on medians and on two machines' figures; at p99 a two-input verification costs about 20 % more per byte than the charge assumes, and the fairness counters still count verifications, not microseconds. |
| DW-853 | medium | Resolved |  | The wallet's outbox cannot hold an 822 B two-input payment: `submit.rs` refuses any length but 778, `BuiltPayment822` has no `write_to`, and a confirm marks only `nullifier_a` spent. |
| DW-854 | low | Resolved | Story 4.7, D-815 | The compact block announcement's size limit was not widened for a block of two-input payments: a block of more than about 4,100 of them (about 3.4 MB) cannot be announced compactly, and no fallback exists. |
| DW-855 | low | Open |  | `GetAgcPaymentStatus` refuses a query by a two-input payment's `nullifier_b`; it reads the nullifier at bytes 32..64 of the request, as for a one-input payment. |
| DW-856 | medium | Open | Story 18.21 | *Summary withheld pending a disclosure decision.* |
| DW-857 | low | Open |  | Combining a block's PLONK proofs into one check is not built; it would cut the block path's pairing work, but it is consensus-critical code even though nothing about it freezes. |
| DW-858 | low | Open |  | Node storage trims that move no consensus byte are not built: a lean node, skipping the scan-index tables on a node that serves no wallet, and the 128 B a payment stored twice. |
| DW-894 | low | Open |  | The Tari legacy maturity ramp (720/540/360/180) in `block_rewards_spendable_at_height` and `transaction_components/consensus/consensus_manager.rs:249` was not moved to 1,440 (60 s) by Story 1.25. |
| DW-895 | medium | Resolved | Story 1.25 | `an_item_refusal_clears_the_items_and_never_drops_payments_or_degrades` no longer has two blames at item-drop bound 1, so "cut, not clear, at the bound" is covered only at bound 0. |
| DW-896 | low | Resolved | Story 17.16, D-829 | `FOUNDATION_MAX_PAYMENTS_PER_BLOCK` (2), `MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK` (16) and `TERM_CHUNKS_PER_BLOCK` (2) were not halved with `MAX_AWARDS_PER_BLOCK` by Story 1.25, so their per-wall-clock rate doubled at the 60 s target. |
| DW-897 | medium | Resolved |  | `ROOT_WINDOW_LEN` (200), the LWMA window (90) and the mainnet minimum difficulty (600,000) are consensus-relevant but are not genesis inputs, so two nodes built with different values share the genesis id G and then fork. |
| DW-859 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-866 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-869 | medium | Resolved | Story 17.10 | `docs/fees.md` section 4.4 is stale: it still reasons from the old forfeited-reward rule and the old constants, and the weekly digest (D-817) and the hobbyist cost argument rest on it. |
| DW-874 | medium | Resolved | Story 16.37, Story 16.38 | No test shows that a payment proved on one network is refused on another (a TestNet payment replayed on MainNet, both payment shapes). |
| DW-875 | low | Resolved | Story 19.6, Story 19.12 | No test shows that a forged Monero merge-mining Merkle branch that repeats a hash (the duplicate-last-leaf trick of Bitcoin's CVE-2012-2459) is refused. |
| DW-876 | medium | Open | D-212, Story 8.8, Story 14.11 | *Summary withheld pending a disclosure decision.* |
| DW-863 | low | Resolved |  | The wallet keeps no local record of what it sent (recipient, value, rseed): a user cannot see, on the device that sent a payment, to whom it went or how much, after it is confirmed. |
| DW-864 | low | Open |  | The PLONK paper (ePrint 2019/953) was not read for the zero-knowledge argument of Story 16.2; its zero-knowledge section and its edition are unrecorded. |
| DW-865 | medium | Resolved |  | After a restore from the seed a wallet does not learn which of its recovered notes were already spent, so its balance can be too high until a payment is refused. |
| DW-867 | low | Resolved | Story 22.10, Story 24.7a | The scanner does one key agreement per output (two a payment), and a second for each tag survivor; the D-234 saving of one per transaction is not realised. |
| DW-868 | info | Open |  | The measured cost of the prover's statistical option: user CPU time +0.8 % (one input) and +0.3 % (two inputs), peak memory not higher; the record was made under load. |
| DW-873 | info | Open |  | gnark's vendored prover discards the entropy error. |
| DW-877 | medium | Resolved | D-820, D-815, Story 16.27 | Story 6.5's spec is a 2026-09 draft that does not carry D-815 §5, and its `blocked_by` (Stories 6.1 and 6.2) makes Story 16.26 (which depends on 6.5 and which epics.md says blocks 6.1) a cycle that cannot launch. |
| DW-878 | low | Open |  | Story 16.26's "pool total against the issuance schedule" has no non-vacuous form from the pool fold alone: `pool <= generated + Foundation mint + releases` follows from the fold's own arithmetic and cannot fail. |
| DW-879 | low | Open | Story 16.25 | A block larger than one message is not PUSHED: method 8 (`push_agc_block`) carries a block whole in one request, so a push of a block above the frame fails at the sender, and such a block reaches peers only through the poll's sync (Story... |
| DW-880 | low | Resolved | Story 20.6, Story 15.3, Story 20.12b | A node serving block streams holds up to one whole block per open stream with no node-wide ceiling on streams: `StreamSessions` bounds one stream per peer, not the total, so the memory a serving node can be made to hold is (peers with a ... |
| DW-881 | low | Open |  | `epics.md` Story 16.25's acceptance text contains two statements that cannot be built as written: "reassembly is counted in comms' decode budget per peer and across the node", and "the declared total is checked against the ceiling at the... |
| DW-882 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1000 | high | Resolved | Story 18.19 | Nothing signs, submits or reads a city re-key batch except the node itself: `agc_sign` and `agc_pay` do not know the batch (it refuses it as "N bytes are not any item this tool reads"), there is no wallet route, and no read-only driver v... |
| DW-1001 | low | Open |  | The term undo log (`0x70 \|\| height`) in the Foundation table is never evicted past the rewind floor, so a roster-wide re-key leaves about 1.2 MB of permanent journal (more on each further re-key), and the per-height log of EVERY block ... |
| DW-1002 | low | Open |  | The void prune looks only at the FRONT of a city's award stream, so a void award behind a live front (or past `MAX_PRUNE_PER_BLOCK`) keeps its remainder out of `available` and the monthly cap until its own expiry (at most 6 epochs); no c... |
| DW-1003 | low | Open |  | Story 16.24's review notes not applied: Heiko N1-N8 and Jean N7, N8, N11, N12, N13 (hardening and wording, no known defect) |
| DW-870 | low | Open |  | iOS is not measured: proving, memory and scan on an iPhone |
| DW-871 | low | Open |  | No real 3-4 year old or budget phone has been measured; the slow-core figure is an estimate on a newer phone |
| DW-872 | low | Open |  | The prover has not been timed inside a backgrounded app; Android may move it to the slow cores or throttle it |
| DW-1004 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1005 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-900 | low | Open |  | Nothing provisions the pinned Go toolchain on a fresh machine: `agc_prover/install.sh` and `build.sh` assume `~/toolchains/go`, and only the CI `prover` job installs it (by an inline step). |
| DW-901 | medium | Resolved |  | `agc_service_is_reachable_from_no_live_path` is RED on main: Story 16.5's test file names `crate::agc_service::relay::announce_limit` at line 367 and the guard's scan counts that line as a live reach. |
| DW-902 | medium | Resolved |  | agc_service_is_reachable_from_no_live_path is red on main: Story 16.5's story_16_5.rs:367 names agc_service::relay::announce_limit and is not allowlisted. |
| DW-903 | low | Open |  | `plonk-verifier/mutants.py`'s control run (the unmutated copy, which must PASS) went RED on its first run against a reused `MUTANT_SCRATCH`, and passed on a fresh one: a stale shared cargo target is the probable cause, so a rerun in the ... |
| DW-904 | low | Open |  | On the server (hand-off #5) the `roster`, `genesis` and `node` local-CI jobs cannot go green, so a scheduled full pass there is always NOT GREEN: `python3` is 3.14.4 where `toolchain/pins.env` pins 3.13.5, and the node job's `cargo build... |
| DW-905 | low | Resolved | Story 17.1 | The scheduled local run has no backoff, and a pass recorded on a DIRTY tree counts as a pass: a job that keeps failing is re-run at every firing, and `scheduled_decision` reads `head` and `at` without looking at `dirty`. |
| DW-906 | low | Open |  | The `audit` and `audit-trees` jobs install the same two tools with the same pinned versions in two places (cargo-audit 0.22.2 and osv-scanner v2.6.0 with its sha256), in `ci.yml` only. |
| DW-907 | low | Open |  | The `GO-2026-5932` ignore entry in `node/osv-scanner.toml` has no expiry: it holds until someone remembers to revisit it. |
| DW-908 | low | Open |  | `toolchain/check_ci_pins.py` proves each `uses:` ref is a 40-hex commit with a tag COMMENT, not that the hash is the commit that tag names (a wrong hash, or a tag moved since, passes). |
| DW-909 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-910 | low | Resolved | Story 17.1 | The "never 29 untested commits" bound holds only while fewer than about 20 commits land between daily timer firings. |
| DW-911 | low | Open |  | The assurance job asserts that each mutation suite printed a summary line, not that it ran the expected number of mutants. |
| DW-912 | low | Open |  | ci_local.py takes no lock of its own, so a hand-started --scheduled run can overlap the timer's run. |
| DW-913 | low | Open |  | check_ci_pins.py reads only .github/workflows/*.yml with a line regex: a composite action under .github/actions or a flow-style uses entry would not be seen. |
| DW-914 | low | Open |  | .github/workflows/ci.yml has no `permissions:` block, so every job runs with the default token scope; pinning the actions by hash does not limit what a pinned action may do. |
| DW-915 | low | Open |  | In the GitHub `assurance` job a red suite stops the job, so the later suites report nothing; `ci_local.py --scheduled` forces keep_going and does not. |
| DW-916 | low | Open |  | TRIGGERS sends an edit of testnet/scripts/audit_gate_osv.sh or audit_gate_plant.sh to `audit-trees` only (or to no job), never to the `audit` job that also runs them. |
| DW-917 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-918 | low | Open |  | The assets directory's parent directories are not owner/mode checked, and symlinks are judged by their target. |
| DW-919 | low | Open |  | An Android build (target_os = "android") takes the non-Linux path route with no swap defence although Android has memfd_create. |
| DW-920 | low | Open |  | Method 6 has per-peer budgets only; there is no node-wide fetch ceiling, so a party rotating more than MAX_FETCH_WINDOWS peer ids resets its own spent window. |
| DW-921 | low | Open |  | Concurrent misses for the same uncached (height, hash) are not coalesced, so each reads and indexes the block. |
| DW-922 | low | Open |  | The fetch cache's byte bound counts the bytes a miss READ, not the memory of the decoded block and its payment index, so resident memory can exceed FETCH_CACHE_BYTES by the decode and index expansion. |
| DW-923 | low | Open |  | `wallet/Cargo.toml` still lists `zcash_note_encryption =0.5.0` and its comment still says "Zcash's note encryption over Grumpkin", but nothing in `wallet/src`, `wallet/tests` or `wallet/benches` uses it. |
| DW-924 | low | Open |  | `docs/design.md` section 3.3 still describes UltraHonk (retired by D-233) and says it describes "the code that runs today", and `docs/note-encryption.md` "Measured for AGC" still tabulates the old format (ChaCha20-Poly1305 AEAD, `zcash_n... |
| DW-925 | low | Open |  | D-804 item 3's ML-KEM-512 sizes (the "about 850 B" address) are not FIPS 203 figures and were quoted from memory in the decision. |
| DW-860 | low | Open |  | The note-pool audit and its tool cannot total a height kept only as a pruned record (Story 6.4): the block weight `w` is gone. |
| DW-883 | low | Open |  | No test moves the effective block-width median above its floor, so the fold's in-memory BlockWidthWindows is checked against the node's only at the 27,230 B floor. |
| DW-884 | low | Open |  | The block-dir reader and the tool hold the whole chain in memory and print with println!, which panics on a broken pipe. |
| DW-926 | low | Open |  | fuzz-replay triggers omit genesis/, Public_keys/ and Resources/, which the rs-genesis and checkpoint seeds depend on. |
| DW-927 | low | Open |  | The allocation guard records only the largest single request on the calling thread. |
| DW-928 | low | Open |  | An .open sidecar's DW id is never checked against the ledger, so a fixed finding can stay #[ignore]d. |
| DW-929 | low | Open |  | The libFuzzer wrappers are compiled only in the manual fuzz job, never in a default job. |
| DW-930 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-931 | low | Open |  | A committed timeout-* or oom-* crash input is replayed with no time or memory bound on stable, so it could hang or abort the cheap job. |
| DW-932 | low | Open |  | The wallet fuzzing-feature guard in structure.rs reads source text only and would not catch the feature enabled through a dependency. |
| DW-933 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-934 | low | Open |  | `docs/fees.md` header and section 1 table say the code carries 112, 300,000 B and 2^29 until Story 14.8, and section 9 says the code does not move, but `reference/phase1-math/src/lib.rs` already carries C1 = 894, floor 27,230 B and ceili... |
| DW-935 | low | Open |  | D-817's "about 55 GB pruned" is only the kept-files share of a payment (298.0 of 708.1 B); with the engine rows the same blocks are about 130.3 GB a year. |
| DW-936 | low | Open |  | `REFRESH_FEE_FLOOR` in `reference/phase1-math/tests/spec_claims.rs` is still 775,000 (the old 6,920 B fee); a refresh now costs 695,532 atomic units. |
| DW-937 | low | Open |  | Proposals for the main machine from the incentives note: add a per-city inclusion-latency row and a histogram of spends by position within an epoch to the weekly chain-health digest (D-817), and add a test that pins a holder's epoch-phas... |
| DW-938 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-939 | low | Open |  | `node/Cargo.lock` pins rustix 1.1.4, which RUSTSEC-2026-0486 (xattr functions, unsound) lists as affected until 1.1.6. |
| DW-940 | low | Open |  | Two reading questions from the 16.14 advisory record: does AGC's ban policy read `MergeMineError::get_ban_reason` (upstream #8357), and does any shipped build enable the `metrics` feature (upstream #8232)? |
| DW-941 | low | Open |  | get_peers builds mpsc::channel(peers.len()), which panics on an empty peer table. |
| DW-885 | low | Open |  | `agc_sign verify` of a first sync checks the signature under its own `K1` and not that `K1` hashes to the award's `C`. |
| DW-886 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-887 | low | Open |  | `agc_sign submit` has no CI test for each of its seven slots (award, stage action, cancel, Foundation payment, seal, chunk, checkpoint). |
| DW-888 | low | Open |  | `agc_sign` does not zeroize `KeyMaterial` or the seed copies made while signing. |
| DW-889 | low | Open |  | `refuse_to_overwrite_key` and `refuse_to_overwrite` compare canonical paths, so a HARD LINK to the key file (or an input) is a different path to the same file and is not caught. |
| DW-890 | low | Open |  | The published LocalNet seeds live in several places with no test that they agree (`localnet_signer.rs`, `testnet/scripts/lib.sh`, `agc_live.py`, `ci.yml`, `check_no_localnet_seed.sh`). |
| DW-891 | low | Open |  | There is no binary-integrity guidance for the offline `agc_sign` build beyond the runbook's hash-compare line. |
| DW-892 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-893 | low | Open |  | `KeyMaterial` and the seed copies are not zeroized, and a hard link to the key file bypasses `refuse_to_overwrite_key`. |
| DW-942 | low | Open |  | Story 16.12's tier (b) (a genuine `ENOSPC` on a small real filesystem) was not run: `sudo` needs a password on this server. |
| DW-943 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-944 | low | Resolved | Story 16.12, Story 16.14 | Two source-scan tests are red on `main` before Story 16.12: `agc_block_types_are_reachable_from_no_live_path` and `agc_service_is_reachable_from_no_live_path`. |
| DW-945 | low | Open |  | A reorg's branch staging (`stage_branch`) still falls back to the old write-after-commit on a full disk; only the single-block apply path refuses. |
| DW-898 | low | Open |  | Story 16.25's ten-node leg (`sync_pieces_e2e.sh`) was written and unit-tested but NOT RUN, and it sizes "above one message" for ONE real payment, not "a few dozen". |
| DW-899 | low | Open |  | A block taken in pieces is held about four times over while it is checked (the reassembled bytes, the decoded block, its protobuf message and its canonical re-encoding), and the reassembly budget counts only the first. |
| DW-946 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-947 | medium | Resolved | Story 18.8, D-828, Story 18.7 | Sixteen free node ids can open streams and never read, pinning every node-wide stream place until the transport times out. |
| DW-948 | low | Open |  | with_serving_budget reads the clock at call time, so calling it before with_serving_clock starts the bucket on the real clock. |
| DW-949 | low | Open |  | Disk work done on a failed or empty read (driver error, Ok(None), a fetch-miss hash mismatch) is not charged to the node-wide serving budget. |
| DW-950 | low | Resolved |  | No lock between concurrent agc-wallet send/sweep processes; two can select one note. |
| DW-951 | medium | Resolved |  | status/confirm read only the first nullifier, so an 822 B payment can be offered but not confirmed. |
| DW-952 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-953 | low | Resolved |  | sweep names a random city without calling check_term, so a removed or announced-for-removal city is built and proved before the node refuses it. |
| DW-954 | low | Resolved |  | wallet tests/queries.rs fails intermittently, also with this story stashed. |
| DW-955 | low | Open |  | agc_node authority_sign test story_16_7 expects "1 to 255" but the tool says "1 to 64". |
| DW-956 | low | Resolved | Story 21.18 | A wrong --network byte reads as a lying node ("evidence does not check"). |
| DW-957 | medium | Resolved | Story 21.23 | --second-node same-node refusal compares host:port strings only; aliases (localhost vs 127.0.0.1) pass as two nodes. |
| DW-958 | low | Open |  | wallet restore/list abort on an unreadable outbox or archive directory after the wallet file was created. |
| DW-959 | low | Open |  | archive::file_into does not fsync the directory after hard_link/rename. |
| DW-960 | medium | Resolved |  | No node-side test drives status_bounded or the host's relay-publication arm for a held conflict. |
| DW-961 | low | Resolved |  | MAX_HELD_CONFLICTS follows the default pool bound, not a configured with_byte_limit pool. |
| DW-962 | low | Open |  | The push task's relay secret (agc_block_relay.rs) and the sync service's own secret differ, so a method-6 fetch of a pushed block would answer NotFound. |
| DW-963 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-964 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-965 | medium | Resolved |  | Story 14.9's ten-node legs: payment, mechanism3, mechanism4 and `agc_live.sh all` PASS on the final format; `agc_live.py prune` and `mvp_end_to_end.sh` do not (DW-969, DW-968), so AC 2 is met for four of six legs. |
| DW-966 | low | Open |  | measure_block, agc_pay build --two-input and the agc_pay confirm network fix have no test outside the ten-node run; no test ties the mining preset allow list to the wallet's routes. |
| DW-967 | low | Open |  | agc_pay --two-input rebuilds the prover per payment and does not guard count 0 or a one-note wallet. |
| DW-1007 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1008 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1009 | low | Open |  | A block stamped far in the future folds all later blocks into a day that never closes, stalling history; an out-of-order sample or a day closed on one node only is never re-checked. |
| DW-1010 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1011 | low | Open |  | GetAgcBlockRange reads tip, block bytes and hashes without one snapshot, so a reorg mid-page reads as "the node's hash is not the hash of the block"; the projection assumes one-input payments and |
| DW-1012 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1013 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1014 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1015 | low | Open |  | Exit codes are combined with max(), so a disagreement and a fault together read as 12; a connection failure on node a is exit 12 but a usage refusal is 64 and the doc comment on run's Err arm says 64. |
| DW-968 | medium | Resolved |  | `agc_live.py mvp` (mvp_end_to_end.sh) registers three awards of one city in one block, but Story 1.25 / D-816 halved `MAX_AWARDS_PER_CITY_PER_BLOCK` to 2, so it fails at "after three awards" (live=2, expected 3). |
| DW-969 | high | Resolved |  | A wiped node seeded from PRUNED peers never syncs on the current tree (ten nodes, `agc_live.py prune`): it stays at height 0 with 9 connections for 900 s; the same leg PASSED on 131703c2. |
| DW-1016 | low | Open |  | Term-decision revision chunks are never pruned: up to 8 revisions of 256 chunks each stay on every node |
| DW-1017 | medium | Resolved | Story 6.1 | J1 junk budget is a cap, not a reservation |
| DW-1018 | low | Resolved |  | J2 zero-penalty refusals have no per-sender rate; DW-804's measurement is still owed |
| DW-1019 | low | Open |  | A junk proof that passes the algebraic relation costs the node a full verify and the attacker about 12 us; design.md §9 and jean_attacks.py §E still carry the old 6,920 B and 5.9 ms figures |
| DW-1020 | low | Resolved | Story 14.10 | The verifier README's list of asymmetries with gnark is incomplete, and verify_parsed, seam and the Proof fields are public API nothing calls |
| DW-1021 | low | Open |  | The committed real-payment corpora are default-mode proofs, from before the statistical option |
| DW-1022 | low | Resolved |  | A two-input payment tells an observer more than a one-input one |
| DW-1023 | low | Resolved |  | The explanation of the mutants.py / mutants2.py survivors 'range check on Owed removed' is circular |
| DW-1024 | medium | Resolved | Story 16.38, D-824, D-825 | Nothing in a payment's statement or note commitment names the network; separation rests on the note-tree root alone |
| DW-1025 | low | Open |  | Owed from the advisory read: govulncheck on agc_prover (Go standard library), the GO-2023-2119 id, and a checklist line that 'no gnark/std import' is what keeps GHSA-3mvx-pp85-pm65 out |
| DW-1026 | low | Resolved |  | agc-plonk setup pins against the nearest toolchain/pins.env above the working directory, not this repository's |
| DW-1027 | low | Open |  | The LocalNet width preset has not been exercised armed: no ten-node or two-host leg with AGC_LOCALNET_WIDTH_PRESET=1 and a real 1B-size block has run |
| DW-1028 | low | Open |  | A LocalNet network where only some nodes arm the width preset forks on the block cap |
| DW-1029 | low | Open |  | An audit replay tool without the preset mis-replays a preset chain by design; the tool's help must say so |
| DW-1030 | low | Open |  | The width-preset prefill (20 MiB) is a tuning value for one load; a bigger load needs a new value and invalidates existing preset databases through the sentinel check |
| DW-1031 | low | Resolved | Story 20.11, D-834, Story 18.8 | The sync's 15 s no-progress rule ends at the first credit: a peer that serves one real block every 14 s can hold the sync gate until the ceiling (about 2 hours) |
| DW-1032 | low | Open |  | Measure the cost of re-checking growing header prefixes on real RandomX at 1,440 headers (the DW-969 fix calls the header gate on cumulative prefixes of 128) |
| DW-970 | medium | Resolved |  | `agc_live.py mvp` after the year boundary: one `agc_pay counters --node` call (28,414 city reads on a node, ten in parallel) does not finish within the harness's 900 s `subprocess` timeout. |
| DW-1033 | low | Open |  | The two-host clock offset by one ssh per sample is unusable: use a persistent connection |
| DW-1034 | low | Resolved |  | agc_load build picks notes the wallet has already spent unless `agc_pay confirm --depth 1` runs after each block |
| DW-1035 | low | Resolved |  | A mined payment's 10M-atom output is too small to re-spend, so a stock cannot be rebuilt from the previous stock's outputs |
| DW-1036 | low | Open |  | The harness's tunnel ports 39110-39119 are inside the kernel's ephemeral range: TIME_WAIT sockets can break agcnet.Net() start-up |
| DW-1037 | medium | Resolved |  | A payment accepted by node 1 was never relayed to node 0 or to nodes 2-4 within 150 s, so a 232-payment block carried 231 |
| DW-1038 | low | Resolved | Story 16.30 | `agc_pay confirm` exits 0 and records a spend for a payment that was never mined, which silently locks the note in the wallet |
| DW-1039 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1040 | low | Open |  | The node refuses an offered payment with "already checking 4 payments" at 386/s |
| DW-971 | low | Open |  | The drop counters are process-wide, so the exact-delta tests of Story 16.30 need `--test-threads=1` |
| DW-972 | low | Open |  | AGENTS.md and the ledger still say --enforce-retired-checkpoints refuses to start; the env var AGC_NODE_ENFORCE_RETIRED_CHECKPOINTS and the config key are now silently ignored; tip None is read as 0 |
| DW-973 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-974 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-975 | low | Open |  | the worst-case block is slow beyond its budgets on THIN: a block at BLOCK_CEILING_BYTES takes about 57 s to fetch and apply against PER_BLOCK_BUDGET 5 s, and a FULL 18 MB block push takes about 72 s of 2 Mbit upload against SEND_DEADLINE 10 s |
| DW-976 | low | Open |  | two time-budget relations rest on unmeasured inputs: `t_send` (R1) and the rewind of REAL blocks (S5) |
| DW-977 | medium | Resolved | `ITEM_RESERVED`, 2026-12-24; a peer's first item still competes with strangers | The city-item lane's check budget had no reserved share: many senders, each inside its own quota, could empty it and an honest sender was refused. |
| DW-978 | low | Resolved | Story 18.8, D-828 | the sync gate's full waiter table refuses a dialed or proven peer before the class order is consulted: with `MAX_WAITERS` + 1 inbound strangers polling every tick a dialed peer waits 40 s against a bound of 19 s |
| DW-979 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-980 | low | Resolved |  | a red leg and its bisect spend the quick run's whole wall-time cap, so the remaining legs never run |
| DW-981 | medium | Resolved | Story 17.2 | the `mechanism4` leg needs about 91 minutes at ten nodes (its per-city counter sweeps), so the tier's 1,800 s leg cap kills it at epoch 46 and a red follows |
| DW-982 | medium | Resolved | Story 17.2 | the `young-city-cap` leg is red at 08e76f0c3c: at epoch 7 (height 71) the node's award table has 6 rows and 0 tombstones where the replay model expects 7 |
| DW-983 | medium | Resolved | Story 17.2 | the `term-boundary` leg is red on every run at 08e76f0c3c: liveness L4 after the restart finds node 9's `sync.no_work_box` ("no verified progress in 15s") |
| DW-1041 | low | Open |  | `AGC_COMPACT_RELAY` log lines appear twice on some nodes |
| DW-1042 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1043 | medium | Resolved | Story 17.16, D-829 | a re-key batch may be crowded out of a block by awards from many city keys (16.19 finding F1) |
| DW-1044 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1045 | low | Open |  | Story 6.8's spec says the stub publishes every removal reason it signs; the Foundation signs removals, not the social layer (16.19 premise gap) |
| DW-1046 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1047 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1048 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1049 | low | Open |  | L2/L5 take no tolerance for a transient read error or a tip that moves between reads; restart and restart-failpoint share one key. |
| DW-1050 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1051 | low | Open |  | The confirm exit selection in agc_pay confirm_cmd (report-only) is not unit-tested as a pure function. |
| DW-1052 | low | Open |  | The console status line's `drops` field (status.rs, the junk merge, spacing, omission when zero) has no test; a payment file that cannot be read (SubmitError::Io) exits 11 (unknown) rather than 64 |
| DW-1053 | medium | Resolved | Story 18.13 | `verifier_fault` cannot see a verifier fault met while applying a block, so a node that cannot verify the network's blocks is told only `stale` (or nothing, if it mines) |
| DW-1054 | medium | Resolved | Story 16.39 | a re-key's revision need only exceed the latest, so one batch at `u32::MAX` makes a city's pending key final for ever |
| DW-1055 | medium | Resolved | Story 17.12, D-829 | an award's progress links are not chain-bound: `C = H(TAG_AWARD_COMMIT, code, K1, expiry)` names no network |
| DW-1056 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1057 | low | Open |  | no fuzz target runs the full payment verify path (decoders only) |
| DW-1058 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1059 | medium | Resolved |  | A wallet file from before this story holds a tree without the first leaf and is never re-seeded; it fails every scan with TreeMismatch until deleted or rescanned. |
| DW-1060 | low | Open |  | GrpcChainSource and the wallet CLI default to MainNet when no network is given, so a LocalNet or TestNet scan without --network fails with an opaque TreeMismatch. |
| DW-1061 | low | Open |  | GetViewTags serves the first leaf as a zero tag at index 0 while GetAgcPublicNotes and GetAgcEncryptedOutputs report the genesis as holding no leaves; undocumented for third-party clients. |
| DW-1062 | medium | Resolved |  | Three reachability tests (agc_block_types/agc_service reachable from no live path, agc_defence not on the block path) fail from lines of Stories 4.8, 16.30 and 16.37, not this story; and Jawad's T5 |
| DW-1063 | low | Open |  | one REAL block above one RPC frame on the two-host network (Jean's D-826 dissent) |
| DW-1064 | low | Open |  | the epoch-opening sweep resolves the whole term-decision table once per city instead of once (DR-13) |
| DW-1065 | medium | Open | Story 18.21 | *Summary withheld pending a disclosure decision.* |
| DW-1066 | low | Open | Story 18.21 | no forged-opening test runs under a test setup whose trapdoor is known, one per verifier equation |
| DW-1067 | low | Open |  | the gnark circuits are not extracted to a proof assistant (Lean) |
| DW-1068 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1069 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1070 | medium | Resolved | Story 19.21 | no written procedure for a change in Monero or P2Pool: who watches, the lead time, and the activation path |
| DW-1071 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1072 | medium | Resolved | `data_dir_lock.rs`, 2026-12-24 | Nothing locked a node's data directory: a second node, or the offline repair command beside a running node, could open the same chain state. |
| DW-1073 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1074 | medium | Open | Story 22.12, D-836, Story 22.13 | *Summary withheld pending a disclosure decision.* |
| DW-1075 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1076 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1100 | medium | Open | Story 17.13, Story 17.19 | *Summary withheld pending a disclosure decision.* |
| DW-1101 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1102 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1103 | low | Open |  | ftl_seconds derives the future-time limit by subtracting the clock from ftl(). |
| DW-1104 | low | Open |  | The CI job runs cargo test without --locked. |
| DW-1105 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1106 | low | Open |  | No driver-level test that a zero or oversized declaration is refused through h.build_template; the measurement covers 19.5 days (API cap), not 30. |
| DW-1107 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1108 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1109 | low | Open |  | Tests rely on --test-threads=1 by convention only; probe coinbase seeds may collide for very large seed ranges. |
| DW-1110 | low | Open |  | No test runs the shrinker's delta-debugging loop; the teeth test reports with a shrink budget of 0. |
| DW-1077 | low | Resolved | Story 17.1 | a wallet test that shares one temp directory between parallel test threads |
| DW-1078 | low | Resolved | Story 17.1 | the node job's second test command ran multi-threaded, and the Story 16.30 drop counters are process-wide |
| DW-1079 | medium | Resolved | Story 17.1 | the fuzz seeds went stale when the genesis moved, and `fuzz-replay` was not re-run by a change under node/ or genesis/ |
| DW-1080 | medium | Resolved | Story 17.1 | the node tree had a new RustSec vulnerability (libz-sys heap buffer overflow); the advisory list moves under a frozen lockfile |
| DW-1081 | medium | Resolved | Story 17.1 | the `assurance` job's verifier mutation suite failed its baseline run (`heiko_14_10` and `speed`) on a loaded machine; suite 3 never ran |
| DW-1111 | low | Open |  | inert() leaves bidi overrides, zero-width characters and U+2028/9 alone, has no length cap, and is not injective (a literal backslash-x1b from a node reads like an escaped ESC). |
| DW-1112 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1113 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1114 | medium | Resolved | Story 21.21 | No CLI-level test asserts that scan, send and sweep print the receive depth (messages_at); reverting a call site to messages() would pass. |
| DW-1115 | low | Resolved |  | A payment whose note another payment spent (spent_by other) is told "stays in the outbox until the node's word is deep enough to archive it"; the archive path for this case is not shown by this diff. |
| DW-1116 | medium | Resolved | Story 21.18 | The wallet cannot refuse a tip too high for the clock: it has no genesis time and no minimum block spacing to read (DR-6) |
| DW-1117 | medium | Resolved |  | The wallet's nullifier lookup for recovered notes (DW-865) needs a node route serving each block's nullifiers, or breaks Story 16.9's rule |
| DW-1118 | medium | Resolved |  | The wallet cannot release a never-mined payment by the root window: `ROOT_WINDOW_LEN` lives only in the node, and the wallet has no root-to-height record |
| DW-1119 | medium | Resolved |  | The two-input (822 B) build's zero-value change to the throwaway key has no test of its own. |
| DW-1120 | low | Open |  | The `list` rescan hint for dust now worth a fee is not asserted at CLI level. |
| DW-1121 | low | Resolved |  | Dust that is spent from another device, or pooled by two-input payments, has no path to be marked spent without a rescan. |
| DW-1122 | medium | Resolved |  | No wire-speaking script exercises the sync gate (DW-603/604/606): `agc_hostile_peer` cannot make the target's OWN outbound poll treat it as a heavier peer and then drip blocks the target does not already hold. |
| DW-1123 | medium | Resolved | Story 19.19 | No script exercises DR-8 (a fresh RandomX key a block, junk headers naming old keys): building one needs a merge-mined block whose key is deliberately wrong, which the real mining pipeline never produces. |
| DW-1124 | low | Resolved | Story 19.19 | No script exercises DR-14 (a 32 MiB reservation from a five-byte coinbase-extra length): building one needs a malformed Monero coinbase the real encoders refuse to produce. |
| DW-1125 | medium | Resolved |  | `agc_hostile_peer` reads the session pool from the library default, hard-codes `status: open` in its reports, and accepts a non-loopback target (Vikram's read of Story 18.10) |
| DW-1126 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1127 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1128 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1129 | low | Open |  | the sync gate's pace floor counts header and body units together, so a peer that really verifies a long run of headers and then drips bodies has that credit as slack until the ceiling |
| DW-1130 | medium | Resolved |  | the stream idle limit restarts on every item, so a requester that takes one item every ~59 s keeps its stream and both places for count x 59 s; four source buckets pin all 16 places |
| DW-1133 | medium | Resolved | Story 20.3 | the pool cap does not count a peer whose best address is a DNS name or onion, so a provider that publishes its peers as `/dns4/` records fills the pool uncapped |
| DW-1082 | low | Resolved | Story 17.1 | the `audit-trees` gate refused FOUR unlisted lockfiles: `bench/difficulty_lab` (Story 17.9), `bench/owed_age_pinning`, `fuzz` and `fuzz/fuzz` (Story 16.13) |
| DW-1083 | medium | Resolved | Story 17.1 | the `prover` job's ignored fixture writers rewrote the committed `story_14_9` and `story_16_37` fixtures, so a green full run left the tree dirty |
| DW-1084 | low | Resolved | Story 17.1 | the verifier mutation suite's timing-test skip matched only the one-input test, so the two-input timing test killed two equivalent mutants and failed Suite 2 |
| DW-1085 | low | Resolved | Story 17.1 | Suite 3's scratch copy excluded `testnet/results`, which a node test reads, so every node-side mutant would have been an ERROR; and no TRIGGERS row kept `constants_coupling_mutants.py` off the 5.3 h node job |
| DW-1086 | medium | Resolved | Story 17.1 | Story 18.4's wallet gate (a Superseded verdict needs the wallet's own scan of the block) broke `two_wallets_one_live_node_a_pays_b_and_the_city_counter_moves_by_exactly_owed`, which only the `prover` job runs |
| DW-1131 | low | Open |  | the steady pool's exemption list (`pool_group_exempt_cidrs`) is a second config key, not the connection manager's `listener_per_ip_exempt_cidrs` |
| DW-1132 | low | Open |  | pool_group_exempt_cidrs is re-parsed on every fetch and a bad entry warns every tick; parse once at construction. |
| DW-1134 | medium | Resolved |  | The window rebuilt by repin_tip_seed assigns each block the latest introduced seed at or below it, so after a restart or rewind it can differ from the live window when an older seen key was reused. |
| DW-1135 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1087 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1088 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1089 | low | Open |  | agc_pay example test confirm_a_note_spent_by_another_payment_is_a_conflict fails and was not bisected. |
| DW-1090 | low | Open |  | A squatted C can hold many live rows (one per city key), and AwardStore::cities_of scans and loads all of them on every sync, release and touched-city call. |
| DW-1091 | low | Open |  | A stage item's city is resolved against pre-block state, but a sync and a release resolve at execution, so one block holding a squat and both items can charge a release's quota to the squat's city. |
| DW-1092 | low | Open |  | The 17.8 and 16.5 differentials put the squat at a HIGHER city id than the genuine award, so `resolve`'s `prefer` is dead weight to every heavy test (Jean F1). |
| DW-1093 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1094 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1095 | high | Resolved | Story 18.13 | Item 2 of the intent is unmet as worded: at LocalNet's constant difficulty a split past the cap never makes the losing nodes report stuck, so the documented --repair-agc-state refuses (NOT STUCK); |
| DW-1136 | low | Resolved | Story 20.20 | no decoder fuzz target yet for the peer-reachable DHT envelope, the Join, Discovery and DiscoveryResponse bodies, the DomainMessage envelope and the liveness PingPong (Story 18.16 T3) |
| DW-1137 | low | Open |  | Tari's premine schedule generator, with floats, is still compiled in `blocks/pre_mine/mod.rs`, inside a consensus directory, with no non-test caller. |
| DW-1138 | low | Open |  | 25 `mechanisms.md` section 2 symbols have no row in the Story 16.5 pin table, so a one-unit change to them is red only where another test happens to pin it. |
| DW-1139 | low | Open |  | the register's completeness scan covers nine source files, not every `pub const` of the consensus directories (about 270). |
| DW-1140 | low | Open |  | the consensus lint follows names within one file, so an unordered iteration reached through a returned map or another file's field is not seen. |
| DW-1141 | low | Open |  | the register's arguments A07, A10, A11 and A13 each lack a premise Heiko's read found (a Monero parameter, the leaves per payment, the real header size). |
| DW-1142 | low | Resolved |  | while free ids hold the sync streams, a stranger is refused for the node-wide serving budget and chosen peers have no share of it. |
| DW-1143 | low | Open |  | a liveness Guard test fails on main: harness integer literals without an allowlist reason. |
| DW-1144 | low | Resolved | Story 20.22a | the ten-node stream-pin leg cannot tell the idle limit from the serving bucket's refill. |
| DW-1151 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1152 | low | Open |  | The node's prune cap and lazy pruning are not modelled, so the fold may accept a re-registration slightly earlier than the node (never refuses a chain the node accepted). |
| DW-1153 | low | Open |  | The fold accepts a re-registration from the first epoch past the expiry, while the node drops the row lazily (only when a block credits the city, under a prune cap), so the fold is more permissive |
| DW-1154 | low | Open |  | A snapshot-anchored run whose block directory holds no block at or above the anchor's next height exits 12, so a tip-level snapshot cannot be re-verified without new blocks. |
| DW-1155 | low | Open |  | The failed-snapshot-write path of agc_supply_audit (unwritable --write-snapshot target: exit 12, empty stdout, no leftover temp file) and the same-file guard under a symlink or alternate spelling have |
| DW-1156 | low | Partly open |  | fold_block_dir refuses a re-audit at a snapshot's own tip (no block file for next_height) instead of reporting unchanged figures; a hand-built snapshot under a matching hash is not range-checked |
| DW-1145 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1146 | low | Open |  | toolchain/ledger_triage.py owner_story() reads only a leading number, so it disagrees with the gate on 'Story 17.1' or lists, and it reports only medium/high where the gate checks every severity. |
| DW-1147 | low | Open |  | Gate parsing hardening: first-status vs last-owner, no word boundary before the ownership verbs, duplicate DW ids judged once, zero parsed headings passes vacuously. |
| DW-1148 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1149 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1150 | low | Open |  | header.version is checked as range membership plus a table entry, not as equality to one scheduled version; harmless while each range is 0..=0. |
| DW-1157 | low | Open |  | The supply check's coinbase and pool-total comparison needs a held fold, which a restart, a rewind or a stop drops, so a node that did not run from height 1 checks only the reward, the city counters and the Foundation's notes. |
| DW-1158 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1159 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1160 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1161 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1162 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1163 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1164 | low | Open |  | No mempool-admission test moves verifier_fault_count by exactly one per rejected submission after the counter moved into map_verify_error. |
| DW-1165 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1166 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1167 | low | Open |  | Ten-node results cited for AGC-08, 09, 13 ran on trees with uncommitted files; the matrix cell does not say so. |
| DW-1168 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1169 | low | Open |  | `ran_on` is free text the gate never resolves, and scored cells on a dirty-tree run carry no field saying so. |
| DW-1170 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1171 | low | Open |  | `load_matrix` accepts rows outside AGC-01..AGC-33 and `ran_on` / optional keys of any type. |
| DW-1172 | low | Resolved |  | `plonk-verifier/tests/old_stack_guard.rs` fails on `toolchain/ledger_triage.py` naming `barretenberg`, added by Story 17.3 without an ALLOWED entry. |
| DW-1173 | low | Open |  | A speed run above the load limit or on a machine with no record is a green `ok` that only prints, so the test proves nothing on a busy or unrecorded machine and says so only in captured output. |
| DW-1096 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1200 | low | Open |  | A compact-block rebuild of a version-1 block hard-codes an empty seventh list and is not refused by name. |
| DW-1201 | low | Open |  | localnet() ignores an invalid AGC_LOCALNET_LIST7_HEIGHT; only check_start_network refuses it. |
| DW-1202 | low | Open |  | A LocalNet database written under one AGC_LOCALNET_LIST7_HEIGHT can be restarted under another height, or none, with no sentinel refusing it. |
| DW-1203 | low | Open |  | The feature marker string is defined in lists.rs, testnet/scripts/lib.sh and ci.yml with no test tying the three together. |
| DW-1204 | low | Open |  | The codec's "tail must be empty" rule is written on ListId::TestSeventh, not on "the last slot of the set", so a later set with the seventh list retired or not last would refuse valid blocks. |
| DW-1205 | low | Open |  | node/base_layer/core/tests/known_attacks.rs:418 builds AgcBlockBody without the test_seventh field, so `cargo test --features test-list7` (without --lib) does not compile. |
| DW-1206 | low | Open |  | The public body_root_from_ids folds an EMPTY seventh root at version 1, so a caller that holds a non-empty seventh list gets a wrong root; and AgcBlockBody::encoded_len(0) ignores seventh-list items. |
| DW-1207 | low | Open |  | The coinbase-shape short-tag test now accepts PaymentCountMismatch or ListCountMismatch, so it no longer pins which refusal fires. |
| DW-1208 | low | Open |  | genesis/build.sh checks only that genesis/LAUNCHES is non-empty; the per-network checks live in the cargo tests it runs. |
| DW-1209 | medium | Resolved |  | Two reds seen while building, not caused by this story: agc_node consensus_register (missing row for TEST_LIST7_HEIGHT_ENV, Story 17.21 fallout) and the wallet test |
| DW-1210 | low | Open |  | Nothing enforces genesis/LAUNCHES's "never edit or delete a line" (a rewritten history with the same last nonce passes), and the N5/N6 test's fixed nonces [1, 2] skip its |
| DW-1211 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1212 | low | Open |  | genesis/build.sh's drift run omits story_16_38_the_wallets_compiled_in_first_leaves_are_the_nodes_derivations (it lives in agc_node), and the wallet's compiled-in first leaves are hex literals in constants/src/lib.rs: a nonce bump with t... |
| DW-1213 | low | Resolved |  | A wallet store opened by a build of another launch keeps the old first leaf (it is seeded only when the tree is created at height 0). |
| DW-1214 | low | Open |  | No test pins that mempool or lane admission does not pre-check a cancel against the cap headroom. |
| DW-1215 | low | Open |  | The R-14 blame path of a cancel (refused by available, not the cap) has no state-level test. |
| DW-1216 | low | Resolved | Story 17.13 | The fuzzer's `World::cancel` charges the fee BEFORE it cancels (the node cancels first), and its only I4 detector looks for the cap's error text, which an uncapped fee never produces, so `dr4_a_rightful_holder_can_always_cancel` is green... |
| DW-1217 | low | Open |  | A comment in the node's tests says a cancellation's fee still counts against the cap. |
| DW-1218 | low | Open |  | `mechanisms.md` §5 says a re-registered `C` holds the city's own cap "until its expiry or a cancel", but a cancel never refunds the cap. |
| DW-1219 | low | Open |  | `plain_cap_attack.rs` prose says a fee cannot be slipped out past the cap, and its `per_award` bound omits the cancel item. |
| DW-1220 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1221 | low | Resolved |  | `mechanisms.md` §5 item 11 still says a voided award is freed "at the latest by its own expiry", which is wrong: an expired, unpruned award keeps its remainder encumbered until it is pruned (DR-21), and a large voided set can take about ... |
| DW-1222 | low | Open |  | Voided awards are pruned first ACROSS cities, so one re-keyed city's voided surplus takes the whole 256-a-block budget for up to about 1,000 blocks and delays other cities' expired prunes and `drop_tombstones`. |
| DW-1223 | low | Open |  | Nothing in production checks that the live index (0x02) and the revision index (0x07) agree, so a database that predates Story 17.13 opens silently and prunes differently from a fresh node. |
| DW-1224 | low | Resolved |  | Stale text: `docs/design.md` L366 and the `awards.rs` header comment (L24-27) still describe the front-only prune ("oldest expiry first, two prefix seeks, two indexes"). |
| DW-1225 | low | Open |  | The Foundation payment expiry rule is written twice (inline in `check_payments` and in the template) and the model has no copy of it. |
| DW-1226 | low | Open |  | The seal fuzz check is one-sided and the live differential skips seals, so the node and the model agree on seals only because both call one function. |
| DW-1227 | low | Open |  | Spec 17.19 (P4 and the lane bullet) says later queued Foundation payments 'stay queued' when one is evicted; `revalidate_foundation` drops every payment behind the first refused one. |
| DW-1228 | low | Open |  | No test shows the lane (`submit_foundation`) refusing `ExpiryTooFar` by name, and none covers a reorg to a lower height that leaves a queued payment past the window. |
| DW-1229 | low | Resolved |  | `docs/security/incentives.md` d6 still said 'about 360 days at 120 s' for the 12-epoch seal lead (259,200 blocks), a 120 s figure at the ruled 60 s block. |
| DW-1230 | high | Resolved | Story 17.15, D-833 | Story 17.15's two ruled requirements contradict each other: at the ruled 300 s future-time limit the DR-9 threshold (10 % limit-stamped blocks, mean within 2 % of 60 s) still fails, at 62.04 s (3.4 % slow). |
| DW-1174 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1175 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1176 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1177 | low | Open |  | The live-node half of `story_18_19_the_halves_combine_and_the_node_accepts_the_batch` runs only with both LocalNet signer features, and no CI or local-CI job builds `agc_node`'s tests that way. |
| DW-1178 | low | Open |  | No tool can check before signing that a re-key's new key was never used by an earlier or replaced re-key, or by a term decision's addition; only the node judges it, at submit. |
| DW-1179 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1180 | low | Open |  | No test reaches the sealed store's check that the decrypted public half is the seed's, the only thing that ties one store to one key. |
| DW-1181 | low | Open |  | The signing tools leave core dumps, tracing and swap to the operator, and the re-key signing steps do not tell the operator to turn them off. |
| DW-1182 | low | Open |  | A sealed store records neither its network nor its role, so the clear-seed rule on MainNet and TestNet depends on what `key-seal --network` is told. |
| DW-1231 | low | Resolved | Story 17.16 | `circuits/plonk/REGISTRY.md` section 5's known-answer table still shows the pre-Story-17.16 genesis values (`G0`, `L`, genesis `note_root`, `G`, all three networks). |
| DW-1232 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1233 | low | Open |  | The re-key reserve has no bound stated in `mechanisms.md`: while batches wait, other Mechanism 3 items and Foundation payments get what the reserved run leaves. |
| DW-1234 | low | Open |  | A refused term run is dropped whole, and no item is blamed: one stale item beside a valid re-key batch can cost the batch a block. |
| DW-1235 | low | Open |  | A Story 16.5 byte-budget test still builds two Foundation payments in one block, a shape no longer legal. |
| DW-1183 | low | Open |  | The span list of `agc_genesis_lines` is pinned to no ruling, and nothing tests that no rule reads `agc_genesis_timestamp`. |
| DW-1184 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1185 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1186 | low | Open |  | At the genesis, Story 17.25's `stale` fix silences the alert for good on a node whose clock is behind the genesis stamp. |
| DW-1187 | low | Open |  | A skipped anchor check is a passing verdict, and nothing says which networks must carry an anchor. |
| DW-1188 | low | Open |  | Look-alike and invisible characters in a not-before text make the anchor check skip instead of fail. |
| DW-1189 | low | Open |  | `bench/difficulty_lab/Cargo.lock` on `main` is stale: a `cargo test` without `--locked` adds `"cidr"` to it. |
| DW-1236 | low | Open |  | `PowData` takes up to 65,535 B, but the largest header a valid block can carry is 46,544 B (the proof-of-work check's own parts), and Story 17.17 measured only the coinbase prefix. |
| DW-1237 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1238 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1239 | low | Open |  | The template still refuses a declared header above 45,076 B, and a real header more than 1,024 B over the declared one at any block size, although a valid header can be 46,544 B and only the ceiling now reads it. |
| DW-1240 | medium | Resolved | Story 17.18 | The wider push limit let the host's gate pass a block over the fee-weight cap, which was staged to disk and fsynced, refused without being listed, and staged again on every resend. |
| DW-1241 | medium | Resolved |  | A node store, digest fold file or supply anchor written before Story 17.18 holds whole block lengths as weights and is read as fee weights without a refusal (DW-1237). |
| DW-1242 | low | Resolved |  | The template refuses a declared header above 45,076 B although a valid header can be 46,544 B (DW-1239). |
| DW-1243 | low | Resolved |  | The template refuses a real header more than 1,024 B over the declared one even far below the absolute ceiling, where the header no longer affects the block (DW-1239). |
| DW-1244 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1245 | low | Open |  | No test shows that build_template caps its selection by template_fee_weight_cap near the absolute ceiling. |
| DW-1246 | low | Open |  | No test shown here drives the template's degraded coinbase-only fallback under a large declared header. |
| DW-1247 | low | Open |  | The DR-9 bar is ruled and met at a 10 % share only: at 240 s the lab reads 61.28 s at 15 % and 61.34 s at 20 %, above the 61.2 s line, and the worst share and a long run are not measured. |
| DW-1248 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1300 | low | Resolved |  | Three wallet tests fail with StoreError::InUse when their file runs its tests in parallel on server, and pass alone. |
| DW-1249 | medium | Resolved |  | After a restart or a rewind the node can lose the pin of the honest RandomX seed: `PIN_LOOKBACK` is 4,096 and the seed may now be 8,256 blocks old. |
| DW-1250 | low | Open |  | Story 17.15's seed-lifetime walk is weaker than its name: it never restarts, rewinds or applies a block after age 0. |
| DW-1251 | low | Open |  | `docs/security/launch-security.md` still gives the future-time limit as 540 s in LS-1, and its clearances name a change of that limit as a reason to re-open them. |
| DW-1252 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1253 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1254 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1255 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1256 | low | Open |  | The register's effective_from_height row says there is one constants entry per network, and MainNet has four. |
| DW-1257 | low | Open |  | No open ledger entry tracks the activation side of the genesis binding: builds that differ only in a later height-activated constants entry share G, and the coverage test refuses a later entry that moves a `consensus` field. |
| DW-1301 | low | Resolved |  | TestEveryDrawOfTheProveStepIsGuardedOneFailureAtATime can fail by chance: it needs three quarters of its runs to fire, from one counting run's read count. |
| DW-1302 | medium | Resolved |  | The test-list7 template-cap test of Story 17.21 is red: 69 payments where it expects 68. |
| DW-1303 | medium | Resolved |  | The fuzz structure test fails on the test-only WireItem TestSeventhItem. |
| DW-1304 | low | Resolved |  | On server the node job parts that need libudev have not run: cargo check --tests of the ledger crates, and the workspace library tests outside tari_core and agc_node. |
| DW-1305 | medium | Accepted | D-857, Story 19.3 | Stamp-lying minorities break D-833's 2 % bar at the ruled 240 s limit: one that stamps the limit only after long gaps at a 10 % share (61.40 to 61.43 s); an alternating and a random one from 20 %. |
| DW-1306 | low | Open |  | The difficulty laboratory appends blocks the node would refuse at that instant (median + 1 past the future limit), and DR-2's "blocks to catch up" totals depend on it. |
| DW-1307 | low | Resolved |  | A change to the node's calc_median_timestamp does not select the difficulty-lab CI job, though the laboratory now compiles that source text. |
| DW-1308 | low | Open |  | At 1 kH/s an honest launch takes 600 s a block: below 10 kH/s the 600,000 difficulty floor binds, against Story 19.1's threshold of 2 x the target. |
| DW-1309 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1310 | low | Open |  | Four of the node's sync timers are not exported, so agc_hostile_peer reads them from the node's source text. |
| DW-1311 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1312 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1258 | low | Open |  | Three `mechanisms.*` genesis lines are rounded, so a small change of their values does not move G. |
| DW-1259 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1260 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1313 | medium | Resolved |  | The AGC-block-types-reachable guard is red on `main`: Story 20.8's `examples/hostile_peer/serve.rs` names AGC block types and the guard has no entry for it. |
| DW-1314 | medium | Resolved |  | By reading the code, RandomX key churn on a competing branch at or below the node's tip can get headers refused "retry later" and so delay a reorg. |
| DW-1315 | medium | Resolved |  | A chain cycling through more RandomX keys than the node's 5 VM slots may rebuild at nearly every block without using fresh keys, which a bound on never-seen keys would not stop. |
| DW-1261 | low | Open |  | `status` never settles the unanswered-offer marker, even when the node's claim names this payment (pending, or in a shallow block, even beside a "Paid:" line). |
| DW-1262 | low | Resolved |  | The shallow "Paid:" line says "until it is 1440 blocks deep deep". |
| DW-1263 | low | Open |  | `send`, `sweep` and `submit` say the node holds a pending payment without the warning that it also saw a different payment of the same coin (`conflict_seen`). |
| DW-1316 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1317 | low | Open |  | By reading the code, the recovery dialer's outbound floor can be met mostly by connections the DHT pool does not take, from one address range. |
| DW-1318 | low | Open |  | By reading the code, a node cannot pick for its outbound pool a peer that connected in first, for as long as that connection lasts. |
| DW-1319 | low | Open |  | An inbound connection still clears that peer's dial backoff, so connecting in can make a peer whose dials keep failing a candidate again once it leaves. |
| DW-1320 | low | Open |  | The offline status counts inbound connections, and its DHT handler sleeps 15 s inside the actor and then asks for the whole-pool refresh. |
| DW-1321 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1264 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1265 | low | Open |  | A node that refuses a payment at submit still stops it through that node, whatever `--despite-node-claim` says, and the refusal reads "The network did not accept this payment" and not as that node's |
| DW-1266 | low | Open |  | A node that serves invented removals can infer a user's city from the stops that follow, and can narrow the cities on which a user's repeated sweeps end. |
| DW-1267 | low | Open |  | A `send` or `sweep` that stops after its scan for any reason other than the sweep's city check does not print what the scan found or rolled back, although the scan has already changed the wallet file. |
| DW-1322 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1323 | low | Open |  | The gRPC consensus-constants conversion fills the field future_time_limit with ftl(), an absolute time (now plus the limit), not the limit in seconds. |
| DW-1324 | medium | Resolved |  | Correction to DW-1322: its review note (ii) is false; no second clock window exists between a reorg's pre-check and its apply. |
| DW-1268 | medium | Resolved | Story 21.23 | `--second-node` is compared with `--node` as text, so `localhost:P` and `127.0.0.1:P` (now always one connection target), or an address with and without a user part, are accepted as two nodes. |
| DW-1269 | low | Open |  | The deadline bounds each call and nothing bounds a whole command, so a node that answers every call just inside the deadline can stretch a scan or a paged read for a very long time. |
| DW-1270 | medium | Resolved |  | A wallet restored from its seed can give its 512 note paths to notes that are in fact spent, and then cannot spend its notes that have no path. |
| DW-1271 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1272 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1273 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1274 | low | Open |  | The words for notes held without a path, and nearby messages, are incomplete in several cases. |
| DW-1275 | low | Open |  | The second scan's copy is removed after its own lock has been released, so a wallet sharing the same file stem could make a new copy in that gap and have it removed. |
| DW-1276 | low | Open |  | The stated size and write figures are stronger than the code supports for spent notes and for saves outside the scan's pacing. |
| DW-1277 | low | Open |  | The rewritten negative control of the dust test computes its own figure and does not call write_per_block, so it would still pass if that measure always returned zero. |
| DW-1278 | low | Open |  | After an older build saves a newer wallet file and the newer build opens it again, notes that had no path are counted and offered, and a payment of one fails until a rescan. |
| DW-1279 | low | Open |  | Some wording about the bound is unclear or inexact. |
| DW-1280 | low | Open |  | The scanner still searches lists once for each note found in a block, so its cost is quadratic in the notes of one block. |
| DW-1325 | low | Open |  | Whether a payment is always built with two inputs (padding), to hide that no single note covered it, is undecided and is the founder's. |
| DW-1326 | low | Open |  | `docs/wallet/wallet-ux.md` (sections 6 and 9.1) and `docs/mechanisms.md` section 8 still cite `circuits/payment/README.md`, removed by Story 14.8. |
| DW-1327 | low | Open |  | Finding L3 of the AGC-17 report says the last 1,440 coinbases of an epoch can never be spent at age 0; the code gives M + 1, which is 1,441 on MainNet. |
| DW-1281 | low | Open |  | A note that a rescan or a reorganisation removed together with its recorded spend stays last in line for a path for ever, even if the chain it is found on again never spends it. |
| DW-1282 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1283 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1284 | low | Open |  | A legacy `superseded` mark is normally not watched by a CLI scan, so the stated change to a mark at a height does not happen there. |
| DW-1285 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1286 | low | Open |  | No test shows that a kept note whose spend a rollback undoes competes for a path by its amount again, with more than 512 notes. |
| DW-1287 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1288 | low | Open |  | No test asserts that `agc-wallet list` prints the unread-spends warning for a wallet file from before this story. |
| DW-1289 | low | Open |  | No test asserts that `agc-wallet restore` prints what a restore brings back and what it does not (acceptance criterion 4). |
| DW-1290 | low | Open |  | Three more spend paths have no test: a rollback after the journal no longer holds the spend's block, the refusal of a saved `Undo.spent` path of the wrong length, and a `superseded` mark that a scan |
| DW-1291 | low | Open |  | Some edited test code was never run: the tests in `examples/agc_chain/confirm.rs` (an example target that `--lib` and a plain `cargo test` do not run), the edited ignored real-proof test in |
| DW-1292 | low | Resolved |  | For the room: the wallet's answer limit went from 4 MiB to 6 MiB (call deadline 82 s to 91 s) although the story's stop rule names `a constant's value`. |
| DW-1293 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1294 | low | Open |  | `status` accepts a `superseded` mark from an older file as the wallet's own record of a spend, although only a node's word made it. |
| DW-1295 | low | Open |  | A sweep waiting in the outbox of a restored wallet cannot be archived until the award code is given again, and the held line does not say so. |
| DW-1296 | low | Open |  | Three comments of the test tools still describe `confirm` and the wallet's scan as they were before this story. |
| DW-1328 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1329 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1330 | low | Open |  | An existing peer database keeps the seen marks that inbound handshakes wrote from claims before Story 20.2. |
| DW-1331 | low | Open |  | The on-connect peer sync remembers only the peers whose sync failed: a successful one skips the line that remembers it, so the same peer is synced again on its next connection. |
| DW-1332 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1333 | low | Open |  | A known peer that connects in no longer has its addresses' failure reason and attempt count cleared, so one whose dials failed stays excluded by selections that skip failed addresses. |
| DW-1334 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1335 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1336 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1337 | low | Open |  | The verifier does not tie `transaction_count` to the coinbase merkle branch's length: any branch of 0 to 31 nodes verifies with any count when the declared root is the one that branch computes. |
| DW-1338 | low | Open |  | No test found offers one Monero proof of work again on another network, the third part of a "no test" row in section 5 of the AGC-07 report. |
| DW-1339 | low | Open |  | Two loose ends of Story 19.6's coinbase tests: a test helper still truncates the transaction count, and no test walks a coinbase branch deeper than 5 levels. |
| DW-1340 | medium | Resolved |  | No real P2Pool coinbase has gone through from_header; the fourth acceptance criterion is not met as written (DW-1336). |
| DW-1341 | low | Resolved |  | The verifier has no length rule for the coinbase merkle branch (DW-1337). |
| DW-1342 | low | Resolved |  | No test found replays one Monero proof of work on another network (DW-1338). |
| DW-1343 | low | Open |  | The peer table never offers a peer that lists DNS names only: the candidate queries match the address text against /ip4, /ip6, /onion and /memory. |
| DW-1344 | low | Open |  | A peer that lists an IP address and an onion address counts in the onion group until it connects, so such peers enter a pool two at a time. |
| DW-1345 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1346 | low | Open |  | By reading the code, behind a proxy one machine can hold the cap twice: once by IP address and once by names the proxy resolves. |
| DW-1347 | low | Open |  | No test covers the resolved address through HiddenServiceTransport, the path a default tcp_tor node dials /dns4 and /ip4 on. |
| DW-1348 | low | Open |  | A pool pick released for landing in a full group gets no wait before it can be picked again; only the one-per-peer, 500-entry name memory holds it back. |
| DW-1349 | low | Open |  | With the onion cap, a peer table made mostly of onion peers can use up the bounded fetch rounds of one pool fill, leaving it short although IP candidates exist. |
| DW-1350 | high | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1351 | medium | Resolved |  | AGC-17 L3: a note appended late in an epoch cannot be swept at age 0, and whoever times a release or a Foundation payment can force that. |
| DW-1352 | medium | Resolved |  | AGC-17 L5: the change output is labelled, so an observer knows which later spend is the payer carrying on. |
| DW-1353 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1354 | high | Resolved |  | AGC-17 L11: a node could test whether a wallet owns a key by changing one served public note. |
| DW-1355 | high | Resolved |  | AGC-17 L12: the height a scan resumes from names the wallet from one session to the next and to both of its nodes. |
| DW-1356 | medium | Resolved |  | AGC-17 L13: `send` and `city show --node` asked the node about the one city the wallet held. |
| DW-1357 | medium | Resolved |  | AGC-17 L14: `status` hands every outbox payment to the node in one run, and to the second node, a pending one included. |
| DW-1358 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1359 | medium | Resolved | Story 22.14 | AGC-17 L16: the spending history lies beside the encrypted wallet in clear. |
| DW-1360 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1361 | high | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1362 | high | Resolved |  | AGC-17 L19: any peer can ask a node whether a payment is in its pool. |
| DW-1363 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1364 | medium | Open | Story 22.12, D-836, Story 22.19 | *Summary withheld pending a disclosure decision.* |
| DW-1365 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1366 | low | Open |  | AGC-17 L23: smaller relay marks: info-level session lines in the network log, no rebroadcast, and by inference a stable set of peers served first. |
| DW-1367 | low | Open |  | Rule 3's dated note in docs/wallet/wallet-ux.md still says the wallet asks about one city until Story 21.5 lands, and Story 21.5 has landed. |
| DW-1368 | low | Open |  | A change to node/applications/agc_node/examples/agc_pay.rs alone selects no CI job that runs the wallet's queries guard, which reads that file. |
| DW-1369 | medium | Resolved |  | The Story 22.6 note in docs/wallet/wallet-ux.md rule 3 and the comment in settle_two say the second node gets a payment's bytes only when the first node says it is decided or pending, but settle_two calls |
| DW-1297 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1298 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1299 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1500 | low | Open |  | No test shows that a `send` or `sweep` which stops after its scan says which record that scan undid, or that a failed block save removes that block's payment records. |
| DW-1501 | low | Open |  | An agc-wallet from before this story that opens a newer wallet file drops the sent record at its first save, and no scan can make it again. |
| DW-1502 | low | Resolved |  | No test shows that a `send` or `sweep` whose record cannot be saved writes and offers nothing. |
| DW-1503 | medium | Resolved |  | The story 21.10 releases a refused note once the wallet's tip passes the anchor height plus the window, but the node counts the window from the last height at which the anchor root was current, which |
| DW-1504 | low | Open |  | The soundness-break playbook's C4 bullet says the root window's length is not a genesis-manifest input, which has been false since Story 17.24. |
| DW-1505 | low | Open |  | The header comment of the node's roots.rs still tells the window's history in Story 2.5's words ("100 is the number this story ships with") above the re-export, and cites design.md section 2.5 for the |
| DW-1506 | low | Open |  | toolchain/test_plan.py maps a change under constants/ to ci:genesis and tari_core only, so its plan leaves out the agc_node and wallet suites, which both read that crate. |
| DW-1507 | low | Open |  | The constants job in the GitHub workflow is still named "mainnet 21,600", while its test asserts 43,200 blocks an epoch. |
| DW-1508 | high | Resolved | D-919 | The wallet let a payment go as soon as the root window had passed, so a short reorganisation could still mine it after its coin had paid again. It now waits 60 blocks more. |
| DW-1509 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1510 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1511 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1512 | low | Open |  | The hold sentences for a refused payment with no usable anchor say its bytes can still be mined even where the scan records its coin as spent by another payment, which the abandon warning contradicts. |
| DW-1513 | low | Open |  | submit words the hold of a refused file without opening the wallet file, so it can say send is stopped for a payment the wallet already records as mined in a checked block. |
| DW-1514 | low | Open |  | A rescan from at or below a payment build block orphans its anchor and ends its release by the window without saying so first, while other wallet sentences recommend a rescan. |
| DW-1515 | low | Open |  | The one-time stop for a set-aside payment found mined is lost when scan or rescan is first to find it, or when the process ends after the record is saved and ahead of the message. |
| DW-1516 | low | Open |  | restore reports the payments beside the wallet from outbox/ and archive/ only, so it can say nothing was found while a file in outbox/refused/ holds a coin and stops send. |
| DW-1517 | low | Open |  | No test asserts these: the status hold line, the still-held line after an accepted submit, the not-safe warning for a let-go file, the failed-scan ending that built nothing, the report of a release |
| DW-1518 | low | Open |  | Two failed-write tests return early, and so pass, where file permissions are not enforced, as under root. |
| DW-1519 | low | Open |  | Row E5 says the wallet prints "The node gave no reason." for an empty refusal reason, and no code in the wallet prints it. |
| DW-1520 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1521 | low | Open |  | Section 6.9 of docs/wallet/wallet-ux.md says status reads outbox/ only and does not report a file in refused/, but status now prints its hold line. |
| DW-1522 | low | Open |  | Some passages of docs/wallet/wallet-ux.md on refusals leave out the release at once, and one reads as if a later scan retries it after a failed move. |
| DW-1523 | low | Open |  | The sweep preview without --node does not leave out held coins, so it can show an award note that a refused sweep holds as the one to be swept. |
| DW-1370 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1371 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1372 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1373 | low | Open |  | A block taken whole (t/agcsync/1) is still credited one step on header equality alone, and a restarted round credits the same cached headers again. |
| DW-1374 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1375 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1376 | low | Open |  | The byte floor of a piece stream is checked only when a piece arrives, so a peer that goes quiet while under it ends as a Transport exit at the idle limit instead of SlowPieces. |
| DW-1377 | low | Open |  | On a split this node cannot follow, headers get no credit, so an honest peer there that hangs up with an unmet claim is boxed for the short period as having no verified work. |
| DW-1378 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1379 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1380 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1381 | low | Open |  | The proven exemption is judged when an RPC session opens: an open session keeps it after the standing expires or the peer is banned or boxed, and its holder keeps one of the range's places while it |
| DW-1382 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1383 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1384 | medium | Resolved |  | The named tari_comms test line of this story's spec shape (--no-default-features, no --features rpc) selects no test, because tari_comms compiles its rpc module only with that feature; the older |
| DW-1385 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1524 | high | Resolved |  | The true note root did not stop a node hiding a payment (AGC-16 T1). |
| DW-1525 | medium | Resolved |  | A node could roll a checked wallet back to any depth by naming other block hashes (AGC-16 T2). |
| DW-1526 | medium | Resolved | Story 21.23 | The second-node scan compares only the count and the sum of notes (AGC-16 T3). |
| DW-1527 | medium | Resolved | Story 21.21 | `list` prints a bare total with no node, height or depth, and a note one block deep can be chosen for a spend (AGC-16 T5). |
| DW-1528 | low | Open |  | The wallet file still grows with every note of one fee or more (AGC-16 T7, what Story 21.22 left). |
| DW-1529 | high | Resolved |  | An "included" claim was tied to nothing the wallet held (AGC-16 T8). |
| DW-1530 | high | Resolved |  | One false refusal freed the note and could make the user pay twice (AGC-16 T9). |
| DW-1531 | high | Resolved |  | A pruning node cannot say who spent a note below its floor and serves no evidence for it (AGC-16 T10). |
| DW-1532 | medium | Resolved |  | The offer path ignored who had spent the note (AGC-16 T11). |
| DW-1533 | medium | Resolved |  | "Paid:" was printed on claims that did not carry it (AGC-16 T12). |
| DW-1534 | medium | Resolved |  | Two ways out of the guard against a second payment (AGC-16 T13). |
| DW-1535 | medium | Resolved |  | The depth of a payment was whatever one node said (AGC-16 T14). |
| DW-1536 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1537 | medium | Resolved | Story 21.23 | A negative verdict gets no cross-check from the second node (AGC-16 T17, second half). |
| DW-1538 | medium | Resolved |  | A reply whose body never arrived hung the wallet (AGC-16 T19). |
| DW-1539 | medium | Resolved | Story 21.21 | Not every payment sentence names its source, and the wording test cannot see most of them (AGC-16 T22). |
| DW-1540 | high | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1389 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1557 | low | Open |  | The local CI runner puts no time limit on a step, so a stalled-node test that never ends would stall a local run. |
| DW-1558 | low | Open |  | DW-957 and DW-1268 are two open entries for one comparison of node addresses, with different owners. |
| DW-1559 | low | Open |  | docs/operations/private-testnet.md still says the D-106 section 5 answer is open and gates Story 2.6l, which the board shows as done. |
| DW-1560 | low | Open |  | No recorded CI job compiles the Story 16.22 test `story_16_22_the_table_refuses_a_hold_with_no_pooled_nullifier`, so the debug assertion it covers is never exercised. |
| DW-1561 | low | Open |  | The open DW-1357 still describes the `settle_two` code that Story 21.9 replaced, and DW-1537 does not point to it, although the wallet still sends the second node a payment's bytes when the first node |
| DW-1386 | low | Open |  | The extra-field parser ignores the size byte of a merge-mining tag, so an accepted extra field does not always re-encode to its own bytes |
| DW-1387 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1562 | low | Open |  | The per-award key `k1`/`K1` stays Ed25519 under D-844, so a fast quantum adversary could race an award's first sync |
| DW-1388 | low | Open |  | The node's poll starts a sync only toward a claim of MORE work, so it does not fetch the equal-work, higher chain that fork choice would take. |
| DW-1556 | low | Open |  | A change to Story 16.37's result files alone selects no local CI job, although tari_core's tests compile them in. |
| DW-1390 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1391 | low | Open |  | The solver would hang, not fail, if the operating system refused one of its threads |
| DW-1392 | low | Open |  | Fast mode's memory check reads `MemAvailable` alone, which does not see a cgroup's limit |
| DW-1393 | low | Open |  | `agc_miner` neither cancels a solve when the tip moves nor retries a refused submit, and its default thread count is not the fastest in fast mode |
| DW-1394 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1395 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1396 | low | Open |  | Fast mode and the hashrate measurement have no automated test. |
| DW-1397 | low | Open |  | --hashrate-seconds silently ignores the mining options (--grpc, --monerod, --blocks, --difficulty, the coinbase options). |
| DW-1398 | low | Open |  | The solver has no fallback to FLAG_DEFAULT and no no-JIT switch, unlike the node's RandomX factory. |
| DW-1399 | low | Open |  | Several documents still say agc_miner does no hashing, which is now true of its default path only. |
| DW-1568 | low | Resolved | Story 1.12 | RUSTSEC-2026-0620 (2026-11-29) names curve25519-dalek 4.1.3, which node/Cargo.lock and reference/phase1-math/Cargo.lock hold; cargo audit fails on it. Not caused by this story. |
| DW-1569 | low | Resolved |  | For the story 23.2: taking slh-dsa 0.2.0 brings second major versions of sha2, digest, signature and rand_core into the node lock, D-844 item 4 wants the pin recorded in toolchain/pins.env, and the |
| DW-1570 | low | Resolved | Story 23.6 | For the story 23.6: slh-dsa's zeroize feature is off by default; the signing tools should turn it on. |
| DW-1571 | medium | Resolved | Story 23.3 | D-844 item 1, epic-23-context.md and the story 23.2 "So that" line say a forger without the Ed25519 secret never makes a node run SLH-DSA, which is false for a forger who copies a published Ed25519 |
| DW-1572 | low | Resolved | Story 23.4, Story 23.5 | For the stories 23.4 and 23.5: an item with several signatures should have every Ed25519 half checked before any SLH-DSA half is computed. |
| DW-1573 | low | Resolved | Story 23.3 | For the story 23.3: the SLH-DSA parameter set, the context string and the hybrid widths need rows in the consensus register and lines in the genesis manifest once the node reads them from phase1-math. |
| DW-1574 | low | Open |  | `cargo deny check` cannot run: cargo-deny is not installed on the main machine and the repository holds no deny config under node/. The node's dependency gate is `cargo audit` plus osv-scanner. |
| DW-1575 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1576 | medium | Resolved |  | `cargo audit` on node/Cargo.lock also fails on RUSTSEC-2026-0626 (snow 0.9.6, an unauthenticated denial of service and possible public key leak in the handshake), which no ledger entry records. Not |
| DW-1577 | medium | Resolved | Story 23.3 | For the story 23.3: with hybrid signatures the item lane's revalidation (up to 512 items after each block) is about 1 s of a core without SHA instructions, not 100 ms, and the 3,000 us price must be |
| DW-1578 | low | Open |  | The night tier's worst case now exceeds its unit timeout by more: five module caps of 3 h are 15 h 10 min against `TimeoutStartSec=14h`, and the fifth module's real mutation time is not measured. |
| DW-1419 | low | Open |  | `toolchain/test_ci_local_night.py` is run by no CI job, so the night tier's module list can change with nothing failing. |
| DW-1420 | low | Open |  | Nothing checks that `SLH_DSA_VERSION` in pins.env, the node's pin and the model's pin agree, and `node/base_layer/core/Cargo.toml` and `node/Cargo.lock` are not consensus paths. |
| DW-1421 | low | Resolved | Story 23.3 | `usable_hybrid_key` refuses an all-zero SLH-DSA half, which mechanisms.md §1.5 does not state; the story that makes it an admission rule (23.3) must write it into §1.5. |
| DW-1422 | low | Open |  | `usable_hybrid_key` is mutated by no night module. |
| DW-1423 | medium | Resolved | Story 23.3 | For the story 23.3: price the lane's item check from ground junk, not random junk; SLH-DSA verify time depends on the signature's bytes. |
| DW-1424 | low | Resolved | Story 23.4 | For the stories 23.3 and 23.4: a junk Foundation payment makes the node re-verify the whole pending run, charged as one check; hybrid signatures multiply the cost of DW-539. |
| DW-1585 | low | Resolved | Story 23.3 | The 23.3 hand-over's `change the key type in one place` is not one place. |
| DW-1586 | low | Open |  | The ledger gate's ownership pattern reads a decimal measurement after a word such as "is" as a story number, so an entry that quotes a timing can fail the check with no story named. |
| DW-1587 | low | Open |  | The hybrid cost bench is an example target that no CI job compiles, so a later signature or visibility change can break the program that re-measures the lane price with every job green. |
| DW-1588 | low | Open |  | The test targets of `agc_pay` (an example) are compiled by no CI job, so a change of a type they use broke them silently, and one of them was already red before Story 23.3. |
| DW-1589 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1400 | high | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1401 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1402 | low | Open |  | A peer's refused item that is not a payment still says what this node's lane holds. |
| DW-1403 | low | Open |  | The scheduled quick tier runs relay-compact without --rc-fetch-control, so its fetch-miss count can read 0 of 0 and pass. |
| DW-1404 | high | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1405 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1406 | low | Open |  | The migration proof's laptop rows are not measured. |
| DW-1407 | low | Open |  | A `socks5` transport pointed at a Tor daemon is not refused and keeps the node's identity and clear addresses. |
| DW-1408 | low | Open |  | No CI job or script builds `agc_node --features libtor`, and three service files still say the default build needs `libtor-src`. |
| DW-1409 | low | Open |  | The inherited Windows, Linux and macOS packaging scripts of agc_node still install or start a Tor daemon around a node that is plain TCP. |
| DW-1410 | low | Open |  | The records disagree on whether Q-C29 is open or closed. |
| DW-1590 | low | Open |  | A repeated cancellation inside one block has no same-block duplicate pre-check, so it costs an SLH-DSA verify before apply refuses it. |
| DW-1591 | low | Open |  | A copy of an expired-but-unpruned award is not treated as a certain duplicate, so a junk SLH-DSA half on it costs a full verify. |
| DW-1592 | low | Open |  | Per-half distinctness differs: CityKeyTable::new and repoint compare same-half sets, while the re-key, term ADD and reserved sets use one mixed 32-byte namespace. |
| DW-1593 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1594 | low | Open |  | MAX_ITEM_WIRE_BYTES (8 KiB) also bounds stage actions (about 161 B), so relay and gRPC buffer larger junk stage actions before decoding. |
| DW-1595 | low | Open |  | The signing tool's read_city_key opens a FIFO or device path without refusing it, and HybridSecret is not zeroized on drop (interim LocalNet key file; the story 23.6 seals it). |
| DW-1596 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1597 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1411 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1412 | low | Open |  | The wallet's age-0 sweep message says every age-0 spend looks alike, which claims more than the code gives. |
| DW-1413 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1414 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1415 | low | Open |  | One party can use up the unproductive-push window of its whole address range. |
| DW-1416 | low | Open |  | No test fails if send_one stops calling the needs-sync retry. |
| DW-1417 | low | Open |  | A receiver that always answers needs-sync now gets a block up to three times. |
| DW-1418 | low | Open |  | The push admission loses the session's origin when the connection lookup times out or finds no connection. |
| DW-1579 | low | Open |  | The spec's two ten_node waivers say the wire legs of the serving hostile peer cover the push path on a live node, and they do not cover the receive side. |
| DW-1580 | low | Open |  | No test fails if a compact push answered needs payments stops being charged to its address range. |
| DW-1581 | low | Open |  | No test fails if a push the caller abandoned is refunded to its range. |
| DW-1582 | low | Open |  | No test fails if bootstrap.rs stops passing the force_sync_peers ids to the push service. |
| DW-1583 | low | Open |  | No test fails if the block relay loop makes a new per-peer send table for each block, which would remove the cap. |
| DW-1584 | low | Open |  | The tests that hold a push inside the stand-in model have no timeout, so a regression can hang them instead of failing them. |
| DW-1425 | low | Open |  | bench/difficulty_lab/Cargo.lock still holds url 2.5.8 (RUSTSEC-2026-0592, a stack overflow in Url::origin() on nested blob: URLs); the node's lock was bumped on 2026-11-28 and this excluded lock was not. |
| DW-1426 | medium | Resolved | Story 21.19 | The prover job's agc_node end-to-end test fails since Story 21.19: after the wallet scans, its store has no spend mark for the paid nullifier. |
| DW-1427 | low | Open |  | With more than sixteen dialled or forced peers, a peer evicted from the reserved set cannot draw on the dialled allowance until the next poll marks it again. |
| DW-1428 | low | Open |  | The RandomX factory decides whether to keep a VM before the build, and the pin can now move during the build. |
| DW-1429 | low | Open |  | The dialled notion has two older gaps that now also concern the allowance: a reserved slot outlives the connection, and a dialled peer is marked only by the sync poll. |
| DW-1430 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1431 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1432 | low | Open |  | DW-1250's trigger (with DW-1249) has fired and DW-1135 is now partly covered, but neither ledger entry was revisited. |
| DW-1433 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1434 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1435 | low | Open |  | Gate details Vikram filed as low for Story 20.10: stranger_turns evicts the oldest range when full, the waiter-table victim is chosen by class not by the dialled flag, and an applied side-branch block counts as moving the tip. |
| DW-1436 | low | Open |  | A peer that loses its dialled flag keeps its dialled arrival and age (the stranger-to-dialled flip is fixed, the reverse is not). |
| DW-1437 | low | Open |  | A grant pre-empted by a proven peer counts nothing in no_progress_run and re-queues with a fresh arrival. |
| DW-1438 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1439 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1440 | low | Open |  | Story 20.10's bound tests run with one dialled waiter only; the live gate-chain leg cannot show the per-range sharing or E6 on its own. |
| DW-1441 | low | Open |  | A body-phase credit taken back by Story 20.4 (a block failing its header) can lower the counter after a body phase closed, so the header lane's units (verified minus bodies_earned) may read low. |
| DW-1442 | low | Open |  | No test shows a sync that is behind its lane exactly at the ceiling instant ending as Dripping, and the dripper assertion in story_20_5 uses <= where a strict bound would also pin the pace-tick cut. |
| DW-1443 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1444 | low | Open |  | NotHeavierBox longest() reuses MAX_BAN_PERIOD (365 d); give the box its own largest period. |
| DW-1445 | low | Open |  | Load the standing file before the doors accept peers; rewrite on a time change, not only a key change. |
| DW-1446 | low | Open |  | The refused file is overwritten by the first save; keep it aside (agc_standing.dat.refused) before that. |
| DW-1447 | low | Open |  | A node with no ban policy (NullTable) drops the file's bans on its next save; never true in a driver node today. |
| DW-1448 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1449 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1450 | low | Open |  | AGC's ban ledger is applied to the anchor list on the 60 s tick only, so a peer banned after the last tick can be dialled first at the next restart; no test drives the anchors task (start) or the |
| DW-1451 | low | Open |  | A ban for a relayed-count signer that is not a connected peer can return an error and abort the rest of the flood check; the existing loop has the same `?`. |
| DW-1452 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1453 | low | Open |  | pop_newest can remove an unrelated sample if the MessageReceived write was dropped; the per-signer and get_peers per-node-id tables are bounded only by relayed limits and the 1,000 cap (fresh |
| DW-1454 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1455 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1456 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1457 | low | Open |  | The first load puts a row in tried whatever the age of its last-seen mark (no recency window), and the recovery dialer and the DHT's neighbour pool still read the peer table, not the tables. |
| DW-1458 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1459 | low | Open |  | Review (2026-12-06): `get_address_table_rows` caps address rows (limit*4), so a few multi-address peers can crowd others out of a sync; its comment ("first stored", "oldest first") does not match its |
| DW-1460 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1461 | low | Open |  | Review (2026-12-06, second pass): a feeler that fails or times out marks the row unconditionally, so a local network outage can mark every new row in turn (pool dial failures are guarded by a live |
| DW-1464 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1465 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1462 | medium | Resolved |  | Story 20.14's test `story_20_14_the_standing_task_writes_a_change_each_interval_and_once_more_at_shutdown` was a coin toss under paused time (it failed 3 runs in 3 at the head of Story 20.16, passed at 20.14's own commit): FIXED by Story... |
| DW-1463 | low | Open |  | A pinned or `force_sync_peers` peer that serves a bad block is not banned at the connection layer but AGC's own ban ledger (`BanPolicy`, via `agc_ban.rs`) still records the ban, so the RPC doors may refuse it for the ban period; the log ... |
| DW-1466 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1467 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1468 | low | Open |  | alerts.rs is exempt as a whole file from the no_decision_reads_a_counter guard; a guard entry is the room's to rule on. |
| DW-1469 | low | Open |  | Exempt CIDR strings are re-parsed per connection per sample; gate_held and no_outbound are not suppressed by the same rules as work_not_arriving; list-connections prints no Independence line for an |
| DW-1470 | low | Open |  | With the setting on, the Tor group overrides a loopback entry in listener_per_ip_exempt_cidrs. |
| DW-1471 | low | Open |  | The Tor group's session and connection caps apply even when the operator set stricter or disabled per-address caps, and local wallet or aux-listener clients share the group. |
| DW-1472 | low | Open |  | The sync gate range turn, range penalty and the 20.25 operator view still read an inbound loopback peer as having no range. |
| DW-1473 | low | Open |  | Tor-group refusals reuse the labels per_ip and inbound_cap_per_ip, so an operator cannot tell from the refusal summary that the Tor group is the one saturated. |
| DW-1474 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1475 | low | Open |  | Part F and RESULTS.md tables are hand-transcribed, with no golden test against the attack_cost binary. |
| DW-1476 | low | Open |  | retirement_h takes depth from the same reply it validates and trusts one node; no two-node cross-check procedure documented. |
| DW-1477 | low | Open |  | selfish_daily_agc and agc_difficulty have no direct test. |
| DW-1478 | low | Resolved |  | agc_hostile_peer's honest probe shares the attacker's address, so a live per-address cap refuses it and stream-pin reads red in the address mode. CODE FIXED by Story 20.9's `--honest-listen-ip`; NOT YET RE-VERIFIED LIVE. |
| DW-1479 | low | Open |  | sessions are capped per address and not per range: four addresses in one /16 hold four times one address's sessions. |
| DW-1480 | low | Open |  | addr_net.py hardening left from Jean's read: legs --out writes any path, no container memory limit (and --force skips the memory check), AGC_ADDR_IMAGE is trusted, the network is not internal. |
| DW-1481 | low | Open |  | Story 20.7 review items not fixed: IPv6 p2p is unexercised, the node containers have no memory or pids limit, legs --out writes any path, AGC_ADDR_IMAGE is trusted, the bridge is not internal. |
| DW-1482 | low | Open |  | Live orchestration (cmd_up, run_leg, cmd_legs) has no automated test; several tests match source text, not behaviour. |
| DW-1483 | low | Open |  | test_story_20_7_no_node_file_changes_with_the_mode checks the working tree, not the change, so unrelated node/ edits turn it red. |
| DW-1484 | low | Open |  | Story 20.9's "a stream read at one item per 59 s from four address ranges" was NOT BUILT (time box). |
| DW-1485 | low | Open |  | Story 20.9's "a drain of the strangers' build bucket and of the serving budget" was NOT BUILT (time box; a ruling may be owed first). |
| DW-1486 | low | Open |  | Story 20.9's "planting peer rows by claims and by sync replies" was NOT BUILT (time box; needs DHT messaging the tool does not speak). |
| DW-1487 | low | Resolved |  | Story 20.9's "identity churn over hours against sessions, streams, the gate and bans" was NOT BUILT (time box). |
| DW-1488 | low | Open |  | Story 20.9's listener-saturation run reads RED against the handshake caps (4 per address, 100 node-wide), UNCONFIRMED: the client cannot tell admitted sockets from the kernel's accept queue. |
| DW-1489 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1490 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1491 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1492 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1493 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1494 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1495 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1496 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1641 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1642 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1643 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1644 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1645 | low | Open |  | The spy report's limits: the relay policy text and constants come from the scorer's build and not from the running nodes; the two controls and the all-at-once baseline cannot detect a leak or an id |
| DW-1646 | low | Open |  | For the room: serve.rs's D-852 guard exemption describes a lying server; the file now also holds the spy's listener, which decodes announced headers and relayed payments. |
| DW-1647 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1648 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1649 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1650 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1651 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1652 | low | Open |  | Three more surfaces of the spy have no test: that spy_report scores payments from the item lines and blocks from the block lines, what relay_policy returns, and the command's own refusals (the poll |
| DW-1653 | medium | Resolved | Story 23.7, D-849 | M3_BLOCK_FLOOR_BYTES (32,768 B) exceeds the median floor (27,230 B), so at the floor Mechanism 3 items can take about 60% of a floor block, not the 5% design.md promises. |
| DW-1654 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1655 | low | Open |  | The pre-rewind check_items_pure runs signatures with no byte budget, no cancellation total and no same-block duplicate check; a PoW-valid branch block can carry about 80 copies of one published cancellation, each an uncached SLH-DSA verify. |
| DW-1656 | low | Open |  | An uncharged reorg re-offer (Origin::Local skips the budget) can verify up to 512 items in full once the 4,096-entry signature memory has evicted them: a stall of about 1.5 s on a core without SHA instructions. |
| DW-1657 | low | Open |  | The shipped signature-memory path (a static Mutex, poisoned lock read as a miss) is never exercised by a test, because test builds swap in a thread-local RefCell; also Resources/verify.sh step 7 never runs --verify --full, so 28,311 of t... |
| DW-1658 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1659 | low | Open |  | An item with two Foundation signatures costs two SLH-DSA verifications but the lane charges one ITEM_CHECK_COST_US. |
| DW-1660 | medium | Resolved | Story 1.28 | Nothing in code or CI refuses a genesis freeze while the MainNet or TestNet Foundation signer still holds the placeholder SLH-DSA half, which would disable the Foundation for good. |
| DW-1661 | low | Resolved | Story 23.6 | agc_sign accepts --passphrase-fd on hybrid-key commands and silently ignores it. |
| DW-1662 | low | Open |  | The signing tool's overwrite guard recognises sealed key stores but not another signer's clear 160-hex hybrid key file. |
| DW-1663 | low | Resolved | Story 23.6, Story 23.8 | The re-key procedures still tell the operator to sign from sealed stores, which cannot hold a hybrid key. |
| DW-1664 | low | Open |  | No known answer ties the LocalNet hybrid key derivation in the testnet scripts to the node's. |
| DW-1665 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1666 | low | Open |  | MAX_SIGNERS and MAX_FOUNDATION_SIGNATURES have no counterpart in the reference model. |
| DW-1667 | low | Open |  | docs/design.md section 2.6 still gives a 64-byte signature for an award and a cancellation and a 32-byte key for a term addition, which Story 23.3 made hybrid. |
| DW-1700 | low | Open |  | Above the soft limit a shared address is cut to one connection before any single-address peer, busy and new ones included. |
| DW-1701 | low | Open |  | Inside one source the oldest idle connection goes first, so a co-tenant of a NAT or VPN exit can get the long-lived honest peer evicted. |
| DW-1702 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1703 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1704 | low | Open |  | The reaper does not consult the allow list, so allow-listed or pinned peers behind one address can lose a young or busy connection above the soft limit. |
| DW-1705 | low | Open |  | The range cap and the rate apply to liveness sockets too: a monitor probing more than once per 2 s from one address is refused after the burst. |
| DW-1680 | high | Open | Story 24.6 | *Summary withheld pending a disclosure decision.* |
| DW-1681 | high | Open | Story 24.7a | *Summary withheld pending a disclosure decision.* |
| DW-1682 | high | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1683 | high | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1684 | medium | Open | Story 24.6 | *Summary withheld pending a disclosure decision.* |
| DW-1685 | critical | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1686 | high | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1687 | high | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1688 | low | Open |  | base_node.proto comments still say a 64-byte signature for SignedAward and SignedCancel; since Story 23.3 a city signature is 7,920 bytes. |
| DW-1497 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1498 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1499 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1706 | low | Open |  | A stream that is cut or finished frees its places while items already queued for it are still being delivered, so the 16 places do not bound the queued bytes. |
| DW-1707 | low | Open |  | Whether a peer is chosen is read once when its RPC session opens, so a standing earned or lost later does not reach the reserve until the next session. |
| DW-1708 | low | Open |  | Requesters of block bodies can spend all the strangers' bytes and leave no stranger any headers. |
| DW-1709 | low | Open |  | No test fails if bootstrap.rs stops passing pinned_peers to the sync service as chosen peers. |
| DW-1710 | low | Open |  | The rate floor's honest and drip cases are not tested on every stream and the frame deadline only on a first frame. |
| DW-1711 | low | Open |  | A requester that asks for just over a channel of items and drips them frees its place before the rate floor ever judges it, then asks again. |
| DW-1712 | low | Open |  | The live stream-drip leg predates the reserve and the rate floor and can no longer judge them. |
| DW-1713 | low | Open |  | A pieces stream that ends inside a block makes the requester drop the blocks it had already completed in that call. |
| DW-1750 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1668 | low | Open |  | `founder_checkpoints.dat`'s read limit (64 MiB) now holds about 8,300 one-signer checkpoints, because a hybrid checkpoint is 8,025 bytes (137 before) |
| DW-1669 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1670 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1671 | low | Open |  | A replayed re-key has its signatures verified before the cheaper revision read refuses it. |
| DW-1672 | low | Open |  | agc_sign verify --key on a checkpoint reports that the network's founder key set accepts it, although the keys came from --key. |
| DW-1673 | low | Open |  | The interim two-secret key file is read without a permission check, and its secrets are not wiped from memory. |
| DW-1674 | low | Open |  | The 16.5 budget test's "crossover" case still uses a median of 327,680 B, so no longer tests the crossover, which D-846 moved to 655,360 B. |
| DW-1675 | low | Partly open |  | A fault in the founder key set is reported with Foundation wording, for example "foundation signer 0 is not a usable public key". |
| DW-1676 | medium | Resolved | Story 1.28 | Nothing refuses a genesis freeze while either founder key still holds a placeholder SLH-DSA half; on that chain no checkpoint and no re-key could ever verify, and the node starts normally. |
| DW-1677 | low | Open |  | A copy of a pending re-key with a junk founder SLH-DSA half counts as new, so anyone who sees it relayed can make a node run SLH-DSA again and take item-lane budget from honest items. |
| DW-1678 | low | Open |  | `story_18_19_a_rekey_batch_is_made_and_signed_in_two_halves` fails in a build with both LocalNet signer features: `verify --network testnet` is refused before any signature check (`this build has no Foundation signer set for TestNet`), a... |
| DW-1714 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1715 | low | Open |  | A port written in a custom name server entry is ignored by the DNS client. |
| DW-1716 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1717 | low | Open |  | A fresh node with only seed peers makes no connection for about two minutes. |
| DW-1718 | low | Open |  | The resolver library may skip the wildcard proof when every authority record is insecure. |
| DW-1719 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1751 | low | Open |  | The auto-update path still defaults DNSSEC off (`AutoUpdateConfig.use_dnssec` false, a plain UDP name server): Story 20.27a turned DNSSEC on for DNS SEEDS only. |
| DW-1752 | low | Open |  | The gate-chain leg has no identity churn: Story 20.22a asked for "gate chaining with churn" and no script does both. |
| DW-1753 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1754 | low | Open |  | Two attack-matrix legs have no red control that reads red: push squat (stranger 1.97 times slower, threshold 2.0) and junk pieces (1.0 times). |
| DW-1755 | low | Open |  | One configured-peer run showed `Banned: 1` on the victim's status line; who was banned is not known. |
| DW-1756 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1757 | low | Open |  | The Python tests under testnet/scripts/ run in no CI job, so they run only when a story names them. |
| DW-1690 | high | Partly open | Story 24.7, D-902 | *Summary withheld pending a disclosure decision.* |
| DW-1691 | high | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1692 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1693 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1758 | medium | Resolved | Story 22.13 | The question of backlog item 22.13,, whether a swept payout is followed into the payee's next payment, is not answered: 22.1's join past a sweep needs a pair of later spends and 22.20's sweep leaves |
| DW-1759 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1760 | low | Open |  | The findings L4, L6, L7 and L8 named in the story's intent have no measured figure. |
| DW-1761 | low | Open |  | No CI job runs the bench/linkage_observer or bench/traffic_profiles tests. |
| DW-1694 | low | Open |  | The story 23.8 has to name the hybrid public files and move the node's own pin tests to them: until then `tari_core` compares only the Ed25519 half of each authority key with an `ssh-ed25519` file. |
| DW-1695 | low | Open |  | Comments in tari_core still describe the Story 23.6 tool, its sealed form and zeroize as future work. |
| DW-1696 | low | Open |  | `agc_sign sync` with a clear LocalNet k1 file and `--passphrase-fd` leaves the descriptor unread instead of refusing it. |
| DW-1697 | low | Resolved | Story 23.6a | `agc_sign keygen` syncs the new store and public file but not their parent directories, so a power cut just after it reports success can lose either (due before the story 23.8's key ceremony). |
| DW-1698 | high | Resolved | Story 23.6a, Story 23.8 | Nothing ties the public key committed to the chain back to the sealed store that made it, and the two roles' keys can be swapped: a file substituted or mixed up between keygen and the freeze would be compiled in and no test would see it. |
| DW-1699 | medium | Resolved | Story 23.6a | The key ceremony's written procedure is not safe enough to run: no signing test of a new key, a backup check that can pass on cached bytes, no swap/hibernation/core-dump/SSD precautions at keygen, and an offline check that misses an unas... |
| DW-1762 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1763 | low | Open |  | No CI job was found that runs the testnet/scripts/test_story_*.py files. |
| DW-1764 | low | Open |  | A start of the address network can fail with one node holding no p2p connection. |
| DW-1765 | low | Open |  | Nothing voids a spy report when the spy lost a connection, saw a stranger, failed a log write or stopped on its time limit. |
| DW-1766 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1767 | low | Open |  | No CI job runs the tests of `bench/social_colluder`. |
| DW-1810 | low | Resolved | D-907 | The ternary fallback recorded for the table lookup does not shrink it. |
| DW-1811 | medium | Resolved | D-907 | D-901 item 4's two tag widths would label the change output. |
| DW-1812 | medium | Resolved | D-907, D-837, D-849 | D-849 item 2 says a free change `pk` is not adopted now; D-837 item 2 requires it. |
| DW-1830 | low | Open |  | No rebroadcast rule: a payment that fails to spread inside the retry window stays at its origin, and no story holds the fix. |
| DW-1831 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1832 | low | Open |  | Addresses whose coins can be spent together need a circuit change, and the cheap window closes with Story 24.7a's new key and the 1.12 freeze. |
| DW-1833 | medium | Resolved | Story 24.7a | Under the pair-key format a sweep's output to the wallet's own address could carry a handshake to itself, marking the sweep and costing 800 B. |
| DW-1840 | low | Open |  | The tests of Story 19.20 are selected by no CI command: the difficulty-lab job filters on `difficulty_lab`, which none of their names holds. |
| DW-1768 | medium | Partly open |  | Slow handshakes from 30 addresses of one network could take all 100 handshake slots. One network now holds at most a quarter, so it takes four networks. |
| DW-1769 | medium | Partly open |  | 16 addresses of one network could take all 500 inbound places, and then all 70 request sessions. One network now holds at most a quarter of either, so it takes four networks or more. |
| DW-1770 | medium | Resolved |  | A peer that answered "retry later" was left alone for 240 s, even when it was the only pinned peer. It is asked again after 30 s when the answer comes within 5 s. |
| DW-1771 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1772 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1773 | low | Open |  | The story_20_22b_ Python tests (like the earlier testnet/scripts tests) are run by no local CI job. |
| DW-1774 | low | Open |  | The coverage matrix's AGC-09 and AGC-10 ten-node cells cite Stories 20.22a and 20.22b only in a reason field; pointer, commit and score are unchanged. |
| DW-1900 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1901 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1902 | high | Resolved |  | Story 6.4 left a pruning node answering "unknown" about every payment below its floor. |
| DW-1903 | medium | Resolved |  | `agc_state_is_reachable_from_no_live_path` is red on main at 5c0e9e49: it names consensus/checkpoints.rs:1309 and agc_node/tests/story_18_19_rekey.rs:361. |
| DW-1904 | low | Open |  | A status call about a whole block still below a pruning node's floor rebuilds its pruned record on the chain host thread every time. |
| DW-1905 | low | Open |  | The wallet's archived evidence does not say which header form it accepted, and the stripped form's proof of work can never be re-checked. |
| DW-1906 | low | Partly open |  | A damaged whole block file left beside a good pruned record hides the record, so a status call about that height answers Unknown with no evidence. |
| DW-1850 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1851 | low | Open |  | Comments and docs still call Mechanism 3's byte budget a "5 % share", which at the floor median is the 32,768 B flat floor instead. |
| DW-1852 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1907 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1908 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1909 | low | Open |  | The refund ignores founder checkpoints, so builds are given back on a fork that fork choice would later refuse. |
| DW-1910 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1911 | medium | Partly open |  | *Summary withheld pending a disclosure decision.* |
| DW-1853 | medium | Resolved |  | The advisory gate fails on `wallet/Cargo.lock`: `serde_json` 1.0.151 carries RUSTSEC-2026-0649 and RUSTSEC-2026-0650 (both dated 2026-12-06; fixed in 1.0.157). Not caused by Story 24.7. |
| DW-1854 | medium | Resolved | Story 24.7b | The payee applies its idle bound after each block but looks backwards only after the whole scan, so over the bound a pair whose only repeat was mined before its handshake can be forgotten before that |
| DW-1855 | medium | Resolved | Story 24.7b | The payer counts a handshake as confirmed from the output commitment alone, without checking that the chain holds the trailer it sent. |
| DW-1856 | medium | Resolved | Story 24.7b | PairChain serves no block hashes, so neither side can detect a reorganisation by itself and both depend on the caller calling rewind. |
| DW-1857 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1858 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1859 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1860 | low | Open |  | No test pins that the payer's window moves forward as repeats confirm, or the new `address` refusal for a file whose stored address differs from its seed's. |
| DW-1861 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1862 | low | Open |  | The node example tools derive LocalNet keys whatever the wallet file records and never call require_network. |
| DW-1863 | low | Open |  | Commands the wallet suggests, the usage string and doc examples omit --network, so on a TestNet or LocalNet file the suggested command is refused. |
| DW-1864 | low | Open |  | The outbox and archive are per directory, not per wallet file or network, so the advised restore into a new file beside the old one shares them. |
| DW-1865 | low | Open |  | seal_change_nobody_holds accepts any value, though it is for a sweep's zero change. |
| DW-1866 | low | Open | Story 24.7b | Smaller pair-state gaps: Payee::rewind keeps pairs whose handshake was reorganised away and counts bad trailers twice; a new Payer reads the whole chain and never prunes; the look-back range starts at |
| DW-1867 | low | Open |  | The wallet_handshake fuzz target rarely passes the address checksum and nothing fuzzes Payee::sync; the libFuzzer binary was not built here. |
| DW-1868 | low | Open |  | The story_24_7 tests are not in the CI wallet job; only the prover job's whole-suite step runs them. |
| DW-1869 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1870 | low | Open |  | Neither the restore text nor the seed backup text says that recovery needs the seed and the network. |
| DW-1871 | low | Open |  | The comment on address_version still says an address made before Story 17.22 stays valid, though since D-902 no wallet of this build derives its keys. |
| DW-1872 | low | Resolved | Story 24.7b | The payee's look-back reads every block from the earliest new handshake to the tip, and again after each pass that finds a note. |
| DW-1873 | low | Open |  | The test that sk alone opens no ciphertext tries a first payment and a change output but no repeat payment. |
| DW-1874 | low | Open |  | The esk and ivk scalars of the pair code are plain values that are not zeroized. |
| DW-1875 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1876 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1877 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1878 | medium | Open | Story 24.7b, D-840, Story 6.1 | *Summary withheld pending a disclosure decision.* |
| DW-1879 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1880 | low | Open |  | The test that `sk` alone opens no ciphertext misses the obvious wrong derivation of `ivk`. |
| DW-1881 | low | Open | Story 24.7b | A hostile payer can grind pair keys so that their tags collide on a chosen value. |
| DW-1882 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1883 | low | Open |  | The limit that a note older than 8,191 epochs cannot be proven becomes a validity rule at the cutover and is written only in circuits/plonk/REGISTRY.md section 8, not in docs/mechanisms.md or |
| DW-1884 | low | Resolved |  | The re-pinned AGC_PROVER_SHA256 (2e11e02c... since Story 24.7a; moved again by Story 18.22) was built on the main machine only; the server must run circuits/plonk/cmd/agc_prover/install.sh and see the same hash before work there that pro... |
| DW-1885 | low | Resolved |  | Two two-input mutants make a later `payment2` test hang past go test's 10-minute limit instead of failing; the runner now stops at the first failing test, and the hang itself is not diagnosed. |
| DW-1886 | medium | Resolved |  | The new mutation suites have no permissive mutant or attack case for a free sk in the nullifier, a free amount in the demurrage check, a free stamp in the age equation or a free leaf in the tree walk; |
| DW-1887 | medium | Resolved |  | The assurance job still requires 2 circuit mutation summary lines, not 4, so the two new suites could be skipped unseen; fix the count, the step name and toolchain/README.md before the next whole |
| DW-1888 | low | Open |  | The two-input suite's crossed-input mutants are mostly one-directional plain swaps, with no mutant for out1's stamp, the city bound widths or one input's checks removed. |
| DW-1889 | low | Open |  | No new suite mutates the imported payment/ gadgets (KLookup with its 13-bit age check, HashNote, HashPK, Bits) against the new circuits' tests. |
| DW-1890 | low | Open |  | The vectors have no consistent fee, v0 or v1 of 2^64 in one input and no stamp of 2^32 in either circuit, and the wire-pinning tests try no 2^32 or 2^64 delta. |
| DW-1891 | low | Open |  | Several one-input refusal cases have no two-input counterpart (out1 stamp, note from the future, age 8,192, k minus 1, k path of another age, zero trailer hash, owed of 2^64). |
| DW-1892 | low | Open |  | The attack cases are not subtests, so a freed-wire mutant counts as killed when any one of a test's attack cases is accepted and a mis-built case would go unnoticed. |
| DW-1893 | low | Resolved | Story 24.7a | No committed test makes and verifies a real proof of either new circuit, and the prove-time harness behind results/payment-v2-budget.txt is not committed. |
| DW-1894 | low | Open |  | Until Story 24.7a folds them, nothing detects drift of the copied permutation, sponge, tree walk, demurrage check and hint from payment/; 24.7a must also list the new directories in |
| DW-1895 | low | Open |  | The two output slots can carry identical notes (same pk, value, r), which share one nullifier so only one is spendable; Story 17.27 or the wallet should refuse or count them once. |
| DW-1896 | medium | Resolved |  | The one-input circuit has no case or mutant in which only ownership refuses (a note under another key, with the tree and the nullifier consistent with the prover's sk), so a later change that freed |
| DW-1897 | low | Open |  | The 8-bit checks on the output bytes are tried at a few positions only, so a loop bound one short would pass every test. |
| DW-1898 | low | Open |  | Nothing shows that the mutation runner's two new rejection rules (ONLY, NOT_A_KILL) can fire. |
| DW-1899 | low | Accepted | D-909 | With both outputs free, one fee can put two unsolicited notes in other people's wallets where it bought one. |
| DW-2100 | low | Open |  | The wallet looks for change under the address key only, while D-907 says the spent note's key. |
| DW-2101 | medium | Resolved | Story 24.7a | The cutover must replace everything that rested on the circuit binding the change to the spender's key; the list is Heiko's criterion 2 statement in Story 17.26a's spec. |
| DW-1912 | high | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2102 | low | Open |  | The new node codec has no check_canonical, into_canonical, wire size, nullifier and output accessors, short id or dispatch by length, which Story 24.7a's callers will need. |
| DW-2103 | low | Open |  | The wallet has a writer of the new layout and no reader of it, the counterpart of plonk_pay.rs's statement_of_wire. |
| DW-2104 | low | Open |  | The two-input writer writes the nullifiers as held, so Story 24.7a's build path must order them (D-813), moving nullifiers, cities, owed and inputs together. |
| DW-2105 | low | Open |  | The tripwire's bound without the age exists only in its test, so Story 24.7a's switched caller must call tripwire(owed, min(epoch, 7,909), in_tree) and be tested on it. |
| DW-2106 | low | Open |  | At the cutover the city narrows from u32 to u16 and the new constants need consensus-register rows; neither is on a story's task list. |
| DW-2107 | low | Open |  | circuits/plonk/REGISTRY.md section 9 still says the node's flag and length refusals are not written, and they now are, beside the running path. |
| DW-2108 | low | Open |  | The new witness writer leaves copies of sk and the blindings in ordinary Strings that are never zeroed, as the running writer does. |
| DW-2109 | low | Open |  | The wallet has no transaction id for the new layout: its id functions still split a payment at the running statement lengths, so Story 24.7a must write one that splits 512 bytes from the end and check |
| DW-2110 | low | Resolved | Story 24.7a | The wallet's new writer writes a field at or above the modulus, a byte 0 above 0x30, or two equal nullifiers without refusing them, so a caller error costs a proof the node then refuses |
| DW-2111 | low | Resolved | Story 24.7a | On junk the new codec spends about 0.75 ms before the proof check, 524 µs of it the 800 B trailer hash, so the cutover must run its cheap checks first |
| DW-2112 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2113 | low | Open |  | The pin test checks neither which network a committed hybrid file is for nor that the four genesis keys differ, so a MainNet and TestNet swap of files and compiled keys together, or one key used |
| DW-2114 | low | Open |  | No test fails if keygen, write_new or write_new_verified (key-seal's writer) is given a directory sync that does nothing. |
| DW-2115 | low | Open |  | Section 1a's advice for a signing machine names `ulimit -c 0` alone, which Linux does not apply when core_pattern pipes to a handler. |
| DW-2116 | low | Open |  | The ceremony names no filesystem for the removable media, and since this story a filesystem that cannot sync a directory makes keygen, key-seal and the rekey outputs fail and remove their file. |
| DW-2117 | low | Open |  | The shell blocks of sections 1a and 1b compare key bytes only, so a store whose sealed role differs from its public file's role word still prints MATCH and only a person reading the role finds it |
| DW-2118 | low | Open |  | The ceremony does not say how a store's passphrase is recorded, nor that the checks after the reboot are typed from that record and not from memory (before the story 23.8). |
| DW-2119 | low | Partly open |  | No test runs the pin loop with a committed hybrid file present, so putting its call back to a comparison of key bytes alone would fail no test (before the story 23.8). |
| DW-1913 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1914 | low | Open |  | rescan forgets the scanned blocks before the node has been asked anything, so a node that is then refused leaves the wallet to be scanned again. |
| DW-1915 | low | Open |  | The reachability guard does not yet require that `#[cfg(test)] mod tests;` is the ONLY live-code line naming `agc_header_range/tests.rs`: a `#[path]` or `include!` of it from live code would name no needle and leave the guard green (Jean... |
| DW-1916 | high | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2120 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2121 | low | Open |  | The item relay's queue and its pending retries are bounded in items, not in bytes. |
| DW-2122 | low | Open |  | With every send permit busy on the slowest uplink, an item of 325,869 B or more does not leave within the send deadline. |
| DW-2123 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2124 | low | Open |  | An oversize or unknown-kind relayed item is refused with a bad request before the ban check and records no strike against the sender. |
| DW-2125 | low | Open |  | The peer door's refusal of an unknown relay kind says "not an item kind (1 to 5)" while nine kinds exist. |
| DW-2126 | low | Open |  | The gRPC payment doors' oversize message still says "a payment is about 7 kB"; a payment is 778 B. |
| DW-2127 | low | Partly open |  | A note worth less than the floor fee of a migration item cannot be moved by the proof route, and neither the playbook nor the ledger says so. |
| DW-1917 | medium | Resolved | Story 21.21 | `send` says the fee and the demurrage are "routed to the city" when one node has only accepted the bytes (AGC-16 T22). |
| DW-1918 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1919 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1920 | low | Open |  | The archive drops four fields the node sent, and an archived payment is never asked about again (AGC-16 T16). |
| DW-1921 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1922 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1923 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1924 | low | Open |  | The difficulty-lab CI triggers also miss two paths that the first entry about them (DW-2128) does not name: node/common and the transaction_components tari_proof_of_work directory. |
| DW-1925 | medium | Resolved |  | The text of 19.3 in epics.md names neither the ten-node leg that this story owes it nor the cap D-855 ordered, and its criterion that a deliberate trigger gains no blocks over schedule is one the |
| DW-1926 | high | Resolved |  | Story 19.3 must not build the rise cap alone yet: a third round (a Story 19.2f, to be written into `epics.md` by the main machine) must run lines 1, 2, 4, 5, 12 and 14 on ASERT 4 h plus the 1.010 cap, on ONE fixed integer ASERT form and ... |
| DW-2128 | low | Open |  | Neither RUNNING circuit's suite notices a free `pk`: with the spender's key taken from a hint, `payment` and `payment2` tests all pass. |
| DW-2129 | low | Resolved | Story 24.7a | `toolchain/test_plan.py`'s `verifier` suite runs `cargo test --release` without `AGC_V2_PROOF_DIR`, so its plan now ends red. |
| DW-2130 | low | Open |  | The three older permissive mutants (r in the nullifier, age in the lookup, k in the demurrage check) are held to their top-level test and not to an exact case set, and no wire-table row names the |
| DW-2131 | low | Resolved | Story 24.7a | The two new Shape arms and their public-input counts have no entry in the verifier's mutation list, as the running shapes have (shape-one-count, shape-two-count). |
| DW-2132 | low | Resolved | Story 24.7a | Some statements that rest on a public age have no cutover note: design.md's summary row and its 12-byte city/owed/age layout, and mechanisms.md's release linkability through the (owed, age) join. |
| DW-2133 | low | Open |  | toolchain/ledger_triage.py reads a ledger entry's first owner line while check-stories.py reads the last, so a re-owned entry shows its old owner in the triage tool. |
| DW-2134 | medium | Resolved | Story 24.7a | In the two-input circuit, sk or epoch freed at ONE call of the shared per-input checks passes every test, because the shared-function mutants free both calls at once and the sk and epoch cases lie on both inputs |
| DW-2135 | low | Resolved | Story 24.7a | rem and deficit in owedHolds are each read at two sites (a range check and the equation) and are not in the wire table |
| DW-2136 | low | Open |  | the pair address (about 1,160 characters) is shown whole; the room asks for a chunked display and a short fingerprint to confirm it |
| DW-2137 | low | Open |  | every pass-1 page re-decodes the whole kept block, so paging (D-910) multiplies the node's cost of serving a large block |
| DW-2138 | low | Resolved | Story 22.8, Story 24.7a | the wallet's own preview text (and docs/wallet/wallet-ux.md's preview line) still names the holding time a spend publishes, which the cutover made private |
| DW-2139 | low | Open |  | docs/design.md section 9's sizing rows (and the white paper's figures) are still on the 778 B payment; the cutover's 751/793 B repeat and 1,551/1,593 B first payments are not re-derived there |
| DW-1927 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1928 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1929 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1930 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1931 | low | Open |  | The tests of fabricate-evidence in the rewriter do not check the forged evidence against the payment and the served header, nor the block-range request and its fall back to the tip. |
| DW-1949 | low | Open |  | The held-conflict table is full at 4096 whatever the pool holds, so a conflict past it is not held and the status reply says no conflict was seen. |
| DW-1932 | low | Open |  | The status handler reads a pending payment twice (payment_status, then pending_detail), so a block or an eviction between the two reads can by reading answer Pending with pending_is NotAsked and |
| DW-1950 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1951 | low | Open |  | The wallet's header-range reader (GetAgcHeaderRange, Story 21.18) has no fuzz target. |
| DW-1952 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1953 | low | Open |  | Invariant 4 passes the constants MAX_COINS and PAYMENTS as Held, so the store bound is a fixed ceiling, loose by design. |
| DW-1954 | low | Open |  | said_this is not tied to one payment, so the attribution invariant is weaker than its doc comment; fresh_dir leaks /dev/shm dirs on a crash; the .open sidecar has no expiry. |
| DW-1955 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1956 | high | Resolved | `wallet_mutants.py`, 2026-12-23: every breakage of `rests_on` and of `scan_stopped` is caught | Two deliberate faults in the wallet's trust code had no test seen to catch them, and the list of accepted survivors was not signed. |
| DW-1957 | high | Resolved | D-919 | The new tests use `wallet::plonk_pay`, gone since Story 24.7a (merged on origin/main); port to `wallet::pair_pay` when main is merged. |
| DW-1958 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1959 | medium | Resolved | `a_scan_that_breaks_says_what_it_had_already_undone` | No test failed when a send whose scan broke after a reorganisation no longer said which payment record it had undone. |
| DW-1960 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1961 | low | Partly open |  | tests/story_16_14_no_updater.rs spawns a real agc_node with the home preset concatenated in and overrides no grpc_address, so it now binds the fixed loopback port 18142, which a second spawn or |
| DW-2140 | low | Open |  | A doc comment in the node's agc_state still names the leaves by position (out_recipient, out_change). |
| DW-2141 | low | Open |  | The source-text guard story_22_3_the_slot_choice_comes_from_the_os_generator only catches a literal slot on one line. |
| DW-2142 | low | Open |  | No test drives a payment with the change pinned in slot 0 through the NODE's own validation and ciphertext route; the node-side e2e takes the production random slot. |
| DW-2143 | low | Open |  | The user-facing wrappers send::build_payment, build_payment_excluding and build_sweep are checked for drawing the slot only by source text, not by a behavioural both-slots loop. |
| DW-2144 | low | Open |  | The payee's look-back sees only the blocks the current scan read, so a handshake read in an earlier scan and reorganised away, with a repeat mined after the reorganisation, is found only by a rescan. |
| DW-2145 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2146 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2147 | low | Open |  | A `rescan` of a wallet restored from the seed, after that file has paid, reads the pre-restore history, meets change notes the file never built, and discards the pairs (a needless first payment, never |
| DW-2148 | low | Open |  | A reorganisation to a chain no longer than the fork point rewinds the pair state in memory but stages it into the file only with the next block applied, so the file keeps the abandoned handshake's |
| DW-2149 | low | Partly open |  | After a look-back restart the scan's `stats` and `blocks_scanned` counters count the re-read blocks twice. |
| DW-1962 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1963 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1964 | low | Open |  | Spec says the story closes DW-1932 but the pending-arm double read is untouched; DW-1536 stays open for older nodes that send neither field. |
| DW-1965 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1966 | low | Open |  | The test does not cover localhost, [::1], 127.0.0.2 or 127.0.0.1@evil forms. |
| DW-2150 | low | Open |  | Story 22.8's two choices (prefer an age-0 note, publish the chosen city on a spend that owes nothing) are command flags, not defaults the wallet keeps. |
| DW-2151 | low | Open |  | Whether a note received this epoch should be the default selection is not decided, and the two leaks have not been measured against each other. |
| DW-2152 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2153 | low | Open |  | send still runs check_spend_city on the chosen city when the spent note owes nothing and a drawn city is published, so a node that claims the chosen city removed can stop a send that would never |
| DW-2154 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2155 | low | Open |  | The node's term answer may be truncated (at most 8,192 of 28,414 cities) or unavailable, so the draw can still land on a removed city; the refusal then costs a retry, never money. Not warned at build |
| DW-2156 | low | Partly open |  | --prefer-age-zero falls back silently to an older note when no young note covers, and the age-0 warning is suppressed under the flag. |
| DW-1967 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1968 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1969 | low | Open |  | Auth file permissions are not checked and a BOM or trailing spaces become part of the password. |
| DW-1970 | low | Open |  | lan_ip() falls back to 127.0.0.1, so the LAN-address test can be vacuous on a machine with no route; the fixture hash is not recomputed from the PEM. |
| DW-1971 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1972 | low | Open |  | Receipt does not show depth or best-chain status of the block. |
| DW-1973 | low | Open |  | Archive lookup in evidence_in_archive stops at 64 records per payment and Receipt::build/evidence_in_archive and the CLI wiring have no test over a real Store or binary. |
| DW-2157 | low | Open |  | a wallet-file setting for `--scan-bucket` (a persisted bucket) does not exist; the flag is given on every command. |
| DW-2158 | low | Open |  | a command that builds a payment WITHOUT offering it must write `built, not offered` in the marker and may then re-prove it against a fresh root: no such command exists. |
| DW-2159 | low | Open |  | a look-back or reorganisation re-read starts below the cover and shows itself to the node (the residual of L12). |
| DW-2160 | low | Open |  | A cover-read error on a block a pruning node has dropped (resume height within one bucket of the node's floor) fails a scan that used to resume. |
| DW-2161 | low | Open |  | The line printed for --scan-bucket says the scan starts from a block that is a multiple of N, but windows are counted from block 1 (starts are 1, 1+N, 1+2N). |
| DW-2162 | low | Open |  | No test drives the `--scan-bucket` plumbing of `sweep`, of `scan --second-node` and of `rescan` to the first request; only `scan_node_with` and `send_through_node` are driven. |
| DW-2163 | low | Partly open |  | Alignment follows the node's claimed cap (`max_range`), so a node that claims a cap of 1 makes every window start at the exact height the wallet resumes from. |
| DW-1974 | low | Open |  | `city set`'s value and every `--node` stay process arguments (a value from standard input needs the `city` subcommand's own parse). |
| DW-1975 | low | Open |  | Files written before Story 22.14 stay plain: a `reseal` command. |
| DW-1976 | low | Open |  | Sealed files still show their count, their size class and their time. |
| DW-1977 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1978 | low | Open |  | an internal planning record (not published) carries merge-conflict markers (lines 13-19) committed before this story. |
| DW-1979 | low | Open |  | `import-note` takes its four values as arguments, which other users see while the command runs. |
| DW-1980 | low | Open |  | An import recovers one note: a sender whose handshake did not accept hides every later payment of that sender, and a way to recover a PAIR is not built. |
| DW-1981 | low | Open |  | The 4-byte tag's chance-match rate is stated `[INFERRED]` and was never measured on the present scheme. |
| DW-1982 | low | Open |  | Pending-imports line and the standing sentence are not printed when a scan fails part-way. |
| DW-1983 | low | Open |  | Opening derives Debug and holds rseed unzeroized; the import command takes its values as arguments (already DW-1979). |
| DW-1984 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1985 | low | Partly open |  | An import whose commitment is on chain but does not re-open at the payment's epoch increments the shared did-not-open counter, so --counts words it as a tag collision. |
| DW-2164 | low | Open |  | Until story 21.23 `status --second-node` is no cross-check, so a first node that served an invented chain can have a payment archived (interim loss, Story 22.11). |
| DW-2165 | low | Open |  | A user who runs `status` repeatedly tells the node of an undecided payment one at a time from one address (the residual of L14, Story 22.11). |
| DW-2166 | low | Open |  | A payment file that errors in `check_outbox_with` (unreadable in pass 1, or an error from `settle_one` in pass 2) is counted in neither `report.kept` nor `report.archived`, though it stays in the |
| DW-2167 | low | Open |  | A scan-decided "superseded" is archived with no node-sync check (the Story 21.20 unsynced-node hold does not apply, since no node is asked); the fuzz harness has no invariant for "at most one |
| DW-1986 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1987 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1988 | low | Open |  | A note with height Some(0) is never arriving, and a note above the scanned tip shows 0 blocks deep; preview_send_with returns the all-notes error even when the settled-only preview would succeed. |
| DW-1989 | medium | Partly open |  | *Summary withheld pending a disclosure decision.* |
| DW-1990 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1991 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1992 | low | Resolved |  | ban_box_lines counts any line with banned or boxed, including the standing restored line itself and bans too recent to have been saved. |
| DW-1993 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1994 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1995 | low | Open |  | The eclipse-passive leg joins the manual legs of this driver only; nothing is added to a tier in toolchain/ci_local.py. |
| DW-1996 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-1997 | low | Open |  | The restarts part of the verdict is an unconditional pass, and no planner test pins the header byte offsets against a node-written block. |
| DW-1998 | low | Open |  | No test drives create() to prove it prints FIRST_RUN_TRUST; the wording test reads only the constant and the README heading. |
| DW-1999 | low | Partly open |  | `restore` (main.rs:407) does not print the first-run trust text, so a user who restores from a seed never meets it there. |
| DW-2000 | low | Open |  | GetNetworkState and GetAgcTip share the status-read semaphore, so heavy status polling can starve the tip read. |
| DW-2001 | low | Partly open |  | The miner binary has no unit test of its use of the template target, hash and chain id (logic inline in run); the target test asserts only >= 1 (localnet target is 1). |
| DW-2168 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2169 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2170 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2171 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2172 | low | Open |  | Live docs still state the one-byte view tag as current: crypto-assumptions.md, zk-and-encryption-arguments.md, note-encryption.md, open-questions.md; the stale-words test guards scan.rs only. |
| DW-2173 | low | Open |  | Nothing is persisted until the end of the leg, and a partial, skip-hostile or low-repeats run overwrites the committed results directory. |
| DW-2174 | low | Open |  | Timing: a control that separates at any index voids the whole command, the order A, B, A' is fixed, and gap indices are paired even when run lengths differ. |
| DW-2175 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2176 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2177 | low | Open |  | Timing applies a range-overlap test at every gap index with no null rate, and P3 is printed for status and city commands that make no scan from C's bucket; the lies are armed on node 0 only, so the |
| DW-2178 | low | Open |  | The python tests of the comparer are run only by hand (the owed line); no CI job or ci_local.py entry calls them. |
| DW-2002 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2003 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2004 | low | Open |  | testnet/scripts/test_agcnet.py fixture lines still say tari/basenode/6.0.0 (a fake peer table; nothing parses it). |
| DW-2005 | low | Partly open |  | The leg's judge patterns and its wiring (dispatch, drive verdict, mine_to) are tested only against hand-typed wallet strings and source-text greps, so wallet wording drift or a deleted dispatch block |
| DW-2009 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2006 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2007 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2008 | low | Partly open |  | gate_script reads SeedBudget::from_node_source() for every script, so a rename in pow_gate.rs would fail the older 20.x legs for an unrelated reason. |
| DW-2179 | low | Open |  | whitepaper section 8.4 gives 37.6 MB (D-815 figure) and 37.7 MB (the new 748 B figure) for one 60 s floor day |
| DW-2180 | low | Open |  | design.md Story 15.2 paragraph still says the 60 s target is not frozen into the code |
| DW-2181 | low | Open |  | soundness-break-playbook.md step 9 still carries the 8,796 AGC / 120 s emission figures; step 8 still names payment lengths 778 and 822 B |
| DW-2182 | low | Open |  | whitepaper section 9 state-growth rows are still on the 708 B basis (by design, G3: a script looks them up); a live-figure column is not added |
| DW-2230 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2231 | low | Open |  | No padding delay equalises the gap between a scan's bursts; the gap shows how much work the last run took. |
| DW-2232 | low | Open |  | A user setting for the burst's memory: a burst holds the ciphertexts of its run, about 19 MB at the budget, and there is no flag. |
| DW-2233 | low | Open |  | docs/note-encryption.md line 431 and wallet/src/enc.rs (the header and `open_tx`) still say a scan does one key agreement a transaction, the Story 16.2 figure. |
| DW-2234 | low | Partly open |  | A failure on a later block of a burst is swallowed and that block's reads are repeated in its own burst, a second request attempt inside one scan that the old one-block-at-a-time code did not make. |
| DW-2235 | low | Resolved |  | agc_prover's witness reader accepts more than one text for a number (a value at or above p, a negative, a `+` sign, `_` between digits, a `0x` or leading-`0` octal prefix) and a duplicated key (the last value kept). |
| DW-2236 | low | Open |  | TestStory1820CompletenessOverTheDomainThroughTheSolver skips unless AGC_GEN_BIN names the built generator, so `go test ./...` and the mutation suites do not run the 100,000-statement solver run. |
| DW-2237 | low | Open |  | The ten mutants that survived alone (criterion 1b) are now killed by the assertion census, structurally, not by a witness, so the EXPECTED survivor sets are the no-op control alone, where the spec expected the control plus "leaf indices ... |
| DW-2238 | low | Resolved |  | plonk-verifier/tests/story_18_20_cheating.rs, story_18_20_honest.rs, story_18_20_provenance.rs, wallet/tests/story_18_20.rs and the generator's story_18_20_the_generator_hits_every_listed_edge have no mutant that turns each red by name (... |
| DW-2239 | low | Open |  | Three Story 18.20 tests that need outside assets are `#[ignore]`d so the bare suites stay green, and run only with `-- --include-ignored`. |
| DW-2183 | low | Open |  | Story 22.13's figures move by more than ten points with the assumptions `activity` and `equal_share`, so no family of cells is "the" figure. |
| DW-2184 | low | Open |  | One sweep per anchor root (`wallet/src/route.rs`), so two awards swept in one session are not linked, is a wallet piece nobody has built; the figure it would be measured against is Story 22.13's. |
| DW-2185 | low | Open |  | Story 22.13's controls and tests have gaps the review found: `shuffled_expected` is not a chance expectation, the guess universe differs from its numerator, and money-followed, pair and range scoring and the regression report path have n... |
| DW-2186 | low | Open |  | Story 22.13's arms are paired with arm (c) on the persons, the releases and the event schedule but not on every payer, and the run cannot resume. |
| DW-2187 | low | Open |  | The shuffled and guess controls are lenient (shuffled_expected is not a chance expectation; the guess numerator and universe differ), and money-followed, pair and range scoring and the regression |
| DW-2188 | low | Open |  | Under arm (b) the payer draw admits a worker holding only a reserved release, so the arms are paired on persons, releases and the event schedule but not on every payer; run_arms.py cannot resume. |
| DW-2189 | low | Open |  | The J-one bucket labels zero candidates as "1" (attacks.one_bucket(0)), and three paths are never asserted by a test: partner_min_share reaching the world from _task, measure_arm on an end-timing |
| DW-2240 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2241 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2242 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2243 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2244 | low | Open |  | The oracle corpora's provenance line names the sha256 of a `go run` temporary binary held to no pin, and `zk=statistical` is written as a literal rather than observed. |
| DW-2245 | low | Open |  | The generator has no zero-amount input edge, and its random amounts and fees are uniform over 2^64, so small realistic values are almost never drawn. |
| DW-2246 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2247 | low | Open |  | The cheating prover's class list is hard-coded, not derived from the census, so a new why class added to a circuit and to assertions.json needs no forced-proof row and |
| DW-2190 | low | Resolved | Story 19.11b, Story 19.17a | A miner that does not know the target (Story 19.11b) cannot mine the free-difficulty profile without being told the difficulty (`--difficulty D`). |
| DW-2191 | low | Open |  | A ten-node `up.sh` option that starts the nodes with `AGC_LOCALNET_FREE_DIFFICULTY=1` is not built; the profile is shown in process only. |
| DW-2010 | low | Open |  | `agc_node`'s `agc_miner_pk` / `agc_miner_tag_field` config fields are read by no running code (only `agc_miner()` and its own tests), so a reader takes a fixed key setting for the live miner key. |
| DW-2011 | low | Open |  | A miner's key file covers at most 8,192 heights (`agc-wallet coinbase-keys --count`, `agc_miner --coinbase-keys`), so a miner that runs for a year (525,600 blocks at the 60 s target) must make and swap about 65 files. |
| DW-2248 | low | Open |  | DW-632's reason line still says "past height 721" and calls the founder checkpoints inert; the live cap is 1,440 and checkpoints are deliverable since Story 12.30 (D-231). |
| DW-2249 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2250 | low | Open |  | DW-1058 stays open in the ledger although the AGC-09 section 6 update says Story 20.25's work_not_arriving alert answers it, and DW-1136 is called resolved while its fuzz run is owed; the ledger and |
| DW-2251 | low | Open |  | Item 11 of the AGC-09 report's "open with no owner" list is recorded in section 11 as "not checked here", with no DW id and no owner. |
| DW-2252 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2253 | low | Partly open |  | DW-415's title and status line, and the AGC-09 report's line on "bans and credits in memory", say a restart forgets the comms ban; it is a column of the on-disk peer database (banned_until), as |
| DW-2012 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2013 | high | Resolved | D-858, Story 19.14 | P2Pool v4.18.1 cannot send AGC's 869-byte pair address: its merge_mining_get_aux_block request lives in a 1,024-byte buffer that silently drops an address over 763 characters, so Story 19.14 stopped at T4 (Open Question 2) and the room m... |
| DW-2014 | low | Open |  | A short public address for a pool whose node cannot hold a pre-generated window of one-time coinbase keys needs a NEW key scheme (a circuit, key and payment-statement change), and the miner-side check that the node paid the miner's own k... |
| DW-2015 | low | Open | Story 19.15 | The merge-mining port's JSON body and its key-file parser have no fuzz target (Story 19.14 waivers AGC-07.fuzz, AGC-25.fuzz). |
| DW-2016 | low | Open | Story 19.15 | P2Pool v4.18.1 reads the error of `merge_mining_get_chain_id` and `merge_mining_get_aux_block` as a STRING only, so the node's JSON-RPC error objects reach the pool operator as "an unknown error occurred"; and the 763-character label lim... |
| DW-2017 | low | Open |  | How P2Pool splits an aux chain's reward among its miners (LS-8) is still unread, so the port omits `aux_reward` and `aux_fees` (Story 19.14 Open Question 4). |
| DW-2018 | medium | Partly open |  | *Summary withheld pending a disclosure decision.* |
| DW-2019 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2020 | low | Open |  | the verify_one and verify_two fuzz targets have no run, and the coverage of plonk-verifier/src is not measured |
| DW-2021 | low | Open |  | fuzz/Cargo.lock is stale against the node (agc_node's dependency on rand 0.10.1 is missing), so `cargo check --locked` in fuzz/ fails before compiling |
| DW-2022 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2023 | low | Open |  | the reference verifier's self-check has no published known-answer value for the BN254 pairing |
| DW-2024 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2025 | low | Open |  | The C7-c node mutants are named by file and line in doc comments, so they drift as other stories edit the node before the owed hand run. |
| DW-2026 | low | Open |  | story_18_21_cost.rs asserts an absolute 10 ms budget with no release-build guard, and its slow mutant (60 extra MSMs) may survive on a fast machine. This is the same pattern as DW-811 for |
| DW-2027 | low | Open | Story 19.15 | Criterion 8's validator-level sample (through PaymentValidator) covers only the one-input shape and only the `owed` word; the two-input shape and the other words are covered at the memory KEY |
| DW-2028 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2029 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2030 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2262 | medium | Resolved | `words::pairs_forgotten_before_undone_blocks`, 2026-12-24 | A payer the wallet forgot over its idle bound because of blocks later undone was not restored, and the wallet had said that a scan from the start would not find them either. |
| DW-2263 | medium | Partly open | `words::RECEIPT_PROVES`, 2026-12-24: the words say it; the check still cannot see it | A receipt check accepts a payment whose output repeats an earlier one, though the two are one coin: a merchant relies on their own scan, never on a receipt. |
| DW-2264 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2265 | low | Open |  | With a certificate pin, the second node must present the same certificate, so a pinned wallet cannot have two independent nodes; the words offer the pin as an answer to one operator. |
| DW-2266 | low | Open |  | An `orphaned` mark on a sent payment is permanent: a fake reorganisation below its anchor holds one coin and stops `send` until `abandon`, even after the honest chain brings the anchor back. |
| DW-2267 | low | Open |  | The release and `abandon` sentences state a block's listed spend as "this wallet's (own) scan records" without the caveat that the list is the node's and the note root does not bind it. |
| DW-2254 | low | Open |  | Five expected-red scripts of Story 21.12 still carry `#[ignore]` reasons naming done stories, and CI still `--skip`s two Story 21.15 rows as KNOWN RED that are plain tests now. |
| DW-2255 | low | Open |  | `docs/design.md` section 7a item 1 states the header checks (the chain from genesis, each block's note root, the newest block's date) without saying they are skipped when the node declines headers. |
| DW-2256 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2257 | low | Open |  | The status route's same-block re-check compares the hash at the height before and after, never the hash of the kept item read between them, so a reorganisation A to B to A inside one call can answer `Other` with B's evidence. |
| DW-2258 | low | Open |  | The header-range route reads the whole kept block file on the chain host thread for each 155 B header it serves. |
| DW-2259 | low | Open |  | Pass 1 of the encrypted-outputs route loads and decodes one whole block it does not serve on every page that is not the last. |
| DW-2260 | low | Open |  | Any caller can force the status route's full block decode and body-root hash, which Story 21.20's close record says runs only on the path that would answer `Other`. |
| DW-2261 | low | Open |  | docs/design.md lines 588-596 (the named invariant that duplicate commitments collapse) still state the nullifier as H(TAG_NULLIFIER, sk, commitment) and cite circuits/payment/src/main.nr, both of |
| DW-2284 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2270 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2271 | low | Open |  | The line `send` prints on what is public says "Not public: who paid whom, the amounts paid" and leaves out the fee, the epoch, the root, a first payment's trailer and a second tuple. |
| DW-2272 | low | Open |  | A payee links every repeat payment on one pair to one payer's wallet, in counter order; no document names this. |
| DW-2273 | low | Open |  | The statement says the age is anywhere from 0 to the epoch; `owed == 0` tells age 0 from age 1 or more exactly, for any non-zero amount. |
| DW-2274 | low | Open |  | The privacy statement in docs/design.md section 7 was not re-read after the cutover: wrong fee figures, citations to deleted code, and rows that describe code Story 22.8 and Story 24.7a changed. |
| DW-2275 | low | Open |  | docs/note-encryption.md still says the pair-key format is on no live path, and two wallet comments describe the scan and the sweep as they were before. |
| DW-2276 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2277 | low | Open |  | docs/design.md's peer row and the ledger entries for L20, L22 and L23 still describe the node before Stories 22.18 and 22.19. |
| DW-2278 | low | Open |  | The block push is not shuffled: past 16 peers the same peers get each block first and the same ones are skipped, and the relay half of DW-1364 has no owner since Story 22.19 left it. |
| DW-2279 | low | Open |  | docs/design.md says "Tor left the default build"; the embedded Tor did, the Tor transport still compiles into every build and is refused only at start by main.rs. |
| DW-2280 | low | Open |  | A node that once ran over Tor and is started on tcp keeps its identity key, silently strips the onion address and announces the same node id from its clear IP. |
| DW-2281 | low | Open |  | Every handshake carries the identity signature's `updated_at` to the second, so a crawler learns when a node first signed its identity or last changed its addresses; section 7j does not say so. |
| DW-2282 | low | Open |  | DW-2279's location omits node/applications/agc_node/src/lib.rs:162 and node/integration_tests/src/base_node_process.rs:274, which its reason relies on, and its owner (a documents story) does not cover |
| DW-2283 | low | Open |  | DW-2276's remedy (a start-up check or a migration of the on-disk log4rs file) should not silently overwrite a log configuration the operator has edited. |
| DW-2032 | high | Resolved | Story 20.1, D-834, D-839 | Inbound peers take the outbound pool, and the safety floor counts them (AGC-09 report E1) |
| DW-2033 | high | Resolved | Story 20.2, D-834, D-839 | A stranger's claimed addresses became "recently seen" for nothing (AGC-09 report E2) |
| DW-2034 | high | Resolved | Story 20.5, D-834, D-839 | "Proven" was earned with a copied header and kept after failing (AGC-09 report E4) |
| DW-2035 | high | Resolved | Story 20.4, D-834, D-839 | Junk pieces counted as verified work at the sync gate (AGC-09 report E5) |
| DW-2036 | high | Resolved | Story 20.10, D-834, Story 20.26 | The gate served the larger claim first and could starve an honest peer for ever (AGC-09 report E6) |
| DW-2037 | medium | Resolved | Story 20.11, D-834, D-839 | The sync ceiling was two hours for almost every sync (AGC-09 report E7) |
| DW-2038 | medium | Resolved | Story 20.4, D-834, D-839 | A liar that hung up paid nothing (AGC-09 report E8) |
| DW-2039 | medium | Resolved | Story 20.12a, D-834, Story 20.12b | Two identities could hold both block-push slots (AGC-09 report E9) |
| DW-2040 | medium | Resolved | Story 20.13, D-834, Story 20.10 | An honest slow peer was boxed for two hours (AGC-09 report E10) |
| DW-2041 | medium | Resolved | D-834, Story 20.17, D-839 | Peer rows arrived from strangers in bulk (AGC-09 report E11) |
| DW-2042 | medium | Resolved | Story 20.17, D-834, D-839 | An honest relay could be banned for forwarding (AGC-09 report E12) |
| DW-2043 | medium | Resolved | Story 20.18, D-834, D-839 | Above 400 inbound, the reaper removed honest idle peers first (AGC-09 report E13) |
| DW-2044 | low | Open |  | V12.5e-1: `is_signed` is free, so a signed flood that crosses the dedup ceiling evicts every unexpired unsigned entry, which can then be replayed as new |
| DW-2045 | medium | Resolved |  | Unfinished handshakes of strangers could take every handshake slot of the peer request server. A quarter is now kept for peers the node chose, and one network holds at most a quarter of the rest. |
| DW-2268 | medium | Resolved | `MAX_SIGNER_ENTRIES`, 2026-12-24 | The flood metrics kept one entry for every signer a peer relayed, for an hour, so the table grew with an attacker's keys and not with connections. |
| DW-2269 | low | Open |  | V20.6-3: a length header that arrives with the end of the previous frame holds a messaging session for ever and makes the codec reserve the declared size |
| DW-2031 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2046 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2047 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2048 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2049 | low | Open |  | testnet/scripts/test_up_hostplan.py is run by no CI job and no local-CI path, so DW-2191's up.sh cases are guarded only by hand runs (pre-existing: the file has been outside CI since before this |
| DW-2050 | low | Open |  | Neither tool checks that the template's chain sits on this build's genesis: at height 1 stamps_of_headers takes this build's genesis stamp with no prev_hash check, and check_template_hash cannot see a |
| DW-2051 | low | Open |  | Two source-scan guards are red on `main` before Story 19.3, from other stories' test files: `agc_state_is_reachable_from_no_live_path` (validation/payment/tests/story_18_21.rs) and `agc_service_is_reachable_from_no_live_path` (agc_state/... |
| DW-2052 | low | Open |  | `story_14_12_a_change_of_one_proof_byte_is_a_miss` is red on `main` before Story 19.3: flipping byte 0 of the committed `valid_at_floor` proof is refused before the verifier runs, so `verified` does not move. |
| DW-2053 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2054 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2055 | low | Open |  | Owed run (Story 19.3): `story_18_15` under `--features supply-check` has not run on Story 19.3's re-pinned `PINNED_TIP_AND_ROOT`. |
| DW-2056 | medium | Resolved | Story 19.3 | Owed run (Story 19.3): the Story 19.12 TestNet floor fixture still carries the pre-19.3 genesis; three `story_19_12_` tests are red on its genesis gate until it is remade. |
| DW-2057 | low | Open |  | The raw LWMA `DifficultyAdjustment::get_difficulty` computes an UNCAPPED target; only `capped_base` and tests call it today, but a future caller would bypass Story 19.3's rise cap (Heiko, 19.3 read). |
| DW-2058 | low | Open |  | Under constant hashrate the rise cap clips only upward moves, so the mean block lands a little under 60 s (the lab's RESULTS.md:1021 shows 59.8 to 59.9 s on some lines): a small permanent issuance speed-up that no test bounds (Vikram V19... |
| DW-2059 | low | Open |  | `min_pow_difficulty` is clamped AFTER the rise cap, so a network that ever schedules a higher minimum at some height would jump past 1.010 there; every AGC network has one entry today (Vikram V19.3-4). |
| DW-2060 | low | Open |  | `story_17_8_treasury_script_replay` takes about 4,700 to 4,900 s alone on server, four times its 1,163 s of the 2026-11-27 timings file; the slowdown is NOT Story 19.3's (measured both sides) and came in between 2026-11-27 and 9bdcaa8e. |
| DW-2061 | low | Resolved | D-918 | `circuits/plonk/check.sh --all` (Story 18.20's mutant run, rule (2)) exits 1: two settled one-input survivors, "range check on K removed" and "k <= 2^65 (the bound weakened)", are red in `TestStory1820EveryHintKindRefusesADishonestAnswer... |
| DW-2062 | low | Open |  | An unknown coinbase output tag RETURNS EARLY, so any malformed tail after it (trailing bytes, a later output, the re-encode, the merkle root, the aux tag) is refused WITHOUT a ban; no test pins how wide that escape is (Heiko; Vikram V19.... |
| DW-2063 | low | Open |  | DW-2293's guard covers only a v1 schedule: an entry that schedules RandomX v2 and names a first major version of 17 or more would refuse every honest version-16 header, and nothing refuses or records that (Heiko). |
| DW-2064 | low | Open |  | `agc_attack.past_cap_depths` says its loser depth (MAX_REWIND_DEPTH + ROOT_WINDOW_LEN / 2) stays "inside the retention floor, so the documented `--repair-agc-state` can still reach the fork"; the node's repair floor is `RootWindow::rewin... |
| DW-2075 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2076 | medium | Resolved | D-924, Story 4.6 | The pinned P2Pool (v4.18.1) refuses every private Monero chain: regtest is "monerod is on invalid", a private testnet or stagenet from genesis hangs it before RandomX; only a get_info network-flag relay gets the unmodified P2Pool to mine... |
| DW-2077 | low | Open |  | When P2Pool is given an address over 763 characters, neither program tells its operator why mining AGC stopped: P2Pool logs "merge_mining_get_aux_block RPC call failed: an unknown error occurred" and the node refuses at debug level only. |
| DW-2285 | low | Resolved |  | wallet/tests/plonk.rs feeds agc_prover an `sk` ABOVE p and expects `witness_unsatisfied`; since Story 18.22's strict reader it is `witness_malformed`, so the test goes red until its sentinel is a value below p. |
| DW-2286 | medium | Resolved |  | wallet/tests/plonk.rs part (1) feeds agc_prover an sk above p and expects exit 23; the strict reader now answers exit 22, so the test goes red until its sentinel is below p. |
| DW-2287 | low | Open |  | The pre-scan judges each key and number after JSON unescaping, so "\u0031000" and "1000" (and the key "f\u0065e" and "fee") are both read; the raw text of one witness is not unique. |
| DW-2288 | medium | Resolved | D-917 | The wallet's one-socket-module guard is red: Story 21.24b named `hyper-util` in the manifest and Story 21.23's `twonodes.rs` resolves host names (`std::net::ToSocketAddrs`) and parses with `tonic` outside `grpc.rs`. |
| DW-2289 | low | Resolved | D-917 | After a reorganisation that drops and re-mines a handshake, the payee learns the same pair again under a NEW pair id (`next_pair` never goes back), so `story_24_7_a_handshake_seen_twice_changes_nothing` is red. |
| DW-2290 | low | Open |  | The second-node check and the connection resolve a node's name separately, so a resolver that answers differently the second time can show "Different" and then dial one host. |
| DW-2291 | low | Resolved | D-917 | The second-node classifier treated `*.localhost` and `localhost.` as loopback and assumed port 443 for `https`, where the transport rewrites only the exact `localhost` and refuses an `https` address without a port. |
| DW-2292 | low | Resolved | Story 19.9 | The unknown-version warning set (8 slots, never forgets) can be filled by a peer with headers that pass the cheap merge-mining checks but carry no work, so a real future Monero version would then not |
| DW-2293 | low | Resolved | Story 19.9 | Nothing refuses a consensus entry that names a RandomX v2 Monero version at or below MONERO_MAJOR_VERSION_KNOWN_MAX (16) while scheduling RandomX v1; such an entry would refuse every honest header (without a ban). |
| DW-2294 | low | Open |  | Where a consensus entry names a Monero version number, a header carrying the wrong version and a malformed tail is refused without a ban ahead of the trailing-bytes and canonical checks, so one peer can send it forever at one parse each. |
| DW-2295 | low | Open |  | The genesis manifest renders consensus entry 0 only, so a later entry's fields (the named Monero version, `pow_variant`) move no digest: two builds that differ only in a later entry share G and split at that entry's height. |
| DW-2296 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2297 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2298 | low | Open |  | No runtime refusal of a ConsensusConstants entry with one of the three merge-mining flags false; only the guard test pins the shipped entries. |
| DW-2299 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2300 | medium | Resolved |  | (Hoisted as DW-2299, 2026-12-11.) The leg pair-restore (Story 24.7b, commit 9988b7de) is a sub-command of testnet/scripts/agc_live.py with no entry in liveness.LEG_SKIPS and no @ends_on_liveness |
| DW-2301 | low | Open |  | `check_privacy_figures.py` checks only the privacy statement's section, so a figure quoted in the K-2 block or the I-7 row of `docs/design.md` is unchecked. |
| DW-2302 | low | Resolved | Story 21.32 | `wallet/README.md:23` says the wallet "refuses two that are one machine"; the code only says so and refuses the same endpoint (`wallet/src/twonodes.rs:58-66`, `wallet/src/words.rs:995`). |
| DW-2303 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2304 | low | Open |  | `epics.md` Stories 6.7 and 6.8 are stale: 6.7 says 32-byte keys (hybrid keys are 64 B since Epic 23) and repeats the re-key drill; 6.8 says the stub signs "stage syncs" and publishes removal reasons, while the contract (Story 16.19) has ... |
| DW-2305 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2306 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2307 | low | Open |  | server's RAM is written as 14 GB in Story 4.8's records and as 32 GB or more in Story 19.17b's spec; `free -g` on 2026-12-11 shows 14 GB. |
| DW-2308 | medium | Resolved | Story 19.21 | Monero's real lead time before a fork that changes the proof of work or the formats is recorded nowhere in the repository. |
| DW-2309 | low | Open |  | TestNet's city re-key switch is read from `rekey-state`, not observed, when Story 6.8 closes; someone must observe it when TestNet reaches the switch epoch. |
| DW-2310 | low | Open |  | A random rehearsal table renamed by hand into the joined city table carries no marker, so only the founder's paper hashes would catch a rehearsal table used as a real one. |
| DW-2311 | medium | Resolved | Story 22.30 | testnet/scripts/check_privacy_figures.py reads only the privacy statement, so the figures of the new K-2 amendment and I-7 paragraph are checked by no script. |
| DW-2312 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2313 | low | Partly open |  | Nothing puts the room's K-2 and I-7 amendment on the founder's own page, though D-923 says the founder may reverse it before Story 1.12. |
| DW-2192 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2193 | low | Open |  | A founder checkpoint for a block the wallet scanned before it held the checkpoint is unchecked unless that block is still inside the reorg window. |
| DW-2194 | low | Open |  | The founder key set is compiled into the wallet as copies of the node's constants, held equal by a test that reads the node's source. |
| DW-2195 | low | Open |  | The wallet asks the founder checkpoint route of one node (and of the second only with `--second-node`); two nodes serving different checkpoints is said, never adjudicated. |
| DW-2314 | low | Open |  | The sidecar's unsigned fields (the binding byte, taken_at_tip and the 32-byte conflict trailer) are not authenticated, so a local user who can write the wallet's directory can inject a fake conflict |
| DW-2315 | low | Open |  | The record keeps ONE checkpoint, so a newer binding checkpoint for a block above the wallet's scanned tip replaces an older one the wallet has scanned past, and a node's fork below the older one is |
| DW-2316 | low | Open |  | No node-level test builds width windows with the long median at the floor and the short median at proof A's or the placeholder's smallest median and checks the block is refused, which is the property |
| DW-2317 | low | Partly open |  | docs/fees.md section 1 rows C8, C9 and C10 still quote the 300,000 B floor and the 2^29 B ceiling (27,230 B and 2^25 B in the code since Stories 14.8 and 1.25). |
| DW-2320 | medium | Resolved |  | The spec's step 2 run (xmrig -t 4 fast, the server alone) and T7 (Vikram's read of the record) are owed to the orchestrator. |
| DW-2321 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2322 | low | Open |  | p2pool_real.sh robustness: it deletes step<N>/ before a run (an early death leaves no record until git restores it), a monerod that does not answer in one rung dies the whole run instead of recording |
| DW-2323 | low | Open |  | The README's "also a Monero block" split is paired by log timing (5 ms) and the monerod headers file is loaded but not used to cross-check Monero acceptances; the node's own tip difficulty is not |
| DW-2324 | medium | Partly open |  | *Summary withheld pending a disclosure decision.* |
| DW-2325 | medium | Partly open |  | *Summary withheld pending a disclosure decision.* |
| DW-2326 | low | Open |  | The label-agreement check reads whether a manifest label contains the word PLACEHOLDER (case-insensitive), so a real status text that quotes the word reads as stale. |
| DW-2327 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2328 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2329 | low | Open |  | The city placeholder test is per index (row i against SHA-256(label \|\| i)), and only one Foundation signer is reported. |
| DW-2330 | low | Partly open |  | The Python judge keeps its own copy of the city count (28414) instead of taking it from the writer or from phase1_math::CITY_COUNT. |
| DW-2331 | low | Open |  | The release check's real-block step tests the `monero` crate's block decoder only: AGC's own coinbase output decoder (`decode_coinbase_outputs`, which refuses an unknown output target tag) is private to the node crate, so a real Monero b... |
| DW-2332 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2333 | low | Open |  | The file:line citations in docs/operations/monero-p2pool-change-procedure.md are checked only by regex form; nothing checks that each cited line still holds the symbol named, so they will drift silently. |
| DW-2334 | low | Open |  | No rehearsal of the procedure, no scheduler for the weekly check and no alert on a RED or NOT RUN verdict exist; the clock's estimates stay unconfirmed until a first rehearsal is scheduled. |
| DW-2335 | low | Open |  | The lead-time sample behind L (18 days) starts at the 2019 fork; Monero's 2018-2019 forks (v0.12 to v0.14) are not read, so L may overstate the shortest notice Monero has given. |
| DW-2336 | low | Open |  | The procedure's own pin rule (a pin more than one release behind is flagged) already fires for monerod (v0.18.5.1 pinned against a newer v0.18.5.x), and nothing is filed for it. |
| DW-2337 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2338 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2339 | low | Open |  | For a REAL MainNet store the passphrase is read (and Argon2 run) before the --passphrase-fd / --i-am-offline-anyway refusal fires, because the kind is sealed inside the store; --i-am-offline-anyway on |
| DW-2340 | low | Open |  | The throwaway-master release-binary grep matches 32 contiguous 0x11 bytes or 64 hex 1s, which the compiler may not emit contiguously for a [0x11u8; 32]; the positive control proves grep finds a |
| DW-2341 | low | Open |  | The version-3 seed-store refusal in authority_sign.rs read_hybrid_key_with (a signing command given a seed store) has no test that asserts its message; deleting the branch leaves the refusal in place |
| DW-2342 | low | Open |  | city-derive accepts a city key-store passphrase equal to the seed store's passphrase, which would let the city open the seed store that derives every city's key. |
| DW-2343 | low | Partly open |  | A REAL secret store written outside Resources/ and Public_keys/ under a name that is not *.seedstore is not gitignored, and check_output imposes no naming rule on real secrets. |
| DW-2344 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2345 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2346 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2347 | high | Resolved | Story 20.15c, D-927 | A fresh ten-node localnet forms no mesh at 9fb42e5d: the seed serves an empty peer list and each node drops its only connection, so blocks reach nobody (five ten-node legs red three times each) |
| DW-2348 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2349 | low | Open |  | The circuit census rewrites the header of two tracked files with the commit it ran at, so every whole run that includes it is recorded as a DIRTY tree |
| DW-2350 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2351 | low | Open |  | The prune leg is flaky on the liveness check L4: one `sync.no_work_box` warning on node 9 turned a passing leg red once |
| DW-2352 | low | Open |  | SeedStrap drops the seed on an empty peer list even when the seed is the node's only connection (inherited Tari); Ege would keep it until the node has its minimum connections |
| DW-2353 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2354 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2355 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2356 | low | Resolved |  | Story 21.31 named the wallet's two founder-checkpoint messages `AgcFounderCheckpointRequest/Response`, not the proto's `GetAgcFounderCheckpointRequest/Response`, so DW-270's drift test is red |
| DW-2078 | low | Open |  | A literal private address of an admitted peer is still dialled on a production configuration: selection filters per address, but the loaded peer carries every address and the dial policy does not check literal IPs |
| DW-2079 | low | Open |  | A configured marker never expires, and a DNS seed's answer is a configured address: whoever controls the seed domain can name private addresses that the tables admit, and the marker stays in the peer database after the operator removes t... |
| DW-2080 | low | Open |  | A configured seed this node has never reached can be left out of the tables' load on a database of more than 5,000 admitted peers |
| DW-2357 | low | Open |  | A peer already in the tables when the operator names it as a seed (add-peer at run time) keeps its old range and source and gets no seed slot until the node restarts. |
| DW-2358 | low | Open |  | The console command test-peer-liveness also creates a Config-source address, so an address typed into it is admitted like a configured seed, which neither D-927 nor its addendum names. |
| DW-2359 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2360 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2361 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
| DW-2362 | medium | Open |  | *Summary withheld pending a disclosure decision.* |
