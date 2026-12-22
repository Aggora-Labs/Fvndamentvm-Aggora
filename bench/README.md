# Measurements

Each directory answers one question with code you can run again. The documents cite these results, so a number in `docs/` should trace back to a file here or in [`../testnet/results/`](../testnet/results/).

| Directory | Question |
|---|---|
| `block_timing/` | How do short blocks behave under merge-mining? |
| `difficulty_lab/` | How does the node's real difficulty rule react to attacks and to miners who come and go? |
| `fee_model/` | What does it cost to fill blocks on purpose? |
| `hobby_node_sizing/` | What does a home node need? |
| `hybrid-verify/` | How long does a hybrid post-quantum signature take to verify? |
| `linkage_observer/`, `social_colluder/`, `owed_age_pinning/` | What can an observer link from public data? |
| `note_encryption/` | What does scanning cost a wallet? |
| `note_merge_pricing/` | What does it cost to merge many small notes? |
| `note_tree_depth/` | How deep should the note tree be? |
| `plonk_spike/` | How small and fast is a PLONK payment? |
| `pq-migration-proof/` | How large is a hash-based migration proof? |
| `randomx_verify/` | What does checking proof of work cost? |
| `throughput_gate/` | How many payments a second can a node validate? |
| `traffic_profiles/` | What do nodes send each other? |

Measurements of systems AGC does not use are in [`../archive/experiments/`](../archive/experiments/README.md).

## Adding a measurement

Include a README with the question, the hardware, the versions, the command and the result. State what the result does *not* show. Commit the raw output if it is small. Correct old results with a dated note; do not overwrite them.
