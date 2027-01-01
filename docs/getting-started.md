# Getting started

By the end of this page you will have built the node and the wallet, and run a small private network on your machine.

To run one node and join a network that others run, follow [install and join](install-and-join.md) instead.

## Requirements

- Linux on x86-64. Other platforms are untested.
- 16 GB of RAM for building the node (use `-j 4`), and about 20 GB of free disk.
- The versions pinned in [`../toolchain/pins.env`](../toolchain/pins.env): Rust 1.95.0, Python 3.13 and, only for proving, Go 1.26.8.

On Debian or Ubuntu:

```bash
sudo apt-get install -y build-essential libsqlite3-dev protobuf-compiler libudev-dev pkg-config clang git curl
```

Then install `rustup`, which installs the pinned Rust version by itself. The installer runs only if its hash is the one written here:

```bash
curl --proto '=https' --tlsv1.2 -sSfLo rustup-init https://static.rust-lang.org/rustup/archive/1.28.2/x86_64-unknown-linux-gnu/rustup-init &&
echo "20a06e644b0d9bd2fbdbfd52d42540bdde820ea7df86e92e533c073da0cdd43c  rustup-init" | sha256sum -c &&
chmod +x rustup-init &&
./rustup-init -y --profile minimal --default-toolchain 1.95.0 &&
. "$HOME/.cargo/env"
```

## Keep the clock right

A node refuses a block stamped more than 240 seconds ahead of its own clock, and a miner stamps its blocks from its clock. So turn on time synchronisation before you run either:

```bash
sudo timedatectl set-ntp true
timedatectl                     # look for "System clock synchronized: yes"
```

The node never changes its time and asks no time service. It compares the times in the blocks that arrive with its own clock, and if its clock is more than two minutes behind them, or about three minutes ahead of them, it says so (a fast clock reads about one block interval too small): `Clock: WRONG, ...` on the status line, and `AGC_ALERT raise clock_wrong` in the log. It needs about seven new blocks to say it, and about six more to take it back. It cannot say anything while it is alone, while it is catching up, or about blocks it mined itself, so a lone miner is not warned.

A miner whose clock is fast by more than 240 seconds makes blocks that other nodes refuse until their clocks reach that time, so it mostly loses them. A miner whose clock is slow stamps its blocks in the past; they are accepted, but if the node under it is slow by more than 240 seconds it also takes new blocks late and mines on an old tip.

## Set up the clone

```bash
git clone https://github.com/Aggora-Labs/Fvndamentvm-Aggora.git
cd Fvndamentvm-Aggora
make setup
```

This installs the git hooks and runs `toolchain/check.sh`. The check also looks at tools you need only for proving, so on a first run it is normal for the Go, setup-file and `monerod` lines to fail.

## Build

```bash
make node      # node/target/release/agc_node, agc_miner and tools; about 10 minutes the first time
make wallet    # wallet/target/release/agc-wallet
```

If the linker cannot find SQLite, install `libsqlite3-dev`, or set `LIBRARY_PATH` to the directory that holds `libsqlite3.so`.

## Run the arithmetic tests

A good first check that your machine agrees with the specification:

```bash
make test-math
```

## Run a private network

You need `tmux`, `jq`, `curl` and about 5 GB of free RAM for ten nodes; three nodes are enough to look around. This starts a Monero regtest daemon and the AGC nodes:

```bash
testnet/scripts/fetch_monerod.sh               # download monerod and check it against its pin
testnet/scripts/up.sh --nodes 3 --build        # build and start three nodes
testnet/scripts/status.sh                      # tips and peers
node/target/release/agc_miner --grpc http://127.0.0.1:28201 --blocks 5   # mine five blocks on node 0
testnet/scripts/down.sh                        # stop everything
```

[`operations/private-testnet.md`](operations/private-testnet.md) describes the ten-node network and its tests. LocalNet runs at difficulty 1 with published keys: it shows that nodes agree, not that the chain is secure.

## Use the wallet

```bash
cd wallet
W="target/release/agc-wallet --wallet my.agcw"
$W create --network local                          # makes an encrypted file and shows your seed words once
$W address --network local
$W city search lisbon
$W scan --network local --node 127.0.0.1:28201     # node 0 of the private network
```

On the private network, node *i* answers the wallet on port 28201 + 10*i*. [`../wallet/README.md`](../wallet/README.md) explains what the wallet checks for itself and what it takes on trust.

**Sending needs the prover.** It uses the pinned Go toolchain and a 256 MB public setup file; [`../circuits/plonk/README.md`](../circuits/plonk/README.md) explains how to build and install it.

## After a testnet reset

A test network can be started again from a new genesis block. The old chain and its coins do not exist on the new one. A node or a wallet from before the reset says that the genesis differs.

1. Update both programs, with your node stopped: `git pull`, `make node`, `make wallet`.
2. Start the node as before. It does not start on the old data directory: it names one `mv` command that sets the old chain aside. Run it, then start the node again. The node's identity and settings stay.
3. Use the wallet as before. It shows nothing from the old chain: it names one `agc-wallet ... rescan` command. Run it with your node's address. Your seed, keys and address stay.

Nothing is deleted by either program. A payment made on the old chain that was still waiting can stay in the `refused` folder of the outbox and stop `send`; `agc-wallet abandon FILE` sets it aside.

## Next steps

- [`architecture.md`](architecture.md) if you have not read it yet
- [`contributing/testing.md`](contributing/testing.md) before you change code
- [`../CONTRIBUTING.md`](../CONTRIBUTING.md) before you open a pull request
