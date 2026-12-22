# agc_node

The AggoraCoin full node. `[CANDIDATE]`: not audited.

It is a fork of [Tari](https://github.com/tari-project/tari) v6.0.0; the exact commit is `TARI_COMMIT` in [`../toolchain/pins.env`](../toolchain/pins.env). AGC replaced Tari's transaction model, block format and validation, and kept most of its networking, storage and merge-mining code. Crates AGC does not build, such as Tari's wallets, are not included. Crate names such as `tari_core` were kept so that fixes from Tari are easier to apply.

## Where things are

| Path | What it holds |
|---|---|
| `applications/agc_node/` | The node, plus `agc_miner`, `agc_sign`, `agc_checkpoint`, `agc_digest` and `agc_supply_audit` |
| `base_layer/core/src/blocks/agc_block/` | AGC's block, header and body |
| `base_layer/core/src/validation/payment/` | Payment validation |
| `base_layer/core/src/chain_storage/` | State: note tree, nullifiers, cities, awards, the Foundation, terms |
| `base_layer/core/src/mempool/` | The mempool |
| `comms/` | Peer-to-peer networking (mostly Tari's) |
| `infrastructure/`, `hashing/`, `common*/` | Supporting crates (mostly Tari's) |

## Build and test

```bash
cd node
cargo build --release --locked -p agc_node -j 4
cargo test  --release --locked -p agc_node --lib <name> -- --test-threads=1
```

See [getting started](../docs/getting-started.md) for the packages you need, and [testing](../docs/contributing/testing.md) for running whole crates.

## Working on this tree

- Many files here are consensus paths; check [`../toolchain/consensus_paths.txt`](../toolchain/consensus_paths.txt) before you edit.
- Keep changes to inherited files small, so that they can still be compared with Tari.
- Report security problems to AGC ([`../SECURITY.md`](../SECURITY.md)), even in inherited code.

BSD 3-Clause; Tari's copyright is in [`LICENSE`](LICENSE).
