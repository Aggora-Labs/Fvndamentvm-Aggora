# Testing

Test what you changed, by name, while you work. Run the whole suite of a crate when you change consensus or circuit code. CI runs the rest.

## Commands

Each component is its own cargo workspace, so run cargo inside its directory.

| You changed | Run |
|---|---|
| Documents | `make check` |
| `reference/phase1-math/` | `make test-math` |
| `constants/`, `poseidon2/`, `plonk-verifier/` | `make test-crypto` |
| `wallet/` | `make test-wallet`, or one file: `cd wallet && cargo test --release --locked --test scan` |
| `node/` | One test: `cd node && cargo test --release --locked -p tari_core --lib <name> -- --test-threads=1`. For `tari_comms` add `--features rpc`: without it, the tests of the request server are left out and nothing says so |
| `circuits/plonk/` | `GOTOOLCHAIN=local GOFLAGS=-mod=vendor bash circuits/plonk/check.sh` |
| `fuzz/`, or any decoder | `make test-fuzz` |
| `genesis/`, `Resources/` | `bash genesis/build.sh --no-vk --no-toolchain-check` |
| `toolchain/` | `make test-toolchain` |
| The network code | A leg on the private network: [`../operations/private-testnet.md`](../operations/private-testnet.md) |

**Notes**

- The network suites open many files: `tari_comms_dht` needs about 1,500 with eight test threads, and most systems allow 1,024. If a test says "unable to open database file" or "Too many open files", run `ulimit -n 8192` first in the same shell.
- The genesis and roster checks need Python's `cryptography` package: `python3 -m pip install cryptography==46.0.5`.
- The node's tests share fixtures, so they need `--test-threads=1`. To run a whole crate faster, `python3 toolchain/test_shards.py <output dir>` splits it into four processes.
- Tests that make proofs need the prover and its setup files. In CI they run in the `prover` job.
- A few tests are marked `#[ignore = "red: ..."]`. They reproduce known, open problems. Fixing one means removing its `#[ignore]`.
- On a machine with 16 GB of RAM or less, limit cargo to `-j 4`.

## What a good test looks like

- It fails without your change. Say in the pull request that you checked.
- Its name states the rule it protects.
- For a validity rule, it covers the last accepted value and the first refused one.
- For a decoder, it covers truncated input, wrong lengths, trailing bytes and out-of-range values. Add the input to the fuzz seeds too.

## Golden files

Some tests compare against committed bytes: the `k` table, the verification keys, the genesis manifests and the hash vectors. If one of those fails, assume your change is wrong. Never update the expected value to make the test pass; a change there needs an accepted proposal.

## Mutation tests

`circuits/plonk/check.sh --all`, `plonk-verifier/mutants.py`, `node/scripts/constants_coupling_mutants.py` and `wallet/scripts/wallet_mutants.py` break the code on purpose and check that a test notices. They take from an hour to several hours and run in the manual `assurance` job. A passing run is evidence about the tests, not about soundness.
