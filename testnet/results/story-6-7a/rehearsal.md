# Story 6.7a: the software rehearsal of the city key ceremony

**Status: OWED to the server's run (D-838: the laptop built the tool and ran no test and no rehearsal).** This file is the place of the measured record.

The orchestrator runs, once, on the story's commit, on the server (`-j 4`, `free -g` first):

    testnet/scripts/city_ceremony_rehearsal.sh --record testnet/results/story-6-7a/rehearsal-run.md

and replaces this file's body with the run's record: the commit, the sha256 of `agc_sign`, the cores, each range's derivation time and the whole wall time,
the joined table's hash line, every refusal's first line, and "the seeds were rehearsal seeds made in a scratch directory and deleted". Its acceptance is that
the record names the commit and the binary's sha256. The rehearsal's own tables come from random seeds and are not listed. The whole-table hashes of the PUBLISHED practice master, still owed to
`Resources/throwaway-city-tables.sha256`, are printed by `cargo run --release --locked -p agc_node --example throwaway_city_table_hashes` (Story 26.4).
