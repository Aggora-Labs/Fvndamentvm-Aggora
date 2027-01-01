# Toolchain

Pinned versions, repository checks and git hooks. Measurements, verification keys and the genesis were produced with the versions in [`pins.env`](pins.env).

| File | Purpose |
|---|---|
| `pins.env` | Every pinned version and hash: Rust, Go, gnark, the public setup files, the prover, the verification keys, Tari, `monerod`, P2Pool |
| `check.sh` | Compares what is installed with the pins; exits with an error on any difference |
| `consensus_paths.txt` | The files whose change can split the chain |
| `commit_ruling.py`, `hooks/commit-msg` | Refuse a commit that touches those files without naming an `AIP-`, `D-` or `DW-` id. CI checks it again |
| `install_hooks.sh` | Installs the hook (`make setup`) |
| `check_docs.py` | Checks links and headings in the documents |
| `check_ci_pins.py` | Checks that every GitHub Action is pinned by commit hash |
| `check_reachability.py` | Applies the reachability guards of `tari_core`'s tests to all of `node/` without a build. It reads their needles and allowlists from the Rust source |
| `audit_trees.txt` | Which dependency trees the advisory check covers |
| `check_assurance_inputs.sh` | Fails early when the mutation suites lack an input |
| `test_shards.py` | Runs one crate's tests in several processes, and with `--machine 2/3` on several machines. Every test runs exactly once |
| `update_timings.py` | Brings `testnet/results/test-speed/*-timings.json` up to date from the log of a full run. Those times decide what a quick run leaves out and how tests are spread over machines |
| `trace_ignition.sh` | Compares the pinned setup file with its published source |
| `release_build.sh` | Builds the release files the same way on every machine, in the image and packages [`release.env`](release.env) pins (`release_inside.sh` is the part that runs in the container). See [verify a build](../docs/operations/verify-a-build.md) |
| `release_smoke.sh` | Tries the release archive on a clean Ubuntu system without Rust or Go |
| `release_compare.py` | Compares two release builds and says which bytes differ |

## Changing a pin

Update `pins.env`, run every check that depends on it, and explain the change in the pull request. A new version of Go, gnark or the setup files is a change to the proving system: it needs an [improvement proposal](../proposals/README.md), and the circuits count as unreviewed again.

The proving key and the setup files are not in the repository. [`../circuits/plonk/README.md`](../circuits/plonk/README.md) explains how to rebuild them byte for byte.
