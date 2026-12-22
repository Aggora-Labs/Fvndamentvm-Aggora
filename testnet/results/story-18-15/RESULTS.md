# Story 18.15: the supply check, measured (2026-11-23, server, the slowest machine, D-823)

Feature `supply-check` of `tari_core` (off in every default, workspace and release profile; honoured on LocalNet and TestNet, refused on MainNet by
`agc_selector::check_start_network` before a database opens).

## Cost per block

Command (run from `node/base_layer/core`, `CARGO_BUILD_JOBS=4`, `TMPDIR=~/scratch-tmp`, nothing else running):

    cargo test --release --lib --no-default-features [--features supply-check] supply_check_cost -- --ignored --nocapture --test-threads=1

The same chain both ways: 4 warm-up blocks, then 300 blocks of four payments each; the time is `apply_block` alone (building excluded); the full
check (the held fold) ran on every block of the feature-on run (the test asserts it).

| feature | runs, per block (us) |
|---|---|
| off | 23,051 / 22,986 / 23,048 |
| on  | 22,796 / 22,513 / 22,705 / 22,979 |

The difference (about 0 to 2 percent either way) is inside the run-to-run noise of a fixture whose validator is a model, not the PLONK verifier: the
check adds a fold step (hashing-free arithmetic over the block's lists) and one counter read per credited city, microseconds against the
~23 ms the block costs here. No load claim is made (the waiver `AGC-21.two_host_load`).

## What the check covers, and its honest limits

* Always: the block's reward from the parent's recorded `generated_after`; each credited city's counter rose by exactly `audit::re_add` of the block
  (a forged counter stops the node at that height, quantity `city counter`, with the city id); the sum of the Foundation's public notes.
* While a held `PoolFold` exists (the node applied every block since height 1 in this run): the coinbase amount, the whole public-note total (releases
  included) and the pool total, all by Story 18.14's `PoolFold::step_facts`. A rewind, a reload (after any failed block or a stop) drops the fold; a node
  that did not start at height 0 never holds one. Without it the coinbase amount is NOT compared (DW-1157).
* Not checked: a release's tranche and an award row's progress (the state's own award table; only the fold's re-derivation of a release's `due`
  is compared, when the fold is held).
* A stop is the named `AgcStateError::SupplyDifference { height, quantity, city, re_derived, recorded }`; the block's batch is never committed, it is
  not on the bad-block list, and the node's fatal signal fires (exit code 115, no durable poison): a restart finds the parent as the tip and
  checks the same block again.
