<p align="center">
  <img src="docs/assets/aggoracoin-logo.png" alt="The AggoraCoin logo: a gold A whose crossbar closes a white ring into a G, with two strokes above and below, on dark blue" width="220">
</p>

# AggoraCoin (AGC)

**A private payment currency whose idle value funds the cities its holders choose.**

AGC runs on its own proof-of-work chain, merge-mined with Monero. A coin that is held loses 0.5% a month. What it loses is not burned and does not go to an operator: it is credited to a city that the holder picks from a frozen roster of 28,414 cities. Cities pay people for work, in stages, from that balance.

> **Status: research-grade, before genesis.** There is no mainnet and no public testnet. Nothing here has been externally audited, and the project's own rule (invariant I-9) forbids a mainnet launch without external cryptographic review. Coins on any test network are worthless. Do not use this software to protect anything of value.

## What makes it different

| | |
|---|---|
| **Demurrage** | Held coins decay by 995/1000 per monthly epoch, in exact integer arithmetic. The decay funds the holder's chosen city. |
| **Private payments** | Sender, receiver and amount are hidden by a zero-knowledge proof (PLONK on gnark). A repeat payment is 751 bytes; every node verifies every proof. The city, the decay owed and the fee are public. |
| **City funding** | Each roster city also receives a yearly deposit, fixed at genesis. A city holds no coins: it has public counters, and coins are minted when it pays for work. |
| **No operator** | No bridge, no oracle, no third party that sees or re-proves a payment. Every cost is paid in AGC. |
| **Stated plainly** | There is no premine. There *is* a Foundation, which works between the cities as the United Nations works between countries: propagation of AGC, financial help and crisis management. It receives 3,000,000 newly minted AGC a year. It is meant to be directed by many people; at launch the founder holds its one key. See [section 5.4 of the white paper](docs/whitepaper.md#54-mechanism-4-the-foundation) and the rules in [`docs/mechanisms.md`](docs/mechanisms.md) §6. |

Constants are quoted here for orientation. They are defined only in [`docs/mechanisms.md`](docs/mechanisms.md) §2.

## Start here

| I want to... | Go to |
|---|---|
| Understand the system in 15 minutes | [`docs/architecture.md`](docs/architecture.md) |
| Build it and run a local network | [`docs/getting-started.md`](docs/getting-started.md) |
| Contribute | [`CONTRIBUTING.md`](CONTRIBUTING.md) |
| Read the specification | [`docs/mechanisms.md`](docs/mechanisms.md) (normative), [`docs/design.md`](docs/design.md) (authority for everything else) |
| Read the white paper | [`docs/whitepaper.md`](docs/whitepaper.md) |
| Suggest a protocol change | [`proposals/`](proposals/README.md) |
| See what was tried and rejected | [`archive/`](archive/README.md) |
| Report a vulnerability | [`SECURITY.md`](SECURITY.md) (privately, please) |
| See what is left before launch | [`ROADMAP.md`](ROADMAP.md) |

## Repository layout

```
node/              The full node, a fork of Tari v6.0.0 (Rust)
wallet/            agc-wallet, the command-line wallet (Rust)
circuits/plonk/    The payment circuits and prover (Go, gnark)
plonk-verifier/    The proof verifier compiled into the node (Rust)
poseidon2/         The shared hash (Rust)
constants/         Consensus constants shared by the node, wallet and verifier
reference/         The consensus arithmetic as a tested reference model
genesis/           Genesis manifests and the script that rebuilds and checks them
Resources/         The frozen city roster and city key tables
Public_keys/       Authority public keys
fuzz/              Fuzz targets, seeds and the replayed corpus
bench/             Measurements behind the claims in docs/
testnet/           Private-network scripts, a simulator and committed results
toolchain/         Pinned versions, checks and git hooks
docs/              Specification, security, operations and contributor guides
proposals/         Improvement proposals (AIPs)
archive/           Earlier designs, rejected ideas, open ideas and experiments
```

## Quick build

You need Linux on x86-64, the Rust version pinned in [`toolchain/pins.env`](toolchain/pins.env), and SQLite, protobuf and udev headers. [`docs/getting-started.md`](docs/getting-started.md) has the details.

```bash
make setup     # install the git hooks and check the toolchain
make node      # build agc_node (about 10 minutes the first time)
make wallet    # build agc-wallet
make test-math # run the consensus arithmetic tests
```

## Licence

BSD 3-Clause; see [`LICENSE`](LICENSE). The node is derived from [Tari](https://github.com/tari-project/tari) and keeps its copyright. Other attributions are in [`NOTICE`](NOTICE).
