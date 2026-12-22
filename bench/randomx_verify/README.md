# `bench/randomx_verify/`: what one RandomX verify costs, cold (Story 16.29, D-823)

The time budgets of the node (`ZERO_WORK_LIMIT`, `HEADER_GATE_CHUNK`, `TIP_TIMEOUT`, ...) are tested against the work they bound, in
`node/applications/agc_node/src/time_budgets.rs`. That work includes one RandomX light-mode verify, and this directory is where its cost is measured,
so the number in the code (`MEASURED_RX_*`) is a committed measurement and not a remembered one.

## Re-run (one command)

```bash
cd node && cargo build --release -p tari_core --example randomx_verify_bench && ./target/release/examples/randomx_verify_bench   # add --n 400 for more
# on the server (server) there is no LIBRARY_PATH; on the main machine: LIBRARY_PATH=$HOME/miniconda3/lib
```

It builds a FRESH `RandomXFactory` per profile (nothing cached), builds a VM on 5 distinct seeds, then hashes N (at least 200) DISTINCT 76 B inputs, and prints
one `RX ...` line per profile: `jit` (the recommended flags) and `nojit` (`FLAG_DEFAULT`, the slowest supported profile). Run it on a quiet machine
(no build, no node): a loaded machine only makes it slower. `node/scripts/time_budget_drift.py` runs it and compares it to the pins.

## Results

One file per machine in `results/`, naming the commit, the CPU, the flags and N.

| machine | profile | VM build p99 | hash median | hash p99 |
|---|---|---|---|---|
| server (i7-8700) | no JIT (`FLAG_DEFAULT`) | 0.55 s | 253 ms | 283 ms (worst p99 of three runs; 266-283 ms) |
| server (i7-8700) | JIT | 0.36 s | 12.0 ms | 12.9 ms |
| main machine | | | | **NOT YET MEASURED**: the server cannot reach it; run the command above there and commit `results/main-<date>.txt` |

Story 12.27's figures (21 ms JIT, 121 ms no JIT, from a directory never committed) were about half of the no-JIT figure here on this server's CPU.
The pin is the SLOWER machine's p99 once both are in; until the main machine's file exists the pin is server's, and the page of the story says so.

## Committed fixtures of the verifier (Story 19.12, D-834, F10) `[CANDIDATE]`

Until Story 19.12 every test header of the merge-mining path was made on toy work. These fixtures put real RandomX, a real `monerod` template and P2Pool's
own tag code under AGC's header check. Nothing here clears I-9. **One header at the floor proves the PATH, not the network**: it shows that these bytes pass AGC's
verifier; it says nothing about how miners other than this one behave, or about propagation.

| deliverable | what it is | the command that made it | what it proves | what it does not |
|---|---|---|---|---|
| A. RandomX vectors | `node/base_layer/core/tests/data/story_19_12/randomx_vectors.tsv`: the six published vectors of RandomX's own `tests.cpp` ("Hash test 1a-1f", from the RandomX tree vendored by `randomx-rs` 1.6.0, source and sha256 in the file's header) and the two REAL Monero blocks the tree already carries (mainnet block 2375600, stagenet block 672576; their blobs were rebuilt from the tests' own fields; the mainnet one by `testnet/tools/story_19_12_rebuild_mainnet_blob.py`) | written by hand from the sources named in the file; `SHA256SUMS` commits the file | `story_19_12_every_vector_hashes_identically_under_each_flag_set` hashes every row under the recommended flags (JIT, hardware AES), without JIT, without hardware AES (software AES) and with `FLAG_DEFAULT`, each leg built directly with `RandomXCache::new` and `RandomXVM::new` (no silent fallback to `FLAG_DEFAULT`, which the node's factory does), and compares to the published value; on a host whose recommended flags lack JIT or hardware AES it fails saying it cannot show the claim | no full-memory (2 GB dataset) mode: light mode only |
| B. P2Pool pinned, and its tag code | `toolchain/pins.env` (`P2POOL_*`: v4.18.1, commit `abc83359...`, the archive's sha256, a digest of the files the driver compiles; P2Pool's binary is NOT reproducible bit for bit, so only the SOURCE is pinned), `testnet/scripts/fetch_p2pool.sh` (re-checks the pin on every use, also for a `P2POOL=` you supply), `testnet/tools/p2pool_mm_driver/` (an 88-line driver that calls P2Pool's own `find_aux_nonce`, `get_aux_slot`, `merkle_hash_full_tree`, `get_merkle_proof`, `get_root_from_proof`, `verify_merkle_proof` and `PoolBlock::encode_merkle_tree_data`, and writes the extra field as `BlockTemplate::create_miner_tx` does; the binary built on server on 2026-12-09 had sha256 `808ef87e7e38a6217e607738c86b07c20ab3be15fb4617a002a4d53d7b611efb`, an OBSERVED hash, not a pin: the build is not reproducible) | `testnet/tools/p2pool_mm_driver/build.sh` (g++, about 10 s; no cmake: the whole of P2Pool is not built, only its merge-mining files; SHA-256 is the system libcrypto's through a one-line header shim, because P2Pool takes it from BoringSSL) | the fixture's tag and aux proof were made by P2Pool's code, not AGC's (F10: AGC's library ignores the tag's size byte) | the P2Pool side chain is a stand-in: the aux tree's second leaf is a made-up side chain block id; no P2Pool node ran |
| C. the floor header | `floor_block.bin` (AGC block 1 on the TestNet genesis, its proof carrying a real Monero coinbase with the P2Pool tag and five real transactions), `monero_template.json` (the real daemon's `get_block_template` and the mempool it came from), `p2pool_driver_output.txt`, `manifest.json` (the genesis id it names, the nonce, the difficulty achieved, the command, the pins), `SHA256SUMS` | `testnet/scripts/make_floor_fixture.sh` (a pinned `monerod` regtest at fixed difficulty 1 and the wallet RPC of the same tarball make five real transfers; the generator `write_the_story_19_12_floor_fixture` in `agc_node` runs Story 19.11's solver, light mode, to 60,000. The solve is a random draw: the committed run took 1,535 s (276,577 hashes, about 4.6 times the expected 60,000, 6 threads on a loaded i7-8700); allow 5 to 45 minutes plus the builds) | `story_19_12_a_header_mined_at_testnets_floor_goes_through_apply_block` (accepted at TestNet constants, clock planted by 19.7's hook) and `story_19_12_the_same_header_with_one_bit_of_the_nonce_changed_is_refused_below_the_target` (bit 0 of the Monero nonce flipped: `AchievedDifficultyTooLow`) | the Monero block is a regtest block at difficulty 1 (its own proof of work is not checked by AGC); the header is made once, so it shows nothing of the distribution of hash times or of the retarget |

The fixture NAMES the TestNet genesis id (its block sits on it and its tag commits to it): when the genesis moves, `story_19_12_the_fixture_is_whole_and_names_what_it_is` fails by name and the one command that remakes it is `testnet/scripts/make_floor_fixture.sh` (5 to 45 minutes; a random draw). Make it after the last genesis move before the freeze.
